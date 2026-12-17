use super::*;
use crate::combos::{Hit, Report, find, game_changers};
use std::rc::Rc;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Section {
    #[default]
    Complete,
    Away,
    Changers,
}

#[derive(Default)]
pub(super) struct Finder {
    deck: Option<Deck>,
    prices: String,
    pending: Option<Task<()>>,
    report: Option<Rc<Report>>,
    section: Section,
    cheap_first: bool,
    selected: usize,
    scroll: UniformListScrollHandle,
}

impl Finder {
    fn reset(&mut self, section: Section) {
        self.section = section;
        self.selected = 0;
        self.scroll = UniformListScrollHandle::new();
    }

    fn refresh(&mut self, deck: &Deck, catalog: &Catalog, cx: &mut Context<Builder>) {
        if self.deck.as_ref().is_some_and(|prev| {
            prev.commander == deck.commander
                && prev.cards == deck.cards
                && prev.currency == deck.currency
                && self.prices == catalog.price_date()
        }) {
            return;
        }
        // Keep only the inputs the scan needs, never a copy of the version history.
        let deck = Deck {
            commander: deck.commander.clone(),
            cards: deck.cards.clone(),
            currency: deck.currency,
            ..Deck::default()
        };
        self.deck = Some(deck.clone());
        self.prices = catalog.price_date().to_owned();
        self.report = None;
        let catalog = catalog.clone();
        let task = cx
            .background_executor()
            .spawn(async move { find(&deck, &catalog) });
        // Replacing the task cancels delivery of a previous deck's results.
        self.pending = Some(cx.spawn(async move |this, cx| {
            let report = task.await;
            let _ = this.update(cx, |s, cx| {
                let finder = s.combo_finder.get_mut();
                finder.reset(if !report.complete.is_empty() {
                    Section::Complete
                } else if !report.away.is_empty() {
                    Section::Away
                } else if !report.changers.is_empty() {
                    Section::Changers
                } else {
                    Section::Complete
                });
                finder.report = Some(Rc::new(report));
                cx.notify();
            });
        }));
    }
}

fn matches(report: &Report, section: Section, cheap_first: bool) -> &[Hit] {
    match section {
        Section::Complete => &report.complete,
        Section::Away if cheap_first => &report.cheapest,
        Section::Away => &report.away,
        Section::Changers => &[],
    }
}

fn source(id: &'static str, text: &'static str, url: &'static str) -> Stateful<Div> {
    row()
        .id(id)
        .gap_1()
        .cursor_pointer()
        .text_size(px(13.))
        .text_color(rgb(GOLD))
        .hover(|d| d.text_color(rgb(TEXT)))
        .child(text)
        .child(icon("external-link", 13., GOLD))
        .on_click(move |_, _, cx| cx.open_url(url))
}

impl Builder {
    pub(super) fn combos_view(&self, i: usize, height: Pixels, cx: &mut Context<Self>) -> Div {
        let deck = &self.decks[i];
        let mut finder = self.combo_finder.borrow_mut();
        finder.refresh(deck, &self.catalog, cx);
        let mut view = col().w_full().h(height.min(px(704.))).gap_3().child(
            row()
                .flex_none()
                .gap_3()
                .child(serif(26.).child("Combo finder"))
                .child(sub().flex_1().truncate().child(deck.name.clone())),
        );
        let Some(report) = finder.report.as_ref() else {
            return view.child(sub().child("Checking the offline Commander Spellbook index…"));
        };
        let section = finder.section;
        let cheap = finder.cheap_first;
        let mut tabs = row().flex_none().gap_1();
        for (page, title, count) in [
            (Section::Complete, "In deck", report.complete.len()),
            (Section::Away, "One card away", report.away.len()),
            (Section::Changers, "Game Changers", report.changers.len()),
        ] {
            tabs = tabs.child(
                tab(("combo-tab", page as usize), title, section == page)
                    .gap_2()
                    .child(count.to_string())
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.combo_finder.get_mut().reset(page);
                        cx.notify();
                    })),
            );
        }
        if section == Section::Away && !report.away.is_empty() {
            tabs = tabs.child(space()).child(
                tab("combo-cheap", "Lowest price first", cheap).on_click(cx.listener(
                    move |s, _, _, cx| {
                        let finder = s.combo_finder.get_mut();
                        finder.cheap_first = !cheap;
                        finder.reset(Section::Away);
                        cx.notify();
                    },
                )),
            );
        }
        view = view.child(tabs);
        if section == Section::Changers {
            return view.child(self.game_changer_list(report.clone(), deck.currency, cx));
        }
        if !report.has_commander {
            return view
                .child(sub().child("Choose a commander to find combos in its color identity."));
        }
        let info = row()
            .gap_2()
            .flex_none()
            .child(source(
                "combo-source",
                "Commander Spellbook",
                "https://commanderspellbook.com/",
            ))
            .child(sub().child(format!(
                "{} card combinations  ·  {}",
                report.total, report.date
            )))
            .child(space())
            .child(sub().child("Check the setup before playing."));
        let hits = matches(report, section, cheap);
        let Some(&hit) = hits.get(finder.selected) else {
            let message = if section == Section::Away {
                "No combos in your commander’s colors are missing exactly one card."
            } else if report.away.is_empty() {
                "No complete combos found in this index."
            } else {
                "No complete combos found in this index. Try the One card away tab."
            };
            return view
                .child(
                    panel()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .child(sub().child(message)),
                )
                .child(info);
        };
        let selected = finder.selected;
        let currency = deck.currency;
        let report = report.clone();
        let list = uniform_list(
            "combo-results",
            hits.len(),
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| -> Vec<Div> {
                let hits = matches(&report, section, cheap);
                range
                    .map(|index| {
                        let entry = hits[index];
                        let names = entry
                            .combo
                            .pieces()
                            .map(|piece| piece.name.as_str())
                            .filter(|&name| Some(name) != entry.missing)
                            .collect::<Vec<_>>()
                            .join(" + ");
                        let price = entry
                            .missing
                            .and_then(|name| s.catalog.get(name))
                            .map(|card| cards::quote(card, currency));
                        let active = index == selected;
                        div().h(px(83.)).w_full().pb_1().child(
                            col()
                                .id(("combo-match", index))
                                .size_full()
                                .justify_center()
                                .rounded_md()
                                .px_3()
                                .gap_1()
                                .cursor_pointer()
                                .when(active, |d| d.bg(rgb(0x39312b)))
                                .when(!active, |d| d.hover(|d| d.bg(rgb(GLOW))))
                                .child(
                                    row()
                                        .gap_2()
                                        .child(
                                            div()
                                                .min_w_0()
                                                .flex_1()
                                                .truncate()
                                                .text_size(px(14.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(if active { GOLD } else { TEXT }))
                                                .child(
                                                    entry
                                                        .missing
                                                        .map(str::to_owned)
                                                        .unwrap_or_else(|| names.clone()),
                                                ),
                                        )
                                        .when_some(price, |d, p| {
                                            d.child(
                                                sub().flex_none().text_color(rgb(GOLD)).child(p),
                                            )
                                        }),
                                )
                                .child(sub().truncate().child(if entry.missing.is_some() {
                                    format!("With {names}")
                                } else {
                                    format!("{} cards in deck", entry.combo.pieces().count())
                                }))
                                .child(
                                    sub()
                                        .truncate()
                                        .text_color(rgb(GREEN))
                                        .child(entry.combo.outcome()),
                                )
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.combo_finder.get_mut().selected = index;
                                    cx.notify();
                                })),
                        )
                    })
                    .collect()
            }),
        )
        .track_scroll(finder.scroll.clone())
        .w(px(305.))
        .flex_none()
        .h_full();
        view.child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap_3()
                .child(list)
                .child(self.combo_detail(i, hit, cx)),
        )
        .child(info)
    }

    fn combo_detail(&self, i: usize, hit: Hit, cx: &mut Context<Self>) -> Div {
        let combo = hit.combo;
        let deck = &self.decks[i];
        let mut sum = Some(0u64);
        let mut pieces = col().flex_none().gap_1();
        // Keep the missing card accessible even when a combo has many pieces.
        let mut sorted = combo.pieces().collect::<Vec<_>>();
        sorted.sort_by_key(|p| Some(p.name.as_str()) != hit.missing);
        for (n, piece) in sorted.into_iter().enumerate() {
            let name = piece.name.as_str();
            let card = self.catalog.get(name).expect("matched card");
            let missing = Some(name) == hit.missing;
            sum = sum
                .zip(deck.currency.price(card))
                .map(|(total, cents)| total + u64::from(cents));
            let mut setup = piece.setup.clone();
            if piece.leader {
                setup.push_str(" · Must be commander");
            }
            if missing && self.inventory.count(name) > 0 {
                setup.push_str(" · In collection");
            }
            pieces = pieces.child(
                row()
                    .id(("combo-card", n))
                    .flex_none()
                    .w_full()
                    .p_2()
                    .gap_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(missing, |d| d.bg(rgb(0x39312b)))
                    .hover(|d| d.bg(rgb(GLOW)))
                    .child(self.scan(card, false, false, 32., cx))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .line_height(px(19.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(if missing { GOLD } else { TEXT }))
                                    .child(name),
                            )
                            .child(sub().child(setup)),
                    )
                    .child(
                        col()
                            .items_end()
                            .gap_1()
                            .when(missing, |d| d.child(label().child("MISSING")))
                            .child(sub().child(cards::quote(card, deck.currency))),
                    )
                    .child(icon("chevron-right", 14., MUTED))
                    .on_click(cx.listener(move |s, _, w, cx| s.inspect(name.to_owned(), w, cx))),
            );
        }
        let total = sum.map_or_else(
            || "Some cards unpriced".into(),
            |n| format!("{} total", deck.currency.format(n)),
        );
        let price = row()
            .justify_between()
            .flex_none()
            .child(label().child("CARDS & STARTING ZONES"))
            .child(sub().child(total));
        let body = col()
            .id(SharedString::from(format!("combo-{}", combo.id)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_2()
            .px_3()
            .pt_3()
            .child(price)
            .child(pieces)
            .child(divider())
            .child(label().flex_none().child("RESULT"))
            .child(
                sub()
                    .flex_none()
                    .text_color(rgb(GREEN))
                    .child(combo.outcome()),
            )
            .child(label().flex_none().child("PREREQUISITES"))
            .child(
                sub()
                    .flex_none()
                    .text_color(rgb(TEXT))
                    .child(if combo.mana.is_empty() {
                        "No additional mana listed.".to_owned()
                    } else {
                        format!("Mana needed   {}", combo.mana)
                    }),
            )
            .when(!combo.needs.is_empty(), |d| {
                d.child(sub().flex_none().child(combo.needs.as_str()))
            })
            .child(div().h_1().flex_none());
        let actions = row()
            .flex_none()
            .p_2()
            .gap_2()
            .child(
                button("combo-steps", "View steps", "external-link", false).on_click(
                    move |_, _, cx| {
                        cx.open_url(&format!(
                            "https://commanderspellbook.com/combo/{}/",
                            combo.id
                        ))
                    },
                ),
            )
            .child(space())
            .when_some(hit.missing, |d, name| {
                let swap = deck.count() == 100;
                d.child(
                    button(
                        "add-combo",
                        if swap { "Swap in" } else { "Add missing card" },
                        if swap { "replace" } else { "plus" },
                        true,
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if s.page == Page::Edit(i) {
                            if swap {
                                s.return_to = s.dialog.take();
                                s.swap_dialog(name.to_owned(), w, cx);
                            } else {
                                s.add(name);
                                cx.notify();
                            }
                        }
                    })),
                )
            });
        panel()
            .flex_1()
            .min_w_0()
            .bg(rgb(PANEL))
            .child(body)
            .child(divider())
            .child(actions)
    }

    fn game_changer_list(
        &self,
        report: Rc<Report>,
        currency: Currency,
        cx: &mut Context<Self>,
    ) -> Div {
        let list = game_changers();
        let empty = report.changers.is_empty();
        let rows = uniform_list(
            "game-changers",
            report.changers.len(),
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| -> Vec<Div> {
                range
                    .map(|index| {
                        let (name, group) = &report.changers[index];
                        let card = s.catalog.get(name).expect("matched Game Changer");
                        let inspect = name.clone();
                        div().w_full().h(px(62.)).child(
                            row()
                                .id(("game-changer", index))
                                .size_full()
                                .px_3()
                                .gap_3()
                                .rounded_md()
                                .cursor_pointer()
                                .hover(|d| d.bg(rgb(GLOW)))
                                .child(s.scan(card, false, false, 34., cx))
                                .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                                .child(sub().text_color(rgb(GOLD)).child(*group))
                                .child(cost(card))
                                .child(
                                    sub()
                                        .w(px(85.))
                                        .text_right()
                                        .child(cards::quote(card, currency)),
                                )
                                .child(icon("chevron-right", 15., MUTED))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.inspect(inspect.clone(), w, cx)
                                })),
                        )
                    })
                    .collect()
            }),
        )
        .w_full()
        .min_h_0()
        .flex_1();
        col().flex_1().min_h_0().gap_3()
            .child(sub().child("Game Changers are a guide for pregame discussions. Their count alone cannot determine a deck’s bracket."))
            .child(divider())
            .when(empty, |d| d.child(sub().child("No Game Changers found in this deck.")))
            .child(rows)
            .child(row().gap_2().flex_none()
                .child(source("game-changer-source", "Wizards of the Coast", &list.source))
                .child(sub().child(format!("Commander update  ·  {}", list.date))))
    }
}
