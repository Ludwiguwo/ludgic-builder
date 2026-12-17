use super::*;

impl Builder {
    fn preview(&self, preview: &Preview, height: Pixels, cx: &mut Context<Self>) -> Div {
        let i = preview.index;
        let r = preview.shelf.recipe(i);
        let deck = &preview.deck;
        let stats = deck.stats(&self.catalog);
        let card = self.catalog.get(r.commander).unwrap();
        let lines: Vec<_> = deck
            .cards
            .iter()
            .map(|(name, n)| (name.clone(), *n))
            .collect();
        let currency = deck.currency;
        let list = uniform_list(
            "recipe-list",
            lines.len(),
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| -> Vec<Div> {
                range
                    .map(|idx| {
                        let (name, n) = &lines[idx];
                        let inspect = name.clone();
                        let card = s.catalog.get(name).unwrap();
                        div().w_full().h(px(32.)).child(
                            row()
                                .id(("preview-card", idx))
                                .cursor_pointer()
                                .hover(|d| d.bg(rgb(GLOW)))
                                .gap_3()
                                .flex_none()
                                .h(px(32.))
                                .border_b_1()
                                .border_color(rgb(LINE))
                                .child(sub().w(px(25.)).child(format!("{n}×")))
                                .child(div().min_w_0().flex_1().truncate().child(name.clone()))
                                .child(cost(card))
                                .child(
                                    sub()
                                        .w(px(74.))
                                        .text_right()
                                        .text_color(rgb(GOLD))
                                        .child(cards::quote(card, currency)),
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
        let mut guide = col()
            .id(("deck-guide", i))
            .w(px(314.))
            .flex_none()
            .h_full()
            .gap_3()
            .overflow_y_scroll()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w_full()
                    .h(px(if height < px(520.) { 128. } else { 194. }))
                    .rounded_md()
                    .overflow_hidden()
                    .child(self.artwork(r.commander, cx))
                    .child(
                        pill(format!("Art by {}", card.artist))
                            .absolute()
                            .left_2()
                            .bottom_2(),
                    ),
            )
            .child(
                row()
                    .justify_between()
                    .gap_2()
                    .child(serif(25.).child(r.title))
                    .child(mana(&card.colors, 19.)),
            )
            .child(
                row()
                    .id("preview-commander")
                    .cursor_pointer()
                    .gap_1()
                    .text_color(rgb(GOLD))
                    .hover(|d| d.text_color(rgb(TEXT)))
                    .child(div().flex_1().child(r.commander))
                    .child(icon("chevron-right", 16., GOLD))
                    .child(sub().child(cards::quote(card, deck.currency)))
                    .on_click(
                        cx.listener(move |s, _, w, cx| s.inspect(r.commander.to_owned(), w, cx)),
                    ),
            )
            .child(divider())
            .child(label().child(r.archetype.to_uppercase()))
            .child(div().flex_none().line_height(px(21.)).child(r.description));
        guide = match preview.shelf {
            Shelf::Recommended => guide,
            Shelf::Starters => {
                let starter = &crate::starters::STARTERS[i];
                guide.child(label().child("YOUR OPENING HAND"))
                    .child(sub().flex_none().text_color(rgb(TEXT)).child(starter.opening))
                    .child(label().child("PLAYING THE DECK"))
                    .child(sub().flex_none().text_color(rgb(TEXT)).child(starter.tip))
                    .when(preview.adapted,|d|d.child(sub().flex_none().text_color(rgb(GOLD))
                        .child("Budget version · Cards changed to meet your limit. Review the list before buying.")))
            }
            Shelf::Meta => {
                let entry = &crate::meta::META[i];
                guide
                    .child(divider())
                    .child(
                        row()
                            .gap_3()
                            .child(pill(entry.place).text_color(rgb(GOLD)))
                            .child(sub().child(entry.date)),
                    )
                    .child(div().child(entry.event))
                    .child(sub().child(format!("Pilot   ·   {}", entry.pilot)))
                    .child(
                        button(
                            "tournament",
                            "Result on Drawstep Daily",
                            "external-link",
                            false,
                        )
                        .on_click(move |_, _, cx| cx.open_url(entry.url)),
                    )
            }
        };
        let copy = deck.clone();
        let save = deck.clone();
        col()
            .h(height.min(px(680.)))
            .gap_4()
            .child(
                row()
                    .items_start()
                    .min_h_0()
                    .flex_1()
                    .gap_6()
                    .child(guide)
                    .child(
                        col()
                            .h_full()
                            .flex_1()
                            .min_w_0()
                            .gap_3()
                            .child(
                                row()
                                    .justify_between()
                                    .child(label().child("DECK LIST"))
                                    .child(sub().child(format!(
                                        "100 cards   ·   {} lands   ·   {:.2} average mana",
                                        stats.lands, stats.average
                                    ))),
                            )
                            .child(divider())
                            .child(list),
                    ),
            )
            .child(divider())
            .child(
                row()
                    .gap_3()
                    .child(
                        col()
                            .gap_1()
                            .child(sub().child(format!(
                                "{} estimate   ·   100 cards",
                                deck.currency.source()
                            )))
                            .child(
                                row()
                                    .gap_1()
                                    .text_size(px(18.))
                                    .text_color(rgb(GOLD))
                                    .child(cards::total_label(deck, &self.catalog))
                                    .when_some(deck.budget_cents, |d, limit| {
                                        d.child(format!("  /  {}", deck.currency.format(limit)))
                                    }),
                            ),
                    )
                    .child(space())
                    .child(
                        button("copy", "Copy list", "copy", false).on_click(cx.listener(
                            move |s, _, w, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(library::export(
                                    &copy,
                                )));
                                s.close(w, cx);
                                s.message = Some("Deck list copied to the clipboard.".into());
                            },
                        )),
                    )
                    .child(
                        button("build", "Build this deck", "plus", true).on_click(cx.listener(
                            move |s, _, w, cx| {
                                s.create(save.clone(), w, cx);
                            },
                        )),
                    ),
            )
    }

    fn swap_list(&self, incoming: &str, height: Pixels, cx: &mut Context<Self>) -> Div {
        let Page::Edit(i) = self.page else {
            return col();
        };
        let deck = &self.decks[i];
        let card = self.catalog.get(incoming).unwrap();
        let suggested = self
            .picks
            .iter()
            .find(|p| p.name == incoming)
            .and_then(|p| p.replace.as_deref());
        let mut cuts: Vec<_> = deck
            .cards
            .iter()
            .filter(|(name, _)| name.as_str() != incoming)
            .collect();
        cuts.sort_by_key(|(name, _)| {
            (
                suggested != Some(name.as_str()),
                std::cmp::Reverse(self.catalog.get(name).and_then(|c| deck.currency.price(c))),
            )
        });
        let rows = cuts.into_iter().enumerate().map(|(index, (name, count))| {
            let from = name.clone();
            let to = incoming.to_owned();
            let after = pricing::estimate_swap(deck, &self.catalog, name, card);
            let tone = if deck.budget_cents.is_some_and(|b| after.known_cents > b) {
                RED
            } else if after.missing > 0 {
                GOLD
            } else {
                GREEN
            };
            let after_price = format!(
                "{}{}",
                deck.currency.format(after.known_cents),
                if after.missing > 0 { " + ?" } else { "" }
            );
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
                .when(suggested == Some(name.as_str()), |d| {
                    d.child(label().child("SUGGESTED"))
                })
                .when_some(self.catalog.get(name), |d, card| {
                    d.child(sub().child(cards::quote(card, deck.currency)))
                })
                .child(
                    div()
                        .w(px(112.))
                        .text_right()
                        .text_color(rgb(tone))
                        .child(after_price),
                )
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
            .child(sub().child(format!(
                "{} for one copy  ·  Current deck estimate {}",
                cards::quote(card, deck.currency),
                cards::total_label(deck, &self.catalog)
            )))
            .child(
                row()
                    .px_3()
                    .child(label().child("REMOVE ONE"))
                    .child(space())
                    .child(label().child("NEW DECK TOTAL")),
            )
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
        let action = match self.page {
            _ if self.return_to.is_some() => None,
            Page::Edit(_) if self.pane == Pane::Commander && card.commander => Some(
                button("choose", "Set commander", "crown", true)
                    .on_click(cx.listener(move |s, _, w, cx| s.choose(name.clone(), w, cx))),
            ),
            Page::Edit(i) if self.can_swap(&self.decks[i], card) => Some(
                button("swap-in", "Swap in", "replace", true)
                    .on_click(cx.listener(move |s, _, w, cx| s.swap_dialog(name.clone(), w, cx))),
            ),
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
                button("lead", "Build around this card", "crown", true).on_click(
                    cx.listener(move |s, _, w, cx| s.name_dialog(Some(name.clone()), false, w, cx)),
                ),
            ),
            _ => None,
        };
        let height = height.min(px(510.));
        let width = (f32::from(height) - 48.) / 1.396;
        let turn = self.motion.turn();
        let show_back = turn >= 0.5;
        let projected = (std::f32::consts::PI * turn).cos().abs().max(0.018);
        // Start fetching the new face immediately. Only switch the visible scan at the edge.
        if self.card_back != show_back {
            let _ = self.scan(card, true, self.card_back, width, cx);
        }
        let scan = col()
            .items_center()
            .gap_2()
            .flex_none()
            .child(
                row()
                    .w(px(width))
                    .h(px(width * 1.396))
                    .justify_center()
                    .child(self.projected_scan(card, true, show_back, width, projected, cx)),
            )
            .when(card.back_image_id.is_some(), |d| {
                d.child(
                    button(
                        "flip",
                        if self.card_back {
                            "Show front"
                        } else {
                            "Show back"
                        },
                        "replace",
                        false,
                    )
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.card_back = !s.card_back;
                        cx.notify();
                    })),
                )
            });
        let id = card.image_id.clone();
        let market = if matches!(self.return_to, Some(Dialog::Generate(_))) {
            self.draft_currency
        } else {
            self.currency()
        };
        let print = format!(
            "{}  ·  #{}",
            card.set_code.to_uppercase(),
            card.collector_number
        );
        let prices = row()
            .gap_2()
            .children([Currency::Eur, Currency::Usd].map(|currency| {
                let foil = match currency {
                    Currency::Eur => card.eur_foil,
                    Currency::Usd => card.usd_foil,
                };
                col()
                    .flex_1()
                    .gap_1()
                    .rounded_md()
                    .p_3()
                    .bg(rgb(PANEL))
                    .child(sub().child(format!(
                        "{}{}",
                        currency.source(),
                        if foil { " · Foil" } else { "" }
                    )))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(17.))
                            .when(currency == market, |d| d.text_color(rgb(GOLD)))
                            .child(cards::quote(card, currency)),
                    )
            }));
        let ownership = self.card_ownership(card, cx);
        let card = &card.display_face(show_back);
        let body = col()
            .id(if show_back {
                "card-back-description"
            } else {
                "card-description"
            })
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_3()
            .opacity(0.58 + 0.42 * projected)
            .child(serif(25.).child(card.name.clone()))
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
                    .flex_none()
                    .line_height(px(22.))
                    .child(cards::description(card)),
            )
            .when(!card.flavor.is_empty(), |d| {
                d.child(sub().flex_none().italic().child(card.flavor.clone()))
            })
            .child(
                row()
                    .gap_2()
                    .child(sub().child("Color identity"))
                    .child(if card.colors.is_empty() {
                        sub().child("Colorless")
                    } else {
                        mana(&card.colors, 17.)
                    })
                    .child(space())
                    .child(sub().child(print)),
            )
            .child(sub().child(format!("Art by {}", card.artist)));
        row().items_start().gap_5().h(height).child(scan).child(
            col().h_full().flex_1().min_w_0().gap_2().child(body)
                .child(ownership)
                .child(prices)
                .child(sub().child(format!("Scryfall  ·  {}  ·  Lowest nonfoil estimate, or foil when flagged. Images may show a different printing.",self.catalog.price_date())))
                .child(row().gap_2()
                    .child(button("link","Scryfall","external-link",false)
                        .on_click(move |_,_,cx|cx.open_url(&format!("https://scryfall.com/card/{id}"))))
                    .child(space()).children(action)))
    }

    pub(super) fn overlay(&self, dialog: &Dialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let height = window.viewport_size().height - px(150.);
        let width = match dialog {
            Dialog::Preview(_)
            | Dialog::Playtest(_)
            | Dialog::Inventory(_)
            | Dialog::InventoryImport(_)
            | Dialog::Notebook(_)
            | Dialog::Versions(_)
            | Dialog::Combos(_) => 828.,
            Dialog::Toolbox(_) | Dialog::SearchHelp => 740.,
            Dialog::Swap(_) => 600.,
            Dialog::Card(_) => 828.,
            Dialog::Budget(_) => 505.,
            Dialog::Generate(_) => 640.,
            Dialog::Fit { .. } => 760.,
            _ => 482.,
        };
        let body = match dialog {
            Dialog::Playtest(game) => self.playtest_view(game, height, cx),
            Dialog::Inventory(deck) => self.inventory_view(*deck, height, cx),
            Dialog::InventoryImport(draft) => self.inventory_import_view(draft, height, cx),
            Dialog::Versions(compare) => self.versions_view(compare, height, cx),
            Dialog::Notebook(form) => self.notebook_view(form, height, cx),
            Dialog::Combos(i) => self.combos_view(*i, height, cx),
            Dialog::Toolbox(i) => self.toolbox(*i, height, cx),
            Dialog::SearchHelp => self.query_help(height, cx),
            Dialog::Budget(i) => self.budget_dialog(*i, cx),
            Dialog::Generate(form) => self.generator_view(form, height, cx),
            Dialog::Fit { index, swaps, .. } => self.fit_view(*index, swaps.as_deref(), height, cx),
            Dialog::Name { rename, commander } => {
                let action = if *rename { "Save name" } else { "Create deck" };
                col()
                    .gap_4()
                    .child(serif(27.).child(if *rename { "Rename deck" } else { "New deck" }))
                    .when_some(commander.as_ref(), |d, name| {
                        d.child(sub().child(format!("Commander   ·   {name}")))
                    })
                    .child(Input::new(&self.title))
                    .when(!*rename, |d| {
                        d.child(
                            row()
                                .justify_between()
                                .child(sub().child("Total budget (optional)"))
                                .child(self.market_toggle(true, cx)),
                        )
                        .child(Input::new(&self.budget_input))
                        .child(sub().child(
                            "Includes your commander and every land. You can adjust it later.",
                        ))
                    })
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
            Dialog::Preview(preview) => self.preview(preview, height, cx),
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
                let data = format!(
                    "Version {}   ·   Scryfall card catalog from {}. Popularity rankings from EDHREC.",
                    env!("CARGO_PKG_VERSION"),
                    crate::catalog::SNAPSHOT_DATE
                );
                let notice = "Ludgic Builder is unofficial fan content under the Wizards Fan Content Policy. Wizards of the Coast does not endorse this project. Magic card text and imagery © Wizards of the Coast LLC.";
                let privacy = "Deck lists stay on this device. Card pictures load from Scryfall and are cached locally. Estimates exclude shipping.";
                col()
                    .gap_4()
                    .child(serif(26.).child("Ludgic Builder"))
                    .child(self.motion_options(cx))
                    .child(divider())
                    .child(sub().child(data))
                    .child(sub().child(notice))
                    .child(sub().child(privacy))
                    .child(sub().child("Scryfall prices are checked at launch and every six hours. Updated paper prices download automatically."))
                    .child(self.price_status(cx))
            }
        };
        let shade = self.motion.shade();
        let reveal = self.motion.panel().min(shade);
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x04050b00 | (217. * shade).round() as u32))
            .flex()
            .items_center()
            .justify_center()
            .child(
                panel()
                    .w(px(width))
                    .relative()
                    .top(px((1. - reveal) * 10.))
                    .opacity(0.18 + 0.82 * reveal)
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
