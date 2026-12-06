use crate::look::Look;
use gpui::{prelude::*, *};
use std::sync::atomic::{AtomicUsize, Ordering};

pub const INK: u32 = 0x10151f;
pub const CHARCOAL: u32 = 0x1e1f24;
pub const TEXT: u32 = 0xeceef2;
pub const ICONS: &str = "Segoe MDL2 Assets";
pub const RADIUS: f32 = 12.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Smoked,
    Clear,
}

static LOOK: AtomicUsize = AtomicUsize::new(0);

pub fn adopt(look: Look) {
    LOOK.store(look.index(), Ordering::Relaxed);
}

pub fn look() -> Look {
    Look::ALL[LOOK.load(Ordering::Relaxed)]
}

fn clear_glass() -> bool {
    look().palette().glass.tone == Tone::Clear
}

pub fn legible(text: Div) -> Div {
    let alpha = look().palette().glass.halo;
    if alpha == 0 {
        return text;
    }
    text.rounded(px(10.)).shadow(vec![BoxShadow {
        color: if clear_glass() {
            white(alpha)
        } else {
            ink(alpha)
        }
        .into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(16.),
        spread_radius: px(3.),
        inset: false,
    }])
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Bar,
    Glass,
}

impl Surface {
    fn clear(self) -> bool {
        self == Self::Glass && clear_glass()
    }

    pub fn text(self) -> Rgba {
        if self.clear() { rgb(INK) } else { rgb(TEXT) }
    }

    pub fn field(self, focused: bool) -> (Rgba, Rgba) {
        match (self.clear(), focused) {
            (true, true) => (ink(0x8c), white(0xf7)),
            (true, false) => (ink(0x1f), white(0xb3)),
            (false, true) => (white(0x99), white(0x1a)),
            (false, false) => (white(0x24), white(0x0f)),
        }
    }

    pub fn field_hover(self) -> (Rgba, Rgba) {
        if self.clear() {
            (ink(0x33), white(0xd9))
        } else {
            (white(0x3d), white(0x14))
        }
    }

    pub fn fore(self, alpha: u8) -> Rgba {
        if self.clear() {
            ink(alpha)
        } else {
            white(alpha)
        }
    }
}

pub fn ink(alpha: u8) -> Rgba {
    rgba(INK << 8 | alpha as u32)
}

pub fn white(alpha: u8) -> Rgba {
    rgba(0xffffff00 | alpha as u32)
}

pub fn fore(alpha: u8) -> Rgba {
    Surface::Glass.fore(alpha)
}

pub fn text() -> Rgba {
    Surface::Glass.text()
}

pub fn inverse() -> Rgba {
    if clear_glass() {
        white(0xff)
    } else {
        rgb(CHARCOAL)
    }
}

pub fn hover_fill() -> Rgba {
    white(if clear_glass() { 0x66 } else { 0x14 })
}

pub fn selected_fill() -> Rgba {
    white(if clear_glass() { 0x99 } else { 0x1f })
}

pub fn plate() -> Rgba {
    if clear_glass() {
        white(0x99)
    } else {
        ink(0x9e)
    }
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

fn secondary(control: Stateful<Div>, surface: Surface) -> Stateful<Div> {
    if surface.clear() {
        control
            .bg(white(0xa6))
            .border_color(ink(0x1f))
            .text_color(rgb(INK))
            .hover(|style| style.bg(white(0xe6)))
            .active(|style| style.bg(white(0xf7)))
            .focus_visible(|style| style.border_2().border_color(ink(0xe6)))
    } else {
        control
            .bg(white(0x12))
            .border_color(white(0x1f))
            .text_color(rgb(TEXT))
            .hover(|style| style.bg(white(0x21)).border_color(white(0x33)))
            .active(|style| style.bg(white(0x30)))
            .focus_visible(|style| style.border_2().border_color(white(0xe6)))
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
    match (enabled, surface.clear()) {
        (true, true) => control
            .bg(rgb(INK))
            .border_color(rgb(INK))
            .text_color(white(0xff))
            .hover(|style| style.bg(rgb(0x283041)).border_color(rgb(0x283041)))
            .active(|style| style.bg(rgb(0x3a4356)).border_color(rgb(0x3a4356)))
            .focus_visible(|style| {
                style
                    .border_2()
                    .border_color(white(0xf2))
                    .shadow(ring(ink(0xe6), false))
            }),
        (true, false) => control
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
        (false, _) => control
            .bg(surface.fore(0x0f))
            .border_color(surface.fore(0x14))
            .text_color(surface.fore(0x6b))
            .cursor_default()
            .focus_visible(move |style| style.border_2().border_color(surface.fore(0x8c))),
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
    let clear = clear_glass();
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
            .bg(white(if clear { 0xf7 } else { 0xf2 }))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(if clear { INK } else { CHARCOAL }))
            .focus_visible(move |style| {
                if clear {
                    style.border_2().border_color(ink(0xe6))
                } else {
                    style
                        .border_2()
                        .border_color(rgb(CHARCOAL))
                        .shadow(ring(white(0xe6), false))
                }
            })
    } else {
        segment
            .text_color(fore(if clear { 0xc2 } else { 0xd1 }))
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
    match (on, clear_glass()) {
        (true, _) => track.bg(text()).justify_end().child(knob.bg(inverse())),
        (false, true) => track
            .bg(ink(0x2e))
            .justify_start()
            .child(knob.bg(white(0xff))),
        (false, false) => track
            .bg(white(0x29))
            .justify_start()
            .child(knob.bg(white(0xd9))),
    }
}
