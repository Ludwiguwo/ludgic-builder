//! Finite transitions sampled from the same clock, including after interrupted clicks.
use super::*;
use std::{
    cell::Cell,
    collections::HashMap,
    mem::{Discriminant, discriminant},
    rc::Rc,
    time::Instant,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Preference {
    System,
    Full,
    Reduced,
}

fn settings_file() -> Option<std::path::PathBuf> {
    directories::ProjectDirs::from("com", "Ludgic", "Ludgic Builder")
        .map(|dirs| dirs.config_dir().join("motion"))
}

impl Preference {
    fn load() -> Self {
        match settings_file()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .as_deref()
        {
            Some("reduced") => Self::Reduced,
            Some("full") => Self::Full,
            _ => Self::System,
        }
    }

    fn save(self) -> std::io::Result<()> {
        let path =
            settings_file().ok_or_else(|| std::io::Error::other("Missing settings directory"))?;
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(
            path,
            match self {
                Self::Full => "full",
                Self::Reduced => "reduced",
                Self::System => "system",
            },
        )
    }
}

#[cfg(windows)]
fn system_reduced() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut enabled: i32 = 1;
    // SPI_GETCLIENTAREAANIMATION writes one BOOL to this pointer.
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0) != 0
            && enabled == 0
    }
}

#[cfg(not(windows))]
fn system_reduced() -> bool {
    #[cfg(target_os = "macos")]
    let (binary, args, disabled) = (
        "/usr/bin/defaults",
        ["read", "com.apple.universalaccess", "reduceMotion"],
        "1",
    );
    #[cfg(not(target_os = "macos"))]
    let (binary, args, disabled) = (
        "/usr/bin/gsettings",
        ["get", "org.gnome.desktop.interface", "enable-animations"],
        "false",
    );
    std::process::Command::new(binary)
        .args(args)
        .output()
        .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == disabled)
}

#[derive(Clone, Copy)]
struct Tween {
    origin: f32,
    target: f32,
    start: Instant,
    duration: f32,
    symmetric: bool,
}

impl Tween {
    fn fixed(value: f32, now: Instant) -> Self {
        Self {
            origin: value,
            target: value,
            start: now,
            duration: 0.,
            symmetric: false,
        }
    }
    fn value(self, now: Instant) -> f32 {
        if self.duration == 0. {
            return self.target;
        }
        let t = now.saturating_duration_since(self.start).as_secs_f32() / self.duration;
        if t >= 1. {
            return self.target;
        }
        if self.symmetric {
            return self.origin + (self.target - self.origin) * t * t * (3. - 2. * t);
        }
        // A fast response followed by a soft landing, with no overshoot.
        self.target + (self.origin - self.target) * (1. - t).powi(3)
    }
    fn retarget(&mut self, to: f32, now: Instant, millis: u32) {
        if millis == 0 {
            *self = Self::fixed(to, now);
        } else if self.target != to {
            *self = Self {
                origin: self.value(now),
                target: to,
                start: now,
                duration: millis as f32 / 1000.,
                symmetric: self.symmetric,
            };
        }
    }
    fn running(self, now: Instant) -> bool {
        self.origin != self.target
            && now.saturating_duration_since(self.start).as_secs_f32() < self.duration
    }
    fn restart(&mut self, now: Instant, millis: u32) {
        *self = Self::fixed(0., now);
        self.retarget(1., now, millis);
    }
}

pub(super) struct Motion {
    pub preference: Preference,
    system_reduced: bool,
    now: Instant,
    location: (Page, Shelf, Pane),
    dialog: Option<(Discriminant<Dialog>, bool)>,
    featured: usize,
    pub direction: f32,
    layers: [Tween; RECIPES.len()],
    title: Tween,
    hover: HashMap<String, Tween>,
    nav: Tween,
    content: Tween,
    panel: Tween,
    shade: Tween,
    turn: Tween,
    budget: Tween,
}

impl Motion {
    pub fn new() -> Self {
        let now = Instant::now();
        let zero = Tween::fixed(0., now);
        let one = Tween::fixed(1., now);
        let mut layers = [zero; RECIPES.len()];
        layers[0] = one;
        Self {
            preference: Preference::load(),
            system_reduced: false,
            now,
            location: (Page::Discover, Shelf::Recommended, Pane::Search),
            dialog: None,
            featured: 0,
            direction: 1.,
            layers,
            title: one,
            hover: HashMap::new(),
            nav: zero,
            content: one,
            panel: one,
            shade: zero,
            turn: zero,
            budget: zero,
        }
    }
    pub fn reduced(&self) -> bool {
        match self.preference {
            Preference::Full => false,
            Preference::Reduced => true,
            Preference::System => self.system_reduced,
        }
    }
    pub fn weight(&self, i: usize) -> f32 {
        self.layers[i].value(self.now)
    }
    pub fn title(&self) -> f32 {
        self.title.value(self.now)
    }
    pub fn content(&self) -> f32 {
        self.content.value(self.now)
    }
    pub fn panel(&self) -> f32 {
        self.panel.value(self.now)
    }
    pub fn shade(&self) -> f32 {
        self.shade.value(self.now)
    }
    pub fn turn(&self) -> f32 {
        self.turn.value(self.now)
    }
    pub fn budget(&self) -> f32 {
        self.budget.value(self.now)
    }
    pub fn hover(&self, key: &str) -> f32 {
        self.hover.get(key).map_or(0., |v| v.value(self.now))
    }
    pub fn highlight(&mut self, key: &str, over: bool) {
        if self.reduced() {
            return;
        }
        let now = Instant::now();
        self.hover
            .entry(key.to_owned())
            .or_insert_with(|| Tween::fixed(0., now))
            .retarget(
                if over { 1. } else { 0. },
                now,
                if over { 195 } else { 145 },
            );
    }
    pub fn underline(&self) -> NavIndicator {
        NavIndicator {
            bounds: Rc::default(),
            position: self.nav.value(self.now),
        }
    }
}

// Read actual laid-out tab bounds each frame. Labels, DPI and compact mode can change the spacing.
pub(super) struct NavIndicator {
    bounds: Rc<[Cell<Bounds<Pixels>>; 3]>,
    position: f32,
}
impl NavIndicator {
    pub fn anchor(&self, i: usize) -> impl IntoElement {
        let bounds = self.bounds.clone();
        canvas(move |b, _, _| bounds[i].set(b), |_, _, _, _| {})
            .absolute()
            .bottom_0()
            .left_0()
            .w_full()
            .h(px(2.))
    }
    pub fn line(self) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let index = self.position.floor() as usize;
                let a = self.bounds[index].get();
                let b = self.bounds[(index + 1).min(2)].get();
                let t = self.position.fract();
                let mut line = a;
                line.origin.x = a.origin.x + (b.origin.x - a.origin.x) * t;
                line.size.width = a.size.width + (b.size.width - a.size.width) * t;
                window.paint_quad(fill(line, rgb(GOLD)));
            },
        )
        .absolute()
        .inset_0()
    }
}

impl Builder {
    pub(super) fn read_motion_setting(&self, cx: &mut Context<Self>) {
        let setting = cx.background_executor().spawn(async { system_reduced() });
        cx.spawn(async move |view, cx| {
            let reduced = setting.await;
            let _ = view.update(cx, |s, cx| {
                s.motion.system_reduced = reduced;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn motion_options(&self, cx: &mut Context<Self>) -> Div {
        row()
            .gap_1()
            .child(div().child("Motion"))
            .child(space())
            .children(
                [
                    (Preference::System, "System"),
                    (Preference::Full, "Full"),
                    (Preference::Reduced, "Reduced"),
                ]
                .map(|(choice, text)| {
                    tab(text, text, self.motion.preference == choice).on_click(cx.listener(
                        move |s, _, _, cx| {
                            s.motion.preference = choice;
                            s.message = choice.save().err().map(|_| {
                                "Motion changed for this session. Could not save the setting."
                                    .into()
                            });
                            cx.notify();
                        },
                    ))
                }),
            )
    }

    pub(super) fn advance_motion(&mut self, window: &Window) {
        let now = Instant::now();
        let m = &mut self.motion;
        m.now = now;
        let reduced = m.reduced();
        let duration = |ms| if reduced { 0 } else { ms };
        let page = match self.page {
            Page::Discover => 0.,
            Page::Decks | Page::Edit(_) => 1.,
            Page::Library => 2.,
        };
        m.nav.retarget(page, now, duration(235));
        let location = (self.page, self.shelf, self.pane);
        let changed_page = m.location.0 != location.0;
        if location != m.location {
            m.location = location;
            m.content.restart(now, duration(175));
            m.hover.clear();
        }
        if self.featured != m.featured {
            let distance = (self.featured + RECIPES.len() - m.featured) % RECIPES.len();
            m.direction = if distance <= RECIPES.len() / 2 {
                1.
            } else {
                -1.
            };
            m.featured = self.featured;
            m.title.restart(now, duration(230));
        }
        for (i, layer) in m.layers.iter_mut().enumerate() {
            layer.symmetric = true;
            layer.retarget(if i == m.featured { 1. } else { 0. }, now, duration(365));
        }
        let dialog = self.dialog.as_ref().map(|d| {
            let generated = matches!(d,Dialog::Generate(form)
                if matches!(form.stage, generator::Stage::Preview(_)));
            (discriminant(d), generated)
        });
        if dialog != m.dialog {
            if dialog.is_some() {
                m.panel
                    .restart(now, duration(if m.dialog.is_some() { 155 } else { 210 }));
                m.hover.clear();
            }
            m.dialog = dialog;
            if self.closing.is_none() {
                m.turn = Tween::fixed(0., now);
            }
        }
        if dialog.is_some() || changed_page || reduced {
            self.closing = None;
        }
        m.shade.retarget(
            if dialog.is_some() { 1. } else { 0. },
            now,
            if dialog.is_some() {
                duration(165)
            } else if self.closing.is_some() {
                duration(115)
            } else {
                0
            },
        );
        if !m.shade.running(now) {
            self.closing = None;
        }
        let back = self.card_back
            && matches!(
                self.dialog.as_ref().or(self.closing.as_ref()),
                Some(Dialog::Card(_))
            );
        m.turn.symmetric = true;
        m.turn
            .retarget(if back { 1. } else { 0. }, now, duration(235));
        let fill = if let Page::Edit(i) = self.page {
            let deck = &self.decks[i];
            deck.budget_cents
                .or(deck.purchase_cents)
                .map_or(0., |limit| {
                    let missing = deck.purchase_cents.map(|_| self.inventory.missing(deck));
                    (pricing::estimate(missing.as_ref().unwrap_or(deck), &self.catalog).known_cents
                        as f32
                        / limit.max(1) as f32)
                        .min(1.)
                })
        } else {
            0.
        };
        m.budget
            .retarget(fill, now, if changed_page { 0 } else { duration(245) });
        if reduced {
            m.hover.clear();
            m.panel = Tween::fixed(1., now);
            m.title = m.panel;
            m.content = m.panel;
            return;
        }
        m.hover
            .retain(|_, tween| tween.target > 0. || tween.running(now));
        if [
            m.nav, m.title, m.content, m.shade, m.panel, m.turn, m.budget,
        ]
        .into_iter()
        .chain(m.layers)
        .chain(m.hover.values().copied())
        .any(|track| track.running(now))
        {
            window.request_animation_frame();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Instant, Tween};
    use std::time::Duration;

    #[test]
    fn interrupted_motion_starts_at_the_visible_value_and_stops() {
        let start = Instant::now();
        let mut tween = Tween::fixed(0., start);
        tween.retarget(1., start, 200);
        let now = start + Duration::from_millis(70);
        let before = tween.value(now);
        assert!(before > 0. && before < 1.);
        tween.retarget(0., now, 120);
        assert!((before - tween.value(now)).abs() < 1e-6);
        let end = now + Duration::from_millis(121);
        assert!(!tween.running(end));
        assert_eq!(tween.value(end), 0.);
        tween.retarget(1., end, 0);
        assert_eq!(tween.value(end), 1.);
        assert!(!tween.running(end));
    }

    #[test]
    fn face_turn_reaches_the_edge_at_half_time() {
        let start = Instant::now();
        let mut tween = Tween::fixed(0., start);
        tween.symmetric = true;
        tween.retarget(1., start, 240);
        let edge = start + Duration::from_millis(120);
        assert!((tween.value(edge) - 0.5).abs() < 1e-6);
        tween.retarget(0., edge, 180);
        assert!((tween.value(edge) - 0.5).abs() < 1e-6);
    }
}
