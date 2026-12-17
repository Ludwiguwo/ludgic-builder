//! Ready-to-play lists. Each file holds the 99 cards outside the command zone.
//! The opening lines highlight signature cards for the recommendation engine.

#[derive(Clone, Copy, Debug)]
pub struct Recipe {
    pub title: &'static str,
    pub commander: &'static str,
    pub archetype: &'static str,
    pub description: &'static str,
    pub cards: &'static str,
}

pub const RECIPES: &[Recipe] = &[
    Recipe {
        title: "Reign of Fire",
        commander: "The Ur-Dragon",
        archetype: "Dragons",
        description: "Cast Dragons for less. Pair Dragon Tempest with Atarka to attack with haste and double strike.",
        cards: include_str!("../assets/decks/ur-dragon.txt"),
    },
    Recipe {
        title: "Rising Tides",
        commander: "Aesi, Tyrant of Gyre Strait",
        archetype: "Landfall",
        description: "Replay fetch lands to draw cards. At six lands, each landfall doubles your Scute Swarm.",
        cards: include_str!("../assets/decks/aesi.txt"),
    },
    Recipe {
        title: "Midnight Harvest",
        commander: "Wilhelt, the Rotcleaver",
        archetype: "Zombies",
        description: "Sacrifice a Zombie to draw a card. Feed its decayed replacement to Carrion Feeder.",
        cards: include_str!("../assets/decks/wilhelt.txt"),
    },
    Recipe {
        title: "Wings of Dawn",
        commander: "Feather, the Redeemed",
        archetype: "Spellslinger",
        description: "Cast Defiant Strike on Feather each turn to draw a card and get the spell back at the end step.",
        cards: include_str!("../assets/decks/feather.txt"),
    },
    Recipe {
        title: "Thornwood Court",
        commander: "Lathril, Blade of the Elves",
        archetype: "Elves",
        description: "Grow your army with each hit. Tap Lathril and ten other Elves to make each opponent lose 10 life.",
        cards: include_str!("../assets/decks/lathril.txt"),
    },
    Recipe {
        title: "Last Rites",
        commander: "Teysa Karlov",
        archetype: "Aristocrats",
        description: "Sacrifice Doomed Traveler with Teysa in play to make two Spirits and trigger Blood Artist twice.",
        cards: include_str!("../assets/decks/teysa.txt"),
    },
];

impl Recipe {
    /// Build an editable copy of this list. The embedded files are checked in tests.
    pub fn deck(&self) -> crate::deck::Deck {
        let cards = self
            .cards
            .lines()
            .map(|line| {
                let (quantity, name) = line
                    .split_once(' ')
                    .expect("recipe needs a quantity and a name");
                (
                    name.to_owned(),
                    quantity.parse().expect("invalid recipe quantity"),
                )
            })
            .collect();

        crate::deck::Deck {
            name: self.title.to_owned(),
            commander: self.commander.to_owned(),
            cards,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RECIPES;
    use crate::catalog::Catalog;

    #[test]
    fn recipes_are_complete_legal_decks_with_canonical_card_names() {
        let catalog = Catalog::load();
        for recipe in RECIPES {
            let deck = recipe.deck();
            assert_eq!(
                deck.cards.len(),
                recipe.cards.lines().count(),
                "duplicate line in {}",
                deck.name
            );
            let issues = deck.issues(&catalog);
            assert!(issues.is_empty(), "{}: {issues:?}", deck.name);
            for name in deck.cards.keys().chain(std::iter::once(&deck.commander)) {
                let card = catalog.get(name).unwrap();
                assert_eq!(&card.name, name, "noncanonical name in {}", deck.name);
            }
        }
    }
}
