use crate::look::{Light, Patch, Screen};
use image::RgbaImage;
use std::{
    f32::consts::{SQRT_2, TAU},
    thread,
};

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
const GRIT: f32 = 3.;
const GAIN: f32 = 1.5;
const VEIN: f32 = 1.2;
const DUSK: f32 = 0.08;
const WARP: f32 = 0.25;
const PEAK: f32 = 0.74;
const SWELL: f32 = 0.3;
const PULSE: f32 = 0.2;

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
        let ink = inked(screen, at, time, bounds[0] / bounds[1]);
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

fn inked(screen: &Screen, at: [f32; 2], time: f32, aspect: f32) -> f32 {
    let lit = match screen.light {
        Light::Shaft(shaft) => {
            screen.ink * light(at, time, screen.scale, screen.seed) + shaft * beam(at, time)
        }
        Light::Patches(patches) => screen.ink * scattered(patches, screen, at, time, aspect),
    };
    let dim = 1. - screen.fade * smoothstep(FADE_FROM, 1., at[1] + 0.5);
    (lit * dim).clamp(0., 1.)
}

fn scattered(patches: &[Patch], screen: &Screen, at: [f32; 2], time: f32, aspect: f32) -> f32 {
    let seed = screen.seed;
    let bent = [
        at[0] + WARP * cloud(at, time, screen.scale, seed + 7),
        at[1] + WARP * cloud(at, time, screen.scale, seed + 13),
    ];
    let glow: f32 = patches
        .iter()
        .map(|patch| shine(patch, bent, time, aspect))
        .sum();
    let grit = (1. + GRIT * cloud(at, time, screen.scale, seed)).max(0.);
    let vein = (1. + VEIN * cloud(at, time, screen.scale / 2., seed + 29)).clamp(0., 1.);
    PEAK * (1. - (-GAIN * glow * grit).exp()) * vein + DUSK * light(at, time, 1., seed)
}

fn shine(patch: &Patch, at: [f32; 2], time: f32, aspect: f32) -> f32 {
    let turn = TAU * time / patch.period;
    let center = [
        patch.home[0] * aspect + patch.roam[0] * turn.sin(),
        patch.home[1] + patch.roam[1] * (0.73 * turn).sin(),
    ];
    let size = patch.size * (1. + SWELL * (1.31 * turn).sin());
    let strength = patch.strength * (1. + PULSE * (0.57 * turn).sin());
    let distance = (at[0] - center[0]).hypot(at[1] - center[1]);
    strength * (-(distance / size).powi(2)).exp()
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
    use crate::look::{Finish, Look};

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
            light: Light::Shaft(0.),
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
            light: Light::Shaft(0.7),
            fade: 0.64,
            ink: 0.86,
            ..night(161.)
        };
        for at in [[-0.4, -0.45], [0.1, -0.3], [0.3, -0.26]] {
            let bright = inked(&Screen { fade: 0., ..screen }, at, 9., 1.5);
            assert_eq!(inked(&screen, at, 9., 1.5), bright);
        }
        let low = [0.2, 0.45];
        let raw = (screen.ink * light(low, 9., 1., 21) + 0.7 * beam(low, 9.)).min(1.);
        let dimmed = 1. - screen.fade * smoothstep(FADE_FROM, 1., 0.95);
        assert!((inked(&screen, low, 9., 1.5) - raw * dimmed).abs() < 1e-6);
        let open = Screen { fade: 0., ..screen };
        let core = [-0.21, -0.4];
        assert!(beam(core, 0.) > 0.85 * BEAM, "{}", beam(core, 0.));
        assert!(beam([0.6, -0.4], 0.) < 0.02);
        let dark = inked(
            &Screen {
                light: Light::Shaft(0.),
                ..open
            },
            core,
            0.,
            1.5,
        );
        let lit = inked(&open, core, 0., 1.5);
        assert!((lit - (dark + 0.7 * beam(core, 0.)).min(1.)).abs() < 1e-6);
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

    const REFERENCE: [[f32; 12]; 8] = [
        [
            0.08, 0.14, 0.31, 0.49, 0.67, 0.92, 0.95, 0.79, 0.73, 0.87, 0.66, 0.53,
        ],
        [
            0.08, 0.09, 0.21, 0.35, 0.43, 0.64, 0.95, 1.00, 0.86, 0.93, 0.58, 0.24,
        ],
        [
            0.06, 0.11, 0.15, 0.23, 0.29, 0.52, 0.92, 0.93, 0.80, 0.51, 0.52, 0.29,
        ],
        [
            0.14, 0.19, 0.19, 0.22, 0.30, 0.51, 0.87, 0.64, 0.47, 0.40, 0.40, 0.28,
        ],
        [
            0.32, 0.31, 0.39, 0.40, 0.47, 0.37, 0.29, 0.25, 0.27, 0.30, 0.29, 0.20,
        ],
        [
            0.35, 0.40, 0.44, 0.44, 0.38, 0.25, 0.13, 0.10, 0.12, 0.14, 0.16, 0.11,
        ],
        [
            0.34, 0.35, 0.34, 0.34, 0.35, 0.27, 0.14, 0.06, 0.03, 0.04, 0.05, 0.05,
        ],
        [
            0.27, 0.28, 0.27, 0.26, 0.27, 0.19, 0.09, 0.05, 0.01, 0.00, 0.00, 0.01,
        ],
    ];
    const ASPECT: f32 = 1.37;

    fn look_screen(look: Look) -> Screen {
        match look.palette().finish {
            Finish::Screen(screen) => screen,
            _ => panic!("{look:?} is a screen"),
        }
    }

    fn field(screen: &Screen, clock: f32, columns: usize, rows: usize) -> Vec<f32> {
        let time = clock * screen.speed;
        let mut cells = vec![];
        for row in 0..rows {
            for column in 0..columns {
                let mut sum = 0.;
                for sub in 0..16 {
                    let x = (column as f32 + (sub % 4) as f32 / 4. + 0.125) / columns as f32;
                    let y = (row as f32 + (sub / 4) as f32 / 4. + 0.125) / rows as f32;
                    sum += inked(screen, [(x - 0.5) * ASPECT, y - 0.5], time, ASPECT);
                }
                cells.push(sum / 16.);
            }
        }
        cells
    }

    fn quantile(values: &[f32], q: f32) -> f32 {
        let mut sorted = values.to_vec();
        sorted.sort_by(f32::total_cmp);
        sorted[((sorted.len() - 1) as f32 * q) as usize]
    }

    fn summits(cells: &[f32], columns: usize, floor: f32) -> Vec<[usize; 2]> {
        let rows = cells.len() / columns;
        let mut found = vec![];
        for row in 0..rows {
            for column in 0..columns {
                let value = cells[row * columns + column];
                let highest = (-1..=1i32).all(|dr| {
                    (-1..=1i32).all(|dc| {
                        let (r, c) = (row as i32 + dr, column as i32 + dc);
                        (dr, dc) == (0, 0)
                            || !(0..rows as i32).contains(&r)
                            || !(0..columns as i32).contains(&c)
                            || cells[(r * columns as i32 + c) as usize] < value
                    })
                });
                if highest && value >= floor {
                    found.push([column, row]);
                }
            }
        }
        found
    }

    const PHASES: [f32; 8] = [0., 20., 45., 80., 130., 200., 300., 450.];

    struct Frame {
        coarse: Vec<f32>,
        fine: Vec<f32>,
    }

    impl Frame {
        fn of(look: Look, clock: f32) -> Self {
            let screen = look_screen(look);
            Self {
                coarse: field(&screen, clock, 12, 8),
                fine: field(&screen, clock, 48, 32),
            }
        }

        fn likeness(&self) -> f32 {
            correlation(&self.coarse, &REFERENCE.concat())
        }

        fn mean(&self) -> f32 {
            self.fine.iter().sum::<f32>() / self.fine.len() as f32
        }

        fn share(&self, test: impl Fn(f32) -> bool) -> f32 {
            self.fine.iter().filter(|v| test(**v)).count() as f32 / self.fine.len() as f32
        }

        fn lower(&self) -> f32 {
            self.fine[self.fine.len() / 2..].iter().sum::<f32>() / self.fine.iter().sum::<f32>()
        }

        fn centroid(&self) -> [f32; 2] {
            let total: f32 = self.fine.iter().sum();
            let mut at = [0., 0.];
            for (cell, value) in self.fine.iter().enumerate() {
                at[0] += (cell % 48) as f32 / 48. * value / total;
                at[1] += (cell / 48) as f32 / 32. * value / total;
            }
            at
        }
    }

    fn over_phases(look: Look) -> Vec<Frame> {
        PHASES.iter().map(|&clock| Frame::of(look, clock)).collect()
    }

    fn average(frames: &[Frame], measure: impl Fn(&Frame) -> f32) -> f32 {
        frames.iter().map(measure).sum::<f32>() / frames.len() as f32
    }

    #[test]
    fn night_and_dream_render_the_same_pixels_as_before_dream_v2() {
        let digest = |look: Look, clock: f32| {
            let image = etch(&look_screen(look), look.palette().base, 320, 200, clock);
            image
                .as_raw()
                .iter()
                .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
                    (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
                })
        };
        let recorded = [
            (Look::Night, 0., 0x6809_a050_923d_85bb),
            (Look::Night, 7.5, 0xdbfc_f8ac_2d5e_faeb),
            (Look::Night, 90., 0xf27e_ad19_ae0f_cc7d),
            (Look::Dream, 0., 0xff66_37f2_c389_b2bc),
            (Look::Dream, 7.5, 0x91fe_f395_877f_f1a7),
            (Look::Dream, 90., 0xdd0d_2fee_6d19_d599),
        ];
        for (look, clock, expected) in recorded {
            assert_eq!(digest(look, clock), expected, "{look:?} at {clock}");
        }
    }

    #[test]
    fn dream_v2_scatters_restrained_light_where_dream_pools_one_pale_blob() {
        let (old, new) = (over_phases(Look::Dream), over_phases(Look::DreamV2));
        assert!(old[0].share(|v| v >= 0.88) > 0.15);
        assert!(old[0].lower() < 0.25, "{}", old[0].lower());
        for (frame, clock) in new.iter().zip(PHASES) {
            let peak = quantile(&frame.fine, 0.99);
            assert!((0.6..0.82).contains(&peak), "peak {peak} at {clock}");
            assert_eq!(frame.share(|v| v >= 0.85), 0., "blown at {clock}");
            let valleys = frame.share(|v| v < 0.15);
            assert!(
                (0.1..0.45).contains(&valleys),
                "valleys {valleys} at {clock}"
            );
            assert!(frame.lower() > 0.22, "lower {} at {clock}", frame.lower());
            let summits = summits(&frame.coarse, 12, 0.3);
            assert!(summits.len() >= 2, "summits {summits:?} at {clock}");
        }
        assert!(average(&new, Frame::lower) > average(&old, Frame::lower) + 0.08);
        let blown = |frames: &[Frame]| average(frames, |frame| frame.share(|v| v >= 0.85));
        assert!(blown(&old) > 0.04 && blown(&new) == 0.);
    }

    #[test]
    fn dream_v2_opens_on_the_reference_layout_and_keeps_its_character() {
        let (old, new) = (over_phases(Look::Dream), over_phases(Look::DreamV2));
        assert!(new[0].likeness() > 0.75, "{}", new[0].likeness());
        assert!(new[0].likeness() > old[0].likeness() + 0.2);
        assert!(average(&new, Frame::likeness) > 0.6);
        assert!(average(&new, Frame::likeness) > average(&old, Frame::likeness) + 0.1);
        let reference: Vec<f32> = REFERENCE.concat().iter().map(|v| 0.08 + 0.72 * v).collect();
        let (mean, high) = (
            reference.iter().sum::<f32>() / reference.len() as f32,
            quantile(&reference, 0.9),
        );
        for (frame, clock) in new.iter().zip(PHASES) {
            assert!((frame.mean() - mean).abs() < 0.13, "mean at {clock}");
            assert!(
                (quantile(&frame.fine, 0.9) - high).abs() < 0.13,
                "high at {clock}"
            );
            assert!(frame.likeness() > 0.4, "likeness at {clock}");
        }
    }

    #[test]
    fn dream_v2_patches_glide_between_frames_and_rearrange_over_minutes() {
        for clock in PHASES {
            let (now, next) = (
                Frame::of(Look::DreamV2, clock),
                Frame::of(Look::DreamV2, clock + 1.),
            );
            assert!(correlation(&now.fine, &next.fine) > 0.97, "jump at {clock}");
            let later = Frame::of(Look::DreamV2, clock + 60.);
            assert!(
                correlation(&now.fine, &later.fine) < 0.9,
                "frozen at {clock}"
            );
        }
        let frames = over_phases(Look::DreamV2);
        let centroids: Vec<[f32; 2]> = frames.iter().map(Frame::centroid).collect();
        let travel = centroids
            .iter()
            .flat_map(|a| {
                centroids
                    .iter()
                    .map(move |b| (a[0] - b[0]).hypot(a[1] - b[1]))
            })
            .fold(0., f32::max);
        assert!(travel > 0.1, "{travel}");
        let brightest: std::collections::HashSet<usize> = frames
            .iter()
            .map(|frame| {
                (0..frame.coarse.len())
                    .max_by(|a, b| frame.coarse[*a].total_cmp(&frame.coarse[*b]))
                    .expect("cells")
            })
            .collect();
        assert!(brightest.len() >= 4, "{brightest:?}");
    }
}
