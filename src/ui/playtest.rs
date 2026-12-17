//! An isolated practice run. Match actions never go through the deck editor.
use super::*;

mod session;

pub(super) use session::Playtest;
use session::{Action, HAND_SIZE, Phase, Zone};

impl Zone {
    fn title(self) -> &'static str {
        match self {
            Self::Hand => "Hand",
            Self::Table => "Table",
            Self::Graveyard => "Graveyard",
            Self::Exile => "Exile",
            Self::Command => "Command",
            Self::Library => "Library",
        }
    }
}

fn action_button(
    title: &'static str,
    action: Action,
    primary: bool,
    cx: &mut Context<Builder>,
) -> Stateful<Div> {
    button(title, title, "", primary)
        .h(px(32.))
        .px_3()
        .on_click(cx.listener(move |s, _, _, cx| s.practice_action(action, cx)))
}

impl Builder {
    pub(super) fn start_playtest(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let deck = &self.decks[i];
        let make = || -> Result<Playtest, String> {
            // Validate the copy count before expanding a hand-edited save.
            if deck.count() > 100 {
                return Err("Reduce the deck to 100 cards or fewer before playtesting.".into());
            }
            let resolve = |name: &str| {
                self.catalog
                    .get(name)
                    .map(|c| c.name.clone())
                    .ok_or_else(|| {
                        format!(
                            "Replace {name} before playtesting. It is missing from this catalog."
                        )
                    })
            };
            let commander = (!deck.commander.is_empty())
                .then(|| resolve(&deck.commander))
                .transpose()?;
            let mut cards = Vec::new();
            for (name, &count) in &deck.cards {
                cards.extend(std::iter::repeat_n(resolve(name)?, count as usize));
            }
            Playtest::new(deck.name.clone(), commander, cards).map_err(str::to_owned)
        };
        let result = make();
        self.return_to = None;
        self.message = None;
        self.dialog = match result {
            Ok(game) => Some(Dialog::Playtest(Box::new(game))),
            Err(error) => {
                self.message = Some(error);
                None
            }
        };
        w.focus(&self.focus);
        cx.notify();
    }

    fn practice_action(&mut self, action: Action, cx: &mut Context<Self>) {
        if let Some(Dialog::Playtest(game)) = &mut self.dialog {
            game.apply(action);
            cx.notify();
        }
    }

    pub(super) fn playtest_view(
        &self,
        game: &Playtest,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let board = &game.board;
        let zone = board.focus;
        let ids = board.zone(zone);
        // The normal first draw should keep the entire hand on screen.
        let columns = if matches!(zone, Zone::Hand | Zone::Table) && ids.len() <= 9 {
            ids.len().max(HAND_SIZE)
        } else {
            HAND_SIZE
        };
        let start = board.index / columns * columns;
        let width = ((774. - 10. * (columns - 1) as f32) / columns as f32).floor();
        let header = row()
            .flex_none()
            .h(px(36.))
            .gap_3()
            .child(serif(27.).child("Playtest"))
            .child(
                sub()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(game.title.clone()),
            )
            .when(board.phase == Phase::Playing, |d| {
                d.child(
                    row()
                        .gap_1()
                        .child(sub().child("Life"))
                        .child(tool("lose-life", "minus").on_click(
                            cx.listener(|s, _, _, cx| s.practice_action(Action::Life(-1), cx)),
                        ))
                        .child(
                            div()
                                .text_color(rgb(TEXT))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(board.life.to_string()),
                        )
                        .child(tool("gain-life", "plus").on_click(
                            cx.listener(|s, _, _, cx| s.practice_action(Action::Life(1), cx)),
                        )),
                )
            })
            .child(
                action_button("Undo", Action::Undo, false, cx)
                    .when(!game.can_undo(), |d| d.opacity(0.42).cursor_default()),
            )
            .child(action_button("Reset", Action::Reset, false, cx));
        let nav = row()
            .gap_1()
            .h(px(34.))
            .flex_none()
            .children(Zone::ALL.map(|to| {
                let count = board.zone(to).len();
                let enabled =
                    to == Zone::Hand || to == Zone::Command || board.phase == Phase::Playing;
                tab(("test-zone", to as usize), to.title(), zone == to)
                    .px_2()
                    .gap_1()
                    .child(count.to_string())
                    .when(!enabled, |d| d.opacity(0.57).cursor_default())
                    .when(enabled, |d| {
                        d.on_click(
                            cx.listener(move |s, _, _, cx| s.practice_action(Action::View(to), cx)),
                        )
                    })
            }))
            .child(space())
            .when(ids.len() > columns, |d| {
                d.child(
                    tool("earlier", "chevron-left")
                        .when(start == 0, |d| d.opacity(0.3).cursor_default())
                        .when(start > 0, |d| {
                            d.on_click(cx.listener(move |s, _, _, cx| {
                                s.practice_action(Action::Select(start - columns), cx)
                            }))
                        }),
                )
                .child(sub().child(format!(
                    "{}–{} of {}",
                    start + 1,
                    (start + columns).min(ids.len()),
                    ids.len()
                )))
                .child(
                    tool("later", "chevron-right")
                        .when(start + columns >= ids.len(), |d| {
                            d.opacity(0.3).cursor_default()
                        })
                        .when(start + columns < ids.len(), |d| {
                            d.on_click(cx.listener(move |s, _, _, cx| {
                                s.practice_action(Action::Select(start + columns), cx)
                            }))
                        }),
                )
            });

        let hand = row()
            .gap(px(10.))
            .h(px(164.))
            .flex_none()
            .children(
                ids.iter()
                    .enumerate()
                    .skip(start)
                    .take(columns)
                    .map(|(index, &id)| {
                        let card = self
                            .catalog
                            .get(&game.names[id])
                            .expect("resolved playtest card");
                        let selected = index == board.index;
                        let tapped = board.tapped.contains(&id);
                        let key = format!("test-piece-{id}");
                        let hover = self.motion.hover(&key);
                        let piece = col()
                            .relative()
                            .top(px(-3. * hover))
                            .items_center()
                            .p(px(2.))
                            .w(px(width))
                            .gap_1()
                            .rounded(px(7.))
                            .border_1()
                            .border_color(if selected { rgb(GOLD) } else { rgb(LINE) })
                            .bg(if selected { rgb(0x39312b) } else { rgb(PANEL) })
                            .child(
                                self.scan(card, false, false, width - 6., cx)
                                    .when(tapped, |s| s.opacity(0.48)),
                            )
                            .when(tapped, |d| {
                                d.child(
                                    pill("Tapped")
                                        .absolute()
                                        .top(px(0.55 * width))
                                        .text_color(rgb(GOLD)),
                                )
                            })
                            .when(game.commander == Some(id), |d| {
                                d.child(
                                    row()
                                        .absolute()
                                        .right_1()
                                        .top_1()
                                        .p_1()
                                        .rounded_md()
                                        .bg(rgb(BAR))
                                        .child(icon("crown", 15., GOLD)),
                                )
                            })
                            .child(
                                sub()
                                    .w_full()
                                    .text_center()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(rgb(if selected { GOLD } else { TEXT }))
                                    .child(card.name.clone()),
                            );
                        let piece = if game.drawn == Some(id) && !self.motion.reduced() {
                            piece
                                .with_animation(
                                    ("drawn-card", id),
                                    Animation::new(std::time::Duration::from_millis(170))
                                        .with_easing(|t| 1. - (1. - t).powi(3)),
                                    |d, t| d.left(px(8. * (1. - t))).opacity(0.45 + 0.55 * t),
                                )
                                .into_any_element()
                        } else {
                            piece.into_any_element()
                        };
                        col()
                            .id(("playtest-card", id))
                            .w(px(width))
                            .flex_none()
                            .cursor_pointer()
                            .on_hover(cx.listener(move |s, over, _, cx| {
                                s.motion.highlight(&key, *over);
                                cx.notify();
                            }))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.practice_action(Action::Select(index), cx)
                            }))
                            .child(piece)
                    }),
            )
            .when(ids.is_empty(), |d| {
                let message = match zone {
                    Zone::Table => {
                        "Select a card in your hand or command zone and choose Table to play it."
                    }
                    Zone::Hand => "Draw a card or move one here from another zone.",
                    Zone::Library => "Your library is empty.",
                    Zone::Command => "No commander in the command zone.",
                    Zone::Graveyard => "Your graveyard is empty.",
                    Zone::Exile => "No cards in exile.",
                };
                d.justify_center()
                    .rounded_lg()
                    .bg(rgb(BG))
                    .child(sub().child(message))
            });
        col()
            .h(height.min(px(608.)))
            .gap(px(10.))
            .child(header)
            .child(nav)
            .child(hand)
            .child(self.practice_details(game, height, cx))
            .child(divider())
            .child(self.practice_controls(game, cx))
    }

    fn practice_details(&self, game: &Playtest, height: Pixels, cx: &mut Context<Self>) -> Div {
        let b = &game.board;
        let body = col()
            .flex_1()
            .min_h_0()
            .gap_1()
            .rounded_lg()
            .px_3()
            .py_2()
            .bg(rgb(PANEL));
        let Some(id) = b.selected() else {
            return body
                .items_center()
                .justify_center()
                .child(sub().child("Choose another zone to view its cards."));
        };
        let card = self
            .catalog
            .get(&game.names[id])
            .expect("resolved playtest card");
        let inspect = card.name.clone();
        let playing = b.phase == Phase::Playing;
        let top = row()
            .flex_none()
            .gap_2()
            .child(
                serif(20.)
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(card.name.clone()),
            )
            .when(b.focus == Zone::Library, |d| {
                d.child(pill(if b.index == 0 {
                    "Top card".into()
                } else {
                    format!("Card {} from top", b.index + 1)
                }))
            })
            .child(cost(card))
            .child(
                tab("inspect-playtest", "Inspect", false)
                    .gap_1()
                    .h(px(29.))
                    .text_color(rgb(GOLD))
                    .child(icon("chevron-right", 14., GOLD))
                    .on_click(cx.listener(move |s, _, w, cx| s.inspect(inspect.clone(), w, cx))),
            );
        body.child(top)
            .child(sub().flex_none().truncate().child(card.type_line.clone()))
            .when(!playing || height >= px(485.), |d| {
                d.child(
                    col()
                        .id(("test-rules", id))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(
                            div()
                                .flex_none()
                                .line_height(px(20.))
                                .child(cards::description(card)),
                        ),
                )
            })
            .when(playing, |d| {
                d.child(
                    row()
                        .gap_1()
                        .flex_none()
                        .h(px(32.))
                        .when(b.focus == Zone::Table, |d| {
                            d.child(action_button(
                                if b.tapped.contains(&id) {
                                    "Untap"
                                } else {
                                    "Tap"
                                },
                                Action::Tap,
                                true,
                                cx,
                            ))
                        })
                        .child(sub().mx_1().child("Move to"))
                        .children(
                            [
                                Zone::Hand,
                                Zone::Table,
                                Zone::Graveyard,
                                Zone::Exile,
                                Zone::Command,
                            ]
                            .into_iter()
                            .filter(|&to| {
                                to != b.focus && (to != Zone::Command || game.commander == Some(id))
                            })
                            .map(|to| {
                                action_button(to.title(), Action::Move(to), to == Zone::Table, cx)
                                    .px_2()
                            }),
                        )
                        .child(
                            action_button("Library top", Action::Move(Zone::Library), false, cx)
                                .px_2(),
                        )
                        .child(action_button("Bottom", Action::Bottom, false, cx).px_2()),
                )
            })
    }

    fn practice_controls(&self, game: &Playtest, cx: &mut Context<Self>) -> Div {
        let b = &game.board;
        let hand = b.zone(Zone::Hand);
        let caption = |title: String, description: String| {
            col()
                .flex_1()
                .min_w_0()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(sub().truncate().child(description))
        };
        let controls = row().h(px(42.)).flex_none().gap_2();
        match b.phase {
            Phase::Opening(taken) => {
                let lands = hand
                    .iter()
                    .filter(|&&id| {
                        self.catalog
                            .get(&game.names[id])
                            .is_some_and(crate::deck::is_land)
                    })
                    .count();
                let detail = match taken {
                    0 => "Your first multiplayer mulligan is free.".to_string(),
                    1 => "Keep all seven or take another mulligan for six.".to_string(),
                    n => format!(
                        "After keeping, choose {} to put on the bottom of your library.",
                        n - 1
                    ),
                };
                controls
                    .child(caption(
                        format!(
                            "Opening hand   ·   {lands} land{}",
                            if lands == 1 { "" } else { "s" }
                        ),
                        detail,
                    ))
                    .when(taken <= HAND_SIZE, |d| {
                        d.child(action_button("Mulligan", Action::Mulligan, false, cx))
                    })
                    .child(action_button("Keep hand", Action::Keep, true, cx))
            }
            Phase::Bottom(due) => controls
                .child(caption(
                    format!("Choose {due} more card{}", if due == 1 { "" } else { "s" }),
                    "Select hand cards in draw order and put them on the bottom.".into(),
                ))
                .child(if b.focus == Zone::Hand {
                    action_button("Put on bottom", Action::Bottom, true, cx)
                } else {
                    action_button("View hand", Action::View(Zone::Hand), true, cx)
                }),
            Phase::Playing => {
                let empty = b.zone(Zone::Library).is_empty();
                let info = if empty {
                    "Library empty. A new turn only untaps the table."
                } else {
                    "A new turn untaps the table and draws one card."
                };
                controls
                    .child(caption(
                        if b.turn == 0 {
                            "Hand kept".into()
                        } else {
                            format!("Turn {}", b.turn)
                        },
                        info.into(),
                    ))
                    .child(
                        action_button("Shuffle library", Action::Shuffle, false, cx)
                            .when(b.zone(Zone::Library).len() < 2, |d| {
                                d.opacity(0.45).cursor_default()
                            }),
                    )
                    .child(
                        action_button("Draw", Action::Draw, false, cx)
                            .when(empty, |d| d.opacity(0.45).cursor_default()),
                    )
                    .child(action_button(
                        if b.turn == 0 {
                            "Start turn 1"
                        } else {
                            "Next turn"
                        },
                        Action::Advance,
                        true,
                        cx,
                    ))
            }
        }
    }
}
