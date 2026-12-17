use super::*;
use crate::query;

pub(super) struct SearchResult {
    query: String,
    market: Currency,
    matches: Result<Vec<usize>, String>,
}

impl Builder {
    /// Keep a parsed search off the animation path. Only retain catalog indices.
    pub(super) fn advanced_matches<'a>(
        &'a self,
        input: &str,
        deck: Option<&Deck>,
    ) -> Result<Vec<&'a Card>, String> {
        let market = self.currency();
        let mut cache = self.search_cache.borrow_mut();
        if cache
            .as_ref()
            .is_none_or(|old| old.query != input || old.market != market)
        {
            let matches = query::Query::parse(input).map(|filter| {
                self.catalog
                    .cards()
                    .iter()
                    .enumerate()
                    .filter_map(|(i, card)| {
                        let included = deck.is_some_and(|deck| {
                            deck.commander == card.name || deck.cards.contains_key(&card.name)
                        });
                        filter
                            .matches(
                                card,
                                market,
                                self.inventory
                                    .cards()
                                    .get(&card.name)
                                    .copied()
                                    .unwrap_or_default(),
                                included,
                            )
                            .then_some(i)
                    })
                    .collect()
            });
            *cache = Some(SearchResult {
                query: input.to_owned(),
                market,
                matches,
            });
        }
        let indices = cache
            .as_ref()
            .unwrap()
            .matches
            .as_ref()
            .map_err(Clone::clone)?;
        Ok(indices.iter().map(|&i| &self.catalog.cards()[i]).collect())
    }

    pub(super) fn query_help(&self, height: Pixels, cx: &mut Context<Self>) -> Div {
        col().h(height.min(px(540.))).gap_3()
            .child(serif(25.).child("Search filters"))
            .child(sub().child("Pick an example to try it in search. Combine filters with spaces to narrow your results."))
            .child(row().gap_3()
                .child(tab("owned","Owned cards only",self.owned_only).on_click(cx.listener(|s,_,_,cx|{
                    s.owned_only = !s.owned_only;s.reset_results();cx.notify();
                })))
                .child(space())
                .child(button("clear","Clear filters","",false).on_click(cx.listener(|s,_,w,cx|{
                    s.owned_only=false;
                    s.affordable=false;
                    s.clear_query(w,cx);
                    s.close(w,cx);
                    w.focus(&s.query.focus_handle(cx));
                }))))
            .child(divider())
            .child(col().id("search-examples").flex_1().min_h_0().overflow_y_scroll()
                .children(query::HELP.iter().enumerate().map(|(i,&(example,meaning))|{
                    row().id(("example",i)).w_full().gap_4().px_3().py_2().flex_none()
                        .cursor_pointer().rounded_md().hover(|d|d.bg(rgb(GLOW)))
                        .child(div().w(px(235.)).text_color(rgb(GOLD)).child(example))
                        .child(sub().flex_1().child(meaning)).child(icon("chevron-right",15.,GOLD))
                        .on_click(cx.listener(move|s,_,w,cx|{
                            s.query.update(cx,|field,cx| field.set_value(example,w,cx));
                            s.reset_results();
                            s.close(w,cx);
                            w.focus(&s.query.focus_handle(cx));
                        }))
                })))
    }

    pub(super) fn history_step(&mut self, redo: bool, cx: &mut Context<Self>) {
        let Page::Edit(i) = self.page else { return };
        let (from, to) = if redo {
            (&mut self.redo, &mut self.previous)
        } else {
            (&mut self.previous, &mut self.redo)
        };
        if let Some(mut item) = from.pop() {
            // Saving a named checkpoint is independent from changes to the main list.
            item.versions.clone_from(&self.decks[i].versions);
            to.push(std::mem::replace(&mut self.decks[i], item));
            self.picks = self.decks[i].suggestions(&self.catalog);
            self.reset_results();
            self.save();
            self.message = None;
            if self.decks[i].commander.is_empty() {
                self.pane = Pane::Commander;
            }
            cx.notify();
        }
    }

    pub(super) fn toolbox(&self, i: usize, height: Pixels, cx: &mut Context<Self>) -> Div {
        let deck = &self.decks[i];
        let missing = self.inventory.missing(deck);
        let inventory = format!(
            "{} cards to buy   ·   {}",
            missing.count(),
            cards::total_label(&missing, &self.catalog)
        );
        let options = [
            ("Playtest", "play", "Draw a hand and practice a few turns."),
            ("Shopping list", "shopping-cart", inventory.as_str()),
            ("Combos", "link", "Find complete combos and missing pieces."),
            (
                "Notes & maybeboard",
                "book-open",
                "Write a primer, tag cards and try ideas.",
            ),
            (
                "Versions & compare",
                "history",
                "Save snapshots or compare two decks.",
            ),
            (
                "Duplicate deck",
                "copy",
                "Make an editable copy with a new name.",
            ),
            (
                "Collection",
                "layers",
                "Update the cards you own or import a list.",
            ),
            (
                "Delete deck",
                "trash-2",
                "Review before removing this deck.",
            ),
        ];
        col()
            .gap_3()
            .max_h(height)
            .child(serif(26.).child("Deck tools"))
            .child(sub().truncate().child(deck.name.clone()))
            .child(
                col()
                    .id("tool-options")
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_2()
                    .children(options.chunks(2).enumerate().map(|(line, items)| {
                        div().flex().flex_row().gap_2().flex_none().children(
                            items
                                .iter()
                                .enumerate()
                                .map(|(col_idx, &(title, image, detail))| {
                                    let n = line * 2 + col_idx;
                                    let tone = if n == 7 { RED } else { GOLD };
                                    row()
                                        .id(("deck-tool", n))
                                        .flex_1()
                                        .min_w_0()
                                        .gap_3()
                                        .p_3()
                                        .rounded_lg()
                                        .bg(rgb(PANEL))
                                        .cursor_pointer()
                                        .hover(|d| d.bg(rgb(GLOW)))
                                        .child(icon(image, 21., tone))
                                        .child(
                                            col()
                                                .flex_1()
                                                .min_w_0()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(rgb(tone))
                                                        .child(title),
                                                )
                                                .child(sub().child(detail.to_owned())),
                                        )
                                        .on_click(cx.listener(move |s, _, w, cx| {
                                            s.message = None;
                                            match n {
                                                0 => s.start_playtest(i, w, cx),
                                                1 => s.open_inventory(Some(i), w, cx),
                                                2 => s.dialog = Some(Dialog::Combos(i)),
                                                3 => s.open_notebook(i, w, cx),
                                                4 => s.open_versions(i, w, cx),
                                                5 => {
                                                    let mut copy = s.decks[i].clone();
                                                    copy.name = format!("{} copy", copy.name);
                                                    s.create(copy, w, cx);
                                                }
                                                6 => s.open_inventory(None, w, cx),
                                                _ => s.dialog = Some(Dialog::Remove(i)),
                                            }
                                            cx.notify();
                                        }))
                                }),
                        )
                    })),
            )
    }

    pub(super) fn card_ownership(&self, card: &Card, cx: &mut Context<Self>) -> Div {
        let count = self.inventory.count(&card.name);
        let name = card.name.clone();
        let mut line = row()
            .gap_2()
            .flex_none()
            .child(sub().child("Owned"))
            .child(
                tool("remove-owned", "minus")
                    .when(count == 0, |d| d.opacity(0.35))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if count > 0 {
                            s.message = s.inventory.change(&name, -1).err();
                            s.reset_results();
                            cx.notify();
                        }
                    })),
            )
            .child(div().child(count.to_string()));
        let name = card.name.clone();
        line = line.child(
            tool("add-owned", "plus").on_click(cx.listener(move |s, _, _, cx| {
                s.message = s.inventory.change(&name, 1).err();
                s.reset_results();
                cx.notify();
            })),
        );
        if let Page::Edit(i) = self.page
            && self.return_to.is_none()
            && !self.decks[i].cards.contains_key(&card.name)
            && self.decks[i].commander != card.name
        {
            let name = card.name.clone();
            let saved = self.decks[i].considering.contains(&name);
            line = line.child(space()).child(
                tab(
                    "maybe",
                    if saved {
                        "On maybeboard"
                    } else {
                        "+ Maybeboard"
                    },
                    saved,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.edit(|deck, _| {
                        if saved {
                            deck.considering.retain(|n| n != &name);
                        } else {
                            deck.considering.push(name.clone());
                        }
                        Ok(())
                    });
                    cx.notify();
                })),
            );
        }
        line
    }
}
