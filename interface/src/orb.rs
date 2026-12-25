//! The energy core, calculated as coloured triangles whose light is added
//! together. No picture, video or graphics-card program is used, so it draws
//! on any card that can show the window.
//!
//! Positions are in orb units: (0, 0) is the centre, 1 is the outer edge, y is up.

use std::f32::consts::{PI, TAU};
use std::sync::{LazyLock, OnceLock};

use eframe::egui::{Color32, Mesh, Pos2, Shape};

use crate::energy::{Marker, Scene};

pub type Rgb = [f32; 3];
type V3 = [f32; 3];

/// One round of the calm movement, in seconds. The end joins the start.
pub const PERIOD: f32 = 12.0;

pub const AMBER: Rgb = [1.0, 0.56, 0.14];
pub const CYAN: Rgb = [0.08, 0.78, 1.0];
const BLUE: V3 = [0.06, 0.30, 1.0];
const LAVENDER: V3 = [0.44, 0.56, 1.0];
pub const TEAL: Rgb = [0.06, 0.92, 0.80];
pub const RED: Rgb = [1.0, 0.16, 0.12];
const WHITE: V3 = [0.86, 0.95, 1.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Design {
    /// The big centre: crystal, silk, glass ring, circling lights and particles.
    Fusion,
    /// The small desktop orb: crystal and glass ring only, on a dark glass disc.
    Companion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Quality {
    Low,
    Normal,
    High,
}

impl Quality {
    fn grid(self) -> (usize, usize) {
        match self {
            Self::Low => (20, 30),
            Self::Normal => (34, 52),
            Self::High => (50, 76),
        }
    }
    fn grains(self) -> usize {
        match self {
            Self::Low => 300,
            Self::Normal => 1500,
            Self::High => 3600,
        }
    }
    fn ring(self) -> (usize, usize) {
        match self {
            Self::Low => (16, 56),
            Self::Normal => (30, 96),
            Self::High => (46, 144),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 2],
    pub light: V3,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lights {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Lights {
    fn next(&self) -> u32 {
        u32::try_from(self.vertices.len()).expect("the orb stays far below u32 vertices")
    }

    fn push(&mut self, x: f32, y: f32, light: V3) {
        self.vertices.push(Vertex { pos: [x, y], light });
    }

    /// Joins `rows` x `cols` vertices that were just added, starting at `first`.
    fn join_grid(&mut self, first: u32, rows: usize, cols: usize) {
        for r in 0..rows - 1 {
            for c in 0..cols - 1 {
                let a = first + (r * cols + c) as u32;
                let b = a + cols as u32;
                self.indices.extend([a, a + 1, b, a + 1, b + 1, b]);
            }
        }
    }

    /// A soft round light, fading to nothing at `radius`.
    fn glow(&mut self, x: f32, y: f32, radius: f32, colour: V3, strength: f32, sides: usize) {
        const FADE: [(f32, f32); 4] = [(0.22, 0.80), (0.45, 0.38), (0.72, 0.10), (1.0, 0.0)];
        let centre = self.next();
        self.push(x, y, scale(colour, strength));
        for (r, i) in FADE {
            for s in 0..sides {
                let (sin, cos) = (s as f32 / sides as f32 * TAU).sin_cos();
                self.push(x + cos * r * radius, y + sin * r * radius, scale(colour, strength * i));
            }
        }
        let n = sides as u32;
        for s in 0..n {
            let t = (s + 1) % n;
            self.indices.extend([centre, centre + 1 + s, centre + 1 + t]);
            for ring in 0..FADE.len() as u32 - 1 {
                let (a, b) = (centre + 1 + ring * n, centre + 1 + (ring + 1) * n);
                self.indices.extend([a + s, b + s, a + t, a + t, b + s, b + t]);
            }
        }
    }

    /// A tiny four-sided light for particles and grain.
    fn grain(&mut self, x: f32, y: f32, radius: f32, light: V3) {
        let c = self.next();
        self.push(x, y, light);
        for (dx, dy) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
            self.push(x + dx * radius, y + dy * radius, [0.0; 3]);
        }
        self.indices
            .extend([c, c + 1, c + 2, c, c + 2, c + 3, c, c + 3, c + 4, c, c + 4, c + 1]);
    }

    /// A thin line with soft edges through `points`.
    fn line(&mut self, points: &[([f32; 2], V3)], width: f32) {
        if points.len() < 2 {
            return;
        }
        let first = self.next();
        for (i, (p, light)) in points.iter().enumerate() {
            let a = points[i.saturating_sub(1)].0;
            let b = points[(i + 1).min(points.len() - 1)].0;
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len = dx.hypot(dy).max(1e-6);
            let (nx, ny) = (-dy / len * width, dx / len * width);
            self.push(p[0] - nx, p[1] - ny, [0.0; 3]);
            self.push(p[0], p[1], *light);
            self.push(p[0] + nx, p[1] + ny, [0.0; 3]);
        }
        self.join_grid(first, points.len(), 3);
    }

    /// A see-through curved skin. Where it turns away from the viewer more of
    /// it lies behind one spot, so folds and the rim shine by themselves.
    fn skin(&mut self, grid: &[(V3, V3)], rows: usize, cols: usize, gain: f32) {
        debug_assert_eq!(grid.len(), rows * cols);
        let first = self.next();
        let at = |r: usize, c: usize| grid[r * cols + c].0;
        for r in 0..rows {
            for c in 0..cols {
                let (p, colour) = grid[r * cols + c];
                let du = sub(at(r, (c + 1).min(cols - 1)), at(r, c.saturating_sub(1)));
                let dv = sub(at((r + 1).min(rows - 1), c), at(r.saturating_sub(1), c));
                let n = cross(du, dv);
                let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                let thickness = if len < 1e-9 {
                    1.0
                } else {
                    len / (n[2].abs() + 0.11 * len)
                };
                self.push(p[0], p[1], scale(colour, gain * thickness));
            }
        }
        self.join_grid(first, rows, cols);
    }

    /// The triangles for the toolkit, `radius` pixels around `centre`.
    pub fn to_mesh(&self, centre: Pos2, radius: f32) -> Mesh {
        let mut mesh = Mesh::default();
        mesh.reserve_vertices(self.vertices.len());
        let shown = &*SHOWN;
        for v in &self.vertices {
            let pos = Pos2::new(centre.x + v.pos[0] * radius, centre.y - v.pos[1] * radius);
            mesh.colored_vertex(pos, added_light(v.light, shown));
        }
        mesh.indices.clone_from(&self.indices);
        mesh
    }
}

/// How bright a light looks on the screen: 0 to 255 for 0 to `BRIGHTEST`, in even steps.
/// A table, because this is asked about a hundred thousand times for one picture.
static SHOWN: LazyLock<[u8; STEPS + 1]> = LazyLock::new(|| {
    std::array::from_fn(|i| ((1.0 - (-(i as f32) * BRIGHTEST / STEPS as f32).exp()) * 255.0).round() as u8)
});
const STEPS: usize = 4096;
/// Everything from here on is shown as 255.
const BRIGHTEST: f32 = 6.5;

/// Alpha 0 tells the renderer to add this colour to what is behind it.
fn added_light(l: V3, shown: &[u8; STEPS + 1]) -> Color32 {
    let f = |v: f32| shown[((v.max(0.0) * (STEPS as f32 / BRIGHTEST) + 0.5) as usize).min(STEPS)];
    Color32::from_rgba_premultiplied(f(l[0]), f(l[1]), f(l[2]), 0)
}

fn scale(c: V3, k: f32) -> V3 {
    [c[0] * k, c[1] * k, c[2] * k]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn mix(a: V3, b: V3, t: f32) -> V3 {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}
/// Turns around x by `ax`, after turning around y by `ay`.
fn turn(p: V3, ax: f32, ay: f32) -> V3 {
    let (s, c) = ay.sin_cos();
    let q = [p[0] * c + p[2] * s, p[1], -p[0] * s + p[2] * c];
    let (s, c) = ax.sin_cos();
    [q[0], q[1] * c - q[2] * s, q[1] * s + q[2] * c]
}
fn roll(p: V3, a: f32) -> V3 {
    let (s, c) = a.sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]
}

/// A repeatable number from 0 to 1 for a whole-number position.
fn hash(x: i32, y: i32, z: i32) -> f32 {
    let mut h = x.cast_unsigned().wrapping_mul(374_761_393)
        ^ y.cast_unsigned().wrapping_mul(668_265_263)
        ^ z.cast_unsigned().wrapping_mul(2_147_483_647)
        ^ 0x9E37_79B9;
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    h = h.wrapping_mul(2_246_822_519);
    h ^= h >> 13;
    (h & 0x00FF_FFFF) as f32 / 16_777_215.0
}

/// Smooth noise from -1 to 1.
fn noise(p: V3) -> f32 {
    let smooth = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    // Rounding down by hand: older processors have no single instruction for it.
    let [x, y, z] = p.map(|v| v as i32 - i32::from(v < 0.0));
    let f = [x as f32, y as f32, z as f32];
    let (u, v, w) = (smooth(p[0] - f[0]), smooth(p[1] - f[1]), smooth(p[2] - f[2]));
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let plane = |k: i32| {
        let row = |j: i32| lerp(hash(x, y + j, z + k), hash(x + 1, y + j, z + k), u);
        lerp(row(0), row(1), v)
    };
    lerp(plane(0), plane(1), w) * 2.0 - 1.0
}

/// The directions of the crystal's points, which are the same in every picture:
/// those of the skin's grid, and those of the grain on each of the three shells.
struct Directions {
    grid: Vec<V3>,
    grain: [Vec<V3>; 3],
}

const SHARES: [f32; 3] = [1.0, 0.75, 0.55];

impl Directions {
    fn new(quality: Quality) -> Self {
        let direction = |u: f32, v: f32| {
            let ((su, cu), (sv, cv)) = ((u * TAU).sin_cos(), (v * PI).sin_cos());
            [sv * cu, cv, sv * su]
        };
        let (rows, cols) = quality.grid();
        let grid = (0..rows * cols).map(|i| {
            // The last column repeats the first, so the skin closes.
            let u = (i % cols % (cols - 1)) as f32 / (cols - 1) as f32;
            direction(u, (i / cols) as f32 / (rows - 1) as f32)
        });
        let grain = |shell: usize| {
            let count = (quality.grains() as f32 * SHARES[shell]) as i32;
            let point = |i| {
                direction(
                    hash(i, 11, shell as i32),
                    (1.0 - 2.0 * hash(i, 13, shell as i32)).acos() / PI,
                )
            };
            (0..count).map(point).collect()
        };
        Self {
            grid: grid.collect(),
            grain: std::array::from_fn(grain),
        }
    }

    fn of(quality: Quality) -> &'static Self {
        static ALL: [OnceLock<Directions>; 3] = [const { OnceLock::new() }; 3];
        ALL[quality as usize].get_or_init(|| Self::new(quality))
    }
}

fn crystal(l: &mut Lights, a: f32, radius: f32, quality: Quality, gain: f32) {
    let (rows, cols) = quality.grid();
    let drift = [a.cos() * 0.42, a.sin() * 0.42, (a + 1.0).sin() * 0.25];
    let directions = Directions::of(quality);
    let surface = |shell: usize, n: V3| -> (V3, V3, f32) {
        let (bump, detail) = [(0.30, 1.05), (0.36, 1.20), (0.22, 1.75)][shell];
        let shift = shell as f32 * 5.3;
        let q = [
            n[0] * detail + drift[0] + shift,
            n[1] * detail + drift[1],
            n[2] * detail + drift[2] - shift,
        ];
        let m = noise(q);
        let ridge = 1.0 - (noise([q[0] * 2.3 + m, q[1] * 2.3, q[2] * 2.3 - m]) * 1.5).abs();
        let p = scale(n, radius * (1.0 + bump * m + 0.045 * ridge));
        let up = p[1] / radius + 0.18 * m;
        let colour = if up > 0.10 {
            mix(LAVENDER, AMBER, (up - 0.10) * 1.9)
        } else {
            mix(LAVENDER, CYAN, (0.10 - up) * 1.35)
        };
        (p, colour, ridge.max(0.0).powi(8))
    };
    for (shell, share) in SHARES.into_iter().enumerate() {
        let grid: Vec<(V3, V3)> = directions
            .grid
            .iter()
            .map(|n| {
                let (p, colour, vein) = surface(shell, *n);
                (p, scale(colour, share * (0.55 + 1.1 * vein)))
            })
            .collect();
        l.skin(&grid, rows, cols, 0.085 * gain);
        // Fine grain gives the skin its gauze look.
        for n in &directions.grain[shell] {
            let (p, colour, vein) = surface(shell, *n);
            l.grain(
                p[0],
                p[1],
                0.0052,
                scale(mix(colour, WHITE, 0.25), gain * (0.20 + 0.65 * vein)),
            );
        }
    }
    l.glow(0.0, 0.0, radius * 1.7, LAVENDER, 0.10 * gain, 40);
    l.glow(0.0, -0.02, radius * 0.26, WHITE, 0.62 * gain, 20);
}

/// One coloured arc of the glass ring.
struct Arc {
    colour: V3,
    strength: f32,
    radius: f32,
    width: f32,
    at: f32,
    spread: f32,
}

const RING: [Arc; 10] = [
    Arc {
        colour: CYAN,
        strength: 1.05,
        radius: 0.625,
        width: 0.042,
        at: -0.42,
        spread: 0.62,
    },
    Arc {
        colour: [0.04, 0.46, 1.0],
        strength: 1.0,
        radius: 0.648,
        width: 0.052,
        at: -1.75,
        spread: 0.95,
    },
    Arc {
        colour: BLUE,
        strength: 0.80,
        radius: 0.725,
        width: 0.055,
        at: -2.05,
        spread: 0.95,
    },
    Arc {
        colour: [1.0, 0.36, 0.12],
        strength: 0.52,
        radius: 0.615,
        width: 0.042,
        at: 2.95,
        spread: 0.85,
    },
    Arc {
        colour: [0.95, 0.62, 0.12],
        strength: 0.42,
        radius: 0.695,
        width: 0.055,
        at: 1.50,
        spread: 0.58,
    },
    Arc {
        colour: [0.70, 0.35, 0.75],
        strength: 0.18,
        radius: 0.575,
        width: 0.030,
        at: -2.7,
        spread: 0.90,
    },
    Arc {
        colour: CYAN,
        strength: 0.52,
        radius: 0.768,
        width: 0.012,
        at: 0.55,
        spread: 0.75,
    },
    Arc {
        colour: TEAL,
        strength: 0.34,
        radius: 0.802,
        width: 0.012,
        at: 0.30,
        spread: 0.80,
    },
    Arc {
        colour: BLUE,
        strength: 0.55,
        radius: 0.787,
        width: 0.016,
        at: 2.75,
        spread: 0.65,
    },
    Arc {
        colour: [0.06, 0.36, 1.0],
        strength: 0.17,
        radius: 0.665,
        width: 0.150,
        at: -1.6,
        spread: 1.70,
    },
];

fn glass_ring(l: &mut Lights, a: f32, quality: Quality, gain: f32) {
    let (rows, cols) = quality.ring();
    let (inner, outer) = (0.44, 0.90);
    let breath = 1.0 + 0.10 * a.sin();
    let across: Vec<[f32; RING.len()]> = (0..rows)
        .map(|r| {
            let radius = inner + (outer - inner) * r as f32 / (rows - 1) as f32;
            // Reaches zero at both edges, so no border shows.
            let edge = ((radius - inner) / 0.05).min((outer - radius) / 0.05).clamp(0.0, 1.0);
            let fine = 0.06f32.min(1.5 * (outer - inner) / rows as f32);
            std::array::from_fn(|i| edge * (-((radius - RING[i].radius) / RING[i].width.max(fine)).powi(2)).exp())
        })
        .collect();
    let around: Vec<(f32, f32, [f32; RING.len()], f32)> = (0..cols)
        .map(|c| {
            let th = (c % (cols - 1)) as f32 / (cols - 1) as f32 * TAU;
            let part = std::array::from_fn(|i| {
                let at = RING[i].at + (a + i as f32).sin() * 0.14;
                let d = (th - at + PI).rem_euclid(TAU) - PI;
                breath * RING[i].strength * (-(d / RING[i].spread).powi(2)).exp()
            });
            (th.cos(), th.sin(), part, th)
        })
        .collect();
    let first = l.next();
    for (r, cross_section) in across.iter().enumerate() {
        let radius = inner + (outer - inner) * r as f32 / (rows - 1) as f32;
        for (cos, sin, part, th) in &around {
            let streak =
                0.72 + 0.28 * (radius * 150.0 + 1.6 * (th * 2.0 + a).sin()).sin() * (0.5 + 0.5 * (th * 3.0 - a).cos());
            let mut light = [0.0; 3];
            for (i, arc) in RING.iter().enumerate() {
                let k = cross_section[i] * part[i] * streak * gain;
                light = add(light, scale(arc.colour, k));
            }
            l.push(cos * radius, sin * radius, light);
        }
    }
    l.join_grid(first, rows, cols);
}

fn silk(l: &mut Lights, a: f32, radius: f32, quality: Quality, gain: f32) {
    let (rows, cols) = match quality {
        Quality::Low => (5, 60),
        Quality::Normal => (8, 110),
        Quality::High => (12, 170),
    };
    for (tilt, from, to, shift, way) in [
        (0.5, CYAN, BLUE, 0.0, 1.0),
        (-0.9, AMBER, [0.95, 0.35, 0.45], 2.1, -1.0),
        (1.5, TEAL, LAVENDER, 4.0, 1.0),
    ] {
        let grid: Vec<(V3, V3)> = (0..rows * cols)
            .map(|i| {
                let v = (i / cols) as f32 / (rows - 1) as f32 - 0.5;
                let u = (i % cols % (cols - 1)) as f32 / (cols - 1) as f32 * TAU;
                let w = 0.52 * (u * 2.0 + a + shift).sin()
                    + 0.24 * (u * 3.0 - a * 2.0 + v * 2.4).sin()
                    + v * (0.55 + 0.42 * (u + a + shift).sin());
                let q = turn([u.cos() * w.cos(), w.sin(), u.sin() * w.cos()], tilt, shift + a * way);
                let depth = 0.35 + 0.65 * (q[2] * 0.5 + 0.5);
                let edge = 1.0 - (v * 2.0).powi(2);
                (
                    scale(q, radius),
                    scale(mix(from, to, 0.5 + 0.5 * (u + v * 3.0).sin()), depth * edge),
                )
            })
            .collect();
        l.skin(&grid, rows, cols, 0.052 * gain);
    }
}

fn circling_lights(l: &mut Lights, a: f32, radius: f32, quality: Quality, gain: f32) {
    let steps = if quality == Quality::Low { 90 } else { 180 };
    for (i, (tilt, spin, colour, way, speed)) in [
        (1.15, 0.55, CYAN, 1.0, 1.0),
        (0.45, -0.6, BLUE, -1.0, 2.0),
        (-0.75, 0.35, AMBER, 1.0, 1.0),
    ]
    .into_iter()
    .enumerate()
    {
        let r = radius * (1.0 - 0.055 * i as f32);
        let head = way * (a * speed + i as f32 * 1.7);
        let lean = tilt + 0.16 * (a + i as f32).sin();
        let place = |u: f32| roll(turn([u.cos(), 0.0, u.sin()], lean, 0.0), spin);
        // Starts at the head, so the bright tail is one unbroken line.
        let points: Vec<([f32; 2], V3)> = (0..=steps)
            .map(|s| {
                let back = s as f32 / steps as f32;
                let q = place(head - way * back * TAU);
                let tail = (1.0 - back).powi(5);
                let depth = 0.4 + 0.6 * (q[2] * 0.5 + 0.5);
                (
                    [q[0] * r, q[1] * r],
                    scale(mix(colour, WHITE, tail * 0.7), (0.16 + 0.85 * tail) * depth * gain),
                )
            })
            .collect();
        l.line(&points, 0.0075);
        let q = place(head);
        l.glow(q[0] * r, q[1] * r, 0.045, WHITE, 1.3 * gain, 14);
    }
}

fn particles(l: &mut Lights, a: f32, quality: Quality, gain: f32) {
    let count = match quality {
        Quality::Low => 0,
        Quality::Normal => 34,
        Quality::High => 60,
    };
    for i in 0..count {
        let (h1, h2, h3) = (hash(i, 5, 1), hash(i, 5, 2), hash(i, 5, 3));
        let u = h1 * TAU + if h2 > 0.5 { a } else { -a };
        let r = 0.40 + 0.46 * h3;
        let twinkle = 0.35 + 0.65 * ((a * 2.0 + h2 * 20.0).sin() * 0.5 + 0.5);
        let colour = if h3 > 0.8 { AMBER } else { CYAN };
        l.grain(
            u.cos() * r,
            u.sin() * r * (0.75 + 0.25 * h2),
            0.009 + 0.006 * h2,
            scale(colour, 1.1 * twinkle * gain),
        );
    }
}

/// Soft circles that travel outward (speaking) or inward (understanding).
fn waves(l: &mut Lights, scene: &Scene, quality: Quality, width: f32) {
    let sides = if quality == Quality::Low { 48 } else { 96 };
    for i in 0..3 {
        let step = (scene.beat / TAU + i as f32 / 3.0).fract();
        let way = if scene.look.waves_inward { 1.0 - step } else { step };
        let light = scale(CYAN, scene.look.waves * 0.55 * (step * PI).sin());
        circle(l, 0.36 + 0.56 * way, width, 0.0, TAU, sides, |_| light);
    }
}

/// Part of a circle with soft edges; `light` gets the way along it, 0 to 1.
fn circle(l: &mut Lights, radius: f32, width: f32, from: f32, length: f32, sides: usize, light: impl Fn(f32) -> V3) {
    let first = l.next();
    for s in 0..=sides {
        let part = s as f32 / sides as f32;
        let (sin, cos) = (from + part * length).sin_cos();
        // Straight across the circle at every point, so a full circle closes without a gap.
        for (r, bright) in [(radius - width, 0.0), (radius, 1.0), (radius + width, 0.0)] {
            l.push(cos * r, sin * r, scale(light(part), bright));
        }
    }
    l.join_grid(first, sides + 1, 3);
}

/// Two lights that run around the glass ring while JARVIS works.
fn runner(l: &mut Lights, scene: &Scene, quality: Quality, width: f32) {
    let sides = if quality == Quality::Low { 24 } else { 48 };
    for i in 0..2 {
        let head = -scene.beat + i as f32 * PI;
        let strength = scene.look.runner;
        circle(l, 0.655, width, head, 1.7, sides, |part| {
            scale(mix(WHITE, CYAN, part * 2.0), 1.1 * strength * (1.0 - part).powi(2))
        });
        l.glow(
            head.cos() * 0.655,
            head.sin() * 0.655,
            width * 2.2,
            WHITE,
            1.2 * strength,
            16,
        );
    }
}

fn marker(l: &mut Lights, m: Marker, strength: f32, width: f32) {
    let part = TAU / m.parts as f32;
    let sides = (96 / m.parts as usize).max(6);
    for i in 0..m.parts {
        // The first part is centred at the top.
        let from = PI / 2.0 - part * m.filled / 2.0 + i as f32 * part;
        let light = scale(m.colour, 0.9 * strength);
        circle(l, 0.945, width, from, part * m.filled, sides, |_| light);
    }
}

/// Greys and tints everything drawn so far, keeping its brightness.
fn recolour(l: &mut Lights, colour: f32, tint: V3, tinted: f32) {
    if colour >= 1.0 && tinted <= 0.0 {
        return;
    }
    for v in &mut l.vertices {
        let bright = v.light[0] * 0.35 + v.light[1] * 0.45 + v.light[2] * 0.30;
        v.light = mix(mix([bright; 3], v.light, colour), scale(tint, bright * 1.7), tinted);
    }
}

/// One picture of the orb.
pub fn build(design: Design, quality: Quality, scene: &Scene) -> Lights {
    let (a, look) = (scene.flow, &scene.look);
    let throb = 1.0 + 0.05 * look.pulse * (scene.beat * 3.0).sin();
    let glow = 1.0 + 0.22 * look.pulse * (scene.beat * 3.0).sin();
    // Room for the whole picture at once, instead of moving it while it grows.
    let room = match quality {
        Quality::Low => 9_000,
        Quality::Normal => 32_000,
        Quality::High => 70_000,
    };
    let mut l = Lights {
        vertices: Vec::with_capacity(room),
        indices: Vec::with_capacity(room * 5),
    };
    // Lines must stay visible on an orb that is only 96 pixels wide.
    let thin = match design {
        Design::Fusion => 0.018,
        Design::Companion => 0.045,
    };
    match design {
        Design::Fusion => {
            glass_ring(&mut l, a, quality, 1.9 * look.ring);
            silk(&mut l, a, 0.50, quality, 1.7 * look.silk);
            if look.lights > 0.01 {
                circling_lights(&mut l, a, 0.90, quality, 0.8 * look.lights);
                particles(&mut l, a, quality, 0.9 * look.lights);
            }
            crystal(&mut l, a, 0.31 * throb, quality, look.core * glow);
        }
        Design::Companion => {
            glass_ring(&mut l, a, quality, 2.1 * look.ring);
            crystal(&mut l, a, 0.35 * throb, quality, 1.15 * look.core * glow);
        }
    }
    if look.waves > 0.01 {
        waves(&mut l, scene, quality, thin * 1.6);
    }
    if look.runner > 0.01 {
        runner(&mut l, scene, quality, thin * 1.8);
    }
    recolour(&mut l, look.colour, look.tint, look.tinted);
    if let Some(m) = look.marker {
        marker(&mut l, m, scene.marker_strength, thin);
    }
    l
}

/// Dark glass behind the small orb, so it can be seen on a white desktop too.
pub fn backing_disc(centre: Pos2, radius: f32) -> Shape {
    let mut mesh = Mesh::default();
    let sides = 64u32;
    let dark = Color32::from_rgba_unmultiplied(2, 7, 14, 214);
    mesh.colored_vertex(centre, dark);
    for (r, colour) in [(0.80, dark), (0.93, Color32::TRANSPARENT)] {
        for s in 0..sides {
            let (sin, cos) = (s as f32 / sides as f32 * TAU).sin_cos();
            mesh.colored_vertex(
                Pos2::new(centre.x + cos * r * radius, centre.y + sin * r * radius),
                colour,
            );
        }
    }
    for s in 0..sides {
        let (a, b) = (1 + s, 1 + (s + 1) % sides);
        mesh.add_triangle(0, a, b);
        mesh.add_triangle(a, a + sides, b);
        mesh.add_triangle(b, a + sides, b + sides);
    }
    Shape::mesh(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_brightness_table_shows_what_the_formula_says() {
        for i in 0..200_000 {
            let v = i as f32 * 0.0001 - 1.0;
            let exact = ((1.0 - (-v.max(0.0)).exp()) * 255.0).round();
            let table = f32::from(added_light([v; 3], &SHOWN).r());
            assert!((exact - table).abs() <= 1.0, "{v}: {exact} and {table}");
        }
        for odd in [f32::NAN, f32::INFINITY, -f32::INFINITY] {
            let _ = added_light([odd; 3], &SHOWN);
        }
    }

    #[test]
    fn noise_is_smooth_also_below_zero() {
        for i in -4000..4000 {
            let x = i as f32 * 0.001;
            let step = (noise([x, 0.3, -0.7]) - noise([x + 0.001, 0.3, -0.7])).abs();
            assert!(step < 0.01, "a jump of {step} at {x}");
        }
    }
}
