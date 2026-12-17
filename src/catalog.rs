//! Embedded, offline Scryfall Oracle data. See tools/refresh_catalog.py for updates.
use std::{
    collections::HashMap,
    io::Read,
    sync::{Arc, OnceLock},
};

use flate2::read::GzDecoder;
use serde::Deserialize;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// UTC date of the bundled Scryfall Default Cards prices.
pub const SNAPSHOT_DATE: &str = include_str!("../assets/catalog.date");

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
    /// Scryfall printing UUID for the selected English paper scan.
    pub image_id: String,
    /// Illustration credits for the actual printing displayed.
    pub artist: String,
    pub back_artist: Option<String>,
    /// The same printing UUID for a distinct scan on the back of a card.
    pub back_image_id: Option<String>,
    pub set_code: String,
    pub collector_number: String,
    pub flavor: String,
    /// Lowest nonfoil estimates across eligible printings, falling back to
    /// regular foil only when explicitly flagged. Missing quotes stay unknown.
    pub eur_cents: Option<u32>,
    pub usd_cents: Option<u32>,
    pub eur_foil: bool,
    pub usd_foil: bool,
}

impl Card {
    /// A single printed side for the inspector. Split and Adventure cards share
    /// one scan, so their combined rules text stays visible.
    pub fn display_face(&self, back: bool) -> Self {
        let mut face = self.clone();
        if self.back_image_id.is_some() {
            let section = |s: &str, sep: &str| {
                s.split(sep)
                    .nth(usize::from(back))
                    .unwrap_or_default()
                    .to_owned()
            };
            if back && let Some(artist) = &self.back_artist {
                face.artist.clone_from(artist);
            }
            face.name = section(&self.name, " // ");
            face.type_line = section(&self.type_line, " // ");
            face.mana_cost = section(&self.mana_cost, " // ");
            face.characteristics = section(&self.characteristics, " // ");
            face.text = section(&self.text, "\n//\n");
            face.flavor = section(&self.flavor, "\n//\n");
        }
        face
    }
}

// Build this immutable index just once, including across windows and test cases.
#[derive(Clone)]
pub struct Catalog {
    cards: Arc<Vec<Card>>,
    index: Arc<Index>,
    price_date: Arc<str>,
}

struct Index {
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

impl Catalog {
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
            cards: Arc::new(cards),
            index: Arc::new(Index { by_name, search }),
            price_date: SNAPSHOT_DATE.into(),
        }
    }

    pub fn load() -> Self {
        static BASE: OnceLock<Catalog> = OnceLock::new();
        BASE.get_or_init(Self::build).clone()
    }

    pub fn price_date(&self) -> &str {
        &self.price_date
    }

    /// Build a consistent price generation off the UI thread. Existing tasks
    /// retain the old catalog until they finish, and search indexes stay valid.
    pub(crate) fn repriced(&self, snapshot: &crate::updates::Snapshot) -> Self {
        let mut cards = self.cards.as_ref().clone();
        for card in &mut cards {
            // A card can disappear from the paper market. In that case the
            // latest price is unknown, even when a prior quote was available.
            let quote = snapshot.prices.get(&card.name).copied().unwrap_or_default();
            card.eur_cents = quote.eur_cents;
            card.usd_cents = quote.usd_cents;
            card.eur_foil = quote.eur_foil;
            card.usd_foil = quote.usd_foil;
        }
        Self {
            cards: Arc::new(cards),
            index: self.index.clone(),
            price_date: snapshot.date.as_str().into(),
        }
    }

    /// Accept either the full English name or the front face of a multi-face card.
    pub fn get(&self, name: &str) -> Option<&Card> {
        let index = self.index.by_name.get(&normalize(name))?;
        Some(&self.cards[*index])
    }

    /// Commander-legal cards ordered by EDHREC rank, with unranked cards last.
    pub fn cards(&self) -> &[Card] {
        &self.cards
    }

    /// Exact name, prefix, other name matches, then type or Oracle text.
    /// The caller can stop after filling the visible results.
    pub fn search(&self, query: &str, commanders_only: bool) -> impl Iterator<Item = &Card> {
        let query = normalize(query);
        let exact = self.index.by_name.get(&query).copied();
        let passes = if query.is_empty() { 1 } else { 3 };
        let matches = (0..passes).flat_map(move |pass| {
            let query = query.clone();
            self.index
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
            .map(|i| &self.cards[i])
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
    fn every_printing_has_a_description_and_consistent_images() {
        let catalog = Catalog::load();
        for card in catalog.cards() {
            assert!(!card.text.trim().is_empty(), "{}", card.name);
            assert!(!card.set_code.is_empty());
            assert!(!card.collector_number.is_empty());
            if let Some(back) = &card.back_image_id {
                assert_eq!(back, &card.image_id);
                assert!(card.name.contains(" // "));
            }
        }
        let bear = catalog.get("Grizzly Bears").unwrap();
        assert_eq!(bear.characteristics, "2/2");
        assert_eq!(bear.text, "No rules text.");
        assert!(catalog.cards().iter().any(|card| !card.flavor.is_empty()));
        assert!(catalog.get("Island").unwrap().text.contains("{U}"));
        assert!(
            catalog
                .get("Valki, God of Lies")
                .unwrap()
                .back_image_id
                .is_some()
        );
        assert!(catalog.get("Fire // Ice").unwrap().back_image_id.is_none());
    }

    #[test]
    fn double_faced_scans_keep_costs_stats_and_text_on_the_correct_side() {
        let catalog = Catalog::load();
        for card in catalog.cards().iter().filter(|c| c.back_image_id.is_some()) {
            for back in [false, true] {
                let face = card.display_face(back);
                assert!(!face.name.is_empty() && !face.type_line.is_empty());
                assert!(!face.text.is_empty() && !face.text.contains("\n//\n"));
                assert!(!face.flavor.contains("\n//\n"));
            }
        }
        let abbey = catalog.get("Westvale Abbey").unwrap();
        assert!(abbey.display_face(false).characteristics.is_empty());
        assert_eq!(abbey.display_face(true).characteristics, "9/7");
        let delver = catalog.get("Delver of Secrets").unwrap();
        assert_eq!(delver.display_face(false).mana_cost, "{U}");
        assert!(delver.display_face(true).mana_cost.is_empty());
        let valki = catalog.get("Valki, God of Lies").unwrap();
        assert_eq!(valki.display_face(true).characteristics, "Loyalty 5");
    }

    #[test]
    fn quotes_are_positive_or_unknown_and_have_a_snapshot_date() {
        assert_eq!(SNAPSHOT_DATE.len(), 10);
        assert!(SNAPSHOT_DATE.starts_with("20"));
        let catalog = Catalog::load();
        for card in catalog.cards() {
            for (price, foil) in [
                (card.eur_cents, card.eur_foil),
                (card.usd_cents, card.usd_foil),
            ] {
                assert_ne!(price, Some(0));
                assert!(!foil || price.is_some());
            }
        }
        let ring = catalog.get("Sol Ring").unwrap();
        assert!(ring.eur_cents.is_some() && !ring.eur_foil);
        assert!(ring.usd_cents.is_some() && !ring.usd_foil);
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
