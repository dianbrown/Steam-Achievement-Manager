use super::*;

const INK: u32 = 0xf2f2ed;
const MUTED: u32 = 0xa6b2ba;
const GOLD: u32 = 0xeac881;
const PANEL: u32 = 0x161d24;
const LINE: u32 = 0x303a42;

fn row() -> Div {
    div().flex().items_center()
}
fn stack() -> Div {
    div().flex().flex_col()
}
fn label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(MUTED))
        .child(text.into())
}
fn button(id: &'static str, caption: impl Into<SharedString>, accent: bool) -> Stateful<Div> {
    let caption = caption.into();
    row()
        .id(id)
        .aria_label(caption.clone())
        .role(Role::Button)
        .tab_stop(true)
        .justify_center()
        .px_3()
        .h(px(34.))
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(if accent { GOLD } else { LINE }))
        .cursor_pointer()
        .bg(rgb(if accent { GOLD } else { PANEL }))
        .text_color(rgb(if accent { 0x22201a } else { INK }))
        .text_sm()
        .hover(move |s| s.bg(rgb(if accent { 0xf5dca7 } else { 0x2d3942 })))
        .child(caption)
}
fn chrome(window: &Window) -> Div {
    let controls = [
        ("minimize", "Minimize", "\u{e921}", WindowControlArea::Min),
        (
            "maximize",
            if window.is_maximized() {
                "Restore"
            } else {
                "Maximize"
            },
            if window.is_maximized() {
                "\u{e923}"
            } else {
                "\u{e922}"
            },
            WindowControlArea::Max,
        ),
        ("close", "Close", "\u{e8bb}", WindowControlArea::Close),
    ];
    row()
        .h(px(40.))
        .flex_none()
        .bg(rgb(0x10161c))
        .child(
            row()
                .h_full()
                .flex_1()
                .px_5()
                .gap_3()
                .window_control_area(WindowControlArea::Drag)
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(GOLD))
                        .child("SAM"),
                )
                .child(label("Steam Achievement Manager")),
        )
        .children(controls.into_iter().map(|(id, name, glyph, area)| {
            row()
                .id(id)
                .role(Role::Button)
                .aria_label(name)
                .occlude()
                .window_control_area(area)
                .w(px(46.))
                .h_full()
                .justify_center()
                .font_family("Segoe MDL2 Assets")
                .text_size(px(11.))
                .hover(move |s| s.bg(rgb(if id == "close" { 0xb43842 } else { LINE })))
                .child(glyph)
        }))
}

impl Manager {
    fn heading(&self) -> Div {
        let (title, sub) = match &self.editor {
            Some(e) => (e.game.name.clone(), format!("APP  /  {}", e.game.id)),
            None => ("Game library".into(), "STEAM  /  COLLECTION".into()),
        };
        div()
            .relative()
            .h(px(128.))
            .w_full()
            .flex_none()
            .overflow_hidden()
            .bg(rgb(PANEL))
            .child(
                img(self.banner.clone())
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                stack()
                    .relative()
                    .h_full()
                    .justify_center()
                    .px_8()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(GOLD))
                            .child(sub),
                    )
                    .child(
                        div()
                            .text_size(px(34.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(title),
                    ),
            )
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        let mut bar = row().gap_3().px_8().py_4().flex_none();
        if let Some(e) = &self.editor {
            for (id, title, tab) in [
                ("achievements", "Achievements", Tab::Achievements),
                ("statistics", "Statistics", Tab::Statistics),
            ] {
                bar = bar.child(button(id, title, e.tab == tab).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if let Some(e) = &mut this.editor {
                            e.tab = tab;
                        }
                        this.filter(cx);
                    },
                )));
            }
            bar.child(self.search.clone())
        } else {
            bar.child(self.search.clone())
                .when(
                    self.search_term.parse::<u32>().is_ok_and(|id| id > 0),
                    |b| {
                        b.child(
                            button("open", "Open App ID", true)
                                .on_click(cx.listener(|this, _, _, cx| this.open_search(cx))),
                        )
                    },
                )
                .child(
                    button("refresh", "Refresh", false)
                        .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                )
        }
    }

    fn entry(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut item = row()
            .w_full()
            .id(("entry", index))
            .px_4()
            .h(px(60.))
            .gap_4()
            .border_b_1()
            .border_color(rgb(LINE));
        let (name, detail, end, mark, active, editable) = match &self.editor {
            None => {
                let game = &self.games[index];
                (
                    game.name.clone(),
                    format!("App {}", game.id),
                    "Open  ›".into(),
                    "\u{e7fc}",
                    false,
                    true,
                )
            }
            Some(e) => {
                let r = &e.entries[index];
                let value = e.value(index);
                let detail = if r.description.is_empty() {
                    r.key.clone()
                } else {
                    r.description.clone()
                };
                let pending = e.drafts.contains_key(&index);
                let kind = match value {
                    Value::Achievement(true) => "\u{e73e}",
                    Value::Achievement(false) => "\u{e739}",
                    _ => "\u{e943}",
                };
                let mut end = value.display();
                if r.protected {
                    end.push_str("   ·   Protected");
                } else if pending {
                    end.push_str("   ·   Staged");
                }
                (
                    if r.name.is_empty() {
                        r.key.clone()
                    } else {
                        r.name.clone()
                    },
                    detail,
                    end,
                    kind,
                    pending || matches!(value, Value::Achievement(true)),
                    !r.protected,
                )
            }
        };
        if editable {
            item = item
                .role(Role::Button)
                .aria_label(format!("{name}, {end}"))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(0x222d35)))
                .on_click(cx.listener(move |this, _, win, cx| this.activate(index, win, cx)));
        }
        item.child(
            row()
                .size(px(32.))
                .justify_center()
                .bg(rgb(if active { 0x423c2e } else { 0x26313a }))
                .rounded(px(6.))
                .text_color(rgb(if active { GOLD } else { MUTED }))
                .font_family("Segoe MDL2 Assets")
                .child(mark),
        )
        .child(
            stack()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(name),
                )
                .child(label(detail).truncate()),
        )
        .child(label(end).text_color(rgb(if active { GOLD } else { MUTED })))
    }

    fn body(&self, cx: &mut Context<Self>) -> Div {
        let mut body = stack()
            .mx_8()
            .mb_4()
            .min_h_0()
            .flex_1()
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(PANEL))
            .overflow_hidden();
        let caption = match &self.editor {
            None => "Games",
            Some(e) if e.tab == Tab::Achievements => "Achievements",
            Some(_) => "Statistics",
        };
        let mut header = row()
            .flex_none()
            .gap_3()
            .h(px(40.))
            .px_4()
            .bg(rgb(0x202930))
            .child(label(caption).flex_1())
            .child(label(format!("{} shown", self.visible.len())));
        if self
            .editor
            .as_ref()
            .is_some_and(|e| e.tab == Tab::Achievements)
            && !self.visible.is_empty()
            && self.busy.is_none()
        {
            for (id, caption, target) in [
                ("lock-shown", "Lock shown", Some(false)),
                ("unlock-shown", "Unlock shown", Some(true)),
                ("invert-shown", "Invert shown", None),
            ] {
                header = header.child(button(id, caption, false).h(px(26.)).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if let Some(editor) = &mut this.editor {
                            editor.stage_achievements(&this.visible, target);
                            this.message.clear();
                            cx.notify();
                        }
                    },
                )));
            }
        }
        body = body.child(header);
        if self.visible.is_empty() {
            let empty = if let Some(busy) = self.busy {
                busy.label()
            } else if self.load_failed {
                "Could not load player data"
            } else if !self.search_term.is_empty() {
                "No matching entries"
            } else if self.editor.is_none() {
                "No games found"
            } else {
                "No entries for this game"
            };
            let mut center = stack()
                .flex_1()
                .justify_center()
                .items_center()
                .gap_2()
                .px_6()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(empty));
            if self.load_failed {
                center = center.child(button("retry", "Retry", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(e) = &this.editor {
                            this.open(e.game.clone(), cx);
                        }
                    },
                )));
            } else if self.editor.is_none() && self.busy.is_none() {
                center = center.child(label(
                    "Enter a Steam App ID in the search field to open a game.",
                ));
            }
            return body.child(center);
        }
        body.child(
            uniform_list(
                "entries",
                self.visible.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                    range.map(|i| this.entry(this.visible[i], cx)).collect()
                }),
            )
            .flex_1()
            .min_h_0(),
        )
    }

    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let mut footer = row()
            .min_h(px(52.))
            .flex_none()
            .gap_3()
            .px_8()
            .py_2()
            .border_t_1()
            .border_color(rgb(LINE));
        if self.editor.is_some() {
            footer = footer.child(button("library", "‹  Library", false).on_click(cx.listener(
                |this, _, _, cx| {
                    if this.busy.is_some() {
                        return;
                    }
                    if this.dirty() {
                        this.dialog = Some(Dialog::Leave);
                        cx.notify();
                    } else {
                        this.library(cx);
                    }
                },
            )));
        }
        let status = self.busy.map(|a| a.label().to_owned()).unwrap_or_else(|| {
            if !self.message.is_empty() {
                self.message.clone()
            } else if let Some(e) = &self.editor {
                match e.drafts.len() {
                    0 => "No pending changes".into(),
                    1 => "1 pending change".into(),
                    n => format!("{n} pending changes"),
                }
            } else {
                format!("{} games in library", self.games.len())
            }
        });
        footer = footer.child(label(status).flex_1());
        if self.editor.is_some() {
            let ready = self.dirty() && self.busy.is_none();
            footer = footer.child(
                button("save", "Save changes", ready)
                    .when(!ready, |b| b.opacity(0.45))
                    .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
            );
        }
        footer
    }

    fn dialog_view(&self, dialog: Dialog, cx: &mut Context<Self>) -> Div {
        let mut card = stack()
            .w(px(430.))
            .gap_4()
            .p_6()
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(10.))
            .bg(rgb(PANEL));
        let mut actions =
            row()
                .justify_end()
                .gap_2()
                .child(button("cancel", "Cancel", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.dialog = match this.dialog {
                            Some(Dialog::Close(Some(i))) => Some(Dialog::Stat(i)),
                            _ => None,
                        };
                        cx.notify();
                    },
                )));
        match dialog {
            Dialog::Stat(i) => {
                let e = &self.editor.as_ref().unwrap().entries[i];
                card = card
                    .child(label(match e.value {
                        Value::Integer(_) => "INTEGER STATISTIC",
                        _ => "FLOAT STATISTIC",
                    }))
                    .child(div().text_xl().child(if e.name.is_empty() {
                        e.key.clone()
                    } else {
                        e.name.clone()
                    }))
                    .child(label(format!("Saved value   {}", e.value.display())))
                    .child(self.stat.clone());
                if let Some(error) = &self.validation {
                    card = card.child(label(error.clone()).text_color(rgb(GOLD)));
                }
                actions = actions.child(
                    button("stage", "Stage value", true)
                        .on_click(cx.listener(|this, _, _, cx| this.apply_stat(cx))),
                );
            }
            Dialog::Close(_) | Dialog::Leave => {
                card = card
                    .child(div().text_xl().child("Discard unsaved changes?"))
                    .child(label("Your edits have not been saved to Steam."));
                actions = actions.child(button("discard", "Discard changes", true).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.library(cx);
                        if matches!(dialog, Dialog::Close(_)) {
                            window.remove_window();
                        }
                    }),
                ));
            }
        }
        row().flex_1().justify_center().child(card.child(actions))
    }
}

impl Render for Manager {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = stack()
            .size_full()
            .bg(rgb(0x10171d))
            .font_family("Segoe UI")
            .text_color(rgb(INK))
            .child(chrome(window));
        if let Some(d) = self.dialog {
            root = root.child(self.dialog_view(d, cx));
        } else {
            root = root
                .child(self.heading())
                .child(self.toolbar(cx))
                .child(self.body(cx))
                .child(self.footer(cx));
        }
        root
    }
}
