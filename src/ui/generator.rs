use super::*;
use std::time::Instant;

pub(super) enum Stage {
    Form,
    Working(Instant),
    Preview(Box<Deck>),
}

pub(super) struct Generator {
    source: Option<usize>,
    leader: Option<String>,
    choosing: bool,
    pub(super) stage: Stage,
}

impl Builder {
    pub(super) fn open_generator(
        &mut self,
        source: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = source.map(|i| &self.decks[i]);
        let budget = draft.and_then(|d| d.budget_cents);
        let leader = draft
            .filter(|d| !d.commander.is_empty())
            .map(|d| d.commander.clone());
        let ready = budget.is_some() && leader.is_some();
        self.draft_currency = draft.map_or(self.market, |d| d.currency);
        self.message = None;
        self.return_to = None;
        self.dialog = Some(Dialog::Generate(Generator {
            source,
            leader,
            choosing: false,
            stage: Stage::Form,
        }));
        self.leader_input
            .update(cx, |field, cx| field.set_value("", w, cx));
        self.budget_input.update(cx, |field, cx| {
            field.set_value(
                budget
                    .map(|n| format!("{}.{:02}", n / 100, n % 100))
                    .unwrap_or_default(),
                w,
                cx,
            );
            field.focus(w, cx);
        });
        if ready {
            self.run_generator(w, cx);
        }
        cx.notify();
    }

    pub(super) fn run_generator(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Generate(form)) = &mut self.dialog else {
            return;
        };
        if matches!(form.stage, Stage::Working(_)) {
            return;
        }
        self.message = None;
        let budget = pricing::parse_budget(&self.budget_input.read(cx).value());
        let amount = match budget {
            Ok(Some(limit)) if limit > 0 => limit,
            Ok(_) => {
                self.message = Some("Enter a total budget above zero.".into());
                cx.notify();
                return;
            }
            Err(e) => {
                self.message = Some(e);
                cx.notify();
                return;
            }
        };
        if form.choosing {
            self.message = Some("Select a commander from the list or use Automatic.".into());
            cx.notify();
            return;
        }
        let mut draft = form
            .source
            .map(|i| self.decks[i].clone())
            .unwrap_or_default();
        draft.budget_cents = Some(amount);
        draft.currency = self.draft_currency;
        draft.commander = form.leader.clone().unwrap_or_default();
        let variant = self.build_variant;
        if draft.commander.is_empty() {
            self.build_variant = self.build_variant.wrapping_add(1);
        }
        let started = Instant::now();
        form.stage = Stage::Working(started);
        w.focus(&self.focus);
        cx.notify();
        let catalog = self.catalog.clone();
        let job = cx
            .background_executor()
            .spawn(async move { crate::autobuild::build(&draft, &catalog, variant) });
        cx.spawn(async move |view, cx| {
            let result = job.await;
            let _ = view.update(cx, |s, cx| {
                if let Some(Dialog::Generate(form)) = &mut s.dialog
                    && matches!(form.stage,Stage::Working(t) if t==started)
                {
                    form.stage = match result {
                        Ok(deck) => Stage::Preview(Box::new(deck)),
                        Err(error) => {
                            s.message = Some(error);
                            Stage::Form
                        }
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn keep_generated(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Generate(form)) = &self.dialog else {
            return;
        };
        let Stage::Preview(deck) = &form.stage else {
            return;
        };
        let total = pricing::estimate(deck, &self.catalog);
        if total.missing > 0
            || deck.budget_cents.is_none_or(|b| total.known_cents > b)
            || !deck.issues(&self.catalog).is_empty()
        {
            self.message =
                Some("This list no longer fits. Adjust your budget and generate again.".into());
            cx.notify();
            return;
        }
        let deck = deck.as_ref().clone();
        if let Some(i) = form.source {
            if self.page != Page::Edit(i) {
                return;
            }
            self.edit(|d, _| {
                *d = deck;
                Ok(())
            });
            self.pane = Pane::Picks;
            self.close(w, cx);
            self.message =
                Some("Deck completed. Undo restores your original cards and budget.".into());
        } else {
            self.create(deck, w, cx);
        }
        cx.notify();
    }

    pub(super) fn generator_view(
        &self,
        form: &Generator,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let draft = form.source.map(|i| &self.decks[i]);
        let title = if draft.is_some() {
            "Finish deck"
        } else {
            "Generate a deck"
        };
        match &form.stage {
            Stage::Working(_) => {
                return col()
                    .gap_3()
                    .child(serif(26.).child(title))
                    .child(sub().child("Choosing spells and lands within your budget…"));
            }
            Stage::Preview(deck) => return self.generated_view(form, deck, height, cx),
            Stage::Form => {}
        }
        let locked = draft.is_some_and(|d| !d.commander.is_empty());
        let automatic = !form.choosing && form.leader.is_none();
        let mut view =
            col()
                .gap_3()
                .child(serif(27.).child(title))
                .child(sub().child(match draft {
                    Some(d) => format!(
                        "Keep all {} chosen cards and fill the remaining {} slots.",
                        d.count(),
                        100 - d.count()
                    ),
                    None => {
                        "Build a complete 100-card list, including your commander and lands.".into()
                    }
                }))
                .child(label().child("TOTAL BUDGET"))
                .child(
                    row()
                        .gap_3()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(&self.budget_input).cleanable(true)),
                        )
                        .child(self.market_toggle(true, cx)),
                )
                .child(
                    row()
                        .gap_2()
                        .child(label().child("COMMANDER"))
                        .child(space())
                        .when(!locked, |d| {
                            d.child(tab("auto-leader", "Automatic", automatic).on_click(
                                cx.listener(|s, _, w, cx| {
                                    if let Some(Dialog::Generate(f)) = &mut s.dialog {
                                        f.leader = None;
                                        f.choosing = false;
                                    }
                                    s.message = None;
                                    w.focus(&s.focus);
                                    cx.notify();
                                }),
                            ))
                            .child(
                                tab("choose-leader", "Choose commander", !automatic).on_click(
                                    cx.listener(|s, _, w, cx| {
                                        if let Some(Dialog::Generate(f)) = &mut s.dialog {
                                            f.leader = None;
                                            f.choosing = true;
                                        }
                                        s.message = None;
                                        s.leader_input.update(cx, |field, cx| {
                                            field.set_value("", w, cx);
                                            field.focus(w, cx);
                                        });
                                        cx.notify();
                                    }),
                                ),
                            )
                        }),
                );
        if form.choosing {
            let query = self.leader_input.read(cx).value();
            let results = self
                .catalog
                .search(&query, true)
                .filter(|c| {
                    self.draft_currency.price(c).is_some()
                        && !c.text.contains("Rulebreaker —")
                        && !c.text.contains("choose a color before the game begins")
                        && draft.is_none_or(|d| {
                            d.cards.keys().all(|n| {
                                self.catalog.get(n).is_some_and(|main| {
                                    main.name != c.name && crate::deck::in_identity(main, c)
                                })
                            })
                        })
                })
                .take(40)
                .collect::<Vec<_>>();
            let list = col()
                .id("leader-hits")
                .overflow_y_scroll()
                .h(
                    (height - px(if self.message.is_some() { 377. } else { 312. }))
                        .clamp(px(68.), px(205.)),
                )
                .when(results.is_empty(), |d| {
                    d.child(sub().child("No matching priced commander fits these cards."))
                })
                .children(results.into_iter().enumerate().map(|(i, card)| {
                    let name = card.name.clone();
                    row()
                        .id(("leader-choice", i))
                        .flex_none()
                        .h(px(42.))
                        .px_2()
                        .gap_2()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(GLOW)))
                        .child(div().flex_1().truncate().child(name.clone()))
                        .child(mana(&card.colors, 16.))
                        .child(
                            sub()
                                .w(px(90.))
                                .text_right()
                                .text_color(rgb(GOLD))
                                .child(cards::quote(card, self.draft_currency)),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if let Some(Dialog::Generate(f)) = &mut s.dialog {
                                f.leader = Some(name.clone());
                                f.choosing = false;
                            }
                            s.message = None;
                            w.focus(&s.focus);
                            cx.notify();
                        }))
                }));
            view = view
                .child(Input::new(&self.leader_input).cleanable(true))
                .child(list);
        } else if let Some(name) = &form.leader {
            if let Some(card) = self.catalog.get(name) {
                view = view.child(
                    row()
                        .gap_3()
                        .child(self.scan(card, false, false, 48., cx))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(serif(19.).truncate().child(name.clone()))
                                .child(mana(&card.colors, 17.)),
                        )
                        .child(
                            div()
                                .text_color(rgb(GOLD))
                                .child(cards::quote(card, self.draft_currency)),
                        ),
                );
            }
        } else {
            view=view.child(row().gap_3().bg(rgb(PANEL)).rounded_md().p_3()
                .child(icon("crown",21.,GOLD))
                .child(sub().flex_1().child("Pick a commander that fits your budget and build around its colors and abilities.")));
        }
        view.child(divider()).child(
            row()
                .gap_2()
                .child(
                    col()
                        .gap_1()
                        .child(
                            sub().child(format!("{} via Scryfall", self.draft_currency.source())),
                        )
                        .child(self.price_status(cx)),
                )
                .child(space())
                .child(
                    button("run-generator", "Generate deck", "cards", true)
                        .on_click(cx.listener(|s, _, w, cx| s.run_generator(w, cx))),
                ),
        )
    }

    fn generated_view(
        &self,
        form: &Generator,
        deck: &Deck,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let leader = self
            .catalog
            .get(&deck.commander)
            .expect("validated commander");
        let currency = deck.currency;
        let cost_total = pricing::estimate(deck, &self.catalog).known_cents;
        let budget = deck.budget_cents.expect("validated generation budget");
        let stats = deck.stats(&self.catalog);
        let mut lines: Vec<_> = deck.cards.iter().map(|(n, q)| (n.clone(), *q)).collect();
        lines.sort_by_key(|(name, _)| self.catalog.get(name).is_some_and(crate::deck::is_land));
        let list = uniform_list(
            "generated-list",
            lines.len(),
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| -> Vec<Div> {
                range
                    .map(|i| {
                        let (name, qty) = &lines[i];
                        let card = s.catalog.get(name).expect("validated card");
                        let inspect = name.clone();
                        let subtotal = u64::from(currency.price(card).unwrap()) * u64::from(*qty);
                        row().w_full().h(px(58.)).child(
                            row()
                                .id(("inspect-generated", i))
                                .w_full()
                                .h_full()
                                .gap_3()
                                .px_2()
                                .cursor_pointer()
                                .rounded_md()
                                .hover(|d| d.bg(rgb(GLOW)))
                                .child(s.scan(card, false, false, 32., cx))
                                .child(sub().w(px(24.)).child(format!("{qty}×")))
                                .child(
                                    col()
                                        .min_w_0()
                                        .flex_1()
                                        .child(div().truncate().child(name.clone()))
                                        .child(sub().truncate().child(card.type_line.clone())),
                                )
                                .child(cost(card))
                                .child(
                                    sub()
                                        .w(px(82.))
                                        .text_right()
                                        .text_color(rgb(GOLD))
                                        .child(currency.format(subtotal)),
                                )
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.inspect(inspect.clone(), w, cx)
                                })),
                        )
                    })
                    .collect()
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full();
        let name = leader.name.clone();
        col()
            .h(height.min(px(642.)))
            .gap_3()
            .child(
                row()
                    .id("preview-generated-leader")
                    .gap_4()
                    .cursor_pointer()
                    .flex_none()
                    .child(self.scan(leader, false, false, 76., cx))
                    .child(
                        col()
                            .gap_1()
                            .min_w_0()
                            .flex_1()
                            .child(
                                row()
                                    .gap_2()
                                    .child(label().child("COMMANDER"))
                                    .child(mana(&leader.colors, 16.)),
                            )
                            .child(serif(24.).truncate().child(leader.name.clone()))
                            .child(sub().child(format!(
                                "100 cards   ·   {} lands   ·   {:.2} average mana",
                                stats.lands, stats.average
                            ))),
                    )
                    .child(
                        sub()
                            .text_color(rgb(GOLD))
                            .child(cards::quote(leader, currency)),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.inspect(name.clone(), w, cx))),
            )
            .child(
                row()
                    .gap_2()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(PANEL))
                    .child(icon("circle-check", 18., GREEN))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(currency.format(cost_total)),
                    )
                    .child(sub().child(format!("of {} budget", currency.format(budget))))
                    .child(space())
                    .child(sub().text_color(rgb(GREEN)).child(format!(
                        "{} remaining",
                        currency.format(budget.saturating_sub(cost_total))
                    ))),
            )
            .child(
                row()
                    .justify_between()
                    .child(label().child("MAIN DECK"))
                    .child(sub().child(format!(
                        "{}  ·  {}",
                        currency.source(),
                        self.catalog.price_date()
                    ))),
            )
            .child(list)
            .child(divider())
            .child(
                row()
                    .gap_2()
                    .child(
                        button("adjust", "Back", "arrow-left", false).on_click(cx.listener(
                            |s, _, _, cx| {
                                if let Some(Dialog::Generate(f)) = &mut s.dialog {
                                    f.stage = Stage::Form;
                                }
                                s.message = None;
                                cx.notify();
                            },
                        )),
                    )
                    .when(form.leader.is_none(), |d| {
                        d.child(
                            button("vary", "Try another", "replace", false)
                                .on_click(cx.listener(|s, _, w, cx| s.run_generator(w, cx))),
                        )
                    })
                    .child(space())
                    .child(
                        button(
                            "keep",
                            if form.source.is_some() {
                                "Apply to deck"
                            } else {
                                "Save deck"
                            },
                            "check",
                            true,
                        )
                        .on_click(cx.listener(|s, _, w, cx| s.keep_generated(w, cx))),
                    ),
            )
    }
}
