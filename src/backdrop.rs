use crate::{
    covers::render,
    look::{Finish, Form, Look, Motion, Photo, Shape},
};
use gpui::{prelude::*, *};
use image::{Rgba, RgbaImage};
use std::{
    cell::RefCell, collections::HashMap, f32::consts::TAU, rc::Rc, sync::Arc, thread,
    time::Duration,
};

const CANVAS: (f32, f32) = (1.5, 1.);
const GRAIN: u32 = 256;
const LIGHT_GRAIN: f32 = 0.32;
const GLINT: u32 = 128;
const FRAME: Duration = Duration::from_millis(66);
const IDLE: Duration = Duration::from_millis(250);
const BANDS: usize = 8;
const BAND: f32 = 1.75;
const PITCHES: std::ops::RangeInclusive<u32> = 3..=16;
const SCREEN_TILE: u32 = 240;
const SCREEN_GAP: f32 = 0.9;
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
    look: Look,
    forms: Arc<[Sprite]>,
    glints: [Sprite; 2],
    grain: Sprite,
    screens: Arc<[Sprite]>,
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
    pub fn new(look: Look) -> Self {
        let palette = look.palette();
        let forms = thread::scope(|scope| {
            let jobs: Vec<_> = palette
                .forms
                .iter()
                .map(|form| scope.spawn(move || Sprite::new(shade(form))))
                .collect();
            jobs.into_iter()
                .map(|job| job.join().expect("backdrop form renders"))
                .collect()
        });
        Self {
            look,
            forms,
            glints: [1., 0.38].map(|strength| {
                Sprite::new(glint(palette.glass.glint, strength * palette.glass.shine))
            }),
            grain: Sprite::new(grain(GRAIN)),
            screens: match palette.finish {
                Finish::Screen(screen) => PITCHES
                    .map(|pitch| Sprite::new(dot_screen(palette.base, screen.ink, pitch)))
                    .collect(),
                Finish::Grain | Finish::Native => Arc::new([]),
            },
        }
    }

    fn paint(&self, bounds: Bounds<Pixels>, clock: f32, panes: &[Pane], window: &mut Window) {
        let palette = self.look.palette();
        let placed = arrange(palette.forms, bounds, clock);
        window.paint_quad(fill(bounds, rgb(palette.base)));
        for (sprite, rect) in self.forms.iter().zip(&placed) {
            sprite.paint(window, *rect, None, px(0.));
        }
        if let Finish::Screen(screen) = palette.finish {
            let shade = |alpha: f32| rgba(palette.base << 8 | (alpha * 255.).round() as u32);
            window.paint_quad(fill(
                bounds,
                linear_gradient(
                    180.,
                    linear_color_stop(shade(0.), 0.35),
                    linear_color_stop(shade(screen.fade), 1.),
                ),
            ));
            let pitch = (f32::from(bounds.size.height) * window.scale_factor() / screen.dots)
                .round()
                .clamp(*PITCHES.start() as f32, *PITCHES.end() as f32)
                as u32;
            tiled(
                window,
                &self.screens[(pitch - PITCHES.start()) as usize],
                bounds,
            );
        }
        for pane in panes {
            self.lens(*pane, &placed, window);
        }
        if palette.finish == Finish::Grain {
            tiled(window, &self.grain, bounds);
        }
    }

    fn lens(&self, pane: Pane, placed: &[Bounds<Pixels>], window: &mut Window) {
        let palette = self.look.palette();
        let veil = pane.veil.over(palette.glass.veil);
        window.paint_quad(fill(pane.bounds, veil).corner_radii(pane.radius));
        let depth = px(BANDS as f32 * BAND + 1.) + pane.radius;
        let center = pane.bounds.center();
        let half = pane.bounds.size.map(|side| f32::from(side) / 2.);
        for band in 0..=BANDS {
            let inset = px(band as f32 * BAND);
            let rect = pane.bounds.inset(inset);
            let radius = (pane.radius - inset).max(px(0.));
            let shift = palette.glass.bend * (1. - band as f32 / BANDS as f32).powi(2);
            let squeeze = (
                half.width / (half.width + shift),
                half.height / (half.height + shift),
            );
            let bent: Vec<Bounds<Pixels>> = placed
                .iter()
                .map(|rect| squeezed(*rect, center, squeeze))
                .collect();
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
                    window.paint_quad(fill(area, rgb(palette.base)).corner_radii(corner));
                    for (sprite, image) in self.forms.iter().zip(&bent) {
                        sprite.paint(window, *image, clip, corner);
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

fn tiled(window: &mut Window, sprite: &Sprite, bounds: Bounds<Pixels>) {
    let tile = px(sprite.texels().width as f32 / window.scale_factor());
    let mut y = bounds.top();
    while y < bounds.bottom() {
        let mut x = bounds.left();
        while x < bounds.right() {
            sprite.paint(
                window,
                Bounds::new(point(x, y), size(tile, tile)),
                None,
                px(0.),
            );
            x += tile;
        }
        y += tile;
    }
}

fn arrange(forms: &[Form], bounds: Bounds<Pixels>, clock: f32) -> Vec<Bounds<Pixels>> {
    let scale = f32::max(
        f32::from(bounds.size.width) / CANVAS.0,
        f32::from(bounds.size.height) / CANVAS.1,
    );
    let origin = bounds.center() - point(px(CANVAS.0 * scale / 2.), px(CANVAS.1 * scale / 2.));
    forms
        .iter()
        .map(|form| place(form, clock, origin, scale))
        .collect()
}

fn place(form: &Form, clock: f32, origin: Point<Pixels>, scale: f32) -> Bounds<Pixels> {
    let [x, y, width, height] = form.rect;
    let drift = TAU * clock / form.drift.period + form.drift.phase;
    let breathe = TAU * clock / form.breathe.period + form.breathe.phase;
    let center = (
        x + width / 2. + form.drift.x * drift.sin(),
        y + height / 2. + form.drift.y * (drift * 0.83 + 1.1).sin(),
    );
    let width = width * (1. + form.breathe.x * breathe.sin());
    let height = height * (1. + form.breathe.y * (breathe * 1.13 + 0.4).sin());
    Bounds::new(
        origin
            + point(
                px((center.0 - width / 2.) * scale),
                px((center.1 - height / 2.) * scale),
            ),
        size(px(width * scale), px(height * scale)),
    )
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

pub struct Restyle(pub Look);

pub struct Backdrop {
    field: Field,
    fields: HashMap<Look, Field>,
    panes: Panes,
    content: AnyView,
    clock: f32,
    _restyle: Subscription,
}

impl Backdrop {
    pub fn new<V: Render + EventEmitter<Restyle>>(
        field: Field,
        panes: Panes,
        content: Entity<V>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if animations_enabled() {
            cx.spawn_in(window, async move |this, cx| {
                let mut wait = FRAME;
                loop {
                    cx.background_executor().timer(wait).await;
                    let Ok(moving) = this.update(cx, |this, cx| {
                        let moving = advances(this.field.look.palette().motion, in_foreground());
                        if moving {
                            this.clock += FRAME.as_secs_f32();
                            cx.notify();
                        }
                        moving
                    }) else {
                        break;
                    };
                    wait = if moving { FRAME } else { IDLE };
                }
            })
            .detach();
        }
        Self {
            fields: HashMap::from([(field.look, field.clone())]),
            field,
            panes,
            _restyle: cx.subscribe(&content, |this, _, Restyle(look), cx| {
                this.restyle(*look, cx)
            }),
            content: content.into(),
            clock: std::env::var("SAM_CLOCK")
                .ok()
                .and_then(|clock| clock.parse::<f32>().ok())
                .filter(|clock| clock.is_finite())
                .unwrap_or(0.),
        }
    }
}

impl Backdrop {
    fn restyle(&mut self, look: Look, cx: &mut Context<Self>) {
        if let Some(field) = self.fields.get(&look) {
            self.field = field.clone();
            cx.notify();
            return;
        }
        let built = cx.background_spawn(async move { Field::new(look) });
        cx.spawn(async move |this, cx| {
            let field = built.await;
            this.update(cx, |this, cx| {
                this.fields.insert(look, field.clone());
                if crate::theme::look() == look {
                    this.field = field;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Backdrop {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let field = self.field.clone();
        let panes = self.panes.clone();
        let clock = self.clock;
        div()
            .relative()
            .size_full()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let panes = panes.0.borrow().clone();
                        field.paint(bounds, clock, &panes, window);
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(self.content.clone())
    }
}

fn advances(motion: Motion, foreground: bool) -> bool {
    foreground && motion == Motion::Drift
}

fn in_foreground() -> bool {
    use windows_sys::Win32::{
        System::Threading::GetCurrentProcessId,
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    };
    let mut owner = 0u32;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut owner) };
    owner == unsafe { GetCurrentProcessId() }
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

fn mix(from: [f32; 3], to: [f32; 3], amount: f32) -> [f32; 3] {
    [0, 1, 2].map(|channel| from[channel] + (to[channel] - from[channel]) * amount)
}

fn channels(color: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((color >> shift) & 0xff) as f32 / 255.)
}

fn pixel(color: [f32; 3], alpha: f32) -> Rgba<u8> {
    let [r, g, b] = color.map(|channel| (channel * 255.).round().clamp(0., 255.) as u8);
    Rgba([r, g, b, (alpha * 255.).round().clamp(0., 255.) as u8])
}

fn curve(points: &[[f32; 2]], at: f32) -> f32 {
    let last = points.len() - 1;
    let at = at.clamp(points[0][0], points[last][0]);
    let index = points
        .windows(2)
        .position(|pair| at <= pair[1][0])
        .unwrap_or(last - 1);
    let [x0, p1] = points[index];
    let [x1, p2] = points[index + 1];
    let p0 = points[index.saturating_sub(1)][1];
    let p3 = points[(index + 2).min(last)][1];
    let t = (at - x0) / (x1 - x0);
    let (t2, t3) = (t * t, t * t * t);
    0.5 * (2. * p1
        + (p2 - p0) * t
        + (2. * p0 - 5. * p1 + 4. * p2 - p3) * t2
        + (3. * p1 - p0 - 3. * p2 + p3) * t3)
}

fn shade(form: &Form) -> RgbaImage {
    if let Shape::Photo(treatment) = form.shape {
        return photo(treatment);
    }
    let [columns, rows] = form.texels;
    let aspect = form.rect[2] / form.rect[3];
    let (inner, outer) = (channels(form.inner), channels(form.outer));
    let trace: Vec<(f32, f32)> = (0..columns)
        .map(|column| {
            let u = (column as f32 + 0.5) / columns as f32;
            match form.shape {
                Shape::Ridge { curve: points, .. } | Shape::Ribbon { curve: points, .. } => {
                    let slope = (curve(points, u + 1e-3) - curve(points, u - 1e-3)) / 2e-3;
                    (curve(points, u), (1. + (slope / aspect).powi(2)).sqrt())
                }
                Shape::Glow { .. } | Shape::Photo(_) => (0., 1.),
            }
        })
        .collect();
    RgbaImage::from_fn(columns, rows, |column, row| {
        let u = (column as f32 + 0.5) / columns as f32;
        let v = (row as f32 + 0.5) / rows as f32;
        let (line, stretch) = trace[column as usize];
        let distance = (v - line) / stretch;
        let (alpha, core) = match form.shape {
            Shape::Photo(_) => (1., 1.),
            Shape::Glow { power, core } => {
                let reach = 1. - smoothstep(0., 1., ((u - 0.5) * 2.).hypot((v - 0.5) * 2.));
                (reach.powf(power), reach.powf(core))
            }
            Shape::Ridge {
                below,
                feather: [from, to],
                edge,
                ..
            } => {
                let side = if below { distance } else { -distance };
                let feather = from + (to - from) * u;
                (
                    smoothstep(-feather, feather, side),
                    1. - (side / edge).clamp(0., 1.).powf(0.7),
                )
            }
            Shape::Ribbon {
                width: [from, to],
                core,
                fade: [start, end],
                ..
            } => {
                let glow = (-(distance / (from + (to - from) * u)).powi(2)).exp();
                (glow * (start + (end - start) * u), glow.powf(core))
            }
        };
        let border = u.min(1. - u).min(v).min(1. - v);
        pixel(
            mix(outer, inner, core),
            form.alpha * alpha * smoothstep(0., form.taper, border),
        )
    })
}

fn photo(treatment: Photo) -> RgbaImage {
    let (bytes, format): (&[u8], _) = match treatment {
        Photo::Gradient => (
            include_bytes!("../assets/gradient.jpg"),
            image::ImageFormat::Jpeg,
        ),
        Photo::Sail => (
            include_bytes!("../assets/sail.jpg"),
            image::ImageFormat::Jpeg,
        ),
        Photo::Intact | Photo::Lavender | Photo::Tide => (
            include_bytes!("../assets/backdrop.png"),
            image::ImageFormat::Png,
        ),
    };
    let image = image::load_from_memory_with_format(bytes, format)
        .expect("bundled backdrop decodes")
        .to_rgba8();
    let target = match treatment {
        Photo::Intact | Photo::Gradient | Photo::Sail => return image,
        Photo::Lavender => corner_violet(&image),
        Photo::Tide => surrounding_blue(&image),
    };
    let (width, height) = image.dimensions();
    let luma: Vec<f32> = image.pixels().map(lightness).collect();
    let mask = softened(
        luma.iter()
            .map(|&value| smoothstep(0.48, 0.84, value))
            .collect(),
        width as usize,
        5,
    );
    let lift = match treatment {
        Photo::Lavender => 0.68,
        _ => 0.72,
    };
    let brightest = target.iter().copied().fold(f32::MIN, f32::max);
    let target = target.map(|channel| channel * lift / brightest);
    RgbaImage::from_fn(width, height, |column, row| {
        let index = (row * width + column) as usize;
        let source = image.get_pixel(column, row);
        let weight = (mask[index] * 1.1).min(1.);
        let tone = 0.92 + 0.7 * (luma[index] - 0.78);
        let [r, g, b] = [0, 1, 2].map(|channel| {
            let original = source[channel] as f32 / 255.;
            let recolored = (target[channel] * tone).clamp(0., 1.);
            original + (recolored - original) * weight
        });
        pixel([r, g, b], 1.)
    })
}

fn lightness(pixel: &Rgba<u8>) -> f32 {
    (0.3 * pixel[0] as f32 + 0.59 * pixel[1] as f32 + 0.11 * pixel[2] as f32) / 255.
}

fn mean(colors: impl Iterator<Item = [f32; 3]>) -> [f32; 3] {
    let (sum, count) = colors.fold(([0.; 3], 0.), |(sum, count), color| {
        (
            [0, 1, 2].map(|channel| sum[channel] + color[channel]),
            count + 1.,
        )
    });
    sum.map(|channel| channel / f32::max(count, 1.))
}

fn channels_of(pixel: &Rgba<u8>) -> [f32; 3] {
    [0, 1, 2].map(|channel| pixel[channel] as f32 / 255.)
}

fn corner_violet(image: &RgbaImage) -> [f32; 3] {
    let (width, height) = image.dimensions();
    let corners: Vec<[f32; 3]> = image
        .enumerate_pixels()
        .filter(|(x, y, _)| *y >= height * 3 / 4 && (*x < width * 3 / 10 || *x >= width * 7 / 10))
        .map(|(_, _, pixel)| channels_of(pixel))
        .collect();
    let violet = |[r, g, b]: [f32; 3]| (r + b) / 2. - g;
    let mut scores: Vec<f32> = corners.iter().copied().map(violet).collect();
    scores.sort_by(f32::total_cmp);
    let cutoff = scores[scores.len() * 4 / 5];
    mean(corners.into_iter().filter(|color| violet(*color) >= cutoff))
}

fn surrounding_blue(image: &RgbaImage) -> [f32; 3] {
    mean(image.pixels().map(channels_of).filter(|&[r, g, b]| {
        let high = r.max(g).max(b);
        let saturation = (high - r.min(g).min(b)) / high.max(1e-6);
        saturation > 0.3 && high > 0.45 && high < 0.8 && b >= r
    }))
}

fn softened(mut values: Vec<f32>, width: usize, radius: usize) -> Vec<f32> {
    let height = values.len() / width;
    for _ in 0..3 {
        values = blurred(&values, width, height, radius, 1, width);
        values = blurred(&values, height, width, radius, width, 1);
    }
    values
}

fn blurred(
    values: &[f32],
    length: usize,
    lines: usize,
    radius: usize,
    step: usize,
    stride: usize,
) -> Vec<f32> {
    let mut out = vec![0.; values.len()];
    let span = (2 * radius + 1) as f32;
    for line in 0..lines {
        let at = |index: isize| {
            values[line * stride + index.clamp(0, length as isize - 1) as usize * step]
        };
        let mut sum: f32 = (-(radius as isize)..=radius as isize).map(at).sum();
        for index in 0..length {
            out[line * stride + index * step] = sum / span;
            sum += at(index as isize + radius as isize + 1) - at(index as isize - radius as isize);
        }
    }
    out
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

fn screen_side(pitch: u32) -> u32 {
    pitch * (SCREEN_TILE / pitch)
}

fn dot_screen(ground: u32, ink: f32, pitch: u32) -> RgbaImage {
    let color = channels(ground);
    let cell = pitch as f32;
    let radius = 0.5 * cell * ink.sqrt();
    let side = screen_side(pitch);
    RgbaImage::from_fn(side, side, |column, row| {
        let offset = |at: u32| (at % pitch) as f32 + 0.5 - cell / 2.;
        let distance = offset(column).hypot(offset(row));
        let dot = (radius - distance + 0.5).clamp(0., 1.);
        pixel(color, SCREEN_GAP * (1. - dot))
    })
}

fn grain(side: u32) -> RgbaImage {
    let mut state = 0x9e37_79b9_u32;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state >> 8) as f32 / (1u32 << 24) as f32
    };
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for _ in 0..side * side {
        let sample = next() + next() + next() + next() - 2.;
        let shade = if next() < LIGHT_GRAIN { 255 } else { 0 };
        let alpha = (sample.abs() * 28.).min(58.) as u8;
        pixels.extend([shade, shade, shade, alpha]);
    }
    RgbaImage::from_raw(side, side, pixels).expect("grain buffer matches its size")
}

#[cfg(test)]
mod tests {
    use super::{
        BAND, BANDS, BLEED, Field, LIGHT_GRAIN, PITCHES, SCREEN_GAP, Sprite, advances, arrange,
        bordered, curve, dot_screen, footprint, grain, lightness, photo, screen_side, shade,
        softened, squeezed,
    };
    use crate::look::{Look, Motion, Photo, Shape};
    use gpui::{Bounds, Pixels, point, px, size};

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
        sprite: &Sprite,
        image: Bounds<Pixels>,
        clip: Option<Bounds<Pixels>>,
        scale: f32,
    ) {
        let texels = sprite.texels();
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
    fn sprites_only_sample_their_own_texels_at_any_scale() {
        let windows = [
            (1280., 800.),
            (1093.6, 614.4),
            (731.2, 1001.6),
            (1536., 864.),
        ];
        let scales = [1., 1.25, 1.5, 1.75, 2.25];
        for look in Look::ALL {
            let field = Field::new(look);
            let palette = look.palette();
            for (width, height) in windows {
                let bounds = Bounds::new(point(px(0.), px(0.)), size(px(width), px(height)));
                for clock in [0., 3.7, 19.1, 211.4] {
                    let placed = arrange(palette.forms, bounds, clock);
                    let pane = Bounds::new(point(px(41.3), px(61.7)), size(px(517.2), px(300.9)));
                    for &scale in &scales {
                        for (sprite, rect) in field.forms.iter().zip(&placed) {
                            assert_stays_inside(sprite, *rect, None, scale);
                        }
                        for band in 0..=BANDS {
                            let rect = pane.inset(px(band as f32 * BAND));
                            let shift = 7. * (1. - band as f32 / BANDS as f32).powi(2);
                            let half = pane.size.map(|side| f32::from(side) / 2.);
                            let squeeze = (
                                half.width / (half.width + shift),
                                half.height / (half.height + shift),
                            );
                            for (sprite, image) in field.forms.iter().zip(&placed) {
                                let bent = squeezed(*image, pane.center(), squeeze);
                                assert_stays_inside(sprite, bent, Some(rect), scale);
                            }
                            for (sprite, image) in field.glints(pane, band) {
                                assert_stays_inside(sprite, image, Some(rect), scale);
                            }
                        }
                        let tiles = field.screens.iter().chain([&field.grain]);
                        for tile in tiles {
                            let side = px(tile.texels().width as f32 / scale);
                            for step in 0..6 {
                                let at = side * step as f32;
                                let cell = Bounds::new(point(at, at), size(side, side));
                                assert_stays_inside(tile, cell, None, scale);
                                let (shown, source) = footprint(tile.texels(), cell, None);
                                let padded = tile.texels().width + 2 * BLEED;
                                for (_, texel) in
                                    reach(padded, axes(shown)[1], axes(source)[1], scale)
                                {
                                    let offset = (texel - 0.5) - (texel - 0.5).round();
                                    assert!(offset.abs() < 1e-3, "tile blurs by {offset}");
                                }
                            }
                        }
                    }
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

    #[test]
    fn only_drifting_looks_advance_and_only_while_foreground() {
        assert!(advances(Motion::Drift, true));
        assert!(!advances(Motion::Drift, false));
        assert!(!advances(Motion::Still, true));
        assert!(!advances(Motion::Still, false));
        assert!(!advances(Look::Gradient.palette().motion, true));
        assert!(!advances(Look::Sail.palette().motion, true));
        assert!(advances(Look::Night.palette().motion, true));
        assert!(advances(Look::Dream.palette().motion, true));
    }

    #[test]
    fn dot_screens_open_crisp_round_holes_on_whole_pixels() {
        for pitch in PITCHES {
            let tile = dot_screen(0x102f2e, 0.86, pitch);
            let side = screen_side(pitch);
            assert_eq!(tile.dimensions(), (side, side));
            assert_eq!(side % pitch, 0);
            assert!(side >= 200);
            let gap = (SCREEN_GAP * 255.).round() as u8;
            for cell in [0, pitch, side - pitch] {
                let center = tile.get_pixel(cell + pitch / 2, cell + pitch / 2);
                assert!(center[3] <= 30, "pitch {pitch} center alpha {}", center[3]);
                let corner = tile.get_pixel(cell, cell)[3];
                if pitch >= 6 {
                    assert_eq!(corner, gap, "pitch {pitch} corner");
                } else {
                    assert!(corner >= center[3] + 90, "pitch {pitch} corner {corner}");
                }
                assert_eq!(&center.0[..3], &[0x10, 0x2f, 0x2e]);
            }
            if pitch >= 6 {
                let partial = tile.pixels().filter(|p| p[3] > 2 && p[3] < gap - 2).count();
                assert!(partial * 2 < (side * side) as usize, "pitch {pitch} blurs");
            }
        }
    }

    #[test]
    fn wallpapers_decode_to_the_backdrop_aspect() {
        for treatment in [Photo::Gradient, Photo::Sail] {
            let image = photo(treatment);
            let (width, height) = image.dimensions();
            assert!(height >= 700, "{height}");
            assert!((width as f32 / height as f32 - 1.5).abs() < 0.01);
        }
    }

    #[test]
    fn grain_is_fine_monochrome_noise_that_leans_dark_without_hiding_the_field() {
        let tile = grain(64);
        let alphas: Vec<f32> = tile.pixels().map(|pixel| pixel[3] as f32).collect();
        assert!(
            tile.pixels()
                .all(|pixel| pixel[0] == pixel[1] && pixel[1] == pixel[2])
        );
        assert!(alphas.iter().all(|&alpha| alpha <= 58.));
        let mean = alphas.iter().sum::<f32>() / alphas.len() as f32;
        assert!((8. ..18.).contains(&mean), "mean grain opacity {mean}");
        let light = tile.pixels().filter(|pixel| pixel[0] == 255).count();
        assert!((light as f32 / alphas.len() as f32 - LIGHT_GRAIN).abs() < 0.05);
    }

    #[test]
    fn curves_pass_through_their_control_points_and_hold_flat_past_the_ends() {
        let points = [[0., 0.2], [0.5, 0.8], [1., 0.4]];
        assert!((curve(&points, 0.5) - 0.8).abs() < 1e-5);
        assert!((curve(&points, -1.) - 0.2).abs() < 1e-5);
        assert!((curve(&points, 2.) - 0.4).abs() < 1e-5);
    }

    #[test]
    fn softening_keeps_flat_fields_flat_and_spreads_spikes() {
        let flat = softened(vec![0.5; 64], 8, 2);
        assert!(flat.iter().all(|value| (value - 0.5).abs() < 1e-5));
        let mut spike = vec![0.; 64];
        spike[27] = 1.;
        let spread = softened(spike, 8, 1);
        assert!(spread[27] < 1. && spread[26] > 0. && spread[19] > 0.);
    }

    #[test]
    fn photo_treatments_tone_down_only_the_bright_center() {
        let original = photo(Photo::Intact);
        let brightest = |image: &image::RgbaImage| image.pixels().map(lightness).fold(0., f32::max);
        for treatment in [Photo::Lavender, Photo::Tide] {
            let treated = photo(treatment);
            assert_eq!(treated.dimensions(), original.dimensions());
            assert!(brightest(&treated) < brightest(&original) - 0.15);
            assert!(
                original
                    .pixels()
                    .zip(treated.pixels())
                    .filter(|(before, _)| lightness(before) < 0.3)
                    .all(|(before, after)| (0..3).all(|c| before[c].abs_diff(after[c]) <= 3))
            );
        }
    }

    #[test]
    fn every_form_fades_to_nothing_at_its_sprite_border() {
        for look in Look::ALL {
            for form in look.palette().forms {
                if matches!(form.shape, Shape::Photo(_)) {
                    continue;
                }
                let sprite = shade(form);
                let (width, height) = sprite.dimensions();
                let border = (0..width)
                    .flat_map(|x| [(x, 0), (x, height - 1)])
                    .chain((0..height).flat_map(|y| [(0, y), (width - 1, y)]));
                assert!(
                    border
                        .map(|(x, y)| sprite.get_pixel(x, y)[3])
                        .all(|a| a <= 2)
                );
            }
        }
    }
}
