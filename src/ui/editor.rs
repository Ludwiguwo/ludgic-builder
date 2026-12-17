use super::*;

const BATCH: usize = 40;

impl Builder {
    pub(super) fn library(&self, cx: &mut Context<Self>) -> Div {
        let count = self.catalog.cards().len();
        col()
            .flex_1()
            .min_h_0()
            .px(px(40.))
            .py_6()
            .gap_5()
            .child(
                row()
                    .gap_4()
                    .child(serif(32.).child("Card library"))
                    .child(sub().child(format!("{},{:03} cards", count / 1000, count % 1000)))
                    .child(space())
                    .child(sub().child("Color identity"))
                    .child(self.filters(cx)),
            )
            .child(panel().flex_1().child(self.search(None, cx)))
    }

    fn search(&self, deck: Option<&Deck>, cx: &mut Context<Self>) -> Div {
        let query = self.query.read(cx).value();
        let choosing = deck.is_some() && self.pane == Pane::Commander;
        let leader = deck.and_then(|d| self.catalog.get(&d.commander));
        let list: Vec<_> = self
            .catalog
            .search(&query, choosing || self.leaders_only)
            .filter(|card| self.color.is_none_or(|c| card.colors.contains(c)))
            .filter(|card| {
                choosing || leader.is_none_or(|l| card.colors.chars().all(|c| l.colors.contains(c)))
            })
            .skip(self.batch * BATCH)
            .take(BATCH + 1)
            .collect();
        let mut results = col()
            .id("catalog-results")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.results_scroll);
        for (i, card) in list.iter().take(BATCH).enumerate() {
            results = results.child(self.result(i, card, None, deck, choosing, cx));
        }
        let page = self.batch;
        col()
            .flex_1()
            .min_h_0()
            .child(
                row()
                    .p_3()
                    .gap_2()
                    .flex_none()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.query)
                                .cleanable(true)
                                .prefix(icon("search", 16., MUTED)),
                        ),
                    )
                    .when(deck.is_none(), |d| {
                        d.child(
                            tab("leaders", "Commanders only", self.leaders_only).on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.leaders_only = !s.leaders_only;
                                    s.reset_results();
                                    cx.notify();
                                }),
                            ),
                        )
                    }),
            )
            .child(divider())
            .child(results.when(list.is_empty(), |d| {
                d.child(
                    sub()
                        .p_5()
                        .child("No matching cards. Try another name or rules term."),
                )
            }))
            .when(page > 0 || list.len() > BATCH, |d| {
                d.child(
                    row()
                        .h(px(45.))
                        .flex_none()
                        .px_4()
                        .border_t_1()
                        .border_color(rgb(LINE))
                        .gap_3()
                        .child(sub().child(format!("Page {}", page + 1)))
                        .child(space())
                        .when(page > 0, |d| {
                            d.child(tab("prev", "Previous", false).on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.reset_results();
                                    s.batch = page - 1;
                                    cx.notify();
                                },
                            )))
                        })
                        .when(list.len() > BATCH, |d| {
                            d.child(tab("next", "Next", false).on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.reset_results();
                                    s.batch = page + 1;
                                    cx.notify();
                                },
                            )))
                        }),
                )
            })
    }

    fn result(
        &self,
        i: usize,
        card: &Card,
        reason: Option<&str>,
        deck: Option<&Deck>,
        choosing: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let name = card.name.clone();
        let inspect = name.clone();
        let subtitle = reason.unwrap_or(&card.type_line).to_owned();
        let mut line = row()
            .w_full()
            .h(px(64.))
            .flex_none()
            .px_3()
            .gap_2()
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .id(("detail", i))
                    .gap_3()
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .cursor_pointer()
                    .rounded_md()
                    .px_2()
                    .hover(|d| d.bg(rgb(GLOW)))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(name.clone()),
                            )
                            .child(
                                sub()
                                    .truncate()
                                    .when(reason.is_some(), |d| d.text_color(rgb(GOLD)))
                                    .child(subtitle),
                            ),
                    )
                    .child(cost(card))
                    .when(deck.is_none(), |d| {
                        d.child(div().w(px(144.)).pl_6().child(mana(&card.colors, 17.)))
                            .child(icon("chevron-right", 16., MUTED))
                    })
                    .on_click(cx.listener(move |s, _, w, cx| s.inspect(inspect.clone(), w, cx))),
            );
        if let Some(deck) = deck {
            if choosing {
                line = line.child(
                    tab(("lead", i), "Choose", true)
                        .on_click(cx.listener(move |s, _, w, cx| s.choose(name.clone(), w, cx))),
                );
            } else if deck.count() == 100
                && !deck.cards.contains_key(&name)
                && deck.commander != name
            {
                line =
                    line.child(tab(("swap", i), "Swap", true).on_click(
                        cx.listener(move |s, _, w, cx| s.swap_dialog(name.clone(), w, cx)),
                    ));
            } else {
                let quantity = deck.cards.get(&name).copied().unwrap_or_default();
                if quantity > 0 {
                    line = line.child(sub().child(format!("{quantity}×")));
                }
                line = line.child(tool(("add", i), "plus").on_click(cx.listener(
                    move |s, _, _, cx| {
                        s.add(&name);
                        cx.notify();
                    },
                )));
            }
        }
        line
    }

    fn suggestions(&self, deck: &Deck, cx: &mut Context<Self>) -> Div {
        let header = if deck.count() >= 100 {
            "Choose Swap to replace a card and stay at 100."
        } else if deck.commander.is_empty() {
            "Choose a commander to see suggestions."
        } else {
            "Based on your commander, strategy and missing roles."
        };
        col()
            .flex_1()
            .min_h_0()
            .child(sub().px_5().py_3().child(header))
            .child(divider())
            .child(
                col()
                    .id("picks")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(self.picks.iter().enumerate().filter_map(|(i, p)| {
                        let card = self.catalog.get(&p.name)?;
                        Some(self.result(i, card, Some(&p.reason), Some(deck), false, cx))
                    })),
            )
    }

    fn mainboard(&self, deck: &Deck, cx: &mut Context<Self>) -> Div {
        let mut groups = std::collections::BTreeMap::new();
        let types = [
            "Land",
            "Creature",
            "Planeswalker",
            "Artifact",
            "Enchantment",
            "Instant",
            "Sorcery",
            "Battle",
        ];
        for (name, &quantity) in &deck.cards {
            let card = self.catalog.get(name);
            let kind = card
                .and_then(|c| {
                    let front = c.type_line.split(" // ").next()?;
                    types
                        .iter()
                        .find(|t| front.split_whitespace().any(|w| w == **t))
                })
                .copied()
                .unwrap_or("Other");
            groups
                .entry(kind)
                .or_insert_with(Vec::new)
                .push((name, quantity, card));
        }
        let mut scroll = col()
            .id("mainboard")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_3()
            .pb_4();
        if groups.is_empty() {
            scroll = scroll.child(
                col()
                    .p_6()
                    .gap_2()
                    .child(serif(21.).child("Your deck is empty"))
                    .child(sub().child(
                        "Choose a commander, then use + to add cards from search or suggestions.",
                    )),
            );
        }
        let mut id = 0usize;
        for (kind, entries) in groups {
            let count = entries
                .iter()
                .fold(0u32, |total, (_, n, _)| total.saturating_add(*n));
            scroll = scroll.child(
                row()
                    .flex_none()
                    .h(px(38.))
                    .px_2()
                    .gap_2()
                    .child(label().child(kind.to_uppercase()))
                    .child(sub().child(count.to_string()))
                    .child(div().flex_1().h_px().bg(rgb(LINE))),
            );
            for (name, qty, card) in entries {
                id += 1;
                let remove = name.clone();
                let add = name.clone();
                let inspect = name.clone();
                let invalid = card.is_none_or(|card| {
                    self.catalog
                        .get(&deck.commander)
                        .is_some_and(|l| !card.colors.chars().all(|c| l.colors.contains(c)))
                });
                scroll = scroll.child(
                    row()
                        .flex_none()
                        .h(px(34.))
                        .gap_1()
                        .child(
                            row()
                                .id(("deck-card", id))
                                .h_full()
                                .flex_1()
                                .min_w_0()
                                .gap_2()
                                .px_2()
                                .rounded_md()
                                .when(card.is_some(), |d| {
                                    d.cursor_pointer().hover(|d| d.bg(rgb(GLOW)))
                                })
                                .child(sub().w(px(25.)).child(format!("{qty}×")))
                                .child(
                                    div()
                                        .truncate()
                                        .flex_1()
                                        .when(invalid, |d| d.text_color(rgb(RED)))
                                        .child(name.clone()),
                                )
                                .when_some(card, |d, c| d.child(cost(c)))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.inspect(inspect.clone(), w, cx)
                                })),
                        )
                        .child(tool(("minus", id), "minus").on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.edit(|deck, _| {
                                    deck.remove(&remove);
                                    Ok(())
                                });
                                cx.notify();
                            },
                        )))
                        .child(tool(("plus", id), "plus").on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.add(&add);
                                cx.notify();
                            },
                        ))),
                );
            }
        }
        col().flex_1().min_h_0().child(scroll)
    }

    fn stats(&self, deck: &Deck, issues: &[String]) -> Div {
        let stats = deck.stats(&self.catalog);
        let max = stats.curve.iter().copied().max().unwrap_or(1).max(1) as f32;
        let graph = row().items_end().gap_3().h(px(138.)).flex_none().children(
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
                            .h(px(2. + 84. * n as f32 / max))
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
        col().flex_1().min_h_0().child(col().id("checks").size_full().overflow_y_scroll().p_5().gap_3()
            .child(serif(23.).child("Mana curve"))
            .child(sub().child(format!("{} lands   ·   {:.2} average mana value excluding lands",stats.lands,stats.average)))
            .child(graph).child(divider()).child(serif(23.).child("Deck checks"))
            .when(issues.is_empty(),|d|d.child(row().gap_2().text_color(rgb(GREEN)).child(icon("circle-check",18.,GREEN)).child("All standard checks passed.")))
            .children(issues.iter().map(|msg|row().gap_2().flex_none().child(icon("triangle-alert",16.,GOLD)).child(div().flex_1().child(msg.clone()))))
            .child(sub().child("Checks use one commander, printed color identity, card limits and the bundled legality snapshot.")))
    }

    pub(super) fn editor(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let deck = &self.decks[i];
        let issues = deck.issues(&self.catalog);
        let leader = self.catalog.get(&deck.commander);
        let name = deck.commander.clone();
        let mut tabs = row().flex_none().p_2().gap_1();
        for (pane, title) in [
            (Pane::Commander, "Commander"),
            (Pane::Search, "Cards"),
            (Pane::Picks, "Suggestions"),
            (Pane::Stats, "Analysis"),
        ] {
            tabs = tabs.child(
                tab(title, title, self.pane == pane)
                    .px_2()
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.pane = pane;
                        s.message = None;
                        s.clear_query(w, cx);
                        if matches!(pane, Pane::Commander | Pane::Search) {
                            w.focus(&s.query.focus_handle(cx));
                        } else {
                            w.focus(&s.focus);
                        }
                        cx.notify();
                    })),
            );
        }
        let tools = match self.pane {
            Pane::Search | Pane::Commander => self.search(Some(deck), cx),
            Pane::Picks => self.suggestions(deck, cx),
            Pane::Stats => self.stats(deck, &issues),
        };
        let status = if issues.is_empty() {
            "Checks passed".to_string()
        } else {
            format!("{} to review", issues.len())
        };
        let tone = if issues.is_empty() { GREEN } else { GOLD };
        let title = row()
            .flex_none()
            .gap_3()
            .child(
                tool("back", "arrow-left")
                    .on_click(cx.listener(|s, _, w, cx| s.go(Page::Decks, w, cx))),
            )
            .child(serif(27.).truncate().child(deck.name.clone()))
            .child(
                tab("rename", "Rename", false)
                    .on_click(cx.listener(|s, _, w, cx| s.name_dialog(None, true, w, cx))),
            )
            .child(space())
            .when(self.save_error.is_none(), |d| {
                d.child(sub().flex_none().child("Saved locally"))
            })
            .when(!self.previous.is_empty(), |d| {
                d.child(
                    button("undo", "Undo", "undo-2", false).on_click(cx.listener(
                        move |s, _, _, cx| {
                            if let Some(prev) = s.previous.pop() {
                                s.decks[i] = prev;
                                s.picks = s.decks[i].suggestions(&s.catalog);
                                s.save();
                                s.message = None;
                                if s.decks[i].commander.is_empty() {
                                    s.pane = Pane::Commander;
                                }
                            }
                            cx.notify();
                        },
                    )),
                )
            })
            .child(
                button("export", "Copy list", "copy", false).on_click(cx.listener(
                    move |s, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(library::export(
                            &s.decks[i],
                        )));
                        s.message = Some("Deck list copied to the clipboard.".into());
                        cx.notify();
                    },
                )),
            )
            .child(
                tab("delete", "Delete", false)
                    .text_color(rgb(RED))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.message = None;
                        s.dialog = Some(Dialog::Remove(i));
                        cx.notify();
                    })),
            );
        let left = panel()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                row()
                    .gap_3()
                    .px_4()
                    .py_4()
                    .bg(rgb(PANEL))
                    .flex_none()
                    .child(icon("crown", 24., GOLD))
                    .child(
                        col()
                            .id("leader-info")
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .cursor_pointer()
                            .child(serif(20.).truncate().child(if name.is_empty() {
                                "Choose a commander".to_string()
                            } else {
                                name.clone()
                            }))
                            .child(mana(leader.map_or("", |c| c.colors.as_str()), 17.))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if name.is_empty() {
                                    s.pane = Pane::Commander;
                                    cx.notify();
                                } else {
                                    s.inspect(name.clone(), w, cx);
                                }
                            })),
                    )
                    .child(
                        tab("change", "Change", false).on_click(cx.listener(|s, _, w, cx| {
                            s.pane = Pane::Commander;
                            s.clear_query(w, cx);
                            cx.notify();
                        })),
                    ),
            )
            .child(
                row()
                    .flex_none()
                    .h(px(46.))
                    .px_4()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{} / 100 cards", deck.count())),
                    )
                    .child(
                        row()
                            .id("status")
                            .gap_2()
                            .cursor_pointer()
                            .text_color(rgb(tone))
                            .child(icon(
                                if issues.is_empty() {
                                    "circle-check"
                                } else {
                                    "triangle-alert"
                                },
                                16.,
                                tone,
                            ))
                            .child(status)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.pane = Pane::Stats;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div().h(px(3.)).w_full().flex_none().bg(rgb(LINE)).child(
                    div()
                        .h_full()
                        .w(relative(deck.count().min(100) as f32 / 100.))
                        .bg(rgb(tone)),
                ),
            )
            .child(self.mainboard(deck, cx));
        col().flex_1().min_h_0().p_6().gap_4().child(title).child(
            row().flex_1().min_h_0().gap_5().child(left).child(
                panel()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .child(tabs)
                    .child(divider())
                    .child(tools),
            ),
        )
    }
}
