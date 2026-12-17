//! Local deck library and plaintext deck lists.
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use directories::ProjectDirs;
use tempfile::NamedTempFile;

use crate::{catalog::Catalog, deck::Deck};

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
        let lower = name.to_ascii_lowercase();
        let commander = section == Section::Commander
            || ["*cmdr*", "[commander]", "[commander{top}]", "#!commander"]
                .iter()
                .any(|tag| lower.contains(tag));
        // Arena set/collector data, foil markers and deck-site tags follow the name.
        // Keep " // " intact for split and double-faced cards.
        let name = name
            .split(['(', '[', '*', '#'])
            .next()
            .unwrap_or_default()
            .trim();
        let Some(card) = catalog.get(name) else {
            bail!(
                "Line {number}: unknown card “{name}”. Check the English spelling and Commander legality."
            );
        };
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
        };
        save_to(&path, &[deck.clone(), Deck::default()])?;
        let loaded = load_from(&path)?;
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].name, deck.name);
        assert_eq!(loaded[0].commander, deck.commander);
        assert_eq!(loaded[0].cards, deck.cards);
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
            "0 Island",
            "99 Island\n1 Forest",
            "4294967296 Island",
        ] {
            assert!(import(list, &catalog).is_err(), "{list}");
        }
    }
}
