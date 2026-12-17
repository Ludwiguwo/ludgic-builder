//! Find fully priced beginner decks against one catalog snapshot.
use crate::{
    catalog::Catalog,
    deck::Deck,
    fit, generate,
    pricing::{Currency, Estimate, estimate},
    starters::STARTERS,
};

#[derive(Clone, Debug)]
pub struct Match {
    pub index: usize,
    pub deck: Deck,
    pub cost: u64,
    pub adapted: bool,
}

/// Style indices refer to STARTERS even after sorting the results by price.
pub fn find(
    catalog: &Catalog,
    currency: Currency,
    budget: Option<u64>,
    style: Option<usize>,
) -> Vec<Match> {
    let mut matches: Vec<_> = STARTERS
        .iter()
        .enumerate()
        .filter(|(index, _)| style.is_none_or(|selected| selected == *index))
        .filter_map(|(index, starter)| {
            let mut deck = starter.recipe.deck();
            deck.currency = currency;
            deck.budget_cents = budget;
            choose(index, deck, catalog)
        })
        .collect();
    matches.sort_by_key(|m| (m.adapted, m.cost));
    matches
}

fn choose(index: usize, mut deck: Deck, catalog: &Catalog) -> Option<Match> {
    let budget = deck.budget_cents;
    let fits = |price: Estimate| {
        price.missing == 0 && budget.is_none_or(|limit| price.known_cents <= limit)
    };
    let mut price = estimate(&deck, catalog);
    let adapted = !fits(price);
    if adapted {
        let limit = budget?;
        let commander = catalog.get(&deck.commander)?;
        // Every other copy, including each basic land, costs at least a cent.
        if u64::from(deck.currency.price(commander)?) + 99 > limit {
            return None;
        }

        // The planner leaves unpriced cards in place, so only try it on a full quote.
        if price.missing == 0 {
            for (from, to) in fit::plan(&deck, catalog) {
                let Some(card) = catalog.get(&to) else { break };
                if deck.swap(&from, card, catalog).is_err() {
                    break;
                }
            }
            price = estimate(&deck, catalog);
        }
        if !fits(price) {
            deck.cards.clear();
            deck = generate::complete(&deck, catalog).ok()?;
            price = estimate(&deck, catalog);
        }
    }

    if !fits(price)
        || !deck.issues(catalog).is_empty()
        || !(35..=40).contains(&deck.stats(catalog).lands)
    {
        return None;
    }
    Some(Match {
        index,
        deck,
        cost: price.known_cents,
        adapted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        deck::is_land,
        updates::{Quote, Snapshot},
    };

    fn check(result: &Match, catalog: &Catalog, currency: Currency, budget: Option<u64>) {
        let deck = &result.deck;
        let recipe = &STARTERS[result.index].recipe;
        assert_eq!(deck.commander, recipe.commander);
        assert_eq!(deck.name, recipe.title);
        assert_eq!(deck.currency, currency);
        assert_eq!(deck.budget_cents, budget);
        assert_eq!(deck.count(), 100);
        assert!(deck.issues(catalog).is_empty());
        assert!((35..=40).contains(&deck.stats(catalog).lands));
        let price = estimate(deck, catalog);
        assert_eq!(price.missing, 0);
        assert_eq!(price.known_cents, result.cost);
        assert!(budget.is_none_or(|cap| result.cost <= cap));
        assert_eq!(result.adapted, deck.cards != recipe.deck().cards);
    }

    #[test]
    fn originals_are_sorted_and_an_exact_budget_keeps_the_selected_list() {
        let catalog = &Catalog::load();
        for currency in [Currency::Eur, Currency::Usd] {
            let all = find(catalog, currency, None, None);
            assert_eq!(all.len(), STARTERS.len());
            assert!(all.is_sorted_by_key(|m| m.cost));
            for result in all {
                check(&result, catalog, currency, None);
                assert!(!result.adapted);
                let cap = Some(result.cost);
                let selected = find(catalog, currency, cap, Some(result.index));
                assert_eq!(selected.len(), 1);
                assert_eq!(selected[0].index, result.index);
                assert!(!selected[0].adapted);
                check(&selected[0], catalog, currency, cap);
            }
            assert!(find(catalog, currency, None, Some(STARTERS.len())).is_empty());
            assert!(find(catalog, currency, Some(0), None).is_empty());
        }
    }

    #[test]
    fn originals_rank_ahead_of_a_cheaper_one_card_adaptation() {
        let base = Catalog::load();
        let first = STARTERS[0].recipe.deck();
        let second = STARTERS[1].recipe.deck();
        let cut = first
            .cards
            .keys()
            .find(|&name| {
                first.cards[name] == 1
                    && !second.cards.contains_key(name)
                    && name != &second.commander
                    && !is_land(base.get(name).unwrap())
            })
            .unwrap();
        // All cards outside the first list cost two cents. A single swap
        // brings it down to 101 cents, below the untouched second list.
        let mut market = Snapshot::default();
        for card in base.cards() {
            let cents = if card.name == *cut {
                500
            } else if card.name == first.commander || first.cards.contains_key(&card.name) {
                1
            } else {
                2
            };
            market.prices.insert(
                card.name.clone(),
                Quote {
                    eur_cents: Some(cents),
                    ..Quote::default()
                },
            );
        }
        let catalog = &base.repriced(&market);
        let matches = find(catalog, Currency::Eur, Some(200), None);
        assert!(matches.is_sorted_by_key(|m| (m.adapted, m.cost)));
        let original = matches.iter().find(|m| m.index == 1).unwrap();
        let adapted = matches.iter().find(|m| m.index == 0).unwrap();
        assert!(!original.adapted && adapted.adapted && original.cost > adapted.cost);
        assert_eq!(adapted.cost, 101);
        assert!(!adapted.deck.cards.contains_key(cut));
        for (name, count) in &first.cards {
            if name != cut {
                assert_eq!(adapted.deck.cards.get(name), Some(count));
            }
        }
        for result in &matches {
            check(result, catalog, Currency::Eur, Some(200));
        }
    }

    #[test]
    fn missing_prices_require_a_fully_priced_rebuild_with_the_same_commander() {
        let base = Catalog::load();
        let deck = STARTERS[0].recipe.deck();
        let missing = deck
            .cards
            .keys()
            .find(|name| !is_land(base.get(name).unwrap()))
            .unwrap();
        let mut market = Snapshot::default();
        for card in base.cards() {
            if card.name != *missing {
                market.prices.insert(
                    card.name.clone(),
                    Quote {
                        usd_cents: Some(2),
                        ..Quote::default()
                    },
                );
            }
        }
        let catalog = &base.repriced(&market);
        assert!(find(catalog, Currency::Usd, None, Some(0)).is_empty());
        assert!(find(catalog, Currency::Usd, Some(199), Some(0)).is_empty());
        let matches = find(catalog, Currency::Usd, Some(200), Some(0));
        assert_eq!(matches.len(), 1);
        check(&matches[0], catalog, Currency::Usd, Some(200));
        assert!(matches[0].adapted);
        assert!(!matches[0].deck.cards.contains_key(missing));
        assert!(find(catalog, Currency::Eur, Some(200), Some(0)).is_empty());
    }
}
