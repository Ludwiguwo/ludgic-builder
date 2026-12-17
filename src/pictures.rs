//! Card art for a single view. Only the small work queues and LRU live on the UI thread.
use std::{
    cell::RefCell,
    collections::VecDeque,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use directories::ProjectDirs;
use gpui::{App, Context, Image, ImageFormat};
use tempfile::NamedTempFile;

const QUEUE_LIMIT: usize = 32;
const DOWNLOADS: usize = 2;
const MEMORY_LIMIT: usize = 96;
const NORMAL_LIMIT: usize = 24;
const ART_LIMIT: usize = 24;
const MAX_JPEG: u64 = 1 << 20;
const BUCKET_BYTES: u64 = 1 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    Small,
    Normal,
    /// Illustration only. Never interchangeable with a card scan.
    Art,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    id: String,
    back: bool,
    size: Size,
}

impl Key {
    fn valid_id(id: &str) -> bool {
        id.len() == 36
            && id.bytes().enumerate().all(|(i, b)| match i {
                8 | 13 | 18 | 23 => b == b'-',
                _ => b.is_ascii_hexdigit(),
            })
    }

    fn new(id: &str, back: bool, size: Size) -> Option<Self> {
        Self::valid_id(id).then(|| Self {
            id: id.to_ascii_lowercase(),
            back,
            size,
        })
    }

    fn face(&self) -> &'static str {
        if self.back { "back" } else { "front" }
    }

    fn size_name(&self) -> &'static str {
        match self.size {
            Size::Small => "small",
            Size::Normal => "normal",
            Size::Art => "art_crop",
        }
    }

    fn url(&self) -> String {
        format!(
            "https://cards.scryfall.io/{}/{}/{}/{}/{}.jpg",
            self.size_name(),
            self.face(),
            &self.id[..1],
            &self.id[1..2],
            self.id
        )
    }

    fn path(&self, root: &Path) -> PathBuf {
        root.join(&self.id[..2]).join(format!(
            "{}-{}-{}.jpg",
            self.id,
            self.face(),
            self.size_name()
        ))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Disk,
    Network,
}

#[derive(Clone)]
struct Job {
    key: Key,
    source: Source,
}

enum Outcome {
    Ready(Arc<Image>),
    DiskMiss,
    Missing,
    Pause(Duration),
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Job>,
    active: Vec<Job>,
    images: VecDeque<(Key, Arc<Image>)>,
    failed: VecDeque<(Key, Instant)>,
    paused_until: Option<Instant>,
}

impl State {
    fn hit(&mut self, key: &Key) -> Option<Arc<Image>> {
        let index = self.images.iter().rposition(|(k, _)| k == key)?;
        let entry = self.images.remove(index)?;
        let image = entry.1.clone();
        self.images.push_back(entry);
        Some(image)
    }

    fn request(&mut self, key: Key, now: Instant) -> Option<Arc<Image>> {
        if let Some(image) = self.hit(&key) {
            return Some(image);
        }
        // Only full-card scans can substitute for each other on the same face.
        let fallback = match key.size {
            Size::Small => self.hit(&Key {
                size: Size::Normal,
                ..key.clone()
            }),
            Size::Normal => self.hit(&Key {
                size: Size::Small,
                ..key.clone()
            }),
            Size::Art => None,
        };
        if (key.size == Size::Small && fallback.is_some())
            || self.active.iter().any(|job| job.key == key)
            || self
                .failed
                .iter()
                .any(|(k, until)| *k == key && *until > now)
        {
            return fallback;
        }

        // Move requests still in view ahead of cards scrolled off screen.
        let job = self
            .waiting
            .iter()
            .position(|job| job.key == key)
            .and_then(|i| self.waiting.remove(i))
            .unwrap_or(Job {
                key,
                source: Source::Disk,
            });
        self.enqueue(job);
        fallback
    }

    fn enqueue(&mut self, job: Job) {
        if self.waiting.len() == QUEUE_LIMIT {
            self.waiting.pop_front();
        }
        self.waiting.push_back(job);
    }

    fn start(&mut self, now: Instant) -> Option<Job> {
        // Keep a separate disk slot so slow connections never gate cache hits.
        let reading = self.active.iter().any(|job| job.source == Source::Disk);
        let downloading = self.active.len() - usize::from(reading);
        let online = self.paused_until.is_none_or(|until| now >= until);
        let index = self.waiting.iter().rposition(|job| match job.source {
            Source::Disk => !reading,
            Source::Network => online && downloading < DOWNLOADS,
        })?;
        let job = self.waiting.remove(index)?;
        self.active.push(job.clone());
        Some(job)
    }

    fn finish(&mut self, job: Job, result: Outcome, now: Instant) -> Option<Arc<Image>> {
        self.active.retain(|other| other.key != job.key);
        match result {
            Outcome::Ready(image) => {
                // Large images use independent limits within the shared LRU.
                // Browsing decks shouldn't evict every full-card preview.
                let size = job.key.size;
                let limit = match size {
                    Size::Small => None,
                    Size::Normal => Some(NORMAL_LIMIT),
                    Size::Art => Some(ART_LIMIT),
                };
                self.images.push_back((job.key, image));
                if limit.is_some_and(|max| {
                    self.images.iter().filter(|(k, _)| k.size == size).count() > max
                }) {
                    let oldest = self.images.iter().position(|(k, _)| k.size == size)?;
                    return self.images.remove(oldest).map(|(_, image)| image);
                }
                if self.images.len() > MEMORY_LIMIT {
                    return self.images.pop_front().map(|(_, image)| image);
                }
            }
            Outcome::DiskMiss => self.enqueue(Job {
                source: Source::Network,
                ..job
            }),
            Outcome::Missing => {
                self.failed.retain(|(_, until)| *until > now);
                if self.failed.len() == MEMORY_LIMIT {
                    self.failed.pop_front();
                }
                self.failed
                    .push_back((job.key, now + Duration::from_secs(600)));
            }
            Outcome::Pause(delay) => {
                // In-flight requests can fail out of order. Never shorten a server's cooldown.
                self.paused_until = self.paused_until.max(Some(now + delay));
            }
        }
        None
    }
}

#[derive(Default)]
pub struct Pictures(Rc<RefCell<State>>);

impl Pictures {
    pub fn new() -> Self {
        Self::default()
    }

    /// Safe to call from render. A scan miss can return a same-face preview.
    /// An artwork miss always returns None until the actual crop is available.
    pub fn get<V: 'static>(
        &mut self,
        id: &str,
        back: bool,
        size: Size,
        cx: &mut Context<V>,
    ) -> Option<Arc<Image>> {
        let key = Key::new(id, back, size)?;
        let image = self.0.borrow_mut().request(key, Instant::now());
        Self::dispatch(&self.0, cx);
        image
    }

    fn dispatch<V: 'static>(state: &Rc<RefCell<State>>, cx: &mut Context<V>) {
        while let Some(job) = state.borrow_mut().start(Instant::now()) {
            let weak = Rc::downgrade(state);
            let task = cx.background_executor().spawn(async move {
                let result = load(&job);
                (job, result)
            });
            cx.spawn(async move |view, cx| {
                let (job, result) = task.await;
                let Some(state) = weak.upgrade() else { return };
                let _ = view.update(cx, |_, cx| {
                    let ready = matches!(result, Outcome::Ready(_));
                    let evicted = state.borrow_mut().finish(job, result, Instant::now());
                    if let Some(image) = evicted {
                        release(image, cx);
                    }
                    Self::dispatch(&state, cx);
                    if ready {
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
}

// GPUI retains both the decoded asset and the uploaded texture independently of our Arc.
fn release(image: Arc<Image>, cx: &mut App) {
    if let Some(window) = cx.windows().first() {
        let _ = window.update(cx, |_, window, cx| {
            if let Some(rendered) = image.clone().get_render_image(window, cx) {
                cx.drop_image(rendered, Some(window));
            }
        });
    }
    image.remove_asset(cx);
}

fn load(job: &Job) -> Outcome {
    static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
    let root = ROOT.get_or_init(|| {
        ProjectDirs::from("com", "Ludgic", "Ludgic Builder")
            .map(|dirs| dirs.cache_dir().join("pictures-v1"))
    });
    let path = root.as_ref().map(|dir| job.key.path(dir));
    let bytes = match job.source {
        Source::Disk => match path.as_deref().and_then(read_cached) {
            Some(bytes) => bytes,
            None => return Outcome::DiskMiss,
        },
        Source::Network => {
            let bytes = match download(&job.key) {
                Ok(bytes) => bytes,
                Err(outcome) => return outcome,
            };
            if let Some(path) = path {
                let _ = store(&path, &bytes);
            }
            bytes
        }
    };
    Outcome::Ready(Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)))
}

fn jpeg(bytes: &[u8]) -> bool {
    if bytes.len() as u64 > MAX_JPEG
        || !bytes.starts_with(&[0xff, 0xd8])
        || !bytes.ends_with(&[0xff, 0xd9])
    {
        return false;
    }

    // Bound decoded dimensions too. Skip length-prefixed JPEG metadata to the
    // start-of-frame marker, leaving the full decode to GPUI's image worker.
    let mut rest = &bytes[2..];
    while let [0xff, marker, hi, lo, ..] = rest {
        if *marker == 0xff {
            rest = &rest[1..];
            continue;
        }
        let len = u16::from_be_bytes([*hi, *lo]) as usize;
        if len < 2 || len + 2 > rest.len() {
            return false;
        }
        match marker {
            0xc0..=0xc2 if len >= 8 => {
                let height = u16::from_be_bytes([rest[5], rest[6]]);
                let width = u16::from_be_bytes([rest[7], rest[8]]);
                return (1..=1024).contains(&height) && (1..=1024).contains(&width);
            }
            0xda | 0xd9 => return false,
            _ => rest = &rest[len + 2..],
        }
    }
    false
}

fn read_cached(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_JPEG + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    jpeg(&bytes).then_some(bytes)
}

fn store(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut temp = NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    temp.persist(path)?;
    prune(dir, BUCKET_BYTES)
}

// Each two-digit UUID prefix has its own budget. This bounds the cache at 256 MiB
// without scanning the entire card collection on startup or on every download.
fn prune(dir: &Path, budget: u64) -> io::Result<()> {
    let mut total = 0;
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)?.flatten() {
        let path = entry.path();
        let Some((id, suffix)) = path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.split_at_checked(36))
        else {
            continue;
        };
        if !matches!(
            suffix,
            "-front-small.jpg"
                | "-back-small.jpg"
                | "-front-normal.jpg"
                | "-back-normal.jpg"
                | "-front-art_crop.jpg"
                | "-back-art_crop.jpg"
        ) || !Key::valid_id(id)
        {
            continue;
        }
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            total += meta.len();
            files.push((meta.modified().ok(), path, meta.len()));
        }
    }
    if total > budget {
        files.sort_unstable();
        for (_, path, size) in files {
            if fs::remove_file(path).is_ok() {
                total -= size;
                if total <= budget {
                    break;
                }
            }
        }
    }
    Ok(())
}

fn download(key: &Key) -> Result<Vec<u8>, Outcome> {
    static CLIENT: OnceLock<ureq::Agent> = OnceLock::new();
    let agent = CLIENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .user_agent(concat!("LudgicBuilder/", env!("CARGO_PKG_VERSION")))
            .timeout_global(Some(Duration::from_secs(8)))
            .http_status_as_error(false)
            .max_redirects(0)
            .build()
            .into()
    });
    let offline = |_| Outcome::Pause(Duration::from_secs(10));
    let mut response = agent
        .get(key.url())
        .header("Accept", "image/jpeg")
        .call()
        .map_err(offline)?;
    match response.status().as_u16() {
        200 => {}
        403 | 429 | 500..=599 => {
            let seconds = response
                .headers()
                .get("Retry-After")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(60)
                .max(10);
            return Err(Outcome::Pause(Duration::from_secs(seconds.into())));
        }
        _ => return Err(Outcome::Missing),
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_JPEG)
        .read_to_vec()
        .map_err(offline)?;
    jpeg(&bytes).then_some(bytes).ok_or(Outcome::Missing)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "6904ea20-e504-47da-95a0-08739fdde260";

    fn card(index: usize) -> Key {
        Key::new(&format!("{index:08x}{}", &ID[8..]), false, Size::Small).unwrap()
    }

    #[test]
    fn artwork_and_scans_never_substitute_for_one_another() {
        let now = Instant::now();
        let art = Key::new(ID, false, Size::Art).unwrap();
        let back = Key::new(ID, true, Size::Art).unwrap();
        let scan = Arc::new(Image::empty());
        let crop = Arc::new(Image::empty());
        let mut state = State::default();
        for size in [Size::Small, Size::Normal] {
            state
                .images
                .push_back((Key::new(ID, false, size).unwrap(), scan.clone()));
        }
        for _ in 0..3 {
            assert!(state.request(art.clone(), now).is_none());
        }
        assert_eq!(state.waiting.len(), 1);
        let job = state.start(now).unwrap();
        assert_eq!(job.key, art);
        assert!(state.request(art.clone(), now).is_none());
        assert!(state.waiting.is_empty());
        state.finish(job, Outcome::Ready(crop.clone()), now);
        assert!(Arc::ptr_eq(&state.request(art, now).unwrap(), &crop));
        assert!(state.request(back, now).is_none());
        state.images.retain(|(key, _)| key.size == Size::Art);
        for size in [Size::Small, Size::Normal] {
            assert!(
                state
                    .request(Key::new(ID, false, size).unwrap(), now)
                    .is_none()
            );
        }
        assert_eq!(state.waiting.len(), 3);
    }

    #[test]
    fn printing_urls_and_paths_distinguish_faces_and_sizes() {
        let mut paths = std::collections::HashSet::new();
        for (size, name) in [
            (Size::Small, "small"),
            (Size::Normal, "normal"),
            (Size::Art, "art_crop"),
        ] {
            for (back, face) in [(false, "front"), (true, "back")] {
                let key = Key::new(&ID.to_uppercase(), back, size).unwrap();
                assert_eq!(
                    key.url(),
                    format!("https://cards.scryfall.io/{name}/{face}/6/9/{ID}.jpg")
                );
                assert!(paths.insert(key.path(Path::new("root"))));
            }
        }
        for id in [
            "",
            &ID[..35],
            &"a".repeat(36),
            &ID.replace('6', "/"),
            &ID.replace("69", "é"),
        ] {
            assert!(Key::new(id, false, Size::Small).is_none());
        }
    }

    #[test]
    fn repeated_renders_deduplicate_and_reprioritize_bounded_work() {
        let now = Instant::now();
        let mut state = State::default();
        for i in 0..=QUEUE_LIMIT {
            state.request(card(i), now);
        }
        assert_eq!(state.waiting.len(), QUEUE_LIMIT);
        assert_eq!(state.waiting.front().unwrap().key, card(1));
        state.request(card(2), now);
        let read = state.start(now).unwrap();
        assert_eq!(read.key, card(2));
        for _ in 0..5 {
            state.request(card(2), now);
            assert!(state.start(now).is_none());
        }
        state.finish(read, Outcome::DiskMiss, now);
        state.request(card(2), now);
        let first = state.start(now).unwrap();
        assert!(first.source == Source::Network);
        state.request(card(2), now);
        assert!(!state.waiting.iter().any(|job| job.key == first.key));
        while let Some(job) = state.start(now) {
            if job.source == Source::Disk {
                state.finish(job, Outcome::DiskMiss, now);
            }
        }
        assert_eq!(state.active.len(), DOWNLOADS);
        assert!(
            state
                .waiting
                .iter()
                .all(|job| job.source == Source::Network)
        );
    }

    #[test]
    fn cooldown_does_not_block_cached_images_or_shorten_on_late_errors() {
        let now = Instant::now();
        let mut state = State::default();
        for (i, secs) in [(0, 120), (1, 10)] {
            let job = Job {
                key: card(i),
                source: Source::Network,
            };
            state.finish(job, Outcome::Pause(Duration::from_secs(secs)), now);
        }
        state.request(card(2), now);
        let miss = state.start(now).unwrap();
        state.finish(miss, Outcome::DiskMiss, now);
        assert!(state.start(now + Duration::from_secs(119)).is_none());
        state.request(card(3), now);
        let hit = state.start(now).unwrap();
        assert!(hit.source == Source::Disk);
        let image = Arc::new(Image::empty());
        state.finish(hit, Outcome::Ready(image.clone()), now);
        let preview = Key {
            size: Size::Normal,
            ..card(3)
        };
        assert!(Arc::ptr_eq(&state.request(preview, now).unwrap(), &image));
        assert!(
            state
                .request(
                    Key {
                        back: true,
                        ..card(3)
                    },
                    now
                )
                .is_none()
        );
        state.request(card(2), now);
        let download = state.start(now + Duration::from_secs(120)).unwrap();
        assert!(download.source == Source::Network);
        state.finish(download, Outcome::Missing, now);
        state.request(card(2), now);
        assert!(!state.waiting.iter().any(|job| job.key == card(2)));
    }

    #[test]
    fn memory_evicts_the_least_recently_used_image() {
        let mut state = State::default();
        let now = Instant::now();
        let image = Arc::new(Image::empty());
        for index in 0..=MEMORY_LIMIT {
            if index == MEMORY_LIMIT {
                assert!(state.request(card(0), now).is_some());
            }
            let job = Job {
                key: card(index),
                source: Source::Disk,
            };
            let evicted = state.finish(job, Outcome::Ready(image.clone()), now);
            assert_eq!(evicted.is_some(), index == MEMORY_LIMIT);
        }
        assert_eq!(state.images.len(), MEMORY_LIMIT);
        assert!(state.hit(&card(0)).is_some());
        assert!(state.hit(&card(1)).is_none());
    }

    #[test]
    fn normal_scans_have_a_separate_limit_within_the_lru() {
        let mut state = State::default();
        let now = Instant::now();
        let image = Arc::new(Image::empty());
        state.images.push_back((card(0), image.clone()));
        for i in 0..=NORMAL_LIMIT {
            let key = Key {
                size: Size::Normal,
                ..card(i)
            };
            let job = Job {
                key,
                source: Source::Network,
            };
            state.finish(job, Outcome::Ready(image.clone()), now);
        }
        assert_eq!(state.images.len(), NORMAL_LIMIT + 1);
        assert!(state.hit(&card(0)).is_some());
        assert!(
            state
                .hit(&Key {
                    size: Size::Normal,
                    ..card(0)
                })
                .is_none()
        );
    }

    #[test]
    fn art_limit_evicts_only_the_least_recently_used_crop() {
        let now = Instant::now();
        let mut state = State::default();
        let image = Arc::new(Image::empty());
        let normal = Key::new(ID, false, Size::Normal).unwrap();
        state.images.push_back((normal.clone(), image.clone()));
        let art = |i| Key {
            size: Size::Art,
            ..card(i)
        };
        for i in 0..=ART_LIMIT {
            if i == ART_LIMIT {
                assert!(state.request(art(0), now).is_some());
            }
            let job = Job {
                key: art(i),
                source: Source::Disk,
            };
            let evicted = state.finish(job, Outcome::Ready(image.clone()), now);
            assert_eq!(evicted.is_some(), i == ART_LIMIT);
        }
        assert_eq!(state.images.len(), ART_LIMIT + 1);
        assert!(state.hit(&normal).is_some());
        assert!(state.hit(&art(0)).is_some());
        assert!(state.hit(&art(1)).is_none());
    }

    #[test]
    fn malformed_or_oversized_jpegs_are_rejected_before_decode() {
        let bytes = include_bytes!("../assets/art/0.jpg");
        let start = bytes
            .windows(2)
            .position(|w| matches!(w, [0xff, 0xc0..=0xc2]))
            .unwrap();
        let mut changed = bytes.to_vec();
        changed[start + 5..start + 7].copy_from_slice(&u16::MAX.to_be_bytes());
        assert!(!jpeg(&changed));
        assert!(!jpeg(&[0xff, 0xd8, 0xff, 0xe0, 0xff, 0xff, 0xff, 0xd9]));
        assert!(!jpeg(b"<html>not an image</html>"));
    }

    #[test]
    fn disk_cache_replaces_corrupt_files_and_prunes_only_managed_pictures() {
        let temp = tempfile::tempdir().unwrap();
        let path = card(1).path(temp.path());
        let dir = path.parent().unwrap();
        let bytes = include_bytes!("../assets/art/0.jpg");
        store(&path, bytes).unwrap();
        assert_eq!(read_cached(&path).unwrap(), bytes.as_slice());
        fs::write(&path, &bytes[..bytes.len() - 2]).unwrap();
        assert!(read_cached(&path).is_none());
        fs::write(&path, vec![0; MAX_JPEG as usize + 1]).unwrap();
        assert!(read_cached(&path).is_none());
        store(&path, bytes).unwrap();
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
        let crops = [false, true].map(|back| {
            let key = Key {
                back,
                size: Size::Art,
                ..card(1)
            };
            let crop = key.path(temp.path());
            store(&crop, bytes).unwrap();
            assert_eq!(read_cached(&crop).unwrap(), bytes.as_slice());
            crop
        });
        let other = dir.join("other.jpg");
        fs::write(&other, "keep").unwrap();
        prune(dir, 0).unwrap();
        assert!(!path.exists());
        assert!(crops.iter().all(|crop| !crop.exists()));
        assert!(other.exists());
    }
}
