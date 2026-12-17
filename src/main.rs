#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod autobuild;
mod catalog;
mod collection;
mod combos;
mod deck;
mod fit;
mod generate;
#[cfg(test)]
mod generation_tests;
mod library;
mod market;
mod meta;
mod pictures;
mod pricing;
mod query;
mod recommended;
#[cfg(test)]
mod regression;
mod starter_finder;
mod starters;
mod ui;
mod updates;

use std::borrow::Cow;

use gpui::*;
use gpui_component::{Root, Theme, ThemeMode};

static COVERS: &[(&str, &[u8])] = include!("../assets/art/manifest.rs");

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let data: &'static [u8] = match path {
            "icons/play.svg" => include_bytes!("../assets/icons/play.svg"),
            "icons/layers.svg" => include_bytes!("../assets/icons/layers.svg"),
            "icons/shopping-cart.svg" => include_bytes!("../assets/icons/shopping-cart.svg"),
            "icons/link.svg" => include_bytes!("../assets/icons/link.svg"),
            "icons/history.svg" => include_bytes!("../assets/icons/history.svg"),
            "icons/trash-2.svg" => include_bytes!("../assets/icons/trash-2.svg"),
            "icons/sliders-horizontal.svg" => {
                include_bytes!("../assets/icons/sliders-horizontal.svg")
            }
            "icons/crest.svg" => include_bytes!("../assets/icons/crest.svg"),
            "icons/compass.svg" => include_bytes!("../assets/icons/compass.svg"),
            "icons/cards.svg" => include_bytes!("../assets/icons/cards.svg"),
            "icons/crown.svg" => include_bytes!("../assets/icons/crown.svg"),
            "icons/W.svg" => include_bytes!("../assets/icons/W.svg"),
            "icons/U.svg" => include_bytes!("../assets/icons/U.svg"),
            "icons/B.svg" => include_bytes!("../assets/icons/B.svg"),
            "icons/R.svg" => include_bytes!("../assets/icons/R.svg"),
            "icons/G.svg" => include_bytes!("../assets/icons/G.svg"),
            path if path.starts_with("art/") => {
                return Ok(COVERS
                    .iter()
                    .find(|(id, _)| *id == &path[4..])
                    .map(|(_, bytes)| Cow::Borrowed(*bytes)));
            }
            _ => return gpui_component_assets::Assets.load(path),
        };
        Ok(Some(Cow::Borrowed(data)))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        gpui_component_assets::Assets.list(path)
    }
}

fn main() {
    Application::new().with_assets(Assets).run(|cx| {
        gpui_component::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        cx.text_system()
            .add_fonts(vec![Cow::Borrowed(include_bytes!(
                "../assets/fonts/Spectral-SemiBold.ttf"
            ))])
            .expect("embedded Spectral font");
        let mut initial = size(px(1280.), px(854.));
        if let Some(display) = cx.primary_display() {
            let screen = display.bounds().size;
            initial.width = initial.width.min(screen.width * 0.94);
            initial.height = initial.height.min(screen.height * 0.89);
        }
        let bounds = Bounds::centered(None, initial, cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(880.), px(590.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Ludgic Builder".into()),
                    ..Default::default()
                }),
                app_id: Some("ludgic-builder".into()),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| ui::Builder::new(window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            },
        )
        .expect("open Ludgic Builder window");
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
