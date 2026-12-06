use gpui::{prelude::*, *};

pub const INK: u32 = 0x10151f;
pub const CHARCOAL: u32 = 0x1e1f24;
pub const TEXT: u32 = 0xeceef2;
pub const ICONS: &str = "Segoe MDL2 Assets";
pub const RADIUS: f32 = 12.;

pub fn legible(text: Div) -> Div {
    text.rounded(px(10.)).shadow(vec![BoxShadow {
        color: ink(0x66).into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(16.),
        spread_radius: px(3.),
        inset: false,
    }])
}

pub fn field(focused: bool) -> (Rgba, Rgba) {
    if focused {
        (white(0x99), white(0x1a))
    } else {
        (white(0x24), white(0x0f))
    }
}

pub fn field_hover() -> (Rgba, Rgba) {
    (white(0x3d), white(0x14))
}

pub fn ink(alpha: u8) -> Rgba {
    rgba(INK << 8 | alpha as u32)
}

pub fn white(alpha: u8) -> Rgba {
    rgba(0xffffff00 | alpha as u32)
}

pub fn fore(alpha: u8) -> Rgba {
    white(alpha)
}

pub fn text() -> Rgba {
    rgb(TEXT)
}

pub fn inverse() -> Rgba {
    rgb(CHARCOAL)
}

pub fn hover_fill() -> Rgba {
    white(0x14)
}

pub fn selected_fill() -> Rgba {
    white(0x1f)
}

pub fn plate() -> Rgba {
    ink(0x9e)
}

pub fn charcoal_bar() -> Div {
    row()
        .flex_none()
        .bg(rgb(CHARCOAL))
        .border_color(rgb(0x34363d))
        .text_color(rgb(TEXT))
}

fn ring(color: Rgba, inset: bool) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: color.into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
        inset,
    }]
}

pub fn inset_ring() -> Vec<BoxShadow> {
    ring(fore(0xd9), true)
}

pub fn lift() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: ink(0x3d).into(),
        offset: point(px(0.), px(10.)),
        blur_radius: px(30.),
        spread_radius: px(-6.),
        inset: false,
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
        .opacity(0.8)
        .child(text.into())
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

fn secondary(control: Stateful<Div>) -> Stateful<Div> {
    control
        .bg(white(0x12))
        .border_color(white(0x1f))
        .text_color(rgb(TEXT))
        .hover(|style| style.bg(white(0x21)).border_color(white(0x33)))
        .active(|style| style.bg(white(0x30)))
        .focus_visible(|style| style.border_2().border_color(white(0xe6)))
}

pub fn button(id: impl Into<ElementId>, caption: impl Into<SharedString>) -> Stateful<Div> {
    let caption = caption.into();
    secondary(control(id, caption.clone())).child(caption)
}

pub fn glyph_button(
    id: impl Into<ElementId>,
    code: &'static str,
    caption: impl Into<SharedString>,
) -> Stateful<Div> {
    let caption = caption.into();
    secondary(control(id, caption.clone()))
        .pl(px(11.))
        .child(glyph(code).text_size(px(12.)))
        .child(caption)
}

pub fn primary(
    id: impl Into<ElementId>,
    caption: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    let caption = caption.into();
    let control = control(id, caption.clone()).child(caption);
    match enabled {
        true => control
            .bg(rgb(TEXT))
            .border_color(rgb(TEXT))
            .text_color(rgb(CHARCOAL))
            .hover(|style| style.bg(rgb(0xffffff)).border_color(rgb(0xffffff)))
            .active(|style| style.bg(rgb(0xd3d6dd)).border_color(rgb(0xd3d6dd)))
            .focus_visible(|style| {
                style
                    .border_2()
                    .border_color(rgb(CHARCOAL))
                    .shadow(ring(white(0xe6), false))
            }),
        false => control
            .bg(fore(0x0f))
            .border_color(fore(0x14))
            .text_color(fore(0x6b))
            .cursor_default()
            .focus_visible(move |style| style.border_2().border_color(fore(0x8c))),
    }
}

pub fn icon_button(
    id: impl Into<ElementId>,
    code: &'static str,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    secondary(control(id, label.into()))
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
        .child(caption)
        .child(
            div()
                .text_size(px(12.))
                .text_color(if selected { ink(0x99) } else { fore(0x99) })
                .child(count.to_string()),
        );
    if selected {
        segment
            .bg(white(0xf2))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(CHARCOAL))
            .focus_visible(move |style| {
                style
                    .border_2()
                    .border_color(rgb(CHARCOAL))
                    .shadow(ring(white(0xe6), false))
            })
    } else {
        segment
            .text_color(fore(0xd1))
            .hover(|style| style.bg(hover_fill()))
            .focus_visible(|style| style.border_2().border_color(fore(0xe6)))
    }
}

pub fn switch(on: bool) -> Div {
    let knob = div().size(px(18.)).rounded_full().shadow(vec![BoxShadow {
        color: ink(0x4d).into(),
        offset: point(px(0.), px(1.)),
        blur_radius: px(2.),
        spread_radius: px(0.),
        inset: false,
    }]);
    let track = div()
        .flex_none()
        .flex()
        .items_center()
        .w(px(40.))
        .h(px(22.))
        .p(px(2.))
        .rounded_full();
    match on {
        true => track.bg(text()).justify_end().child(knob.bg(inverse())),
        false => track
            .bg(white(0x29))
            .justify_start()
            .child(knob.bg(white(0xd9))),
    }
}
