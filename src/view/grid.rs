use super::*;
use crate::{covers::View, theme::RADIUS};

const PAD: f32 = 24.;
const GAP: f32 = 16.;
const MIN_TILE: f32 = 256.;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Metrics {
    columns: usize,
    tile: Size<Pixels>,
}

impl Metrics {
    fn for_width(width: f32) -> Self {
        let room = (width - 2. * PAD).max(MIN_TILE);
        let columns = (((room + GAP) / (MIN_TILE + GAP)).floor() as usize).max(1);
        let tile_width = ((room - GAP * (columns - 1) as f32) / columns as f32).floor();
        Self {
            columns,
            tile: size(px(tile_width), px((tile_width * 0.6).round())),
        }
    }

    fn tiles_on_screen(self, height: Pixels) -> usize {
        let rows = (f32::from(height) / f32::from(self.tile.height + px(GAP))).ceil() as usize + 1;
        self.columns * rows
    }
}

pub(crate) fn tiles_on_screen(viewport: Size<Pixels>) -> usize {
    Metrics::for_width(f32::from(viewport.width)).tiles_on_screen(viewport.height)
}

fn caption(name: SharedString, always: bool) -> Div {
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(68.))
        .rounded_b(px(RADIUS))
        .bg(linear_gradient(
            180.,
            linear_color_stop(ink(0x00), 0.),
            linear_color_stop(ink(0xc4), 1.),
        ))
        .flex()
        .items_end()
        .px(px(14.))
        .pb(px(11.))
        .when(!always, |caption| {
            caption
                .opacity(0.)
                .group_hover("tile", |style| style.opacity(1.))
        })
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(white(0xff))
                .child(name),
        )
}

fn placeholder(name: SharedString, id: u32) -> Div {
    stack()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .gap_1()
        .px_5()
        .text_center()
        .child(
            glyph("\u{e7fc}")
                .mb_1()
                .text_size(px(22.))
                .line_height(px(22.))
                .text_color(ink(0x59)),
        )
        .child(
            div()
                .w_full()
                .line_clamp(2)
                .text_size(px(14.5))
                .font_weight(FontWeight::SEMIBOLD)
                .child(name),
        )
        .child(muted(format!("App {id}")))
}

impl Manager {
    pub(super) fn library_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let container = stack()
            .id("library")
            .flex_1()
            .min_h_0()
            .track_focus(&self.list_focus)
            .role(Role::ListBox)
            .aria_label("Games")
            .on_key_down(cx.listener(Self::on_list_key));
        if self.visible.is_empty() {
            return container.child(self.library_notice(cx));
        }
        let metrics = Metrics::for_width(f32::from(window.viewport_size().width));
        self.columns = metrics.columns;
        self.covers
            .fit_screen(metrics.tiles_on_screen(window.viewport_size().height));
        let rows = self.visible.len().div_ceil(metrics.columns);
        container.child(
            uniform_list(
                "games",
                rows,
                cx.processor(move |this, range: Range<usize>, window, cx| {
                    this.shown_rows = range.clone();
                    let keyboard =
                        this.list_focus.is_focused(window) && window.last_input_was_keyboard();
                    let rows = range
                        .map(|row| this.grid_row(row, metrics, keyboard, cx))
                        .collect::<Vec<_>>();
                    this.pump_covers(cx);
                    rows
                }),
            )
            .track_scroll(&self.grid_scroll)
            .flex_1()
            .min_h_0()
            .px(px(PAD))
            .pt(px(GAP)),
        )
    }

    fn library_notice(&self, cx: &mut Context<Self>) -> Div {
        if let Some(busy) = self.busy {
            return notice(busy.label(), None, None);
        }
        if !self.message.is_empty() {
            return notice(
                "Steam library unavailable",
                Some(self.message.clone().into()),
                Some(
                    button("retry-library", "Refresh")
                        .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                ),
            );
        }
        if self.search_term.is_empty() {
            return notice(
                "No games found",
                Some("Enter a Steam App ID in the search field to open a game.".into()),
                None,
            );
        }
        notice(
            "No matching games",
            Some(
                if self.search_term.parse::<u32>().is_ok_and(|id| id > 0) {
                    "Press Enter to open this App ID directly."
                } else {
                    "Try another name or a Steam App ID."
                }
                .into(),
            ),
            None,
        )
    }

    fn grid_row(
        &mut self,
        row_index: usize,
        metrics: Metrics,
        keyboard: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let start = row_index * metrics.columns;
        let end = (start + metrics.columns).min(self.visible.len());
        let mut line = row()
            .items_start()
            .gap(px(GAP))
            .h(metrics.tile.height + px(GAP));
        for position in start..end {
            line = line.child(self.tile(position, metrics.tile, keyboard, cx));
        }
        line
    }

    fn tile(
        &mut self,
        position: usize,
        tile: Size<Pixels>,
        keyboard: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let index = self.visible[position];
        let game = &self.games[index];
        let (id, name) = (game.id, SharedString::from(game.name.clone()));
        let selected = keyboard && position == self.cursor;
        let mut element = div()
            .id(("game", id))
            .group("tile")
            .relative()
            .flex_none()
            .w(tile.width)
            .h(tile.height)
            .rounded(px(RADIUS))
            .cursor_pointer()
            .role(Role::ListBoxOption)
            .aria_label(name.clone())
            .aria_selected(selected)
            .when(selected, |element| element.aria_active_descendant())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.cursor = position;
                this.activate(index, window, cx);
            }));
        element = match self.covers.view(id) {
            View::Ready(cover) => element
                .shadow(vec![BoxShadow {
                    color: ink(0x2e).into(),
                    offset: point(px(0.), px(8.)),
                    blur_radius: px(22.),
                    spread_radius: px(-8.),
                    inset: false,
                }])
                .child(
                    img(cover.image.clone())
                        .absolute()
                        .inset_0()
                        .size_full()
                        .rounded(px(RADIUS))
                        .object_fit(ObjectFit::Cover),
                )
                .child(caption(name, !cover.titled || selected)),
            View::Pending => element.bg(white(0x2e)),
            View::Missing => element.bg(white(0x4d)).child(placeholder(name, id)),
        };
        element
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(RADIUS))
                    .border_1()
                    .border_color(white(0x40))
                    .group_hover("tile", |style| style.border_color(white(0xd9)))
                    .when(selected, |frame| frame.border_2().border_color(white(0xff))),
            )
            .when(selected, |element| {
                element.child(
                    div()
                        .absolute()
                        .top(px(-4.))
                        .left(px(-4.))
                        .right(px(-4.))
                        .bottom(px(-4.))
                        .rounded(px(RADIUS + 4.))
                        .border_2()
                        .border_color(rgb(INK)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::Metrics;

    #[test]
    fn grid_keeps_wide_tiles_with_three_columns_at_the_default_width() {
        let normal = Metrics::for_width(1040.);
        assert_eq!(normal.columns, 3);
        assert_eq!(f32::from(normal.tile.width), 320.);
        assert_eq!(f32::from(normal.tile.height), 192.);
        assert_eq!(Metrics::for_width(640.).columns, 2);
        assert_eq!(Metrics::for_width(1920.).columns, 6);
        assert_eq!(Metrics::for_width(200.).columns, 1);
    }
}
