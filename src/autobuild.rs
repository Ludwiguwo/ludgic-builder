//! Pick a commander for a budget preview. Only the caller can save the result.
use std::{cmp::Reverse, collections::HashMap};

use crate::{
    catalog::{Card, Catalog},
    deck::{Deck, THEMES, front_type, in_identity, is_land, mentions},
    generate::complete_with_inventory,
    pricing::estimate,
    recommended::RECIPES,
};

const ATTEMPTS: usize = 6;

pub fn build(draft: &Deck, catalog: &Catalog, variant: usize) -> Result<Deck, String> {
    build_with_inventory(draft, catalog, variant, None)
}

pub fn build_with_inventory(
    draft: &Deck,
    catalog: &Catalog,
    variant: usize,
    inventory: Option<&crate::collection::Inventory>,
) -> Result<Deck, String> {
    let budget = draft
        .budget_cents
        .ok_or("Set a budget to generate a deck.")?;
    let named = |mut deck: Deck| {
        if draft.name.trim().is_empty() {
            deck.name = deck
                .commander
                .split(" // ")
                .next()
                .unwrap_or_default()
                .into();
        }
        deck
    };
    if !draft.commander.is_empty() {
        return complete_with_inventory(draft, catalog, inventory).map(named);
    }

    if draft.count() > 99 {
        return Err("Leave room for one commander and 99 main deck cards.".into());
    }
    if let Some(name) = draft.cards.keys().find(|name| {
        catalog
            .get(name)
            .and_then(|c| draft.currency.price(c))
            .is_none()
    }) {
        return Err(format!(
            "{name} has no {} price. Replace it or switch currencies.",
            draft.currency.code()
        ));
    }
    let base = inventory.map(|inv| inv.missing(draft));
    let already = estimate(base.as_ref().unwrap_or(draft), catalog).known_cents;
    let room = budget.saturating_sub(already);
    if already > budget || (inventory.is_none() && room < u64::from(100 - draft.count())) {
        return Err("Raise the budget or remove some cards to cover all 100 cards.".into());
    }

    let mut next = draft.clone();
    for leader in choices(draft, catalog, room, variant, inventory) {
        next.commander.clone_from(&leader.name);
        // Automatic candidates already match all colors and exclude owned
        // cards. Any remaining draft issue applies to every attempt.
        if let Some(issue) = next.partial_issues(catalog).into_iter().next() {
            return Err(issue);
        }
        if let Ok(deck) = complete_with_inventory(&next, catalog, inventory) {
            return Ok(named(deck));
        }
    }
    Err(format!(
        "Couldn't build a fully priced deck within {}. Try a higher budget or choose a commander that fits your cards.",
        draft.currency.format(budget)
    ))
}

fn choices<'a>(
    draft: &Deck,
    catalog: &'a Catalog,
    room: u64,
    variant: usize,
    inventory: Option<&crate::collection::Inventory>,
) -> Vec<&'a Card> {
    let main: Vec<_> = draft.cards.keys().filter_map(|s| catalog.get(s)).collect();
    let mut themes = [0usize; THEMES.len()];
    let mut kinds = HashMap::new();
    for card in &main {
        if is_land(card) {
            continue;
        }
        let text = card.text.to_ascii_lowercase();
        for ((_, terms), hits) in THEMES.iter().zip(&mut themes) {
            *hits += usize::from(mentions(&text, terms));
        }
        if let Some((base, types)) = front_type(card).split_once(" — ")
            && base.contains("Creature")
        {
            for kind in types.split_whitespace() {
                *kinds.entry(kind).or_insert(0usize) += 1;
            }
        }
    }

    // Allow roughly ten average slots for the commander, relaxing the
    // preference as the main deck fills up. The generator makes the final fit.
    let open = 99 - draft.count();
    let target = room / u64::from(((open + 1) / 10).max(1));
    let mut ranked = Vec::new();
    let mut cheapest = None;
    for leader in catalog.cards().iter().filter(|c| c.commander) {
        let Some(price) = draft.currency.price(leader) else {
            continue;
        };
        let owned = inventory.is_some_and(|inv| inv.cards().contains_key(&leader.name));
        let price = if owned { 0 } else { price };
        let reserve = if inventory.is_some() {
            0
        } else {
            u64::from(open)
        };
        if u64::from(price) + reserve > room
            || main
                .iter()
                .any(|c| c.name == leader.name || !in_identity(c, leader))
            || leader.text.contains("Rulebreaker —")
            || leader
                .text
                .contains("choose a color before the game begins")
        {
            continue;
        }
        // Mono- and two-color decks can rely on common basics. Colorless
        // decks often need expensive Wastes, and more colors require fixing.
        let colors = (leader.colors.is_empty(), leader.colors.len().max(2));
        let cost = (colors, price);
        if cheapest.is_none_or(|(best, _)| cost < best) {
            cheapest = Some((cost, leader));
        }
        let text = leader.text.to_ascii_lowercase();
        let mut synergy = 0;
        let mut supported = false;
        for ((_, terms), hits) in THEMES.iter().zip(themes) {
            if mentions(&text, terms) {
                supported = true;
                synergy += hits;
            }
        }
        // Explicit creature-type payoffs (e.g. "Goblin") are a stronger
        // signal than sharing a type with the commander.
        if !kinds.is_empty() {
            synergy += leader
                .text
                .split(|c: char| !c.is_alphabetic())
                .filter_map(|word| kinds.get(word))
                .max()
                .copied()
                .unwrap_or_default();
        }
        let recipe = RECIPES.iter().any(|r| r.commander == leader.name);
        let priority = (
            !owned,
            u64::from(price) > target,
            colors,
            Reverse(synergy),
            !recipe,
            !supported,
            leader.mana_value > 5.0,
        );
        ranked.push((priority, leader));
    }

    let Some((_, fallback)) = cheapest else {
        return vec![];
    };
    // Stable ties retain the catalog's EDHREC order. Cycle through the
    // strongest matches and reserve one attempt for an inexpensive fallback.
    ranked.sort_by_key(|&(priority, _)| priority);
    ranked.truncate(12);
    let start = variant % ranked.len();
    ranked.rotate_left(start);
    let mut picks: Vec<_> = ranked
        .into_iter()
        .take(ATTEMPTS - 1)
        .map(|(_, c)| c)
        .collect();
    if !picks.iter().any(|c| c.name == fallback.name) {
        picks.push(fallback);
    }
    picks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        pricing::Currency,
        updates::{Quote, Snapshot},
    };

    #[test]
    fn budget_alone_produces_distinct_legal_decks_in_both_markets() {
        let catalog = &Catalog::load();
        for currency in [Currency::Eur, Currency::Usd] {
            let draft = Deck {
                currency,
                budget_cents: Some(2_500),
                ..Deck::default()
            };
            let first = build(&draft, catalog, 0).unwrap();
            let second = build(&draft, catalog, 1).unwrap();
            assert_ne!(first.commander, second.commander);
            for deck in [first, second] {
                assert!(deck.issues(catalog).is_empty());
                assert_eq!(deck.count(), 100);
                assert_eq!(deck.currency, currency);
                assert_eq!(deck.budget_cents, draft.budget_cents);
                assert!(deck.commander.starts_with(&deck.name) && !deck.name.is_empty());
                let price = estimate(&deck, catalog);
                assert_eq!(price.missing, 0);
                assert!(price.known_cents <= 2_500);
            }
            assert!(draft.commander.is_empty() && draft.cards.is_empty());
        }
    }

    #[test]
    fn respects_a_partial_list_and_a_fixed_commander() {
        let catalog = &Catalog::load();
        let mut draft = Deck {
            name: "Goblin party".into(),
            cards: [
                ("Mountain".into(), 5),
                ("Goblin Warchief".into(), 1),
                ("Goblin Chieftain".into(), 1),
            ]
            .into(),
            budget_cents: Some(5_000),
            ..Deck::default()
        };
        let deck = build(&draft, catalog, 0).unwrap();
        let leader = catalog.get(&deck.commander).unwrap();
        assert!(leader.text.contains("Goblin") && leader.colors.contains('R'));
        assert_eq!(deck.name, draft.name);
        for (name, &count) in &draft.cards {
            assert!(deck.cards[name] >= count);
        }
        draft.commander = "Krenko, Mob Boss".into();
        let fixed = build(&draft, catalog, usize::MAX).unwrap();
        assert_eq!(fixed.commander, draft.commander);
        assert_eq!(fixed.name, draft.name);
        draft.cards.insert("Island".into(), 1);
        assert!(build(&draft, catalog, 1).is_err());
    }

    #[test]
    fn filters_by_identity_aliases_market_price_and_special_rules() {
        let base = Catalog::load();
        let mut market = Snapshot::default();
        for (name, price) in [
            ("Birgi, God of Storytelling", Some(1)), // already in the main deck
            ("Syr Konrad, the Grim", Some(1)),       // off color
            ("The Unluckiest Planeswalker", Some(1)), // special rules
            ("Feather, the Redeemed", None),         // EUR only
            ("Krenko, Mob Boss", Some(200)),         // too expensive
            ("Zada, Hedron Grinder", Some(10)),
        ] {
            market.prices.insert(
                base.get(name).unwrap().name.clone(),
                Quote {
                    eur_cents: Some(1),
                    usd_cents: price,
                    ..Quote::default()
                },
            );
        }
        let catalog = base.repriced(&market);
        let mut draft = Deck {
            cards: [("birgi, god of storytelling".into(), 1)].into(),
            currency: Currency::Usd,
            budget_cents: Some(200),
            ..Deck::default()
        };
        let picks = choices(&draft, &catalog, 199, usize::MAX, None);
        assert_eq!(picks.len(), 1);
        assert_eq!(picks[0].name, "Zada, Hedron Grinder");
        draft.cards.insert("Feather, the Redeemed".into(), 1);
        assert!(build(&draft, &catalog, 0).unwrap_err().contains("USD"));
    }

    #[test]
    fn last_attempt_can_finish_at_the_exact_budget() {
        let base = Catalog::load();
        let fallback = "Yargle, Glutton of Urborg";
        // The only affordable commander costs one cent. Even if another
        // leader puts Yargle in the main deck, it will still be over budget.
        let mut market = Snapshot::default();
        for card in base.cards() {
            let cents = if card.name == fallback {
                1
            } else if card.commander {
                20
            } else {
                10
            };
            market.prices.insert(
                card.name.clone(),
                Quote {
                    eur_cents: Some(cents),
                    ..Quote::default()
                },
            );
        }
        let catalog = base.repriced(&market);
        let draft = Deck {
            budget_cents: Some(991),
            ..Deck::default()
        };
        let picks = choices(&draft, &catalog, 991, 0, None);
        assert_eq!(picks.len(), ATTEMPTS);
        assert_eq!(picks.last().unwrap().name, fallback);
        let deck = build(&draft, &catalog, 0).unwrap();
        assert_eq!(deck.commander, fallback);
        assert_eq!(estimate(&deck, &catalog).known_cents, 991);
    }

    #[test]
    fn rejects_missing_or_impossible_budgets_and_unsupported_commanders() {
        let catalog = &Catalog::load();
        let mut draft = Deck::default();
        assert!(build(&draft, catalog, 0).is_err());
        draft.budget_cents = Some(1);
        assert!(build(&draft, catalog, 0).is_err());
        draft.budget_cents = Some(5_000);
        draft.commander = "The Prismatic Piper".into();
        assert!(build(&draft, catalog, 0).is_err());
    }
}
