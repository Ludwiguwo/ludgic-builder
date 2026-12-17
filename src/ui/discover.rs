use super::*;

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
        let image = if n == 0 {
            "art/featured.jpg".to_string()
        } else {
            cover(n)
        };
        let prev = (n + RECIPES.len() - 1) % RECIPES.len();
        let next = (n + 1) % RECIPES.len();
        let controls = row()
            .absolute()
            .bottom(px(22.))
            .right(px(24.))
            .gap_2()
            .child(
                row()
                    .gap(px(5.))
                    .mr_2()
                    .children((0..RECIPES.len()).map(|i| {
                        div()
                            .id(("slide", i))
                            .rounded_full()
                            .h(px(6.))
                            .w(px(if i == n { 22. } else { 6. }))
                            .bg(if i == n {
                                rgba(0xffd18cff)
                            } else {
                                rgba(0xffffff85)
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.featured = i;
                                cx.notify();
                            }))
                    })),
            )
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
                picture(image)
                    .rounded(px(13.))
                    .when(n != 0, |img| img.w(relative(0.69)).left(relative(0.31))),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(13.))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(rgba(0x0c0e16f7), 0.23),
                        linear_color_stop(rgba(0x0c0e1600), 0.68),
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
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.dialog = Some(Dialog::Preview(n));
                                cx.notify();
                            })),
                    ),
            )
            .child(controls)
    }

    pub(super) fn discover(&self, wide: bool, cx: &mut Context<Self>) -> Div {
        let recipes: Vec<usize> = (0..RECIPES.len())
            .filter(|&i| {
                self.color.is_none_or(|c| {
                    self.catalog
                        .get(RECIPES[i].commander)
                        .unwrap()
                        .colors
                        .contains(c)
                })
            })
            .collect();
        col().flex_1().min_h_0().child(
            col()
                .id("discover-scroll")
                .size_full()
                .overflow_y_scroll()
                .items_center()
                .child(
                    col()
                        .flex_none()
                        .w_full()
                        .max_w(px(1520.))
                        .px(px(if wide { 44. } else { 28. }))
                        .py(px(28.))
                        .child(self.hero(cx))
                        .child(
                            row()
                                .mt(px(26.))
                                .mb(px(16.))
                                .gap_3()
                                .child(serif(28.).child("Recommended decks"))
                                .child(space())
                                .when(wide, |d| d.child(self.market_toggle(false, cx)))
                                .child(sub().child("Color identity"))
                                .child(self.filters(cx)),
                        )
                        .child(self.deck_grid(&recipes, true, wide, cx))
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
                        ),
                ),
        )
    }

    fn deck_grid(
        &self,
        indices: &[usize],
        recipes: bool,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let cols = if wide { 3 } else { 2 };
        col()
            .gap(px(20.))
            .children(indices.chunks(cols).map(|line| {
                row()
                    .w_full()
                    .items_start()
                    .gap(px(20.))
                    .children(line.iter().map(|&i| {
                        let deck;
                        let (name, leader, tag, art) = if recipes {
                            let r = &RECIPES[i];
                            (r.title, r.commander, r.archetype.to_string(), Some(i))
                        } else {
                            deck = &self.decks[i];
                            (
                                deck.name.as_str(),
                                deck.commander.as_str(),
                                format!("{} / 100 cards", deck.count()),
                                RECIPES.iter().position(|r| r.commander == deck.commander),
                            )
                        };
                        let cost = if recipes {
                            cards::total_label(
                                &Deck {
                                    currency: self.market,
                                    ..RECIPES[i].deck()
                                },
                                &self.catalog,
                            )
                        } else {
                            cards::total_label(&self.decks[i], &self.catalog)
                        };
                        let colors = self.catalog.get(leader).map_or("", |c| c.colors.as_str());
                        let title = if leader.is_empty() {
                            "Choose a commander"
                        } else {
                            leader
                        };
                        let art = art.unwrap_or_else(|| match colors.chars().next() {
                            Some('G') => 4,
                            Some('U') => 1,
                            Some('B') => 2,
                            Some('W') => 3,
                            Some('R') => 0,
                            _ => 5,
                        });
                        let banner = div()
                            .relative()
                            .w_full()
                            .h(px(144.))
                            .flex_none()
                            .overflow_hidden()
                            .child(picture(cover(art)).rounded_t(px(10.)))
                            .child(div().absolute().inset_0().rounded_t(px(10.)).bg(
                                linear_gradient(
                                    0.,
                                    linear_color_stop(rgba(0x13151c99), 0.),
                                    linear_color_stop(rgba(0x13151c00), 0.40),
                                ),
                            ))
                            .child(
                                row()
                                    .absolute()
                                    .left(px(14.))
                                    .right(px(14.))
                                    .bottom(px(12.))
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
                            .child(banner)
                            .child(
                                row()
                                    .px_4()
                                    .h(px(80.))
                                    .gap_2()
                                    .child(
                                        col()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_1()
                                            .child(serif(22.).truncate().child(name.to_owned()))
                                            .child(sub().truncate().child(title.to_owned())),
                                    )
                                    .child(sub().text_color(rgb(GOLD)).child(cost))
                                    .child(icon("chevron-right", 19., GOLD)),
                            )
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if recipes {
                                    s.dialog = Some(Dialog::Preview(i));
                                    cx.notify();
                                } else {
                                    s.go(Page::Edit(i), w, cx);
                                }
                            }))
                    }))
                    .children((line.len()..cols).map(|_| space()))
            }))
    }

    pub(super) fn collection(&self, wide: bool, cx: &mut Context<Self>) -> Div {
        let indices: Vec<_> = (0..self.decks.len()).collect();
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
                        button("import", "Import from clipboard", "copy", false).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.message = None;
                                s.dialog = Some(Dialog::Import);
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .when(indices.is_empty(), |d| {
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
            .when(!indices.is_empty(), |d| {
                d.child(
                    div()
                        .id("saved-scroll")
                        .flex_1()
                        .overflow_y_scroll()
                        .child(self.deck_grid(&indices, false, wide, cx)),
                )
            })
    }
}
