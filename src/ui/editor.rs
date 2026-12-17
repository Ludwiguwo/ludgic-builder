use super::*;

const BATCH: usize = 60;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Group {
    Type,
    Mana,
    Price,
    Color,
    Tags,
    Owned,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Self::Type => "By type",
            Self::Mana => "By mana",
            Self::Price => "By price",
            Self::Color => "By color",
            Self::Tags => "By tag",
            Self::Owned => "Owned",
        }
    }
    fn next(self) -> Self {
        match self {
            Self::Type => Self::Mana,
            Self::Mana => Self::Price,
            Self::Price => Self::Color,
            Self::Color => Self::Tags,
            Self::Tags => Self::Owned,
            Self::Owned => Self::Type,
        }
    }
}

impl Builder {
    pub(super) fn library(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let width = f32::from(window.viewport_size().width) - 112.;
        let columns = if self.gallery {
            (width / 182.).floor().max(3.) as usize
        } else {
            1
        };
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
                    .when(width >= 890., |d| {
                        d.child(sub().child(format!("{},{:03} cards", count / 1000, count % 1000)))
                    })
                    .child(space())
                    .child(
                        button("inventory", "Collection", "layers", false)
                            .on_click(cx.listener(|s, _, w, cx| s.open_inventory(None, w, cx))),
                    )
                    .child(self.market_toggle(false, cx))
                    .when(width >= 930., |d| d.child(sub().child("Color identity")))
                    .child(self.filters(cx)),
            )
            .child(
                panel()
                    .flex_1()
                    .child(self.search(None, columns, width, cx)),
            )
    }

    fn search(
        &self,
        deck: Option<&Deck>,
        columns: usize,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let query = self.query.read(cx).value();
        let choosing = deck.is_some() && self.pane == Pane::Commander;
        let leader = deck.and_then(|d| self.catalog.get(&d.commander));
        let available = deck.and_then(|d| pricing::BudgetFilter::new(d, &self.catalog, choosing));
        let mut search_error = None;
        let candidates: Box<dyn Iterator<Item = &Card> + '_> = if crate::query::is_advanced(&query)
        {
            match self.advanced_matches(&query, deck) {
                Ok(list) => Box::new(
                    list.into_iter()
                        .filter(|card| !(choosing || self.leaders_only) || card.commander),
                ),
                Err(error) => {
                    search_error = Some(error);
                    Box::new(std::iter::empty())
                }
            }
        } else {
            Box::new(self.catalog.search(&query, choosing || self.leaders_only))
        };
        let list: Vec<_> = candidates
            .filter(|card| !self.owned_only || self.inventory.cards().contains_key(&card.name))
            .filter(|card| self.color.is_none_or(|c| card.colors.contains(c)))
            .filter(|card| {
                choosing || leader.is_none_or(|l| card.colors.chars().all(|c| l.colors.contains(c)))
            })
            .filter(|card| {
                !self.affordable || available.as_ref().is_none_or(|filter| filter.allows(card))
            })
            .skip(self.batch * BATCH)
            .take(BATCH + 1)
            .collect();
        let has_next = list.len() > BATCH;
        let names: Vec<_> = list
            .into_iter()
            .take(BATCH)
            .map(|c| c.name.clone())
            .collect();
        let empty = names.is_empty();
        let gallery = deck.is_none() && self.gallery;
        let results = uniform_list(
            "catalog-results",
            names.len().div_ceil(columns),
            cx.processor(
                move |s, range: std::ops::Range<usize>, window, cx| -> Vec<Div> {
                    // Keep all visible scans below the full-resolution image cache limit.
                    let high_res = columns
                        * (1 + (f32::from(window.viewport_size().height) / 300.).ceil() as usize)
                        <= 24;
                    range
                        .map(|index| {
                            let start = index * columns;
                            if gallery {
                                let end = (start + columns).min(names.len());
                                let cards = names[start..end].iter().map(|name| {
                                    s.gallery_item(
                                        s.catalog.get(name).unwrap(),
                                        width / columns as f32,
                                        high_res,
                                        cx,
                                    )
                                });
                                row()
                                    .w_full()
                                    .px_2()
                                    .py_2()
                                    .children(cards)
                                    .children((end - start..columns).map(|_| space()))
                            } else {
                                s.result(index, s.catalog.get(&names[start]).unwrap(), None, cx)
                            }
                        })
                        .collect()
                },
            ),
        )
        .track_scroll(self.results_scroll.clone())
        .flex_1()
        .min_h_0()
        .w_full();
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
                    .child(
                        tab(
                            "query-help",
                            if self.owned_only { "Owned" } else { "Filters" },
                            self.owned_only,
                        )
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.message = None;
                            s.dialog = Some(Dialog::SearchHelp);
                            w.focus(&s.focus);
                            cx.notify();
                        })),
                    )
                    .when(available.is_some(), |d| {
                        d.child(
                            tab("affordable", "Within budget", self.affordable).on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.affordable = !s.affordable;
                                    s.reset_results();
                                    cx.notify();
                                }),
                            ),
                        )
                    })
                    .when(deck.is_none(), |d| {
                        d.child(
                            tab("gallery", "Gallery", self.gallery).on_click(cx.listener(
                                |s, _, _, cx| {
                                    s.gallery = true;
                                    s.reset_results();
                                    cx.notify();
                                },
                            )),
                        )
                        .child(tab("rows", "Details", !self.gallery).on_click(cx.listener(
                            |s, _, _, cx| {
                                s.gallery = false;
                                s.reset_results();
                                cx.notify();
                            },
                        )))
                        .child(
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
            .when(empty, |d| {
                d.child(sub().p_5().child(search_error.unwrap_or_else(|| {
                    "No matching cards. Try another name or adjust your filters.".into()
                })))
            })
            .when(!empty, |d| d.child(results))
            .when(page > 0 || has_next, |d| {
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
                        .when(has_next, |d| {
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

    fn suggestions(&self, deck: &Deck, cx: &mut Context<Self>) -> Div {
        let header = if deck.commander.is_empty() {
            "Choose a commander to see suggestions."
        } else if self.picks.is_empty() && deck.budget_cents.is_some() {
            "No priced suggestions fit. Adjust your budget or remove a card."
        } else if self.picks.iter().any(|p| p.replace.is_some()) {
            "Swap a card to lower the estimated cost. Review the new total first."
        } else if deck.count() >= 100 {
            "Choose Swap to replace a card and stay at 100."
        } else if deck.budget_cents.is_some() {
            "Prioritizing cards that leave room for the rest of the deck."
        } else {
            "Based on your commander, strategy and missing roles."
        };
        col()
            .flex_1()
            .min_h_0()
            .child(sub().px_5().py_3().child(header))
            .child(divider())
            .child(
                uniform_list(
                    "picks",
                    self.picks.len(),
                    cx.processor(|s, range: std::ops::Range<usize>, _, cx| -> Vec<Div> {
                        range
                            .map(|i| {
                                let p = &s.picks[i];
                                s.result(i, s.catalog.get(&p.name).unwrap(), Some(p), cx)
                            })
                            .collect()
                    }),
                )
                .w_full()
                .flex_1()
                .min_h_0(),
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
            let group = match self.grouping {
                Group::Type => kind.to_owned(),
                Group::Mana => card
                    .map(|c| {
                        if crate::deck::is_land(c) {
                            "Lands".into()
                        } else if c.mana_value >= 7. {
                            "Mana value 7+".into()
                        } else {
                            format!("Mana value {}", c.mana_value)
                        }
                    })
                    .unwrap_or_else(|| "Unknown".into()),
                Group::Color => card
                    .map(|c| match c.colors.as_str() {
                        "" => "Colorless",
                        "G" => "Green",
                        "W" => "White",
                        "U" => "Blue",
                        "R" => "Red",
                        "B" => "Black",
                        _ => "Multicolor",
                    })
                    .unwrap_or("Unknown")
                    .to_owned(),
                Group::Price => "Highest total first".into(),
                Group::Tags => deck
                    .tags
                    .get(name)
                    .and_then(|tags| tags.first())
                    .cloned()
                    .unwrap_or_else(|| "Untagged".into()),
                Group::Owned => if self.inventory.count(name) >= quantity {
                    "In collection"
                } else {
                    "Need copies"
                }
                .into(),
            };
            groups
                .entry(group)
                .or_insert_with(Vec::new)
                .push((name, quantity, card));
        }
        if groups.is_empty() {
            return col()
                .p_6()
                .gap_2()
                .child(serif(21.).child("Your deck is empty"))
                .child(sub().child(
                    "Choose a commander, then use + to add cards from search or suggestions.",
                ));
        }
        let mut entries = vec![];
        for (kind, mut group) in groups {
            if self.grouping == Group::Price {
                group.sort_by_key(|(_, qty, card)| {
                    std::cmp::Reverse(
                        card.and_then(|c| deck.currency.price(c))
                            .map(|price| u64::from(price) * u64::from(*qty)),
                    )
                });
            }
            let count = group
                .iter()
                .fold(0u32, |acc, (_, n, _)| acc.saturating_add(*n));
            entries.push((kind.to_uppercase(), count, true));
            for (name, qty, _) in group {
                entries.push((name.clone(), qty, false));
            }
        }
        col().flex_1().min_h_0().child(
            uniform_list(
                ("mainboard", self.grouping as usize),
                entries.len(),
                cx.processor(move |s, range: std::ops::Range<usize>, _, cx| -> Vec<Div> {
                    range
                        .map(|id| {
                            let (name, qty, header) = &entries[id];
                            let line = row()
                                .w_full()
                                .h(px(60.))
                                .px_3()
                                .gap_1()
                                .border_b_1()
                                .border_color(rgb(LINE));
                            if *header {
                                return line
                                    .gap_2()
                                    .bg(rgb(BG))
                                    .child(label().truncate().child(name.clone()))
                                    .child(sub().child(qty.to_string()));
                            }
                            let card = s.catalog.get(name);
                            let remove = name.clone();
                            let add = name.clone();
                            let inspect = name.clone();
                            let invalid = card.is_none_or(|card| match s.page {
                                Page::Edit(i) => {
                                    s.catalog.get(&s.decks[i].commander).is_some_and(|l| {
                                        !card.colors.chars().all(|c| l.colors.contains(c))
                                    })
                                }
                                _ => false,
                            });
                            let currency = s.currency();
                            let subtotal = card
                                .and_then(|c| currency.price(c))
                                .map(|n| currency.format(n as u64 * u64::from(*qty)))
                                .unwrap_or_else(|| "Unpriced".into());
                            line.child(
                                row()
                                    .id(("deck-card", id))
                                    .h_full()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_2()
                                    .rounded_md()
                                    .when(card.is_some(), |d| {
                                        d.cursor_pointer().hover(|d| d.bg(rgb(GLOW)))
                                    })
                                    .when_some(card, |d, c| {
                                        d.child(s.scan(c, false, false, 34., cx))
                                    })
                                    .child(sub().child(format!("{qty}×")))
                                    .child(
                                        col()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .truncate()
                                                    .when(invalid, |d| d.text_color(rgb(RED)))
                                                    .child(name.clone()),
                                            )
                                            .when_some(card, |d, c| d.child(cost(c))),
                                    )
                                    .child(sub().text_color(rgb(GOLD)).child(subtotal))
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
                            .child(
                                tool(("plus", id), "plus").on_click(cx.listener(
                                    move |s, _, _, cx| {
                                        s.add(&add);
                                        cx.notify();
                                    },
                                )),
                            )
                        })
                        .collect()
                }),
            )
            .w_full()
            .flex_1()
            .min_h_0(),
        )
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
            Pane::Search | Pane::Commander => self.search(Some(deck), 1, 0., cx),
            Pane::Picks => self.suggestions(deck, cx),
            Pane::Stats => self.stats(deck, &issues, cx),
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
            .when(!self.previous.is_empty(), |d| {
                d.child(
                    button("undo", "Undo", "undo-2", false)
                        .px_3()
                        .on_click(cx.listener(|s, _, _, cx| s.history_step(false, cx))),
                )
            })
            .when(!self.redo.is_empty(), |d| {
                d.child(
                    tool("redo", "redo-2")
                        .on_click(cx.listener(|s, _, _, cx| s.history_step(true, cx))),
                )
            })
            .child(
                button("playtest", "Playtest", "play", false)
                    .on_click(cx.listener(move |s, _, w, cx| s.start_playtest(i, w, cx))),
            )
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
                button("tools", "Deck tools", "sliders-horizontal", true).on_click(cx.listener(
                    move |s, _, w, cx| {
                        w.focus(&s.focus);
                        s.message = None;
                        s.dialog = Some(Dialog::Toolbox(i));
                        cx.notify();
                    },
                )),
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
                    .when(leader.is_none(), |d| d.child(icon("crown", 24., GOLD)))
                    .when_some(leader, |d, c| d.child(self.scan(c, false, false, 42., cx)))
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
                            .child(
                                row()
                                    .gap_2()
                                    .child(mana(leader.map_or("", |c| c.colors.as_str()), 17.))
                                    .when_some(leader, |d, c| {
                                        d.child(
                                            sub()
                                                .text_color(rgb(GOLD))
                                                .child(cards::quote(c, deck.currency)),
                                        )
                                    }),
                            )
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
                        tab(
                            "group-by",
                            self.grouping.title(),
                            self.grouping != Group::Type,
                        )
                        .h(px(28.))
                        .px_2()
                        .child(icon("chevron-right", 14., MUTED))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.grouping = s.grouping.next();
                            cx.notify();
                        })),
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
                                s.analysis.show_checks();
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
        col()
            .flex_1()
            .min_h_0()
            .px_6()
            .py_4()
            .gap_3()
            .child(title)
            .child(self.budget_strip(i, cx))
            .child(
                row().flex_1().min_h_0().gap_5().child(left).child(
                    panel()
                        .flex_1()
                        .h_full()
                        .min_w_0()
                        .child(tabs)
                        .child(divider())
                        .child(tools.opacity(0.6 + 0.4 * self.motion.content())),
                ),
            )
    }
}
