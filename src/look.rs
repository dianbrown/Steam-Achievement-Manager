use crate::theme::Tone;
use std::ffi::OsString;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Look {
    Apricot,
    Vermilion,
    Strata,
    Cream,
    Ember,
    Original,
    Lavender,
    Tide,
    Gradient,
    Night,
    Dream,
    Sail,
}

pub struct Palette {
    pub base: u32,
    pub glass: Glass,
    pub forms: &'static [Form],
    pub motion: Motion,
    pub finish: Finish,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Motion {
    Drift,
    Still,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Finish {
    Grain,
    Native,
    Screen(Screen),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Screen {
    pub dots: f32,
    pub ink: f32,
    pub fade: f32,
}

pub struct Glass {
    pub tone: Tone,
    pub veil: u32,
    pub glint: u32,
    pub shine: f32,
    pub bend: f32,
    pub halo: u8,
}

#[derive(Clone, Copy)]
pub enum Photo {
    Intact,
    Lavender,
    Tide,
    Gradient,
    Sail,
}

pub struct Form {
    pub shape: Shape,
    pub inner: u32,
    pub outer: u32,
    pub alpha: f32,
    pub rect: [f32; 4],
    pub drift: Sway,
    pub breathe: Sway,
    pub taper: f32,
    pub texels: [u32; 2],
}

#[derive(Clone, Copy)]
pub struct Sway {
    pub x: f32,
    pub y: f32,
    pub period: f32,
    pub phase: f32,
}

pub enum Shape {
    Photo(Photo),
    Glow {
        power: f32,
        core: f32,
    },
    Ridge {
        curve: &'static [[f32; 2]],
        below: bool,
        feather: [f32; 2],
        edge: f32,
    },
    Ribbon {
        curve: &'static [[f32; 2]],
        width: [f32; 2],
        core: f32,
        fade: [f32; 2],
    },
}

const fn sway(x: f32, y: f32, period: f32, phase: f32) -> Sway {
    Sway {
        x,
        y,
        period,
        phase,
    }
}

const fn smoked(veil: u32, glint: u32, halo: u8) -> Glass {
    Glass {
        tone: Tone::Smoked,
        veil,
        glint,
        shine: 1.,
        bend: 12.,
        halo,
    }
}

const CLEAR: Glass = Glass {
    tone: Tone::Clear,
    veil: 0xffffff48,
    glint: 0xffffff,
    shine: 0.55,
    bend: 7.,
    halo: 0xc7,
};

const fn photo(forms: &'static [Form]) -> Palette {
    Palette {
        base: 0x6f87ab,
        glass: CLEAR,
        forms,
        motion: Motion::Drift,
        finish: Finish::Grain,
    }
}

const fn photo_form(treatment: Photo) -> [Form; 1] {
    [Form {
        shape: Shape::Photo(treatment),
        inner: 0,
        outer: 0,
        alpha: 1.,
        rect: [-0.06, -0.06, 1.62, 1.12],
        drift: sway(0.03, 0.02, 60., 0.),
        breathe: sway(0.02, 0.02, 47., 1.),
        taper: 0.,
        texels: [384, 256],
    }]
}

const SPRITE: [u32; 2] = [384, 256];
const DUNE_DRIFT: Sway = sway(0.06, 0.025, 58., 0.3);
const DUNE_BREATHE: Sway = sway(0.035, 0.08, 46., 1.0);

static APRICOT: Palette = Palette {
    base: 0x0d131c,
    motion: Motion::Drift,
    finish: Finish::Grain,
    glass: smoked(0x0b111990, 0xffe6d2, 0x66),
    forms: &[
        Form {
            shape: Shape::Glow {
                power: 1.1,
                core: 1.5,
            },
            inner: 0x2d4c6b,
            outer: 0x17263a,
            alpha: 0.9,
            rect: [-0.6, -0.1, 1.2, 1.3],
            drift: sway(0.06, 0.05, 66., 0.),
            breathe: sway(0.06, 0.05, 54., 0.),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.7,
                core: 1.35,
            },
            inner: 0xeebb90,
            outer: 0xb0552f,
            alpha: 1.,
            rect: [-0.3, -0.42, 1.85, 1.3],
            drift: sway(0.07, 0.05, 74., 1.2),
            breathe: sway(0.06, 0.07, 51., 2.),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.85,
                core: 1.3,
            },
            inner: 0xeeb084,
            outer: 0xa9532f,
            alpha: 0.95,
            rect: [0.55, 0.35, 1.15, 0.62],
            drift: sway(0.06, 0.035, 55., 0.4),
            breathe: sway(0.06, 0.06, 41., 1.4),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Ridge {
                curve: &[
                    [0., 0.],
                    [0.25, 0.12],
                    [0.5, 0.42],
                    [0.66, 0.66],
                    [0.8, 0.74],
                    [0.92, 0.68],
                    [1., 0.6],
                ],
                below: false,
                feather: [0.12, 0.035],
                edge: 0.35,
            },
            inner: 0x0c121b,
            outer: 0x1f3950,
            alpha: 1.,
            rect: [0.72, -0.22, 1., 0.95],
            drift: sway(0.05, 0.055, 61., 2.4),
            breathe: sway(0.06, 0.06, 48., 0.5),
            taper: 0.04,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Ribbon {
                curve: &[
                    [0., 0.7],
                    [0.35, 0.52],
                    [0.6, 0.36],
                    [0.8, 0.26],
                    [1., 0.24],
                ],
                width: [0.05, 0.1],
                core: 1.6,
                fade: [0.15, 1.],
            },
            inner: 0xf0c49e,
            outer: 0xde8655,
            alpha: 0.55,
            rect: [-0.05, 0.46, 1.75, 0.72],
            drift: DUNE_DRIFT,
            breathe: DUNE_BREATHE,
            taper: 0.25,
            texels: [512, 320],
        },
        Form {
            shape: Shape::Ridge {
                curve: &[
                    [0., 0.82],
                    [0.35, 0.62],
                    [0.6, 0.42],
                    [0.8, 0.3],
                    [1., 0.28],
                ],
                below: true,
                feather: [0.16, 0.02],
                edge: 0.3,
            },
            inner: 0x090e15,
            outer: 0x1b2e42,
            alpha: 1.,
            rect: [-0.05, 0.5, 1.75, 0.72],
            drift: DUNE_DRIFT,
            breathe: DUNE_BREATHE,
            taper: 0.04,
            texels: [512, 320],
        },
    ],
};

static VERMILION: Palette = Palette {
    base: 0x0b1631,
    motion: Motion::Drift,
    finish: Finish::Grain,
    glass: smoked(0x0a122678, 0xf3f0ff, 0x66),
    forms: &[
        Form {
            shape: Shape::Glow {
                power: 0.5,
                core: 1.2,
            },
            inner: 0xee4a2f,
            outer: 0xc0332b,
            alpha: 1.,
            rect: [-0.8, -0.5, 1.85, 2.],
            drift: sway(0.096, 0.080, 49., 0.),
            breathe: sway(0.080, 0.096, 41., 0.4),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Ridge {
                curve: &[
                    [0., -0.05],
                    [0.25, 0.12],
                    [0.5, 0.42],
                    [0.72, 0.78],
                    [0.88, 0.98],
                    [1., 1.05],
                ],
                below: false,
                feather: [0.2, 0.1],
                edge: 0.45,
            },
            inner: 0x0a1430,
            outer: 0x173062,
            alpha: 1.,
            rect: [0.3, -0.15, 1.45, 1.3],
            drift: sway(0.112, 0.056, 44., 0.9),
            breathe: sway(0.080, 0.064, 36., 1.7),
            taper: 0.04,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 1.,
                core: 1.5,
            },
            inner: 0x2a5aa0,
            outer: 0x1b3a72,
            alpha: 0.75,
            rect: [0.35, -0.45, 0.85, 0.95],
            drift: sway(0.128, 0.080, 38., 1.4),
            breathe: sway(0.112, 0.096, 30., 2.1),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.8,
                core: 1.,
            },
            inner: 0xf45a32,
            outer: 0xcf3a2a,
            alpha: 1.,
            rect: [0., 0.5, 1., 1.],
            drift: sway(0.112, 0.056, 34., 2.6),
            breathe: sway(0.096, 0.112, 27., 0.2),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 1.4,
                core: 1.5,
            },
            inner: 0x7a3b62,
            outer: 0x433563,
            alpha: 0.4,
            rect: [0.2, 0., 0.7, 0.75],
            drift: sway(0.096, 0.096, 41., 3.3),
            breathe: sway(0.096, 0.096, 31., 1.2),
            taper: 0.06,
            texels: SPRITE,
        },
    ],
};

static STRATA: Palette = Palette {
    base: 0x25292a,
    motion: Motion::Drift,
    finish: Finish::Grain,
    glass: smoked(0x1a1d1d8a, 0xfff1dc, 0x66),
    forms: &[
        Form {
            shape: Shape::Ribbon {
                curve: &[
                    [0., 0.62],
                    [0.2, 0.52],
                    [0.45, 0.5],
                    [0.7, 0.36],
                    [1., 0.26],
                ],
                width: [0.2, 0.14],
                core: 1.3,
                fade: [1., 1.],
            },
            inner: 0xc8692f,
            outer: 0x8a472b,
            alpha: 0.95,
            rect: [-0.35, -0.25, 2.2, 1.1],
            drift: sway(0.09, 0.035, 72., 0.),
            breathe: sway(0.035, 0.08, 53., 0.7),
            taper: 0.12,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Ribbon {
                curve: &[
                    [0., 0.62],
                    [0.25, 0.5],
                    [0.5, 0.56],
                    [0.75, 0.44],
                    [1., 0.4],
                ],
                width: [0.1, 0.16],
                core: 1.5,
                fade: [1., 1.],
            },
            inner: 0xdcaa64,
            outer: 0xa47844,
            alpha: 0.85,
            rect: [-0.4, 0.28, 2.3, 0.85],
            drift: sway(0.1, 0.03, 62., 1.9),
            breathe: sway(0.035, 0.1, 47., 2.4),
            taper: 0.12,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Ribbon {
                curve: &[[0., 0.6], [0.3, 0.42], [0.6, 0.55], [1., 0.4]],
                width: [0.12, 0.1],
                core: 1.2,
                fade: [1., 1.],
            },
            inner: 0x6f8f78,
            outer: 0x4e6556,
            alpha: 0.45,
            rect: [-0.4, 0.5, 1.7, 0.55],
            drift: sway(0.08, 0.025, 60., 3.),
            breathe: sway(0.035, 0.06, 40., 0.9),
            taper: 0.15,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.9,
                core: 1.3,
            },
            inner: 0x86d8cf,
            outer: 0x3a9894,
            alpha: 0.95,
            rect: [-0.6, 0.55, 1.35, 0.9],
            drift: sway(0.07, 0.035, 57., 0.6),
            breathe: sway(0.07, 0.07, 42., 1.3),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Ridge {
                curve: &[[0., 0.05], [0.3, 0.22], [0.6, 0.36], [1., 0.42]],
                below: false,
                feather: [0.22, 0.15],
                edge: 0.5,
            },
            inner: 0x202423,
            outer: 0x3b3830,
            alpha: 0.95,
            rect: [0.55, -0.32, 1.15, 0.9],
            drift: sway(0.06, 0.035, 66., 2.2),
            breathe: sway(0.05, 0.06, 50., 0.1),
            taper: 0.04,
            texels: SPRITE,
        },
    ],
};

static CREAM: Palette = Palette {
    base: 0x1a2f45,
    motion: Motion::Drift,
    finish: Finish::Grain,
    glass: smoked(0x10161fae, 0xfff0e6, 0x8c),
    forms: &[
        Form {
            shape: Shape::Glow {
                power: 0.4,
                core: 0.9,
            },
            inner: 0xf29a63,
            outer: 0xe8683f,
            alpha: 1.,
            rect: [-0.3, -0.65, 1.7, 1.65],
            drift: sway(0.05, 0.035, 66., 1.5),
            breathe: sway(0.04, 0.05, 52., 2.),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 1.,
                core: 1.5,
            },
            inner: 0x4d5673,
            outer: 0x2c4864,
            alpha: 0.9,
            rect: [-0.5, -0.3, 0.62, 1.2],
            drift: sway(0.04, 0.04, 66., 1.),
            breathe: sway(0.05, 0.05, 51., 0.7),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 1.,
                core: 1.5,
            },
            inner: 0x866672,
            outer: 0x5a5776,
            alpha: 0.7,
            rect: [0., 0.3, 0.7, 0.5],
            drift: sway(0.05, 0.03, 59., 0.8),
            breathe: sway(0.05, 0.05, 45., 2.2),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 1.,
                core: 1.5,
            },
            inner: 0x233e5e,
            outer: 0x1d3650,
            alpha: 0.9,
            rect: [-0.4, 0.45, 1.1, 0.85],
            drift: sway(0.05, 0.03, 63., 2.8),
            breathe: sway(0.05, 0.05, 47., 0.2),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Ribbon {
                curve: &[
                    [0., 0.],
                    [0.171, 0.095],
                    [0.314, 0.305],
                    [0.446, 0.552],
                    [0.571, 0.714],
                    [0.726, 0.819],
                    [0.914, 0.829],
                    [1., 0.829],
                ],
                width: [0.3, 0.12],
                core: 1.3,
                fade: [1., 1.],
            },
            inner: 0xf6e8de,
            outer: 0xef8457,
            alpha: 1.,
            rect: [-0.1, -0.2, 1.75, 1.05],
            drift: sway(0.05, 0.035, 66., 1.5),
            breathe: sway(0.04, 0.05, 52., 2.),
            taper: 0.1,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.7,
                core: 0.9,
            },
            inner: 0xf7e9df,
            outer: 0xf0c0a2,
            alpha: 1.,
            rect: [0., -0.5, 1.05, 1.],
            drift: sway(0.05, 0.035, 66., 1.5),
            breathe: sway(0.04, 0.05, 52., 2.),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Ridge {
                curve: &[
                    [0., 0.],
                    [0.15, 0.1],
                    [0.3, 0.38],
                    [0.45, 0.7],
                    [0.6, 0.8],
                    [0.8, 0.74],
                    [1., 0.62],
                ],
                below: false,
                feather: [0.08, 0.025],
                edge: 0.3,
            },
            inner: 0x13262d,
            outer: 0x1c3a52,
            alpha: 1.,
            rect: [0.95, -0.25, 0.7, 0.95],
            drift: sway(0.04, 0.04, 61., 2.4),
            breathe: sway(0.05, 0.05, 48., 0.5),
            taper: 0.04,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Ridge {
                curve: &[
                    [0., 0.65],
                    [0.04, 0.58],
                    [0.375, 0.385],
                    [0.625, 0.31],
                    [0.875, 0.277],
                    [1., 0.277],
                ],
                below: true,
                feather: [0.1, 0.02],
                edge: 0.3,
            },
            inner: 0x12202a,
            outer: 0x1b3245,
            alpha: 1.,
            rect: [0.45, 0.55, 1.2, 0.65],
            drift: sway(0.05, 0.02, 58., 0.3),
            breathe: sway(0.03, 0.06, 46., 1.),
            taper: 0.04,
            texels: SPRITE,
        },
    ],
};

static EMBER: Palette = Palette {
    base: 0x8a6040,
    motion: Motion::Drift,
    finish: Finish::Grain,
    glass: smoked(0x1c19159a, 0xfff3e0, 0x66),
    forms: &[
        Form {
            shape: Shape::Glow {
                power: 0.5,
                core: 1.1,
            },
            inner: 0xc97e44,
            outer: 0xb56d3f,
            alpha: 1.,
            rect: [-0.2, -0.35, 1.6, 1.05],
            drift: sway(0.06, 0.04, 70., 0.),
            breathe: sway(0.05, 0.05, 55., 0.3),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.8,
                core: 1.3,
            },
            inner: 0xc4612f,
            outer: 0xa9542d,
            alpha: 0.95,
            rect: [0.75, 0., 0.75, 0.7],
            drift: sway(0.06, 0.04, 61., 1.2),
            breathe: sway(0.06, 0.05, 47., 1.),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.9,
                core: 1.5,
            },
            inner: 0x5d5747,
            outer: 0x6d5a45,
            alpha: 0.85,
            rect: [-0.35, -0.35, 0.6, 0.55],
            drift: sway(0.04, 0.04, 58., 0.6),
            breathe: sway(0.05, 0.05, 44., 1.8),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Ridge {
                curve: &[[0., 0.], [0.3, 0.3], [0.6, 0.5], [1., 0.6]],
                below: false,
                feather: [0.2, 0.12],
                edge: 0.45,
            },
            inner: 0x353e39,
            outer: 0x5d4a3a,
            alpha: 0.98,
            rect: [0.85, -0.25, 0.85, 0.85],
            drift: sway(0.05, 0.03, 66., 2.2),
            breathe: sway(0.05, 0.05, 50., 0.1),
            taper: 0.04,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.7,
                core: 1.5,
            },
            inner: 0xc4a46c,
            outer: 0xb89764,
            alpha: 0.95,
            rect: [-0.2, 0.35, 1.4, 0.6],
            drift: sway(0.07, 0.03, 60., 1.9),
            breathe: sway(0.04, 0.06, 47., 2.4),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.8,
                core: 1.5,
            },
            inner: 0x95b79c,
            outer: 0x9fae86,
            alpha: 0.85,
            rect: [-0.3, 0.5, 0.9, 0.55],
            drift: sway(0.05, 0.03, 57., 3.),
            breathe: sway(0.05, 0.05, 41., 0.9),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.8,
                core: 1.5,
            },
            inner: 0xc7b07a,
            outer: 0xc2a46d,
            alpha: 0.9,
            rect: [0.95, 0.65, 0.7, 0.6],
            drift: sway(0.05, 0.03, 60., 1.6),
            breathe: sway(0.05, 0.05, 45., 2.9),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.8,
                core: 1.5,
            },
            inner: 0xb7c8b8,
            outer: 0xb2bfa4,
            alpha: 0.85,
            rect: [0.5, 0.78, 0.55, 0.45],
            drift: sway(0.06, 0.03, 53., 2.7),
            breathe: sway(0.06, 0.06, 40., 0.5),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.5,
                core: 0.9,
            },
            inner: 0x62cbc3,
            outer: 0x72c2b2,
            alpha: 1.,
            rect: [-0.3, 0.6, 1.2, 0.75],
            drift: sway(0.06, 0.03, 57., 0.6),
            breathe: sway(0.06, 0.06, 42., 1.3),
            taper: 0.06,
            texels: SPRITE,
        },
    ],
};

static ORIGINAL_PHOTO: [Form; 1] = photo_form(Photo::Intact);
static LAVENDER_PHOTO: [Form; 1] = photo_form(Photo::Lavender);
static TIDE_PHOTO: [Form; 1] = photo_form(Photo::Tide);
static ORIGINAL: Palette = photo(&ORIGINAL_PHOTO);
static LAVENDER: Palette = photo(&LAVENDER_PHOTO);
static TIDE: Palette = photo(&TIDE_PHOTO);

const fn wallpaper(treatment: Photo) -> [Form; 1] {
    [Form {
        shape: Shape::Photo(treatment),
        inner: 0,
        outer: 0,
        alpha: 1.,
        rect: [0., 0., 1.5, 1.],
        drift: STILL,
        breathe: STILL,
        taper: 0.,
        texels: [0, 0],
    }]
}

const STILL: Sway = sway(0., 0., 1., 0.);

static GRADIENT_PHOTO: [Form; 1] = wallpaper(Photo::Gradient);
static SAIL_PHOTO: [Form; 1] = wallpaper(Photo::Sail);

static GRADIENT: Palette = Palette {
    base: 0x14243a,
    glass: smoked(0x0d162490, 0xffe6d2, 0x66),
    forms: &GRADIENT_PHOTO,
    motion: Motion::Still,
    finish: Finish::Native,
};

static SAIL: Palette = Palette {
    base: 0x253e32,
    glass: smoked(0x16231e90, 0xf6e2da, 0x66),
    forms: &SAIL_PHOTO,
    motion: Motion::Still,
    finish: Finish::Native,
};

const SCREEN: Screen = Screen {
    dots: 161.,
    ink: 0.86,
    fade: 0.64,
};
const SPEED: f32 = 0.6;
const SHAFT: f32 = 0.7;

const fn light(period: f32) -> f32 {
    period / SPEED
}

const DIAGONAL: [[f32; 2]; 3] = [[0., 0.08], [0.5, 0.5], [1., 0.92]];

static NIGHT: Palette = Palette {
    base: 0x102f2e,
    glass: smoked(0x0a1d1c90, 0xfff0d8, 0x66),
    motion: Motion::Drift,
    finish: Finish::Screen(SCREEN),
    forms: &[
        Form {
            shape: Shape::Glow {
                power: 0.8,
                core: 1.2,
            },
            inner: 0x496e82,
            outer: 0x2c5058,
            alpha: 0.8,
            rect: [-0.45, -0.25, 1.1, 1.0],
            drift: sway(0.08, 0.06, light(19.), 0.4),
            breathe: sway(0.08, 0.07, light(15.), 1.1),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.7,
                core: 1.1,
            },
            inner: 0xbb5f4d,
            outer: 0x7a4840,
            alpha: 0.95,
            rect: [-0.2, 0.35, 1.0, 0.75],
            drift: sway(0.1, 0.06, light(17.), 2.3),
            breathe: sway(0.09, 0.08, light(13.), 0.2),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.75,
                core: 1.0,
            },
            inner: 0xd88a6a,
            outer: 0xbb5f4d,
            alpha: 0.95,
            rect: [0.35, -0.2, 1.05, 0.95],
            drift: sway(0.1, 0.07, light(21.), 1.6),
            breathe: sway(0.08, 0.08, light(16.), 2.7),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 1.0,
                core: 1.6,
            },
            inner: 0xf3d28e,
            outer: 0xc98a62,
            alpha: 0.9,
            rect: [0.55, -0.05, 0.65, 0.55],
            drift: sway(0.09, 0.06, light(14.), 0.9),
            breathe: sway(0.1, 0.1, light(11.), 1.9),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Ribbon {
                curve: &DIAGONAL,
                width: [0.16, 0.2],
                core: 1.6,
                fade: [1., 0.55],
            },
            inner: 0xf3d28e,
            outer: 0xbb5f4d,
            alpha: SHAFT,
            rect: [0.1, -0.1, 1.3, 1.2],
            drift: sway(0.12, 0.03, light(23.), 0.),
            breathe: sway(0.04, 0.03, light(18.), 1.4),
            taper: 0.08,
            texels: SPRITE,
        },
    ],
};

static DREAM: Palette = Palette {
    base: 0x253e32,
    glass: smoked(0x16231e90, 0xf6e2da, 0x66),
    motion: Motion::Drift,
    finish: Finish::Screen(SCREEN),
    forms: &[
        Form {
            shape: Shape::Glow {
                power: 0.7,
                core: 1.1,
            },
            inner: 0x5c8396,
            outer: 0x45687d,
            alpha: 0.95,
            rect: [-0.3, -0.55, 2.1, 0.9],
            drift: sway(0.08, 0.04, light(20.), 0.3),
            breathe: sway(0.06, 0.08, light(15.), 1.2),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.65,
                core: 1.1,
            },
            inner: 0xb8636a,
            outer: 0xa55c5d,
            alpha: 0.95,
            rect: [-0.45, 0.05, 1.35, 0.7],
            drift: sway(0.1, 0.05, light(18.), 2.1),
            breathe: sway(0.08, 0.08, light(14.), 0.6),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.7,
                core: 1.1,
            },
            inner: 0xd5785c,
            outer: 0xbb604d,
            alpha: 0.95,
            rect: [0.55, 0.1, 1.25, 0.7],
            drift: sway(0.1, 0.05, light(22.), 1.4),
            breathe: sway(0.08, 0.08, light(16.), 2.4),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 0.8,
                core: 1.2,
            },
            inner: 0x2f7a5a,
            outer: 0x2b5e48,
            alpha: 0.9,
            rect: [-0.2, 0.62, 1.9, 0.6],
            drift: sway(0.09, 0.03, light(19.), 0.8),
            breathe: sway(0.06, 0.06, light(15.), 1.7),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Glow {
                power: 1.2,
                core: 1.8,
            },
            inner: 0xf0d6cc,
            outer: 0xd79f98,
            alpha: 0.85,
            rect: [0.56, 0.3, 0.28, 0.36],
            drift: sway(0.05, 0.03, light(13.), 2.9),
            breathe: sway(0.1, 0.1, light(10.), 0.4),
            taper: 0.06,
            texels: SPRITE,
        },
        Form {
            shape: Shape::Ribbon {
                curve: &DIAGONAL,
                width: [0.14, 0.18],
                core: 1.6,
                fade: [1., 0.55],
            },
            inner: 0xf0d6cc,
            outer: 0xbb604d,
            alpha: SHAFT,
            rect: [0.1, -0.1, 1.3, 1.2],
            drift: sway(0.12, 0.03, light(23.), 0.),
            breathe: sway(0.04, 0.03, light(18.), 1.4),
            taper: 0.08,
            texels: SPRITE,
        },
    ],
};

impl Look {
    pub const ALL: [Self; 12] = [
        Self::Apricot,
        Self::Vermilion,
        Self::Strata,
        Self::Cream,
        Self::Ember,
        Self::Original,
        Self::Lavender,
        Self::Tide,
        Self::Gradient,
        Self::Night,
        Self::Dream,
        Self::Sail,
    ];

    pub fn requested(args: impl IntoIterator<Item = OsString>) -> Option<Self> {
        let mut args = args.into_iter();
        let mut named = None;
        while let Some(arg) = args.next() {
            let arg = arg.to_string_lossy().into_owned();
            if arg == "--look" {
                named = args
                    .next()
                    .map(|value| value.to_string_lossy().into_owned());
            } else if let Some(value) = arg.strip_prefix("--look=") {
                named = Some(value.to_owned());
            }
        }
        named.and_then(|name| Self::named(&name))
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Apricot => "apricot",
            Self::Vermilion => "vermilion",
            Self::Strata => "strata",
            Self::Cream => "cream",
            Self::Ember => "ember",
            Self::Original => "original",
            Self::Lavender => "lavender",
            Self::Tide => "tide",
            Self::Gradient => "gradient",
            Self::Night => "night",
            Self::Dream => "dream",
            Self::Sail => "sail",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Apricot => "Apricot Ink",
            Self::Vermilion => "Vermilion Midnight",
            Self::Strata => "Amber Strata",
            Self::Cream => "Cream Lobes",
            Self::Ember => "Ember Lagoon",
            Self::Original => "Clear Photo",
            Self::Lavender => "Lavender Photo",
            Self::Tide => "Blue Photo",
            Self::Gradient => "Grain Gradient",
            Self::Night => "Night Screen",
            Self::Dream => "Dream Screen",
            Self::Sail => "Dreamscape",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::Apricot => "Apricot dunes under smoked glass",
            Self::Vermilion => "Red glow on a midnight field",
            Self::Strata => "Amber bands over slate",
            Self::Cream => "Cream light on deep blue",
            Self::Ember => "Warm earth beside a teal lagoon",
            Self::Original => "The SAM photo behind clear glass",
            Self::Lavender => "The SAM photo with a lavender centre",
            Self::Tide => "The SAM photo with a blue centre",
            Self::Gradient => "Still peach light on grainy navy",
            Self::Night => "Moving light behind a dot screen",
            Self::Dream => "Dreamscape colours behind a dot screen",
            Self::Sail => "Still sail on a grainy sunset sea",
        }
    }

    pub fn swatch(self) -> [u32; 2] {
        match self {
            Self::Apricot => [0xeebb90, 0x17263a],
            Self::Vermilion => [0xee4a2f, 0x0b1631],
            Self::Strata => [0xdcaa64, 0x25292a],
            Self::Cream => [0xf6e8de, 0x1a2f45],
            Self::Ember => [0xc97e44, 0x62cbc3],
            Self::Original => [0xd9dde6, 0x6f87ab],
            Self::Lavender => [0xb9a7d6, 0x6f87ab],
            Self::Tide => [0x8fb4e0, 0x4a6a9c],
            Self::Gradient => [0xf4a46c, 0x14243a],
            Self::Night => [0xf3d28e, 0x102f2e],
            Self::Dream => [0xbb604d, 0x45687d],
            Self::Sail => [0xa55c5d, 0x253e32],
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "a" | "apricot" => Some(Self::Apricot),
            "b" | "vermilion" => Some(Self::Vermilion),
            "c" | "strata" | "amber" => Some(Self::Strata),
            "d" | "cream" => Some(Self::Cream),
            "e" | "ember" => Some(Self::Ember),
            "f" | "original" => Some(Self::Original),
            "g" | "lavender" => Some(Self::Lavender),
            "h" | "tide" | "blue" => Some(Self::Tide),
            "i" | "gradient" => Some(Self::Gradient),
            "j" | "night" => Some(Self::Night),
            "k" | "dream" => Some(Self::Dream),
            "l" | "sail" | "dreamscape" => Some(Self::Sail),
            _ => None,
        }
    }

    pub fn palette(self) -> &'static Palette {
        match self {
            Self::Apricot => &APRICOT,
            Self::Vermilion => &VERMILION,
            Self::Strata => &STRATA,
            Self::Cream => &CREAM,
            Self::Ember => &EMBER,
            Self::Original => &ORIGINAL,
            Self::Lavender => &LAVENDER,
            Self::Tide => &TIDE,
            Self::Gradient => &GRADIENT,
            Self::Night => &NIGHT,
            Self::Dream => &DREAM,
            Self::Sail => &SAIL,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Finish, Look, Motion, Screen};
    use std::ffi::OsString;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn launch_switch_names_a_look_or_nothing() {
        assert_eq!(Look::requested(args(&["sam"])), None);
        assert_eq!(
            Look::requested(args(&["sam", "--look", "b"])),
            Some(Look::Vermilion)
        );
        assert_eq!(
            Look::requested(args(&["sam", "--look=Strata"])),
            Some(Look::Strata)
        );
        assert_eq!(Look::requested(args(&["sam", "--look=x"])), None);
        assert_eq!(
            Look::requested(args(&["sam", "--look", "h"])),
            Some(Look::Tide)
        );
        assert_eq!(
            Look::requested(args(&["sam", "--look=night"])),
            Some(Look::Night)
        );
    }

    #[test]
    fn wallpapers_hold_still_and_screens_drift_behind_dots() {
        for look in Look::ALL {
            let palette = look.palette();
            let still = palette.forms.iter().all(|form| {
                [form.drift, form.breathe]
                    .iter()
                    .all(|sway| sway.x == 0. && sway.y == 0.)
            });
            assert_eq!(palette.motion == Motion::Still, still, "{look:?}");
        }
        for look in [Look::Gradient, Look::Sail] {
            assert_eq!(look.palette().motion, Motion::Still);
            assert_eq!(look.palette().finish, Finish::Native);
        }
        for look in [Look::Night, Look::Dream] {
            let palette = look.palette();
            assert_eq!(palette.motion, Motion::Drift);
            assert_eq!(
                palette.finish,
                Finish::Screen(Screen {
                    dots: 161.,
                    ink: 0.86,
                    fade: 0.64
                })
            );
        }
        assert_eq!(Look::Night.palette().base, 0x102f2e);
        for look in &Look::ALL[..8] {
            assert_eq!(look.palette().motion, Motion::Drift);
            assert_eq!(look.palette().finish, Finish::Grain);
        }
    }

    #[test]
    fn every_look_has_a_distinct_stored_key_that_reads_back() {
        for (index, look) in Look::ALL.into_iter().enumerate() {
            assert_eq!(look.index(), index);
            assert_eq!(Look::named(look.key()), Some(look));
            assert!(!look.name().is_empty() && !look.summary().is_empty());
        }
        let keys: std::collections::HashSet<_> = Look::ALL.map(Look::key).into();
        assert_eq!(keys.len(), Look::ALL.len());
    }
}
