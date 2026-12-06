use image::RgbaImage;
use std::{
    f32::consts::{SQRT_2, TAU},
    thread,
};

pub const GROUND: u32 = 0x253e32;
struct Patch {
    home: [f32; 2],
    roam: [f32; 2],
    period: f32,
    size: f32,
    strength: f32,
}

const fn patch(home: [f32; 2], roam: [f32; 2], period: f32, size: f32, strength: f32) -> Patch {
    Patch {
        home,
        roam,
        period,
        size,
        strength,
    }
}

static PATCHES: [Patch; 7] = [
    patch([0.12, -0.3], [0.14, 0.1], 70., 0.3, 1.5),
    patch([0.3, -0.42], [-0.12, 0.12], 53., 0.22, 1.1),
    patch([-0.02, -0.4], [0.12, -0.1], 61., 0.2, 0.9),
    patch([0.04, -0.06], [-0.14, 0.1], 44., 0.17, 1.),
    patch([-0.28, 0.17], [0.12, -0.1], 66., 0.28, 1.2),
    patch([-0.42, 0.3], [0.1, -0.12], 49., 0.26, 1.),
    patch([0.38, -0.15], [-0.12, 0.14], 57., 0.17, 0.6),
];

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

pub fn bordered_bgra(width: u32, height: u32, clock: f32) -> RgbaImage {
    let lattice = Lattice::new(width, height, 161.);
    let time = clock * 0.6;
    let ramp = [GROUND, 0x45687d, 0xbb604d, 0xf0d6cc].map(channels);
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
        let ink = inked(at, time, bounds[0] / bounds[1]);
        Dot {
            radius: REACH * lattice.pitch * ink.sqrt(),
            color: tinted(&ramp, ink),
        }
    });
    let stride = (width as usize + 2) * 4;
    let mut pixels = vec![0; stride * (height as usize + 2)];
    let rows_per_batch = (height as usize).div_ceil(workers());
    let interior = &mut pixels[stride..stride * (height as usize + 1)];
    thread::scope(|scope| {
        for (batch, rows) in interior.chunks_mut(rows_per_batch * stride).enumerate() {
            let (lattice, dots, ground) = (&lattice, &dots, ramp[0]);
            scope.spawn(move || {
                for (index, row) in rows.chunks_exact_mut(stride).enumerate() {
                    let y = batch * rows_per_batch + index;
                    for (x, pixel) in row[4..stride - 4]
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .enumerate()
                    {
                        let [u, v] = lattice.turned(x as f32 + 0.5, y as f32 + 0.5);
                        let cell = [u.floor() as i32, v.floor() as i32];
                        let dot = dots[lattice.slot(cell)];
                        let distance = (u - cell[0] as f32 - 0.5).hypot(v - cell[1] as f32 - 0.5)
                            * lattice.pitch;
                        let cover =
                            1. - smoothstep(dot.radius - SOFTNESS, dot.radius + SOFTNESS, distance);
                        let color = mix(ground, dot.color, cover);
                        pixel.copy_from_slice(&bgra(color));
                    }
                    row.copy_within(4..8, 0);
                    row.copy_within(stride - 8..stride - 4, stride - 4);
                }
            });
        }
    });
    pixels.copy_within(stride..2 * stride, 0);
    let last = stride * height as usize;
    pixels.copy_within(last..last + stride, last + stride);
    RgbaImage::from_raw(width + 2, height + 2, pixels).expect("screen buffer matches its size")
}

fn inked(at: [f32; 2], time: f32, aspect: f32) -> f32 {
    let lit = scattered(at, time, aspect);
    let dim = 1. - 0.2 * smoothstep(FADE_FROM, 1., at[1] + 0.5);
    (lit * dim).clamp(0., 1.)
}

fn scattered(at: [f32; 2], time: f32, aspect: f32) -> f32 {
    let seed = 21;
    let bent = [
        at[0] + WARP * cloud(at, time, 0.6, seed + 7),
        at[1] + WARP * cloud(at, time, 0.6, seed + 13),
    ];
    let glow: f32 = PATCHES
        .iter()
        .map(|patch| shine(patch, bent, time, aspect))
        .sum();
    let grit = (1. + GRIT * cloud(at, time, 0.6, seed)).max(0.);
    let vein = (1. + VEIN * cloud(at, time, 0.6 / 2., seed + 29)).clamp(0., 1.);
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

fn bgra(color: [f32; 3]) -> [u8; 4] {
    let [r, g, b] = color.map(|channel| channel.round().clamp(0., 255.) as u8);
    [b, g, r, 255]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finished_texture_matches_original_dream_frames() {
        for (clock, expected) in [(0., 0xbd84e2accd55c2fb), (3., 0x69d4b5c7976874ad)] {
            let texture = bordered_bgra(320, 200, clock);
            assert_eq!(texture.dimensions(), (322, 202));
            let hash = texture
                .as_raw()
                .iter()
                .fold(0xcbf29ce484222325u64, |hash, byte| {
                    (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
                });
            assert_eq!(hash, expected);
        }
    }

    fn correlation(a: &[f32], b: &[f32]) -> f32 {
        let n = a.len() as f32;
        let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
        let cov: f32 = a.iter().zip(b).map(|(x, y)| (x - ma) * (y - mb)).sum();
        let va: f32 = a.iter().map(|x| (x - ma).powi(2)).sum();
        let vb: f32 = b.iter().map(|y| (y - mb).powi(2)).sum();
        cov / (va * vb).sqrt()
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

    fn field(clock: f32, columns: usize, rows: usize) -> Vec<f32> {
        let time = clock * 0.6;
        let mut cells = vec![];
        for row in 0..rows {
            for column in 0..columns {
                let mut sum = 0.;
                for sub in 0..16 {
                    let x = (column as f32 + (sub % 4) as f32 / 4. + 0.125) / columns as f32;
                    let y = (row as f32 + (sub / 4) as f32 / 4. + 0.125) / rows as f32;
                    sum += inked([(x - 0.5) * ASPECT, y - 0.5], time, ASPECT);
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
        fn of(clock: f32) -> Self {
            Self {
                coarse: field(clock, 12, 8),
                fine: field(clock, 48, 32),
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

    fn over_phases() -> Vec<Frame> {
        PHASES.iter().map(|&clock| Frame::of(clock)).collect()
    }

    fn average(frames: &[Frame], measure: impl Fn(&Frame) -> f32) -> f32 {
        frames.iter().map(measure).sum::<f32>() / frames.len() as f32
    }

    #[test]
    fn scattered_light_stays_within_reference_levels() {
        let frames = over_phases();
        for (frame, clock) in frames.iter().zip(PHASES) {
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
    }

    #[test]
    fn dream_v2_opens_on_the_reference_layout_and_keeps_its_character() {
        let frames = over_phases();
        assert!(frames[0].likeness() > 0.75, "{}", frames[0].likeness());
        assert!(average(&frames, Frame::likeness) > 0.6);
        let reference: Vec<f32> = REFERENCE.concat().iter().map(|v| 0.08 + 0.72 * v).collect();
        let (mean, high) = (
            reference.iter().sum::<f32>() / reference.len() as f32,
            quantile(&reference, 0.9),
        );
        for (frame, clock) in frames.iter().zip(PHASES) {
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
            let (now, next) = (Frame::of(clock), Frame::of(clock + 1.));
            assert!(correlation(&now.fine, &next.fine) > 0.97, "jump at {clock}");
            let later = Frame::of(clock + 60.);
            assert!(
                correlation(&now.fine, &later.fine) < 0.9,
                "frozen at {clock}"
            );
        }
        let frames = over_phases();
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
