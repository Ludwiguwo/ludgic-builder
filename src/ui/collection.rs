//! Browse owned cards or count the exact copies still needed for a deck.
use super::*;
use crate::collection::Import;
use std::sync::Arc;

pub(super) struct ImportPreview {
    draft: Arc<Import>,
    add: bool,
    deck: Option<usize>,
}

impl Builder {
    pub(super) fn open_inventory(
        &mut self,
        deck: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.message = None;
        self.inventory_missing_only = false;
        self.return_to = None;
        self.dialog = Some(Dialog::Inventory(deck));
        self.inventory_query.update(cx, |input, cx| {
            input.set_value("", w, cx);
            input.focus(w, cx);
        });
        cx.notify();
    }

    fn preview_inventory(&mut self, deck: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        if text.trim().is_empty() {
            self.message =
                Some("Copy a list such as 4 Forest, or CSV with Name and Quantity columns.".into());
            cx.notify();
            return;
        }
        let draft = Import::parse(&text, &self.catalog);
        self.message = None;
        self.dialog = Some(Dialog::InventoryImport(Box::new(ImportPreview {
            draft: Arc::new(draft),
            add: true,
            deck,
        })));
        w.focus(&self.focus);
        cx.notify();
    }

    pub(super) fn inventory_view(
        &self,
        deck: Option<usize>,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let query = self.inventory_query.read(cx).value();
        let query = query.trim();
        let owned = self.inventory.cards();
        let selected = deck.and_then(|i| self.decks.get(i));
        let shopping = selected.is_some();
        let missing_only = shopping && self.inventory_missing_only;
        let currency = selected.map_or(self.market, |d| d.currency);
        let mut results: Vec<(String, u32)>;
        let mut summary = row().gap_3();
        let mut header = row().gap_2();
        let hint;
        if let Some(selected) = selected {
            let missing = self.inventory.missing(selected);
            let name_query = query.to_lowercase();
            results = self
                .inventory
                .required(selected)
                .into_iter()
                .filter(|(name, qty)| !missing_only || *qty > self.inventory.count(name))
                .filter(|(name, _)| query.is_empty() || name.to_lowercase().contains(&name_query))
                .collect();
            let missing_count = missing.count();
            let total = selected.count();
            header = header
                .child(serif(27.).child("Shopping list"))
                .child(
                    sub()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(selected.name.clone()),
                )
                .child(
                    button("all-owned", "My collection", "cards", false)
                        .on_click(cx.listener(|s, _, w, cx| s.open_inventory(None, w, cx))),
                );
            if missing_count > 0 {
                header = header.child(
                    button("copy-needed", "Copy missing", "copy", true).on_click(cx.listener(
                        move |s, _, _, cx| {
                            if let Some(d) = deck.and_then(|i| s.decks.get(i)) {
                                let text = s.inventory.shopping_list(d);
                                cx.write_to_clipboard(ClipboardItem::new_string(text));
                                s.message = Some(
                                    "Copied the missing quantities for the whole deck.".into(),
                                );
                                cx.notify();
                            }
                        },
                    )),
                );
            }
            summary = summary
                .child(div().text_color(rgb(GREEN)).child(format!(
                    "Owned   {} / {total}",
                    total.saturating_sub(missing_count)
                )))
                .child(div().child(format!("Missing   {missing_count}")))
                .child(space())
                .child(sub().child(format!("{} estimate to buy", currency.source())))
                .child(
                    div()
                        .text_color(rgb(GOLD))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(cards::total_label(&missing, &self.catalog)),
                );
            hint = "Includes your commander and every land. Estimates exclude delivery and taxes.";
        } else {
            header = header
                .child(serif(27.).child("My collection"))
                .child(space());
            if let Page::Edit(i) = self.page {
                header = header
                    .child(button("show-needed", "Shopping list", "", false).on_click(
                        cx.listener(move |s, _, w, cx| s.open_inventory(Some(i), w, cx)),
                    ));
            }
            if !owned.is_empty() {
                header = header.child(
                    button("copy-inventory", "Copy CSV", "copy", false).on_click(cx.listener(
                        |s, _, _, cx| {
                            s.message = Some(match s.inventory.export() {
                                Ok(text) => {
                                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                                    "Copied the whole collection as CSV.".into()
                                }
                                Err(e) => format!("Could not export the collection. {e}"),
                            });
                            cx.notify();
                        },
                    )),
                );
            }
            header = header.child(
                button("inventory-import", "Import from clipboard", "plus", true)
                    .on_click(cx.listener(move |s, _, w, cx| s.preview_inventory(deck, w, cx))),
            );
            let copies: u64 = owned.values().map(|n| u64::from(*n)).sum();
            let estimate = self.inventory.estimate(&self.catalog, currency);
            let mut value = currency.format(estimate.known_cents);
            if estimate.missing > 0 {
                value.push_str(&format!(" + {} unpriced", estimate.missing));
            }
            summary = summary
                .child(div().child(format!(
                    "{copies} copies   ·   {} unique cards",
                    owned.len()
                )))
                .child(space())
                .child(sub().child(format!("{} collection estimate", currency.source())))
                .child(
                    div()
                        .text_color(rgb(GOLD))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value),
                );
            if query.is_empty() {
                results = owned.keys().map(|name| (name.clone(), 0)).collect();
                hint = "Search the catalog to add cards. Hold Shift when using + or − to adjust ten at once.";
            } else {
                results = self
                    .catalog
                    .search(query, false)
                    .take(121)
                    .map(|c| (c.name.clone(), 0))
                    .collect();
                hint = if results.len() > 120 {
                    results.truncate(120);
                    "First 120 catalog matches. Refine the name, type or rules text to narrow your search."
                } else {
                    "Catalog matches include cards you do not own. Use + or − to update your collection."
                };
            }
        }
        let column_titles = row()
            .h(px(24.))
            .gap_3()
            .px_2()
            .child(
                label()
                    .flex_1()
                    .child(if shopping { "DECK CARD" } else { "CARD" }),
            )
            .child(label().w(px(90.)).text_right().child("EACH"))
            .child(label().w(px(145.)).text_center().child("OWNED"))
            .when(shopping, |d| {
                d.child(label().w(px(58.)).text_center().child("DECK"))
                    .child(label().w(px(58.)).text_center().child("NEED"))
            })
            .child(label().w(px(98.)).text_right().child(if shopping {
                "TO BUY"
            } else {
                "VALUE"
            }));
        let empty = results.is_empty();
        let list = uniform_list(
            SharedString::from(format!("inventory-rows-{deck:?}-{missing_only}-{query}")),
            results.len(),
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| -> Vec<Div> {
                range
                    .map(|index| {
                        let (name, required) = &results[index];
                        let count = s.inventory.count(name);
                        let missing = required.saturating_sub(count);
                        let card = s.catalog.get(name);
                        let price = card.and_then(|c| currency.price(c));
                        let quantity = if shopping { missing } else { count };
                        let unit =
                            price.map_or("Unpriced".into(), |p| currency.format(u64::from(p)));
                        let value = if quantity == 0 {
                            "—".into()
                        } else {
                            price.map_or("Unpriced".into(), |p| {
                                currency.format(u64::from(p) * u64::from(quantity))
                            })
                        };
                        let inspect = name.clone();
                        let controls = row()
                            .w(px(145.))
                            .justify_center()
                            .gap_1()
                            .child(
                                tool(("minus-owned", index), "minus")
                                    .when(count == 0, |d| d.opacity(0.35))
                                    .on_click(cx.listener({
                                        let name = name.clone();
                                        move |s, event: &ClickEvent, _, cx| {
                                            let delta =
                                                if event.modifiers().shift { 10 } else { 1 };
                                            if count > 0 {
                                                s.message = s
                                                    .inventory
                                                    .change(&name, -(count.min(delta) as i32))
                                                    .err();
                                                s.reset_results();
                                                cx.notify();
                                            }
                                        }
                                    })),
                            )
                            .child(div().w(px(77.)).text_center().child(count.to_string()))
                            .child(tool(("plus-owned", index), "plus").on_click(cx.listener({
                                let name = name.clone();
                                move |s, event: &ClickEvent, _, cx| {
                                    s.message = s
                                        .inventory
                                        .change(&name, if event.modifiers().shift { 10 } else { 1 })
                                        .err();
                                    s.reset_results();
                                    cx.notify();
                                }
                            })));
                        row()
                            .w_full()
                            .h(px(56.))
                            .gap_3()
                            .px_2()
                            .border_b_1()
                            .border_color(rgb(LINE))
                            .child(
                                row()
                                    .id(("inspect-owned", index))
                                    .gap_2()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .when_some(card, |d, c| {
                                        d.child(s.scan(c, false, false, 32., cx))
                                            .cursor_pointer()
                                            .hover(|d| d.bg(rgb(GLOW)))
                                            .on_click(cx.listener(move |s, _, w, cx| {
                                                s.inspect(inspect.clone(), w, cx)
                                            }))
                                    })
                                    .child(div().min_w_0().flex_1().truncate().child(name.clone())),
                            )
                            .child(sub().w(px(90.)).text_right().child(unit))
                            .child(controls)
                            .when(shopping, |d| {
                                d.child(sub().w(px(58.)).text_center().child(required.to_string()))
                                    .child(
                                        div()
                                            .w(px(58.))
                                            .text_center()
                                            .text_color(rgb(if missing > 0 { GOLD } else { GREEN }))
                                            .child(if missing > 0 {
                                                missing.to_string()
                                            } else {
                                                "Ready".into()
                                            }),
                                    )
                            })
                            .child(
                                div()
                                    .w(px(98.))
                                    .truncate()
                                    .text_right()
                                    .text_color(rgb(if quantity > 0 { GOLD } else { MUTED }))
                                    .child(value),
                            )
                    })
                    .collect()
            }),
        )
        .w_full()
        .flex_1()
        .min_h_0();

        let (empty_title, empty_hint) = if !query.is_empty() {
            (
                "No matching cards",
                "Try a shorter card name or clear the search.",
            )
        } else if selected.is_some_and(|deck| deck.count() == 0) {
            (
                "Your deck is empty",
                "Add cards in the editor to see what you need.",
            )
        } else if missing_only {
            (
                "You own every card",
                "Your collection covers all the copies in this deck.",
            )
        } else {
            (
                "Start your collection",
                "Search to add a card, or import text and CSV lists from apps like ManaBox and Moxfield.",
            )
        };
        let search = Input::new(&self.inventory_query).cleanable(true);
        let controls = if shopping {
            col().gap_2().child(summary).child(
                row().gap_2().child(div().flex_1().child(search)).children(
                    [(false, "All cards"), (true, "To buy")].map(|(filter, text)| {
                        tab(text, text, missing_only == filter).on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.inventory_missing_only = filter;
                                s.message = None;
                                cx.notify();
                            },
                        ))
                    }),
                ),
            )
        } else {
            col().gap_2().child(summary).child(
                row()
                    .gap_4()
                    .child(div().flex_1().child(search))
                    .child(self.market_toggle(false, cx)),
            )
        };
        let view = col()
            .id("inventory-dialog")
            .h(height.min(px(660.)))
            .gap_3()
            .child(header)
            .when_some(self.inventory.warning(), |d, error| {
                d.child(sub().text_color(rgb(RED)).child(error.to_owned()))
            })
            .child(controls)
            .child(divider())
            .when(!empty, |d| d.child(column_titles).child(list))
            .when(empty, |d| {
                d.child(
                    col()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(icon("cards", 42., GOLD))
                        .child(serif(22.).child(empty_title))
                        .child(sub().child(empty_hint)),
                )
            })
            .child(sub().child(hint));
        col().child(view)
    }

    pub(super) fn inventory_import_view(
        &self,
        preview: &ImportPreview,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let add = preview.add;
        let deck = preview.deck;
        let draft = &preview.draft;
        let qty: u64 = draft.cards.values().map(|&v| u64::from(v)).sum();
        let skipped = draft.skipped.len();
        let entries: Vec<_> = draft
            .cards
            .iter()
            .map(|(name, n)| (name.clone(), *n))
            .collect();
        let rows = draft.skipped.len() + entries.len();
        let draft = draft.clone();
        let header = row()
            .gap_2()
            .child(serif(26.).child("Review collection import"))
            .child(space())
            .children(
                [(true, "Add copies"), (false, "Set counts")].map(|(mode, title)| {
                    tab(title, title, add == mode).on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(Dialog::InventoryImport(preview)) = &mut s.dialog {
                            preview.add = mode;
                            s.message = None;
                            cx.notify();
                        }
                    }))
                }),
            );
        let summary = if add {
            "Add these copies to your existing quantities. Printings with the same card name count together."
        } else {
            "Replace quantities for these names only. Cards missing from the import stay unchanged."
        };
        let report = row()
            .gap_3()
            .child(label().child(format!(
                "{qty} COPIES   ·   {} UNIQUE CARDS",
                draft.cards.len()
            )))
            .child(sub().child(format!("{} repeated rows combined", draft.merged)))
            .child(space())
            .child(
                sub()
                    .text_color(rgb(if skipped > 0 { RED } else { MUTED }))
                    .child(format!("{skipped} skipped rows")),
            );
        let list = uniform_list(
            "inventory-preview",
            rows,
            cx.processor({
                let draft = draft.clone();
                move |s, range: std::ops::Range<usize>, _, _| -> Vec<Div> {
                    range
                        .map(|i| {
                            let line = row()
                                .h(px(38.))
                                .w_full()
                                .border_b_1()
                                .border_color(rgb(LINE))
                                .gap_2();
                            if i < skipped {
                                return line.child(
                                    sub()
                                        .text_color(rgb(RED))
                                        .truncate()
                                        .child(draft.skipped[i].clone()),
                                );
                            }
                            let (name, n) = &entries[i - skipped];
                            let current = s.inventory.count(name);
                            let total = if add {
                                current.checked_add(*n)
                            } else {
                                Some(*n)
                            };
                            line.child(div().flex_1().min_w_0().truncate().child(name.clone()))
                                .child(
                                    sub()
                                        .w(px(134.))
                                        .text_right()
                                        .child(format!("{n} imported")),
                                )
                                .child(
                                    sub()
                                        .w(px(106.))
                                        .text_right()
                                        .child(format!("{current} owned")),
                                )
                                .child(icon("arrow-right", 14., MUTED))
                                .child(div().w(px(122.)).text_right().text_color(rgb(GOLD)).child(
                                    total.map_or("Too many".into(), |qty| format!("{qty} total")),
                                ))
                        })
                        .collect()
                }
            }),
        )
        .w_full()
        .flex_1()
        .min_h_0();
        let apply = draft
            .cards
            .iter()
            .all(|(name, &n)| !add || self.inventory.count(name).checked_add(n).is_some());
        col()
            .h(height.min(px(615.)))
            .gap_3()
            .child(header)
            .child(sub().child(summary))
            .child(report)
            .child(divider())
            .when(rows > 0, |d| d.child(list))
            .when(rows == 0, |d| {
                d.child(
                    sub().flex_1().child(
                        "No card rows found. Paste text or CSV with card names and quantities.",
                    ),
                )
            })
            .child(
                row()
                    .gap_3()
                    .justify_end()
                    .child(
                        button("back-to-inventory", "Cancel", "", false).on_click(
                            cx.listener(move |s, _, w, cx| s.open_inventory(deck, w, cx)),
                        ),
                    )
                    .when(!draft.cards.is_empty() && apply, |d| {
                        d.child(
                            button(
                                "apply-import",
                                if skipped == 0 {
                                    "Import collection"
                                } else {
                                    "Import matched cards"
                                },
                                "plus",
                                true,
                            )
                            .on_click(cx.listener(
                                move |s, _, w, cx| {
                                    match s.inventory.apply(&draft, add) {
                                        Ok(()) => {
                                            s.reset_results();
                                            s.open_inventory(deck, w, cx);
                                            s.message = Some(format!(
                                                "Saved quantities for {} cards.",
                                                draft.cards.len()
                                            ));
                                        }
                                        Err(e) => s.message = Some(e),
                                    }
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
    }
}
