use super::*;
use crate::{look::Look, theme::look};

const OPTION_HEIGHT: f32 = 58.;

fn swatch(look: Look) -> Div {
    let [light, deep] = look.swatch();
    div()
        .flex_none()
        .size(px(30.))
        .rounded(px(9.))
        .border_1()
        .border_color(fore(0x33))
        .bg(linear_gradient(
            135.,
            linear_color_stop(rgb(light), 0.),
            linear_color_stop(rgb(deep), 1.),
        ))
}

impl Manager {
    pub(super) fn settings_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        icon_button("settings", "\u{e713}", "Appearance settings", Surface::Bar)
            .aria_keyshortcuts("Control+Comma")
            .aria_expanded(self.settings.is_some())
            .on_click(cx.listener(|this, _, window, cx| {
                if this.settings.is_some() {
                    this.close_settings(window, cx);
                } else {
                    this.open_settings(window, cx);
                }
            }))
    }

    fn on_settings_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stroke = &event.keystroke;
        let modifiers = stroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let current = look().index();
        let last = Look::ALL.len() - 1;
        let target = match stroke.key.as_str() {
            "up" | "left" => Some(current.checked_sub(1).unwrap_or(last)),
            "down" | "right" => Some(if current == last { 0 } else { current + 1 }),
            "home" => Some(0),
            "end" => Some(last),
            "enter" | "space" => {
                self.close_settings(window, cx);
                None
            }
            _ => return,
        };
        if let Some(target) = target {
            if let Some(settings) = &self.settings {
                settings.scroll.scroll_to_item(target);
            }
            self.choose_look(Look::ALL[target], cx);
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn look_option(&self, look: Look, keyboard: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let chosen = look == theme::look();
        row()
            .id(("look", look.index()))
            .role(Role::RadioButton)
            .aria_label(format!("{}, {}", look.name(), look.summary()))
            .aria_toggled(if chosen {
                Toggled::True
            } else {
                Toggled::False
            })
            .h(px(OPTION_HEIGHT))
            .px(px(10.))
            .gap(px(12.))
            .rounded(px(12.))
            .cursor_pointer()
            .hover(|style| style.bg(hover_fill()))
            .when(chosen, |option| option.bg(selected_fill()))
            .when(chosen && keyboard, |option| {
                option.shadow(crate::theme::inset_ring())
            })
            .on_click(cx.listener(move |this, _, _, cx| this.choose_look(look, cx)))
            .child(swatch(look))
            .child(
                stack()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(look.name()),
                    )
                    .child(muted(look.summary()).truncate()),
            )
            .children(chosen.then(|| glyph("\u{e73e}").text_size(px(13.))))
    }

    pub(super) fn settings_view(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let keyboard = self.settings_focus.is_focused(window) && window.last_input_was_keyboard();
        let error = self
            .settings
            .as_ref()
            .and_then(|settings| settings.error.clone());
        let scroll = self
            .settings
            .as_ref()
            .map(|settings| settings.scroll.clone())
            .unwrap_or_default();
        let panel = self
            .panes
            .pane(20., Veil::Dialog)
            .w(px(372.))
            .max_w_full()
            .max_h_full()
            .flex()
            .flex_col()
            .gap_1()
            .p(px(10.))
            .shadow(crate::theme::lift())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                row()
                    .h(px(40.))
                    .pl(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Appearance"),
                    )
                    .child(
                        icon_button(
                            "close-settings",
                            "\u{e711}",
                            "Close settings",
                            Surface::Glass,
                        )
                        .on_click(
                            cx.listener(|this, _, window, cx| this.close_settings(window, cx)),
                        ),
                    ),
            )
            .child(
                stack()
                    .id("looks")
                    .role(Role::RadioGroup)
                    .aria_label("Appearance")
                    .track_focus(&self.settings_focus)
                    .tab_index(0)
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .rounded(px(12.))
                    .on_key_down(cx.listener(Self::on_settings_key))
                    .children(
                        Look::ALL
                            .into_iter()
                            .map(|look| self.look_option(look, keyboard, cx)),
                    ),
            )
            .children(error.map(|error| {
                row()
                    .gap_2()
                    .px(px(10.))
                    .py(px(6.))
                    .text_size(px(12.5))
                    .child(glyph("\u{e7ba}").text_size(px(12.)))
                    .child(div().min_w_0().child(error))
            }));
        row()
            .absolute()
            .top(px(BAR_HEIGHT))
            .left_0()
            .right_0()
            .bottom_0()
            .items_start()
            .justify_end()
            .p(px(16.))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_settings(window, cx)),
            )
            .child(panel)
    }
}
