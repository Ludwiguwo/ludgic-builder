#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod autobuild;
mod catalog;
mod deck;
mod fit;
mod generate;
#[cfg(test)]
mod generation_tests;
mod library;
mod market;
mod pictures;
mod pricing;
mod recommended;
#[cfg(test)]
mod regression;
mod ui;
mod updates;

use std::borrow::Cow;

use gpui::*;
use gpui_component::{Root, Theme, ThemeMode};

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let data: &'static [u8] = match path {
            "icons/crest.svg" => include_bytes!("../assets/icons/crest.svg"),
            "icons/compass.svg" => include_bytes!("../assets/icons/compass.svg"),
            "icons/cards.svg" => include_bytes!("../assets/icons/cards.svg"),
            "icons/crown.svg" => include_bytes!("../assets/icons/crown.svg"),
            "icons/W.svg" => include_bytes!("../assets/icons/W.svg"),
            "icons/U.svg" => include_bytes!("../assets/icons/U.svg"),
            "icons/B.svg" => include_bytes!("../assets/icons/B.svg"),
            "icons/R.svg" => include_bytes!("../assets/icons/R.svg"),
            "icons/G.svg" => include_bytes!("../assets/icons/G.svg"),
            "art/featured.jpg" => include_bytes!("../assets/art/featured.jpg"),
            "art/0.jpg" => include_bytes!("../assets/art/0.jpg"),
            "art/1.jpg" => include_bytes!("../assets/art/1.jpg"),
            "art/2.jpg" => include_bytes!("../assets/art/2.jpg"),
            "art/3.jpg" => include_bytes!("../assets/art/3.jpg"),
            "art/4.jpg" => include_bytes!("../assets/art/4.jpg"),
            "art/5.jpg" => include_bytes!("../assets/art/5.jpg"),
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
