//! Collection counts are pooled by canonical English name across all printings.
use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use csv::{ReaderBuilder, StringRecord, Trim, Writer};
use directories::ProjectDirs;
use tempfile::NamedTempFile;

use crate::{
    catalog::Catalog,
    deck::Deck,
    pricing::{Currency, Estimate},
};

type Counts = BTreeMap<String, u32>;

#[derive(Clone)]
pub struct Inventory {
    path: Option<PathBuf>,
    cards: Counts,
    warning: Option<String>,
    catalog: Catalog,
}

fn canonical(catalog: &Catalog, name: &str) -> String {
    catalog
        .get(name)
        .map_or_else(|| name.to_owned(), |c| c.name.clone())
}

fn read_counts(path: &Path, catalog: &Catalog) -> Result<Counts> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Counts::new()),
        Err(e) => return Err(e.into()),
    };
    let mut cards = Counts::new();
    for (name, count) in serde_json::from_slice::<Counts>(&bytes)? {
        ensure!(
            !name.trim().is_empty() && count > 0,
            "Invalid collection entry."
        );
        // Preserve previously legal cards, even if a newer catalog omits them.
        let qty = cards.entry(canonical(catalog, &name)).or_default();
        *qty = qty
            .checked_add(count)
            .context("Collection quantity overflow.")?;
    }
    Ok(cards)
}

impl Inventory {
    pub fn load() -> Self {
        let path = ProjectDirs::from("com", "Ludgic", "Ludgic Builder")
            .map(|dirs| dirs.data_local_dir().join("collection.json"));
        Self::from_path(path)
    }

    fn from_path(path: Option<PathBuf>) -> Self {
        let catalog = Catalog::load();
        let data = path
            .as_deref()
            .context("Missing data folder.")
            .and_then(|path| read_counts(path, &catalog));
        let (cards, warning) = match data {
            Ok(cards) => (cards, None),
            Err(error) => {
                let file = path
                    .as_deref()
                    .unwrap_or_else(|| Path::new("collection.json"));
                (
                    Counts::new(),
                    Some(format!(
                        "Cannot read {} ({error}). Repair the file and reopen the app.",
                        file.display()
                    )),
                )
            }
        };
        Self {
            cards,
            warning,
            path,
            catalog,
        }
    }

    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    pub fn cards(&self) -> &Counts {
        &self.cards
    }

    /// Prices must come from the current market, which can refresh independently
    /// of the catalog used to resolve old aliases.
    pub fn estimate(&self, market: &Catalog, currency: Currency) -> Estimate {
        let mut estimate = Estimate::default();
        for (name, &copies) in &self.cards {
            match market.get(name).and_then(|card| currency.price(card)) {
                Some(cents) => {
                    estimate.known_cents = estimate
                        .known_cents
                        .saturating_add(u64::from(cents) * u64::from(copies))
                }
                None => estimate.missing = estimate.missing.saturating_add(copies),
            }
        }
        estimate
    }

    pub fn count(&self, name: &str) -> u32 {
        if self.cards.is_empty() {
            return 0;
        }
        self.cards
            .get(name)
            .copied()
            .or_else(|| {
                self.catalog
                    .get(name)
                    .and_then(|card| self.cards.get(&card.name))
                    .copied()
            })
            .unwrap_or(0)
    }

    fn persist(&mut self, cards: Counts) -> Result<()> {
        let path = self.path.as_deref().context("Missing data folder.")?;
        let dir = path.parent().context("Missing collection folder.")?;
        fs::create_dir_all(dir)?;
        // Refuse to replace a damaged file or a newer collection written by another window.
        ensure!(
            self.warning.is_none() && read_counts(path, &self.catalog)? == self.cards,
            "The collection on disk changed or could not be read. Reopen the app before editing."
        );
        let mut temp = NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut temp, &cards)?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        self.cards = cards;
        Ok(())
    }

    pub fn change(&mut self, name: &str, delta: i32) -> Result<(), String> {
        let name = canonical(&self.catalog, name);
        if !self.cards.contains_key(&name) && self.catalog.get(&name).is_none() {
            return Err("That card is outside the Commander catalog.".into());
        }
        let count = self
            .count(&name)
            .checked_add_signed(delta)
            .ok_or("Quantity is outside the supported range.")?;
        let mut next = self.cards.clone();
        if count == 0 {
            next.remove(&name);
        } else {
            next.insert(name, count);
        }
        self.persist(next)
            .map_err(|e| format!("Could not save your collection. {e}"))
    }

    pub fn apply(&mut self, draft: &Import, add: bool) -> Result<(), String> {
        if draft.cards.is_empty() {
            return Err("No matching cards to import.".into());
        }
        let mut next = self.cards.clone();
        for (name, &count) in &draft.cards {
            let previous = if add { self.count(name) } else { 0 };
            let count = previous
                .checked_add(count)
                .ok_or_else(|| format!("Too many copies of {name}."))?;
            next.insert(name.clone(), count);
        }
        self.persist(next)
            .map_err(|e| format!("Could not save your collection. {e}"))
    }

    pub fn export(&self) -> Result<String> {
        let mut writer = Writer::from_writer(Vec::new());
        writer.write_record(["Name", "Quantity"])?;
        for (name, qty) in &self.cards {
            writer.write_record([name, &qty.to_string()])?;
        }
        Ok(String::from_utf8(writer.into_inner()?)?)
    }

    /// Include the commander and merge front-face aliases from older saved lists.
    pub fn required(&self, deck: &Deck) -> Counts {
        let mut cards = Counts::new();
        if !deck.commander.is_empty() {
            cards.insert(canonical(&self.catalog, &deck.commander), 1);
        }
        for (name, qty) in &deck.cards {
            let required = cards.entry(canonical(&self.catalog, name)).or_default();
            *required = required.saturating_add(*qty);
        }
        cards
    }

    pub fn missing(&self, deck: &Deck) -> Deck {
        let mut cards = self.required(deck);
        for (name, need) in &mut cards {
            *need = need.saturating_sub(self.count(name));
        }
        let mut commander = String::new();
        if !deck.commander.is_empty() && self.count(&deck.commander) == 0 {
            commander = canonical(&self.catalog, &deck.commander);
            // Reserve the first copy for the command zone.
            if let Some(qty) = cards.get_mut(&commander) {
                *qty = qty.saturating_sub(1);
            }
        }
        cards.retain(|_, qty| *qty > 0);
        Deck {
            commander,
            cards,
            name: deck.name.clone(),
            currency: deck.currency,
            budget_cents: deck.budget_cents,
            ..Default::default()
        }
    }

    pub fn shopping_list(&self, deck: &Deck) -> String {
        self.required(&self.missing(deck))
            .into_iter()
            .map(|(name, n)| format!("{n} {name}\n"))
            .collect()
    }
}

#[derive(Default)]
pub struct Import {
    pub cards: Counts,
    pub merged: usize,
    pub skipped: Vec<String>,
}

impl Import {
    pub fn parse(text: &str, catalog: &Catalog) -> Self {
        let text = text.trim_start_matches('\u{feff}').trim();
        let mut result = Self::default();
        if let Some((separator, name, quantity, headers)) = columns(text) {
            let mut reader = ReaderBuilder::new()
                .delimiter(separator)
                .has_headers(headers)
                .trim(Trim::All)
                .from_reader(text.as_bytes());
            for (index, record) in reader.records().enumerate() {
                let line = index + 1 + usize::from(headers);
                match record {
                    Ok(record) if record.len() > name.max(quantity) => {
                        result.insert(catalog, line, &record[name], &record[quantity])
                    }
                    _ => result
                        .skipped
                        .push(format!("Row {line} · Check the number of CSV columns.")),
                }
            }
        } else {
            for (index, raw) in text.lines().enumerate() {
                let line = raw.trim();
                if line.is_empty() || line.starts_with("//") || line.starts_with('#') {
                    continue;
                }
                let section = line
                    .trim_end_matches(':')
                    .trim_matches(['[', ']'])
                    .to_ascii_lowercase();
                if matches!(
                    section.as_str(),
                    "commander"
                        | "commanders"
                        | "deck"
                        | "main"
                        | "maindeck"
                        | "mainboard"
                        | "main deck"
                        | "sideboard"
                        | "lands"
                        | "creatures"
                        | "instants"
                        | "artifacts"
                        | "sorceries"
                        | "enchantments"
                        | "planeswalkers"
                        | "battles"
                ) {
                    continue;
                }
                let (qty, name) = line
                    .split_once(char::is_whitespace)
                    .and_then(|(token, rest)| {
                        let digits = token.strip_suffix(['x', 'X']).unwrap_or(token);
                        (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
                            .then_some((digits, rest.trim()))
                    })
                    .unwrap_or(("1", line));
                result.insert(catalog, index + 1, name, qty);
            }
        }
        result
    }

    fn insert(&mut self, catalog: &Catalog, row: usize, name: &str, qty: &str) {
        let Some(count) = qty.parse::<u32>().ok().filter(|n| *n > 0) else {
            self.skipped
                .push(format!("Row {row} · Use a positive whole quantity."));
            return;
        };
        let name = name.trim();
        // Keep punctuation in names intact before dropping set, foil or deck annotations.
        let found = std::iter::once(name)
            .chain(
                name.rmatch_indices(['(', '[', '*', '#'])
                    .map(|(idx, _)| name[..idx].trim_end()),
            )
            .find_map(|s| catalog.get(s));
        let Some(card) = found else {
            self.skipped.push(format!(
                "Row {row} · Unknown card “{}”",
                name.chars().take(90).collect::<String>()
            ));
            return;
        };
        let copies = self.cards.entry(card.name.clone()).or_default();
        if let Some(sum) = copies.checked_add(count) {
            self.merged += usize::from(*copies != 0);
            *copies = sum;
        } else {
            self.skipped
                .push(format!("Row {row} · Too many copies of {}.", card.name));
        }
    }
}

fn columns(text: &str) -> Option<(u8, usize, usize, bool)> {
    let first = text.lines().next()?;
    for separator in [b'\t', b';', b','] {
        if !first.as_bytes().contains(&separator) {
            continue;
        }
        let mut fields = StringRecord::new();
        let mut reader = ReaderBuilder::new()
            .delimiter(separator)
            .has_headers(false)
            .trim(Trim::All)
            .from_reader(first.as_bytes());
        if reader.read_record(&mut fields).ok() != Some(true) {
            continue;
        }
        let find = |headers: &[&str]| {
            fields
                .iter()
                .position(|v| headers.iter().any(|h| v.eq_ignore_ascii_case(h)))
        };
        if let (Some(name), Some(qty)) = (
            find(&["name", "card name", "card", "cardname", "product name"]),
            find(&[
                "count",
                "quantity",
                "qty",
                "amount",
                "owned",
                "total quantity",
                "copies",
            ]),
        ) {
            return Some((separator, name, qty, true));
        }
        // Pasting two columns directly from a spreadsheet often leaves out the header.
        if fields.len() == 2 {
            let numeric =
                |i: usize| !fields[i].is_empty() && fields[i].bytes().all(|b| b.is_ascii_digit());
            match (numeric(0), numeric(1)) {
                (true, false) => return Some((separator, 1, 0, false)),
                (false, true) => return Some((separator, 0, 1, false)),
                _ => {}
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pricing::{self, Currency};

    #[test]
    fn generator_prices_only_unowned_copies_without_changing_market_values() {
        let catalog = Catalog::load();
        let mut inventory = Inventory::from_path(None);
        let mut draft = Deck {
            commander: "Kangee, Sky Warden".into(),
            budget_cents: Some(3500),
            ..Default::default()
        };
        let full = crate::generate::complete(&draft, &catalog).unwrap();
        inventory.cards = inventory.required(&full);
        let full_price = pricing::estimate(&full, &catalog);
        draft.budget_cents = Some(0);
        let stocked =
            crate::autobuild::build_with_inventory(&draft, &catalog, 0, Some(&inventory)).unwrap();
        assert_eq!(stocked.count(), 100);
        assert!(stocked.issues(&catalog).is_empty());
        assert_eq!(inventory.missing(&stocked).count(), 0);
        assert_eq!(pricing::estimate(&stocked, &catalog), full_price);
        assert!(crate::autobuild::build(&draft, &catalog, 0).is_err());
        let land = full.cards.iter().find(|(_, n)| **n > 2).unwrap().0.clone();
        let price = u64::from(full.currency.price(catalog.get(&land).unwrap()).unwrap());
        *inventory.cards.get_mut(&land).unwrap() -= 2;
        let mut draft = full;
        draft.remove(&land);
        draft.budget_cents = Some(price);
        assert!(
            crate::generate::complete_with_inventory(&draft, &catalog, Some(&inventory)).is_err()
        );
        draft.budget_cents = Some(price * 2);
        let repaired =
            crate::generate::complete_with_inventory(&draft, &catalog, Some(&inventory)).unwrap();
        let missing = inventory.missing(&repaired);
        assert_eq!(missing.count(), 2);
        assert_eq!(pricing::estimate(&missing, &catalog).known_cents, price * 2);
    }

    #[test]
    fn collection_budget_keeps_owned_commander_and_prices_new_spells() {
        let catalog = Catalog::load();
        let mut stock = Inventory::from_path(None);
        stock.cards.insert("Kangee, Sky Warden".into(), 1);
        stock.cards.insert("Island".into(), 5);
        for currency in [Currency::Eur, Currency::Usd] {
            let draft = Deck {
                currency,
                budget_cents: Some(2000),
                ..Default::default()
            };
            let deck =
                crate::autobuild::build_with_inventory(&draft, &catalog, 0, Some(&stock)).unwrap();
            assert_eq!(deck.commander, "Kangee, Sky Warden");
            assert!(deck.issues(&catalog).is_empty());
            let missing = stock.missing(&deck);
            let budget = pricing::estimate(&missing, &catalog);
            assert!(budget.known_cents <= 2000 && budget.missing == 0);
            assert!(pricing::estimate(&deck, &catalog).known_cents > budget.known_cents);
        }
    }

    #[test]
    fn csv_uses_quantity_columns_and_preserves_quoted_names() {
        let catalog = &Catalog::load();
        let moxfield = Import::parse(
            "\u{feff}\"Count\",\"Tradelist Count\",\"Name\",\"Edition\",\"Tags\"\r\n\
             3,1,\"Aesi, Tyrant of Gyre Strait\",CMR,\"rare, blue\"\r\n\
             2,0,\"Aesi, Tyrant of Gyre Strait\",CMR,\"line 1\nline 2\"\r\n\
             1,1,Mountain,M21,\"\"\r\n",
            catalog,
        );
        assert!(moxfield.skipped.is_empty());
        assert_eq!(moxfield.cards["Aesi, Tyrant of Gyre Strait"], 5);
        assert_eq!(moxfield.cards["Mountain"], 1);
        assert_eq!(moxfield.merged, 1);
        for delimiter in [",", ";", "\t"] {
            let input = "Name,Set code,Foil,Rarity,Quantity,ManaBox ID\n\
                         Sol Ring,CMR,foil,uncommon,2,77\n\
                         SOL RING,CMR,normal,uncommon,3,77\n";
            let manabox = Import::parse(&input.replace(',', delimiter), catalog);
            assert!(manabox.skipped.is_empty());
            assert_eq!(manabox.merged, 1);
            assert_eq!(manabox.cards["Sol Ring"], 5);
        }
    }

    #[test]
    fn pasted_spreadsheet_columns_work_without_headers_in_either_order() {
        let catalog = Catalog::load();
        for input in [
            "Forest\t8\nSol Ring\t1",
            "8,Forest\n1,Sol Ring",
            "8;Forest\n1;Sol Ring",
        ] {
            let import = Import::parse(input, &catalog);
            assert!(import.skipped.is_empty());
            assert_eq!(import.cards["Forest"], 8);
            assert_eq!(import.cards["Sol Ring"], 1);
        }
        let plain = Import::parse("Aesi, Tyrant of Gyre Strait\n4 Forest", &catalog);
        assert_eq!(plain.cards["Aesi, Tyrant of Gyre Strait"], 1);
        assert_eq!(plain.cards["Forest"], 4);
    }

    #[test]
    fn plain_text_accepts_deck_headers_and_quantities_beyond_a_single_deck() {
        let catalog = &Catalog::load();
        let input = "// Name: Deck\nCommander\n1 Valki, God of Lies [Commander]\n\n\
                     [Deck]\n132x Plains (M21) 260\n1X Sol Ring *F*\n\
                     2 Valki, God of Lies // Tibalt, Cosmic Impostor\nSol Ring\n";
        let import = Import::parse(input, catalog);
        assert_eq!(
            import.cards["Valki, God of Lies // Tibalt, Cosmic Impostor"],
            3
        );
        assert_eq!(import.cards["Sol Ring"], 2);
        assert_eq!(import.cards["Plains"], 132);
        assert!(import.skipped.is_empty());
        assert_eq!(import.merged, 2);
    }

    #[test]
    fn malformed_rows_are_reported_without_invalidating_other_cards() {
        let import = Import::parse(
            "Name,Qty\nUnknown,4\nForest,-2\nIsland,0\nIsland,4294967296\nForest,1,extra\n\
             Mountain,4294967295\nMountain,3\nSol Ring,1\n",
            &Catalog::load(),
        );
        assert_eq!(import.cards.len(), 2);
        assert_eq!(import.cards["Mountain"], u32::MAX);
        assert_eq!(import.cards["Sol Ring"], 1);
        assert_eq!(import.skipped.len(), 6);
    }

    #[test]
    fn import_previews_and_csv_round_trip_leave_unrelated_copies_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("local/collection.json");
        let mut inventory = Inventory::from_path(Some(path.clone()));
        inventory.change("Sol Ring", 2).unwrap();
        inventory.change("forest", 1).unwrap();
        let draft = Import::parse(
            "3 Sol Ring\n1 Aesi, Tyrant of Gyre Strait",
            &Catalog::load(),
        );
        assert_eq!(inventory.count("Sol Ring"), 2);
        inventory.apply(&draft, true).unwrap();
        assert_eq!(inventory.count("Sol Ring"), 5);
        inventory.apply(&draft, false).unwrap();
        inventory.apply(&draft, false).unwrap();
        assert_eq!(inventory.count("Sol Ring"), 3);
        assert_eq!(inventory.count("Forest"), 1);
        let copy = Inventory::from_path(Some(path));
        assert_eq!(copy.cards, inventory.cards);
        let export = copy.export().unwrap();
        let parsed = Import::parse(&export, &Catalog::load());
        assert_eq!(copy.cards, parsed.cards);
        assert!(parsed.skipped.is_empty());
        inventory.change("Forest", -1).unwrap();
        assert!(!inventory.cards.contains_key("Forest"));
        assert!(inventory.change("Forest", -1).is_err());
    }

    #[test]
    fn inventory_estimate_uses_fresh_market_data_and_counts_missing_copies() {
        use crate::updates::{Quote, Snapshot};
        let dir = tempfile::tempdir().unwrap();
        let mut inv = Inventory::from_path(Some(dir.path().join("collection.json")));
        inv.change("Forest", 8).unwrap();
        inv.change("Sol Ring", 2).unwrap();
        let mut prices = Snapshot::default();
        prices.prices.insert(
            "Forest".into(),
            Quote {
                eur_cents: Some(10),
                usd_cents: Some(6),
                ..Default::default()
            },
        );
        let market = Catalog::load().repriced(&prices);
        assert_eq!(
            inv.estimate(&market, Currency::Eur),
            Estimate {
                known_cents: 80,
                missing: 2
            }
        );
        assert_eq!(
            inv.estimate(&market, Currency::Usd),
            Estimate {
                known_cents: 48,
                missing: 2
            }
        );
    }

    #[test]
    fn invalid_or_stale_collections_survive_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("collection.json");
        for bad in ["not json", r#"{"Forest":-1}"#, r#"{"Forest":0}"#] {
            fs::write(&path, bad).unwrap();
            let mut inv = Inventory::from_path(Some(path.clone()));
            assert!(inv.warning().is_some());
            assert!(inv.change("Forest", 1).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), bad);
            assert!(inv.cards.is_empty());
        }
        fs::write(&path, r#"{"Forest":1}"#).unwrap();
        let mut stale = Inventory::from_path(Some(path.clone()));
        fs::write(&path, r#"{"Forest":4}"#).unwrap();
        assert!(stale.change("Forest", 1).is_err());
        assert_eq!(stale.count("Forest"), 1);
        assert_eq!(Inventory::from_path(Some(path)).count("Forest"), 4);
    }

    #[test]
    fn missing_copies_use_the_deck_market_and_consume_each_owned_copy_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut inv = Inventory::from_path(Some(dir.path().join("collection.json")));
        let hero = "Valki, God of Lies";
        let full = "Valki, God of Lies // Tibalt, Cosmic Impostor";
        let deck = Deck {
            commander: hero.into(),
            cards: [
                ("Swamp".into(), 12),
                ("Sol Ring".into(), 1),
                (full.into(), 1),
            ]
            .into(),
            currency: Currency::Usd,
            ..Default::default()
        };
        assert_eq!(inv.missing(&deck).count(), 15);
        assert_eq!(inv.missing(&deck).commander, full);
        inv.change("swamp", 7).unwrap();
        inv.change("Sol Ring", 3).unwrap();
        inv.change(hero, 1).unwrap();
        let missing = inv.missing(&deck);
        assert!(missing.commander.is_empty());
        assert_eq!(missing.cards[full], 1);
        assert_eq!(missing.count(), 6);
        assert_eq!(missing.currency, Currency::Usd);
        assert_eq!(inv.shopping_list(&deck), format!("5 Swamp\n1 {full}\n"));
        inv.change(full, 1).unwrap();
        let catalog = Catalog::load();
        let price = pricing::estimate(&inv.missing(&deck), &catalog);
        assert_eq!(price.missing, 0);
        assert_eq!(
            price.known_cents,
            5 * u64::from(catalog.get("Swamp").unwrap().usd_cents.unwrap())
        );
        inv.change("Swamp", 5).unwrap();
        assert!(inv.shopping_list(&deck).is_empty());
        assert_eq!(deck.count(), 15);
    }
}
