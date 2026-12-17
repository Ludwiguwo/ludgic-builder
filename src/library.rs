//! Local deck library and plaintext deck lists.
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use directories::ProjectDirs;
use tempfile::NamedTempFile;

use crate::{
    catalog::Catalog,
    deck::Deck,
    pricing::{Currency, parse_budget},
};

fn library_path() -> Result<PathBuf> {
    let dirs = ProjectDirs::from("com", "Ludgic", "Ludgic Builder")
        .context("Could not locate the local application data folder.")?;
    Ok(dirs.data_local_dir().join("decks.json"))
}

pub fn load() -> Result<Vec<Deck>> {
    load_from(&library_path()?)
}

fn load_from(path: &Path) -> Result<Vec<Deck>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err).with_context(|| format!("Cannot read {}", path.display())),
    };
    serde_json::from_slice(&bytes).map_err(|err| {
        anyhow::anyhow!(
            "Invalid deck library at {} ({err}). Repair or move this file before saving.",
            path.display()
        )
    })
}

pub fn save(decks: &[Deck]) -> Result<()> {
    save_to(&library_path()?, decks)
}

fn save_to(path: &Path, decks: &[Deck]) -> Result<()> {
    // Even if startup recovered with an empty library, keep a damaged original intact.
    load_from(path)?;
    let dir = path.parent().context("Missing deck library folder.")?;
    fs::create_dir_all(dir).with_context(|| format!("Cannot create {}", dir.display()))?;
    // Keep the temporary file on the same filesystem for atomic replacement.
    let mut temp = NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut temp, decks)?;
    temp.as_file().sync_all()?;
    temp.persist(path)
        .with_context(|| format!("Cannot replace {}", path.display()))?;
    Ok(())
}

pub fn export(deck: &Deck) -> String {
    let mut text = String::new();
    if !deck.name.is_empty() {
        let title = deck.name.replace(['\r', '\n'], " ");
        text.push_str(&format!("// Name: {title}\n"));
    }
    if deck.budget_cents.is_some() || deck.currency != Currency::default() {
        text.push_str(&format!("// Currency: {}\n", deck.currency.code()));
    }
    if let Some(cents) = deck.budget_cents {
        text.push_str(&format!("// Budget: {}.{:02}\n", cents / 100, cents % 100));
    }
    if !deck.commander.is_empty() {
        text.push_str(&format!("Commander\n1 {}\n\n", deck.commander));
    }
    text.push_str("Deck\n");
    for (name, count) in &deck.cards {
        text.push_str(&format!("{count} {name}\n"));
    }
    text
}

#[derive(PartialEq)]
enum Section {
    Deck,
    Commander,
    Ignore,
}

fn section_header(heading: &str) -> Option<Section> {
    let heading = heading.trim_end_matches(':').trim_matches(['[', ']']);
    let label = heading.split_once(" (").map_or(heading, |(label, _)| label);
    match label.trim().to_ascii_lowercase().as_str() {
        "commander" | "commanders" | "command zone" => Some(Section::Commander),
        "deck" | "main" | "maindeck" | "mainboard" | "main deck" | "creatures" | "artifacts"
        | "enchantments" | "instants" | "sorceries" | "planeswalkers" | "lands" | "battles" => {
            Some(Section::Deck)
        }
        "sideboard" | "maybeboard" | "considering" | "companion" | "tokens" => {
            Some(Section::Ignore)
        }
        _ => None,
    }
}

fn quantity_and_name(line: &str, number: usize) -> Result<(u32, &str)> {
    let Some((token, name)) = line.split_once(char::is_whitespace) else {
        return Ok((1, line));
    };
    let digits = token.strip_suffix(['x', 'X']).unwrap_or(token);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Ok((1, line));
    }
    let count = digits
        .parse::<u32>()
        .with_context(|| format!("Line {number}: invalid quantity {token}."))?;
    ensure!(count > 0, "Line {number}: quantity must be positive.");
    Ok((count, name.trim_start()))
}

// Try the full name first. A set code, foil marker or deck tag can follow
// a card that itself contains punctuation, so prefer the longest known name.
fn card_name_candidates(input: &str) -> impl Iterator<Item = &str> {
    std::iter::once(input).chain(
        input
            .rmatch_indices(['(', '[', '*', '#'])
            .map(|(index, _)| input[..index].trim_end()),
    )
}

/// Import a draft. Only explicitly marked commanders go in the command zone.
/// The editor reports color identity, singleton and completion issues.
pub fn import(text: &str, catalog: &Catalog) -> Result<Deck> {
    let mut deck = Deck {
        name: "Imported deck".into(),
        ..Deck::default()
    };
    let mut section = Section::Deck;
    let mut total = 0;
    for (index, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let number = index + 1;
        let line = raw.trim();
        let comment = line.strip_prefix("//").or_else(|| line.strip_prefix('#'));
        let heading = comment.unwrap_or(line).trim();
        if let Some(next) = section_header(heading) {
            section = next;
            continue;
        }
        let line = match heading.split_once(':') {
            Some((label, value))
                if comment.is_some() && label.trim().eq_ignore_ascii_case("currency") =>
            {
                deck.currency = match value.trim().to_ascii_uppercase().as_str() {
                    "EUR" => Currency::Eur,
                    "USD" => Currency::Usd,
                    _ => bail!("Line {number}: currency must be EUR or USD."),
                };
                continue;
            }
            Some((label, value))
                if comment.is_some() && label.trim().eq_ignore_ascii_case("budget") =>
            {
                deck.budget_cents = parse_budget(value.trim())
                    .map_err(|error| anyhow::anyhow!("Line {number}: {error}"))?;
                continue;
            }
            Some((label, value)) if label.trim().eq_ignore_ascii_case("commander") => {
                section = Section::Commander;
                value.trim()
            }
            Some((label, value))
                if matches!(
                    label.trim().to_ascii_lowercase().as_str(),
                    "name" | "deck name" | "title"
                ) =>
            {
                deck.name = value.trim().to_owned();
                continue;
            }
            _ if comment.is_some() || line.is_empty() || section == Section::Ignore => continue,
            _ => line,
        };

        let (count, name) = quantity_and_name(line, number)?;
        let Some((card, annotations)) = card_name_candidates(name).find_map(|candidate| {
            catalog
                .get(candidate)
                .map(|card| (card, &name[candidate.len()..]))
        }) else {
            bail!(
                "Line {number}: unknown card “{name}”. Check the English spelling and Commander legality."
            );
        };
        let lower = annotations.to_ascii_lowercase();
        let commander = section == Section::Commander
            || ["*cmdr*", "[commander]", "[commander{top}]", "#!commander"]
                .iter()
                .any(|tag| lower.contains(tag));
        if commander {
            ensure!(
                count == 1 && deck.commander.is_empty(),
                "Line {number}: only one commander is supported."
            );
            ensure!(
                card.commander,
                "Line {number}: {} cannot be a commander.",
                card.name
            );
            deck.commander = card.name.clone();
            section = Section::Deck;
        } else {
            ensure!(
                count <= 99 - total,
                "Line {number}: the deck can contain at most 99 cards outside the command zone. Mark your commander with a Commander heading."
            );
            total += count;
            *deck.cards.entry(card.name.clone()).or_default() += count;
        }
    }
    ensure!(
        !deck.cards.is_empty() || !deck.commander.is_empty(),
        "No cards found. Enter one card per line, for example 1 Sol Ring."
    );
    Ok(deck)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_library_and_atomic_replacement() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("local/decks.json");
        assert!(load_from(&path)?.is_empty());
        let deck = Deck {
            name: "Éowyn's list".into(),
            commander: "Éowyn, Shieldmaiden".into(),
            cards: [("Island".into(), 5)].into(),
            budget_cents: Some(12_505),
            currency: Currency::Usd,
            ..Deck::default()
        };
        save_to(&path, &[deck.clone(), Deck::default()])?;
        let loaded = load_from(&path)?;
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].name, deck.name);
        assert_eq!(loaded[0].commander, deck.commander);
        assert_eq!(loaded[0].cards, deck.cards);
        assert_eq!(loaded[0].budget_cents, deck.budget_cents);
        assert_eq!(loaded[0].currency, deck.currency);
        save_to(&path, &[])?;
        assert!(load_from(&path)?.is_empty());
        assert_eq!(fs::read_dir(path.parent().unwrap())?.count(), 1);
        Ok(())
    }

    #[test]
    fn corrupt_library_survives_load_and_save_attempts() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("decks.json");
        for bad in ["", "[{}", "[{\"name\":\"unfinished\"}]", "null"] {
            fs::write(&path, bad)?;
            assert!(load_from(&path).is_err());
            assert!(save_to(&path, &[]).is_err());
            assert_eq!(fs::read_to_string(&path)?, bad);
        }
        Ok(())
    }

    #[test]
    fn libraries_predating_budgets_load_with_euros_and_no_limit() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("decks.json");
        fs::write(
            &path,
            r#"[{"name":"Old list","commander":"Teysa Karlov","cards":{"Plains":2}}]"#,
        )?;
        let decks = load_from(&path)?;
        assert_eq!(decks[0].currency, Currency::Eur);
        assert_eq!(decks[0].budget_cents, None);
        assert_eq!(decks[0].cards["Plains"], 2);
        Ok(())
    }

    #[test]
    fn clipboard_preserves_budget_cents_and_currency_independently() -> Result<()> {
        let catalog = Catalog::load();
        let mut deck = import("1 Sol Ring", &catalog)?;
        for currency in [Currency::Eur, Currency::Usd] {
            deck.currency = currency;
            for budget in [
                None,
                Some(0),
                Some(1),
                Some(12_505),
                Some(10_000),
                Some(u64::MAX),
            ] {
                deck.budget_cents = budget;
                let text = export(&deck);
                assert_eq!(text.contains("// Budget:"), budget.is_some());
                assert_eq!(
                    text.contains("// Currency:"),
                    budget.is_some() || currency == Currency::Usd
                );
                if budget == Some(12_505) {
                    assert!(text.contains("// Budget: 125.05\n"));
                }
                let restored = import(&text, &catalog)?;
                assert_eq!(restored.currency, currency);
                assert_eq!(restored.budget_cents, budget);
            }
        }
        Ok(())
    }

    #[test]
    fn punctuation_inside_a_name_takes_precedence_over_tags() {
        let name = "Test *Card* (Special)";
        let line = format!("{name} (ABC) 42 *F* [Commander]");
        let matched = card_name_candidates(&line)
            .find(|&candidate| [name, "Test *Card*", "Test"].contains(&candidate));
        assert_eq!(matched, Some(name));
    }

    #[test]
    fn every_catalog_name_round_trips_and_front_faces_import_with_annotations() -> Result<()> {
        let catalog = Catalog::load();
        for chunk in catalog.cards().chunks(99) {
            let deck = Deck {
                cards: chunk.iter().map(|card| (card.name.clone(), 1)).collect(),
                ..Deck::default()
            };
            assert_eq!(import(&export(&deck), &catalog)?.cards, deck.cards);
            for card in chunk {
                if let Some((front, _)) = card.name.split_once(" // ") {
                    let line = format!("1x {front} (SET) 42 *F*");
                    assert_eq!(import(&line, &catalog)?.cards[&card.name], 1);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn annotated_list_round_trips() -> Result<()> {
        let catalog = Catalog::load();
        let deck = import(
            "\u{feff}// Name: Fire & Ice [Draft]\r\n[COMMANDER]\r\n1 the ur-dragon (C17) 48\r\n\
            \nDeck:\n1x sol ring (CMM) 396 *F*\n2 Island [M21:265]\n3 island\nFire // Ice\n\
            Sideboard\n1 Forest",
            &catalog,
        )?;
        assert_eq!(deck.name, "Fire & Ice [Draft]");
        assert_eq!(deck.commander, "The Ur-Dragon");
        assert_eq!(deck.cards.len(), 3);
        assert_eq!(deck.cards["Sol Ring"], 1);
        assert_eq!(deck.cards["Island"], 5);
        assert_eq!(deck.cards["Fire // Ice"], 1);
        let text = export(&deck);
        assert_eq!(export(&import(&text, &catalog)?), text);
        Ok(())
    }

    #[test]
    fn plain_lines_and_commander_markers() -> Result<()> {
        let catalog = Catalog::load();
        let draft = import("1 Teysa Karlov\n1 Sol Ring", &catalog)?;
        assert!(draft.commander.is_empty());
        assert_eq!(draft.cards["Teysa Karlov"], 1);
        for line in [
            "Commander: Teysa Karlov",
            "// Commander: 1 Teysa Karlov (RNA) 212",
            "1 Teysa Karlov *CMDR*",
            "1 Teysa Karlov [Commander]",
        ] {
            let deck = import(line, &catalog)?;
            assert_eq!(deck.commander, "Teysa Karlov");
            assert!(deck.cards.is_empty());
        }
        Ok(())
    }

    #[test]
    fn reports_bad_lines_without_returning_a_partial_deck() {
        let catalog = Catalog::load();
        let err = import("1 Island\n1 Made Up Card (XYZ) 7", &catalog)
            .unwrap_err()
            .to_string();
        assert!(err.contains("Line 2") && err.contains("Made Up Card"));
        for list in [
            "",
            "Deck\n",
            "Commander\n1 Sol Ring",
            "2 Teysa Karlov *CMDR*",
            "Commander: Teysa Karlov\nCommander: The Ur-Dragon",
            "// Currency: GBP\n1 Island",
            "// Budget: many\n1 Forest",
            "0 Island",
            "99 Island\n1 Forest",
            "4294967296 Island",
        ] {
            assert!(import(list, &catalog).is_err(), "{list}");
        }
    }
}
