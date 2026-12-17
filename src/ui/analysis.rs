//! Deck-specific analysis. Only library cards participate in draw calculations.
use super::*;
use crate::deck::{front_type, is_land, roles};
use std::collections::{BTreeMap, BTreeSet};

const COLORS: [(&str, &str, &str, u32); 6] = [
    ("W", "White", "Plains", 0xf7ebbd),
    ("U", "Blue", "Island", 0x8bcaf2),
    ("B", "Black", "Swamp", 0xc1b8c5),
    ("R", "Red", "Mountain", 0xf39275),
    ("G", "Green", "Forest", 0x80c399),
    ("C", "Colorless", "Wastes", 0xcdc8c0),
];

const TYPES: [&str; 9] = [
    "Land",
    "Creature",
    "Artifact",
    "Enchantment",
    "Instant",
    "Sorcery",
    "Planeswalker",
    "Battle",
    "Kindred",
];

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Section {
    #[default]
    Overview,
    Mana,
    Odds,
    Checks,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Lands,
    Role(usize),
    Source(usize),
    Type(&'static str),
    Custom,
}

const CORE: [(Group, &str, u64); 4] = [
    (Group::Lands, "Lands", 37),
    (Group::Role(0), "Ramp", 10),
    (Group::Role(1), "Draw", 10),
    (Group::Role(2), "Interaction", 9),
];

pub(super) struct AnalysisState {
    section: Section,
    group: Group,
    seen: u32,
    hits: u32,
    custom: BTreeSet<String>,
}

impl Default for AnalysisState {
    fn default() -> Self {
        Self {
            section: Section::Overview,
            group: Group::Lands,
            seen: 7,
            hits: 3,
            custom: BTreeSet::new(),
        }
    }
}

impl AnalysisState {
    pub(super) fn show_checks(&mut self) {
        self.section = Section::Checks;
    }

    fn select(&mut self, group: Group) {
        self.section = Section::Odds;
        if self.group != group {
            self.group = group;
            self.hits = if group == Group::Lands { 3 } else { 1 };
        }
    }

    fn title(&self) -> String {
        match self.group {
            Group::Lands => "Lands".into(),
            Group::Role(i) => CORE[i + 1].1.into(),
            Group::Source(i) => format!("{} sources", COLORS[i].1),
            Group::Type(kind) => format!("{kind} cards"),
            Group::Custom => "Custom group".into(),
        }
    }
}

// Bounded to normal Commander libraries. The largest binomial coefficient for
// n <= 100 is below 1.01e29, well within f64. Avoid factorial intermediates.
fn choose(n: u32, k: u32) -> f64 {
    if k > n {
        return 0.;
    }
    (1..=k.min(n - k)).fold(1., |v, i| v * f64::from(n + 1 - i) / f64::from(i))
}

struct Chances {
    at_least: f64,
    exactly: f64,
    at_most: f64,
}

fn chances(population: u32, matches: u32, draws: u32, hits: u32) -> Chances {
    let ways = choose(population, draws);
    let mut result = Chances {
        at_least: 0.,
        exactly: 0.,
        at_most: 0.,
    };
    for k in draws.saturating_sub(population - matches)..=draws.min(matches) {
        let p = choose(matches, k) * choose(population - matches, draws - k) / ways;
        if k >= hits {
            result.at_least += p;
        }
        if k == hits {
            result.exactly = p;
        }
        if k <= hits {
            result.at_most += p;
        }
    }
    result
}

fn percent(p: f64) -> String {
    if p == 0. {
        return "0%".into();
    }
    if p < 0.00005 {
        return "<0.01%".into();
    }
    if p >= 1. - 1e-12 {
        return "100%".into();
    }
    if p >= 0.99995 {
        return ">99.99%".into();
    }
    format!("{:.2}%", p * 100.)
}

// Cards tagged in the notebook may be in the command zone, maybeboard or a
// previous version. Only select cards that are in today's library.
fn tagged_groups(deck: &Deck) -> BTreeMap<&str, BTreeSet<String>> {
    let mut groups = BTreeMap::new();
    for (name, tags) in &deck.tags {
        if deck.cards.get(name).is_some_and(|n| *n > 0) {
            for tag in tags {
                groups
                    .entry(tag.as_str())
                    .or_insert_with(BTreeSet::new)
                    .insert(name.clone());
            }
        }
    }
    groups
}

// Count potential land sources, not color identity. A green activation cost
// on a colorless land, for instance, is not a source of green mana.
fn land_sources(card: &Card, identity: &str) -> [bool; 6] {
    let mut produces = [false; 6];
    if !is_land(card) {
        return produces;
    }
    for (types, text) in card.type_line.split(" // ").zip(card.text.split("\n//\n")) {
        if !types.split_whitespace().any(|t| t == "Land") {
            continue;
        }
        for (i, (_, _, basic, _)) in COLORS.iter().enumerate() {
            if i < 5 && types.split_whitespace().any(|t| t == *basic) {
                produces[i] = true;
            }
        }
        for line in text.lines() {
            let Some((cost, effect)) = line.split_once(": Add ") else {
                continue;
            };
            if !cost.contains("{T}") {
                continue;
            }
            let output = effect.split('.').next().unwrap_or_default();
            let flexible =
                output.contains("any color") || output.contains("any combination of colors");
            for (i, (symbol, _, _, _)) in COLORS.iter().enumerate() {
                let printed = output.split('{').skip(1).any(|s| {
                    s.strip_prefix(symbol)
                        .is_some_and(|tail| tail.starts_with('}'))
                });
                produces[i] |= printed || (flexible && i < 5 && identity.contains(symbol));
            }
        }
    }
    produces
}

struct Entry<'a> {
    card: &'a Card,
    copies: u32,
    roles: [bool; 3],
    sources: [bool; 6],
}

impl Entry<'_> {
    fn matches(&self, group: Group, custom: &BTreeSet<String>) -> bool {
        match group {
            Group::Lands => is_land(self.card),
            Group::Role(i) => self.roles[i],
            Group::Source(i) => self.sources[i],
            Group::Type(kind) => front_type(self.card)
                .split(" — ")
                .next()
                .unwrap_or_default()
                .split_whitespace()
                .any(|part| part == kind),
            Group::Custom => custom.contains(&self.card.name),
        }
    }
}

struct Report<'a> {
    cards: Vec<Entry<'a>>,
    population: u64,
    pips: [u64; 6],
    identity: &'a str,
    missing: bool,
}

impl<'a> Report<'a> {
    fn new(deck: &Deck, catalog: &'a Catalog) -> Self {
        let leader = catalog.get(&deck.commander);
        let identity = leader.map_or("", |card| card.colors.as_str());
        let mut report = Self {
            cards: Vec::with_capacity(deck.cards.len()),
            population: 0,
            pips: [0; 6],
            identity,
            missing: false,
        };
        for (name, &copies) in &deck.cards {
            if copies == 0 {
                continue;
            }
            report.population += u64::from(copies);
            let Some(card) = catalog.get(name) else {
                report.missing = true;
                continue;
            };
            report.cards.push(Entry {
                card,
                copies,
                roles: if is_land(card) {
                    [false; 3]
                } else {
                    roles(&card.text.to_ascii_lowercase())
                },
                sources: land_sources(card, identity),
            });
        }
        for (card, copies) in report
            .cards
            .iter()
            .map(|e| (e.card, e.copies))
            .chain(leader.map(|c| (c, 1)))
        {
            for (i, (symbol, _, _, _)) in COLORS.iter().enumerate() {
                report.pips[i] += card.mana_cost.matches(symbol).count() as u64 * u64::from(copies);
            }
        }
        report
    }

    fn count(&self, group: Group, state: &AnalysisState) -> u64 {
        self.cards
            .iter()
            .filter(|e| e.matches(group, &state.custom))
            .map(|e| u64::from(e.copies))
            .sum()
    }

    fn colors(&self) -> impl Iterator<Item = usize> + '_ {
        (0..COLORS.len()).filter(|&i| {
            self.pips[i] > 0
                || self.identity.contains(COLORS[i].0)
                || self.cards.iter().any(|e| e.sources[i])
        })
    }
}

fn meter(amount: u64, total: u64, tone: u32) -> Div {
    let fraction = (amount as f32 / total.max(1) as f32).min(1.);
    div()
        .h(px(6.))
        .flex_1()
        .min_w_0()
        .bg(rgb(LINE))
        .rounded_full()
        .child(
            div()
                .h_full()
                .rounded_full()
                .bg(rgb(tone))
                .w(relative(fraction)),
        )
}

fn controls(
    title: &'static str,
    current: u32,
    maximum: u32,
    set: fn(&mut AnalysisState, u32),
    cx: &mut Context<Builder>,
) -> Div {
    let adjust = |id: &'static str, target: u32| {
        let button = tool((title, if id == "plus" { 1usize } else { 0usize }), id);
        if target == current {
            button.opacity(0.35).cursor_default()
        } else {
            button.on_click(cx.listener(move |s, _, _, cx| {
                set(&mut s.analysis, target);
                cx.notify();
            }))
        }
    };
    col()
        .items_center()
        .flex_1()
        .gap_1()
        .child(sub().child(title))
        .child(
            row()
                .rounded_md()
                .bg(rgb(PANEL))
                .gap_1()
                .child(adjust("minus", current.saturating_sub(1).max(1)))
                .child(div().w(px(32.)).text_center().child(current.to_string()))
                .child(adjust("plus", (current + 1).min(maximum))),
        )
}

impl Builder {
    pub(super) fn stats(&self, deck: &Deck, issues: &[String], cx: &mut Context<Self>) -> Div {
        let state = &self.analysis;
        let section = state.section;
        let tabs = row().flex_none().px_3().py_2().gap_1().children(
            [
                (Section::Overview, "Overview"),
                (Section::Mana, "Mana"),
                (Section::Odds, "Draw odds"),
                (Section::Checks, "Checks"),
            ]
            .map(|(to, name)| {
                tab(name, name, section == to)
                    .px_2()
                    .h(px(30.))
                    .when(to == Section::Checks && !issues.is_empty(), |d| {
                        d.gap_1().child(icon("triangle-alert", 13., GOLD))
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if to == Section::Checks {
                            s.analysis.show_checks();
                        } else {
                            s.analysis.section = to;
                        }
                        cx.notify();
                    }))
            }),
        );
        let panel_body = match section {
            Section::Checks => checks(issues),
            Section::Overview => self.overview(deck, &Report::new(deck, &self.catalog), cx),
            Section::Mana => self.mana_balance(&Report::new(deck, &self.catalog), cx),
            Section::Odds => self.draw_odds(deck, &Report::new(deck, &self.catalog), cx),
        };
        col().flex_1().min_h_0().child(tabs).child(divider()).child(
            col()
                .id(("analysis-section", section as usize))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(panel_body.w_full().p_4().gap_3().flex_none()),
        )
    }

    fn overview(&self, deck: &Deck, report: &Report<'_>, cx: &mut Context<Self>) -> Div {
        let stats = deck.stats(&self.catalog);
        let max = stats.curve.iter().copied().max().unwrap_or(1).max(1) as f32;
        let graph = row().items_end().gap_2().h(px(126.)).flex_none().children(
            stats.curve.iter().enumerate().map(|(i, &n)| {
                col()
                    .flex_1()
                    .gap_1()
                    .items_center()
                    .child(sub().child(n.to_string()))
                    .child(
                        div()
                            .w_full()
                            .max_w(px(48.))
                            .h(px(2. + 76. * n as f32 / max * self.motion.content()))
                            .rounded_t_sm()
                            .bg(rgb(GOLD)),
                    )
                    .child(sub().child(if i == 7 {
                        "7+".to_string()
                    } else {
                        i.to_string()
                    }))
            }),
        );
        let mut coverage = col().gap_1();
        for (i, (group, title, goal)) in CORE.into_iter().enumerate() {
            let count = report.count(group, &self.analysis);
            let tone = if count >= goal { GREEN } else { GOLD };
            coverage = coverage.child(
                row()
                    .id(("analysis-role", i))
                    .gap_2()
                    .px_1()
                    .h(px(30.))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(GLOW)))
                    .child(div().w(px(92.)).child(title))
                    .child(meter(count, goal, tone))
                    .child(
                        sub()
                            .text_color(rgb(tone))
                            .w(px(62.))
                            .text_right()
                            .child(format!("{count} / {goal}")),
                    )
                    .child(icon("chevron-right", 15., MUTED))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.analysis.select(group);
                        cx.notify();
                    })),
            );
        }
        let types = col()
            .gap_1()
            .children(TYPES.iter().enumerate().filter_map(|(i, &kind)| {
                let group = Group::Type(kind);
                let count = report.count(group, &self.analysis);
                if count == 0 {
                    return None;
                }
                Some(
                    row()
                        .id(("analysis-type", i))
                        .gap_2()
                        .px_1()
                        .h(px(29.))
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(GLOW)))
                        .child(div().w(px(106.)).child(kind))
                        .child(meter(count, report.population, 0x93bacd))
                        .child(sub().w(px(34.)).text_right().child(count.to_string()))
                        .child(icon("chevron-right", 15., MUTED))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.analysis.select(group);
                            cx.notify();
                        })),
                )
            }));
        col().child(row().justify_between().child(serif(22.).child("Mana curve"))
            .child(sub().child(format!("{} lands   ·   {:.2} avg.",stats.lands,stats.average))))
            .child(graph)
            .child(sub().child("Mana value includes the commander and excludes lands."))
            .child(divider())
            .child(serif(22.).child("Role coverage"))
            .child(sub().child("Main deck against suggested targets for 100 cards. Roles can overlap. Select a row to see draw odds."))
            .child(coverage)
            .child(self.coverage_hint(report,cx))
            .child(divider())
            .child(serif(22.).child("Card types"))
            .child(sub().child("Main deck by front face. A card with two types counts in both."))
            .child(types)
    }

    fn coverage_hint(&self, report: &Report<'_>, cx: &mut Context<Self>) -> Div {
        let need = CORE
            .into_iter()
            .enumerate()
            .filter_map(|(i, (group, _, goal))| {
                let gap = goal.saturating_sub(report.count(group, &self.analysis));
                (gap > 0).then_some((gap * 100 / goal, i, gap))
            })
            .max_by_key(|&(priority, _, _)| priority);
        let Some((_, index, gap)) = need else {
            return sub().text_color(rgb(GREEN)).child("All four starting targets are covered. Test a few opening hands before cutting cards.");
        };
        let advice = [
            "Prioritize lands that make your most needed colors.",
            "Try a mana rock or a spell that puts a land onto the battlefield.",
            "Look for inexpensive ways to refill your hand.",
            "Consider cheap removal or counterspells.",
        ][index];
        let example = self.picks.iter().find_map(|pick| {
            let card = self.catalog.get(&pick.name)?;
            let fills = if index == 0 {
                is_land(card)
            } else {
                !is_land(card) && roles(&card.text.to_ascii_lowercase())[index - 1]
            };
            fills.then(|| card.name.clone())
        });
        col()
            .gap_1()
            .child(sub().text_color(rgb(TEXT)).child(format!(
                "{}   ·   {gap} below target. {advice}",
                CORE[index].1
            )))
            .when_some(example, |d, name| {
                d.child(
                    row()
                        .id("analytics-pick")
                        .h(px(30.))
                        .gap_2()
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(GLOW)))
                        .child(sub().child("Suggestion"))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(rgb(GOLD))
                                .child(name.clone()),
                        )
                        .child(icon("chevron-right", 15., GOLD))
                        .on_click(cx.listener(move |s, _, w, cx| s.inspect(name.clone(), w, cx))),
                )
            })
    }

    fn mana_balance(&self, report: &Report<'_>, cx: &mut Context<Self>) -> Div {
        let total = report.pips.iter().sum::<u64>();
        let lands = report.count(Group::Lands, &self.analysis);
        let mut content=col()
            .child(serif(22.).child("Mana balance"))
            .child(sub().child(format!("{total} mana symbols   ·   {lands} lands in the main deck")))
            .child(sub().child("Compare each color’s share of costs with the share of lands that can produce it. Select a color for draw odds."));
        let mut no_sources = Vec::new();
        if report.colors().next().is_none() {
            return content
                .child(sub().child("Add a commander, spells or lands to see the breakdown."));
        }
        for i in report.colors() {
            let (symbol, color, _, tone) = COLORS[i];
            let demand = report.pips[i];
            let supply = report.count(Group::Source(i), &self.analysis);
            let coverage = |name: &'static str, amount: u64, all: u64| {
                row()
                    .gap_2()
                    .child(sub().w(px(52.)).child(name))
                    .child(meter(amount, all, tone))
                    .child(sub().w(px(86.)).text_right().child(if all == 0 {
                        "—".to_string()
                    } else {
                        format!("{amount}  ·  {:.0}%", 100. * amount as f64 / all as f64)
                    }))
            };
            if demand > 0 && supply == 0 {
                no_sources.push(color);
            }
            content = content.child(
                col()
                    .id(("mana-coverage", i))
                    .px_2()
                    .py_2()
                    .gap_1()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(GLOW)))
                    .child(
                        row()
                            .gap_2()
                            .child(pip(symbol, 19.))
                            .child(div().child(color))
                            .child(space())
                            .when(demand > 0 && supply == 0, |d| {
                                d.child(sub().text_color(rgb(GOLD)).child("No direct source"))
                            })
                            .child(icon("chevron-right", 15., MUTED)),
                    )
                    .child(coverage("Costs", demand, total))
                    .child(coverage("Lands", supply, lands))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.analysis.select(Group::Source(i));
                        cx.notify();
                    })),
            );
        }
        content
            .when(!no_sources.is_empty(),|d|d.child(sub().text_color(rgb(GOLD)).child(format!(
                "Check your other sources or add land support for {}.",no_sources.join(", ").to_lowercase()))))
            .child(divider())
            .child(sub().child("Costs count printed colors on both sides and the commander. Hybrid symbols count in each color. Generic costs are excluded."))
            .child(sub().child("Land estimates use basic types and printed tap abilities on land cards. Flexible lands can count for several colors. Conditional sources may be unavailable. Fetches, mana rocks and spells with a land back are excluded."))
    }

    fn draw_odds(&self, deck: &Deck, report: &Report<'_>, cx: &mut Context<Self>) -> Div {
        let state = &self.analysis;
        let group = state.group;
        let body = col().child(serif(22.).child("Draw odds"));
        if report.population == 0 {
            return body
                .child(sub().child("Add cards to the main deck to test your opening hand."));
        }
        if report.population > 100 || report.missing {
            return body.child(
                sub().child("Resolve extra or unknown cards in Checks before calculating odds."),
            );
        }
        let size = report.population as u32;
        let matches = report.count(group, state) as u32;
        let seen = state.seen.min(size);
        let hits = state.hits.min(seen);
        let chance = chances(size, matches, seen, hits);
        let groups = row().gap_1().flex_wrap().children(
            CORE.into_iter()
                .map(|(g, title, _)| (g, title))
                .chain([(Group::Custom, "Custom")])
                .enumerate()
                .map(|(i, (choice, title))| {
                    tab(("odds-group", i), title, group == choice)
                        .px_2()
                        .h(px(29.))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.analysis.select(choice);
                            cx.notify();
                        }))
                }),
        );
        let colors =
            row()
                .gap_2()
                .child(sub().child("Land sources"))
                .children(report.colors().map(|i| {
                    let selected = group == Group::Source(i);
                    row()
                        .id(("odds-color", i))
                        .cursor_pointer()
                        .justify_center()
                        .size(px(27.))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(if selected { GOLD } else { BAR }))
                        .hover(|d| d.bg(rgb(GLOW)))
                        .child(pip(COLORS[i].0, 19.))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.analysis.select(Group::Source(i));
                            cx.notify();
                        }))
                }));
        let summary = col()
            .gap_2()
            .p_3()
            .bg(rgb(BG))
            .rounded_md()
            .child(
                row()
                    .gap_2()
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(state.title()))
                            .child(sub().child(format!("{matches} of {size} cards"))),
                    )
                    .child(
                        col()
                            .items_end()
                            .child(
                                serif(29.)
                                    .text_color(rgb(GOLD))
                                    .child(percent(chance.at_least)),
                            )
                            .child(sub().child(format!("At least {hits}"))),
                    ),
            )
            .child(divider())
            .child(
                row()
                    .justify_between()
                    .child(sub().child(format!("Exactly {hits}   {}", percent(chance.exactly))))
                    .child(sub().child(format!("At most {hits}   {}", percent(chance.at_most)))),
            )
            .child(
                row()
                    .gap_2()
                    .child(controls(
                        "Cards seen",
                        seen,
                        size,
                        |s, v| {
                            s.seen = v;
                            s.hits = s.hits.min(v);
                        },
                        cx,
                    ))
                    .child(controls("At least", hits, seen, |s, v| s.hits = v, cx)),
            );
        let presets = row().gap_1().children(
            [
                (7, "Opening"),
                (10, "Turn 3"),
                (12, "Turn 5"),
                (14, "Turn 7"),
            ]
            .into_iter()
            .filter(|&(draws, _)| draws <= size && draws >= hits)
            .map(|(draws, name)| {
                let p = chances(size, matches, draws, hits).at_least;
                col()
                    .id(("odds-turn", draws as usize))
                    .flex_1()
                    .items_center()
                    .py_1()
                    .gap_1()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(rgb(if seen == draws { GLOW } else { PANEL }))
                    .hover(|d| d.bg(rgb(GLOW)))
                    .child(sub().child(name))
                    .child(
                        div()
                            .text_color(rgb(if seen == draws { GOLD } else { TEXT }))
                            .child(percent(p)),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.analysis.seen = draws;
                        cx.notify();
                    }))
            }),
        );
        let custom = group == Group::Custom;
        let tags = if custom {
            tagged_groups(deck)
        } else {
            BTreeMap::new()
        };
        let included = report
            .cards
            .iter()
            .enumerate()
            .filter(|(_, e)| custom || e.matches(group, &state.custom))
            .map(|(id, e)| {
                let name = e.card.name.clone();
                let selected = state.custom.contains(&name);
                row()
                    .h(px(33.))
                    .gap_2()
                    .when(custom, |d| {
                        let key = name.clone();
                        d.child(
                            tool(("custom-odds", id), if selected { "minus" } else { "plus" })
                                .when(selected, |d| d.bg(rgb(GLOW)))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if !s.analysis.custom.remove(&key) {
                                        s.analysis.custom.insert(key.clone());
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        row()
                            .id(("odds-card", id))
                            .h_full()
                            .gap_2()
                            .cursor_pointer()
                            .rounded_md()
                            .min_w_0()
                            .flex_1()
                            .hover(|d| d.bg(rgb(GLOW)))
                            .child(sub().child(format!("{}×", e.copies)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .when(custom && selected, |d| d.text_color(rgb(GOLD)))
                                    .child(name.clone()),
                            )
                            .child(icon("chevron-right", 15., MUTED))
                            .on_click(
                                cx.listener(move |s, _, w, cx| s.inspect(name.clone(), w, cx)),
                            ),
                    )
            });
        body.child(groups)
            .when(report.colors().next().is_some(),|d|d.child(colors))
            .child(summary).child(presets)
            .when(!tags.is_empty(),|d| d.child(row().gap_1().flex_wrap().child(sub().mr_1().child("Load tag"))
                .children(tags.into_iter().enumerate().map(|(i,(tag,names))|{
                    let active=names==state.custom;
                    row().id(("odds-tag",i)).px_2().h(px(28.)).rounded_md().max_w(px(210.))
                        .bg(rgb(if active{GLOW}else{PANEL})).cursor_pointer()
                        .hover(|d|d.bg(rgb(GLOW)))
                        .child(sub().truncate().text_color(rgb(if active {GOLD} else {TEXT})).child(tag.to_owned()))
                        .on_click(cx.listener(move|s,_,_,cx|{
                            s.analysis.custom.clone_from(&names);
                            cx.notify();
                        }))
                }))))
            .child(sub().child("Exact odds in the current main deck, drawing without replacement. Turn presets use seven opening cards and one draw each turn, with no mulligans or extra draws."))
            .when(matches!(group,Group::Source(_)),|d|d.child(sub().child("These are potential sources, including conditional lands. See Mana for the counting rules.")))
            .when(size!=99,|d|d.child(sub().text_color(rgb(GOLD)).child(format!("This calculation uses your {size}-card draft."))))
            .child(divider())
            .child(row().justify_between()
                .child(serif(20.).child(if custom {"Choose cards"}else{"Matching cards"}))
                .when(custom,|d|d.child(tab("clear-odds","Clear",false)
                    .on_click(cx.listener(|s,_,_,cx|{s.analysis.custom.clear();cx.notify();})))))
            .when(custom,|d|d.child(sub().child("Use + to include every copy of a card. Select a name to inspect it.")))
            .when(!custom && matches==0,|d|d.child(sub().child("No matching cards in the main deck.")))
            .child(col().children(included))
    }
}

fn checks(issues: &[String]) -> Div {
    col().child(serif(22.).child("Deck checks"))
        .when(issues.is_empty(),|d|d.child(row().gap_2().text_color(rgb(GREEN))
            .child(icon("circle-check",18.,GREEN)).child("All standard checks passed.")))
        .children(issues.iter().map(|message|row().gap_2().flex_none()
            .child(icon("triangle-alert",16.,GOLD)).child(div().flex_1().child(message.clone()))))
        .child(sub().child("Checks use one commander, printed color identity, card limits and the bundled legality snapshot."))
}

#[cfg(test)]
mod tests {
    use super::{
        AnalysisState, COLORS, Catalog, Deck, Group, Report, chances, land_sources, percent,
        tagged_groups,
    };
    use crate::recommended::RECIPES;

    #[test]
    fn notebook_groups_ignore_the_command_zone_and_unplayed_cards() {
        let mut deck = RECIPES[0].deck();
        let name = deck.cards.keys().next().unwrap().clone();
        deck.tags
            .insert(name.clone(), vec!["Engine".into(), "Value".into()]);
        deck.tags
            .insert(deck.commander.clone(), vec!["Engine".into()]);
        deck.tags
            .insert("Not in deck".into(), vec!["Value".into(), "Future".into()]);
        let groups = tagged_groups(&deck);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups["Engine"].len(), 1);
        assert_eq!(groups["Value"], groups["Engine"]);
        assert!(groups["Engine"].contains(&name));
    }

    #[test]
    fn odds_count_without_replacement_and_support_extreme_groups() {
        let v = chances(99, 37, 7, 3);
        assert!((v.at_least - 0.5246842417115791).abs() < 1e-12);
        assert!((v.at_least + v.at_most - v.exactly - 1.).abs() < 1e-12);
        assert!((chances(99, 1, 7, 1).at_least - 7. / 99.).abs() < 1e-12);
        assert_eq!(chances(99, 0, 9, 1).at_least, 0.);
        assert_eq!(chances(99, 99, 9, 9).exactly, 1.);
        assert_eq!(chances(99, 3, 99, 4).at_least, 0.);
        assert_eq!(chances(99, 3, 99, 3).at_least, 1.);
        assert_eq!(chances(4, 2, 2, 2).exactly, 1. / 6.);
        assert_eq!(percent(chances(100, 50, 50, 50).exactly), "<0.01%");
    }

    #[test]
    fn probabilities_cover_every_possible_number_of_hits() {
        for size in [1, 2, 7, 49, 99, 100] {
            for matches in [0, size / 2, size] {
                for draws in [1, size / 2, size] {
                    let sum: f64 = (0..=draws)
                        .map(|hits| chances(size, matches, draws, hits).exactly)
                        .sum();
                    assert!((sum - 1.).abs() < 1e-12);
                }
            }
        }
    }

    #[test]
    fn sources_distinguish_tap_output_from_activation_costs_and_spell_backs() {
        let catalog = Catalog::load();
        let colors = |name: &str| {
            let card = catalog.get(name).unwrap();
            let sources = land_sources(card, "WU");
            COLORS
                .iter()
                .enumerate()
                .filter_map(|(i, c)| sources[i].then_some(c.0))
                .collect::<String>()
        };
        assert_eq!(colors("Command Tower"), "WU");
        assert_eq!(colors("Hallowed Fountain"), "WU");
        assert_eq!(colors("Wastes"), "C");
        assert_eq!(colors("Dryad Arbor"), "G");
        assert_eq!(colors("Blighted Woodland"), "C");
        assert_eq!(colors("Hengegate Pathway"), "WU");
        assert_eq!(colors("Bala Ged Recovery"), "");
        assert_eq!(colors("Arcane Signet"), "");
        assert_eq!(colors("Evolving Wilds"), "");
    }

    #[test]
    fn custom_odds_include_each_copy_but_never_draw_the_commander() {
        let catalog = Catalog::load();
        let mut deck = Deck {
            commander: "Aesi, Tyrant of Gyre Strait".into(),
            ..Deck::default()
        };
        for (name, qty) in [
            ("Island", 4),
            ("Forest", 2),
            ("Cultivate", 1),
            ("Sol Ring", 1),
        ] {
            deck.cards.insert(name.into(), qty);
        }
        let report = Report::new(&deck, &catalog);
        let mut state = AnalysisState::default();
        state
            .custom
            .extend(["Island".into(), "Sol Ring".into(), deck.commander.clone()]);
        assert_eq!(report.population, 8);
        assert_eq!(report.count(Group::Custom, &state), 5);
        assert_eq!(report.count(Group::Source(1), &state), 4);
        assert_eq!(report.count(Group::Lands, &state), 6);
        assert_eq!(report.count(Group::Role(0), &state), 2);
        assert_eq!(report.count(Group::Type("Artifact"), &state), 1);
        assert_eq!(report.pips, [0, 1, 0, 0, 2, 0]);
        for recipe in RECIPES {
            let deck = recipe.deck();
            let report = Report::new(&deck, &catalog);
            assert!(!report.missing);
            assert_eq!(report.population, 99);
            assert_eq!(
                report.count(Group::Lands, &state),
                u64::from(deck.stats(&catalog).lands)
            );
        }
    }
}
