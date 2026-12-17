//! Fill a draft against a single price snapshot. Existing cards are never traded.
use std::{cmp::Reverse, collections::HashSet};

use crate::{
    catalog::{Card, Catalog},
    deck::{Deck, THEMES, front_type, in_identity, is_land, mentions, roles},
    pricing::estimate,
    recommended::RECIPES,
};

const LAND_TARGET: u32 = 37;
const BASICS: [&str; 6] = ["Plains", "Island", "Swamp", "Mountain", "Forest", "Wastes"];

/// The builder works on a private copy. Only a fully priced, legal list can be returned.
pub fn complete(deck: &Deck, catalog: &Catalog) -> Result<Deck, String> {
    complete_with_inventory(deck, catalog, None)
}

/// Use marginal acquisition cost while picking individual copies. The stored
/// market quote stays intact, even when only some copies of a basic are owned.
pub fn complete_with_inventory(
    deck: &Deck,
    catalog: &Catalog,
    inventory: Option<&crate::collection::Inventory>,
) -> Result<Deck, String> {
    let cost = |deck: &Deck| match inventory {
        Some(stock) => estimate(&stock.missing(deck), catalog),
        None => estimate(deck, catalog),
    };
    let budget = deck
        .budget_cents
        .ok_or("Set a total budget before generating a deck.")?;
    if deck.count() > 100 {
        return Err("Remove cards until the list has at most 100 including its commander.".into());
    }
    if let Some(issue) = deck.partial_issues(catalog).into_iter().next() {
        return Err(issue);
    }
    let leader = catalog
        .get(&deck.commander)
        .ok_or("Choose a commander first.")?;
    let currency = deck.currency;
    let mut result = deck.clone();
    let mut owned = HashSet::new();
    let mut balance = Balance::default();
    let mut mana = Mana::default();
    let mut themes = [0_u32; THEMES.len()];
    let mut lands = 0;
    for (name, count) in std::iter::once((&deck.commander, 1))
        .chain(deck.cards.iter().map(|(name, &count)| (name, count)))
    {
        let card = catalog
            .get(name)
            .ok_or_else(|| format!("{name} is unavailable."))?;
        if currency.price(card).is_none() {
            return Err(format!(
                "{} has no {} price. Switch markets or change this card.",
                card.name,
                currency.code()
            ));
        }
        owned.insert(card.name.as_str());
        if is_land(card) {
            lands += count;
            mana.add_source(card, count);
        } else {
            let text = card.text.to_ascii_lowercase();
            balance.add(Spell::new(card, &text), count);
            mana.count_pips(card, count);
            for (hits, (_, terms)) in themes.iter_mut().zip(THEMES) {
                if mentions(&text, terms) {
                    *hits += count;
                }
            }
        }
    }

    let mut current = cost(deck).known_cents;
    if current > budget {
        return Err(format!(
            "Your current cards already cost {}. Raise the budget or choose cheaper cards.",
            currency.format(current)
        ));
    }
    let open = 100 - deck.count();
    if open == 0 {
        return Ok(result);
    }
    let mut need_lands = LAND_TARGET.saturating_sub(lands).min(open) as usize;
    let need_spells = open as usize - need_lands;
    let plan = Strategy::new(leader, &themes);
    let mut spells = Vec::new();
    let mut sources = Vec::new();
    for (rank, card) in catalog.cards().iter().enumerate() {
        let Some(cents) = currency.price(card).map(u64::from) else {
            continue;
        };
        if !in_identity(card, leader)
            || (leader.colors.is_empty()
                && mentions(
                    &card.text,
                    &[
                        "commander's color identity",
                        "choose a color",
                        "choose a basic land type",
                    ],
                ))
        {
            continue;
        }
        let basic = BASICS.contains(&card.name.as_str());
        if !basic && owned.contains(card.name.as_str()) {
            continue;
        }
        // EDHREC order is a tiebreaker across plans, with diminishing returns
        // so cheap, less popular synergy pieces can displace generic staples.
        let available = inventory.map_or(0, |stock| {
            stock
                .cards()
                .get(&card.name)
                .copied()
                .unwrap_or(0)
                .saturating_sub(deck.cards.get(&card.name).copied().unwrap_or(0))
        });
        let popularity = 75 - 5 * (rank + 1).ilog2() as i32;
        if is_land(card) {
            if need_lands == 0 || !usable_source(card, leader) {
                continue;
            }
            let copies = if basic { need_lands } else { 1 };
            sources.extend((0..copies).map(|i| {
                let owned = i < available as usize;
                Choice {
                    card,
                    cents: if owned { 0 } else { cents },
                    score: popularity + if owned { 32 } else { 0 },
                    detail: basic,
                }
            }));
        } else if need_spells > 0 {
            // The generic mana symbol in a normal cost can be paid by any
            // source, but an explicit {C} requires colorless mana.
            if !leader.colors.is_empty() && card.mana_cost.contains("{C}") {
                continue;
            }
            let text = card.text.to_ascii_lowercase();
            let detail = Spell::new(card, &text);
            spells.push(Choice {
                card,
                cents: if available > 0 { 0 } else { cents },
                score: popularity + plan.affinity(card, &text) + if available > 0 { 55 } else { 0 },
                detail,
            });
        }
    }
    if sources.len() < need_lands || spells.len() < need_spells {
        return Err(format!(
            "Too few compatible cards have {} prices. Try the other market.",
            currency.code()
        ));
    }
    spells.sort_by_key(|pick| pick.cents);
    sources.sort_by_key(|pick| pick.cents);
    // Even at the cheapest end of a multicolor budget, reserve a source of
    // each missing color before the other spells compete for those cents.
    if need_lands >= leader.colors.len() {
        for (i, color) in COLORS.iter().enumerate() {
            if leader.colors.contains(*color) && mana.supplied[i] == 0 {
                let index = sources
                    .iter()
                    .position(|p| p.card.colors.contains(*color))
                    .ok_or("Missing a priced mana source. Try switching markets.")?;
                let pick = sources.remove(index);
                result.add(pick.card, catalog)?;
                mana.add_source(pick.card, 1);
                current += pick.cents;
                need_lands -= 1;
            }
        }
    }
    let spell_floor = minimum(&spells, need_spells);
    let land_floor = minimum(&sources, need_lands);
    let target = current + spell_floor + land_floor;
    if target > budget {
        return Err(format!(
            "For a balanced list with these cards, try a budget of at least {} or choose a cheaper commander.",
            currency.format(target)
        ));
    }

    // Leave room for good fixing, especially in multicolor decks. Anything
    // left unspent by spells can also go into the mana base.
    let mut remaining = budget - current;
    let fixing = if need_lands > 0 {
        (budget - target) / 7
    } else {
        0
    };
    for slots in (1..=need_spells).rev() {
        let next = select(
            &mut spells,
            slots,
            remaining - land_floor - fixing,
            |pick| balance.priority(pick.detail, &plan),
        );
        result.add(next.card, catalog)?;
        remaining -= next.cents;
        balance.add(next.detail, 1);
        mana.count_pips(next.card, 1);
    }
    for slots in (1..=need_lands).rev() {
        let next = select(&mut sources, slots, remaining, |pick| {
            mana.priority(pick.card, pick.detail, leader)
        });
        result.add(next.card, catalog)?;
        remaining -= next.cents;
        mana.add_source(next.card, 1);
    }
    if let Some(issue) = result.issues(catalog).into_iter().next() {
        return Err(issue);
    }
    let final_price = cost(&result);
    if final_price.missing > 0 || final_price.known_cents > budget {
        return Err("Unable to price a complete deck within this budget.".into());
    }
    Ok(result)
}

#[derive(Clone, Copy)]
struct Choice<'a, T> {
    card: &'a Card,
    cents: u64,
    score: i32,
    detail: T,
}

fn minimum<T>(pool: &[Choice<'_, T>], count: usize) -> u64 {
    pool[..count].iter().map(|c| c.cents).sum()
}

/// The pool is sorted by price. Reserve the cheapest possible finish before
/// taking a card. If the pick itself was in that reserve, the next cheapest
/// card fits too, because we could already afford the first 'slots' cards.
fn select<'a, T>(
    pool: &mut Vec<Choice<'a, T>>,
    slots: usize,
    room: u64,
    priority: impl Fn(&Choice<'a, T>) -> i32,
) -> Choice<'a, T> {
    let average = room / slots as u64;
    let ceiling = (room - minimum(pool, slots - 1)).min(average.saturating_mul(4));
    let index = pool
        .iter()
        .enumerate()
        .take_while(|(_, c)| c.cents <= ceiling)
        .max_by_key(|(_, c)| {
            let premium = (c.cents * 6 / average.max(1)) as i32;
            (c.score + priority(c) - premium, Reverse(c.cents))
        })
        .expect("the cheapest remaining card fits the reserved budget")
        .0;
    pool.remove(index)
}

struct Strategy<'a> {
    words: HashSet<&'a str>,
    kinds: Vec<&'a str>,
    rewards: Vec<&'static str>,
    signature: HashSet<&'static str>,
    themes: Vec<crate::deck::Theme>,
    tribal: bool,
    spell_focus: bool,
    big_mana: bool,
}

impl<'a> Strategy<'a> {
    fn new(leader: &'a Card, hits: &[u32]) -> Self {
        let words: HashSet<_> = leader
            .text
            .split(|ch: char| !ch.is_alphabetic())
            .filter(|s| s.starts_with(char::is_uppercase))
            .collect();
        let signature = RECIPES
            .iter()
            .find(|r| r.commander == leader.name)
            .into_iter()
            .flat_map(|r| r.cards.lines())
            .filter_map(|line| Some(line.split_once(' ')?.1))
            .collect();
        let text = leader.text.to_ascii_lowercase();
        let themes = THEMES
            .iter()
            .zip(hits)
            .filter(|((_, terms), hits)| **hits >= 4 || mentions(&text, terms))
            .map(|(&theme, _)| theme)
            .collect();
        let kinds: Vec<_> = front_type(leader)
            .split_once(" — ")
            .map(|(_, kinds)| kinds.split_whitespace().collect())
            .unwrap_or_default();
        let tribal = kinds.iter().any(|kind| words.contains(kind));
        // A commander that rewards a keyword wants other cards that supply it,
        // beyond merely sharing the commander's creature type.
        let rewards = [
            ("with deathtouch", "deathtouch"),
            ("with flying", "flying"),
            ("with lifelink", "lifelink"),
            ("with trample", "trample"),
            ("legendary permanent", "legendary"),
            ("legendary spell", "legendary"),
            ("unblocked attacker", "can't be blocked"),
            ("deals combat damage to a player", "can't be blocked"),
            ("you draw a card", "draw a card"),
        ]
        .into_iter()
        .filter_map(|(trigger, term)| text.contains(trigger).then_some(term))
        .collect();
        Self {
            words,
            kinds,
            rewards,
            signature,
            themes,
            tribal,
            spell_focus: mentions(
                &text,
                &["instant or sorcery", "noncreature spell", "magecraft"],
            ),
            big_mana: leader.mana_value >= 6.,
        }
    }

    fn affinity(&self, card: &Card, text: &str) -> i32 {
        let ty = front_type(card);
        let mut bonus = 0;
        if self.signature.contains(card.name.as_str()) {
            bonus += 45;
        }
        if let Some((_, kinds)) = ty.split_once(" — ") {
            if let Some(kind) = kinds.split_whitespace().find(|k| self.words.contains(k)) {
                bonus += if card.text.contains(kind) { 65 } else { 52 };
            } else if self.themes.is_empty()
                && kinds.split_whitespace().any(|k| self.kinds.contains(&k))
            {
                bonus += 22;
            }
        }
        if mentions(text, &self.rewards)
            || (self.rewards.contains(&"legendary") && ty.contains("Legendary"))
        {
            bonus += 46;
        }
        if self.themes.iter().any(|(label, terms)| {
            mentions(text, terms)
                || match *label {
                    "Enchantments" => ty.contains("Enchantment"),
                    "Equipment" => ty.contains("Equipment"),
                    "Artifacts" => ty.contains("Artifact"),
                    "Spellslinger" => ty.contains("Instant") || ty.contains("Sorcery"),
                    _ => false,
                }
        }) {
            bonus += 32;
        }
        if card.mana_value > 7. && !self.big_mana {
            bonus -= 25;
        }
        bonus
    }
}

#[derive(Clone, Copy)]
struct Spell {
    roles: [bool; 3],
    creature: bool,
    band: usize,
}

impl Spell {
    fn new(card: &Card, text: &str) -> Self {
        let mut roles = roles(text);
        // Cycling alone doesn't provide card advantage. Lands on the back of
        // a spell don't count as ramp, and cheap ramp matters most.
        if text.contains("cycling") && text.matches("draw a card").count() == 1 {
            roles[1] = false;
        }
        roles[0] &= card.mana_value <= 4. && !card.type_line.contains(" // Land");
        Self {
            roles,
            creature: front_type(card).contains("Creature"),
            band: match card.mana_value as usize {
                0..=2 => 0,
                3..=4 => 1,
                _ => 2,
            },
        }
    }
}

#[derive(Default)]
struct Balance {
    roles: [u32; 3],
    creatures: u32,
    curve: [u32; 3],
}

impl Balance {
    fn add(&mut self, spell: Spell, n: u32) {
        for (total, filled) in self.roles.iter_mut().zip(spell.roles) {
            *total += u32::from(filled) * n;
        }
        self.creatures += u32::from(spell.creature) * n;
        self.curve[spell.band] += n;
    }

    fn priority(&self, spell: Spell, plan: &Strategy) -> i32 {
        let goals = [if plan.big_mana { 12 } else { 10 }, 10, 9];
        let curve = if plan.big_mana {
            [22, 24, 17]
        } else {
            [24, 26, 13]
        };
        let creatures = if plan.spell_focus {
            14
        } else if plan.tribal {
            30
        } else {
            23
        };
        let mut score = 0;
        for (i, &goal) in goals.iter().enumerate() {
            if spell.roles[i] && self.roles[i] < goal {
                score += 43;
            }
        }
        if spell.creature {
            if self.creatures < creatures {
                score += 23;
            }
            if self.creatures >= creatures + 7 {
                score -= 50;
            }
        }
        // Highly ranked mana rocks are plentiful in every color. Leave room
        // for threats once the curve already has ample acceleration.
        if spell.roles[0] && self.roles[0] >= goals[0] + 2 {
            score -= 46;
        }
        if self.curve[spell.band] >= curve[spell.band] {
            score -= 52;
        }
        score
    }
}

fn usable_source(card: &Card, leader: &Card) -> bool {
    if leader.colors.is_empty() {
        return card.text.contains("{T}: Add {C}");
    }
    if matches!(
        card.name.as_str(),
        "Command Tower" | "Exotic Orchard" | "Evolving Wilds" | "Terramorphic Expanse"
    ) {
        return leader.colors.len() > 1;
    }
    if card.colors.is_empty() {
        return false;
    }
    if leader.colors.len() > 1 && card.colors.len() == 1 {
        return BASICS.contains(&card.name.as_str());
    }
    // A colored activation can give a land an identity without producing
    // that color. Count only the mana symbols in its tap ability.
    card.text.lines().any(|line| {
        let Some(mana) = line.trim_start_matches('(').strip_prefix("{T}: Add ") else {
            return false;
        };
        let mana = mana.split('.').next().unwrap_or_default();
        card.colors
            .chars()
            .all(|color| mana.contains(&format!("{{{color}}}")))
    })
}

const COLORS: [char; 5] = ['W', 'U', 'B', 'R', 'G'];

#[derive(Default)]
struct Mana {
    pips: [u32; 5],
    supplied: [u32; 5],
    nonbasic: u32,
}

impl Mana {
    fn count_pips(&mut self, card: &Card, count: u32) {
        for (i, color) in COLORS.iter().enumerate() {
            self.pips[i] += count * card.mana_cost.matches(*color).count() as u32;
        }
    }

    fn add_source(&mut self, card: &Card, count: u32) {
        if !BASICS.contains(&card.name.as_str()) {
            self.nonbasic += count;
        }
        for (i, color) in COLORS.iter().enumerate() {
            if card.colors.contains(*color) {
                self.supplied[i] += count;
            }
        }
    }

    fn priority(&self, card: &Card, basic: bool, leader: &Card) -> i32 {
        if leader.colors.is_empty() {
            return if basic && self.nonbasic >= 22 { 85 } else { 0 };
        }
        let mut urgency = 0;
        for (i, color) in COLORS.iter().enumerate() {
            if card.colors.contains(*color) {
                // Seed every identity color, including ones only used in abilities.
                urgency = urgency.max(20 * (9 + self.pips[i]) / (self.supplied[i] + 1));
            }
        }
        let fixing = if self.nonbasic < leader.colors.len() as u32 * 4 {
            match card.name.as_str() {
                "Command Tower" | "Exotic Orchard" => 170,
                "Evolving Wilds" | "Terramorphic Expanse" => 110,
                _ if !basic => 55,
                _ => 0,
            }
        } else if !basic {
            -90
        } else {
            0
        };
        urgency as i32 + fixing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pricing::Currency;

    fn start(name: &str, budget: u64) -> Deck {
        Deck {
            commander: name.into(),
            budget_cents: Some(budget),
            ..Deck::default()
        }
    }

    #[test]
    fn tribal_deck_has_payoffs_support_and_an_early_curve() {
        let c = &Catalog::load();
        let d = complete(&start("Krenko, Mob Boss", 2_500), c).unwrap();
        let mut goblins = 0;
        let mut support = [0; 3];
        for name in d.cards.keys() {
            let card = c.get(name).unwrap();
            if is_land(card) {
                continue;
            }
            goblins += usize::from(front_type(card).contains("Goblin"));
            for (filled, count) in roles(&card.text.to_ascii_lowercase())
                .into_iter()
                .zip(&mut support)
            {
                *count += usize::from(filled);
            }
        }
        let stats = d.stats(c);
        assert!(goblins >= 18, "{goblins} Goblins");
        assert!(support.iter().all(|n| *n >= 6), "{support:?}");
        assert!(stats.curve[..3].iter().sum::<u32>() >= 12);
        assert_eq!(stats.lands, LAND_TARGET);
    }

    #[test]
    fn a_full_deck_is_preserved_and_requires_its_exact_total() {
        let c = &Catalog::load();
        let mut d = RECIPES[1].deck();
        let cost = estimate(&d, c).known_cents;
        d.budget_cents = Some(cost);
        assert_eq!(complete(&d, c).unwrap().cards, d.cards);
        d.budget_cents = Some(cost - 1);
        assert!(complete(&d, c).is_err());
    }

    #[test]
    fn unsupported_commanders_and_invalid_limits_return_errors() {
        let c = &Catalog::load();
        for name in ["", "Sol Ring", "The Prismatic Piper"] {
            assert!(complete(&start(name, 10_000), c).is_err());
        }
        let mut d = start("Fynn, the Fangbearer", 0);
        assert!(complete(&d, c).is_err());
        d.budget_cents = None;
        assert!(complete(&d, c).is_err());
    }

    #[test]
    fn a_colorless_commander_gets_real_colorless_mana() {
        let c = &Catalog::load();
        let mut draft = start("Kozilek, the Great Distortion", u64::MAX);
        draft.currency = Currency::Usd;
        let result = complete(&draft, c).unwrap();
        assert_eq!(result.stats(c).lands, LAND_TARGET);
        for name in result.cards.keys() {
            let card = c.get(name).unwrap();
            assert!(card.colors.is_empty());
            if is_land(card) {
                assert!(card.text.contains("{T}: Add {C}"));
            }
            assert!(!card.text.contains("commander's color identity"));
        }
    }
}
