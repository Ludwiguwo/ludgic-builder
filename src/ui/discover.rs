use super::*;
use crate::{meta::META, recommended::Recipe, starters::STARTERS};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Shelf {
    Recommended,
    Starters,
    Meta,
}

impl Shelf {
    pub(super) fn recipe(self, i: usize) -> &'static Recipe {
        match self {
            Self::Recommended => &RECIPES[i],
            Self::Starters => &STARTERS[i].recipe,
            Self::Meta => &META[i].recipe,
        }
    }
}

pub(super) struct Preview {
    pub shelf: Shelf,
    pub index: usize,
    pub deck: Deck,
    pub adapted: bool,
}

impl Builder {
    pub(super) fn filters(&self, cx: &mut Context<Self>) -> Div {
        row()
            .gap_2()
            .child(
                tab("all-colors", "All", self.color.is_none()).on_click(cx.listener(
                    |s, _, _, cx| {
                        s.color = None;
                        s.reset_results();
                        cx.notify();
                    },
                )),
            )
            .children("WUBRG".chars().enumerate().map(|(i, c)| {
                let active = self.color == Some(c);
                row()
                    .id(("color", i))
                    .size(px(30.))
                    .rounded_full()
                    .justify_center()
                    .cursor_pointer()
                    .border_1()
                    .border_color(if active { rgba(0xffcc88ff) } else { rgba(0) })
                    .when(self.color.is_some() && !active, |d| d.opacity(0.55))
                    .hover(|d| d.opacity(1.).bg(rgb(GLOW)))
                    .child(pip(&c.to_string(), 22.))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.color = if active { None } else { Some(c) };
                        s.reset_results();
                        cx.notify();
                    }))
            }))
    }

    fn hero(&self, cx: &mut Context<Self>) -> Div {
        let n = self.featured;
        let r = &RECIPES[n];
        let card = self.catalog.get(r.commander).unwrap();
        let prev = (n + RECIPES.len() - 1) % RECIPES.len();
        let next = (n + 1) % RECIPES.len();
        // Normalize alpha in paint order. Even a third click during a dissolve
        // preserves the visible proportions of the earlier illustrations.
        let mut total = 0.;
        let layers = RECIPES
            .iter()
            .enumerate()
            .filter_map(|(i, recipe)| {
                let weight = self.motion.weight(i);
                if weight <= 0. {
                    return None;
                }
                total += weight;
                let drift = if i == n {
                    14. * self.motion.direction * (1. - weight)
                } else {
                    0.
                };
                Some(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(drift.min(0.)))
                        .right(px((-drift).min(0.)))
                        .opacity(weight / total)
                        .child(self.artwork(recipe.commander, cx)),
                )
            })
            .collect::<Vec<_>>();
        let entrance = self.motion.title();
        let controls =
            row()
                .absolute()
                .bottom(px(17.))
                .right(px(24.))
                .gap_2()
                .child(row().mr_2().children((0..RECIPES.len()).map(|i| {
                    let amount = self.motion.weight(i);
                    row()
                        .id(("slide", i))
                        .w(px(23.))
                        .h(px(32.))
                        .justify_center()
                        .cursor_pointer()
                        .child(div().rounded_full().h(px(5.)).w(px(5. + 15. * amount)).bg(
                            if i == n {
                                rgba(0xffd18cff)
                            } else {
                                rgba(0xffffff99)
                            },
                        ))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.featured = i;
                            cx.notify();
                        }))
                })))
                .children(
                    [("chevron-left", prev), ("chevron-right", next)].map(|(name, to)| {
                        row()
                            .id(name)
                            .justify_center()
                            .size(px(35.))
                            .bg(rgba(0x0b0c13bc))
                            .border_1()
                            .border_color(rgba(0xffffff45))
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|d| d.bg(rgb(GLOW)))
                            .child(icon(name, 18., TEXT))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.featured = to;
                                cx.notify();
                            }))
                    }),
                );
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(284.))
            .rounded(px(13.))
            .overflow_hidden()
            .bg(rgb(BAR))
            .border_1()
            .border_color(rgb(0x655139))
            .child(
                div()
                    .absolute()
                    .h_full()
                    .right_0()
                    .w(relative(0.64))
                    .overflow_hidden()
                    .children(layers),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(13.))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(rgba(0x161820ff), 0.37),
                        linear_color_stop(rgba(0x16182000), 0.62),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(13.))
                    .bg(linear_gradient(
                        0.,
                        linear_color_stop(rgba(0x0c0e1666), 0.),
                        linear_color_stop(rgba(0x0c0e1600), 0.38),
                    )),
            )
            .child(
                col()
                    .relative()
                    .h_full()
                    .items_start()
                    .justify_center()
                    .px(px(36.))
                    .opacity(0.42 + 0.58 * entrance)
                    .left(px((1. - entrance) * 8. * self.motion.direction))
                    .gap(px(10.))
                    .child(
                        row()
                            .gap_2()
                            .child(icon("crown", 17., GOLD))
                            .child(label().child("F E A T U R E D   C O M M A N D E R")),
                    )
                    .child(serif(if r.commander.len() > 18 { 36. } else { 48. }).child(r.commander))
                    .child(
                        row()
                            .gap_3()
                            .child(mana(&card.colors, 21.))
                            .child(div().h(px(14.)).w_px().bg(rgb(0x777071)))
                            .child(
                                div()
                                    .text_color(rgb(0xe4ddcf))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(r.archetype),
                            ),
                    )
                    .child(
                        div()
                            .w(px(394.))
                            .text_size(px(15.))
                            .line_height(px(22.))
                            .text_color(rgb(0xe0dcd7))
                            .child(r.description),
                    )
                    .child(
                        button("explore", "View deck", "", true)
                            .mt_2()
                            .gap_3()
                            .child(icon("arrow-right", 16., INK))
                            .on_click(cx.listener(move |s, _, w, cx| s.show_list(n, w, cx))),
                    ),
            )
            .child(
                pill(format!("Art by {}", card.artist))
                    .absolute()
                    .right_4()
                    .opacity(entrance)
                    .top_4(),
            )
            .child(controls)
    }

    pub(super) fn refresh_starters(&mut self, cx: &mut Context<Self>) {
        self.starter_task = None;
        self.starter_matches.clear();
        cx.notify();
        if self.shelf != Shelf::Starters {
            return;
        }
        let Ok(budget) = pricing::parse_budget(&self.starter_input.read(cx).value()) else {
            return;
        };
        let (catalog, market, style) = (self.catalog.clone(), self.market, self.starter_style);
        // Replacing the task cancels the previous input's timer and result.
        self.starter_task = Some(cx.spawn(async move |view, cx| {
            if budget.is_some() {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(220))
                    .await;
            }
            let results = cx
                .background_executor()
                .spawn(async move { crate::starter_finder::find(&catalog, market, budget, style) })
                .await;
            let _ = view.update(cx, |s, cx| {
                s.starter_matches = results;
                s.starter_task = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn artwork(&self, commander: &str, cx: &mut Context<Self>) -> Div {
        let art = row()
            .absolute()
            .inset_0()
            .justify_center()
            .bg(linear_gradient(
                135.,
                linear_color_stop(rgb(0x413345), 0.),
                linear_color_stop(rgb(0x1b2a34), 1.),
            ));
        if let Some(card) = self.catalog.get(commander) {
            let id = &card.image_id;
            // Character portraits usually place the face in the top third.
            // Anchor the frame there while keeping full scenes centered.
            let framed = |image: Img| {
                let mut frame = div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .min_h(relative(1.));
                if !matches!(commander, "The Ur-Dragon" | "Aesi, Tyrant of Gyre Strait") {
                    frame.style().aspect_ratio = Some(1.5);
                } else {
                    frame = frame.h_full();
                }
                frame.child(image)
            };
            if crate::COVERS.iter().any(|(key, _)| key == id) {
                return art.child(framed(picture(format!("art/{id}"))));
            }
            if let Some(image) = self
                .pictures
                .borrow_mut()
                .get(id, false, PictureSize::Art, cx)
            {
                return art.child(framed(picture(image)));
            }
        }
        art.child(icon("crest", 58., GOLD))
    }

    fn show_list(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (deck, adapted) = if self.shelf == Shelf::Starters {
            let Some(found) = self.starter_matches.iter().find(|m| m.index == index) else {
                return;
            };
            (found.deck.clone(), found.adapted)
        } else {
            let mut deck = self.shelf.recipe(index).deck();
            deck.currency = self.market;
            (deck, false)
        };
        self.dialog = Some(Dialog::Preview(Box::new(Preview {
            shelf: self.shelf,
            index,
            deck,
            adapted,
        })));
        self.message = None;
        window.focus(&self.focus);
        cx.notify();
    }

    fn starter_controls(&self, cx: &mut Context<Self>) -> Div {
        let amount = self.starter_input.read(cx).value();
        let limit = pricing::parse_budget(&amount);
        let style = self.starter_style;
        let mut controls = col().gap_3()
            .child(serif(32.).child("Find your first deck"))
            .child(sub().text_size(px(15.)).child("Pick how you like to play. Each deck includes 100 cards, a guide to your opening hand and tips for your first game."))
            .child(row().gap_2().mt_2()
                .child(div().mr_2().font_weight(FontWeight::SEMIBOLD).child("Total budget"))
                .child(div().w(px(130.)).child(Input::new(&self.starter_input)))
                .child(sub().mr_3().child(self.market.code()))
                .children([5,10,15,20].map(|n| {
                    let preset = match self.market {Currency::Eur=>format!("€{n}"),Currency::Usd=>format!("${n}")};
                    let active = limit == Ok(Some(n*100));
                    row().id(("preset", n as usize)).h(px(32.)).px_3().rounded_md()
                        .cursor_pointer().border_1().border_color(rgb(if active {GOLD} else {LINE}))
                        .text_color(rgb(if active {GOLD} else {TEXT})).hover(|d|d.bg(rgb(GLOW)))
                        .child(preset)
                        .on_click(cx.listener(move |s,_,w,cx| {
                            s.starter_input.update(cx,|field,cx| field.set_value(n.to_string(),w,cx));
                            w.focus(&s.focus);
                        }))
                }))
                .child(space())
                .child(tab("reset-starters","Reset",false).on_click(cx.listener(|s,_,w,cx|{
                    s.starter_style = None;
                    s.starter_input.update(cx,|field,cx|field.set_value("",w,cx));
                    s.refresh_starters(cx);
                    w.focus(&s.focus);
                }))))
            .child(row().gap_1().flex_wrap().children(
                std::iter::once((None,"Any style")).chain(STARTERS.iter().enumerate().map(|(i,s)|(Some(i),s.style)))
                    .enumerate().map(|(i,(choice,text))| {
                        tab(("starter-style",i),text,choice==style)
                            .on_click(cx.listener(move|s,_,w,cx|{
                                s.starter_style = choice;
                                s.refresh_starters(cx);
                                w.focus(&s.focus);
                            }))
                    })))
            .child(divider());
        let status = match limit {
            Err(message) => sub().text_color(rgb(RED)).child(message),
            _ if self.starter_task.is_some() => sub().child("Checking prices and finding affordable cards…"),
            _ if self.starter_matches.is_empty() => sub().text_color(rgb(GOLD)).child("No fully priced deck fits. Try a higher budget, another style or a different market."),
            Ok(limit) => {
                let count = self.starter_matches.len();
                let caption = match limit {
                    Some(limit) => format!("{} at {} or less",if count==1 {"1 deck".into()} else {format!("{count} decks")},self.market.format(limit)),
                    None => format!("{} starter deck{}", count, if count==1 {""} else {"s"}),
                };
                sub().child(format!("{caption}    ·    {} singles estimates, excluding delivery    ·    Original lists first, then budget versions",self.market.source()))
            }
        };
        controls = controls.child(status);
        controls.mb_4()
    }

    pub(super) fn discover(&self, wide: bool, cx: &mut Context<Self>) -> Div {
        let shelf = self.shelf;
        let pad = px(if wide { 44. } else { 28. });
        let tabs = row()
            .flex_none()
            .w_full()
            .max_w(px(1520.))
            .px(pad)
            .h(px(60.))
            .gap_2()
            .children(
                [
                    (Shelf::Recommended, "Recommended"),
                    (Shelf::Starters, "Starter decks"),
                    (Shelf::Meta, "cEDH meta"),
                ]
                .map(|(to, text)| {
                    tab(text, text, !self.discover_owned && shelf == to)
                        .text_size(px(15.))
                        .px_4()
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if s.shelf != to || s.discover_owned {
                                s.discover_owned = false;
                                s.shelf = to;
                                s.color = None;
                                s.message = None;
                                s.refresh_starters(cx);
                                w.focus(&s.focus);
                            }
                        }))
                }),
            )
            .child(
                tab("owned-recipes", "From collection", self.discover_owned)
                    .text_size(px(15.))
                    .px_4()
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.discover_owned = true;
                        s.color = None;
                        s.offers.get_mut().take();
                        s.message = None;
                        w.focus(&s.focus);
                        cx.notify();
                    })),
            )
            .child(space())
            .when(wide, |d| d.child(sub().child(self.market.source())))
            .child(self.market_toggle(false, cx));
        if self.discover_owned {
            return col()
                .flex_1()
                .min_h_0()
                .items_center()
                .child(tabs)
                .child(self.collection_matches(pad, cx));
        }
        let mut content = col()
            .flex_none()
            .w_full()
            .max_w(px(1520.))
            .px(pad)
            .pb_6()
            .relative()
            .top(px(5. * (1. - self.motion.content())))
            .opacity(0.54 + 0.46 * self.motion.content());
        let mut indices: Vec<_> = match shelf {
            Shelf::Recommended => {
                content = content.child(self.hero(cx)).child(
                    row()
                        .mt(px(24.))
                        .mb(px(14.))
                        .gap_3()
                        .child(serif(28.).child("Recommended decks"))
                        .child(space())
                        .child(sub().child("Color identity"))
                        .child(self.filters(cx)),
                );
                (0..RECIPES.len()).collect()
            }
            Shelf::Starters => {
                content = content.child(self.starter_controls(cx));
                self.starter_matches.iter().map(|m| m.index).collect()
            }
            Shelf::Meta => {
                content = content.child(row().gap_3()
                    .child(serif(32.).child("Competitive Commander"))
                    .child(space()).child(sub().child("Color identity")).child(self.filters(cx)))
                    .child(sub().mt_2().mb_5().text_size(px(15.)).child("Winning multiplayer cEDH lists from November and December 2026. Open a deck for the pilot, event and published result."));
                (0..META.len()).collect()
            }
        };
        if let Some(c) = self.color
            && shelf != Shelf::Starters
        {
            indices.retain(|i| {
                self.catalog
                    .get(shelf.recipe(*i).commander)
                    .unwrap()
                    .colors
                    .contains(c)
            });
        }
        let cols = if wide { 3 } else { 2 };
        content = content
            .child(
                col().gap_5().children(
                    indices
                        .chunks(cols)
                        .map(|indices| self.deck_row(indices, cols, true, cx)),
                ),
            )
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .mt_6()
                    .child(self.price_status(cx))
                    .child(
                        sub()
                            .id("about")
                            .cursor_pointer()
                            .hover(|d| d.text_color(rgb(GOLD)))
                            .child("About Ludgic Builder   ·   Unofficial fan content")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.dialog = Some(Dialog::About);
                                cx.notify();
                            })),
                    ),
            );
        col().flex_1().min_h_0().items_center().child(tabs).child(
            col()
                .id(("discover-scroll", shelf as usize))
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .items_center()
                .child(content),
        )
    }

    fn deck_row(
        &self,
        indices: &[usize],
        cols: usize,
        curated: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_row()
            .w_full()
            .gap_5()
            .children(indices.iter().map(|&i| self.deck_tile(i, curated, cx)))
            .children((indices.len()..cols).map(|_| space()))
    }

    fn deck_tile(&self, i: usize, curated: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let shelf = self.shelf;
        let mut detail = None;
        let mut adapted = false;
        let (name, leader, tag, cost) = if curated {
            let recipe = shelf.recipe(i);
            let cost = if shelf == Shelf::Starters {
                let found = self.starter_matches.iter().find(|m| m.index == i).unwrap();
                adapted = found.adapted;
                detail = Some(recipe.description.to_string());
                self.market.format(found.cost)
            } else {
                if shelf == Shelf::Meta {
                    let result = &META[i];
                    detail = Some(format!("{}    ·    {}", result.date, result.event));
                }
                cards::total_label(
                    &Deck {
                        currency: self.market,
                        ..recipe.deck()
                    },
                    &self.catalog,
                )
            };
            let tag = match shelf {
                Shelf::Recommended => recipe.archetype,
                Shelf::Starters => STARTERS[i].style,
                Shelf::Meta => META[i].place,
            };
            (recipe.title, recipe.commander, tag.to_owned(), cost)
        } else {
            let deck = &self.decks[i];
            (
                deck.name.as_str(),
                deck.commander.as_str(),
                format!("{} / 100 cards", deck.count()),
                cards::total_label(deck, &self.catalog),
            )
        };
        let colors = self.catalog.get(leader).map_or("", |c| c.colors.as_str());
        let key = format!("deck-{i}");
        let focus = self.motion.hover(&key);
        let banner = div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(152.))
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .inset(px(-4. * focus))
                    .child(self.artwork(leader, cx)),
            )
            .child(div().absolute().inset_0().bg(linear_gradient(
                0.,
                linear_color_stop(rgba(0x08091099), 0.),
                linear_color_stop(rgba(0x08091000), 0.45),
            )))
            .when(adapted, |d| {
                d.child(
                    pill("Budget version")
                        .absolute()
                        .top_3()
                        .left_3()
                        .text_color(rgb(GOLD)),
                )
            })
            .child(
                row()
                    .absolute()
                    .left_3()
                    .right_3()
                    .bottom_3()
                    .justify_between()
                    .child(pill(tag))
                    .child(mana(colors, 20.)),
            );
        panel()
            .id(("deck-cover", i))
            .flex_1()
            .min_w_0()
            .bg(rgb(PANEL))
            .cursor_pointer()
            .hover(|d| d.border_color(rgb(GOLD)).bg(rgb(GLOW)))
            .on_hover(cx.listener(move |s, over, _, cx| {
                s.motion.highlight(&key, *over);
                cx.notify();
            }))
            .child(banner)
            .child(
                col()
                    .px_4()
                    .py_3()
                    .gap_1()
                    .child(
                        row()
                            .gap_2()
                            .child(
                                serif(22.)
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .child(name.to_owned()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(rgb(GOLD))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(cost),
                            )
                            .child(
                                icon("chevron-right", 17., GOLD)
                                    .relative()
                                    .left(px(3. * focus)),
                            ),
                    )
                    .child(sub().truncate().child(if leader.is_empty() {
                        "Choose a commander".into()
                    } else {
                        leader.to_owned()
                    }))
                    .when_some(detail, |d, info| {
                        d.child(
                            sub()
                                .mt_1()
                                .text_color(rgb(0xdcd9d6))
                                .when(shelf == Shelf::Meta, |d| d.truncate())
                                .child(info),
                        )
                    }),
            )
            .on_click(cx.listener(move |s, _, w, cx| {
                if curated {
                    s.show_list(i, w, cx);
                } else {
                    s.go(Page::Edit(i), w, cx);
                }
            }))
    }

    pub(super) fn collection(&self, wide: bool, cx: &mut Context<Self>) -> Div {
        let cols = if wide { 3 } else { 2 };
        col()
            .flex_1()
            .min_h_0()
            .px(px(40.))
            .py_6()
            .gap_6()
            .child(
                row()
                    .child(serif(32.).child("My decks"))
                    .child(space())
                    .child(
                        button("collection", "Collection", "layers", false)
                            .mr_3()
                            .on_click(cx.listener(|s, _, w, cx| s.open_inventory(None, w, cx))),
                    )
                    .child(
                        button("import", "Import from clipboard", "copy", false).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.message = None;
                                s.dialog = Some(Dialog::Import);
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .when(self.decks.is_empty(), |d| {
                d.child(
                    panel()
                        .flex_1()
                        .justify_center()
                        .items_center()
                        .gap_4()
                        .child(icon("cards", 50., GOLD))
                        .child(serif(26.).child("Build your first deck"))
                        .child(
                            sub().child(
                                "Start with a commander or make a copy of a recommended deck.",
                            ),
                        )
                        .child(
                            row()
                                .gap_3()
                                .mt_2()
                                .child(
                                    button("browse", "Discover decks", "compass", false).on_click(
                                        cx.listener(|s, _, w, cx| s.go(Page::Discover, w, cx)),
                                    ),
                                )
                                .child(button("start", "New deck", "plus", true).on_click(
                                    cx.listener(|s, _, w, cx| s.name_dialog(None, false, w, cx)),
                                )),
                        ),
                )
            })
            .when(!self.decks.is_empty(), |d| {
                d.child(
                    uniform_list(
                        "saved-scroll",
                        self.decks.len().div_ceil(cols),
                        cx.processor(move |s, range: std::ops::Range<usize>, _, cx| -> Vec<Div> {
                            range
                                .map(|line| {
                                    let indices: Vec<_> = (line * cols
                                        ..((line + 1) * cols).min(s.decks.len()))
                                        .collect();
                                    s.deck_row(&indices, cols, false, cx).pb_5()
                                })
                                .collect()
                        }),
                    )
                    .flex_1()
                    .min_h_0()
                    .w_full(),
                )
            })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Offer {
    shelf: Shelf,
    index: usize,
    need: u32,
    price: pricing::Estimate,
}

fn offers(
    inventory: &crate::collection::Inventory,
    catalog: &Catalog,
    market: Currency,
) -> Vec<Offer> {
    let mut options = Vec::new();
    for (shelf, count) in [
        (Shelf::Starters, STARTERS.len()),
        (Shelf::Recommended, RECIPES.len()),
        (Shelf::Meta, META.len()),
    ] {
        for index in 0..count {
            let mut deck = shelf.recipe(index).deck();
            deck.currency = market;
            let missing = inventory.missing(&deck);
            options.push(Offer {
                shelf,
                index,
                need: missing.count(),
                price: pricing::estimate(&missing, catalog),
            });
        }
    }
    options.sort_by_key(|offer| (offer.price.missing > 0, offer.price.known_cents, offer.need));
    options
}

impl Builder {
    fn collection_matches(&self, pad: Pixels, cx: &mut Context<Self>) -> Div {
        let owned = self
            .inventory
            .cards()
            .values()
            .map(|n| u64::from(*n))
            .sum::<u64>();
        let budget = pricing::parse_budget(&self.purchase_input.read(cx).value());
        let listings = self
            .offers
            .borrow_mut()
            .get_or_insert_with(|| offers(&self.inventory, &self.catalog, self.market))
            .iter()
            .copied()
            .filter(|item| {
                let r = item.shelf.recipe(item.index);
                let color_matches = self
                    .color
                    .is_none_or(|c| self.catalog.get(r.commander).unwrap().colors.contains(c));
                color_matches
                    && match budget {
                        Ok(Some(limit)) => {
                            item.price.missing == 0 && item.price.known_cents <= limit
                        }
                        Ok(None) => true,
                        _ => false,
                    }
            })
            .collect::<Vec<_>>();
        let count = listings.len();
        let mut view=col().flex_1().min_h_0().w_full().max_w(px(1520.)).px(pad).gap_3()
            .child(row().child(serif(31.).child("Build from your collection"))
                .child(space())
                .child(button("manage","Manage collection","layers",true)
                    .on_click(cx.listener(|s,_,w,cx|s.open_inventory(None,w,cx)))))
            .child(sub().child(if owned==0 {
                "Add cards or import a collection to see what you can build. Showing the full purchase price for now.".to_string()
            }else{
                format!("{owned} cards in your collection. Each deck uses your available copies first, including its commander and lands.")
            }))
            .child(row().gap_3().child(div().child("Budget for missing cards"))
                .child(div().w(px(130.)).child(Input::new(&self.purchase_input).cleanable(true)))
                .child(sub().child(self.market.code()))
                .child(space()).child(self.filters(cx)))
            .child(divider());
        if let Err(message) = budget {
            return view.child(sub().text_color(rgb(RED)).child(message));
        }
        if count == 0 {
            return view.child(sub().child(
                "No complete list fits these filters. Try a higher budget or another color.",
            ));
        }
        view=view.child(sub().child(format!("{count} matches    ·    Lowest cost to finish first    ·    Copy missing exports only the cards to buy")));
        let list = uniform_list(
            "owned-matches",
            count,
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| -> Vec<Div> {
                range
                    .map(|idx| {
                        let offer = listings[idx];
                        let recipe = offer.shelf.recipe(offer.index);

                        let label = match offer.shelf {
                            Shelf::Recommended => "Recommended",
                            Shelf::Starters => "Starter",
                            Shelf::Meta => "cEDH",
                        };
                        let price = if offer.need == 0 {
                            "Ready to play".into()
                        } else if offer.price.missing == 0 {
                            s.market.format(offer.price.known_cents)
                        } else {
                            format!("{} unpriced", offer.price.missing)
                        };
                        let owned = 100 - offer.need;
                        row()
                            .w_full()
                            .h(px(98.))
                            .gap_4()
                            .border_b_1()
                            .border_color(rgb(LINE))
                            .child(
                                row()
                                    .id(("match", idx))
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(82.))
                                    .rounded_md()
                                    .gap_4()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(rgb(PANEL)))
                                    .child(
                                        div()
                                            .relative()
                                            .flex_none()
                                            .w(px(128.))
                                            .h_full()
                                            .overflow_hidden()
                                            .rounded_md()
                                            .child(s.artwork(recipe.commander, cx)),
                                    )
                                    .child(
                                        col()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_1()
                                            .child(
                                                row()
                                                    .gap_2()
                                                    .child(
                                                        serif(20.)
                                                            .min_w_0()
                                                            .truncate()
                                                            .child(recipe.title),
                                                    )
                                                    .child(pill(label)),
                                            )
                                            .child(sub().truncate().child(recipe.commander)),
                                    )
                                    .child(
                                        col()
                                            .gap_2()
                                            .w(px(145.))
                                            .flex_none()
                                            .child(sub().child(format!(
                                                "{owned} owned  ·  {} needed",
                                                offer.need
                                            )))
                                            .child(
                                                div()
                                                    .w_full()
                                                    .h(px(4.))
                                                    .bg(rgb(LINE))
                                                    .rounded_full()
                                                    .child(
                                                        div()
                                                            .w(relative(owned as f32 / 100.))
                                                            .rounded_full()
                                                            .h_full()
                                                            .bg(rgb(GREEN)),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w(px(114.))
                                            .text_right()
                                            .text_color(rgb(if offer.need == 0 {
                                                GREEN
                                            } else {
                                                GOLD
                                            }))
                                            .child(price),
                                    )
                                    .child(icon("chevron-right", 17., GOLD))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        let mut deck = recipe.deck();
                                        deck.currency = s.market;
                                        s.message = None;
                                        s.dialog = Some(Dialog::Preview(Box::new(Preview {
                                            shelf: offer.shelf,
                                            index: offer.index,
                                            deck,
                                            adapted: false,
                                        })));
                                        w.focus(&s.focus);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                button(("missing", idx), "Copy missing", "copy", false)
                                    .when(offer.need == 0, |d| d.opacity(0.35))
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        if offer.need > 0 {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                s.inventory.shopping_list(&recipe.deck()),
                                            ));
                                            s.message = Some(format!(
                                                "Copied {} missing cards for {}.",
                                                offer.need, recipe.title
                                            ));
                                            cx.notify();
                                        }
                                    })),
                            )
                    })
                    .collect()
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full();
        view.child(list)
    }
}
