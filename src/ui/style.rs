use gpui::{prelude::*, *};

pub const BG: u32 = 0x101218;
pub const PANEL: u32 = 0x1c1f28;
pub const BAR: u32 = 0x161820;
pub const LINE: u32 = 0x343641;
pub const GLOW: u32 = 0x2a2d37;
pub const GOLD: u32 = 0xeec47c;
pub const INK: u32 = 0x21190e;
pub const TEXT: u32 = 0xf6f0e5;
pub const MUTED: u32 = 0xb1b1bc;
pub const GREEN: u32 = 0x85d4ae;
pub const RED: u32 = 0xff9f8c;

pub fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}
pub fn space() -> Div {
    div().flex_1()
}
pub fn serif(size: f32) -> Div {
    div()
        .font_family("Spectral")
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(size))
        .line_height(px(size * 1.24))
        .text_color(rgb(TEXT))
}
pub fn sub() -> Div {
    div()
        .text_size(px(13.))
        .line_height(px(19.))
        .text_color(rgb(MUTED))
}
pub fn label() -> Div {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(GOLD))
}
pub fn icon(name: &str, s: f32, color: u32) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(s))
        .flex_none()
        .text_color(rgb(color))
}
pub fn button(
    id: impl Into<ElementId>,
    title: &'static str,
    image: &'static str,
    primary: bool,
) -> Stateful<Div> {
    let fg = if primary { INK } else { TEXT };
    row()
        .id(id)
        .flex_none()
        .justify_center()
        .gap_2()
        .rounded(px(7.))
        .h(px(37.))
        .px_4()
        .text_color(rgb(fg))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .when(primary, |d| d.bg(rgb(GOLD)).hover(|d| d.bg(rgb(0xffda98))))
        .when(!primary, |d| {
            d.border_1()
                .border_color(rgb(LINE))
                .bg(rgb(PANEL))
                .hover(|d| d.bg(rgb(GLOW)).border_color(rgb(0x69616a)))
        })
        .cursor_pointer()
        .when(!image.is_empty(), |d| d.child(icon(image, 16., fg)))
        .child(title)
}
pub fn tool(id: impl Into<ElementId>, image: &str) -> Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .justify_center()
        .rounded_md()
        .size(px(29.))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(0x41444e)))
        .child(icon(image, 16., MUTED))
}
pub fn pill(text: impl Into<SharedString>) -> Div {
    div()
        .rounded(px(5.))
        .px_2()
        .py_1()
        .bg(rgba(0x11131bda))
        .text_color(rgb(TEXT))
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}
pub fn pip(symbol: &str, dim: f32) -> Div {
    let c = match symbol {
        "W" => 0xf7ebbd,
        "U" => 0x8bcaf2,
        "B" => 0xc1b8c5,
        "R" => 0xf39275,
        "G" => 0x80c399,
        _ => 0xcdc8c0,
    };
    let el = row()
        .size(px(dim))
        .justify_center()
        .flex_none()
        .rounded_full()
        .bg(rgb(c))
        .text_size(px(dim * 0.68))
        .line_height(px(dim))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0x19171c));
    if matches!(symbol, "W" | "U" | "B" | "R" | "G") {
        el.child(icon(symbol, dim * 0.8, 0x19171c))
    } else {
        el.when(symbol.len() >= 3, |d| d.text_size(px(dim * 0.43)))
            .child(symbol.to_string())
    }
}
pub fn mana(colors: &str, dim: f32) -> Div {
    row()
        .flex_none()
        .gap(px(4.))
        .children(colors.chars().map(|c| pip(&c.to_string(), dim)))
}
pub fn cost(card: &crate::catalog::Card) -> Div {
    row().flex_none().gap(px(2.)).children(
        card.mana_cost
            .split(" // ")
            .next()
            .unwrap_or_default()
            .split('}')
            .filter_map(|s| s.strip_prefix('{'))
            .take(11)
            .map(|s| pip(s, 17.)),
    )
}
pub fn cover(n: usize) -> String {
    format!("art/{n}.jpg")
}
pub fn picture(path: impl Into<ImageSource>) -> Img {
    img(path)
        .absolute()
        .inset_0()
        .size_full()
        .object_fit(ObjectFit::Cover)
}
pub fn panel() -> Div {
    col()
        .bg(rgb(BAR))
        .border_1()
        .border_color(rgb(LINE))
        .rounded(px(10.))
        .overflow_hidden()
}
pub fn divider() -> Div {
    div().flex_none().h_px().w_full().bg(rgb(LINE))
}
pub fn tab(id: impl Into<ElementId>, text: &'static str, active: bool) -> Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .justify_center()
        .cursor_pointer()
        .px_3()
        .h(px(35.))
        .rounded_md()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
        .text_color(rgb(if active { GOLD } else { MUTED }))
        .when(active, |d| d.bg(rgb(0x39312b)))
        .when(!active, |d| {
            d.hover(|d| d.bg(rgb(GLOW)).text_color(rgb(TEXT)))
        })
}
