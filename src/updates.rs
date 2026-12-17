//! Daily price snapshots are independent of the installed legality and image catalog.
use anyhow::{Context, Result, ensure};
use chrono::Utc;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufReader, BufWriter, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

use crate::{catalog::Catalog, market};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    pub eur_cents: Option<u32>,
    pub usd_cents: Option<u32>,
    pub eur_foil: bool,
    pub usd_foil: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub date: String,
    pub prices: BTreeMap<String, Quote>,
}

fn location() -> Option<PathBuf> {
    ProjectDirs::from("com", "Ludgic", "Ludgic Builder")
        .map(|dir| dir.cache_dir().join("market-v1.json"))
}

impl Snapshot {
    /// Reject a truncated download, major upstream schema changes, and invalid
    /// local files before touching either the displayed or the cached prices.
    fn validate(&self, catalog: &Catalog) -> Result<()> {
        ensure!(
            market::valid_date(&self.date)
                && self.date.as_str() <= Utc::now().date_naive().to_string().as_str(),
            "Invalid price date"
        );
        let mut counts = [0usize; 2];
        for card in catalog.cards() {
            if let Some(q) = self.prices.get(&card.name) {
                for (i, (cents, foil)) in [(q.eur_cents, q.eur_foil), (q.usd_cents, q.usd_foil)]
                    .into_iter()
                    .enumerate()
                {
                    ensure!(
                        cents != Some(0) && (!foil || cents.is_some()),
                        "Invalid price for {}",
                        card.name
                    );
                    counts[i] += usize::from(cents.is_some());
                }
            }
        }
        // Both markets currently cover >99.9%. Allow gaps without treating
        // their exact size as a contractual property of Scryfall.
        ensure!(
            counts
                .into_iter()
                .all(|n| n * 100 >= catalog.cards().len() * 95),
            "Incomplete price file"
        );
        Ok(())
    }

    fn save(&self, path: &Path) -> Result<()> {
        let dir = path.parent().context("Missing price directory")?;
        fs::create_dir_all(dir)?;
        let mut temp = NamedTempFile::new_in(dir)?;
        {
            let mut writer = BufWriter::new(temp.as_file_mut());
            serde_json::to_writer(&mut writer, self)?;
            writer.flush()?;
        }
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }
}

fn read(path: &Path, catalog: &Catalog) -> Result<Catalog> {
    let source = File::open(path)?;
    ensure!(
        source.metadata()?.len() <= 16 * 1024 * 1024,
        "Price file too large"
    );
    let snapshot: Snapshot = serde_json::from_reader(BufReader::new(source))?;
    ensure!(
        snapshot.date.as_str() > catalog.price_date(),
        "Already up to date"
    );
    snapshot.validate(catalog)?;
    Ok(catalog.repriced(&snapshot))
}

pub fn initial() -> Catalog {
    let base = Catalog::load();
    location()
        .and_then(|path| read(&path, &base).ok())
        .unwrap_or(base)
}

pub enum Status {
    Checking,
    Current,
    Offline,
    Unsaved,
}

impl Status {
    pub fn label(&self, catalog: &Catalog) -> String {
        let date = catalog.price_date();
        match self {
            Self::Checking => format!("Checking prices…  ·  {date}"),
            Self::Current => format!("Prices as of {date}"),
            Self::Offline => format!("Update failed  ·  Using {date} prices"),
            Self::Unsaved => format!("Prices as of {date}  ·  Cache unavailable"),
        }
    }
}

fn install(
    catalog: &Catalog,
    snapshot: Snapshot,
    path: Option<&Path>,
) -> Result<(Catalog, Status)> {
    ensure!(
        snapshot.date.as_str() > catalog.price_date(),
        "Stale price snapshot"
    );
    snapshot.validate(catalog)?;
    let saved = path.is_some_and(|p| snapshot.save(p).is_ok());
    Ok((
        catalog.repriced(&snapshot),
        if saved {
            Status::Current
        } else {
            Status::Unsaved
        },
    ))
}

pub fn check(catalog: &Catalog) -> Result<(Catalog, Status)> {
    let Some(snapshot) = market::fetch(catalog.price_date(), catalog)? else {
        return Ok((catalog.clone(), Status::Current));
    };
    install(catalog, snapshot, location().as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{pricing, recommended::RECIPES};

    fn sample() -> (Catalog, Snapshot) {
        let base = Catalog::load();
        let prices = base
            .cards()
            .iter()
            .map(|card| {
                (
                    card.name.clone(),
                    Quote {
                        eur_cents: Some(12),
                        usd_cents: Some(31),
                        eur_foil: true,
                        usd_foil: false,
                    },
                )
            })
            .collect();
        let mut snapshot = Snapshot {
            date: "2000-01-01".into(),
            prices,
        };
        let old = base.repriced(&snapshot);
        snapshot.date = "2000-01-02".into();
        snapshot.prices.get_mut("Sol Ring").unwrap().eur_cents = Some(125);
        (old, snapshot)
    }

    #[test]
    fn new_prices_recalculate_totals_and_survive_an_offline_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cache").join("prices.json");
        let (old, mut snapshot) = sample();
        snapshot.prices.remove("Grizzly Bears");
        let (updated, status) = install(&old, snapshot, Some(&path)).unwrap();
        assert!(matches!(status, Status::Current));
        let deck = RECIPES[0].deck();
        assert_eq!(pricing::estimate(&deck, &old).known_cents, 1200);
        for catalog in [updated, read(&path, &old).unwrap()] {
            assert_eq!(catalog.price_date(), "2000-01-02");
            assert_eq!(pricing::estimate(&deck, &catalog).known_cents, 1313);
            assert_eq!(
                catalog.search("Sol Ring", false).next().unwrap().eur_cents,
                Some(125)
            );
            assert_eq!(catalog.get("Sol Ring").unwrap().usd_cents, Some(31));
            assert!(catalog.get("Sol Ring").unwrap().eur_foil);
            assert_eq!(catalog.get("Grizzly Bears").unwrap().eur_cents, None);
            assert!(read(&path, &catalog).is_err());
        }
    }

    #[test]
    fn bad_or_older_files_cannot_replace_the_last_good_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prices.json");
        let (base, mut snapshot) = sample();
        let (latest, _) = install(&base, snapshot.clone(), Some(&path)).unwrap();
        assert!(install(&latest, snapshot.clone(), Some(&path)).is_err());
        snapshot.date = "2000-01-03".into();
        snapshot.prices.get_mut("Island").unwrap().usd_cents = Some(0);
        assert!(install(&latest, snapshot, Some(&path)).is_err());
        let partial = Snapshot {
            date: "2000-01-03".into(),
            ..Default::default()
        };
        assert!(install(&latest, partial, Some(&path)).is_err());
        assert_eq!(
            read(&path, &base).unwrap().price_date(),
            latest.price_date()
        );
        fs::write(&path, b"incomplete").unwrap();
        assert!(read(&path, &base).is_err());
    }
}
