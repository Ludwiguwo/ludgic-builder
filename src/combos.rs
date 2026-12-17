//! Commander Spellbook card-set matching. Setup conditions describe the board
//! and are shown separately. See tools/refresh_combos.py for data provenance.
use crate::{
    catalog::Catalog,
    deck::{Deck, in_identity},
};
use flate2::read::GzDecoder;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashSet},
    io::Read,
    sync::OnceLock,
};

#[derive(Deserialize)]
struct Book {
    date: String,
    pieces: Vec<Piece>,
    results: Vec<String>,
    combos: Vec<Combo>,
}

fn book() -> &'static Book {
    static BOOK: OnceLock<Book> = OnceLock::new();
    BOOK.get_or_init(|| {
        let data = include_bytes!("../assets/combos.json.gz");
        let mut json = Vec::new();
        GzDecoder::new(&data[..])
            .read_to_end(&mut json)
            .expect("corrupt combo index");
        serde_json::from_slice(&json).expect("invalid combo index")
    })
}

#[derive(Deserialize)]
pub struct Piece {
    pub name: String,
    pub setup: String,
    pub leader: bool,
}

#[derive(Deserialize)]
pub struct Combo {
    pub id: String,
    uses: Vec<usize>,
    result: usize,
    pub mana: String,
    pub needs: String,
}

impl Combo {
    pub fn pieces(&self) -> impl Iterator<Item = &'static Piece> + '_ {
        let index = book();
        self.uses.iter().map(|&i| &index.pieces[i])
    }

    pub fn outcome(&self) -> &'static str {
        &book().results[self.result]
    }
}

#[derive(Deserialize)]
pub struct GameChangers {
    pub date: String,
    pub source: String,
    categories: BTreeMap<String, Vec<String>>,
}

pub fn game_changers() -> &'static GameChangers {
    static LIST: OnceLock<GameChangers> = OnceLock::new();
    LIST.get_or_init(|| {
        serde_json::from_str(include_str!("../assets/combos-game-changers.json"))
            .expect("invalid Game Changers list")
    })
}

#[derive(Clone, Copy)]
pub struct Hit {
    pub combo: &'static Combo,
    pub missing: Option<&'static str>,
}

#[derive(Default)]
pub struct Report {
    pub date: &'static str,
    pub total: usize,
    pub has_commander: bool,
    pub complete: Vec<Hit>,
    pub away: Vec<Hit>,
    pub cheapest: Vec<Hit>,
    pub changers: Vec<(String, &'static str)>,
}

pub fn find(deck: &Deck, catalog: &Catalog) -> Report {
    let leader = catalog.get(&deck.commander).filter(|c| c.commander);
    // Canonicalize aliases, including saved front-face names. Exclude the
    // maybeboard, zero quantities, and any unknown, no-longer-legal cards.
    let present: HashSet<_> = deck
        .cards
        .iter()
        .filter(|&(_, &n)| n > 0)
        .filter_map(|(name, _)| catalog.get(name))
        .chain(leader)
        .map(|c| c.name.as_str())
        .collect();

    let mut report = Report::default();
    for (group, names) in &game_changers().categories {
        for name in names {
            if let Some(card) = catalog.get(name)
                && present.contains(card.name.as_str())
            {
                report.changers.push((card.name.clone(), group));
            }
        }
    }
    let Some(leader) = leader else { return report };
    report.has_commander = true;
    let book = book();
    report.date = &book.date;
    report.total = book.combos.len();

    // A card can occur many times in different states. Resolve each distinct
    // (card, setup, commander requirement) once, outside the variant loop.
    enum Status {
        Present,
        Missing(&'static str),
        Invalid,
    }
    let statuses: Vec<_> = book
        .pieces
        .iter()
        .map(|piece| {
            let Some(card) = catalog.get(&piece.name) else {
                return Status::Invalid;
            };
            if !in_identity(card, leader) || (piece.leader && card.name != leader.name) {
                Status::Invalid
            } else if present.contains(card.name.as_str()) {
                Status::Present
            } else {
                Status::Missing(&piece.name)
            }
        })
        .collect();
    'combo: for combo in &book.combos {
        let mut missing = None;
        for &piece in &combo.uses {
            match statuses[piece] {
                Status::Present => (),
                Status::Missing(name) if missing.is_none() => missing = Some(name),
                _ => continue 'combo,
            }
        }
        let hit = Hit { combo, missing };
        if missing.is_some() {
            report.away.push(hit);
        } else {
            report.complete.push(hit);
        }
    }
    // Preserve Spellbook popularity order on ties. Unknown quotes sort last.
    report.cheapest = report.away.clone();
    report.cheapest.sort_by_cached_key(|hit| {
        hit.missing
            .and_then(|name| catalog.get(name))
            .and_then(|card| deck.currency.price(card))
            .map_or(u64::MAX, u64::from)
    });
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(commander: &str, cards: &[&str]) -> Deck {
        Deck {
            commander: commander.to_string(),
            cards: cards.iter().map(|&name| (name.to_owned(), 1)).collect(),
            ..Deck::default()
        }
    }

    fn includes(hits: &[Hit], id: &str) -> bool {
        hits.iter().any(|hit| hit.combo.id == id)
    }

    #[test]
    fn exact_match_has_mana_zones_and_result_and_respects_identity() {
        let catalog = Catalog::load();
        let mut list = deck("Yuriko, the Tiger's Shadow", &["Thassa's Oracle"]);
        let report = find(&list, &catalog);
        let hit = report
            .away
            .iter()
            .find(|h| h.combo.id == "742-1295")
            .unwrap();
        assert_eq!(hit.missing, Some("Demonic Consultation"));
        assert!(!includes(&report.complete, "742-1295"));
        assert!(hit.combo.outcome().contains("Win the game"));
        assert!(hit.combo.pieces().all(|p| p.setup == "Hand"));
        assert_eq!(hit.combo.mana, "{U}{U}{B}");
        list.cards.insert("Demonic Consultation".into(), 1);
        let report = find(&list, &catalog);
        assert!(includes(&report.complete, "742-1295"));
        assert!(!includes(&report.away, "742-1295"));
        list.commander = "Talrand, Sky Summoner".into();
        assert!(!includes(&find(&list, &catalog).complete, "742-1295"));
        list.cards.remove("Demonic Consultation");
        assert!(!includes(&find(&list, &catalog).away, "742-1295"));
    }

    #[test]
    fn commander_requirement_cannot_be_filled_from_the_mainboard() {
        let catalog = Catalog::load();
        let mut list = deck("Krenko, Mob Boss", &["Skirk Prospector", "Goblin Warchief"]);
        let report = find(&list, &catalog);
        let combo = report
            .complete
            .iter()
            .find(|h| h.combo.id == "38-659-1288")
            .unwrap();
        assert!(!combo.combo.needs.is_empty());
        list.commander = "Krenko, Tin Street Kingpin".into();
        list.cards.insert("Krenko, Mob Boss".into(), 1);
        let report = find(&list, &catalog);
        assert!(!includes(&report.complete, "38-659-1288"));
        assert!(!includes(&report.away, "38-659-1288"));
    }

    #[test]
    fn full_deck_still_offers_one_card_swaps_in_price_order() {
        let catalog = Catalog::load();
        let mut list = deck("Yuriko, the Tiger's Shadow", &[]);
        list.cards.insert("Island".into(), 98);
        list.considering.push("Thassa's Oracle".into());
        assert!(!includes(&find(&list, &catalog).away, "742-1295"));
        list.cards.insert("Thassa’s Oracle".into(), 1);
        assert_eq!(list.count(), 100);
        for currency in [crate::pricing::Currency::Eur, crate::pricing::Currency::Usd] {
            list.currency = currency;
            let report = find(&list, &catalog);
            assert!(includes(&report.cheapest, "742-1295"));
            assert_eq!(report.away.len(), report.cheapest.len());
            assert!(
                report
                    .cheapest
                    .iter()
                    .map(|hit| {
                        let card = catalog.get(hit.missing.unwrap()).unwrap();
                        currency.price(card).unwrap_or(u32::MAX)
                    })
                    .is_sorted()
            );
        }
    }

    #[test]
    fn only_positive_mainboard_counts_and_canonical_commander_count() {
        let catalog = Catalog::load();
        let mut list = deck(
            "Tergrid, God of Fright",
            &["Sol Ring", "Griselbrand", "Mana Drain", "Biorhythm"],
        );
        list.cards.insert("Mana Drain".into(), 0);
        list.considering.push("Demonic Tutor".into());
        let report = find(&list, &catalog);
        assert_eq!(
            report.changers,
            [
                (
                    "Tergrid, God of Fright // Tergrid's Lantern".into(),
                    "Disruption"
                ),
                ("Griselbrand".into(), "Resource Advantage"),
            ]
        );
        list.commander.clear();
        let report = find(&list, &catalog);
        assert!(report.away.is_empty() && report.complete.is_empty());
        assert_eq!(report.changers.len(), 1);
    }

    #[test]
    fn bundled_sources_resolve_and_contain_only_distinct_named_pieces() {
        let catalog = Catalog::load();
        let names: Vec<_> = game_changers().categories.values().flatten().collect();
        assert_eq!(names.len(), 59);
        assert!(names.iter().all(|name| catalog.get(name).is_some()));
        assert_eq!(names.iter().collect::<HashSet<_>>().len(), names.len());
        let book = book();
        assert!(book.combos.len() > 100_000);
        for piece in &book.pieces {
            let card = catalog.get(&piece.name).expect("catalog piece");
            assert_eq!(card.name, piece.name);
            assert!(!piece.leader || card.commander);
            assert!(!piece.setup.is_empty());
        }
        for combo in &book.combos {
            assert!(combo.uses.len() >= 2 && !combo.outcome().is_empty());
            assert!(combo.id.bytes().all(|c| c.is_ascii_digit() || c == b'-'));
            assert!(combo.pieces().filter(|p| p.leader).count() <= 1);
            let mut names = HashSet::new();
            assert!(combo.pieces().all(|p| names.insert(&p.name)));
        }
    }
}
