use gpui::{prelude::*, *};

pub const INK: u32 = 0x10151f;
pub const CHARCOAL: u32 = 0x1e1f24;
pub const CHARCOAL_TEXT: u32 = 0xeceef2;
pub const ICONS: &str = "Segoe MDL2 Assets";
pub const RADIUS: f32 = 12.;

pub fn ink(alpha: u8) -> Rgba {
    rgba(INK << 8 | alpha as u32)
}

pub fn white(alpha: u8) -> Rgba {
    rgba(0xffffff00 | alpha as u32)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Glass,
    Charcoal,
}

impl Surface {
    pub fn text(self) -> Rgba {
        match self {
            Surface::Glass => rgb(INK),
            Surface::Charcoal => rgb(CHARCOAL_TEXT),
        }
    }

    pub fn tint(self, alpha: u8) -> Rgba {
        match self {
            Surface::Glass => ink(alpha),
            Surface::Charcoal => white(alpha),
        }
    }
}

pub fn charcoal_bar() -> Div {
    row()
        .flex_none()
        .bg(rgb(CHARCOAL))
        .border_color(rgb(0x34363d))
        .text_color(Surface::Charcoal.text())
}

fn focus_ring() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: white(0xe6).into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
        inset: false,
    }]
}

pub fn lift() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: ink(0x1f).into(),
        offset: point(px(0.), px(10.)),
        blur_radius: px(30.),
        spread_radius: px(-6.),
        inset: false,
    }]
}

pub fn inset_ring() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: ink(0xd9).into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
        inset: true,
    }]
}

pub fn row() -> Div {
    div().flex().items_center()
}

pub fn stack() -> Div {
    div().flex().flex_col()
}

pub fn glyph(code: &'static str) -> Div {
    div()
        .flex_none()
        .font_family(ICONS)
        .text_size(px(14.))
        .line_height(px(14.))
        .child(code)
}

pub fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .text_size(px(12.5))
        .text_color(ink(0xa6))
        .child(text.into())
}

pub fn glass(alpha: u8) -> Div {
    div().bg(white(alpha)).border_1().border_color(white(0xc7))
}

fn control(id: impl Into<ElementId>, label: SharedString) -> Stateful<Div> {
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .flex_none()
        .justify_center()
        .gap_2()
        .h(px(34.))
        .px(px(14.))
        .rounded(px(10.))
        .border_1()
        .text_size(px(13.5))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
}

fn secondary(control: Stateful<Div>, surface: Surface) -> Stateful<Div> {
    match surface {
        Surface::Glass => control
            .bg(white(0xa6))
            .border_color(ink(0x1f))
            .text_color(rgb(INK))
            .hover(|style| style.bg(white(0xe6)))
            .active(|style| style.bg(white(0xf7)))
            .focus_visible(|style| style.border_2().border_color(ink(0xe6))),
        Surface::Charcoal => control
            .bg(white(0x0f))
            .border_color(white(0x1a))
            .text_color(rgb(CHARCOAL_TEXT))
            .hover(|style| style.bg(white(0x1f)).border_color(white(0x2e)))
            .active(|style| style.bg(white(0x2e)))
            .focus_visible(|style| style.border_2().border_color(white(0xd9))),
    }
}

pub fn button(id: impl Into<ElementId>, caption: impl Into<SharedString>) -> Stateful<Div> {
    let caption = caption.into();
    secondary(control(id, caption.clone()), Surface::Glass).child(caption)
}

pub fn glyph_button(
    id: impl Into<ElementId>,
    code: &'static str,
    caption: impl Into<SharedString>,
    surface: Surface,
) -> Stateful<Div> {
    let caption = caption.into();
    secondary(control(id, caption.clone()), surface)
        .pl(px(11.))
        .child(glyph(code).text_size(px(12.)))
        .child(caption)
}

pub fn primary(
    id: impl Into<ElementId>,
    caption: impl Into<SharedString>,
    enabled: bool,
    surface: Surface,
) -> Stateful<Div> {
    let caption = caption.into();
    let control = control(id, caption.clone()).child(caption);
    match (surface, enabled) {
        (Surface::Glass, true) => control
            .bg(rgb(INK))
            .border_color(rgb(INK))
            .text_color(rgb(0xffffff))
            .hover(|style| style.bg(rgb(0x283041)))
            .active(|style| style.bg(rgb(0x3a4356)))
            .focus_visible(|style| style.border_2().border_color(ink(0xe6))),
        (Surface::Glass, false) => control
            .bg(ink(0x24))
            .border_color(ink(0x0f))
            .text_color(ink(0x80))
            .cursor_default()
            .focus_visible(|style| style.border_2().border_color(ink(0xe6))),
        (Surface::Charcoal, true) => control
            .bg(rgb(CHARCOAL_TEXT))
            .border_color(rgb(CHARCOAL_TEXT))
            .text_color(rgb(CHARCOAL))
            .hover(|style| style.bg(rgb(0xffffff)).border_color(rgb(0xffffff)))
            .active(|style| style.bg(rgb(0xd3d6dd)).border_color(rgb(0xd3d6dd)))
            .focus_visible(|style| {
                style
                    .border_2()
                    .border_color(rgb(CHARCOAL))
                    .shadow(focus_ring())
            }),
        (Surface::Charcoal, false) => control
            .bg(white(0x0f))
            .border_color(white(0x14))
            .text_color(white(0x6b))
            .cursor_default()
            .focus_visible(|style| style.border_2().border_color(white(0x8c))),
    }
}

pub fn icon_button(
    id: impl Into<ElementId>,
    code: &'static str,
    label: impl Into<SharedString>,
    surface: Surface,
) -> Stateful<Div> {
    secondary(control(id, label.into()), surface)
        .w(px(34.))
        .px_0()
        .child(glyph(code).text_size(px(13.)))
}

pub fn segment(
    id: impl Into<ElementId>,
    caption: impl Into<SharedString>,
    count: usize,
    selected: bool,
) -> Stateful<Div> {
    let caption = caption.into();
    let label = format!("{caption}, {count}");
    let segment = row()
        .id(id)
        .role(Role::Tab)
        .aria_label(label)
        .aria_selected(selected)
        .tab_index(0)
        .gap_2()
        .h(px(30.))
        .px(px(14.))
        .rounded(px(9.))
        .text_size(px(13.5))
        .cursor_pointer()
        .border_1()
        .border_color(white(0x00))
        .focus_visible(|style| style.border_2().border_color(ink(0xe6)))
        .child(caption)
        .child(
            div()
                .text_size(px(12.))
                .text_color(ink(if selected { 0x99 } else { 0x80 }))
                .child(count.to_string()),
        );
    if selected {
        segment
            .bg(white(0xf7))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(INK))
            .shadow(vec![BoxShadow {
                color: ink(0x1a).into(),
                offset: point(px(0.), px(1.)),
                blur_radius: px(3.),
                spread_radius: px(0.),
                inset: false,
            }])
    } else {
        segment
            .text_color(ink(0xb3))
            .hover(|style| style.bg(white(0x73)))
    }
}

pub fn switch(on: bool) -> Div {
    let track = div()
        .flex_none()
        .flex()
        .items_center()
        .w(px(40.))
        .h(px(22.))
        .p(px(2.))
        .rounded_full()
        .child(
            div()
                .size(px(18.))
                .rounded_full()
                .bg(rgb(0xffffff))
                .shadow(vec![BoxShadow {
                    color: ink(0x33).into(),
                    offset: point(px(0.), px(1.)),
                    blur_radius: px(2.),
                    spread_radius: px(0.),
                    inset: false,
                }]),
        );
    if on {
        track.bg(rgb(INK)).justify_end()
    } else {
        track.bg(ink(0x2e)).justify_start()
    }
}
