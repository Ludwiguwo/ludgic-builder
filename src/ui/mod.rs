mod analysis;
mod budget;
mod cards;
mod collection;
mod combos;
mod discover;
mod editor;
mod generator;
mod motion;
mod notebook;
mod optimize;
mod overlays;
mod playtest;
mod prices;
mod style;
mod toolbox;
pub(crate) mod versions;

use discover::{Preview, Shelf};

use crate::{
    catalog::{Card, Catalog},
    deck::{Deck, Suggestion},
    library,
    pictures::{Pictures, Size as PictureSize},
    pricing::{self, Currency},
    recommended::RECIPES,
};
use gpui::{prelude::*, *};
use gpui_component::input::{Input, InputEvent, InputState};
use std::cell::RefCell;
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
    Preview(Box<Preview>),
    Card(String),
    Swap(String),
    Budget(usize),
    Generate(generator::Generator),
    Fit {
        index: usize,
        started: std::time::Instant,
        swaps: Option<Vec<(String, String)>>,
    },
    Import,
    Toolbox(usize),
    SearchHelp,
    Playtest(Box<playtest::Playtest>),
    Inventory(Option<usize>),
    InventoryImport(Box<collection::ImportPreview>),
    Notebook(Box<notebook::Notebook>),
    Versions(Box<versions::Comparison>),
    Combos(usize),
    About,
}

pub struct Builder {
    catalog: Catalog,
    inventory: crate::collection::Inventory,
    inventory_query: Entity<InputState>,
    inventory_missing_only: bool,
    purchase_input: Entity<InputState>,
    offers: RefCell<Option<Vec<discover::Offer>>>,
    version_input: Entity<InputState>,
    combo_finder: RefCell<combos::Finder>,
    analysis: analysis::AnalysisState,
    search_cache: RefCell<Option<toolbox::SearchResult>>,
    owned_only: bool,
    grouping: editor::Group,
    discover_owned: bool,
    redo: Vec<Deck>,
    decks: Vec<Deck>,
    page: Page,
    pane: Pane,
    dialog: Option<Dialog>,
    closing: Option<Dialog>,
    motion: motion::Motion,
    previous: Vec<Deck>,
    picks: Vec<Suggestion>,
    featured: usize,
    shelf: Shelf,
    starter_input: Entity<InputState>,
    starter_style: Option<usize>,
    starter_matches: Vec<crate::starter_finder::Match>,
    starter_task: Option<Task<()>>,
    color: Option<char>,
    leaders_only: bool,
    query: Entity<InputState>,
    title: Entity<InputState>,
    batch: usize,
    results_scroll: UniformListScrollHandle,
    budget_input: Entity<InputState>,
    draft_currency: Currency,
    draft_purchase: bool,
    market: Currency,
    gallery: bool,
    card_back: bool,
    affordable: bool,
    return_to: Option<Dialog>,
    leader_input: Entity<InputState>,
    prices: crate::updates::Status,
    prices_persisted: bool,
    price_task: Option<Task<()>>,
    build_variant: usize,
    pictures: RefCell<Pictures>,
    message: Option<String>,
    save_error: Option<String>,
    focus: FocusHandle,
}

fn single_line(window: &mut Window, cx: &mut Context<InputState>) -> InputState {
    // Enter submits the form. Reject a second newline from IME dispatch,
    // including when a validation error leaves the field on screen.
    InputState::new(window, cx).validate(|text, _| !text.contains(['\n', '\r']))
}

impl Builder {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query =
            cx.new(|cx| single_line(window, cx).placeholder("Search by name, type or rules text"));
        let inventory_query =
            cx.new(|cx| single_line(window, cx).placeholder("Find a card by name"));
        let version_input = cx.new(|cx| single_line(window, cx).placeholder("Version name"));
        for input in [&inventory_query, &version_input] {
            cx.subscribe(input, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
        }
        let purchase_input = cx.new(|cx| single_line(window, cx).placeholder("No limit"));
        cx.subscribe(&purchase_input, |_, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let title = cx.new(|cx| single_line(window, cx).placeholder("Deck name"));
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
        let leader_input =
            cx.new(|cx| single_line(window, cx).placeholder("Find a commander by name"));
        cx.subscribe(&leader_input, |s, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                s.message = None;
                cx.notify();
            }
        })
        .detach();
        let starter_input = cx.new(|cx| single_line(window, cx).placeholder("No limit"));
        cx.subscribe(&starter_input, |s, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                s.refresh_starters(cx);
            }
        })
        .detach();
        let budget_input = cx.new(|cx| single_line(window, cx).placeholder("Amount"));
        cx.subscribe_in(&budget_input, window, |s, _, event, w, cx| {
            match event {
                InputEvent::PressEnter { .. } => match s.dialog {
                    Some(Dialog::Name { .. }) => s.confirm_name(w, cx),
                    Some(Dialog::Budget(_)) => s.confirm_budget(w, cx),
                    Some(Dialog::Generate(_)) => s.run_generator(w, cx),
                    _ => {}
                },
                InputEvent::Change => s.message = None,
                _ => {}
            }
            cx.notify();
        })
        .detach();
        let (decks, save_error) = match library::load() {
            Ok(decks) => (decks, None),
            Err(e) => (Vec::new(), Some(e.to_string())),
        };
        let mut builder = Self {
            catalog: crate::updates::initial(),
            inventory: crate::collection::Inventory::load(),
            inventory_query,
            inventory_missing_only: false,
            purchase_input,
            offers: Default::default(),
            version_input,
            combo_finder: Default::default(),
            analysis: Default::default(),
            search_cache: RefCell::new(None),
            owned_only: false,
            grouping: editor::Group::Type,
            discover_owned: false,
            redo: Vec::new(),
            leader_input,
            prices: crate::updates::Status::Checking,
            prices_persisted: true,
            price_task: None,
            build_variant: 0,
            decks,
            page: Page::Discover,
            pane: Pane::Search,
            dialog: None,
            closing: None,
            motion: motion::Motion::new(),
            previous: vec![],
            picks: vec![],
            featured: 0,
            shelf: Shelf::Recommended,
            starter_input,
            starter_style: None,
            starter_matches: Vec::new(),
            starter_task: None,
            color: None,
            leaders_only: false,
            query,
            title,
            batch: 0,
            results_scroll: UniformListScrollHandle::new(),
            budget_input,
            draft_currency: Currency::Eur,
            draft_purchase: false,
            market: Currency::Eur,
            gallery: true,
            card_back: false,
            affordable: false,
            return_to: None,
            pictures: RefCell::new(Pictures::new()),
            message: None,
            save_error,
            focus: cx.focus_handle(),
        };
        builder.read_motion_setting(cx);
        builder.schedule_prices(cx);
        builder
    }

    fn reset_results(&mut self) {
        self.batch = 0;
        self.search_cache.get_mut().take();
        self.offers.get_mut().take();
        self.results_scroll
            .scroll_to_item_strict(0, ScrollStrategy::Top);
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
        self.analysis = Default::default();
        self.owned_only = false;
        self.redo.clear();
        self.closing = None;
        self.return_to = None;
        self.affordable = false;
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
        self.draft_currency = self.market;
        self.budget_input
            .update(cx, |field, cx| field.set_value("", window, cx));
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
            let budget_cents = match pricing::parse_budget(&self.budget_input.read(cx).value()) {
                Ok(value) => value,
                Err(message) => {
                    self.message = Some(message);
                    return;
                }
            };
            self.create(
                Deck {
                    budget_cents,
                    currency: self.draft_currency,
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
        self.redo.clear();
        self.search_cache.get_mut().take();
        self.offers.get_mut().take();
        self.previous
            .push(std::mem::replace(&mut self.decks[i], next));
        if self.previous.len() > 50 {
            self.previous.remove(0);
        }
        self.picks = self.decks[i].suggestions(&self.catalog);
        if self.affordable {
            self.reset_results();
        }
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
        self.return_to = self.dialog.take().filter(|dialog| {
            matches!(
                dialog,
                Dialog::Preview(_)
                    | Dialog::Generate(_)
                    | Dialog::Playtest(_)
                    | Dialog::Inventory(_)
                    | Dialog::InventoryImport(_)
                    | Dialog::Notebook(_)
                    | Dialog::Versions(_)
                    | Dialog::Combos(_)
            )
        });
        self.dialog = Some(Dialog::Card(card.name.clone()));
        self.card_back = false;
        self.message = None;
        window.focus(&self.focus);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.return_to.is_none()
            && !self.motion.reduced()
            && matches!(
                self.dialog,
                Some(Dialog::Preview(_) | Dialog::Card(_) | Dialog::About | Dialog::Budget(_))
            )
        {
            self.closing = self.dialog.take();
        }
        self.search_cache.get_mut().take();
        self.offers.get_mut().take();
        self.dialog = self.return_to.take();
        self.message = None;
        window.focus(&self.focus);
        cx.notify();
    }

    fn nav(&self, wide: bool, cx: &mut Context<Self>) -> Div {
        let indicator = self.motion.underline();
        let mut bar = row()
            .relative()
            .h(px(72.))
            .flex_none()
            .px(px(if wide { 36. } else { 18. }))
            .gap(px(if wide { 26. } else { 15. }))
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
                    .when(wide, |d| d.child(serif(25.).child("Ludgic Builder")))
                    .on_click(cx.listener(|s, _, w, cx| s.go(Page::Discover, w, cx))),
            );
        for (index, (page, image, text)) in [
            (Page::Discover, "compass", "Discover"),
            (Page::Decks, "cards", "My decks"),
            (Page::Library, "book-open", "Card library"),
        ]
        .into_iter()
        .enumerate()
        {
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
                    .relative()
                    .pb(px(2.))
                    .child(indicator.anchor(index))
                    .hover(|d| d.text_color(rgb(TEXT)))
                    .child(icon(image, 18., color))
                    .child(text)
                    .on_click(cx.listener(move |s, _, w, cx| s.go(page, w, cx))),
            );
        }
        bar.child(indicator.line()).child(space()).child(
            row()
                .gap_3()
                .child(
                    tool("settings", "settings").on_click(cx.listener(|s, _, w, cx| {
                        s.dialog = Some(Dialog::About);
                        s.message = None;
                        w.focus(&s.focus);
                        cx.notify();
                    })),
                )
                .child(
                    button("new", "New deck", "plus", false)
                        .on_click(cx.listener(|s, _, w, cx| s.name_dialog(None, false, w, cx))),
                )
                .child(
                    button("generate", "Generate deck", "cards", true)
                        .on_click(cx.listener(|s, _, w, cx| s.open_generator(None, w, cx))),
                ),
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

impl Render for Builder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.advance_motion(window);
        let wide = window.viewport_size().width >= px(1100.);
        let body = match self.page {
            Page::Discover => self.discover(wide, cx),
            Page::Decks => self.collection(wide, cx),
            Page::Library => self.library(window, cx),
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
            .child(self.nav(wide, cx))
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
            .when_some(
                self.dialog.as_ref().or(self.closing.as_ref()),
                |d, dialog| {
                    d.child(self.overlay(dialog, window, cx))
                        .when(self.dialog.is_none(), |d| {
                            d.child(div().absolute().inset_0().occlude())
                        })
                },
            )
    }
}
