use super::*;

pub(super) fn description(card: &Card) -> String {
    if card.text == "No rules text." && !card.characteristics.is_empty() {
        format!(
            "{} has power and toughness {} and no printed abilities.",
            card.name, card.characteristics
        )
    } else {
        card.text.clone()
    }
}

pub(super) fn quote(card: &Card, currency: Currency) -> String {
    currency
        .price(card)
        .map_or_else(|| "Unpriced".into(), |n| currency.format(n.into()))
}

pub(super) fn total_label(deck: &Deck, catalog: &Catalog) -> String {
    let est = pricing::estimate(deck, catalog);
    let known = deck.currency.format(est.known_cents);
    if est.missing == 0 {
        known
    } else {
        format!("{known} + {} unpriced", est.missing)
    }
}

impl Builder {
    pub(super) fn currency(&self) -> Currency {
        match self.page {
            Page::Edit(i) => self.decks[i].currency,
            _ => self.market,
        }
    }

    pub(super) fn market_toggle(&self, draft: bool, cx: &mut Context<Self>) -> Div {
        let current = if draft {
            self.draft_currency
        } else {
            self.market
        };
        row()
            .gap_1()
            .children([Currency::Eur, Currency::Usd].map(|currency| {
                tab(
                    (
                        if draft { "draft-market" } else { "market" },
                        currency as usize,
                    ),
                    currency.code(),
                    current == currency,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    if draft {
                        s.draft_currency = currency;
                        s.message = None;
                    } else {
                        s.market = currency;
                        s.reset_results();
                        s.refresh_starters(cx);
                    }
                    cx.notify();
                }))
            }))
    }

    pub(super) fn scan(
        &self,
        card: &Card,
        large: bool,
        back: bool,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        self.projected_scan(card, large, back, width, 1., cx)
    }

    pub(super) fn projected_scan(
        &self,
        card: &Card,
        large: bool,
        back: bool,
        width: f32,
        projected: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let size = if large {
            PictureSize::Normal
        } else {
            PictureSize::Small
        };
        let id = if back {
            card.back_image_id.as_deref().unwrap_or(&card.image_id)
        } else {
            &card.image_id
        };
        let image = self.pictures.borrow_mut().get(id, back, size, cx);
        let height = width * 1.396;
        let radius = px(width * 0.055 * projected);
        let box_ = col()
            .relative()
            .flex_none()
            .w(px(width * projected))
            .h(px(height))
            .rounded(radius)
            .bg(rgb(BG))
            .items_center()
            .justify_center()
            .overflow_hidden();
        match image {
            Some(data) => box_.child(
                img(data)
                    .size_full()
                    .object_fit(if projected < 1. {
                        ObjectFit::Fill
                    } else {
                        ObjectFit::Contain
                    })
                    .opacity(0.56 + 0.44 * projected)
                    .rounded(radius),
            ),
            None => box_
                .gap_2()
                .child(icon("cards", width.min(30.) * 0.75, MUTED))
                .when(width * projected >= 100., |d| {
                    d.child(sub().text_center().px_2().child(card.name.clone()))
                })
                .when(large && width * projected > 200., |d| {
                    d.child(
                        sub()
                            .text_center()
                            .px_3()
                            .child("Card images need a connection on first view."),
                    )
                }),
        }
    }

    pub(super) fn gallery_item(
        &self,
        card: &Card,
        width: f32,
        high_res: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = card.name.clone();
        let card_width = (width - 22.).min(193.);
        let key = card.image_id.clone();
        let focus = self.motion.hover(&key);
        col()
            .id(SharedString::from(card.image_id.clone()))
            .items_center()
            .justify_center()
            .flex_1()
            .min_w_0()
            .rounded_lg()
            .py_2()
            .gap_2()
            .cursor_pointer()
            .hover(|d| d.bg(rgb(GLOW)))
            .on_hover(cx.listener(move |s, over, _, cx| {
                s.motion.highlight(&key, *over);
                cx.notify();
            }))
            .child(
                self.scan(card, high_res, false, card_width, cx)
                    .top(px(-3. * focus)),
            )
            .child(
                col()
                    .w(px(card_width))
                    .gap_1()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.clone()),
                    )
                    .child(
                        row()
                            .justify_between()
                            .gap_1()
                            .child(mana(&card.colors, 14.))
                            .child(sub().text_color(rgb(GOLD)).child(quote(card, self.market))),
                    ),
            )
            .on_click(cx.listener(move |s, _, w, cx| s.inspect(name.clone(), w, cx)))
    }

    pub(super) fn can_swap(&self, deck: &Deck, card: &Card) -> bool {
        if self
            .picks
            .iter()
            .any(|p| p.name == card.name && p.replace.is_some())
        {
            return true;
        }
        if deck.count() != 100 || deck.commander == card.name {
            return false;
        }
        if !deck.cards.contains_key(&card.name) {
            return true;
        }
        let Some(other) = deck.cards.keys().find(|name| **name != card.name) else {
            return false;
        };
        deck.clone().swap(other, card, &self.catalog).is_ok()
    }

    pub(super) fn result(
        &self,
        i: usize,
        card: &Card,
        pick: Option<&Suggestion>,
        cx: &mut Context<Self>,
    ) -> Div {
        let deck = match self.page {
            Page::Edit(i) => Some(&self.decks[i]),
            _ => None,
        };
        let choosing = deck.is_some() && self.pane == Pane::Commander;
        let name = card.name.clone();
        let inspect = name.clone();
        let currency = self.currency();
        let mut summary = col().flex_1().min_w_0().gap_1().child(
            row()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(GOLD))
                        .child(quote(card, currency)),
                ),
        );
        if let Some(pick) = pick {
            summary = summary.child(
                sub()
                    .truncate()
                    .text_color(rgb(GREEN))
                    .child(pick.reason.clone()),
            );
            if let Some(out) = &pick.replace {
                summary = summary.child(sub().truncate().child(format!("Replace {out}")));
            }
        } else {
            summary = summary.child(
                row()
                    .gap_3()
                    .child(sub().truncate().flex_1().child(card.type_line.clone()))
                    .when(deck.is_none(), |d| {
                        d.child(cost(card)).child(mana(&card.colors, 16.))
                    }),
            );
        }
        let snippet = description(card).replace('\n', "  ");
        summary = summary.child(
            sub()
                .overflow_hidden()
                .max_h(px(if deck.is_none() {
                    57.
                } else if pick.is_some_and(|p| p.replace.is_some()) {
                    19.
                } else {
                    38.
                }))
                .line_clamp(if deck.is_none() {
                    3
                } else if pick.and_then(|p| p.replace.as_ref()).is_some() {
                    1
                } else {
                    2
                })
                .child(snippet),
        );
        let mut line = row()
            .w_full()
            .h(px(if deck.is_none() { 142. } else { 112. }))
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
                    .child(self.scan(
                        card,
                        false,
                        false,
                        if deck.is_none() { 88. } else { 66. },
                        cx,
                    ))
                    .child(summary)
                    .when(deck.is_none(), |d| {
                        d.child(icon("chevron-right", 16., MUTED))
                    })
                    .on_click(cx.listener(move |s, _, w, cx| s.inspect(inspect.clone(), w, cx))),
            );
        if let Some(deck) = deck {
            if choosing {
                line = line.child(
                    tab(("lead", i), "Choose", true)
                        .on_click(cx.listener(move |s, _, w, cx| s.choose(name.clone(), w, cx))),
                );
            } else if self.can_swap(deck, card) {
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
}
