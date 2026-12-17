//! One commander and a mainboard. Names are stored in the catalog's canonical spelling.
use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::catalog::{Card, Catalog};
use crate::pricing::{Currency, estimate};
use crate::recommended::RECIPES;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Deck {
    pub name: String,
    pub commander: String,
    pub cards: BTreeMap<String, u32>,
    #[serde(default)]
    pub budget_cents: Option<u64>,
    #[serde(default)]
    pub purchase_cents: Option<u64>,
    #[serde(default)]
    pub currency: Currency,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub tags: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub considering: Vec<String>,
    #[serde(default)]
    pub versions: Vec<crate::ui::versions::Version>,
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub lands: u32,
    /// Nonlands including the commander, with a final bin for mana values 7 and up.
    pub curve: [u32; 8],
    pub average: f32,
}

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub name: String,
    pub reason: String,
    /// Exact mainboard key to pass to Deck::swap for a suggested saving.
    pub replace: Option<String>,
}

impl Suggestion {
    fn new(card: &Card, reason: impl Into<String>) -> Self {
        Self {
            name: card.name.clone(),
            reason: reason.into(),
            replace: None,
        }
    }
}

pub(crate) fn front_type(card: &Card) -> &str {
    card.type_line.split(" // ").next().unwrap_or_default()
}

pub(crate) fn is_land(card: &Card) -> bool {
    front_type(card)
        .split_whitespace()
        .any(|word| word == "Land")
}

// Ignore supertypes when matching a replacement. For example, a legendary
// artifact creature can fill the same slot as another creature.
pub(crate) fn main_type(card: &Card) -> &str {
    front_type(card)
        .split(" — ")
        .next()
        .and_then(|s| s.split_whitespace().next_back())
        .unwrap_or_default()
}

pub(crate) fn in_identity(card: &Card, commander: &Card) -> bool {
    card.colors.chars().all(|c| commander.colors.contains(c))
}

// Oracle exceptions override singleton. They apply to the commander slot, too.
pub(crate) fn copy_limit(card: &Card) -> u32 {
    if front_type(card).contains("Basic Land")
        || front_type(card).contains("Basic Snow Land")
        || card
            .text
            .contains("A deck can have any number of cards named")
    {
        return 100;
    }
    if let Some((_, rest)) = card.text.split_once("A deck can have up to ") {
        let numbers = [
            "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
            "eleven", "twelve",
        ];
        if let Some((number, _)) = rest.split_once(" cards named ") {
            return numbers
                .iter()
                .position(|&n| n == number)
                .map(|n| n as u32)
                .or_else(|| number.parse().ok())
                .unwrap_or(1);
        }
    }
    1
}

impl Deck {
    pub fn count(&self) -> u32 {
        self.cards
            .values()
            .copied()
            .fold(u32::from(!self.commander.is_empty()), u32::saturating_add)
    }

    pub fn add(&mut self, card: &Card, catalog: &Catalog) -> Result<(), String> {
        if self.count() >= 100 {
            return Err("Deck full. Remove a card before adding another.".into());
        }
        let card = catalog
            .get(&card.name)
            .ok_or_else(|| format!("{} is outside the Commander catalog.", card.name))?;
        let commander = catalog
            .get(&self.commander)
            .filter(|c| c.commander)
            .ok_or("Choose a commander first.")?;
        if !in_identity(card, commander) {
            return Err(format!(
                "{} is outside your commander's color identity.",
                card.name
            ));
        }
        // An older library can store a front-face alias or unaccented spelling.
        let copies = self
            .cards
            .iter()
            .filter(|(name, _)| catalog.get(name).is_some_and(|c| c.name == card.name))
            .map(|(_, &count)| count)
            .sum::<u32>()
            + u32::from(card.name == commander.name);
        let limit = copy_limit(card);
        if copies >= limit {
            return Err(format!("{} is already at its limit of {limit}.", card.name));
        }
        *self.cards.entry(card.name.clone()).or_default() += 1;
        self.considering.retain(|name| name != &card.name);
        Ok(())
    }

    /// Replace one mainboard card without losing the original on validation failure.
    pub fn swap(
        &mut self,
        outgoing: &str,
        incoming: &Card,
        catalog: &Catalog,
    ) -> Result<(), String> {
        if !self.cards.contains_key(outgoing) || outgoing == incoming.name {
            return Err("Choose a different card from the main deck.".into());
        }
        let mut next = self.clone();
        next.remove(outgoing);
        next.add(incoming, catalog)?;
        *self = next;
        Ok(())
    }

    pub fn remove(&mut self, name: &str) {
        if let Some(count) = self.cards.get_mut(name) {
            if *count > 1 {
                *count -= 1;
            } else {
                self.cards.remove(name);
            }
        }
    }

    // Validate saved and imported decks independently of the editor's add checks.
    pub fn issues(&self, catalog: &Catalog) -> Vec<String> {
        self.check(catalog, true)
    }

    pub(crate) fn partial_issues(&self, catalog: &Catalog) -> Vec<String> {
        self.check(catalog, false)
    }

    fn check(&self, catalog: &Catalog, require_full: bool) -> Vec<String> {
        let mut issues = Vec::new();
        let commander = catalog.get(&self.commander);
        if self.commander.is_empty() {
            issues.push("Choose a commander.".into());
        } else if !commander.is_some_and(|card| card.commander) {
            issues.push(format!("{} cannot be your commander.", self.commander));
        }

        if commander.is_some_and(|c| {
            c.text.contains("Rulebreaker —")
                || c.text.contains("choose a color before the game begins")
        }) {
            issues.push("This commander has special deck-building rules. Standard checks use only its printed colors. Review the list manually.".into());
        }
        let count = self.count();
        if require_full && count != 100 {
            issues.push(format!(
                "The deck needs 100 cards including its commander ({count}/100)."
            ));
        }
        let mut seen = BTreeMap::new();
        if let Some(commander) = commander {
            seen.insert(&commander.name, 1_u32);
        }
        for (name, &quantity) in &self.cards {
            let Some(card) = catalog.get(name) else {
                issues.push(format!("{name} is outside the Commander catalog."));
                continue;
            };
            if quantity == 0 {
                issues.push(format!("{name} has a quantity of zero."));
            }
            if commander.is_some_and(|c| !in_identity(card, c)) {
                issues.push(format!(
                    "{name} is outside your commander's color identity."
                ));
            }
            let copies = seen.entry(&card.name).or_default();
            *copies = copies.saturating_add(quantity);
            let limit = copy_limit(card);
            if *copies > limit {
                issues.push(format!("{name} exceeds its limit of {limit}."));
            }
        }
        issues
    }

    pub fn stats(&self, catalog: &Catalog) -> Stats {
        let mut stats = Stats::default();
        let mut total_mana = 0.0;
        let mut spells = 0_u32;
        let main = self
            .cards
            .iter()
            .filter_map(|(name, &count)| Some((catalog.get(name)?, count)));
        let commander = catalog.get(&self.commander).map(|c| (c, 1));
        for (card, count) in main.chain(commander) {
            if is_land(card) {
                stats.lands = stats.lands.saturating_add(count);
            } else {
                let bin = &mut stats.curve[(card.mana_value as usize).min(7)];
                *bin = bin.saturating_add(count);
                total_mana += card.mana_value * count as f32;
                spells = spells.saturating_add(count);
            }
        }
        if spells != 0 {
            stats.average = total_mana / spells as f32;
        }
        stats
    }
}

pub(crate) fn mentions(text: &str, terms: &[&str]) -> bool {
    terms.iter().any(|term| text.contains(term))
}

// A card may fill several roles. These heuristics inform suggestions only.
const ROLES: [&str; 3] = ["Mana ramp", "Card draw", "Interaction"];

pub(crate) fn roles(text: &str) -> [bool; 3] {
    [
        text.contains("{t}: add ")
            || (text.contains("search your library")
                && mentions(text, &["land card", "forest card", "mountain card"])
                && text.contains("onto the battlefield")),
        mentions(
            text,
            &[
                "draw a card",
                "draw two cards",
                "draw three cards",
                "draw x cards",
                "draw cards equal",
            ],
        ),
        mentions(
            text,
            &[
                "exile target",
                "destroy target",
                "counter target",
                "destroy all creatures",
                "exile all creatures",
            ],
        ) && !mentions(
            text,
            &[
                "target creature you control",
                "target permanent you control",
            ],
        ),
    ]
}

pub(crate) type Theme = (&'static str, &'static [&'static str]);
pub(crate) const THEMES: &[Theme] = &[
    (
        "Landfall",
        &["landfall", "additional land", "land you control enters"],
    ),
    (
        "Death triggers",
        &[
            "creature dying",
            "creature dies",
            "creature you control dies",
        ],
    ),
    (
        "Sacrifice",
        &[
            "whenever you sacrifice",
            "sacrifice a creature",
            "sacrifice another creature",
        ],
    ),
    ("Counters", &["proliferate", "+1/+1 counter"]),
    (
        "Spellslinger",
        &["instant or sorcery", "noncreature spell", "magecraft"],
    ),
    (
        "Life gain",
        &[
            "you gain life",
            "you gain 1 life",
            "you gain that much life",
        ],
    ),
    ("Equipment", &["equipment", "equip {"]),
    (
        "Enchantments",
        &[
            "enchantment spell",
            "enchantment you control",
            "an enchantment",
        ],
    ),
    (
        "Artifacts",
        &[
            "artifact spell",
            "artifact you control",
            "artifacts you control",
        ],
    ),
    (
        "Attacks",
        &[
            "creature attacking causes",
            "whenever you attack",
            "whenever this creature attacks",
        ],
    ),
    ("Graveyard", &["from your graveyard", "mill ", "dredge "]),
    (
        "Tokens",
        &[
            "creature token",
            "tokens you control",
            "tokens would be created",
            "populate",
        ],
    ),
];

// Keep the editor responsive even with a five-color commander.
const CANDIDATE_LIMIT: usize = 4_000;
const PICK_LIMIT: usize = 12;

struct Profile<'a> {
    owned: HashSet<&'a str>,
    lands: u32,
    coverage: [u32; ROLES.len()],
    theme: Option<&'static Theme>,
}

struct Cut<'a> {
    name: &'a str,
    card: &'a Card,
    price: u32,
    roles: [bool; ROLES.len()],
}

impl Deck {
    fn profile<'a>(&self, catalog: &'a Catalog, commander: &Card) -> Profile<'a> {
        let mut owned = HashSet::new();
        let mut coverage = [0_u32; ROLES.len()];
        let mut themes = [0_u32; THEMES.len()];
        let mut lands = 0_u32;
        for (name, &count) in &self.cards {
            let Some(card) = catalog.get(name) else {
                continue;
            };
            owned.insert(card.name.as_str());
            if is_land(card) {
                lands = lands.saturating_add(count);
                continue;
            }
            let text = card.text.to_ascii_lowercase();
            for (filled, total) in roles(&text).into_iter().zip(&mut coverage) {
                if filled {
                    *total = total.saturating_add(count);
                }
            }
            for ((_, terms), total) in THEMES.iter().zip(&mut themes) {
                if mentions(&text, terms) {
                    *total = total.saturating_add(count);
                }
            }
        }

        let words = commander.text.to_ascii_lowercase();
        let theme = THEMES
            .iter()
            .find(|(_, terms)| mentions(&words, terms))
            .or_else(|| {
                THEMES
                    .iter()
                    .zip(themes)
                    .filter(|(_, hits)| *hits >= 4)
                    .max_by_key(|(_, hits)| *hits)
                    .map(|(theme, _)| theme)
            });
        Profile {
            owned,
            lands,
            coverage,
            theme,
        }
    }

    /// Rank legal additions, or alternatives to swap in when the list is full.
    /// The catalog arrives in EDHREC order, so the first matches win ties.
    pub fn suggestions(&self, catalog: &Catalog) -> Vec<Suggestion> {
        let Some(commander) = catalog.get(&self.commander).filter(|c| c.commander) else {
            return vec![];
        };
        let Some(budget) = self.budget_cents else {
            return self.shortlist(catalog, commander, |_| true);
        };
        let total = estimate(self, catalog);
        let room = budget.saturating_sub(total.known_cents);
        let Some(slots) = 100_u32.checked_sub(self.count()) else {
            return vec![]; // A single swap cannot fix an oversized import.
        };
        if slots > 0 && room > 0 {
            // Reserve an equal share for each unknown price. Never silently treat
            // an unpriced commander, mainboard card, or candidate as a free card.
            let target = room / (u64::from(slots) + u64::from(total.missing));
            let ceiling = room - target * u64::from(total.missing);
            let priced = |card: &Card| self.currency.price(card).map(u64::from);
            let mut picks = self.shortlist(catalog, commander, |card| {
                priced(card).is_some_and(|cost| cost <= target)
            });
            if picks.len() < PICK_LIMIT && ceiling > target {
                let mut extras = self.shortlist(catalog, commander, |card| {
                    priced(card).is_some_and(|cost| cost > target && cost <= ceiling)
                });
                extras.sort_by_key(|pick| catalog.get(&pick.name).and_then(priced));
                picks.extend(extras.into_iter().take(PICK_LIMIT - picks.len()));
            }
            if !picks.is_empty() {
                let note = if total.missing > 0 {
                    "Partial total".to_owned()
                } else if target == 0 {
                    "Above per-card target".to_owned()
                } else {
                    format!("{} target", self.currency.format(target))
                };
                for pick in &mut picks {
                    pick.reason.push_str(&format!(" · {note}"));
                }
                return picks;
            }
        }
        self.cheaper_swaps(catalog, commander, |_| true, |_| true)
    }

    pub(crate) fn cheaper_swaps(
        &self,
        catalog: &Catalog,
        commander: &Card,
        allow_cut: impl Fn(&Card) -> bool,
        allow_pick: impl Fn(&Card) -> bool,
    ) -> Vec<Suggestion> {
        // Compare one copy at a time, keeping land count unchanged. Even if no
        // single edit meets the budget, each offered swap reduces the known total.
        let mut highest = [0; 2];
        let mut cuts = Vec::new();
        for (name, &count) in &self.cards {
            let Some(card) = catalog.get(name) else {
                continue;
            };
            let Some(price) = self.currency.price(card) else {
                continue;
            };
            if count == 0 || price == 0 || !allow_cut(card) {
                continue;
            }
            let max_price = &mut highest[usize::from(is_land(card))];
            *max_price = (*max_price).max(price);
            cuts.push(Cut {
                name,
                card,
                price,
                roles: roles(&card.text.to_ascii_lowercase()),
            });
        }
        if cuts.is_empty() {
            return vec![];
        }
        let cheaper = |card: &Card| {
            allow_pick(card)
                && self
                    .currency
                    .price(card)
                    .is_some_and(|price| price < highest[usize::from(is_land(card))])
        };
        let mut options = self.shortlist(catalog, commander, cheaper);

        // Full decks often already have enough lands for the normal ranking to
        // omit them. Keep a low-cost land option for expensive mana bases.
        if highest[1] > 0 {
            for name in ["Plains", "Island", "Swamp", "Mountain", "Forest", "Wastes"] {
                if let Some(card) = catalog.get(name)
                    && card.colors.is_empty() == commander.colors.is_empty()
                    && in_identity(card, commander)
                    && cheaper(card)
                {
                    options.push(Suggestion::new(card, "Basic land"));
                }
            }
        }
        let mut swaps = vec![];
        let mut used = HashSet::new();
        for mut pick in options {
            let Some(incoming) = catalog.get(&pick.name) else {
                continue;
            };
            let Some(price) = self.currency.price(incoming) else {
                continue;
            };
            let incoming_roles = roles(&incoming.text.to_ascii_lowercase());
            let priority = |cut: &Cut| {
                let same_role = incoming_roles.iter().zip(&cut.roles).any(|(a, b)| *a && *b);
                let same_type = main_type(cut.card) == main_type(incoming);
                (same_role, same_type, !used.contains(cut.name), cut.price)
            };
            let cut = cuts
                .iter()
                .filter(|cut| {
                    let out = cut.card;
                    if cut.price <= price || is_land(out) != is_land(incoming) {
                        return false;
                    }
                    // Keep a matching mana source for colored lands.
                    !is_land(out)
                        || out.colors.is_empty()
                        || incoming.colors.chars().any(|c| out.colors.contains(c))
                })
                .max_by_key(|cut| priority(cut));
            if let Some(cut) = cut {
                let (same_role, same_type, _, _) = priority(cut);
                let savings = u64::from(cut.price - price);
                used.insert(cut.name);
                pick.replace = Some(cut.name.to_owned());
                pick.reason = format!("Save {} · {}", self.currency.format(savings), pick.reason);
                swaps.push(((same_role || same_type, savings), pick));
            }
        }
        swaps.sort_by_key(|(priority, _)| std::cmp::Reverse(*priority));
        swaps
            .into_iter()
            .take(PICK_LIMIT)
            .map(|(_, pick)| pick)
            .collect()
    }

    fn shortlist(
        &self,
        catalog: &Catalog,
        commander: &Card,
        eligible: impl Fn(&Card) -> bool,
    ) -> Vec<Suggestion> {
        let Profile {
            mut owned,
            lands,
            coverage,
            theme,
        } = self.profile(catalog, commander);
        owned.insert(commander.name.as_str());
        let mut picks = vec![];
        // Each recipe starts with its signature cards, in priority order.
        if let Some(recipe) = RECIPES
            .iter()
            .chain(crate::starters::STARTERS.iter().map(|s| &s.recipe))
            .chain(crate::meta::META.iter().map(|entry| &entry.recipe))
            .find(|r| r.commander == commander.name)
        {
            for card in recipe
                .cards
                .lines()
                .filter_map(|line| catalog.get(line.split_once(' ')?.1))
            {
                if !is_land(card)
                    && in_identity(card, commander)
                    && eligible(card)
                    && owned.insert(card.name.as_str())
                {
                    picks.push(Suggestion::new(card, format!("From {}", recipe.title)));
                    if picks.len() == 3 {
                        break;
                    }
                }
            }
        }

        // Oracle capitalizes creature types. Match explicit references like Kaalia's
        // "Angel, Demon, or Dragon", even when the commander has none of those types.
        let kinds = commander
            .text
            .split(|ch: char| !ch.is_alphabetic())
            .filter(|s| s.starts_with(char::is_uppercase))
            .collect::<HashSet<_>>();
        let mut synergies = vec![];
        let mut support: [Vec<&Card>; ROLES.len()] = Default::default();
        let mut fixing = vec![];
        let playable = |card: &Card| {
            in_identity(card, commander)
                && (!commander.colors.is_empty()
                    || !card.text.contains("commander's color identity"))
        };

        // Filter before limiting so inexpensive alternatives deep in the catalog
        // can surface, even if the most popular cards exceed the target.
        for card in catalog
            .cards()
            .iter()
            .filter(|card| eligible(card))
            .take(CANDIDATE_LIMIT)
        {
            if !playable(card) || owned.contains(card.name.as_str()) {
                continue;
            }
            if is_land(card) {
                if card.colors.len() >= 2
                    || card.name == "Command Tower"
                    || (commander.colors.is_empty() && card.text.contains("Add {C}"))
                {
                    fixing.push(card);
                }
                continue;
            }

            let text = card.text.to_ascii_lowercase();
            let kind = front_type(card)
                .split_once(" — ")
                .and_then(|(base, types)| {
                    if !base.contains("Creature") {
                        return None;
                    }
                    types.split_whitespace().find(|&ty| kinds.contains(ty))
                });
            if let Some(ty) = kind {
                // Prioritize payoffs like Goblin Warchief over generic Goblins.
                synergies.push((u8::from(!card.text.contains(ty)), card, ty));
            } else if let Some((label, _)) = theme.filter(|(_, terms)| mentions(&text, terms)) {
                synergies.push((2, card, *label));
            }
            if support.iter().any(|pool| pool.len() < PICK_LIMIT) {
                for (filled, pool) in roles(&text).into_iter().zip(&mut support) {
                    if filled && pool.len() < PICK_LIMIT {
                        pool.push(card);
                    }
                }
            }
        }

        synergies.sort_by_key(|&(priority, _, _)| priority);
        for (_, card, label) in synergies.into_iter().take(3) {
            owned.insert(card.name.as_str());
            picks.push(Suggestion::new(card, format!("{label} synergy")));
        }

        // Cover the least represented roles first and avoid repeating a card
        // when it is also a synergy pick or fills more than one role.
        let mut priorities = [0, 1, 2];
        priorities.sort_by_key(|&i| coverage[i]);
        // Prefer a draw spell in the deck's colors to a generic artifact with a cycling effect.
        support[1].sort_by_key(|card| card.colors.is_empty());
        let mut pools = support.map(Vec::into_iter);
        for round in 0..4 {
            for i in priorities {
                if let Some(card) = pools[i].find(|card| owned.insert(card.name.as_str())) {
                    picks.push(Suggestion::new(card, ROLES[i]));
                }
            }
            if lands < 36
                && round < 2
                && let Some(card) = fixing.get(round)
            {
                picks.push(Suggestion::new(card, "Mana base"));
            }
        }
        // A tight price range may contain no popular cards with the desired
        // mechanics. Look beyond the ranking window for other playable spells.
        if picks.is_empty() && self.budget_cents.is_some() {
            for card in catalog.cards().iter().filter(|c| eligible(c)) {
                if !owned.contains(card.name.as_str()) && playable(card) && !is_land(card) {
                    picks.push(Suggestion::new(card, "Budget option"));
                    if picks.len() == 3 {
                        break;
                    }
                }
            }
        }
        picks.truncate(PICK_LIMIT);
        picks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(commander: &str) -> Deck {
        Deck {
            commander: commander.to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn enforces_identity_singleton_and_exact_size() {
        let c = &Catalog::load();
        let mut d = deck("Krenko, Mob Boss");
        for name in ["Island", "Krenko, Mob Boss", "Swords to Plowshares"] {
            assert!(d.add(c.get(name).unwrap(), c).is_err());
        }
        let ring = c.get("Sol Ring").unwrap();
        d.add(ring, c).unwrap();
        assert!(d.add(ring, c).is_err());
        let land = c.get("Mountain").unwrap();
        for _ in 0..98 {
            d.add(land, c).unwrap();
        }
        assert_eq!(d.count(), 100);
        assert!(d.issues(c).is_empty());
        assert!(d.add(land, c).is_err());
        d.remove("Mountain");
        d.remove("Sol Ring");
        assert_eq!(d.cards["Mountain"], 97);
        assert!(!d.cards.contains_key("Sol Ring"));
        assert_eq!(d.count(), 98);
        assert!(!d.issues(c).is_empty());
    }

    #[test]
    fn imported_decks_report_multiple_errors() {
        let mut d = deck("Sol Ring");
        d.cards.insert("sol ring".into(), 1);
        d.cards.insert("Invalid card".into(), 1);
        d.cards.insert("Mountain".into(), 97);
        let issues = d.issues(&Catalog::load());
        for problem in ["cannot be", "catalog", "limit", "color identity"] {
            assert!(
                issues.iter().any(|issue| issue.contains(problem)),
                "{issues:?}"
            );
        }
    }

    #[test]
    fn saved_aliases_cannot_bypass_copy_limits_when_adding() {
        let c = &Catalog::load();
        let mut d = deck("The Ur-Dragon");
        d.cards.insert("nazgul".into(), 9);
        d.cards.insert("westvale abbey".into(), 1);
        for name in ["Nazgûl", "Westvale Abbey"] {
            assert!(d.add(c.get(name).unwrap(), c).is_err());
        }
    }

    #[test]
    fn respects_oracle_limits_and_counts_multiples() {
        let c = &Catalog::load();
        let mut d = deck("The Ur-Dragon");
        for name in ["Relentless Rats", "Snow-Covered Wastes", "Seven Dwarves"] {
            for _ in 0..7 {
                d.add(c.get(name).unwrap(), c).unwrap();
            }
        }
        assert!(d.add(c.get("Seven Dwarves").unwrap(), c).is_err());
        let stats = d.stats(c);
        assert_eq!(stats.lands, 7);
        assert_eq!(stats.curve, [0, 0, 7, 7, 0, 0, 0, 1]);
        assert!((stats.average - (44.0 / 15.0)).abs() < 0.001);
    }

    #[test]
    fn suggestions_follow_the_commander_and_deck() {
        let c = &Catalog::load();
        let mut d = deck("The Ur-Dragon");
        assert_eq!(d.suggestions(c)[0].name, "Dragon Tempest");
        d.add(c.get("Dragon Tempest").unwrap(), c).unwrap();
        assert_ne!(d.suggestions(c)[0].name, "Dragon Tempest");
        let tribal = deck("Krenko, Mob Boss").suggestions(c);
        assert!(tribal.iter().any(|s| s.reason.contains("Goblin")));
        assert!(Deck::default().suggestions(c).is_empty());
    }

    #[test]
    fn existing_roles_and_lands_change_recommendations() {
        let c = &Catalog::load();
        let mut d = deck("Krenko, Mob Boss");
        let first_role = |list: &[Suggestion]| {
            list.iter()
                .find(|s| ROLES.contains(&s.reason.as_str()))
                .unwrap()
                .reason
                .clone()
        };
        let before = d.suggestions(c);
        assert_eq!(first_role(&before), "Mana ramp");
        assert!(before.iter().any(|s| s.reason == "Mana base"));
        d.add(c.get("Sol Ring").unwrap(), c).unwrap();
        d.cards.insert("Mountain".into(), 36);
        let after = d.suggestions(c);
        assert_eq!(first_role(&after), "Card draw");
        assert!(!after.iter().any(|s| s.reason == "Mana base"));
    }

    #[test]
    fn budget_prefers_per_slot_cards_and_caps_each_addition_in_both_markets() {
        let c = &Catalog::load();
        let mut d = deck("The Ur-Dragon");
        for currency in [Currency::Eur, Currency::Usd] {
            d.currency = currency;
            let total = estimate(&d, c);
            let room = 99 * 25;
            d.budget_cents = Some(total.known_cents + room);
            let picks = d.suggestions(c);
            assert!(!picks.is_empty());
            assert!(picks.iter().any(
                |pick| pick.reason.contains("Dragon") || pick.reason.contains("Reign of Fire")
            ));
            let mut above_target = false;
            for pick in picks {
                assert!(pick.replace.is_none());
                let price = u64::from(currency.price(c.get(&pick.name).unwrap()).unwrap());
                assert!(price <= room);
                assert!(!above_target || price > 25);
                above_target = price > 25;
            }
            d.budget_cents = Some(total.known_cents + 10);
            for pick in d.suggestions(c) {
                assert!(currency.price(c.get(&pick.name).unwrap()).unwrap() <= 10);
            }
        }
    }

    #[test]
    fn unknown_prices_are_reserved_for_and_never_used_for_savings() {
        let c = &Catalog::load();
        let mut d = deck("The Ur-Dragon");
        d.cards.insert("Unlisted card".into(), 98);
        let total = estimate(&d, c);
        d.budget_cents = Some(total.known_cents + 99 * 50);
        let picks = d.suggestions(c);
        assert!(!picks.is_empty());
        for pick in picks {
            assert!(pick.reason.contains("Partial total"));
            assert!(d.currency.price(c.get(&pick.name).unwrap()).unwrap() <= 50);
        }
        d.budget_cents = Some(0);
        assert!(d.suggestions(c).is_empty());
    }

    #[test]
    fn deeply_over_budget_drafts_and_full_decks_get_real_savings() {
        let c = &Catalog::load();
        let mut draft = deck("The Ur-Dragon");
        draft.add(c.get("Old Gnawbone").unwrap(), c).unwrap();
        for mut d in std::iter::once(draft).chain(RECIPES.iter().map(|recipe| recipe.deck())) {
            d.budget_cents = Some(1);
            let before = estimate(&d, c);
            let picks = d.suggestions(c);
            assert!(!picks.is_empty());
            for pick in picks {
                let mut next = d.clone();
                let outgoing = pick.replace.as_deref().unwrap();
                let incoming = c.get(&pick.name).unwrap();
                assert_eq!(is_land(c.get(outgoing).unwrap()), is_land(incoming));
                next.swap(outgoing, incoming, c).unwrap();
                assert_eq!(next.count(), d.count());
                assert_eq!(next.commander, d.commander);
                if next.count() == 100 {
                    assert!(next.issues(c).is_empty());
                }
                let after = estimate(&next, c);
                assert_eq!(before.missing, after.missing);
                assert!(after.known_cents < before.known_cents);
                let savings = d.currency.format(before.known_cents - after.known_cents);
                assert!(pick.reason.contains(&savings));
            }
        }
    }

    #[test]
    fn full_decks_still_get_distinct_playable_alternatives() {
        let c = &Catalog::load();
        for recipe in RECIPES {
            let d = recipe.deck();
            let picks = d.suggestions(c);
            assert!(!picks.is_empty());
            let mut seen = HashSet::new();
            for s in &picks {
                assert!(s.replace.is_none());
                assert!(seen.insert(&s.name) && !d.cards.contains_key(&s.name));
                assert!(!s.reason.is_empty());
                assert_ne!(s.name, d.commander);
                assert!(in_identity(
                    c.get(&s.name).unwrap(),
                    c.get(&d.commander).unwrap()
                ));
            }
        }
    }
}
