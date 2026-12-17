//! Exercise the same embedded cards, recipes, and editing operations as the builder.
use crate::{catalog::Catalog, deck::Deck, recommended::RECIPES};

fn led_by(commander: &str) -> Deck {
    Deck {
        commander: commander.to_owned(),
        ..Deck::default()
    }
}

#[test]
fn a_removed_recipe_spell_can_be_restored_from_suggestions() {
    let catalog = Catalog::load();
    for recipe in RECIPES {
        let mut deck = recipe.deck();
        let spell = deck
            .cards
            .iter()
            .find(|(name, count)| **count == 1 && catalog.get(name).unwrap().mana_value > 0.0)
            .map(|(name, _)| name.clone())
            .expect("recipe needs a singleton spell");

        deck.remove(&spell);
        assert_eq!(deck.count(), 99);
        assert!(!deck.issues(&catalog).is_empty());
        let picks = deck.suggestions(&catalog);
        let pick = picks
            .iter()
            .find(|p| p.name == spell)
            .unwrap_or_else(|| panic!("{} did not suggest restoring {spell}", deck.name));
        assert!(!pick.reason.trim().is_empty());
        deck.add(catalog.get(&pick.name).unwrap(), &catalog)
            .unwrap();
        assert_eq!(deck.cards, recipe.deck().cards);
        assert!(deck.issues(&catalog).is_empty(), "{}", deck.name);
    }
}

#[test]
fn switching_commanders_rechecks_both_faces_and_activated_mana_costs() {
    let catalog = Catalog::load();
    let valki = catalog.get("Valki, God of Lies").unwrap();
    let mut deck = led_by(&valki.name);
    deck.cards.insert("Swamp".into(), 98);
    // Valki's back face adds red. The colorless artifact has red in its rules text.
    let bosh = catalog.get("Bosh, Iron Golem").unwrap();
    deck.add(bosh, &catalog).unwrap();
    assert!(deck.issues(&catalog).is_empty());

    deck.commander = "Yargle, Glutton of Urborg".into();
    assert!(!deck.issues(&catalog).is_empty());
    deck.remove(&bosh.name);
    assert!(deck.add(bosh, &catalog).is_err());
    assert!(deck.add(valki, &catalog).is_err());
    deck.add(catalog.get("Westvale Abbey").unwrap(), &catalog)
        .unwrap();
    assert!(deck.issues(&catalog).is_empty());
}

#[test]
fn saved_front_face_aliases_cannot_bypass_singleton_in_either_zone() {
    let catalog = Catalog::load();
    let valki = catalog.get("Valki, God of Lies").unwrap();
    let mut deck = led_by(&valki.name);
    deck.cards.insert("Swamp".into(), 97);
    deck.add(catalog.get("Westvale Abbey").unwrap(), &catalog)
        .unwrap();

    // Keep the size legal so a size warning cannot mask a missed duplicate.
    for alias in ["valki, god of lies", "Westvale Abbey"] {
        deck.cards.insert(alias.into(), 1);
        assert_eq!(deck.count(), 100);
        assert!(!deck.issues(&catalog).is_empty(), "{alias}");
        deck.remove(alias);
    }
    deck.add(catalog.get("Swamp").unwrap(), &catalog).unwrap();
    assert!(deck.issues(&catalog).is_empty());
}

#[test]
fn nazgul_limit_survives_normalization_removal_and_saved_deck_validation() {
    let catalog = Catalog::load();
    let mut deck = led_by("Syr Konrad, the Grim");
    deck.cards.insert("Swamp".into(), 89);
    let nazgul = catalog.get("nazgul").unwrap();
    for _ in 0..9 {
        deck.add(nazgul, &catalog).unwrap();
    }
    assert!(deck.add(catalog.get("Nazgûl").unwrap(), &catalog).is_err());
    assert_eq!(deck.cards["Nazgûl"], 9);

    deck.cards.insert("Nazgûl".into(), 10);
    assert_eq!(deck.count(), 100);
    assert!(!deck.issues(&catalog).is_empty());
    deck.remove("Nazgûl");
    deck.add(catalog.get("Swamp").unwrap(), &catalog).unwrap();
    assert!(deck.issues(&catalog).is_empty());
}

#[test]
fn unrestricted_copies_can_include_the_commander() {
    let catalog = Catalog::load();
    let cid = catalog.get("Cid, Timeless Artificer").unwrap();
    let mut deck = led_by(&cid.name);
    deck.cards.insert("Island".into(), 97);
    deck.add(cid, &catalog).unwrap();
    deck.add(cid, &catalog).unwrap();
    assert!(deck.issues(&catalog).is_empty());
    assert_eq!(deck.stats(&catalog).curve[4], 3);
    deck.remove(&cid.name);
    assert_eq!(deck.cards[&cid.name], 1);
    assert_eq!(deck.commander, cid.name);
    assert_eq!(deck.count(), 99);
}

#[test]
fn curve_uses_front_faces_and_average_uses_uncapped_mana_values() {
    let catalog = Catalog::load();
    let mut deck = led_by("The Ur-Dragon");
    for name in [
        "Dryad Arbor",
        "Riverglide Pathway",
        "Ornithopter",
        "Bala Ged Recovery",
        "Blightsteel Colossus",
    ] {
        deck.add(catalog.get(name).unwrap(), &catalog).unwrap();
    }
    let stats = deck.stats(&catalog);
    assert_eq!(stats.lands, 2);
    assert_eq!(stats.curve, [1, 0, 0, 1, 0, 0, 0, 2]);
    // The commander, Ornithopter, Recovery, and Colossus cost 9, 0, 3, and 12.
    assert!((stats.average - 6.0).abs() < 0.001);
}

#[test]
fn suggested_cards_are_playable_and_disappear_after_adding_them() {
    let catalog = Catalog::load();
    for name in [
        "Kozilek, the Great Distortion",
        "Teferi, Temporal Archmage",
        "Grist, the Hunger Tide",
        "Kenrith, the Returned King",
    ] {
        let commander = catalog.get(name).unwrap();
        let mut deck = led_by(name);
        deck.add(catalog.get("Sol Ring").unwrap(), &catalog)
            .unwrap();
        let picks = deck.suggestions(&catalog);
        assert!(!picks.is_empty(), "{name}");
        for pick in picks {
            let card = catalog.get(&pick.name).unwrap();
            assert!(!pick.reason.trim().is_empty(), "{}", card.name);
            assert!(!deck.cards.contains_key(&card.name), "{}", card.name);
            assert!(
                card.colors.chars().all(|c| commander.colors.contains(c)),
                "{name}: {}",
                card.name
            );
            if commander.colors.is_empty() {
                assert!(!matches!(
                    card.name.as_str(),
                    "Command Tower" | "Arcane Signet" | "Commander's Sphere"
                ));
            }
            deck.add(card, &catalog).unwrap();
        }
        for next in deck.suggestions(&catalog) {
            assert!(
                !deck.cards.contains_key(&next.name),
                "{name}: {}",
                next.name
            );
        }
    }
}

#[test]
fn full_decks_swap_suggestions_without_losing_a_card_on_error() {
    let catalog = Catalog::load();
    for recipe in RECIPES {
        let mut deck = recipe.deck();
        let original = deck.cards.clone();
        let replacement = deck.suggestions(&catalog).remove(0);
        let incoming = catalog.get(&replacement.name).unwrap();
        let mut cards = original.keys();
        let outgoing = cards.next().unwrap();
        let duplicate = cards
            .find(|n| !catalog.get(n).unwrap().type_line.contains("Land"))
            .unwrap();
        assert!(
            deck.swap(outgoing, catalog.get(duplicate).unwrap(), &catalog)
                .is_err()
        );
        assert_eq!(deck.cards, original);
        deck.swap(outgoing, incoming, &catalog).unwrap();
        assert_eq!(deck.count(), 100);
        assert!(deck.issues(&catalog).is_empty());
        assert_eq!(deck.cards[&incoming.name], 1);
    }
}

#[test]
fn special_commanders_prompt_for_manual_review() {
    let catalog = Catalog::load();
    for name in ["The Prismatic Piper", "Whtz, the Bibliophile"] {
        let mut deck = led_by(name);
        deck.cards.insert("Wastes".into(), 99);
        assert!(
            deck.issues(&catalog)
                .iter()
                .any(|issue| issue.contains("manually"))
        );
    }
    assert_eq!(
        catalog.get("The Ur-Dragon").unwrap().characteristics,
        "10/10"
    );
}

#[test]
fn offline_covers_match_the_catalog_printings_and_artist_credits() {
    let catalog = Catalog::load();
    let mut ids = std::collections::HashSet::new();
    for recipe in RECIPES
        .iter()
        .chain(crate::starters::STARTERS.iter().map(|s| &s.recipe))
        .chain(crate::meta::META.iter().map(|m| &m.recipe))
    {
        let card = catalog.get(recipe.commander).unwrap();
        assert!(!card.artist.trim().is_empty(), "{}", recipe.commander);
        ids.insert(card.image_id.as_str());
        let (_, image) = crate::COVERS
            .iter()
            .find(|(id, _)| *id == card.image_id)
            .unwrap_or_else(|| panic!("Run tools/refresh_covers.py for {}", recipe.commander));
        assert!(image.starts_with(&[0xff, 0xd8]) && image.ends_with(&[0xff, 0xd9]));
    }
    assert_eq!(ids.len(), crate::COVERS.len());
}

#[test]
fn starter_budget_versions_survive_export_and_fit_both_markets() {
    let catalog = &Catalog::load();
    for market in [crate::pricing::Currency::Eur, crate::pricing::Currency::Usd] {
        let results = crate::starter_finder::find(catalog, market, Some(800), None);
        assert!(results.iter().any(|entry| entry.adapted));
        for found in results {
            let deck = found.deck;
            assert_eq!(deck.count(), 100);
            assert!(deck.issues(catalog).is_empty());
            assert!(found.cost <= 800);
            assert_eq!(deck.budget_cents, Some(800));
            assert_eq!(crate::pricing::estimate(&deck, catalog).missing, 0);
            let restored = crate::library::import(&crate::library::export(&deck), catalog).unwrap();
            assert_eq!(restored.cards, deck.cards);
            assert_eq!(restored.commander, deck.commander);
        }
    }
}
