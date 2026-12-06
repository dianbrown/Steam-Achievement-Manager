use crate::{
    covers::render,
    screen::{GROUND, bordered_bgra},
};
use gpui::{prelude::*, *};
use image::{Rgba, RgbaImage};
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

const GLINT: u32 = 128;
const FRAME: Duration = Duration::from_millis(66);
const BANDS: usize = 8;
const BAND: f32 = 1.75;
const BLEED: u32 = 1;

#[derive(Clone, Copy)]
pub enum Veil {
    Panel,
    Card,
    Dialog,
}

impl Veil {
    fn over(self, panel: u32) -> gpui::Rgba {
        let alpha = match self {
            Self::Panel => panel & 0xff,
            Self::Card => (panel & 0xff) + 0x18,
            Self::Dialog => (panel & 0xff) + 0x38,
        };
        rgba(panel & 0xffffff00 | alpha.min(0xe6))
    }
}

#[derive(Clone, Copy)]
struct Pane {
    bounds: Bounds<Pixels>,
    radius: Pixels,
    veil: Veil,
}

#[derive(Clone, Default)]
pub struct Panes(Rc<RefCell<Vec<Pane>>>);

impl Panes {
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    pub fn pane(&self, radius: f32, veil: Veil) -> Div {
        let panes = self.clone();
        div().relative().rounded(px(radius)).child(
            canvas(
                move |bounds, _, _| {
                    panes.0.borrow_mut().push(Pane {
                        bounds,
                        radius: px(radius),
                        veil,
                    })
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
    }
}

#[derive(Clone)]
pub struct Field {
    glints: [Sprite; 2],
}

#[derive(Clone)]
struct Sprite(Arc<RenderImage>);

impl Sprite {
    fn new(pixels: RgbaImage) -> Self {
        Self(render(bordered(&pixels)))
    }

    fn texels(&self) -> Size<u32> {
        self.0.size(0).map(|side| side.0 as u32 - 2 * BLEED)
    }

    fn paint(
        &self,
        window: &mut Window,
        image: Bounds<Pixels>,
        clip: Option<Bounds<Pixels>>,
        corner: Pixels,
    ) {
        let (shown, source) = footprint(self.texels(), image, clip);
        let _ = window.paint_image(
            shown,
            source,
            Corners::all(corner),
            self.0.clone(),
            0,
            false,
        );
    }
}

fn bordered(pixels: &RgbaImage) -> RgbaImage {
    let (width, height) = pixels.dimensions();
    let inside = |at: u32, side: u32| at.saturating_sub(BLEED).min(side - 1);
    RgbaImage::from_fn(width + 2 * BLEED, height + 2 * BLEED, |x, y| {
        *pixels.get_pixel(inside(x, width), inside(y, height))
    })
}

fn footprint(
    texels: Size<u32>,
    image: Bounds<Pixels>,
    clip: Option<Bounds<Pixels>>,
) -> (Bounds<Pixels>, Bounds<Pixels>) {
    let margin = |side: Pixels, count: u32| side / count as f32 * BLEED as f32;
    let (x, y) = (
        margin(image.size.width, texels.width),
        margin(image.size.height, texels.height),
    );
    let source = image.extend(Edges {
        top: y,
        right: x,
        bottom: y,
        left: x,
    });
    (clip.map_or(image, |clip| clip.intersect(&image)), source)
}

impl Field {
    pub fn new() -> Self {
        Self {
            glints: [1., 0.38].map(|strength| Sprite::new(glint(0xf6e2da, strength))),
        }
    }

    fn paint(
        &self,
        bounds: Bounds<Pixels>,
        image: Option<&Sprite>,
        panes: &[Pane],
        window: &mut Window,
    ) {
        window.paint_quad(fill(bounds, rgb(GROUND)));
        if let Some(image) = image {
            image.paint(window, bounds, None, px(0.));
        }
        for pane in panes {
            self.lens(*pane, bounds, image, window);
        }
    }

    fn lens(
        &self,
        pane: Pane,
        bounds: Bounds<Pixels>,
        image: Option<&Sprite>,
        window: &mut Window,
    ) {
        let veil = pane.veil.over(0x16231e90);
        window.paint_quad(fill(pane.bounds, veil).corner_radii(pane.radius));
        let depth = px(BANDS as f32 * BAND + 1.) + pane.radius;
        let center = pane.bounds.center();
        let half = pane.bounds.size.map(|side| f32::from(side) / 2.);
        for band in 0..=BANDS {
            let inset = px(band as f32 * BAND);
            let rect = pane.bounds.inset(inset);
            let radius = (pane.radius - inset).max(px(0.));
            let shift = 12. * (1. - band as f32 / BANDS as f32).powi(2);
            let squeeze = (
                half.width / (half.width + shift),
                half.height / (half.height + shift),
            );
            let bent = squeezed(bounds, center, squeeze);
            let glints = self.glints(pane.bounds, band);
            for (mask, rounded) in regions(pane.bounds, rect, radius, depth) {
                window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                    let corner = if rounded { radius } else { px(0.) };
                    let clip = rounded.then_some(rect);
                    let area = if rounded {
                        rect
                    } else {
                        pane.bounds.dilate(px(2.))
                    };
                    window.paint_quad(fill(area, rgb(GROUND)).corner_radii(corner));
                    if let Some(sprite) = image {
                        sprite.paint(window, bent, clip, corner);
                    }
                    window.paint_quad(fill(area, veil).corner_radii(corner));
                    for (sprite, image) in &glints {
                        sprite.paint(window, *image, clip, corner);
                    }
                });
            }
        }
    }

    fn glints(&self, pane: Bounds<Pixels>, band: usize) -> Vec<(&Sprite, Bounds<Pixels>)> {
        let reach = |scale: f32| {
            size(
                (pane.size.width * 0.42).min(px(300.)) * scale,
                (pane.size.height * 0.42).min(px(190.)) * scale,
            )
        };
        let lead = Bounds::centered_at(pane.origin, reach(2.));
        let trail = Bounds::centered_at(pane.bottom_right(), reach(1.3));
        let [bright, soft] = &self.glints;
        match band {
            0 => vec![(bright, lead), (soft, trail)],
            1 => vec![(soft, lead)],
            _ => vec![],
        }
    }
}

fn squeezed(rect: Bounds<Pixels>, center: Point<Pixels>, (x, y): (f32, f32)) -> Bounds<Pixels> {
    let origin = point(
        center.x + (rect.origin.x - center.x) * x,
        center.y + (rect.origin.y - center.y) * y,
    );
    Bounds::new(origin, size(rect.size.width * x, rect.size.height * y))
}

fn regions(
    outer: Bounds<Pixels>,
    rect: Bounds<Pixels>,
    radius: Pixels,
    depth: Pixels,
) -> impl Iterator<Item = (Bounds<Pixels>, bool)> {
    let span = |left: Pixels, top: Pixels, right: Pixels, bottom: Pixels| {
        Bounds::from_corners(point(left, top), point(right.max(left), bottom.max(top)))
    };
    let (l, t, r, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    [
        (span(l, t, l + radius, t + radius), true),
        (span(r - radius, t, r, t + radius), true),
        (span(l, b - radius, l + radius, b), true),
        (span(r - radius, b - radius, r, b), true),
        (span(l + radius, t, r - radius, outer.top() + depth), false),
        (
            span(l + radius, outer.bottom() - depth, r - radius, b),
            false,
        ),
        (span(l, t + radius, outer.left() + depth, b - radius), false),
        (
            span(outer.right() - depth, t + radius, r, b - radius),
            false,
        ),
    ]
    .into_iter()
    .filter(|(mask, _)| !mask.is_empty())
}

#[derive(Clone, Copy, PartialEq)]
struct FrameKey {
    size: Size<u32>,
    clock: f32,
}

fn physical_size(window: &Window) -> Size<u32> {
    window
        .viewport_size()
        .map(|v| (f32::from(v) * window.scale_factor()).round().max(1.) as u32)
}

#[derive(Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Rendering,
    Waiting,
}

#[derive(Default)]
struct Schedule {
    phase: Phase,
    presented: Option<FrameKey>,
}

#[derive(Clone, Copy)]
struct Demand {
    size: Size<u32>,
    visible: bool,
    animate: bool,
}

impl Demand {
    fn from_window(window: &Window) -> Self {
        let visible = window.is_visible();
        Self {
            size: physical_size(window),
            visible,
            animate: visible
                && window.is_window_active()
                && in_foreground()
                && animations_enabled(),
        }
    }
}

impl Schedule {
    fn begin(&mut self, demand: Demand, tick: bool) -> Option<FrameKey> {
        if tick && self.phase == Phase::Waiting {
            self.phase = Phase::Idle;
        }
        if self.phase != Phase::Idle || !demand.visible {
            return None;
        }
        let mut clock = 0.;
        if let Some(last) = self.presented {
            clock = last.clock;
            if tick && demand.animate {
                clock += FRAME.as_secs_f32();
            } else if last.size == demand.size {
                return None;
            }
        }
        self.phase = Phase::Rendering;
        Some(FrameKey {
            size: demand.size,
            clock,
        })
    }

    fn complete(&mut self, key: FrameKey) {
        self.presented = Some(key);
        self.phase = Phase::Idle;
    }

    fn wait(&mut self, demand: Demand) -> bool {
        if self.phase == Phase::Idle
            && demand.visible
            && (demand.animate || self.presented.is_some_and(|last| last.size != demand.size))
        {
            self.phase = Phase::Waiting;
            return true;
        }
        false
    }
}

pub struct Backdrop {
    field: Field,
    panes: Panes,
    shown: Option<Sprite>,
    schedule: Schedule,
    content: AnyView,
}

impl Backdrop {
    pub fn new<V: Render>(
        field: Field,
        panes: Panes,
        content: Entity<V>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_window_bounds(window, |this, window, cx| this.drive(window, cx, false))
            .detach();
        cx.observe_window_activation(window, |this, window, cx| this.drive(window, cx, false))
            .detach();
        cx.observe_window_visibility(window, |this, _, window, cx| this.drive(window, cx, false))
            .detach();
        let mut backdrop = Self {
            field,
            panes,
            shown: None,
            schedule: Schedule::default(),
            content: content.into(),
        };
        backdrop.drive(window, cx, false);
        backdrop
    }

    fn drive(&mut self, window: &mut Window, cx: &mut Context<Self>, tick: bool) {
        let demand = Demand::from_window(window);
        if let Some(key) = self.schedule.begin(demand, tick) {
            let frame = cx.background_spawn(async move {
                let pixels = bordered_bgra(key.size.width, key.size.height, key.clock);
                Sprite(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
            });
            cx.spawn_in(window, async move |this, cx| {
                let image = frame.await;
                this.update_in(cx, |this, window, cx| {
                    this.schedule.complete(key);
                    if let Some(old) = this.shown.replace(image) {
                        cx.drop_image(old.0, Some(window));
                    }
                    cx.notify();
                    this.schedule_tick(Demand::from_window(window), window, cx);
                })
                .ok();
            })
            .detach();
        } else {
            self.schedule_tick(demand, window, cx);
        }
    }

    fn schedule_tick(&mut self, demand: Demand, window: &Window, cx: &mut Context<Self>) {
        if self.schedule.wait(demand) {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(FRAME).await;
                this.update_in(cx, |this, window, cx| {
                    this.drive(window, cx, true);
                })
                .ok();
            })
            .detach();
        }
    }
}

impl Render for Backdrop {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let field = self.field.clone();
        let panes = self.panes.clone();
        let image = self.shown.clone();
        div()
            .relative()
            .size_full()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        field.paint(bounds, image.as_ref(), &panes.0.borrow(), window);
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(self.content.clone())
    }
}

fn in_foreground() -> bool {
    use windows_sys::Win32::{
        System::Threading::GetCurrentProcessId,
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, IsIconic},
    };
    let mut owner = 0u32;
    let foreground = unsafe { GetForegroundWindow() };
    unsafe { GetWindowThreadProcessId(foreground, &mut owner) };
    owner == unsafe { GetCurrentProcessId() } && unsafe { IsIconic(foreground) == 0 }
}

fn animations_enabled() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut enabled = 1i32;
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        )
    };
    read == 0 || enabled != 0
}

fn smoothstep(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn channels(color: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((color >> shift) & 0xff) as f32 / 255.)
}

fn pixel(color: [f32; 3], alpha: f32) -> Rgba<u8> {
    let [r, g, b] = color.map(|channel| (channel * 255.).round().clamp(0., 255.) as u8);
    Rgba([r, g, b, (alpha * 255.).round().clamp(0., 255.) as u8])
}

fn glint(color: u32, strength: f32) -> RgbaImage {
    let color = channels(color);
    RgbaImage::from_fn(GLINT, GLINT, |column, row| {
        let u = (column as f32 + 0.5) / GLINT as f32;
        let v = (row as f32 + 0.5) / GLINT as f32;
        let reach = 1. - smoothstep(0., 1., ((u - 0.5) * 2.).hypot((v - 0.5) * 2.));
        pixel(color, strength * reach * reach)
    })
}

#[cfg(test)]
mod tests {
    use super::{BAND, BANDS, BLEED, Field, bordered, footprint, squeezed};
    use super::{Demand, FRAME, Schedule};
    use gpui::{Bounds, Pixels, Size, point, px, size};

    fn demand(width: u32, animate: bool) -> Demand {
        Demand {
            size: size(width, 720),
            visible: true,
            animate,
        }
    }

    #[test]
    fn slow_render_has_no_queued_animation_ticks() {
        let mut schedule = Schedule::default();
        let active = demand(1280, true);
        let first = schedule.begin(active, false).unwrap();
        for _ in 0..5 {
            assert!(schedule.begin(active, true).is_none());
            assert!(!schedule.wait(active));
        }
        schedule.complete(first);
        assert!(schedule.wait(active));
        assert!(schedule.begin(active, false).is_none());
        assert!(!schedule.wait(active));
        assert_eq!(
            schedule.begin(active, true).unwrap().clock,
            FRAME.as_secs_f32()
        );
    }

    #[test]
    fn resize_presents_first_result_and_coalesces_intermediate_sizes() {
        let mut schedule = Schedule::default();
        let first = schedule.begin(demand(1000, false), false).unwrap();
        assert!(schedule.begin(demand(1100, false), false).is_none());
        schedule.complete(first);
        assert_eq!(schedule.presented.unwrap().size, first.size);
        assert!(schedule.wait(demand(1200, false)));
        assert!(schedule.begin(demand(1300, false), false).is_none());
        let latest = schedule.begin(demand(1400, false), true).unwrap();
        assert_eq!(latest.size, size(1400, 720));
        assert_eq!(latest.clock, first.clock);
        schedule.complete(latest);
        assert!(!schedule.wait(demand(1400, false)));
    }

    #[test]
    fn static_visible_window_gets_one_frame_and_hidden_window_sleeps() {
        let mut schedule = Schedule::default();
        let inactive = demand(1280, false);
        let hidden = Demand {
            visible: false,
            ..inactive
        };
        assert!(schedule.begin(hidden, false).is_none());
        assert!(!schedule.wait(hidden));
        let first = schedule.begin(inactive, false).unwrap();
        schedule.complete(first);
        assert!(!schedule.wait(inactive));
        assert!(schedule.begin(inactive, true).is_none());
        assert!(schedule.wait(demand(1280, true)));
        assert!(schedule.begin(hidden, true).is_none());
        assert!(!schedule.wait(hidden));
        assert!(schedule.wait(demand(1280, true)));
    }

    fn snap(logical: f32, scale: f32) -> f32 {
        let device = logical * scale;
        (device.abs() - 0.5).ceil().copysign(device)
    }

    fn reach(padded: u32, shown: [f32; 2], source: [f32; 2], scale: f32) -> Vec<(f32, f32)> {
        let visible = [shown[0].max(source[0]), shown[1].min(source[1])];
        if visible[1] <= visible[0] {
            return vec![];
        }
        let [left, right] = [snap(visible[0], scale), snap(visible[1], scale)];
        let span = source[1] - source[0];
        let (origin, extent) = if visible == source {
            (0., padded as f32)
        } else {
            let origin = (((visible[0] - source[0]) / span * padded as f32).round())
                .clamp(0., padded as f32);
            let extent = ((visible[1] - visible[0]) / span * padded as f32).round();
            (origin, extent.min(padded as f32 - origin).max(0.))
        };
        (left as i32..right.max(left) as i32)
            .map(|pixel| {
                let at = pixel as f32 + 0.5;
                (at, origin + (at - left) / (right - left) * extent)
            })
            .collect()
    }

    fn axes(bounds: Bounds<Pixels>) -> [[f32; 2]; 2] {
        [
            [bounds.left().into(), bounds.right().into()],
            [bounds.top().into(), bounds.bottom().into()],
        ]
    }

    fn assert_stays_inside(
        texels: Size<u32>,
        image: Bounds<Pixels>,
        clip: Option<Bounds<Pixels>>,
        scale: f32,
    ) {
        let (shown, source) = footprint(texels, image, clip);
        for (axis, count) in [texels.width, texels.height].into_iter().enumerate() {
            let padded = count + 2 * BLEED;
            let samples = reach(padded, axes(shown)[axis], axes(source)[axis], scale);
            for (device, texel) in samples {
                let low = (texel - 0.5).floor();
                let high = low + 1.;
                let weight = texel - 0.5 - low;
                let touched = [(low, 1. - weight), (high, weight)];
                for (index, share) in touched {
                    assert!(
                        share < 1e-4 || (0. ..padded as f32).contains(&index),
                        "axis {axis} at {scale}x reads texel {index} of {padded} at {share}"
                    );
                }
                if clip.is_none() {
                    let [start, end] = axes(image)[axis];
                    let expected = (device / scale - start) / (end - start) * count as f32;
                    let pixels_per_texel = (end - start) * scale / count as f32;
                    let drift = (texel - BLEED as f32 - expected).abs() * pixels_per_texel;
                    assert!(drift <= 1.01, "axis {axis} at {scale}x drifts {drift}px");
                }
            }
        }
    }

    #[test]
    fn clipped_glass_samples_stay_inside_their_atlas_images() {
        let field = Field::new();
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1093.6), px(614.4)));
        let pane = Bounds::new(point(px(41.3), px(61.7)), size(px(517.2), px(300.9)));
        for scale in [1., 1.25, 1.5, 1.75, 2.25] {
            let texels = bounds.size.map(|v| (f32::from(v) * scale).round() as u32);
            assert_stays_inside(texels, bounds, None, scale);
            for band in 0..=BANDS {
                let rect = pane.inset(px(band as f32 * BAND));
                let shift = 12. * (1. - band as f32 / BANDS as f32).powi(2);
                let half = pane.size.map(|side| f32::from(side) / 2.);
                let bent = squeezed(
                    bounds,
                    pane.center(),
                    (
                        half.width / (half.width + shift),
                        half.height / (half.height + shift),
                    ),
                );
                assert_stays_inside(texels, bent, Some(rect), scale);
                for (sprite, image) in field.glints(pane, band) {
                    assert_stays_inside(sprite.texels(), image, Some(rect), scale);
                }
            }
        }
    }

    #[test]
    fn sprite_borders_repeat_their_edge_texels() {
        let mut pixels = image::RgbaImage::new(3, 2);
        for (index, pixel) in pixels.pixels_mut().enumerate() {
            *pixel = image::Rgba([index as u8 * 40, 7, 9, index as u8 * 30]);
        }
        let framed = bordered(&pixels);
        let side = 2 * BLEED;
        assert_eq!(framed.dimensions(), (3 + side, 2 + side));
        for (x, y) in (0..3 + side).flat_map(|x| (0..2 + side).map(move |y| (x, y))) {
            let inside = |at: u32, count: u32| at.saturating_sub(BLEED).min(count - 1);
            assert_eq!(
                framed.get_pixel(x, y),
                pixels.get_pixel(inside(x, 3), inside(y, 2))
            );
        }
    }
}
