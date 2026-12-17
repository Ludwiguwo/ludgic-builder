//! Prices and budgets use integer cents throughout.
use serde::{Deserialize, Serialize};

use crate::catalog::{Card, Catalog};
use crate::deck::Deck;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Currency {
    #[default]
    Eur,
    Usd,
}

impl Currency {
    pub fn price(&self, card: &Card) -> Option<u32> {
        match self {
            Self::Eur => card.eur_cents,
            Self::Usd => card.usd_cents,
        }
    }

    pub fn format(&self, cents: u64) -> String {
        let symbol = match self {
            Self::Eur => '€',
            Self::Usd => '$',
        };
        let mut whole = (cents / 100).to_string();
        let mut position = whole.len();
        while position > 3 {
            position -= 3;
            whole.insert(position, ',');
        }
        format!("{symbol}{whole}.{:02}", cents % 100)
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::Eur => "EUR",
            Self::Usd => "USD",
        }
    }

    pub fn source(&self) -> &'static str {
        match self {
            Self::Eur => "Cardmarket",
            Self::Usd => "TCGplayer",
        }
    }
}

/// Accept an ungrouped amount with up to two decimal places. Blank clears the budget.
pub fn parse_budget(text: &str) -> Result<Option<u64>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let (whole, fraction) = text.split_once(['.', ',']).unwrap_or((text, "00"));
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole) || fraction.len() > 2 || !digits(fraction) {
        return Err(
            "Enter an amount like 19.95 or 19,95 without a sign or thousands separators.".into(),
        );
    }
    // Right-pad tenths to cents before parsing so even the u64 boundary is exact.
    format!("{whole}{fraction:0<2}")
        .parse::<u64>()
        .map(Some)
        .map_err(|_| "Budget is too large.".into())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Estimate {
    pub known_cents: u64,
    /// Copies with no price in the selected currency, including unknown cards.
    pub missing: u32,
}

impl Estimate {
    fn add(&mut self, price: Option<u32>, quantity: u32) {
        match price {
            Some(cents) => {
                let subtotal = u64::from(cents) * u64::from(quantity);
                self.known_cents = self.known_cents.saturating_add(subtotal);
            }
            None => self.missing = self.missing.saturating_add(quantity),
        }
    }
}

pub fn estimate(deck: &Deck, catalog: &Catalog) -> Estimate {
    total(deck, catalog, None)
}

/// Keep catalog filtering linear in the number of results. On a full list the
/// two largest distinct cuts suffice, since a card cannot replace itself.
pub struct BudgetFilter<'a> {
    deck: &'a Deck,
    room: i128,
    choosing: bool,
    cuts: [Option<(&'a str, u32)>; 2],
    full: bool,
}

impl<'a> BudgetFilter<'a> {
    pub fn new(deck: &'a Deck, catalog: &Catalog, choosing: bool) -> Option<Self> {
        let mut room =
            i128::from(deck.budget_cents?) - i128::from(estimate(deck, catalog).known_cents);
        let price = |name: &str| catalog.get(name).and_then(|c| deck.currency.price(c));
        let full = deck.count() == 100;
        let mut cuts: [Option<(&str, u32)>; 2] = [None; 2];
        if choosing {
            room += i128::from(price(&deck.commander).unwrap_or_default());
        } else if full {
            for (name, &qty) in &deck.cards {
                if qty == 0 {
                    continue;
                }
                let Some(cost) = price(name) else {
                    continue;
                };
                if cuts[0].is_none_or(|(_, p)| cost > p) {
                    cuts[1] = cuts[0];
                    cuts[0] = Some((name, cost));
                } else if cuts[1].is_none_or(|(_, p)| cost > p) {
                    cuts[1] = Some((name, cost));
                }
            }
        }
        Some(Self {
            deck,
            room,
            choosing,
            cuts,
            full,
        })
    }

    pub fn allows(&self, card: &Card) -> bool {
        let Some(price) = self.deck.currency.price(card).map(i128::from) else {
            return false;
        };
        let copies = self.deck.cards.get(&card.name).copied().unwrap_or_default();
        if self.choosing {
            // Moving a copy out of the mainboard doesn't require buying it again.
            return self.room >= if copies > 0 { 0 } else { price };
        }
        if copies.saturating_add(u32::from(card.name == self.deck.commander))
            >= crate::deck::copy_limit(card)
        {
            return false;
        }
        if self.full {
            return self
                .cuts
                .iter()
                .flatten()
                .any(|&(name, cost)| name != card.name && self.room + i128::from(cost) >= price);
        }
        self.room >= price
    }
}

/// Preview replacing one mainboard copy. The deck editor handles legality checks.
pub fn estimate_swap(deck: &Deck, catalog: &Catalog, outgoing: &str, incoming: &Card) -> Estimate {
    total(deck, catalog, Some((outgoing, incoming)))
}

fn total(deck: &Deck, catalog: &Catalog, swap: Option<(&str, &Card)>) -> Estimate {
    let price = |name: &str| catalog.get(name).and_then(|card| deck.currency.price(card));
    let mut result = Estimate::default();
    if !deck.commander.is_empty() {
        result.add(price(&deck.commander), 1);
    }
    for (name, &quantity) in &deck.cards {
        if let Some((outgoing, incoming)) = swap
            && name == outgoing
            && quantity > 0
        {
            result.add(price(name), quantity - 1);
            result.add(deck.currency.price(incoming), 1);
        } else {
            result.add(price(name), quantity);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_filter_accounts_for_trades_and_commander_changes() {
        let catalog = &Catalog::load();
        let mut deck = crate::recommended::RECIPES[0].deck();
        let ring = catalog.get("Sol Ring").unwrap();
        let dragon = catalog.get("Old Gnawbone").unwrap();
        let total = estimate(&deck, catalog).known_cents;
        deck.budget_cents = Some(total - 1);
        let swap = BudgetFilter::new(&deck, catalog, false).unwrap();
        assert!(!swap.allows(ring));
        assert!(swap.allows(catalog.get("Plains").unwrap()));
        assert!(
            BudgetFilter::new(&deck, catalog, true)
                .unwrap()
                .allows(dragon)
        );
        deck.budget_cents = Some(0);
        assert!(
            !BudgetFilter::new(&deck, catalog, false)
                .unwrap()
                .allows(ring)
        );
        deck.remove("Sol Ring");
        deck.budget_cents = Some(total - 1);
        assert!(
            !BudgetFilter::new(&deck, catalog, false)
                .unwrap()
                .allows(ring)
        );
        deck.budget_cents = Some(total);
        assert!(
            BudgetFilter::new(&deck, catalog, false)
                .unwrap()
                .allows(ring)
        );
    }

    #[test]
    fn currencies_select_one_market_without_fallback() {
        assert_eq!(Currency::default(), Currency::Eur);
        let mut card = Catalog::load().get("Sol Ring").unwrap().clone();
        card.eur_cents = Some(0);
        card.usd_cents = Some(210);
        assert_eq!(Currency::Eur.price(&card), Some(0));
        assert_eq!(Currency::Usd.price(&card), Some(210));
        card.eur_cents = None;
        assert_eq!(Currency::Eur.price(&card), None);
        for (currency, code, source) in [
            (Currency::Eur, "EUR", "Cardmarket"),
            (Currency::Usd, "USD", "TCGplayer"),
        ] {
            assert_eq!(currency.code(), code);
            assert_eq!(currency.source(), source);
            let json = serde_json::to_string(&currency).unwrap();
            assert_eq!(serde_json::from_str::<Currency>(&json).unwrap(), currency);
        }
    }

    #[test]
    fn formats_groups_and_two_decimal_places_without_rounding() {
        assert_eq!(Currency::Eur.format(0), "€0.00");
        assert_eq!(Currency::Usd.format(5), "$0.05");
        assert_eq!(Currency::Usd.format(99_999), "$999.99");
        assert_eq!(Currency::Eur.format(100_000), "€1,000.00");
        assert_eq!(
            Currency::Usd.format(u64::MAX),
            "$184,467,440,737,095,516.15"
        );
    }

    #[test]
    fn parses_budgets_in_exact_cents_and_distinguishes_zero_from_blank() {
        assert_eq!(parse_budget("  ").unwrap(), None);
        for (text, cents) in [
            ("0", 0),
            (" 125 ", 12_500),
            ("01,5", 150),
            ("2.9", 290),
            ("0,01", 1),
            ("19.99", 1999),
            ("184467440737095516.15", u64::MAX),
        ] {
            assert_eq!(parse_budget(text).unwrap(), Some(cents), "{text}");
        }
    }

    #[test]
    fn rejects_signs_grouping_incomplete_amounts_and_overflow() {
        for text in [
            "-1",
            "-0,01",
            "+1",
            "1.000",
            "1,000",
            "1,000.50",
            "1.000,50",
            "1 000",
            "1..2",
            "1,2,3",
            ".",
            "1,",
            "1e2",
            "NaN",
            "€20",
            "184467440737095516.16",
            "184467440737095517",
        ] {
            assert!(parse_budget(text).is_err(), "{text}");
        }
    }

    #[test]
    fn counts_commander_basics_and_unknown_copies_in_each_currency() {
        let catalog = Catalog::load();
        let mut deck = Deck::default();
        assert_eq!(estimate(&deck, &catalog), Estimate::default());
        deck.commander = "Krenko, Mob Boss".into();
        deck.cards.insert("mountain".into(), 37);
        deck.cards.insert("Unknown card".into(), 3);
        deck.cards.insert("Absent".into(), 0);
        let commander = catalog.get(&deck.commander).unwrap();
        let basic = catalog.get("Mountain").unwrap();
        for currency in [Currency::Eur, Currency::Usd] {
            deck.currency = currency;
            let leader = currency.price(commander);
            let land = currency.price(basic);
            let total = estimate(&deck, &catalog);
            assert_eq!(
                total.known_cents,
                u64::from(leader.unwrap_or_default()) + 37 * u64::from(land.unwrap_or_default())
            );
            assert_eq!(
                total.missing,
                3 + u32::from(leader.is_none()) + 37 * u32::from(land.is_none())
            );
        }
    }

    #[test]
    fn swap_preview_matches_a_real_swap_without_mutating_the_deck() {
        let catalog = Catalog::load();
        let mut deck = Deck {
            commander: "Krenko, Mob Boss".into(),
            cards: [("Mountain".into(), 9)].into(),
            ..Default::default()
        };
        let incoming = catalog.get("Sol Ring").unwrap();
        let preview = estimate_swap(&deck, &catalog, "Mountain", incoming);
        assert_eq!(deck.cards["Mountain"], 9);
        deck.swap("Mountain", incoming, &catalog).unwrap();
        assert_eq!(preview, estimate(&deck, &catalog));

        let mut unpriced = catalog.get("Arcane Signet").unwrap().clone();
        unpriced.eur_cents = None;
        let preview = estimate_swap(&deck, &catalog, "Sol Ring", &unpriced);
        deck.remove("Sol Ring");
        let remaining = estimate(&deck, &catalog);
        assert_eq!(preview.known_cents, remaining.known_cents);
        assert_eq!(preview.missing, remaining.missing + 1);
    }

    #[test]
    fn swap_replaces_one_unknown_copy_and_leaves_the_commander_alone() {
        let catalog = Catalog::load();
        let deck = Deck {
            commander: "Missing commander".into(),
            cards: [("Missing card".into(), 3)].into(),
            currency: Currency::Usd,
            ..Default::default()
        };
        let mut incoming = catalog.get("Sol Ring").unwrap().clone();
        incoming.eur_cents = Some(100);
        incoming.usd_cents = Some(250);
        let before = estimate(&deck, &catalog);
        assert_eq!(before.missing, 4);
        assert_eq!(
            estimate_swap(&deck, &catalog, &deck.commander, &incoming),
            before
        );
        assert_eq!(
            estimate_swap(&deck, &catalog, "Missing card", &incoming),
            Estimate {
                known_cents: 250,
                missing: 3
            }
        );
        incoming.usd_cents = None;
        assert_eq!(
            estimate_swap(&deck, &catalog, "Missing card", &incoming),
            before
        );
    }

    #[test]
    fn extreme_quantities_and_prices_saturate_without_wrapping() {
        let mut total = Estimate::default();
        total.add(Some(u32::MAX), u32::MAX);
        assert_eq!(total.known_cents, u64::from(u32::MAX).pow(2));
        total.add(Some(u32::MAX), 3);
        total.add(None, u32::MAX);
        total.add(None, 1);
        assert_eq!(total.known_cents, u64::MAX);
        assert_eq!(total.missing, u32::MAX);
    }
}
