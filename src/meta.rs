//! A dated selection of multiplayer cEDH tournament winners, separate from
//! the casual recipes. Each source links to both a published list and result.
//! Only names have been normalized (e.g. split cards use both face names).
use crate::recommended::Recipe;

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub recipe: Recipe,
    pub event: &'static str,
    pub date: &'static str,
    pub place: &'static str,
    pub pilot: &'static str,
    pub url: &'static str,
}

pub const META: &[Entry] = &[
    Entry {
        recipe: Recipe {
            title: "Sisay Breach",
            commander: "Sisay, Weatherlight Captain",
            archetype: "Five-color combo",
            description: "Use Sisay to find legendary support. Underworld Breach lets you replay Lion's Eye Diamond and Brain Freeze from the graveyard.",
            cards: include_str!("../assets/meta/sisay.txt"),
        },
        event: "GRINDHAIN I – Day 2",
        date: "2026-12-13",
        place: "1st of 38",
        pilot: "Linus [INTIM]",
        url: "https://drawstepdaily.com/cedh-deck.php?id=94975",
    },
    Entry {
        recipe: Recipe {
            title: "Tasigur Pact",
            commander: "Tasigur, the Golden Fang",
            archetype: "Graveyard control",
            description: "Delve to cast Tasigur cheaply. When Thassa's Oracle enters, exile your library with Tainted Pact before the trigger resolves.",
            cards: include_str!("../assets/meta/tasigur.txt"),
        },
        event: "Tabletop Tavern – Duel for a Dual cEDH",
        date: "2026-12-12",
        place: "1st of 80",
        pilot: "Pickle_poltergeist [PUSH]",
        url: "https://drawstepdaily.com/cedh-deck.php?id=95915",
    },
    Entry {
        recipe: Recipe {
            title: "Tayam Recursion",
            commander: "Tayam, Luminous Enigma",
            archetype: "Creature recursion",
            description: "Slow the table with Archon of Emeria. Spend vigilance counters and Devoted Druid's −1/−1 counters to bring cheap permanents back with Tayam.",
            cards: include_str!("../assets/meta/tayam.txt"),
        },
        event: "Turbulent cEDH Clash for Cradle",
        date: "2026-12-12",
        place: "1st of 77",
        pilot: "Erik Carbonell [Monolith]",
        url: "https://drawstepdaily.com/cedh-deck.php?id=96044",
    },
    Entry {
        recipe: Recipe {
            title: "Talion Control",
            commander: "Talion, the Kindly Lord",
            archetype: "Control and storm",
            description: "Draw cards from opposing spells with Talion. Recast cheap artifacts with Hullbreaker Horror to copy Brain Freeze enough times to mill the table.",
            cards: include_str!("../assets/meta/talion.txt"),
        },
        event: "Jingle Jangle cEDH Tournament",
        date: "2026-12-12",
        place: "1st of 75",
        pilot: "Sean McClain",
        url: "https://drawstepdaily.com/cedh-deck.php?id=95628",
    },
    Entry {
        recipe: Recipe {
            title: "Kinnan Monolith",
            commander: "Kinnan, Bonder Prodigy",
            archetype: "Infinite mana",
            description: "With Kinnan out, Basalt Monolith taps for four and untaps for three. Spend the surplus on Thrasios to work through your library.",
            cards: include_str!("../assets/meta/kinnan.txt"),
        },
        event: "Knickerbocker Cup – Doom cEDH",
        date: "2026-12-05",
        place: "1st of 72",
        pilot: "Luna Boland [NAUS]",
        url: "https://drawstepdaily.com/cedh-deck.php?id=92608",
    },
    Entry {
        recipe: Recipe {
            title: "Rocco Food Chain",
            commander: "Rocco, Cabaretti Caterer",
            archetype: "Food Chain combo",
            description: "Fetch Squee with Rocco. Exile Squee to Food Chain and recast him repeatedly to deal damage with Defiler of Instinct.",
            cards: include_str!("../assets/meta/rocco.txt"),
        },
        event: "Sparky's Need for cEDH 3K",
        date: "2026-11-28",
        place: "1st of 87",
        pilot: "Ian Losch",
        url: "https://drawstepdaily.com/cedh-deck.php?id=88975",
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog::Catalog, library};
    use std::collections::HashSet;

    #[test]
    fn tournament_lists_are_legal_canonical_and_exportable() {
        let catalog = &Catalog::load();
        for entry in META {
            let deck = entry.recipe.deck();
            assert_eq!(
                deck.cards.len(),
                entry.recipe.cards.lines().count(),
                "{}",
                deck.name
            );
            assert_eq!(deck.count(), 100, "{}", deck.name);
            let issues = deck.issues(catalog);
            assert!(issues.is_empty(), "{}: {issues:?}", deck.name);
            for name in deck.cards.keys().chain(std::iter::once(&deck.commander)) {
                assert_eq!(&catalog.get(name).unwrap().name, name);
            }
            let copy = library::import(&library::export(&deck), catalog).unwrap();
            assert_eq!(copy.commander, deck.commander);
            assert_eq!(copy.cards, deck.cards);
        }
    }

    #[test]
    fn every_tournament_result_has_an_attributed_source_and_date() {
        let mut sources = HashSet::new();
        for entry in META {
            assert!(sources.insert(entry.url));
            assert!(entry.url.starts_with("https://"));
            assert!(!entry.event.is_empty());
            assert!(!entry.pilot.is_empty());
            assert!(!entry.place.is_empty());
            chrono::NaiveDate::parse_from_str(entry.date, "%Y-%m-%d").unwrap();
        }
    }
}
