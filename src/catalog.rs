//! Embedded, offline Scryfall Oracle data. See tools/refresh_catalog.py for updates.
use std::{collections::HashMap, io::Read, sync::OnceLock};

use flate2::read::GzDecoder;
use serde::Deserialize;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

#[derive(Clone, Debug, Deserialize)]
pub struct Card {
    pub name: String,
    pub mana_cost: String,
    pub mana_value: f32,
    pub characteristics: String,
    pub type_line: String,
    pub text: String,
    /// Full color identity in WUBRG order, including both faces. Empty is colorless.
    pub colors: String,
    /// Whether this card can lead a deck by itself.
    pub commander: bool,
    /// Scryfall printing UUID for this entry in the Oracle bulk export.
    pub image_id: String,
}

// Build this immutable index just once, including across windows and test cases.
#[derive(Clone)]
pub struct Catalog(&'static Index);

struct Index {
    cards: Vec<Card>,
    by_name: HashMap<String, usize>,
    search: Vec<SearchEntry>,
}

struct SearchEntry {
    name: String,
    details: String,
}

fn normalize(value: &str) -> String {
    if value.is_ascii() {
        return value.trim().to_ascii_lowercase();
    }
    value
        .trim()
        .nfd()
        .filter(|&ch| !is_combining_mark(ch))
        .flat_map(char::to_lowercase)
        .map(|ch| match ch {
            '’' | '‘' => '\'',
            '꞉' => ':',
            _ => ch,
        })
        .collect()
}

impl Index {
    fn build() -> Self {
        let data = include_bytes!("../assets/catalog.json.gz");
        let mut json = Vec::new();
        GzDecoder::new(&data[..])
            .read_to_end(&mut json)
            .expect("corrupt embedded catalog");
        let cards: Vec<Card> = serde_json::from_slice(&json).expect("invalid embedded card data");
        drop(json);

        let mut by_name = HashMap::with_capacity(cards.len());
        let mut search = Vec::with_capacity(cards.len());
        for (i, card) in cards.iter().enumerate() {
            let name = normalize(&card.name);
            if let Some((front, _)) = name.split_once(" // ") {
                by_name.insert(front.to_owned(), i);
            }
            by_name.insert(name.clone(), i);
            search.push(SearchEntry {
                name,
                details: format!("{}\n{}", card.type_line, card.text).to_lowercase(),
            });
        }
        Self {
            cards,
            by_name,
            search,
        }
    }
}

impl Catalog {
    pub fn load() -> Self {
        static INDEX: OnceLock<Index> = OnceLock::new();
        Self(INDEX.get_or_init(Index::build))
    }

    /// Accept either the full English name or the front face of a multi-face card.
    pub fn get(&self, name: &str) -> Option<&Card> {
        let index = self.0.by_name.get(&normalize(name))?;
        Some(&self.0.cards[*index])
    }

    /// Commander-legal cards ordered by EDHREC rank, with unranked cards last.
    pub fn cards(&self) -> &[Card] {
        &self.0.cards
    }

    /// Exact name, prefix, other name matches, then type or Oracle text.
    /// The caller can stop after filling the visible results.
    pub fn search(&self, query: &str, commanders_only: bool) -> impl Iterator<Item = &Card> {
        let query = normalize(query);
        let exact = self.0.by_name.get(&query).copied();
        let passes = if query.is_empty() { 1 } else { 3 };
        let matches = (0..passes).flat_map(move |pass| {
            let query = query.clone();
            self.0
                .search
                .iter()
                .enumerate()
                .filter_map(move |(i, entry)| {
                    let found = match pass {
                        0 => entry.name.starts_with(&query),
                        1 => !entry.name.starts_with(&query) && entry.name.contains(&query),
                        _ => !entry.name.contains(&query) && entry.details.contains(&query),
                    };
                    (found && Some(i) != exact).then_some(i)
                })
        });
        exact
            .into_iter()
            .chain(matches)
            .map(|i| &self.0.cards[i])
            .filter(move |card| !commanders_only || card.commander)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_deckable_cards_and_round_trips_all_names() {
        let catalog = Catalog::load();
        assert!(catalog.cards().len() > 30_000);
        assert!(catalog.search("", true).count() > 3_000);
        assert!(catalog.get("Black Lotus").is_none());
        assert!(catalog.get("Brisela, Voice of Nightmares").is_none());
        assert!(catalog.get("Ragnarok, Divine Deliverance").is_none());
        for card in catalog.cards() {
            assert_eq!(catalog.get(&card.name).unwrap().name, card.name);
            assert_eq!(card.image_id.len(), 36);
            if let Some((front, _)) = card.name.split_once(" // ") {
                assert_eq!(catalog.get(front).unwrap().name, card.name);
            }
        }
    }

    #[test]
    fn commander_eligibility_and_identity_account_for_special_cases() {
        let catalog = Catalog::load();
        for name in [
            "Grist, the Hunger Tide",
            "Teferi, Temporal Archmage",
            "Skysovereign, Consul Flagship",
            "Hearthhull, the Worldseed",
        ] {
            assert!(catalog.get(name).unwrap().commander, "{name}");
        }
        for name in ["Nezumi Graverobber", "Agent of the Iron Throne", "Sol Ring"] {
            assert!(!catalog.get(name).unwrap().commander, "{name}");
        }
        let valki = catalog.get("valki, god of lies").unwrap();
        assert!(valki.commander);
        assert_eq!(valki.colors, "BR");
        assert_eq!(valki.mana_value, 2.0);
        assert!(valki.text.contains("Tibalt"));
        assert_eq!(
            catalog.get("Kenrith, the Returned King").unwrap().colors,
            "WUBRG"
        );
    }

    #[test]
    fn lookup_and_search_handle_names_types_text_and_accents() {
        let catalog = Catalog::load();
        assert_eq!(catalog.get("  NAZGUL ").unwrap().name, "Nazgûl");
        assert_eq!(catalog.get("Birds of Paradise").unwrap().mana_cost, "{G}");
        assert_eq!(
            catalog.search("island", false).next().unwrap().name,
            "Island"
        );
        assert!(catalog.search("eowyn", true).all(|c| c.commander));
        assert_eq!(
            catalog
                .search("Eowyn, Shieldmaiden", true)
                .next()
                .unwrap()
                .name,
            "Éowyn, Shieldmaiden"
        );
        assert!(
            catalog
                .search("artifact creature", false)
                .any(|c| c.name == "Solemn Simulacrum")
        );
        assert!(
            catalog
                .search("draw three cards", false)
                .any(|c| c.name == "Harmonize")
        );
        assert_eq!(
            catalog
                .search("sol ring", false)
                .filter(|c| c.name == "Sol Ring")
                .count(),
            1
        );
    }
}
