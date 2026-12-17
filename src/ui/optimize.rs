use super::*;

impl Builder {
    pub(super) fn start_fit(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let deck = self.decks[index].clone();
        let catalog = self.catalog.clone();
        let started = std::time::Instant::now();
        self.dialog = Some(Dialog::Fit {
            index,
            started,
            swaps: None,
        });
        self.message = None;
        window.focus(&self.focus);
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { crate::fit::plan(&deck, &catalog) });
        cx.spawn(async move |this, cx| {
            let swaps = task.await;
            let _ = this.update(cx, |s, cx| {
                if matches!(s.dialog, Some(Dialog::Fit{started:active,..}) if active==started) {
                    s.dialog = Some(Dialog::Fit {
                        index,
                        started,
                        swaps: Some(swaps),
                    });
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn fit_view(
        &self,
        index: usize,
        swaps: Option<&[(String, String)]>,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let deck = &self.decks[index];
        let currency = deck.currency;
        let mut view = col().gap_3().child(serif(25.).child("Fit deck to budget"));
        let Some(swaps) = swaps else {
            return view.child(sub().child("Looking for lower-cost replacements…"));
        };
        if swaps.is_empty() {
            return view.child(sub().child("No cheaper swaps found. Your commander stays in the deck, and cards without a price cannot count toward savings."));
        }
        let mut trial = deck.clone();
        for (out, incoming) in swaps {
            let card = self.catalog.get(incoming).expect("catalog candidate");
            if let Err(e) = trial.swap(out, card, &self.catalog) {
                return view.child(sub().text_color(rgb(RED)).child(e));
            }
        }
        let before = pricing::estimate(deck, &self.catalog);
        let after = pricing::estimate(&trial, &self.catalog);
        let over = after
            .known_cents
            .saturating_sub(deck.budget_cents.unwrap_or_default());
        let saved = currency.format(before.known_cents.saturating_sub(after.known_cents));
        let note = if over > 0 {
            format!(
                "Still {} over budget after these swaps.",
                currency.format(over)
            )
        } else if after.missing > 0 {
            "The known total fits. The final cost depends on unpriced cards.".to_owned()
        } else {
            "This estimate fits your budget.".to_owned()
        };
        view = view
            .h(height.min(px(580.)))
            .child(
                row()
                    .gap_3()
                    .child(sub().child("Now"))
                    .child(cards::total_label(deck, &self.catalog))
                    .child(icon("arrow-right", 16., MUTED))
                    .child(sub().child("After swaps"))
                    .child(cards::total_label(&trial, &self.catalog))
                    .child(space())
                    .child(div().text_color(rgb(GREEN)).child(format!("Save {saved}"))),
            )
            .child(sub().child(format!(
                "{note} Review the changes to your strategy before applying."
            )))
            .child(divider());
        let pairs = swaps.to_vec();
        let list = uniform_list(
            "budget-swaps",
            pairs.len(),
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| -> Vec<Div> {
                range
                    .map(|i| {
                        let (from, to) = &pairs[i];
                        let mut line = row()
                            .w_full()
                            .h(px(76.))
                            .gap_4()
                            .border_b_1()
                            .border_color(rgb(LINE));
                        for name in [from, to] {
                            let card = s.catalog.get(name).unwrap();
                            if name == to {
                                line = line.child(icon("arrow-right", 18., GOLD));
                            }
                            line = line.child(
                                row()
                                    .gap_2()
                                    .flex_1()
                                    .min_w_0()
                                    .child(s.scan(card, false, false, 42., cx))
                                    .child(
                                        col()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_1()
                                            .child(div().truncate().child(name.clone()))
                                            .child(sub().child(cards::quote(card, currency))),
                                    ),
                            );
                        }
                        line
                    })
                    .collect()
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full();
        let count = swaps.len();
        view.child(list).child(
            row()
                .gap_3()
                .child(sub().child(format!("{count} replacements  ·  Undo as a single edit")))
                .child(space())
                .child(
                    button("cancel-fit", "Cancel", "", false)
                        .on_click(cx.listener(|s, _, w, cx| s.close(w, cx))),
                )
                .child(
                    button("apply-fit", "Apply swaps", "check", true).on_click(cx.listener(
                        move |s, _, w, cx| {
                            if s.page == Page::Edit(index) {
                                s.edit(|deck, _| {
                                    *deck = trial.clone();
                                    Ok(())
                                });
                                s.close(w, cx);
                                s.message = Some(format!(
                                    "Applied {count} swaps. Estimated savings of {saved}."
                                ));
                            }
                        },
                    )),
                ),
        )
    }
}
