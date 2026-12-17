//! Snapshots capture a deck's contents. Prices always come from the current catalog.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Version {
    name: String,
    saved_at: String,
    commander: String,
    cards: BTreeMap<String, u32>,
}

impl Version {
    fn save(deck: &mut Deck, name: &str) -> Result<usize, &'static str> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 {
            return Err("Enter a snapshot name between 1 and 80 characters.");
        }
        let key = name.to_lowercase();
        if deck.versions.iter().any(|v| v.name.to_lowercase() == key) {
            return Err("This deck already has a snapshot with that name. Choose another name.");
        }
        let version = Self {
            name: name.into(),
            saved_at: chrono::Local::now()
                .format("%d %b %Y  ·  %H:%M")
                .to_string(),
            commander: deck.commander.clone(),
            cards: deck.cards.clone(),
        };
        let index = deck.versions.len();
        deck.versions.push(version);
        Ok(index)
    }

    fn restore(&self, deck: &mut Deck) {
        deck.commander.clone_from(&self.commander);
        deck.cards.clone_from(&self.cards);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Snapshot(usize),
    Deck(usize),
}

impl Target {
    fn initial(decks: &[Deck], index: usize) -> Option<Self> {
        decks[index]
            .versions
            .len()
            .checked_sub(1)
            .map(Self::Snapshot)
            .or_else(|| (0..decks.len()).find(|&i| i != index).map(Self::Deck))
    }

    fn list(self, decks: &[Deck], current: &Deck) -> Deck {
        // Use the active deck's market for both lists, even for a deck saved in another currency.
        let mut list = Deck {
            currency: current.currency,
            ..Deck::default()
        };
        match self {
            Self::Snapshot(i) => {
                let snapshot = &current.versions[i];
                list.name.clone_from(&snapshot.name);
                snapshot.restore(&mut list);
            }
            Self::Deck(i) => {
                let deck = &decks[i];
                list.name.clone_from(&deck.name);
                list.commander.clone_from(&deck.commander);
                list.cards.clone_from(&deck.cards);
            }
        }
        list
    }
}

pub(super) struct Comparison {
    index: usize,
    selected: Option<Target>,
    sidebar: ScrollHandle,
    lists: [ScrollHandle; 2],
    _input: Subscription,
}

impl Comparison {
    fn select(&mut self, target: Target) {
        self.selected = Some(target);
        for list in &self.lists {
            list.set_offset(Point::default());
        }
    }
}

fn canonical<'a>(name: &'a str, catalog: &'a Catalog) -> &'a str {
    catalog.get(name).map_or(name, |card| &card.name)
}

// Count the command zone once. Moving a card between zones changes the commander
// display, but does not add or remove a copy from the deck.
fn differences(decks: [&Deck; 2], catalog: &Catalog) -> [Vec<(String, u32)>; 2] {
    let mut copies = BTreeMap::<&str, [u32; 2]>::new();
    for (side, deck) in decks.into_iter().enumerate() {
        let commander = (!deck.commander.is_empty()).then_some((&deck.commander, &1));
        for (name, &qty) in deck.cards.iter().chain(commander) {
            let count = &mut copies.entry(canonical(name, catalog)).or_default()[side];
            *count = count.saturating_add(qty);
        }
    }
    let mut lists = [vec![], vec![]];
    for (name, [a, b]) in copies {
        if a != b {
            lists[usize::from(b > a)].push((name.to_owned(), a.abs_diff(b)));
        }
    }
    lists
}

fn price_change(
    currency: Currency,
    current: pricing::Estimate,
    other: pricing::Estimate,
) -> String {
    if current.missing > 0 || other.missing > 0 {
        return "Incomplete prices".into();
    }
    let amount = currency.format(current.known_cents.abs_diff(other.known_cents));
    match current.known_cents.cmp(&other.known_cents) {
        std::cmp::Ordering::Less => format!("{amount} less"),
        std::cmp::Ordering::Equal => "Same cost".into(),
        std::cmp::Ordering::Greater => format!("{amount} more"),
    }
}

impl Builder {
    pub(super) fn open_versions(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let input = cx.subscribe_in(&self.version_input, w, |s, _, event, w, cx| match event {
            InputEvent::PressEnter { .. } => s.save_snapshot(w, cx),
            InputEvent::Change if matches!(s.dialog, Some(Dialog::Versions(_))) => {
                s.message = None;
                cx.notify();
            }
            _ => {}
        });
        self.dialog = Some(Dialog::Versions(Box::new(Comparison {
            index: i,
            selected: Target::initial(&self.decks, i),
            sidebar: ScrollHandle::new(),
            lists: Default::default(),
            _input: input,
        })));
        self.message = None;
        self.return_to = None;
        self.version_input.update(cx, |field, cx| {
            field.set_value("", w, cx);
            field.focus(w, cx);
        });
        cx.notify();
    }

    fn save_snapshot(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Versions(view)) = &mut self.dialog else {
            return;
        };
        if self.page != Page::Edit(view.index) {
            return;
        }
        let name = self.version_input.read(cx).value();
        // Saving a checkpoint is independent of edits. history_step retains the
        // current snapshots when switching between undo and redo states.
        match Version::save(&mut self.decks[view.index], &name) {
            Ok(index) => {
                view.select(Target::Snapshot(index));
                view.sidebar.set_offset(Point::default());
                self.version_input
                    .update(cx, |field, cx| field.set_value("", w, cx));
                w.focus(&self.focus);
                self.message = None;
                self.save();
            }
            Err(message) => {
                self.message = Some(message.into());
                self.version_input
                    .update(cx, |field, cx| field.focus(w, cx));
            }
        }
        cx.notify();
    }

    fn restore_snapshot(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Versions(view)) = &self.dialog else {
            return;
        };
        let Some(Target::Snapshot(index)) = view.selected else {
            return;
        };
        if self.page != Page::Edit(view.index) {
            return;
        }
        let snapshot = self.decks[view.index].versions[index].clone();
        self.edit(|deck, _| {
            snapshot.restore(deck);
            Ok(())
        });
        self.clear_query(w, cx);
        self.pane = if snapshot.commander.is_empty() {
            Pane::Commander
        } else {
            Pane::Picks
        };
        self.close(w, cx);
        self.message = Some(format!(
            "Restored “{}”. Undo brings back your previous list.",
            snapshot.name
        ));
        cx.notify();
    }
}

fn curve(bins: &[u32; 8], max: u32, height: f32, tone: u32) -> Div {
    row()
        .h(px(height + 40.))
        .flex_none()
        .items_end()
        .gap_1()
        .children(bins.iter().enumerate().map(|(i, &qty)| {
            let tick = if i == 7 { "7+".into() } else { i.to_string() };
            col()
                .flex_1()
                .items_center()
                .child(
                    sub()
                        .text_color(rgb(if qty == 0 { MUTED } else { TEXT }))
                        .child(qty.to_string()),
                )
                .child(
                    div()
                        .w_full()
                        .rounded_t_sm()
                        .h(px(2. + height * qty as f32 / max as f32))
                        .bg(rgb(if qty == 0 { LINE } else { tone })),
                )
                .child(sub().child(tick))
        }))
}

impl Builder {
    fn version_sidebar(&self, view: &Comparison, cx: &mut Context<Self>) -> Stateful<Div> {
        let current = &self.decks[view.index];
        let choice = |target, title: &str, detail: String| {
            let id = match target {
                Target::Snapshot(i) => ("snapshot", i),
                Target::Deck(i) => ("compare-deck", i),
            };
            let active = view.selected == Some(target);
            row()
                .id(id)
                .flex_none()
                .h(px(52.))
                .px_2()
                .rounded_md()
                .gap_1()
                .cursor_pointer()
                .when(active, |d| d.bg(rgb(0x39312b)).text_color(rgb(GOLD)))
                .when(!active, |d| d.hover(|d| d.bg(rgb(GLOW))))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title.to_owned()),
                        )
                        .child(sub().truncate().child(detail)),
                )
                .when(active, |d| d.child(icon("chevron-right", 16., GOLD)))
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(Dialog::Versions(v)) = &mut s.dialog {
                        v.select(target);
                        s.message = None;
                        cx.notify();
                    }
                }))
        };
        col()
            .id("history-sources")
            .track_scroll(&view.sidebar)
            .h_full()
            .w(px(188.))
            .flex_none()
            .overflow_y_scroll()
            .gap_1()
            .child(label().px_2().child("SNAPSHOTS"))
            .when(current.versions.is_empty(), |d| {
                d.child(sub().px_2().child("No snapshots yet."))
            })
            .children(
                current
                    .versions
                    .iter()
                    .enumerate()
                    .rev()
                    .map(|(i, v)| choice(Target::Snapshot(i), &v.name, v.saved_at.clone())),
            )
            .child(divider().my_2())
            .child(label().px_2().child("OTHER DECKS"))
            .when(self.decks.len() == 1, |d| {
                d.child(sub().px_2().child("No other saved decks."))
            })
            .children(
                self.decks
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != view.index)
                    .map(|(i, deck)| {
                        let detail = if deck.commander.is_empty() {
                            format!("{} cards", deck.count())
                        } else {
                            deck.commander.clone()
                        };
                        choice(Target::Deck(i), &deck.name, detail)
                    }),
            )
    }

    fn version_commander(
        &self,
        deck: &Deck,
        i: usize,
        tone: u32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = canonical(&deck.commander, &self.catalog).to_owned();
        row()
            .id(("version-commander", i))
            .gap_1()
            .h(px(23.))
            .text_size(px(13.))
            .text_color(rgb(tone))
            .child(icon("crown", 15., tone))
            .child(div().flex_1().truncate().child(if name.is_empty() {
                "No commander".into()
            } else {
                name.clone()
            }))
            .when(self.catalog.get(&name).is_some(), |d| {
                d.cursor_pointer()
                    .hover(|d| d.text_color(rgb(TEXT)))
                    .child(icon("chevron-right", 14., MUTED))
                    .on_click(cx.listener(move |s, _, w, cx| s.inspect(name.clone(), w, cx)))
            })
    }

    fn version_changes(
        &self,
        comparison: &Comparison,
        i: usize,
        changes: Vec<(String, u32)>,
        tone: u32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let currency = self.decks[comparison.index].currency;
        col()
            .id(("version-deltas", i))
            .track_scroll(&comparison.lists[i])
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .when(changes.is_empty(), |d| {
                d.child(sub().p_3().child("No extra copies."))
            })
            .children(changes.into_iter().enumerate().map(|(j, (name, qty))| {
                let card = self.catalog.get(&name);
                let price = card
                    .and_then(|c| currency.price(c))
                    .map(|each| currency.format(u64::from(qty) * u64::from(each)))
                    .unwrap_or_else(|| "Unpriced".into());
                row()
                    .id(("version-card", j))
                    .h(px(34.))
                    .flex_none()
                    .px_3()
                    .gap_1()
                    .child(
                        sub()
                            .w(px(27.))
                            .text_color(rgb(tone))
                            .child(format!("{qty}×")),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .child(sub().child(price))
                    .when(card.is_some(), |d| {
                        d.cursor_pointer().hover(|d| d.bg(rgb(GLOW))).on_click(
                            cx.listener(move |s, _, w, cx| s.inspect(name.clone(), w, cx)),
                        )
                    })
            }))
    }

    pub(super) fn versions_view(
        &self,
        comparison: &Comparison,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let current = &self.decks[comparison.index];
        let header = row()
            .gap_3()
            .flex_none()
            .child(serif(27.).child("Deck history"))
            .when(self.save_error.is_some(), |d| {
                d.child(sub().text_color(rgb(RED)).child("Changes are unsaved"))
            })
            .child(space())
            .child(
                div()
                    .w(px(260.))
                    .child(Input::new(&self.version_input).cleanable(true)),
            )
            .child(
                button("save-snapshot", "Save snapshot", "plus", true)
                    .on_click(cx.listener(|s, _, w, cx| s.save_snapshot(w, cx))),
            );
        let view = col().h(height.min(px(704.))).gap_3().child(header);
        let Some(target) = comparison.selected else {
            let total = cards::total_label(current, &self.catalog);
            let empty = panel()
                .flex_1()
                .justify_center()
                .items_center()
                .gap_3()
                .bg(rgb(PANEL))
                .child(icon("cards", 44., GOLD))
                .child(
                    serif(23.)
                        .max_w(px(680.))
                        .truncate()
                        .child(current.name.clone()),
                )
                .child(sub().child(format!("{} cards   ·   {total}", current.count())))
                .child(div().child("Name your first snapshot above to keep this list."))
                .child(sub().child(
                    "Compare later edits with your snapshot, or restore its commander and cards.",
                ));
            return view.child(empty);
        };
        let other = target.list(&self.decks, current);
        let decks = [current, &other];
        let stats = decks.map(|d| d.stats(&self.catalog));
        let estimates = decks.map(|d| pricing::estimate(d, &self.catalog));
        let max = stats
            .iter()
            .flat_map(|s| &s.curve)
            .copied()
            .max()
            .unwrap_or(0)
            .max(1);
        let chart_height = (f32::from(height) * 0.13 - 32.).clamp(24., 58.);
        let snapshot = matches!(target, Target::Snapshot(_));
        let changed_commander = canonical(&current.commander, &self.catalog)
            != canonical(&other.commander, &self.catalog);
        let lists = differences(decks, &self.catalog);
        let same_cards = lists.iter().all(Vec::is_empty);
        let identical = !changed_commander && same_cards;
        let currency = current.currency;
        let mut content = row()
            .min_h_0()
            .flex_1()
            .gap_3()
            .items_start()
            .child(self.version_sidebar(comparison, cx));
        for (i, changes) in lists.into_iter().enumerate() {
            let deck = decks[i];
            let stats = &stats[i];
            let tone = if i == 0 { GOLD } else { GREEN };
            let title = if i == 0 {
                "CURRENT"
            } else if snapshot {
                "SNAPSHOT"
            } else {
                "SAVED DECK"
            };
            let commander =
                self.version_commander(deck, i, if changed_commander { tone } else { MUTED }, cx);
            let estimate = estimates[i];
            let mut total = currency.format(estimate.known_cents);
            if estimate.missing != 0 {
                total.push_str(&format!(" + {} unpriced", estimate.missing));
            }
            let summary = col()
                .flex_none()
                .p_3()
                .gap_1()
                .bg(rgb(PANEL))
                .child(
                    row()
                        .gap_2()
                        .justify_between()
                        .child(label().flex_none().text_color(rgb(tone)).child(title))
                        .child(sub().truncate().text_color(rgb(TEXT)).child(total)),
                )
                .child(serif(20.).truncate().child(deck.name.clone()))
                .child(commander)
                .child(sub().truncate().child(format!(
                    "{} cards   ·   {} lands   ·   {:.2} avg mana",
                    deck.count(),
                    stats.lands,
                    stats.average
                )))
                .child(curve(&stats.curve, max, chart_height, tone));
            let count = changes
                .iter()
                .fold(0u32, |n, (_, qty)| n.saturating_add(*qty));
            let items = self.version_changes(comparison, i, changes, tone, cx);
            content = content.child(
                panel()
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .child(summary)
                    .child(divider())
                    .child(
                        row()
                            .h(px(34.))
                            .flex_none()
                            .justify_between()
                            .px_3()
                            .child(label().text_color(rgb(tone)).child(format!("{title} ONLY")))
                            .child(sub().text_color(rgb(tone)).child(count.to_string())),
                    )
                    .child(items),
            );
        }
        let lands = i64::from(stats[0].lands) - i64::from(stats[1].lands);
        let price = price_change(currency, estimates[0], estimates[1]);
        let summary = if identical {
            "The commander and all card quantities match.".to_string()
        } else if same_cards {
            "Same cards, different commander.".to_string()
        } else {
            let unit = if lands.abs() == 1 { "land" } else { "lands" };
            format!(
                "Current  ·  {price}  ·  {lands:+} {unit}  ·  {:+.2} avg mana",
                stats[0].average - stats[1].average
            )
        };
        view.child(content).child(divider()).child(
            row()
                .gap_3()
                .flex_none()
                .h(px(37.))
                .child(
                    sub()
                        .w(px(188.))
                        .child(format!("{} estimates", currency.source())),
                )
                .child(
                    sub()
                        .flex_1()
                        .truncate()
                        .text_color(rgb(TEXT))
                        .child(summary),
                )
                .when(snapshot && !identical, |d| {
                    d.child(
                        button("restore-snapshot", "Restore snapshot", "undo-2", false)
                            .on_click(cx.listener(|s, _, w, cx| s.restore_snapshot(w, cx))),
                    )
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BTreeMap, Catalog, Currency, Deck, Target, Version, differences, price_change, pricing,
    };

    #[test]
    fn old_libraries_load_and_snapshots_round_trip_without_nesting() {
        let mut deck: Deck = serde_json::from_str(
            r#"{"name":"Frogs","commander":"Yargle, Glutton of Urborg","cards":{"Swamp":9}}"#,
        )
        .unwrap();
        assert!(deck.versions.is_empty());
        Version::save(&mut deck, " First draft ").unwrap();
        deck.cards.clear();
        deck.commander.clear();
        Version::save(&mut deck, "Fresh start").unwrap();
        let data = serde_json::to_value(&deck).unwrap();
        assert!(data["versions"][1].get("versions").is_none());
        let mut loaded: Deck = serde_json::from_value(data).unwrap();
        assert_eq!(loaded.versions, deck.versions);
        assert_eq!(loaded.versions[0].name, "First draft");

        loaded.name = "Renamed".into();
        loaded.currency = Currency::Usd;
        loaded.budget_cents = Some(7450);
        loaded.notes = "Keep these notes".into();
        loaded.tags.insert("Swamp".into(), vec!["Mana".into()]);
        loaded.considering.push("Sol Ring".into());
        let mut expected = loaded.clone();
        expected.commander = "Yargle, Glutton of Urborg".into();
        expected.cards.insert("Swamp".into(), 9);
        loaded.versions[0].clone().restore(&mut loaded);
        assert_eq!(
            serde_json::to_value(loaded).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
    }

    #[test]
    fn saving_rejects_empty_or_long_names_and_never_overwrites_a_snapshot() {
        let mut deck = Deck::default();
        deck.cards.insert("Forest".into(), 1);
        Version::save(&mut deck, "Before cuts").unwrap();
        deck.cards.clear();
        for invalid in ["   ", " before CUTS ", &"é".repeat(81)] {
            assert!(Version::save(&mut deck, invalid).is_err());
        }
        assert_eq!(deck.versions.len(), 1);
        assert_eq!(deck.versions[0].cards["Forest"], 1);
    }

    #[test]
    fn compares_excess_copies_across_zones_aliases_and_unknown_cards() {
        let catalog = Catalog::load();
        let valki = &catalog.get("Valki, God of Lies").unwrap().name;
        let yargle = "Yargle, Glutton of Urborg";
        let a = Deck {
            commander: valki.clone(),
            cards: BTreeMap::from([
                (yargle.to_owned(), 1),
                ("Swamp".into(), 6),
                ("Nazgul".into(), 1),
                ("Nazgûl".into(), 2),
            ]),
            ..Deck::default()
        };
        let b = Deck {
            commander: yargle.to_owned(),
            cards: BTreeMap::from([
                ("Valki, God of Lies".into(), 1),
                ("Swamp".into(), 9),
                ("Nazgûl".into(), 1),
                ("Unknown spell".into(), 1),
            ]),
            ..Deck::default()
        };
        assert_eq!(
            differences([&a, &b], &catalog),
            [
                vec![("Nazgûl".to_owned(), 2)],
                vec![("Swamp".to_owned(), 3), ("Unknown spell".to_owned(), 1)]
            ]
        );
        assert_eq!(differences([&a, &a], &catalog), [vec![], vec![]]);
    }

    #[test]
    fn defaults_to_latest_snapshot_then_another_deck_and_uses_the_open_market() {
        let mut decks = vec![Deck {
            currency: Currency::Usd,
            ..Deck::default()
        }];
        assert!(Target::initial(&decks, 0).is_none());
        decks.push(Deck {
            currency: Currency::Eur,
            ..Deck::default()
        });
        let other = Target::initial(&decks, 0).unwrap();
        assert!(matches!(other, Target::Deck(1)));
        assert_eq!(other.list(&decks, &decks[0]).currency, Currency::Usd);
        assert_eq!(decks[1].currency, Currency::Eur);
        Version::save(&mut decks[0], "Empty").unwrap();
        decks[0].commander = "The Ur-Dragon".into();
        decks[0].cards.insert("Forest".into(), 8);
        Version::save(&mut decks[0], "With lands").unwrap();
        decks[0].cards.clear();
        let list = Target::initial(&decks, 0).unwrap().list(&decks, &decks[0]);
        assert_eq!(list.name, "With lands");
        let stats = list.stats(&Catalog::load());
        assert_eq!(stats.lands, 8);
        assert_eq!(stats.curve[7], 1);
    }

    #[test]
    fn price_change_does_not_report_savings_for_missing_quotes() {
        let small = pricing::Estimate {
            known_cents: 101,
            missing: 0,
        };
        let large = pricing::Estimate {
            known_cents: 211,
            missing: 0,
        };
        let unknown = pricing::Estimate {
            missing: 1,
            ..small
        };
        assert_eq!(price_change(Currency::Eur, small, large), "€1.10 less");
        assert_eq!(price_change(Currency::Usd, large, small), "$1.10 more");
        assert_eq!(
            price_change(Currency::Eur, unknown, large),
            "Incomplete prices"
        );
        assert_eq!(
            price_change(Currency::Eur, large, unknown),
            "Incomplete prices"
        );
    }
}
