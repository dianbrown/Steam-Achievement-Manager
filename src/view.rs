use super::*;
use crate::{
    backdrop::Veil,
    theme::{
        Surface, button, charcoal_bar, fore, glyph, glyph_button, hover_fill, icon_button, ink,
        inverse, muted, plate, primary, row, selected_fill, stack, text, white,
    },
};

mod editor;
mod grid;
mod settings;

pub(crate) use grid::tiles_on_screen;

const BAR_HEIGHT: f32 = 52.;

fn window_controls(window: &Window) -> impl Iterator<Item = Stateful<Div>> {
    let maximized = window.is_maximized();
    [
        ("minimize", "Minimize", "\u{e921}", WindowControlArea::Min),
        (
            "maximize",
            if maximized { "Restore" } else { "Maximize" },
            if maximized { "\u{e923}" } else { "\u{e922}" },
            WindowControlArea::Max,
        ),
        ("close", "Close", "\u{e8bb}", WindowControlArea::Close),
    ]
    .into_iter()
    .map(|(id, name, code, area)| {
        row()
            .id(id)
            .role(Role::Button)
            .aria_label(name)
            .occlude()
            .window_control_area(area)
            .w(px(46.))
            .h_full()
            .flex_none()
            .justify_center()
            .hover(move |style| {
                if id == "close" {
                    style.bg(rgb(0xc42b1c)).text_color(white(0xff))
                } else {
                    style.bg(white(0x1a))
                }
            })
            .active(move |style| {
                if id == "close" {
                    style.bg(rgb(0xa52a1e)).text_color(white(0xff))
                } else {
                    style.bg(white(0x29))
                }
            })
            .child(glyph(code).text_size(px(10.)))
    })
}

fn drag_region() -> Div {
    row()
        .h_full()
        .min_w_0()
        .window_control_area(WindowControlArea::Drag)
}

pub(super) fn notice(
    title: impl Into<SharedString>,
    detail: Option<SharedString>,
    action: Option<Stateful<Div>>,
) -> Div {
    stack()
        .w(px(400.))
        .max_w_full()
        .p(px(28.))
        .items_center()
        .gap_2()
        .text_center()
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .children(detail.map(|detail| muted(detail).text_size(px(13.5))))
        .children(action.map(|action| div().mt_2().child(action)))
}

impl Manager {
    fn top_bar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let mut bar = charcoal_bar()
            .h(px(BAR_HEIGHT))
            .pl(px(14.))
            .gap_3()
            .border_b_1();
        let wordmark = drag_region().flex_none().pl(px(4.)).pr_2().child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::BOLD)
                .child("SAM"),
        );
        bar = match (&self.editor, self.dialog.is_some()) {
            (_, true) => bar.child(wordmark).child(drag_region().flex_1()),
            (None, false) => {
                let open_id = self.search_term.parse::<u32>().ok().filter(|&id| id > 0);
                let count = match (self.games.len(), self.search_term.is_empty()) {
                    (1, true) => "1 game".to_owned(),
                    (total, true) => format!("{total} games"),
                    (total, false) => format!("{} of {total}", self.visible.len()),
                };
                bar.child(wordmark)
                    .child(
                        div()
                            .flex_basis(px(560.))
                            .min_w(px(180.))
                            .child(self.search.clone()),
                    )
                    .children(open_id.map(|id| {
                        primary(
                            "open",
                            format!("Open App {id}"),
                            self.busy.is_none(),
                            Surface::Bar,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_search(cx);
                            if this.editor.is_some() {
                                window.focus(&this.list_focus, cx);
                            }
                        }))
                    }))
                    .child(drag_region().flex_1())
                    .when(!self.games.is_empty(), |bar| {
                        bar.child(drag_region().flex_none().child(muted(count)))
                    })
                    .child(
                        icon_button("refresh", "\u{e72c}", "Refresh library", Surface::Bar)
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                    )
                    .child(self.settings_button(cx))
                    .child(div().w(px(2.)))
            }
            (Some(editor), false) => bar
                .child(
                    glyph_button("library", "\u{e72b}", "Library", Surface::Bar)
                        .on_click(cx.listener(|this, _, window, cx| this.back(window, cx))),
                )
                .child(
                    drag_region()
                        .flex_1()
                        .min_w(px(120.))
                        .gap_3()
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(editor.game.name.clone()),
                        )
                        .when(f32::from(window.viewport_size().width) >= 860., |title| {
                            title.child(muted(format!("App {}", editor.game.id)).flex_none())
                        }),
                )
                .child(
                    div()
                        .flex_basis(px(300.))
                        .min_w(px(170.))
                        .child(self.search.clone()),
                )
                .child(self.settings_button(cx))
                .child(div().w(px(2.))),
        };
        bar.child(row().h_full().flex_none().children(window_controls(window)))
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let modifiers = stroke.modifiers;
        let plain = !modifiers.control && !modifiers.alt && !modifiers.platform;
        let in_search = self.search.focus_handle(cx).is_focused(window);
        let handled = match stroke.key.as_str() {
            "tab" if plain => {
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                true
            }
            "escape" => {
                if self.settings.is_some() {
                    self.close_settings(window, cx);
                } else if self.dialog.is_some() {
                    self.dismiss(window, cx);
                } else if !self.search.read(cx).text().is_empty() {
                    self.clear_search(cx);
                } else if self.editor.is_some() {
                    self.back(window, cx);
                }
                true
            }
            "," if modifiers.control && self.dialog.is_none() => {
                if self.settings.is_some() {
                    self.close_settings(window, cx);
                } else {
                    self.open_settings(window, cx);
                }
                true
            }
            "f" if modifiers.control && self.dialog.is_none() => {
                self.settings = None;
                window.focus(&self.search.focus_handle(cx), cx);
                true
            }
            "s" if modifiers.control => {
                self.save(cx);
                true
            }
            "f5" if self.editor.is_none() && self.dialog.is_none() => {
                self.refresh(cx);
                true
            }
            "down" if in_search && plain && !self.visible.is_empty() => {
                window.focus(&self.list_focus, cx);
                cx.notify();
                true
            }
            _ => false,
        };
        if handled {
            window.prevent_default();
            cx.stop_propagation();
        }
    }

    fn on_list_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let modifiers = stroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform || self.visible.is_empty() {
            return;
        }
        let columns = if self.editor.is_some() {
            1
        } else {
            self.columns.max(1)
        };
        let page = columns * if self.editor.is_some() { 8 } else { 3 };
        let last = self.visible.len() - 1;
        let cursor = self.cursor.min(last);
        let target = match stroke.key.as_str() {
            "up" if cursor < columns => {
                window.focus(&self.search.focus_handle(cx), cx);
                None
            }
            "up" => Some(cursor - columns),
            "down" => Some((cursor + columns).min(last)),
            "left" if columns > 1 => Some(cursor.saturating_sub(1)),
            "right" if columns > 1 => Some((cursor + 1).min(last)),
            "home" => Some(0),
            "end" => Some(last),
            "pageup" => Some(cursor.saturating_sub(page)),
            "pagedown" => Some((cursor + page).min(last)),
            "enter" | "space" => {
                let index = self.visible[cursor];
                self.activate(index, window, cx);
                None
            }
            _ => match stroke.key_char.as_deref() {
                Some(text) if !text.is_empty() && !text.chars().any(char::is_control) => {
                    let typed = format!("{}{text}", self.search.read(cx).text());
                    self.search
                        .update(cx, |field, cx| field.set_text(typed, cx));
                    window.focus(&self.search.focus_handle(cx), cx);
                    None
                }
                _ => return,
            },
        };
        if let Some(target) = target {
            self.select(target, cx);
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn dialog_view(&self, dialog: Dialog, cx: &mut Context<Self>) -> Div {
        let cancel = button("cancel", "Cancel")
            .on_click(cx.listener(|this, _, window, cx| this.dismiss(window, cx)));
        let mut card = self
            .panes
            .pane(20., Veil::Dialog)
            .w(px(440.))
            .max_w_full()
            .flex()
            .flex_col()
            .gap_3()
            .p(px(28.));
        let confirm = match dialog {
            Dialog::Stat(index) => {
                let entry = &self
                    .editor
                    .as_ref()
                    .expect("stat dialog has an editor")
                    .entries[index];
                let kind = match entry.value {
                    Value::Integer(_) => "Whole-number statistic",
                    _ => "Decimal statistic",
                };
                card = card
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if entry.name.is_empty() {
                                entry.key.clone()
                            } else {
                                entry.name.clone()
                            }),
                    )
                    .child(muted(format!(
                        "{kind}. Saved value {}.",
                        entry.value.display()
                    )))
                    .child(div().mt_1().flex().child(self.stat.clone()));
                if let Some(error) = &self.validation {
                    card = card.child(
                        row()
                            .gap_2()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(glyph("\u{e7ba}").text_size(px(13.)))
                            .child(error.clone()),
                    );
                }
                primary("stage", "Stage value", true, Surface::Glass)
                    .on_click(cx.listener(|this, _, window, cx| this.apply_stat(window, cx)))
            }
            Dialog::Close(_) | Dialog::Leave => {
                card = card
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Discard unsaved changes?"),
                    )
                    .child(muted("Your edits have not been saved to Steam.").text_size(px(13.5)));
                primary("discard", "Discard changes", true, Surface::Glass).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.library(window, cx);
                        if matches!(dialog, Dialog::Close(_)) {
                            window.remove_window();
                        }
                    },
                ))
            }
        };
        row().flex_1().justify_center().p_6().bg(ink(0x47)).child(
            card.id("dialog")
                .track_focus(&self.dialog_focus)
                .role(Role::Dialog)
                .child(
                    row()
                        .mt_2()
                        .justify_end()
                        .gap_2()
                        .child(cancel)
                        .child(confirm),
                ),
        )
    }
}

impl Render for Manager {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.panes.clear();
        let content = if let Some(dialog) = self.dialog {
            self.dialog_view(dialog, cx).into_any_element()
        } else if self.editor.is_some() {
            self.editor_view(window, cx).into_any_element()
        } else {
            self.library_view(window, cx).into_any_element()
        };
        let settings = self
            .settings
            .is_some()
            .then(|| self.settings_view(window, cx));
        div()
            .relative()
            .size_full()
            .font_family("Segoe UI")
            .text_size(px(14.))
            .text_color(text())
            .on_key_down(cx.listener(Self::on_key))
            .child(
                stack()
                    .relative()
                    .size_full()
                    .child(self.top_bar(window, cx))
                    .child(content),
            )
            .children(settings)
    }
}
