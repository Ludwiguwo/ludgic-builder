//! A proposed sequence of edits. The caller decides when to apply them.
use std::collections::HashSet;

use crate::{catalog::Catalog, deck::Deck, pricing::estimate};

/// Greedily reduce the known subtotal. Unpriced cards stay untouched, so the
/// result cannot guarantee the final price when the estimate is incomplete.
pub fn plan(deck: &Deck, catalog: &Catalog) -> Vec<(String, String)> {
    let mut swaps = Vec::new();
    let Some(budget) = deck.budget_cents else {
        return swaps;
    };
    let Some(commander) = catalog.get(&deck.commander).filter(|c| c.commander) else {
        return swaps;
    };
    let mut subtotal = estimate(deck, catalog).known_cents;
    let mut draft = deck.clone();
    let mut keep = HashSet::from([commander.name.as_str()]);
    let mut removed = HashSet::new();

    // Spend at most one average slot on a replacement to leave room for
    // other cards. Keep a five-cent minimum search range for tight budgets
    // and relax the price ceiling if those options run out.
    let available = budget.saturating_sub(u64::from(
        deck.currency.price(commander).unwrap_or_default(),
    ));
    let mut ceiling = (available / 99).max(5);
    while subtotal > budget {
        let start = swaps.len();
        let mut largest = 0;
        // Suggestions already favor role/type matches and larger savings.
        // Consume independent edits from each batch, then refresh the ranking.
        // Filter out prior trades before ranking. Otherwise a handful of
        // previously cut signature cards can crowd out all new alternatives.
        for pick in draft.cheaper_swaps(
            catalog,
            commander,
            |card| !keep.contains(card.name.as_str()),
            |card| {
                !removed.contains(card.name.as_str())
                    && deck
                        .currency
                        .price(card)
                        .is_some_and(|p| u64::from(p) <= ceiling)
            },
        ) {
            let Some(from) = pick.replace else { continue };
            let (Some(out), Some(incoming)) = (catalog.get(&from), catalog.get(&pick.name)) else {
                continue;
            };
            // Track canonical names even if an old library used front-face aliases.
            if keep.contains(out.name.as_str()) || removed.contains(incoming.name.as_str()) {
                continue;
            }
            let (Some(old), Some(new)) = (deck.currency.price(out), deck.currency.price(incoming))
            else {
                continue;
            };
            // Re-rank before committing small edits if the next batch could
            // reach the target with fewer changes.
            let saving = old.saturating_sub(new);
            if saving == 0 || saving < largest / 2 || draft.swap(&from, incoming, catalog).is_err()
            {
                continue;
            }
            largest = largest.max(saving);
            subtotal -= u64::from(saving);
            keep.insert(incoming.name.as_str());
            removed.insert(out.name.as_str());
            swaps.push((from, pick.name));
            if subtotal <= budget {
                break;
            }
        }
        if swaps.len() == start {
            if ceiling == u64::MAX {
                break;
            }
            ceiling = u64::MAX;
        }
    }
    swaps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{pricing::Currency, recommended::RECIPES};

    #[test]
    fn disabled_or_already_met_budget_leaves_the_deck_alone() {
        let c = &Catalog::load();
        let mut deck = RECIPES[0].deck();
        assert!(plan(&deck, c).is_empty());
        deck.budget_cents = Some(estimate(&deck, c).known_cents);
        assert!(plan(&deck, c).is_empty());
        deck.budget_cents = Some(u64::MAX);
        assert!(plan(&deck, c).is_empty());
    }

    #[test]
    fn ordered_plan_reaches_a_feasible_target_and_stops_immediately() {
        let c = &Catalog::load();
        let mut deck = RECIPES[0].deck();
        deck.currency = Currency::Usd;
        let target = estimate(&deck, c).known_cents * 3 / 4;
        deck.budget_cents = Some(target);
        let moves = plan(&deck, c);
        assert_eq!(moves, plan(&deck, c));

        let mut next = deck.clone();
        let lands = deck.stats(c).lands;
        for (from, to) in moves {
            let before = estimate(&next, c);
            assert!(before.known_cents > target);
            next.swap(&from, c.get(&to).unwrap(), c).unwrap();
            let after = estimate(&next, c);
            assert!(after.known_cents < before.known_cents);
            assert_eq!(after.missing, before.missing);
            assert_eq!(next.commander, deck.commander);
            assert_eq!(next.stats(c).lands, lands);
            assert!(next.issues(c).is_empty());
        }
        assert!(estimate(&next, c).known_cents <= target);
    }

    #[test]
    fn deep_savings_on_the_dragon_list() {
        let c = &Catalog::load();
        let mut deck = RECIPES[0].deck();
        deck.budget_cents = Some(15000);
        let moves = plan(&deck, c);
        for (from, to) in &moves {
            deck.swap(from, c.get(to).unwrap(), c).unwrap();
        }
        let after = estimate(&deck, c);
        assert!(
            after.known_cents <= 15000,
            "{} swaps left {} cents",
            moves.len(),
            after.known_cents
        );
        assert!(deck.issues(c).is_empty());
    }

    #[test]
    fn tight_budgets_find_candidates_beyond_previously_removed_cards() {
        let c = &Catalog::load();
        for recipe in RECIPES {
            for currency in [Currency::Eur, Currency::Usd] {
                let mut deck = recipe.deck();
                deck.currency = currency;
                let start = estimate(&deck, c).known_cents;
                let goal = start / 3;
                deck.budget_cents = Some(goal);
                let lands = deck.stats(c).lands;
                for (from, to) in plan(&deck, c) {
                    deck.swap(&from, c.get(&to).unwrap(), c).unwrap();
                }
                assert!(
                    estimate(&deck, c).known_cents <= goal,
                    "{} {currency:?}",
                    recipe.title
                );
                assert_eq!(deck.commander, recipe.commander);
                assert_eq!(deck.stats(c).lands, lands);
                assert!(deck.issues(c).is_empty());
            }
        }
    }

    #[test]
    fn impossible_targets_return_bounded_edits_without_churn() {
        let c = &Catalog::load();
        let mut deck = RECIPES[0].deck();
        deck.budget_cents = Some(0);
        let moves = plan(&deck, c);
        assert!((1..=deck.cards.len()).contains(&moves.len()));
        let mut cuts = HashSet::new();
        let mut additions = HashSet::new();
        for (from, to) in moves {
            assert!(cuts.insert(from.clone()));
            assert!(!cuts.contains(&to));
            assert!(!additions.contains(&from));
            deck.swap(&from, c.get(&to).unwrap(), c).unwrap();
            additions.insert(to);
        }
        assert!(deck.issues(c).is_empty());
        assert!(estimate(&deck, c).known_cents > 0);
    }

    #[test]
    fn a_partial_draft_never_spends_an_unknown_price_or_replaces_the_commander() {
        let c = &Catalog::load();
        let mut deck = Deck {
            commander: "The Ur-Dragon".into(),
            budget_cents: Some(0),
            cards: [("Unlisted card".into(), 1)].into(),
            ..Default::default()
        };
        assert!(plan(&deck, c).is_empty());
        deck.add(c.get("Old Gnawbone").unwrap(), c).unwrap();
        let moves = plan(&deck, c);
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].0, "Old Gnawbone");
        assert!(deck.currency.price(c.get(&moves[0].1).unwrap()).is_some());
    }
}
