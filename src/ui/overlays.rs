use super::*;

impl Builder {
    fn preview(&self, i: usize, height: Pixels, cx: &mut Context<Self>) -> Div {
        let r = &RECIPES[i];
        let deck = r.deck();
        let stats = deck.stats(&self.catalog);
        let card = self.catalog.get(r.commander).unwrap();
        let list = col()
            .id("recipe-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(deck.cards.iter().map(|(name, n)| {
                row()
                    .gap_3()
                    .flex_none()
                    .h(px(32.))
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .child(sub().w(px(25.)).child(format!("{n}×")))
                    .child(div().truncate().child(name.clone()))
                    .child(space())
                    .child(cost(self.catalog.get(name).unwrap()))
            }));
        col()
            .h(height.min(px(636.)))
            .gap_3()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w_full()
                    .h(px(128.))
                    .rounded_md()
                    .overflow_hidden()
                    .child(picture(cover(i)).rounded_md()),
            )
            .child(
                row()
                    .gap_3()
                    .child(serif(25.).child(r.title))
                    .child(space())
                    .child(mana(&card.colors, 21.)),
            )
            .child(
                div()
                    .text_color(rgb(GOLD))
                    .child(format!("{}   ·   {}", r.commander, r.archetype)),
            )
            .child(sub().child(r.description))
            .child(
                row()
                    .justify_between()
                    .child(label().child("DECK LIST"))
                    .child(sub().child(format!(
                        "100 cards   ·   {} lands   ·   {:.2} average mana",
                        stats.lands, stats.average
                    ))),
            )
            .child(list)
            .child(
                row()
                    .gap_3()
                    .justify_end()
                    .child(
                        button("copy", "Copy list", "copy", false).on_click(cx.listener(
                            move |s, _, w, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(library::export(
                                    &RECIPES[i].deck(),
                                )));
                                s.close(w, cx);
                                s.message = Some("Deck list copied to the clipboard.".into());
                            },
                        )),
                    )
                    .child(
                        button("build", "Build this deck", "plus", true).on_click(cx.listener(
                            move |s, _, w, cx| {
                                s.create(RECIPES[i].deck(), w, cx);
                            },
                        )),
                    ),
            )
    }

    fn swap_list(&self, incoming: &str, height: Pixels, cx: &mut Context<Self>) -> Div {
        let Page::Edit(i) = self.page else {
            return col();
        };
        let rows = self.decks[i]
            .cards
            .iter()
            .enumerate()
            .map(|(index, (name, count))| {
                let from = name.clone();
                let to = incoming.to_owned();
                row()
                    .id(("swap-out", index))
                    .h(px(40.))
                    .flex_none()
                    .gap_3()
                    .px_3()
                    .cursor_pointer()
                    .rounded_md()
                    .hover(|d| d.bg(rgb(GLOW)))
                    .child(sub().w(px(25.)).child(format!("{count}×")))
                    .child(div().truncate().flex_1().child(name.clone()))
                    .when_some(self.catalog.get(name), |d, card| d.child(cost(card)))
                    .child(icon("replace", 16., GOLD))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.edit(|deck, catalog| {
                            let card = catalog.get(&to).ok_or("Unknown card.")?;
                            deck.swap(&from, card, catalog)
                        });
                        if s.message.is_none() {
                            s.close(w, cx);
                            s.message = Some(format!("Replaced {from} with {to}."));
                        }
                        cx.notify();
                    }))
            });
        col()
            .h(height.min(px(565.)))
            .gap_3()
            .child(serif(25.).child(format!("Swap in {incoming}")))
            .child(sub().child("Choose one card to remove from the main deck."))
            .child(divider())
            .child(
                col()
                    .id("swap-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            )
    }

    fn detail(&self, name: &str, height: Pixels, cx: &mut Context<Self>) -> Div {
        let card = self.catalog.get(name).unwrap();
        let name = card.name.clone();
        let action =
            match self.page {
                Page::Edit(_) if self.pane == Pane::Commander && card.commander => Some(
                    button("choose", "Set commander", "crown", true)
                        .on_click(cx.listener(move |s, _, w, cx| s.choose(name.clone(), w, cx))),
                ),
                Page::Edit(i)
                    if self.decks[i].count() == 100
                        && self.decks[i].commander != name
                        && !self.decks[i].cards.contains_key(&name) =>
                {
                    Some(button("swap-in", "Swap in", "replace", true).on_click(
                        cx.listener(move |s, _, w, cx| s.swap_dialog(name.clone(), w, cx)),
                    ))
                }
                Page::Edit(i) if self.decks[i].commander != name => Some(
                    button("add", "Add to deck", "plus", true).on_click(cx.listener(
                        move |s, _, w, cx| {
                            s.add(&name);
                            if s.message.is_none() {
                                s.close(w, cx);
                            }
                            cx.notify();
                        },
                    )),
                ),
                Page::Library if card.commander => Some(
                    button("lead", "Build around this card", "crown", true).on_click(cx.listener(
                        move |s, _, w, cx| s.name_dialog(Some(name.clone()), false, w, cx),
                    )),
                ),
                _ => None,
            };
        let mut content = row().items_start().gap_5().h(height.min(px(420.)));
        if let Some(image) = &self.card_image {
            content = content.child(
                img(image.clone())
                    .flex_none()
                    .w(px(286.))
                    .h_full()
                    .object_fit(ObjectFit::Contain),
            );
        }
        let id = card.image_id.clone();
        content.child(
            col()
                .h_full()
                .flex_1()
                .min_w_0()
                .gap_3()
                .child(serif(24.).child(card.name.clone()))
                .child(
                    row()
                        .justify_between()
                        .child(cost(card))
                        .when(!card.characteristics.is_empty(), |d| {
                            d.child(pill(card.characteristics.clone()))
                        }),
                )
                .child(div().text_color(rgb(GOLD)).child(card.type_line.clone()))
                .child(divider())
                .child(
                    div()
                        .id("oracle")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .line_height(px(22.))
                        .child(card.text.clone()),
                )
                .child(row().gap_2().child(sub().child("Color identity")).child(
                    if card.colors.is_empty() {
                        sub().child("Colorless")
                    } else {
                        mana(&card.colors, 17.)
                    },
                ))
                .when(self.loading, |d| {
                    d.child(sub().child("Loading card image…"))
                })
                .child(
                    row()
                        .gap_2()
                        .when(!id.is_empty(), |d| {
                            d.child(button("link", "Scryfall", "external-link", false).on_click(
                                move |_, _, cx| {
                                    cx.open_url(&format!("https://scryfall.com/card/{id}"))
                                },
                            ))
                        })
                        .child(space())
                        .children(action),
                ),
        )
    }

    pub(super) fn overlay(&self, dialog: &Dialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let height = window.viewport_size().height - px(150.);
        let width = match dialog {
            Dialog::Preview(_) | Dialog::Swap(_) => 600.,
            Dialog::Card(_) => 790.,
            _ => 482.,
        };
        let body = match dialog {
            Dialog::Name { rename, commander } => {
                let action = if *rename { "Save name" } else { "Create deck" };
                col()
                    .gap_4()
                    .child(serif(27.).child(if *rename { "Rename deck" } else { "New deck" }))
                    .when_some(commander.as_ref(), |d, name| {
                        d.child(sub().child(format!("Commander   ·   {name}")))
                    })
                    .child(Input::new(&self.title))
                    .child(
                        row()
                            .justify_end()
                            .child(button("confirm", action, "", true).on_click(cx.listener(
                                |s, _, w, cx| {
                                    s.confirm_name(w, cx);
                                    cx.notify();
                                },
                            ))),
                    )
            }
            Dialog::Remove(index) => {
                let i = *index;
                let prompt = format!(
                    "“{}” will be removed from this device. This cannot be undone.",
                    self.decks[i].name
                );
                let cancel = button("cancel", "Cancel", "", false)
                    .on_click(cx.listener(|s, _, w, cx| s.close(w, cx)));
                let delete = button("confirm-delete", "Delete deck", "", true)
                    .bg(rgb(RED))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.decks.remove(i);
                        s.save();
                        s.go(Page::Decks, w, cx);
                    }));
                col()
                    .gap_4()
                    .child(serif(26.).child("Delete deck?"))
                    .child(sub().child(prompt))
                    .child(row().gap_3().justify_end().child(cancel).child(delete))
            }
            Dialog::Preview(i) => self.preview(*i, height, cx),
            Dialog::Card(name) => self.detail(name, height, cx),
            Dialog::Swap(name) => self.swap_list(name, height, cx),
            Dialog::Import => {
                let instructions = "Copy a plain text deck list with one card per line. Put the commander below a Commander heading, or choose one after importing.";
                let example = "Commander\n1 The Ur-Dragon\n\nDeck\n1 Sol Ring\n8 Mountain";
                let paste = button("paste", "Import deck", "copy", true).on_click(cx.listener(
                    |s, _, w, cx| {
                        let text = cx
                            .read_from_clipboard()
                            .and_then(|item| item.text())
                            .unwrap_or_default();
                        match library::import(&text, &s.catalog) {
                            Ok(deck) => s.create(deck, w, cx),
                            Err(e) => {
                                s.message = Some(e.to_string());
                                cx.notify();
                            }
                        }
                    },
                ));
                col()
                    .gap_4()
                    .child(serif(26.).child("Import from clipboard"))
                    .child(sub().child(instructions))
                    .child(div().bg(rgb(BG)).rounded_md().p_3().child(example))
                    .child(row().justify_end().child(paste))
            }
            Dialog::About => {
                let data = "Version 0.1.0   ·   Commander catalog from Scryfall, December 17, 2026. Popularity rankings from EDHREC.";
                let notice = "Ludgic Builder is unofficial fan content under the Wizards Fan Content Policy. Wizards of the Coast does not endorse this project. Magic card text and imagery © Wizards of the Coast LLC.";
                let privacy = "Deck lists stay on this device. Opening a card requests its image from Scryfall.";
                col()
                    .gap_4()
                    .child(serif(26.).child("Ludgic Builder"))
                    .child(sub().child(data))
                    .child(sub().child(notice))
                    .child(sub().child(privacy))
            }
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x04050bd9))
            .flex()
            .items_center()
            .justify_center()
            .child(
                panel()
                    .w(px(width))
                    .relative()
                    .p_6()
                    .pt(px(38.))
                    .gap_4()
                    .shadow_lg()
                    .child(
                        tool("close-dialog", "close")
                            .absolute()
                            .top_1()
                            .right_2()
                            .on_click(cx.listener(|s, _, w, cx| s.close(w, cx))),
                    )
                    .child(body)
                    .when_some(self.message.clone(), |d, m| d.child(self.notice(m, cx))),
            )
    }
}
