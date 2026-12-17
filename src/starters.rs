//! Original low-cost lists and first-game advice for the starter finder.
use crate::recommended::Recipe;

#[derive(Clone, Copy, Debug)]
pub struct Starter {
    pub recipe: Recipe,
    pub style: &'static str,
    pub opening: &'static str,
    pub tip: &'static str,
}

// Keep the advice useful even when the finder swaps cards to fit a smaller budget.
pub const STARTERS: &[Starter] = &[
    Starter {
        recipe: Recipe {
            title: "Bear Country",
            commander: "Goreclaw, Terror of Qal Sisma",
            archetype: "Stompy",
            description: "Build up mana, then cast big creatures for less with Goreclaw. Attack together to trample over blockers.",
            cards: include_str!("../assets/starters/goreclaw.txt"),
        },
        style: "Big creatures",
        opening: "Keep three Forests and a cheap way to make extra mana.",
        tip: "Cast Goreclaw first to save two mana on creatures with power 4 or more.",
    },
    Starter {
        recipe: Recipe {
            title: "High Flight",
            commander: "Kangee, Sky Warden",
            archetype: "Flying",
            description: "Send small flyers over ground defenses. When Kangee joins the attack, each attacking flyer gets two extra power.",
            cards: include_str!("../assets/starters/kangee.txt"),
        },
        style: "Flying",
        opening: "Look for three lands, both colors and two cheap flyers.",
        tip: "Kangee stays untapped after attacking and can lead your blockers next turn.",
    },
    Starter {
        recipe: Recipe {
            title: "Moonlit Garden",
            commander: "Trelasarra, Moon Dancer",
            archetype: "Lifegain",
            description: "Gain a little life often. Each time, Trelasarra grows and lets you check the top card of your deck.",
            cards: include_str!("../assets/starters/trelasarra.txt"),
        },
        style: "Gain life",
        opening: "Keep both colors and a creature that gains you life each turn.",
        tip: "Gaining 1 life twice puts two counters on Trelasarra in one turn.",
    },
    Starter {
        recipe: Recipe {
            title: "Spark Parade",
            commander: "Balmor, Battlemage Captain",
            archetype: "Spellslinger",
            description: "Build a crowd of small creatures. Cast instants and sorceries before combat to give them all extra power and trample.",
            cards: include_str!("../assets/starters/balmor.txt"),
        },
        style: "Cast spells",
        opening: "Look for both colors, an early creature and a spell that draws a card.",
        tip: "Make tokens a turn early so they can attack when you cast your spells.",
    },
    Starter {
        recipe: Recipe {
            title: "River in Bloom",
            commander: "Tatyova, Benthic Druid",
            archetype: "Landfall",
            description: "Play extra lands to grow creatures and make tokens. With Tatyova in play, each new land lets you draw a card and gain 1 life.",
            cards: include_str!("../assets/starters/tatyova.txt"),
        },
        style: "Play lands",
        opening: "Keep three lands, green mana and a way to find another land.",
        tip: "If you already have five mana, cast Tatyova before playing your land.",
    },
    Starter {
        recipe: Recipe {
            title: "Last Laugh",
            commander: "Garna, Bloodfist of Keld",
            archetype: "Sacrifice",
            description: "Attack with expendable creatures. When one dies, Garna draws a card if it was attacking. Otherwise she hits each opponent for 1.",
            cards: include_str!("../assets/starters/garna.txt"),
        },
        style: "Trade creatures",
        opening: "Look for three lands, both colors and a way to make several creatures.",
        tip: "Use a sacrifice ability on a blocked attacker to draw a card with Garna.",
    },
];

#[cfg(test)]
mod tests {
    use super::STARTERS;
    use crate::{
        catalog::Catalog,
        deck::{is_land, roles},
        pricing::{Currency, estimate},
    };
    use std::collections::HashSet;

    #[test]
    fn each_style_has_a_distinct_legal_deck_and_early_plays() {
        let catalog = Catalog::load();
        let mut styles = HashSet::new();
        let mut commanders = HashSet::new();
        for starter in STARTERS {
            let deck = starter.recipe.deck();
            assert!(styles.insert(starter.style));
            assert!(commanders.insert(starter.recipe.commander));
            let issues = deck.issues(&catalog);
            assert!(issues.is_empty(), "{}: {issues:?}", deck.name);
            assert_eq!(deck.cards.len(), starter.recipe.cards.lines().count());
            let commander = catalog.get(&deck.commander).unwrap();
            assert_eq!(commander.name, deck.commander);
            assert!(commander.colors.len() <= 2);

            let stats = deck.stats(&catalog);
            assert!((35..=40).contains(&stats.lands), "{}", deck.name);
            assert!(stats.curve[1] + stats.curve[2] >= 12, "{}", deck.name);

            // Conservative floors using the same role detection as suggestions.
            let mut counts = [0; 3];
            for name in deck.cards.keys() {
                let card = catalog.get(name).unwrap();
                assert_eq!(&card.name, name);
                if !is_land(card) {
                    for (count, matches) in counts.iter_mut().zip(roles(&card.text.to_lowercase()))
                    {
                        *count += u32::from(matches);
                    }
                }
            }
            let [ramp, draw, interaction] = counts;
            assert!(
                ramp >= 6 && draw >= 8 && interaction >= 4,
                "{}: {counts:?}",
                deck.name
            );
        }
    }

    #[test]
    fn bundled_prices_cover_all_hundred_cards_in_both_markets() {
        let catalog = Catalog::load();
        for starter in STARTERS {
            let mut deck = starter.recipe.deck();
            for (currency, cap) in [(Currency::Eur, 1_500), (Currency::Usd, 2_000)] {
                deck.currency = currency;
                let price = estimate(&deck, &catalog);
                assert_eq!(price.missing, 0, "{} {currency:?}", deck.name);
                assert!(
                    price.known_cents < cap,
                    "{} {currency:?}: {price:?}",
                    deck.name
                );
            }
        }
    }
}
