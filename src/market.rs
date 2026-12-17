//! Scryfall's Default Cards feed supplies both markets in one daily download.
//! Keep the printing and finish rules in sync with tools/refresh_catalog.py.
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use flate2::read::MultiGzDecoder;
use serde::Deserialize;

use crate::{
    catalog::Catalog,
    updates::{Quote, Snapshot},
};

const METADATA: &str = "https://api.scryfall.com/bulk-data";
const PREFIX: &str = "https://data.scryfall.io/default-cards/default-cards-";
const MAX_COMPRESSED: u64 = 160 << 20;
const MAX_EXPANDED: u64 = 2 << 30;
const MAX_ROW: u64 = 1 << 20;

#[derive(Deserialize)]
struct Source {
    updated_at: String,
    jsonl_download_uri: String,
    compressed_size: u64,
}

pub(crate) fn valid_date(date: &str) -> bool {
    date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
        && chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()
}

impl Source {
    fn newer_than(&self, after: &str) -> Result<Option<String>> {
        let timestamp = chrono::DateTime::parse_from_rfc3339(&self.updated_at)
            .context("Invalid Scryfall publication date")?
            .with_timezone(&chrono::Utc);
        let date = timestamp.date_naive().to_string();
        ensure!(
            valid_date(&date) && timestamp.date_naive() <= chrono::Utc::now().date_naive(),
            "Invalid Scryfall publication day"
        );
        if date.as_str() <= after {
            return Ok(None);
        }
        // Only a timestamp can vary in the URL. No alternate hosts or redirects.
        let stamp = self
            .jsonl_download_uri
            .strip_prefix(PREFIX)
            .and_then(|s| s.strip_suffix(".jsonl.gz"))
            .context("Unexpected Scryfall archive URL")?;
        ensure!(
            stamp.len() == 14
                && stamp.bytes().all(|b| b.is_ascii_digit())
                && stamp.starts_with(&date.replace('-', "")),
            "Mismatched Scryfall archive timestamp"
        );
        ensure!(
            (1..=MAX_COMPRESSED).contains(&self.compressed_size),
            "Invalid Scryfall archive size"
        );
        Ok(Some(date))
    }
}

/// Blocking. The caller runs this off the UI thread and validates coverage
/// before publishing a new snapshot. Never send any deck data to Scryfall.
pub fn fetch(after: &str, catalog: &Catalog) -> Result<Option<Snapshot>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent(concat!("LudgicBuilder/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(20)))
        .max_redirects(0)
        .build()
        .into();
    let mut response = agent
        .get(METADATA)
        .header("Accept", "application/json")
        .call()
        .context("Could not check Scryfall prices")?;
    ensure!(
        response.status() == 200,
        "Unexpected Scryfall metadata response"
    );
    let bytes = response
        .body_mut()
        .with_config()
        .limit(256 << 10)
        .read_to_vec()?;
    #[derive(Deserialize)]
    struct Listing {
        data: Vec<serde_json::Value>,
    }
    let listing: Listing = serde_json::from_slice(&bytes)?;
    let entry = listing
        .data
        .into_iter()
        .find(|r| r["type"] == "default_cards")
        .context("Missing Default Cards feed")?;
    let source: Source = serde_json::from_value(entry)?;
    let Some(date) = source.newer_than(after)? else {
        return Ok(None);
    };

    let response = agent
        .get(&source.jsonl_download_uri)
        .header("Accept", "application/gzip")
        .header("Accept-Encoding", "identity")
        .config()
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .call()
        .context("Could not download Scryfall prices")?;
    ensure!(
        response.status() == 200,
        "Unexpected Scryfall archive response"
    );
    let prices = read_archive(
        response.into_body().into_reader(),
        source.compressed_size,
        catalog,
    )?;
    Ok(Some(Snapshot { date, prices }))
}

#[derive(Deserialize)]
struct Printing {
    name: String,
    lang: String,
    games: Vec<String>,
    digital: bool,
    oversized: bool,
    set_type: String,
    layout: String,
    border_color: String,
    finishes: Vec<String>,
    prices: Prices,
}

#[derive(Deserialize)]
struct Prices {
    eur: Option<String>,
    eur_foil: Option<String>,
    usd: Option<String>,
    usd_foil: Option<String>,
}

impl Printing {
    fn eligible(&self) -> bool {
        self.lang == "en"
            && self.games.iter().any(|g| g == "paper")
            && !self.digital
            && !self.oversized
            && self.set_type != "memorabilia"
            && matches!(self.border_color.as_str(), "black" | "white" | "borderless")
            && !matches!(
                self.layout.as_str(),
                "reversible_card"
                    | "token"
                    | "double_faced_token"
                    | "emblem"
                    | "art_series"
                    | "vanguard"
                    | "planar"
                    | "scheme"
            )
    }

    fn merge(&self, quote: &mut Quote) -> Result<()> {
        let prices = &self.prices;
        for (cents, foil, regular, shiny) in [
            (
                &mut quote.eur_cents,
                &mut quote.eur_foil,
                &prices.eur,
                &prices.eur_foil,
            ),
            (
                &mut quote.usd_cents,
                &mut quote.usd_foil,
                &prices.usd,
                &prices.usd_foil,
            ),
        ] {
            for (is_foil, finish, value) in [(false, "nonfoil", regular), (true, "foil", shiny)] {
                let Some(value) = value.as_deref() else {
                    continue;
                };
                if !self.finishes.iter().any(|f| f == finish) {
                    continue;
                }
                let Some(price) = positive_cents(value)? else {
                    continue;
                };
                // Any nonfoil beats every foil. Each market ranks independently.
                if cents.is_none_or(|old| (is_foil, price) < (*foil, old)) {
                    *cents = Some(price);
                    *foil = is_foil;
                }
                break;
            }
        }
        Ok(())
    }
}

fn positive_cents(value: &str) -> Result<Option<u32>> {
    if value.is_empty() {
        return Ok(None);
    }
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    ensure!(
        !whole.is_empty()
            && whole
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit()),
        "Invalid market price"
    );
    // Match int(Decimal(value) * 100) without floating point or rounding.
    let minor = fraction
        .bytes()
        .chain([b'0'; 2])
        .take(2)
        .fold(0, |n, b| n * 10 + (b - b'0'));
    let cents = whole
        .parse::<u32>()?
        .checked_mul(100)
        .and_then(|n| n.checked_add(u32::from(minor)))
        .context("Market price overflow")?;
    Ok((cents != 0).then_some(cents))
}

fn read_archive(
    reader: impl Read,
    size: u64,
    catalog: &Catalog,
) -> Result<BTreeMap<String, Quote>> {
    // One byte of headroom distinguishes an exact match from a truncated read.
    let mut compressed = reader.take(size + 1);
    let decoder = MultiGzDecoder::new(&mut compressed);
    let mut rows = BufReader::new(decoder.take(MAX_EXPANDED + 1));
    let mut prices = BTreeMap::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = rows
            .by_ref()
            .take(MAX_ROW + 1)
            .read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        ensure!(n as u64 <= MAX_ROW, "Scryfall row too long");
        let row: Printing = serde_json::from_slice(&line).context("Invalid Scryfall printing")?;
        // get() also resolves aliases and front-face names. Only exact full
        // names should contribute to a card's market minimum.
        if row.eligible() && catalog.get(&row.name).is_some_and(|c| c.name == row.name) {
            row.merge(prices.entry(row.name.clone()).or_default())?;
        }
    }
    ensure!(
        rows.into_inner().limit() > 0,
        "Scryfall archive expanded beyond the limit"
    );
    ensure!(
        compressed.limit() == 1,
        "Incomplete or oversized Scryfall download"
    );
    Ok(prices)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use serde_json::json;
    use std::io::Write;

    fn printing(name: &str) -> serde_json::Value {
        json!({
            "name": name, "lang": "en", "games": ["paper"], "digital": false,
            "oversized": false, "set_type": "commander", "layout": "normal",
            "border_color": "black", "finishes": ["nonfoil", "foil"],
            "prices": {"eur":"1.00", "eur_foil":"0.05", "usd":null, "usd_foil":"1.23"}
        })
    }

    fn archive(rows: &[serde_json::Value]) -> Vec<u8> {
        let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
        for row in rows {
            writeln!(gz, "{row}").unwrap();
        }
        gz.finish().unwrap()
    }

    #[test]
    fn only_a_newer_daily_archive_from_the_expected_host_is_accepted() {
        let mut source = Source {
            updated_at: "2024-02-29T10:06:18.319+00:00".into(),
            jsonl_download_uri: format!("{PREFIX}20240229100618.jsonl.gz"),
            compressed_size: 56_059_838,
        };
        assert_eq!(
            source.newer_than("2024-02-28").unwrap().as_deref(),
            Some("2024-02-29")
        );
        assert!(source.newer_than("2024-02-29").unwrap().is_none());
        assert!(source.newer_than("2024-03-01").unwrap().is_none());
        for bad in [
            "2024-02-31",
            "2024-2-29",
            "2023-02-29",
            "2024-02-29Z",
            "2024-02-9!",
        ] {
            assert!(!valid_date(bad));
        }
        for size in [0, MAX_COMPRESSED + 1] {
            source.compressed_size = size;
            assert!(source.newer_than("2024-02-28").is_err());
        }
        source.compressed_size = 100;
        for url in [
            "https://data.scryfall.io.evil.test/default-cards/default-cards-20240229100618.jsonl.gz",
            "https://data.scryfall.io/default-cards/default-cards-20240228100618.jsonl.gz",
            "https://data.scryfall.io/default-cards/default-cards-20240229100618.jsonl.gz?id=1",
        ] {
            source.jsonl_download_uri = url.into();
            assert!(source.newer_than("2024-02-28").is_err());
        }
    }

    #[test]
    fn prices_and_foil_fallbacks_are_independent_in_each_market() {
        let ring = printing("Sol Ring");
        let mut second = ring.clone();
        second["prices"] = json!({"eur":"0.75", "usd":"0.01", "usd_foil":"0.99"});
        second["finishes"] = json!(["foil"]);
        let mut third = ring.clone();
        third["prices"] = json!({"eur":"0.85", "usd_foil":"0.00"});
        let mut unpriced = printing("Plains");
        unpriced["prices"] = json!({"eur":null,"usd":null});
        let mut rows = vec![ring, second, third, unpriced];
        for _ in 0..2 {
            let gz = archive(&rows);
            let prices = read_archive(&gz[..], gz.len() as u64, &Catalog::load()).unwrap();
            assert_eq!(
                prices["Sol Ring"],
                Quote {
                    eur_cents: Some(85),
                    eur_foil: false,
                    usd_cents: Some(99),
                    usd_foil: true
                }
            );
            assert_eq!(prices["Plains"], Quote::default());
            rows.reverse();
        }
        assert_eq!(positive_cents("19.9").unwrap(), Some(1990));
        assert_eq!(positive_cents("0.019").unwrap(), Some(1));
        assert_eq!(positive_cents("0.00").unwrap(), None);
        for bad in ["-3.00", "1.5e9", "42949672.96", "5.xx"] {
            assert!(positive_cents(bad).is_err());
        }
    }

    #[test]
    fn only_exact_names_and_real_paper_cards_are_matched() {
        let mut rows = vec![printing("Delver of Secrets"), printing("sol ring")];
        for (field, invalid) in [
            ("lang", json!("it")),
            ("oversized", json!(true)),
            ("digital", json!(true)),
            ("games", json!(["mtgo"])),
            ("set_type", json!("memorabilia")),
            ("border_color", json!("gold")),
            ("layout", json!("token")),
            ("layout", json!("art_series")),
            ("layout", json!("reversible_card")),
        ] {
            let mut row = printing("Sol Ring");
            row[field] = invalid;
            rows.push(row);
        }
        let gz = archive(&rows);
        assert!(
            read_archive(&gz[..], gz.len() as u64, &Catalog::load())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn truncated_corrupt_or_misreported_archive_is_discarded() {
        let mut gz = archive(&[printing("Sol Ring")]);
        let len = gz.len();
        let catalog = &Catalog::load();
        for size in [len - 1, len + 1] {
            assert!(read_archive(&gz[..], size as u64, catalog).is_err());
        }
        assert!(read_archive(&gz[..len - 1], (len - 1) as u64, catalog).is_err());
        gz[len - 8] ^= 0x80;
        assert!(read_archive(&gz[..], len as u64, catalog).is_err());
    }

    #[test]
    #[ignore = "Downloads the current Scryfall Default Cards bulk archive"]
    fn live_scryfall_prices() -> Result<()> {
        let catalog = Catalog::load();
        let snapshot = fetch("2000-01-01", &catalog)?.unwrap();
        let mut changed = 0;
        for card in catalog.cards() {
            if let Some(q) = snapshot.prices.get(&card.name)
                && (q.eur_cents, q.usd_cents, q.eur_foil, q.usd_foil)
                    != (card.eur_cents, card.usd_cents, card.eur_foil, card.usd_foil)
            {
                if changed < 5 {
                    println!(
                        "{} downloaded {q:?}, bundled EUR {:?}, USD {:?}",
                        card.name, card.eur_cents, card.usd_cents
                    );
                }
                changed += 1;
            }
        }
        println!(
            "{} matched {} of {} cards, {changed} differences from bundled prices",
            snapshot.date,
            snapshot.prices.len(),
            catalog.cards().len()
        );
        assert!(snapshot.prices.len() * 100 >= catalog.cards().len() * 99);
        if snapshot.date == crate::catalog::SNAPSHOT_DATE {
            assert_eq!(changed, 0);
            assert_eq!(snapshot.prices.len(), catalog.cards().len());
        }
        Ok(())
    }
}
