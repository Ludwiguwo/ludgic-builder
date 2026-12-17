use super::*;

fn estimated_cost(currency: Currency, estimate: pricing::Estimate) -> Div {
    let caption = if estimate.missing > 0 {
        "Known cost"
    } else {
        "Estimate"
    };
    row().gap_2().child(sub().child(caption)).child(
        div()
            .font_weight(FontWeight::SEMIBOLD)
            .child(currency.format(estimate.known_cents)),
    )
}

fn budget_progress(
    currency: Currency,
    estimate: pricing::Estimate,
    limit: u64,
    progress: Option<f32>,
) -> Div {
    let known = estimate.known_cents;
    let difference = currency.format(known.abs_diff(limit));
    let (balance, tone) = if known > limit {
        (format!("{difference} over"), RED)
    } else if estimate.missing > 0 {
        (format!("Up to {difference} left"), GOLD)
    } else {
        (format!("{difference} remaining"), GREEN)
    };
    let fraction = progress.unwrap_or_else(|| (known as f32 / limit.max(1) as f32).min(1.));
    row()
        .flex_1()
        .min_w_0()
        .gap_3()
        .child(
            div()
                .flex_1()
                .h(px(6.))
                .rounded_full()
                .overflow_hidden()
                .bg(rgb(LINE))
                .child(div().h_full().w(relative(fraction)).bg(rgb(tone))),
        )
        .child(sub().truncate().text_color(rgb(tone)).child(balance))
}

impl Builder {
    pub(super) fn budget_scope(&self, cx: &mut Context<Self>) -> Div {
        row()
            .gap_1()
            .child(label().mr_2().child("BUDGET"))
            .children([(false, "Whole deck"), (true, "Missing cards")].map(
                |(purchase, caption)| {
                    tab(caption, caption, self.draft_purchase == purchase)
                        .h(px(30.))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.draft_purchase = purchase;
                            s.message = None;
                            s.budget_input.update(cx, |field, cx| field.focus(w, cx));
                            cx.notify();
                        }))
                },
            ))
    }

    pub(super) fn open_budget(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let deck = &self.decks[i];
        self.draft_purchase = deck.purchase_cents.is_some();
        let value = deck
            .budget_cents
            .or(deck.purchase_cents)
            .map(|cents| format!("{}.{:02}", cents / 100, cents % 100))
            .unwrap_or_default();
        self.draft_currency = deck.currency;
        self.dialog = Some(Dialog::Budget(i));
        self.message = None;
        self.budget_input.update(cx, |field, cx| {
            field.set_value(value, w, cx);
            field.focus(w, cx);
        });
        cx.notify();
    }

    pub(super) fn confirm_budget(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Budget(i)) = self.dialog else {
            return;
        };
        if self.page != Page::Edit(i) {
            return;
        }
        let Ok(budget) = pricing::parse_budget(&self.budget_input.read(cx).value()) else {
            // The dialog displays the parser's message alongside the field.
            self.budget_input.update(cx, |field, cx| field.focus(w, cx));
            cx.notify();
            return;
        };
        let currency = self.draft_currency;
        let deck = &self.decks[i];
        let (budget, purchase) = if self.draft_purchase {
            (None, budget)
        } else {
            (budget, None)
        };
        if deck.budget_cents != budget
            || deck.purchase_cents != purchase
            || deck.currency != currency
        {
            self.edit(|deck, _| {
                deck.budget_cents = budget;
                deck.purchase_cents = purchase;
                deck.currency = currency;
                Ok(())
            });
        }
        self.close(w, cx);
    }

    pub(super) fn budget_strip(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let deck = &self.decks[i];
        let currency = deck.currency;
        let missing = deck.purchase_cents.map(|_| self.inventory.missing(deck));
        let estimate = pricing::estimate(missing.as_ref().unwrap_or(deck), &self.catalog);
        let limit = deck.budget_cents.or(deck.purchase_cents);
        let action = if limit.is_some() {
            "Edit budget"
        } else {
            "Set budget"
        };
        row()
            .w_full()
            .flex_none()
            .h(px(46.))
            .px_4()
            .gap_3()
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(BAR))
            .child(estimated_cost(currency, estimate))
            .when(estimate.missing > 0, |d| {
                d.child(
                    sub()
                        .text_color(rgb(GOLD))
                        .child(format!("{} unpriced", estimate.missing)),
                )
            })
            .child(div().w_px().h(px(16.)).bg(rgb(LINE)))
            .child(sub().child(if missing.is_some() {
                "To buy"
            } else {
                "Budget"
            }))
            .child(
                limit
                    .map(|limit| currency.format(limit))
                    .unwrap_or_else(|| "Unlimited".into()),
            )
            .child(match limit {
                Some(limit) => {
                    budget_progress(currency, estimate, limit, Some(self.motion.budget()))
                }
                None => row()
                    .flex_1()
                    .justify_end()
                    .child(sub().child(currency.source())),
            })
            .when(
                deck.budget_cents.is_some_and(|b| b < estimate.known_cents)
                    && !deck.cards.is_empty(),
                |d| {
                    d.child(
                        button("optimize", "Fit budget", "", true)
                            .h(px(30.))
                            .px_3()
                            .on_click(cx.listener(move |s, _, w, cx| s.start_fit(i, w, cx))),
                    )
                },
            )
            .when(deck.count() < 100, |d| {
                d.child(
                    button("finish", "Finish deck", "", true)
                        .h(px(30.))
                        .px_3()
                        .on_click(cx.listener(move |s, _, w, cx| s.open_generator(Some(i), w, cx))),
                )
            })
            .child(
                tab("edit-budget", action, true)
                    .h(px(30.))
                    .on_click(cx.listener(move |s, _, w, cx| s.open_budget(i, w, cx))),
            )
    }

    fn cost_breakdown(&self, deck: &Deck) -> Stateful<Div> {
        let currency = deck.currency;
        let mut lines: Vec<_> = std::iter::once((&deck.commander, 1, true))
            .filter(|(name, _, _)| !name.is_empty())
            .chain(deck.cards.iter().map(|(name, &qty)| (name, qty, false)))
            .map(|(name, qty, commander)| {
                let price = self.catalog.get(name).and_then(|card| currency.price(card));
                let total = price.map(|cents| u64::from(cents) * u64::from(qty));
                (name, qty, commander, price, total)
            })
            .collect();
        lines.sort_by_key(|(_, _, _, _, total)| std::cmp::Reverse(*total));
        col()
            .id("budget-cards")
            .h(px(lines.len().clamp(1, 4) as f32 * 28.))
            .overflow_y_scroll()
            .when(lines.is_empty(), |d| {
                d.child(sub().child("Add cards to see their prices."))
            })
            .children(
                lines
                    .into_iter()
                    .map(|(name, qty, commander, price, total)| {
                        row()
                            .flex_none()
                            .h(px(28.))
                            .gap_2()
                            .child(sub().w(px(28.)).child(format!("{qty}×")))
                            .when(commander, |d| d.child(icon("crown", 15., GOLD)))
                            .child(div().flex_1().truncate().child(name.clone()))
                            .when_some(price.filter(|_| qty > 1), |d, cents| {
                                d.child(
                                    sub().child(format!("{} each", currency.format(cents.into()))),
                                )
                            })
                            .child(match total {
                                Some(cents) => div().child(currency.format(cents)),
                                None => sub().text_color(rgb(GOLD)).child("Unpriced"),
                            })
                    }),
            )
    }

    pub(super) fn budget_dialog(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let currency = self.draft_currency;
        let deck = Deck {
            currency,
            ..self.decks[i].clone()
        };
        let deck = if self.draft_purchase {
            self.inventory.missing(&deck)
        } else {
            deck
        };
        let estimate = pricing::estimate(&deck, &self.catalog);
        let target = pricing::parse_budget(&self.budget_input.read(cx).value());
        let mut fields = row().gap_2().child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&self.budget_input).cleanable(true)),
        );
        for choice in [Currency::Eur, Currency::Usd] {
            fields = fields.child(
                tab(choice.code(), choice.code(), currency == choice).on_click(cx.listener(
                    move |s, _, w, cx| {
                        s.draft_currency = choice;
                        s.budget_input.update(cx, |field, cx| field.focus(w, cx));
                        cx.notify();
                    },
                )),
            );
        }
        let summary = row()
            .rounded_md()
            .bg(rgb(PANEL))
            .px_3()
            .h(px(48.))
            .gap_3()
            .child(estimated_cost(currency, estimate))
            .child(match target {
                Ok(Some(limit)) => budget_progress(currency, estimate, limit, None),
                Ok(None) => row().flex_1().justify_end().child(sub().child("Unlimited")),
                Err(error) => sub().flex_1().text_color(rgb(RED)).child(error),
            });
        col()
            .w_full()
            .max_h(px(478.))
            .gap_3()
            .child(serif(27.).child("Deck budget"))
            .child(
                col()
                    .gap_1()
                    .child(
                        row()
                            .justify_between()
                            .child(self.budget_scope(cx))
                            .child(sub().child("Blank clears limit.")),
                    )
                    .child(fields),
            )
            .child(summary)
            .child(
                col()
                    .gap_1()
                    .child(
                        row()
                            .justify_between()
                            .child(label().child("COST BY CARD"))
                            .child(if estimate.missing > 0 {
                                sub().text_color(rgb(GOLD)).child(format!(
                                    "{} unpriced · excluded from estimate",
                                    estimate.missing
                                ))
                            } else {
                                sub().child(format!("{} priced", deck.count()))
                            }),
                    )
                    .child(divider())
                    .child(self.cost_breakdown(&deck)),
            )
            .child(
                row()
                    .justify_between()
                    .child(sub().child(currency.source()))
                    .child(self.price_status(cx)),
            )
            .child(
                row()
                    .gap_3()
                    .justify_end()
                    .child(
                        button("cancel-budget", "Cancel", "", false)
                            .on_click(cx.listener(|s, _, w, cx| s.close(w, cx))),
                    )
                    .child(
                        button("save-budget", "Save budget", "", true)
                            .on_click(cx.listener(|s, _, w, cx| s.confirm_budget(w, cx))),
                    ),
            )
    }
}
