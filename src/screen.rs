use crate::look::Screen;
use image::RgbaImage;
use std::{f32::consts::SQRT_2, thread};

const REACH: f32 = 0.62;
const NARROWEST: f32 = 3.;
const SOFTNESS: f32 = 1.;
const FADE_FROM: f32 = 0.25;
const FREQUENCY: f32 = 0.65;
const OCTAVES: usize = 5;
const FLOOR: f32 = -0.098;
const SPAN: f32 = 0.33;
const MORPH: f32 = 0.004;
const WANDER: f32 = 0.07;
const WANDER_RATE: f32 = 0.07;
const BEAM: f32 = 0.88;
const BEAM_WIDTH: f32 = 0.31;
const BEAM_TILT: f32 = 0.6;
const BEAM_OFFSET: f32 = 0.145;
const BEAM_SWAY: f32 = 0.1;
const BEAM_RATE: f32 = 0.1047;
const BEAM_PHASE: f32 = -1.257;
const BEAM_FALLOFF: [f32; 2] = [0.2, 1.05];

#[derive(Clone, Copy)]
struct Dot {
    radius: f32,
    color: [f32; 3],
}

struct Lattice {
    pitch: f32,
    center: [f32; 2],
    first: [i32; 2],
    span: usize,
}

impl Lattice {
    fn new(width: u32, height: u32, dots: f32) -> Self {
        let pitch = (height as f32 / dots).max(NARROWEST);
        let center = [width as f32 / 2., height as f32 / 2.];
        let reach = ((center[0] + center[1]) / SQRT_2 / pitch).ceil() as i32 + 1;
        Self {
            pitch,
            center,
            first: [-reach, -reach],
            span: (2 * reach + 1) as usize,
        }
    }

    fn turned(&self, x: f32, y: f32) -> [f32; 2] {
        let (x, y) = (x - self.center[0], y - self.center[1]);
        [(x + y) / SQRT_2 / self.pitch, (x - y) / SQRT_2 / self.pitch]
    }

    fn middle(&self, cell: [i32; 2]) -> [f32; 2] {
        let (u, v) = (
            (cell[0] as f32 + 0.5) * self.pitch,
            (cell[1] as f32 + 0.5) * self.pitch,
        );
        [
            self.center[0] + (u + v) / SQRT_2,
            self.center[1] + (u - v) / SQRT_2,
        ]
    }

    fn slot(&self, cell: [i32; 2]) -> usize {
        (cell[0] - self.first[0]) as usize * self.span + (cell[1] - self.first[1]) as usize
    }

    fn cell(&self, slot: usize) -> [i32; 2] {
        [
            (slot / self.span) as i32 + self.first[0],
            (slot % self.span) as i32 + self.first[1],
        ]
    }
}

pub fn etch(screen: &Screen, ground: u32, width: u32, height: u32, clock: f32) -> RgbaImage {
    let lattice = Lattice::new(width, height, screen.dots);
    let time = clock * screen.speed;
    let ramp = [ground, screen.colors[0], screen.colors[1], screen.colors[2]].map(channels);
    let bounds = [width as f32, height as f32];
    let dots = spread(lattice.span * lattice.span, |slot| {
        let [x, y] = lattice.middle(lattice.cell(slot));
        if x < -lattice.pitch
            || y < -lattice.pitch
            || x > bounds[0] + lattice.pitch
            || y > bounds[1] + lattice.pitch
        {
            return Dot {
                radius: 0.,
                color: ramp[0],
            };
        }
        let at = [
            (x - bounds[0] / 2.) / bounds[1],
            (y - bounds[1] / 2.) / bounds[1],
        ];
        let ink = inked(screen, at, time);
        Dot {
            radius: REACH * lattice.pitch * ink.sqrt(),
            color: tinted(&ramp, ink),
        }
    });
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let rows: Vec<&mut [u8]> = pixels.chunks_mut((width * 4) as usize).collect();
    let workers = workers();
    let per = rows.len().div_ceil(workers).max(1);
    thread::scope(|scope| {
        let mut rows = rows.into_iter().enumerate().peekable();
        while rows.peek().is_some() {
            let batch: Vec<_> = rows.by_ref().take(per).collect();
            let (lattice, dots, ground) = (&lattice, &dots, ramp[0]);
            scope.spawn(move || {
                for (y, row) in batch {
                    for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let [u, v] = lattice.turned(x as f32 + 0.5, y as f32 + 0.5);
                        let cell = [u.floor() as i32, v.floor() as i32];
                        let dot = dots[lattice.slot(cell)];
                        let distance = (u - cell[0] as f32 - 0.5).hypot(v - cell[1] as f32 - 0.5)
                            * lattice.pitch;
                        let cover =
                            1. - smoothstep(dot.radius - SOFTNESS, dot.radius + SOFTNESS, distance);
                        let color = mix(ground, dot.color, cover);
                        pixel.copy_from_slice(&byte(color));
                    }
                }
            });
        }
    });
    RgbaImage::from_raw(width, height, pixels).expect("screen buffer matches its size")
}

fn inked(screen: &Screen, at: [f32; 2], time: f32) -> f32 {
    let lit =
        screen.ink * light(at, time, screen.scale, screen.seed) + screen.shaft * beam(at, time);
    let dim = 1. - screen.fade * smoothstep(FADE_FROM, 1., at[1] + 0.5);
    (lit * dim).clamp(0., 1.)
}

fn light(at: [f32; 2], time: f32, scale: f32, seed: u32) -> f32 {
    let level = ((cloud(at, time, scale, seed) - FLOOR) / SPAN).clamp(0., 1.);
    (level + smoothstep(0., 1., level)) / 2.
}

fn cloud(at: [f32; 2], time: f32, scale: f32, seed: u32) -> f32 {
    let turn = time * WANDER_RATE;
    let shift = [
        seed as f32 * 0.6180 % 97. + WANDER * turn.cos(),
        seed as f32 * 0.7549 % 89. + WANDER * turn.sin(),
    ];
    let mut point = [
        at[0] * FREQUENCY / scale + shift[0],
        at[1] * FREQUENCY / scale + shift[1],
        time * MORPH,
    ];
    let (mut total, mut weight, mut norm) = (0., 1., 0.);
    for _ in 0..OCTAVES {
        total += weight * gradient_noise(point);
        norm += weight;
        weight *= 0.5;
        point = [
            point[0] * 2.03 + 1.7,
            point[1] * 2.03 - 3.1,
            point[2] * 3. + 0.9,
        ];
    }
    total / norm
}

fn beam(at: [f32; 2], time: f32) -> f32 {
    let offset = BEAM_OFFSET + BEAM_SWAY * (time * BEAM_RATE + BEAM_PHASE).sin();
    let across = at[0] * BEAM_TILT.cos() - at[1] * BEAM_TILT.sin() - offset;
    let [from, to] = BEAM_FALLOFF;
    BEAM * (-(across / BEAM_WIDTH).powi(2)).exp() * (1. - smoothstep(from, to, at[1] + 0.5))
}

fn gradient_noise([x, y, z]: [f32; 3]) -> f32 {
    let cell = [x.floor(), y.floor(), z.floor()];
    let local = [x - cell[0], y - cell[1], z - cell[2]];
    let base = cell.map(|value| value as i32);
    let ease = local.map(|t| t * t * t * (t * (t * 6. - 15.) + 10.));
    let corner = |dx: i32, dy: i32, dz: i32| {
        let hash = scramble(base[0] + dx, base[1] + dy, base[2] + dz);
        let offset = [
            local[0] - dx as f32,
            local[1] - dy as f32,
            local[2] - dz as f32,
        ];
        let (a, b) = match hash % 12 {
            0 => (offset[0], offset[1]),
            1 => (-offset[0], offset[1]),
            2 => (offset[0], -offset[1]),
            3 => (-offset[0], -offset[1]),
            4 => (offset[0], offset[2]),
            5 => (-offset[0], offset[2]),
            6 => (offset[0], -offset[2]),
            7 => (-offset[0], -offset[2]),
            8 => (offset[1], offset[2]),
            9 => (-offset[1], offset[2]),
            10 => (offset[1], -offset[2]),
            _ => (-offset[1], -offset[2]),
        };
        a + b
    };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let face = |dz| {
        lerp(
            lerp(corner(0, 0, dz), corner(1, 0, dz), ease[0]),
            lerp(corner(0, 1, dz), corner(1, 1, dz), ease[0]),
            ease[1],
        )
    };
    lerp(face(0), face(1), ease[2])
}

fn scramble(x: i32, y: i32, z: i32) -> u32 {
    let mut hash = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    hash ^= hash >> 15;
    hash = hash.wrapping_mul(0x2c1b_3c6d);
    hash ^= hash >> 12;
    hash
}

fn tinted(ramp: &[[f32; 3]; 4], ink: f32) -> [f32; 3] {
    let along = ink * 2.;
    let step = (along.floor() as usize).min(1);
    mix(ramp[step + 1], ramp[step + 2], along - step as f32)
}

fn spread<T: Send + Copy>(count: usize, make: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let workers = workers();
    let per = count.div_ceil(workers).max(1);
    thread::scope(|scope| {
        let jobs: Vec<_> = (0..count)
            .step_by(per)
            .map(|start| {
                let make = &make;
                scope.spawn(move || {
                    (start..(start + per).min(count))
                        .map(make)
                        .collect::<Vec<T>>()
                })
            })
            .collect();
        jobs.into_iter()
            .flat_map(|job| job.join().expect("screen cells render"))
            .collect()
    })
}

fn workers() -> usize {
    thread::available_parallelism()
        .map_or(4, |count| count.get())
        .min(8)
}

fn smoothstep(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn mix(from: [f32; 3], to: [f32; 3], amount: f32) -> [f32; 3] {
    [0, 1, 2].map(|channel| from[channel] + (to[channel] - from[channel]) * amount)
}

fn channels(color: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((color >> shift) & 0xff) as f32)
}

fn byte(color: [f32; 3]) -> [u8; 4] {
    let [r, g, b] = color.map(|channel| channel.round().clamp(0., 255.) as u8);
    [r, g, b, 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(seed: u32, time: f32) -> Vec<f32> {
        let mut values = vec![];
        for row in 0..100 {
            for column in 0..141 {
                let at = [(column as f32 - 70.) / 100., (row as f32 - 50.) / 100.];
                values.push(light(at, time, 1., seed));
            }
        }
        values
    }

    fn correlation(a: &[f32], b: &[f32]) -> f32 {
        let n = a.len() as f32;
        let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
        let cov: f32 = a.iter().zip(b).map(|(x, y)| (x - ma) * (y - mb)).sum();
        let va: f32 = a.iter().map(|x| (x - ma).powi(2)).sum();
        let vb: f32 = b.iter().map(|y| (y - mb).powi(2)).sum();
        cov / (va * vb).sqrt()
    }

    fn lagged(values: &[f32], lag: [i32; 2]) -> (Vec<f32>, Vec<f32>) {
        let (mut a, mut b) = (vec![], vec![]);
        for row in 0..100i32 {
            for column in 0..141i32 {
                let (x, y) = (column + lag[0], row + lag[1]);
                if (0..141).contains(&x) && (0..100).contains(&y) {
                    a.push(values[(row * 141 + column) as usize]);
                    b.push(values[(y * 141 + x) as usize]);
                }
            }
        }
        (a, b)
    }

    fn night(dots: f32) -> Screen {
        Screen {
            colors: [0x496e82, 0xbb5f4d, 0xf3d28e],
            scale: 1.,
            shaft: 0.,
            speed: 0.6,
            dots,
            ink: 0.5,
            fade: 0.,
            seed: 21,
        }
    }

    const GROUND: u32 = 0x102f2e;

    fn ink_of(color: [u8; 4]) -> f32 {
        let ramp = [0x496e82, 0xbb5f4d, 0xf3d28e].map(channels);
        let color = [color[0], color[1], color[2]].map(f32::from);
        (0..2)
            .map(|step| {
                let (a, b) = (ramp[step], ramp[step + 1]);
                let along: f32 = (0..3)
                    .map(|c| (b[c] - a[c]) * (color[c] - a[c]))
                    .sum::<f32>()
                    / (0..3).map(|c| (b[c] - a[c]).powi(2)).sum::<f32>();
                let along = along.clamp(0., 1.);
                let miss: f32 = (0..3)
                    .map(|c| (a[c] + (b[c] - a[c]) * along - color[c]).powi(2))
                    .sum();
                (miss, (step as f32 + along) / 2.)
            })
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|(_, ink)| ink)
            .expect("two ramp steps")
    }

    #[test]
    fn dots_sit_on_a_diagonal_lattice_and_grow_with_the_square_root_of_ink() {
        let (width, height) = (1301, 920);
        let screen = night(60.);
        let image = etch(&screen, GROUND, width, height, 12.);
        let lattice = Lattice::new(width, height, screen.dots);
        assert!((lattice.pitch - 920. / 60.).abs() < 1e-4);
        let ground = channels(GROUND);
        let mut checked = 0;
        for slot in (0..lattice.span * lattice.span).step_by(7) {
            let [x, y] = lattice.middle(lattice.cell(slot));
            if x < 20. || y < 20. || x > width as f32 - 20. || y > height as f32 - 20. {
                continue;
            }
            let center = image.get_pixel(x as u32, y as u32).0;
            let ink = ink_of(center);
            let radius = REACH * lattice.pitch * ink.sqrt();
            if !(2.5..0.68 * lattice.pitch).contains(&radius) {
                continue;
            }
            let row = y as u32;
            let edge = (0..16)
                .map(|step| x.floor() as u32 + step)
                .find(|&column| {
                    let pixel = image.get_pixel(column, row).0;
                    let travelled: f32 = (0..3)
                        .map(|c| {
                            (pixel[c] as f32 - ground[c]) / (center[c] as f32 - ground[c]).max(1.)
                        })
                        .sum::<f32>()
                        / 3.;
                    travelled < 0.5
                })
                .expect("dot edge within reach") as f32;
            assert!(
                (edge - 0.5 - x - radius).abs() < 1.1,
                "edge {edge} center {x} radius {radius}"
            );
            checked += 1;
        }
        assert!(checked > 200, "{checked}");
        let corner = lattice.middle([0, 0]);
        let gap = image.get_pixel(
            (corner[0] + lattice.pitch / SQRT_2) as u32,
            corner[1] as u32,
        );
        let hole = ink_of(image.get_pixel(corner[0] as u32, corner[1] as u32).0);
        if hole < 0.8 {
            assert_eq!(&gap.0[..3], &[0x10, 0x2f, 0x2e]);
        }
    }

    #[test]
    fn ink_runs_from_color_two_to_four_and_the_gaps_stay_ground() {
        let ramp = [GROUND, 0x496e82, 0xbb5f4d, 0xf3d28e].map(channels);
        assert_eq!(tinted(&ramp, 0.), ramp[1]);
        assert_eq!(tinted(&ramp, 0.5), ramp[2]);
        assert_eq!(tinted(&ramp, 1.), ramp[3]);
        let image = etch(&night(161.), GROUND, 640, 400, 30.);
        let ground = image
            .pixels()
            .filter(|pixel| pixel.0 == [0x10, 0x2f, 0x2e, 0xff])
            .count();
        assert!(ground * 10 > (640 * 400) as usize, "{ground}");
    }

    #[test]
    fn fade_darkens_only_below_the_top_quarter_and_the_shaft_adds_after_ink() {
        let screen = Screen {
            shaft: 0.7,
            fade: 0.64,
            ink: 0.86,
            ..night(161.)
        };
        for at in [[-0.4, -0.45], [0.1, -0.3], [0.3, -0.26]] {
            let bright = inked(&Screen { fade: 0., ..screen }, at, 9.);
            assert_eq!(inked(&screen, at, 9.), bright);
        }
        let low = [0.2, 0.45];
        let raw = (screen.ink * light(low, 9., 1., 21) + screen.shaft * beam(low, 9.)).min(1.);
        let dimmed = 1. - screen.fade * smoothstep(FADE_FROM, 1., 0.95);
        assert!((inked(&screen, low, 9.) - raw * dimmed).abs() < 1e-6);
        let open = Screen { fade: 0., ..screen };
        let core = [-0.21, -0.4];
        assert!(beam(core, 0.) > 0.85 * BEAM, "{}", beam(core, 0.));
        assert!(beam([0.6, -0.4], 0.) < 0.02);
        let dark = inked(&Screen { shaft: 0., ..open }, core, 0.);
        let lit = inked(&open, core, 0.);
        assert!((lit - (dark + open.shaft * beam(core, 0.)).min(1.)).abs() < 1e-6);
    }

    #[test]
    fn the_shaft_sways_about_its_measured_line() {
        let offsets: Vec<f32> = (0..60)
            .map(|step| BEAM_OFFSET + BEAM_SWAY * (step as f32 * BEAM_RATE + BEAM_PHASE).sin())
            .collect();
        let (low, high) = offsets
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        assert!((low - 0.045).abs() < 0.01 && (high - 0.245).abs() < 0.01);
        assert!((offsets[0] - 0.05).abs() < 0.01);
    }

    #[test]
    fn small_frames_keep_three_pixels_between_dots() {
        assert_eq!(Lattice::new(300, 200, 161.).pitch, NARROWEST);
        assert!((Lattice::new(1600, 966, 161.).pitch - 6.).abs() < 1e-4);
    }

    #[test]
    fn frames_repeat_at_one_clock_and_drift_between_clocks() {
        let screen = night(161.);
        let first = etch(&screen, GROUND, 320, 200, 4.);
        assert_eq!(first, etch(&screen, GROUND, 320, 200, 4.));
        assert_ne!(first, etch(&screen, GROUND, 320, 200, 5.));
        let held = Screen {
            speed: 0.,
            ..screen
        };
        assert_eq!(
            etch(&held, GROUND, 320, 200, 4.),
            etch(&held, GROUND, 320, 200, 90.)
        );
    }

    #[test]
    fn the_light_field_tracks_statistics_sampled_from_the_reference() {
        let seeds = [21u32, 150, 400, 650, 900, 1150, 1400, 1650, 1900];
        let mut all = vec![];
        let mut lags = [0f32; 7];
        let units = [2, 5, 10, 20, 30, 40, 50];
        for &seed in &seeds {
            let values = frame(seed, 36.);
            all.extend(values.iter().copied());
            for (slot, &lag) in units.iter().enumerate() {
                let diagonal = (lag as f32 / SQRT_2).round() as i32;
                for direction in [
                    [lag, 0],
                    [0, lag],
                    [diagonal, diagonal],
                    [diagonal, -diagonal],
                ] {
                    let (a, b) = lagged(&values, direction);
                    lags[slot] += correlation(&a, &b) / (4 * seeds.len()) as f32;
                }
            }
        }
        all.sort_by(f32::total_cmp);
        let quantiles =
            [0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9].map(|q| all[(all.len() as f32 * q) as usize]);
        let sampled = [0.071, 0.149, 0.263, 0.378, 0.509, 0.641, 0.754, 0.904];
        for (ours, theirs) in quantiles.iter().zip(sampled) {
            assert!((ours - theirs).abs() < 0.06, "quantiles {quantiles:?}");
        }
        let empty = all.iter().filter(|v| **v < 0.005).count() as f32 / all.len() as f32;
        assert!((empty - 0.144).abs() < 0.04, "empty {empty}");
        let sampled = [0.990, 0.950, 0.857, 0.662, 0.443, 0.278, 0.152];
        for (ours, theirs) in lags.iter().zip(sampled) {
            assert!((ours - theirs).abs() < 0.07, "lags {lags:?}");
        }
        let after = |seconds: f32| {
            let mut sum = 0.;
            for &seed in &seeds {
                for start in [0., 50., 100.] {
                    sum += correlation(
                        &frame(seed, start * 0.6),
                        &frame(seed, (start + seconds) * 0.6),
                    );
                }
            }
            sum / (3 * seeds.len()) as f32
        };
        let (soon, later) = (after(20.), after(90.));
        assert!((0.7..0.9).contains(&soon), "20 s {soon}");
        assert!((0.35..0.65).contains(&later), "90 s {later}");
    }
}
