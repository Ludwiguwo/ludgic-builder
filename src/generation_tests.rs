//! End-to-end checks for budget generation using the bundled paper card data.
use crate::{
    catalog::Catalog,
    deck::{Deck, is_land},
    generate::complete,
    library,
    pricing::{Currency, estimate},
    updates::{Quote, Snapshot},
};

fn draft(catalog: &Catalog, leader: &str, currency: Currency, cents: u64) -> Deck {
    Deck {
        name: format!("Budget build · {leader}"),
        commander: catalog.get(leader).unwrap().name.clone(),
        currency,
        budget_cents: Some(cents),
        ..Deck::default()
    }
}

fn verify(input: &Deck, catalog: &Catalog) -> Deck {
    let leader = &input.commander;
    let currency = input.currency;
    let limit = input.budget_cents.unwrap();
    let result = complete(input, catalog).unwrap_or_else(|e| {
        panic!(
            "{leader} at {} failed to generate. {e}",
            currency.format(limit)
        )
    });
    assert_eq!(result.name, input.name);
    assert_eq!(&result.commander, leader);
    assert_eq!(result.currency, currency);
    assert_eq!(result.budget_cents, Some(limit));
    for (name, &count) in &input.cards {
        assert!(
            result.cards[name] >= count,
            "{leader} lost a copy of {name}"
        );
    }
    assert_eq!(result.cards.values().sum::<u32>(), 99, "{leader}");
    let issues = result.issues(catalog);
    assert!(issues.is_empty(), "{leader} {issues:?}");

    // Recompute the price independently so a missing commander or a stack of
    // basic lands counted only once cannot make a deck appear affordable.
    let mut total = 0_u64;
    let mut lands = 0;
    let mut spells = 0;
    let mut early_plays = 0;
    let mut mana_colors = String::new();
    let commander = catalog.get(leader).unwrap();
    let copies =
        std::iter::once((leader, 1)).chain(result.cards.iter().map(|(name, &qty)| (name, qty)));
    for (name, qty) in copies {
        let card = catalog.get(name).unwrap();
        let price = currency
            .price(card)
            .unwrap_or_else(|| panic!("{name} has no {currency:?} price"));
        total += u64::from(price) * u64::from(qty);
        if is_land(card) {
            lands += qty;
            mana_colors.push_str(&card.colors);
        } else if name != leader {
            spells += 1;
            if card.mana_value <= 3.0 {
                early_plays += qty;
            }
        }
    }
    assert!(
        total <= limit,
        "{leader} costs {total} cents, limit {limit}"
    );
    let estimated = estimate(&result, catalog);
    assert_eq!(estimated.missing, 0);
    assert_eq!(estimated.known_cents, total);
    assert!((32..=42).contains(&lands), "{leader} has {lands} lands");
    assert!(spells >= 50, "{leader} has only {spells} distinct spells");
    assert!(
        early_plays >= 8,
        "{leader} has only {early_plays} early plays"
    );
    for color in commander.colors.chars() {
        assert!(mana_colors.contains(color), "{leader} has no {color} lands");
    }

    let json = serde_json::to_vec(&result).unwrap();
    let from_disk: Deck = serde_json::from_slice(&json).unwrap();
    let from_clipboard = library::import(&library::export(&from_disk), catalog).unwrap();
    assert_eq!(serde_json::to_vec(&from_clipboard).unwrap(), json);
    result
}

#[test]
fn generates_complete_priced_decks_from_real_commanders() {
    let catalog = &Catalog::load();
    for (leader, currency, limit) in [
        ("Krenko, Mob Boss", Currency::Eur, 2_500),
        ("Kozilek, the Great Distortion", Currency::Usd, 9_999),
        ("Valki, God of Lies", Currency::Eur, 4_975),
        ("Muldrotha, the Gravetide", Currency::Usd, 5_000),
        ("Atraxa, Praetors' Voice", Currency::Eur, 8_000),
        ("The Ur-Dragon", Currency::Usd, 10_000),
    ] {
        verify(&draft(catalog, leader, currency, limit), catalog);
    }
}

#[test]
fn completes_a_saved_draft_without_spending_its_budget_twice() {
    let catalog = &Catalog::load();
    let mut input = draft(catalog, "Niv-Mizzet, Parun", Currency::Usd, 4_995);
    input.cards = [
        ("Mountain".into(), 5),
        ("Island".into(), 6),
        ("Counterspell".into(), 1),
        ("Thought Vessel".into(), 1),
    ]
    .into();
    verify(&input, catalog);

    // The existing cards fit exactly, leaving nothing for the empty slots.
    input.budget_cents = Some(estimate(&input, catalog).known_cents);
    assert!(complete(&input, catalog).is_err());
}

#[test]
fn rejects_incompatible_duplicate_and_excess_cards() {
    let catalog = &Catalog::load();
    let mut input = draft(catalog, "Krenko, Mob Boss", Currency::Usd, 10_000);
    for (name, quantity) in [("Island", 1), ("Sol Ring", 2), ("Mountain", 100)] {
        input.cards = [(name.to_owned(), quantity)].into();
        assert!(complete(&input, catalog).is_err(), "{name}");
    }
}

#[test]
fn regenerating_uses_updated_market_prices_down_to_the_last_cent() {
    // All cards cost fifty US cents except one that only has an EUR quote.
    // Pricing every slot equally leaves exactly one possible USD total.
    let original = Catalog::load();
    let prices = original
        .cards()
        .iter()
        .map(|card| {
            let quote = Quote {
                eur_cents: Some(100),
                usd_cents: (card.name != "Thought Vessel").then_some(50),
                ..Default::default()
            };
            (card.name.clone(), quote)
        })
        .collect();
    let updated = original.repriced(&Snapshot {
        date: original.price_date().to_owned(),
        prices,
    });
    let mut input = draft(
        &original,
        "Kenrith, the Returned King",
        Currency::Usd,
        5_000,
    );
    let result = verify(&input, &updated);
    assert_eq!(estimate(&result, &updated).known_cents, 5_000);
    input.budget_cents = Some(4_999);
    assert!(complete(&input, &updated).is_err());
    input.budget_cents = Some(10_000);
    input.cards.insert("Thought Vessel".into(), 1);
    assert!(complete(&input, &updated).is_err());
    input.currency = Currency::Eur;
    verify(&input, &updated);
}

#[test]
#[ignore = "Checks 64 generated decks. Run explicitly after refreshing the catalog."]
fn all_color_identities_in_both_markets() {
    let catalog = &Catalog::load();
    let mut identities = std::collections::BTreeSet::new();
    for card in catalog.cards() {
        if !card.commander
            || card.eur_cents.is_none_or(|p| p > 3_000)
            || card.usd_cents.is_none_or(|p| p > 3_000)
            || card.text.contains("Rulebreaker —")
            || card.text.contains("choose a color before the game begins")
            || !identities.insert(&card.colors)
        {
            continue;
        }
        for currency in [Currency::Eur, Currency::Usd] {
            let input = draft(catalog, &card.name, currency, 10_000);
            let deck = verify(&input, catalog);
            let total = estimate(&deck, catalog).known_cents;
            println!(
                "{} ({}) · {} · {} lands",
                card.name,
                card.colors,
                currency.format(total),
                deck.stats(catalog).lands
            );
        }
    }
    assert_eq!(identities.len(), 32);
}
