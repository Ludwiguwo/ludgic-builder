use super::*;
use std::{cell::Cell, collections::BTreeMap, rc::Rc, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Notes,
    Tags,
    Maybeboard,
}

pub(super) struct Notebook {
    index: usize,
    section: Section,
    notes: Entity<InputState>,
    writing: bool,
    pending: Rc<Cell<bool>>,
    save_task: Option<Task<()>>,
    _shutdown: Subscription,
    filter: Entity<InputState>,
    card_scroll: ScrollHandle,
    selected: Option<String>,
    tag: Entity<InputState>,
    search: Entity<InputState>,
    matches: Option<Rc<Vec<String>>>,
    results: UniformListScrollHandle,
}

fn card_names(deck: &Deck) -> impl Iterator<Item = &String> {
    std::iter::once(&deck.commander)
        .filter(|name| !name.is_empty())
        .chain(deck.cards.keys().filter(|name| **name != deck.commander))
        .chain(
            deck.considering
                .iter()
                .filter(|name| **name != deck.commander && !deck.cards.contains_key(*name)),
        )
}

fn tags_for<'a>(deck: &'a Deck, name: &str) -> &'a [String] {
    deck.tags.get(name).map(Vec::as_slice).unwrap_or_default()
}

fn matching_cards<'a>(deck: &'a Deck, filter: &str) -> Vec<&'a String> {
    let query = filter.trim().to_lowercase();
    card_names(deck)
        .filter(|name| {
            let tags = tags_for(deck, name);
            if let Some(exact) = query.strip_prefix('#') {
                return tags.iter().any(|tag| tag.to_lowercase() == exact);
            }
            query.is_empty()
                || name.to_lowercase().contains(&query)
                || tags.iter().any(|tag| tag.to_lowercase().contains(&query))
        })
        .collect()
}

fn add_tag(deck: &mut Deck, name: &str, input: &str) -> Result<(), String> {
    let tag = input.trim().trim_start_matches('#').trim();
    if tag.is_empty() {
        return Err("Enter a tag name.".into());
    }
    let key = tag.to_lowercase();
    if tags_for(deck, name).iter().any(|t| t.to_lowercase() == key) {
        return Err(format!("{name} already has this tag."));
    }
    // Keep a single spelling across the deck, including tags entered by hand.
    let tag = deck
        .tags
        .values()
        .flatten()
        .find(|t| t.to_lowercase() == key)
        .cloned()
        .unwrap_or_else(|| tag.to_owned());
    deck.tags.entry(name.to_owned()).or_default().push(tag);
    Ok(())
}

fn remove_tag(deck: &mut Deck, name: &str, tag: &str) {
    if let Some(tags) = deck.tags.get_mut(name) {
        tags.retain(|t| t != tag);
        if tags.is_empty() {
            deck.tags.remove(name);
        }
    }
}

impl Notebook {
    fn selection<'a>(&self, cards: &[&'a String]) -> Option<&'a String> {
        cards
            .iter()
            .copied()
            .find(|name| Some(*name) == self.selected.as_ref())
            .or_else(|| cards.first().copied())
    }
}

impl Builder {
    pub(super) fn open_notebook(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let notes = cx.new(|cx| {
            InputState::new(w, cx)
                .multi_line(true)
                .soft_wrap(true)
                .default_value(self.decks[i].notes.clone())
                .placeholder("What do you look for in an opening hand? How does this deck win?")
        });
        let filter = cx.new(|cx| single_line(w, cx).placeholder("Find a card or tag"));
        let tag = cx.new(|cx| single_line(w, cx).placeholder("New tag, e.g. Protection"));
        let search =
            cx.new(|cx| single_line(w, cx).placeholder("Search the catalog for candidates"));
        let pending = Rc::new(Cell::new(false));

        cx.subscribe(&notes, |s, field, event, cx| {
            if matches!(event, InputEvent::Change) {
                s.update_notes(field.read(cx).value().to_string(), cx);
            }
        })
        .detach();
        // The close button and Escape both drop the form. Flush the most recent
        // edit even if the debounce timer hasn't fired or the window itself closes.
        let dirty = pending.clone();
        cx.observe_release(&notes, move |s, _, cx| {
            if dirty.replace(false) {
                s.save();
                cx.notify();
            }
        })
        .detach();
        let dirty = pending.clone();
        let shutdown = cx.on_release(move |s, _| {
            if dirty.replace(false) {
                s.save();
            }
        });
        cx.subscribe(&filter, |s, _, event, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(Dialog::Notebook(form)) = &mut s.dialog
            {
                form.card_scroll.set_offset(Default::default());
                form.selected = None;
                s.message = None;
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&tag, w, |s, _, event, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                s.submit_tag(w, cx);
            }
        })
        .detach();
        cx.subscribe(&search, |s, field, event, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(Dialog::Notebook(form)) = &mut s.dialog
            {
                let query = field.read(cx).value();
                form.matches = (!query.trim().is_empty()).then(|| {
                    Rc::new(
                        s.catalog
                            .search(&query, false)
                            .map(|c| c.name.clone())
                            .collect(),
                    )
                });
                form.results.scroll_to_item_strict(0, ScrollStrategy::Top);
                s.message = None;
                cx.notify();
            }
        })
        .detach();

        self.message = None;
        self.return_to = None;
        w.focus(&notes.focus_handle(cx));
        self.dialog = Some(Dialog::Notebook(Box::new(Notebook {
            index: i,
            section: Section::Notes,
            notes,
            writing: false,
            pending,
            save_task: None,
            _shutdown: shutdown,
            filter,
            card_scroll: ScrollHandle::new(),
            selected: None,
            tag,
            search,
            matches: None,
            results: UniformListScrollHandle::new(),
        })));
        cx.notify();
    }

    fn update_notes(&mut self, notes: String, cx: &mut Context<Self>) {
        let Some(Dialog::Notebook(form)) = &mut self.dialog else {
            return;
        };
        let i = form.index;
        if self.page != Page::Edit(i) || self.decks[i].notes == notes {
            return;
        }
        // One editor Undo step per visit to the notes tab. The text field has
        // its own fine-grained undo stack while the notebook is open.
        if !form.writing {
            form.writing = true;
            self.edit(|deck, _| {
                deck.notes = notes;
                Ok(())
            });
        } else {
            self.decks[i].notes = notes;
            form.pending.set(true);
            form.save_task = Some(cx.spawn(async |view, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
                let _ = view.update(cx, |s, cx| {
                    s.flush_notes();
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    fn flush_notes(&mut self) {
        if let Some(Dialog::Notebook(form)) = &mut self.dialog
            && form.pending.replace(false)
        {
            form.save_task = None;
            self.save();
        }
    }

    fn submit_tag(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Notebook(form)) = &self.dialog else {
            return;
        };
        let cards = matching_cards(&self.decks[form.index], &form.filter.read(cx).value());
        let Some(name) = form.selection(&cards).cloned() else {
            return;
        };
        let field = form.tag.clone();
        let value = field.read(cx).value();
        self.edit(|deck, _| add_tag(deck, &name, &value));
        if self.message.is_none() {
            field.update(cx, |input, cx| input.set_value("", w, cx));
        }
        w.focus(&field.focus_handle(cx));
        cx.notify();
    }

    pub(super) fn notebook_view(
        &self,
        form: &Notebook,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let deck = &self.decks[form.index];
        let header = row()
            .gap_3()
            .flex_none()
            .child(icon("book-open", 23., GOLD))
            .child(serif(26.).flex_none().child("Deck notebook"))
            .child(sub().flex_1().min_w_0().truncate().child(deck.name.clone()))
            .child(pill(format!("{}/100", deck.count())))
            .child(
                sub()
                    .text_color(rgb(GOLD))
                    .child(cards::total_label(deck, &self.catalog)),
            );
        let mut tabs = row().flex_none().gap_1();
        for (section, title) in [
            (Section::Notes, "Primer & notes"),
            (Section::Tags, "Card tags"),
            (Section::Maybeboard, "Maybeboard"),
        ] {
            tabs = tabs.child(
                tab(title, title, form.section == section)
                    .when(section == Section::Maybeboard, |d| {
                        d.gap_2().child(pill(deck.considering.len().to_string()))
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.flush_notes();
                        if let Some(Dialog::Notebook(form)) = &mut s.dialog {
                            if form.section != section {
                                form.writing = false;
                                form.section = section;
                            }
                            let input = match section {
                                Section::Notes => &form.notes,
                                Section::Tags => &form.filter,
                                Section::Maybeboard => &form.search,
                            };
                            w.focus(&input.focus_handle(cx));
                        }
                        s.message = None;
                        cx.notify();
                    })),
            );
        }
        let content = match form.section {
            Section::Notes => {
                let words = deck.notes.split_whitespace().count();
                col()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .child(
                        row()
                            .justify_between()
                            .child(sub().child(
                                "Record your game plan, key interactions and playtest results.",
                            ))
                            .child(sub().child(format!(
                                "{words} {}",
                                if words == 1 { "word" } else { "words" }
                            ))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .child(Input::new(&form.notes).h_full()),
                    )
            }
            Section::Tags => self.tag_view(form, deck, cx),
            Section::Maybeboard => self.maybeboard_view(form, deck, cx),
        };
        let footer = row().gap_2().flex_none();
        let footer = if let Some(error) = &self.save_error {
            let i = form.index;
            footer
                .child(icon("triangle-alert", 16., RED))
                .child(
                    sub()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(RED))
                        .child(format!("Unsaved changes · {error}")),
                )
                .when(!deck.notes.is_empty(), |d| {
                    d.child(button("copy-notes", "Copy notes", "copy", false).on_click(
                        cx.listener(move |s, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                s.decks[i].notes.clone(),
                            ));
                        }),
                    ))
                })
                .child(
                    button("retry-notebook", "Retry save", "", true).on_click(cx.listener(
                        |s, _, _, cx| {
                            s.save();
                            cx.notify();
                        },
                    )),
                )
        } else {
            footer
                .child(sub().child(if form.pending.get() {
                    "Saving…"
                } else {
                    "Saved locally"
                }))
                .child(space())
                .child(
                    button("notebook-done", "Done", "check", true).on_click(cx.listener(
                        |s, _, w, cx| {
                            s.flush_notes();
                            if s.save_error.is_none() {
                                s.close(w, cx);
                            }
                            cx.notify();
                        },
                    )),
                )
        };
        col()
            .h(height.min(px(704.)))
            .gap_3()
            .child(header)
            .child(tabs)
            .child(divider())
            .child(content)
            .child(footer)
    }

    fn tag_view(&self, form: &Notebook, deck: &Deck, cx: &mut Context<Self>) -> Div {
        let query = form.filter.read(cx).value();
        let cards = matching_cards(deck, &query);
        let selected = form.selection(&cards);
        let rows = cards.iter().copied().enumerate().map(|(i, name)| {
            let active = Some(name) == selected;
            let summary = tags_for(deck, name).join("  ·  ");
            let key = name.clone();
            row()
                .id(("tag-card", i))
                .h(px(50.))
                .flex_none()
                .rounded_md()
                .gap_2()
                .px_3()
                .cursor_pointer()
                .when(active, |d| d.bg(rgb(0x39312b)).text_color(rgb(GOLD)))
                .when(!active, |d| d.hover(|d| d.bg(rgb(GLOW))))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(name.clone()))
                        .when(!summary.is_empty(), |d| {
                            d.child(sub().truncate().child(summary))
                        }),
                )
                .when(*name == deck.commander, |d| {
                    d.child(icon("crown", 16., GOLD))
                })
                .when(
                    *name != deck.commander && !deck.cards.contains_key(name),
                    |d| d.child(pill("Maybe")),
                )
                .child(icon(
                    "chevron-right",
                    16.,
                    if active { GOLD } else { MUTED },
                ))
                .on_click(cx.listener(move |s, _, w, cx| {
                    if let Some(Dialog::Notebook(form)) = &mut s.dialog {
                        form.selected = Some(key.clone());
                        w.focus(&form.tag.focus_handle(cx));
                    }
                    s.message = None;
                    cx.notify();
                }))
        });
        let list = col()
            .w(px(366.))
            .h_full()
            .gap_2()
            .flex_none()
            .child(
                row()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&form.filter)
                                .cleanable(true)
                                .prefix(icon("search", 16., MUTED)),
                        ),
                    )
                    .child(pill(cards.len().to_string())),
            )
            .child(
                col()
                    .id("tag-cards")
                    .track_scroll(&form.card_scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            );
        let body = row().items_start().flex_1().min_h_0().gap_5().child(list);
        let Some(name) = selected else {
            return body.child(sub().flex_1().pt_2().child(if query.is_empty() {
                "Add cards to the deck or maybeboard to start tagging."
            } else {
                "No matching cards. Clear the search to see all cards."
            }));
        };
        let assigned = tags_for(deck, name);
        let mut counts = BTreeMap::new();
        for key in card_names(deck) {
            for tag in tags_for(deck, key) {
                *counts.entry(tag).or_insert(0) += 1;
            }
        }
        let help = if counts.is_empty() {
            "Create your first tag here. You can reuse it on other cards."
        } else {
            "Click a tag to add or remove it. Select Show to filter by tag."
        };
        let mut tags: Vec<_> = counts.into_iter().collect();
        tags.sort_by_key(|(tag, _)| (!assigned.contains(tag), tag.to_lowercase()));
        let choices = tags.into_iter().enumerate().map(|(i, (tag, count))| {
            let active = assigned.contains(tag);
            let color = if active { GOLD } else { MUTED };
            let card = name.clone();
            let value = tag.clone();
            let exact = format!("#{tag}");
            row()
                .h(px(38.))
                .flex_none()
                .gap_2()
                .child(
                    row()
                        .id(("toggle-tag", i))
                        .h(px(34.))
                        .flex_1()
                        .min_w_0()
                        .px_2()
                        .gap_2()
                        .rounded_md()
                        .cursor_pointer()
                        .when(active, |d| d.bg(rgb(0x39312b)).text_color(rgb(GOLD)))
                        .hover(|d| d.bg(rgb(GLOW)))
                        .child(icon(if active { "check" } else { "plus" }, 16., color))
                        .child(div().flex_1().truncate().child(tag.clone()))
                        .when(active, |d| d.child(icon("close", 14., MUTED)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.edit(|deck, _| {
                                if active {
                                    remove_tag(deck, &card, &value);
                                    Ok(())
                                } else {
                                    add_tag(deck, &card, &value)
                                }
                            });
                            cx.notify();
                        })),
                )
                .child(
                    tab(("show-tag", i), "Show", query.as_str() == exact)
                        .gap_2()
                        .child(count.to_string())
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if let Some(Dialog::Notebook(form)) = &s.dialog {
                                form.filter.update(cx, |input, cx| {
                                    let clear = input.value().as_str() == exact;
                                    input.set_value(
                                        if clear { String::new() } else { exact.clone() },
                                        w,
                                        cx,
                                    );
                                });
                            }
                        })),
                )
        });
        let inspect = name.clone();
        body.child(
            col()
                .flex_1()
                .min_w_0()
                .h_full()
                .gap_2()
                .child(
                    row()
                        .gap_2()
                        .child(serif(20.).flex_1().min_w_0().truncate().child(name.clone()))
                        .when(self.catalog.get(name).is_some(), |d| {
                            d.child(tab("inspect-tag-card", "Inspect", false).on_click(
                                cx.listener(move |s, _, w, cx| s.inspect(inspect.clone(), w, cx)),
                            ))
                        }),
                )
                .child(
                    row()
                        .gap_2()
                        .child(div().flex_1().min_w_0().child(Input::new(&form.tag)))
                        .child(
                            button("add-tag", "Add tag", "plus", true)
                                .on_click(cx.listener(|s, _, w, cx| s.submit_tag(w, cx))),
                        ),
                )
                .child(sub().child(help))
                .child(divider())
                .child(
                    col()
                        .id("tag-choices")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(choices),
                ),
        )
    }

    fn maybeboard_view(&self, form: &Notebook, deck: &Deck, cx: &mut Context<Self>) -> Div {
        let searching = form.matches.is_some();
        let names = form
            .matches
            .clone()
            .unwrap_or_else(|| Rc::new(deck.considering.clone()));
        let i = form.index;
        let search =
            row()
                .gap_3()
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&form.search)
                            .prefix(icon("search", 16., MUTED))
                            .cleanable(true),
                    ),
                )
                .when(searching, |d| {
                    d.child(sub().child(format!("Results · {}", names.len())))
                        .child(tab("show-board", "Back to maybeboard", false).on_click(
                            cx.listener(|s, _, w, cx| {
                                if let Some(Dialog::Notebook(form)) = &s.dialog {
                                    form.search
                                        .update(cx, |input, cx| input.set_value("", w, cx));
                                }
                            }),
                        ))
                });
        let content = col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(search)
            .child(sub().child(
                "Candidates count toward deck size and budget only after you add or swap them in.",
            ));
        if names.is_empty() {
            return content.child(
                col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(icon("cards", 32., GOLD))
                    .child(serif(21.).child(if searching {
                        "No matching cards"
                    } else {
                        "No candidates yet"
                    }))
                    .child(sub().child(if searching {
                        "Try a different card name or rules text."
                    } else {
                        "Search above or choose + Maybeboard when inspecting a card in the editor."
                    })),
            );
        }
        content.child(
            uniform_list(
                "notebook-results",
                names.len(),
                cx.processor(move |s, range: std::ops::Range<usize>, _, cx| -> Vec<Div> {
                    range
                        .map(|index| {
                            s.candidate_row(&s.decks[i], index, &names[index], searching, cx)
                        })
                        .collect()
                }),
            )
            .track_scroll(form.results.clone())
            .flex_1()
            .min_h_0()
            .w_full(),
        )
    }

    fn candidate_row(
        &self,
        deck: &Deck,
        index: usize,
        name: &str,
        searching: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let card = self.catalog.get(name);
        let inspect = name.to_owned();
        let in_deck = deck.commander == name || deck.cards.contains_key(name);
        let saved = !searching || deck.considering.contains(&inspect);
        let tags = tags_for(deck, name);
        let detail = match card {
            None => "Unavailable in this catalog".to_owned(),
            Some(c) if tags.is_empty() => c.type_line.clone(),
            Some(_) => tags.join("  ·  "),
        };
        let mut line = row()
            .w_full()
            .h(px(68.))
            .gap_2()
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .id(("candidate", index))
                    .h_full()
                    .gap_3()
                    .px_2()
                    .flex_1()
                    .min_w_0()
                    .rounded_md()
                    .when_some(card, |d, c| {
                        d.cursor_pointer()
                            .hover(|d| d.bg(rgb(GLOW)))
                            .child(self.scan(c, false, false, 38., cx))
                            .on_click(
                                cx.listener(move |s, _, w, cx| s.inspect(inspect.clone(), w, cx)),
                            )
                    })
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name.to_owned()),
                            )
                            .child(sub().truncate().child(detail)),
                    )
                    .when_some(card, |d, c| {
                        d.child(
                            sub()
                                .flex_none()
                                .text_color(rgb(GOLD))
                                .child(cards::quote(c, deck.currency)),
                        )
                    }),
            );
        if in_deck {
            line = line.child(sub().child("In deck"));
            if !saved {
                return line;
            }
        }
        let candidate = name.to_owned();
        line = line.child(
            tab(
                ("save-candidate", index),
                if saved { "Remove" } else { "+ Maybeboard" },
                !saved,
            )
            .when(saved, |d| d.text_color(rgb(RED)))
            .on_click(cx.listener(move |s, _, _, cx| {
                s.edit(|deck, _| {
                    if saved {
                        deck.considering.retain(|n| n != &candidate);
                    } else if !deck.considering.contains(&candidate) {
                        deck.considering.push(candidate.clone());
                    }
                    Ok(())
                });
                cx.notify();
            })),
        );
        if !saved || card.is_none() || in_deck {
            return line;
        }
        let swap = name.to_owned();
        let add = name.to_owned();
        let full = deck.count() >= 100;
        line.when(!deck.cards.is_empty(), |d| {
            d.child(
                button(("swap-candidate", index), "Swap in", "replace", full).on_click(
                    cx.listener(move |s, _, w, cx| {
                        s.return_to = s.dialog.take();
                        s.swap_dialog(swap.clone(), w, cx);
                    }),
                ),
            )
        })
        .when(!full, |d| {
            d.child(
                button(("add-candidate", index), "Add to deck", "plus", true).on_click(
                    cx.listener(move |s, _, _, cx| {
                        s.add(&add);
                        cx.notify();
                    }),
                ),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Catalog, Deck, add_tag, matching_cards, pricing, remove_tag, tags_for};

    #[test]
    fn tags_are_reusable_and_exact_filters_span_all_three_zones() {
        let mut deck = Deck {
            commander: "Teysa Karlov".into(),
            cards: [("Sol Ring".into(), 1), ("Swamp".into(), 20)].into(),
            considering: vec!["Arcane Signet".into()],
            ..Deck::default()
        };
        assert!(add_tag(&mut deck, "Swamp", " # ").is_err());
        add_tag(&mut deck, "Sol Ring", " #Ramp ").unwrap();
        assert!(add_tag(&mut deck, "Sol Ring", "ramp").is_err());
        add_tag(&mut deck, "Arcane Signet", "RAMP").unwrap();
        add_tag(&mut deck, "Teysa Karlov", "Build around").unwrap();
        add_tag(&mut deck, "Swamp", "Ramp target").unwrap();
        assert_eq!(tags_for(&deck, "Arcane Signet"), ["Ramp"]);
        assert_eq!(matching_cards(&deck, "ramp").len(), 3);
        assert_eq!(
            matching_cards(&deck, "#ramp"),
            ["Sol Ring", "Arcane Signet"]
        );
        assert_eq!(matching_cards(&deck, "#build around"), ["Teysa Karlov"]);
        remove_tag(&mut deck, "Sol Ring", "Ramp");
        assert!(!deck.tags.contains_key("Sol Ring"));
        assert_eq!(matching_cards(&deck, "#Ramp"), ["Arcane Signet"]);
    }

    #[test]
    fn maybeboard_is_separate_until_a_successful_swap() {
        let catalog = Catalog::load();
        let mut deck = Deck {
            commander: "Krenko, Mob Boss".into(),
            cards: [("Mountain".into(), 99)].into(),
            notes: "Make tokens.\nKeep a backup plan.".into(),
            ..Deck::default()
        };
        let total = pricing::estimate(&deck, &catalog);
        deck.considering = vec!["Sol Ring".into(), "Island".into()];
        add_tag(&mut deck, "Sol Ring", "Fast mana").unwrap();
        let json = serde_json::to_string(&deck).unwrap();
        let mut restored: Deck = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.notes, deck.notes);
        assert_eq!(restored.count(), 100);
        assert_eq!(pricing::estimate(&restored, &catalog), total);
        let ring = catalog.get("Sol Ring").unwrap();
        assert!(restored.add(ring, &catalog).is_err());
        assert!(
            restored
                .swap("Mountain", catalog.get("Island").unwrap(), &catalog)
                .is_err()
        );
        assert_eq!(restored.considering, deck.considering);
        restored.swap("Mountain", ring, &catalog).unwrap();
        assert_eq!(restored.count(), 100);
        assert_eq!(restored.cards["Mountain"], 98);
        assert_eq!(restored.considering, ["Island"]);
        assert_eq!(tags_for(&restored, "Sol Ring"), ["Fast mana"]);
    }
}
