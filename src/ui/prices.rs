use super::*;
use crate::updates::{self, Status};
use std::time::Duration;

impl Builder {
    /// The stored task owns the timer. Dropping the window (or manually
    /// checking while idle) also cancels the previous timer.
    pub(super) fn schedule_prices(&mut self, cx: &mut Context<Self>) {
        if self.price_task.is_some() && matches!(self.prices, Status::Checking) {
            return;
        }
        self.prices = Status::Checking;
        let mut catalog = self.catalog.clone();
        self.price_task = Some(cx.spawn(async move |view, cx| {
            loop {
                let current = catalog.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move { updates::check(&current) })
                    .await;
                let (next, status) = match result {
                    Ok(update) => update,
                    Err(error) => {
                        eprintln!("Price refresh failed: {error:#}");
                        (catalog.clone(), Status::Offline)
                    }
                };
                let delay = match status {
                    Status::Offline => Duration::from_secs(30 * 60),
                    _ => Duration::from_secs(6 * 3600),
                };
                if view
                    .update(cx, |s, cx| {
                        if next.price_date() != catalog.price_date() {
                            s.install_prices(next.clone(), cx);
                            s.prices_persisted = !matches!(status, Status::Unsaved);
                        }
                        s.prices = match status {
                            Status::Current if !s.prices_persisted => Status::Unsaved,
                            other => other,
                        };
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                catalog = next;
                cx.background_executor().timer(delay).await;
                if view
                    .update(cx, |s, cx| {
                        s.prices = Status::Checking;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    fn install_prices(&mut self, next: Catalog, cx: &mut Context<Self>) {
        self.catalog = next;
        self.refresh_starters(cx);
        self.reset_results();
        if let Page::Edit(i) = self.page {
            self.picks = self.decks[i].suggestions(&self.catalog);
        }

        // Old background results must never be accepted against a new market.
        // Leave the user's inputs intact so a fresh preview takes one click.
        if matches!(self.dialog, Some(Dialog::Fit { .. })) {
            self.dialog = None;
            self.message =
                Some("Prices updated. Review the new estimate before fitting the deck.".into());
        }
        for dialog in [&mut self.dialog, &mut self.return_to] {
            if matches!(dialog, Some(Dialog::Preview(preview)) if preview.shelf == Shelf::Starters)
            {
                *dialog = None;
                self.message = Some(
                    "Prices updated. Choose a starter again to see the latest estimate.".into(),
                );
            }
            if let Some(Dialog::Generate(form)) = dialog
                && !matches!(form.stage, generator::Stage::Form)
            {
                form.stage = generator::Stage::Form;
                self.message =
                    Some("Prices updated. Generate again to use the latest estimates.".into());
            }
        }
    }

    pub(super) fn price_status(&self, cx: &mut Context<Self>) -> Div {
        let checking = matches!(self.prices, Status::Checking);
        row()
            .gap_2()
            .child(
                sub()
                    .truncate()
                    .when(
                        matches!(self.prices, Status::Offline | Status::Unsaved),
                        |d| d.text_color(rgb(GOLD)),
                    )
                    .child(self.prices.label(&self.catalog)),
            )
            .when(!checking, |d| {
                d.child(
                    tab("check-prices", "Check now", false)
                        .h(px(27.))
                        .px_2()
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.schedule_prices(cx);
                            cx.notify();
                        })),
                )
            })
    }
}
