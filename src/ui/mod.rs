mod discover;
mod editor;
mod overlays;
mod style;

use crate::{
    catalog::{Card, Catalog},
    deck::{Deck, Suggestion},
    library,
    recommended::RECIPES,
};
use gpui::{prelude::*, *};
use gpui_component::input::{Input, InputEvent, InputState};
use std::sync::Arc;
use style::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Discover,
    Decks,
    Library,
    Edit(usize),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pane {
    Search,
    Picks,
    Stats,
    Commander,
}

enum Dialog {
    Name {
        commander: Option<String>,
        rename: bool,
    },
    Remove(usize),
    Preview(usize),
    Card(String),
    Swap(String),
    Import,
    About,
}

pub struct Builder {
    catalog: Catalog,
    decks: Vec<Deck>,
    page: Page,
    pane: Pane,
    dialog: Option<Dialog>,
    previous: Vec<Deck>,
    picks: Vec<Suggestion>,
    featured: usize,
    color: Option<char>,
    leaders_only: bool,
    query: Entity<InputState>,
    title: Entity<InputState>,
    batch: usize,
    results_scroll: ScrollHandle,
    message: Option<String>,
    save_error: Option<String>,
    card_image: Option<Arc<Image>>,
    loading: bool,
    focus: FocusHandle,
}

impl Builder {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search by name, type or rules text")
        });
        let title = cx.new(|cx| InputState::new(window, cx).placeholder("Deck name"));
        cx.subscribe(&query, |this, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.reset_results();
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&title, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.confirm_name(window, cx);
                cx.notify();
            }
        })
        .detach();
        let (decks, save_error) = match library::load() {
            Ok(decks) => (decks, None),
            Err(e) => (Vec::new(), Some(e.to_string())),
        };
        Self {
            catalog: Catalog::load(),
            decks,
            page: Page::Discover,
            pane: Pane::Search,
            dialog: None,
            previous: vec![],
            picks: vec![],
            featured: 0,
            color: None,
            leaders_only: false,
            query,
            title,
            batch: 0,
            results_scroll: ScrollHandle::new(),
            message: None,
            save_error,
            card_image: None,
            loading: false,
            focus: cx.focus_handle(),
        }
    }

    fn reset_results(&mut self) {
        self.batch = 0;
        self.results_scroll.set_offset(point(px(0.), px(0.)));
    }

    fn clear_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_results();
        self.color = None;
        self.leaders_only = false;
        self.query
            .update(cx, |field, cx| field.set_value("", window, cx));
    }

    fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.dialog = None;
        self.message = None;
        self.previous.clear();
        self.clear_query(window, cx);
        window.focus(&self.focus);
        if let Page::Edit(i) = page {
            let deck = &self.decks[i];
            self.pane = if deck.commander.is_empty() {
                Pane::Commander
            } else {
                Pane::Picks
            };
            self.picks = deck.suggestions(&self.catalog);
        }
        cx.notify();
    }

    fn save(&mut self) {
        self.save_error = library::save(&self.decks).err().map(|e| format!("{e:#}"));
    }

    fn create(&mut self, mut deck: Deck, window: &mut Window, cx: &mut Context<Self>) {
        let original = deck.name.clone();
        let mut suffix = 2;
        while self.decks.iter().any(|d| d.name == deck.name) {
            deck.name = format!("{original} ({suffix})");
            suffix += 1;
        }
        self.decks.insert(0, deck);
        self.save();
        self.go(Page::Edit(0), window, cx);
    }

    fn name_dialog(
        &mut self,
        commander: Option<String>,
        rename: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = match self.page {
            Page::Edit(i) if rename => self.decks[i].name.clone(),
            _ => commander.clone().unwrap_or_default(),
        };
        self.dialog = Some(Dialog::Name { commander, rename });
        self.message = None;
        self.title.update(cx, |field, cx| {
            field.set_value(name, window, cx);
            field.focus(window, cx);
        });
        cx.notify();
    }

    fn confirm_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Name { commander, rename }) = &self.dialog else {
            return;
        };
        let name = self.title.read(cx).value().trim().to_string();
        if name.is_empty() || name.chars().count() > 80 {
            self.message = Some("Enter a deck name between 1 and 80 characters.".into());
            return;
        }
        if *rename {
            self.edit(|deck, _| {
                deck.name = name;
                Ok(())
            });
            self.dialog = None;
            window.focus(&self.focus);
        } else {
            self.create(
                Deck {
                    name,
                    commander: commander.clone().unwrap_or_default(),
                    ..Deck::default()
                },
                window,
                cx,
            );
        }
    }

    fn edit(&mut self, change: impl FnOnce(&mut Deck, &Catalog) -> Result<(), String>) {
        let Page::Edit(i) = self.page else { return };
        let mut next = self.decks[i].clone();
        if let Err(e) = change(&mut next, &self.catalog) {
            self.message = Some(e);
            return;
        }
        self.message = None;
        self.previous
            .push(std::mem::replace(&mut self.decks[i], next));
        if self.previous.len() > 50 {
            self.previous.remove(0);
        }
        self.picks = self.decks[i].suggestions(&self.catalog);
        self.save();
    }

    fn add(&mut self, name: &str) {
        self.edit(|deck, cat| deck.add(cat.get(name).ok_or("Unknown card.")?, cat));
    }

    fn choose(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(|deck, _| {
            deck.remove(&name);
            deck.commander = name;
            Ok(())
        });
        self.clear_query(window, cx);
        self.pane = Pane::Picks;
        self.dialog = None;
        window.focus(&self.focus);
    }

    fn swap_dialog(&mut self, incoming: String, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = Some(Dialog::Swap(incoming));
        self.message = None;
        window.focus(&self.focus);
        cx.notify();
    }

    fn inspect(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.catalog.get(&name) else {
            return;
        };
        let id = card.image_id.clone();
        self.dialog = Some(Dialog::Card(name.clone()));
        self.card_image = None;
        self.message = None;
        window.focus(&self.focus);
        self.loading = !id.is_empty();
        if self.loading {
            let task = cx
                .background_executor()
                .spawn(async move { fetch_image(&id) });
            cx.spawn(async move |this, cx| {
                let image = task.await;
                let _ = this.update(cx, |this, cx| {
                    if matches!(&this.dialog,Some(Dialog::Card(current)) if *current==name) {
                        this.card_image = image;
                        this.loading = false;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        self.card_image = None;
        self.message = None;
        window.focus(&self.focus);
        cx.notify();
    }

    fn nav(&self, cx: &mut Context<Self>) -> Div {
        let mut bar = row()
            .h(px(72.))
            .flex_none()
            .px(px(36.))
            .gap(px(30.))
            .bg(rgb(BAR))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .id("home")
                    .cursor_pointer()
                    .gap_3()
                    .mr_6()
                    .child(icon("crest", 36., GOLD))
                    .child(serif(25.).child("Ludgic Builder"))
                    .on_click(cx.listener(|s, _, w, cx| s.go(Page::Discover, w, cx))),
            );
        for (page, image, text) in [
            (Page::Discover, "compass", "Discover"),
            (Page::Decks, "cards", "My decks"),
            (Page::Library, "book-open", "Card library"),
        ] {
            let active =
                self.page == page || (page == Page::Decks && matches!(self.page, Page::Edit(_)));
            let color = if active { GOLD } else { MUTED };
            bar = bar.child(
                row()
                    .id(text)
                    .h_full()
                    .gap_2()
                    .cursor_pointer()
                    .text_color(rgb(color))
                    .font_weight(FontWeight::SEMIBOLD)
                    .border_b_2()
                    .border_color(if active { rgb(GOLD) } else { rgb(BAR) })
                    .hover(|d| d.text_color(rgb(TEXT)))
                    .child(icon(image, 18., color))
                    .child(text)
                    .on_click(cx.listener(move |s, _, w, cx| s.go(page, w, cx))),
            );
        }
        bar.child(space()).child(
            button("new", "New deck", "plus", true)
                .on_click(cx.listener(|s, _, w, cx| s.name_dialog(None, false, w, cx))),
        )
    }

    fn notice(&self, text: String, cx: &mut Context<Self>) -> Div {
        row()
            .gap_3()
            .px_4()
            .py_2()
            .bg(rgb(0x392f24))
            .rounded_md()
            .child(icon("info", 16., GOLD))
            .child(div().flex_1().text_size(px(13.)).child(text))
            .child(
                tool("dismiss", "close").on_click(cx.listener(|s, _, _, cx| {
                    s.message = None;
                    cx.notify();
                })),
            )
    }
}

fn fetch_image(id: &str) -> Option<Arc<Image>> {
    if id.len() != 36 || !id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
        return None;
    }
    let url = format!(
        "https://cards.scryfall.io/normal/front/{}/{}/{id}.jpg",
        &id[0..1],
        &id[1..2]
    );
    let bytes = ureq::get(&url)
        .header("User-Agent", "LudgicBuilder/0.1")
        .config()
        .timeout_global(Some(std::time::Duration::from_secs(8)))
        .build()
        .call()
        .ok()?
        .body_mut()
        .with_config()
        .limit(2_000_000)
        .read_to_vec()
        .ok()?;
    bytes
        .starts_with(&[0xff, 0xd8])
        .then(|| Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)))
}

impl Render for Builder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wide = window.viewport_size().width >= px(1050.);
        let body = match self.page {
            Page::Discover => self.discover(wide, cx),
            Page::Decks => self.collection(wide, cx),
            Page::Library => self.library(cx),
            Page::Edit(i) => self.editor(i, cx),
        };
        col()
            .relative()
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .text_size(px(14.))
            .line_height(px(20.))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    s.close(w, cx);
                }
            }))
            .child(self.nav(cx))
            .when_some(self.save_error.clone(), |d, e| {
                d.child(
                    div()
                        .flex_none()
                        .px_6()
                        .py_2()
                        .bg(rgb(0x532c28))
                        .child(format!("Changes are unsaved. {e}")),
                )
            })
            .when(self.dialog.is_none(), |d| {
                d.when_some(self.message.clone(), |d, m| d.child(self.notice(m, cx)))
            })
            .child(body)
            .when_some(self.dialog.as_ref(), |d, dialog| {
                d.child(self.overlay(dialog, window, cx))
            })
    }
}
