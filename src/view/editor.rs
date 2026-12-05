use super::*;
use crate::theme::{charcoal_bar, inset_ring, segment, switch};

const ROW_HEIGHT: f32 = 64.;

fn disc(value: &Value) -> Div {
    let base = row()
        .flex_none()
        .size(px(34.))
        .rounded_full()
        .justify_center();
    match value {
        Value::Achievement(true) => base
            .bg(rgb(INK))
            .text_color(white(0xff))
            .child(glyph("\u{e73e}").text_size(px(13.))),
        Value::Achievement(false) => base
            .border_1()
            .border_color(ink(0x38))
            .text_color(ink(0x8c))
            .child(glyph("\u{e72e}").text_size(px(12.))),
        _ => base
            .bg(ink(0x14))
            .text_color(ink(0xb3))
            .child(glyph("\u{e8ef}").text_size(px(13.))),
    }
}

fn pill(text: &'static str) -> Div {
    row()
        .flex_none()
        .h(px(22.))
        .px(px(9.))
        .rounded_full()
        .border_1()
        .border_color(ink(0x47))
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink(0xd9))
        .child(text)
}

impl Manager {
    pub(super) fn editor_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let height = f32::from(window.viewport_size().height);
        let banner = (height >= 600.).then(|| px(if height >= 760. { 164. } else { 116. }));
        stack()
            .flex_1()
            .min_h_0()
            .child(
                stack()
                    .flex_1()
                    .min_h_0()
                    .px(px(24.))
                    .py(px(16.))
                    .gap(px(14.))
                    .children(banner.and_then(|height| self.banner(height)))
                    .child(self.entries_panel(window, cx)),
            )
            .child(self.editor_footer(cx))
    }

    fn banner(&self, height: Pixels) -> Option<Div> {
        let frame = div()
            .relative()
            .flex_none()
            .w_full()
            .h(height)
            .rounded(px(16.));
        match &self.artwork {
            Artwork::Absent => None,
            Artwork::Loading => Some(frame.bg(white(0x2e))),
            Artwork::Shown(hero) => Some(
                frame
                    .shadow(lift())
                    .child(
                        img(hero.art.clone())
                            .absolute()
                            .inset_0()
                            .size_full()
                            .rounded(px(16.))
                            .object_fit(ObjectFit::Cover),
                    )
                    .children(hero.logo.clone().map(|logo| {
                        img(logo)
                            .absolute()
                            .left(px(28.))
                            .top(px(16.))
                            .w(relative(0.3))
                            .h(height - px(32.))
                            .object_fit(ObjectFit::Contain)
                    }))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(16.))
                            .border_1()
                            .border_color(white(0x59)),
                    ),
            ),
        }
    }

    fn entries_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let editor = self.editor.as_ref().expect("editor view has an editor");
        let achievements = editor
            .entries
            .iter()
            .filter(|entry| matches!(entry.value, Value::Achievement(_)))
            .count();
        let statistics = editor.entries.len() - achievements;
        let tab = editor.tab;
        let mut header = row().flex_none().h(px(58.)).px(px(12.)).gap_2().child(
            row()
                .id("tabs")
                .role(Role::TabList)
                .p(px(3.))
                .gap_1()
                .rounded(px(12.))
                .bg(ink(0x0f))
                .children(
                    [
                        (
                            "achievements",
                            "Achievements",
                            achievements,
                            Tab::Achievements,
                        ),
                        ("statistics", "Statistics", statistics, Tab::Statistics),
                    ]
                    .map(|(id, caption, count, target)| {
                        segment(id, caption, count, tab == target).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Some(editor) = &mut this.editor {
                                    editor.tab = target;
                                }
                                this.filter(cx);
                            },
                        ))
                    }),
                ),
        );
        header = header.child(div().flex_1());
        if tab == Tab::Achievements && !self.visible.is_empty() && self.busy.is_none() {
            let wide = f32::from(window.viewport_size().width) >= 880.;
            for (id, code, caption, target) in [
                ("lock-shown", "\u{e72e}", "Lock shown", Some(false)),
                ("unlock-shown", "\u{e785}", "Unlock shown", Some(true)),
                ("invert-shown", "\u{e8ab}", "Invert shown", None),
            ] {
                let control = if wide {
                    glyph_button(id, code, caption, Surface::Glass)
                } else {
                    icon_button(id, code, caption, Surface::Glass)
                };
                header = header.child(control.on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(editor) = &mut this.editor {
                        editor.stage_achievements(&this.visible, target);
                        this.message.clear();
                        cx.notify();
                    }
                })));
            }
        }
        let panel = glass(0xa6)
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .rounded(px(18.))
            .shadow(lift())
            .overflow_hidden()
            .child(header)
            .child(div().flex_none().h(px(1.)).mx(px(12.)).bg(ink(0x14)));
        let list = stack()
            .id("entries-list")
            .flex_1()
            .min_h_0()
            .track_focus(&self.list_focus)
            .role(Role::ListBox)
            .aria_label(match tab {
                Tab::Achievements => "Achievements",
                Tab::Statistics => "Statistics",
            })
            .on_key_down(cx.listener(Self::on_list_key));
        if self.visible.is_empty() {
            let (title, detail) = if let Some(busy) = self.busy {
                (busy.label(), None)
            } else if self.load_failed {
                (
                    "Could not load player data",
                    Some(self.message.clone().into()),
                )
            } else if !self.search_term.is_empty() {
                (
                    "No matching entries",
                    Some("Try another name or API key.".into()),
                )
            } else {
                ("No entries for this game", None)
            };
            let retry = self.load_failed.then(|| {
                button("retry", "Retry").on_click(cx.listener(|this, _, _, cx| {
                    if let Some(editor) = &this.editor {
                        this.open(editor.game.clone(), cx);
                    }
                }))
            });
            return panel.child(list.child(notice(title, detail, retry)));
        }
        panel.child(
            list.child(
                uniform_list(
                    "entries",
                    self.visible.len(),
                    cx.processor(|this, range: Range<usize>, window, cx| {
                        let keyboard =
                            this.list_focus.is_focused(window) && window.last_input_was_keyboard();
                        range
                            .map(|position| this.entry_row(position, keyboard, cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.list_scroll)
                .flex_1()
                .min_h_0()
                .p(px(6.)),
            ),
        )
    }

    fn entry_row(&self, position: usize, keyboard: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let editor = self.editor.as_ref().expect("entry rows need an editor");
        let index = self.visible[position];
        let entry = &editor.entries[index];
        let value = editor.value(index);
        let pending = editor.drafts.contains_key(&index);
        let selected = keyboard && position == self.cursor;
        let name = if entry.name.is_empty() {
            entry.key.clone()
        } else {
            entry.name.clone()
        };
        let detail = if entry.description.is_empty() {
            entry.key.clone()
        } else {
            entry.description.clone()
        };
        let status = if entry.protected {
            ", protected"
        } else if pending {
            ", edited"
        } else {
            ""
        };
        let mut item = row()
            .id(("entry", index))
            .w_full()
            .h(px(ROW_HEIGHT))
            .px(px(12.))
            .gap(px(14.))
            .rounded(px(12.))
            .role(Role::ListBoxOption)
            .aria_label(format!("{name}, {}{status}", value.display()))
            .aria_selected(selected)
            .when(selected, |item| {
                item.aria_active_descendant()
                    .bg(white(0x99))
                    .shadow(inset_ring())
            });
        if !entry.protected {
            item = item
                .cursor_pointer()
                .hover(|style| style.bg(white(0x73)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.cursor = position;
                    this.activate(index, window, cx);
                }));
        }
        let trailing = row()
            .flex_none()
            .gap_3()
            .when(pending, |trailing| trailing.child(pill("Edited")))
            .when(entry.protected, |trailing| {
                trailing.child(
                    row()
                        .gap_1()
                        .text_size(px(12.5))
                        .text_color(ink(0x99))
                        .child(glyph("\u{e72e}").text_size(px(11.)))
                        .child("Protected"),
                )
            });
        let trailing = match value {
            Value::Achievement(on) => {
                trailing.child(switch(*on).when(entry.protected, |track| track.opacity(0.45)))
            }
            stat => trailing
                .child(
                    div()
                        .min_w(px(48.))
                        .text_right()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(stat.display()),
                )
                .when(!entry.protected, |trailing| {
                    trailing.child(glyph("\u{e70f}").text_size(px(12.)).text_color(ink(0x80)))
                }),
        };
        item.child(disc(value))
            .child(
                stack()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(muted(detail).truncate()),
            )
            .child(trailing)
    }

    fn editor_footer(&self, cx: &mut Context<Self>) -> Div {
        let status = self.busy.map(|a| a.label().to_owned()).unwrap_or_else(|| {
            if !self.message.is_empty() {
                self.message.clone()
            } else {
                match self.editor.as_ref().map_or(0, |e| e.drafts.len()) {
                    0 => "No pending changes".into(),
                    1 => "1 pending change".into(),
                    n => format!("{n} pending changes"),
                }
            }
        });
        let ready = self.dirty() && self.busy.is_none();
        charcoal_bar()
            .h(px(60.))
            .px(px(24.))
            .gap_3()
            .border_t_1()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .text_color(Surface::Charcoal.tint(0xbf))
                    .child(status),
            )
            .child(
                primary("save", "Save changes", ready, Surface::Charcoal)
                    .aria_keyshortcuts("Control+S")
                    .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
            )
    }
}
