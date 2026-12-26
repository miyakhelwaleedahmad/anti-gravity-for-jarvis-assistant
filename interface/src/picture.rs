//! Draws the small orb with the processor alone, as a picture in which every
//! pixel says how solid it is. Windows can put such a picture on the desktop
//! on any PC; see-through OpenGL windows need help from the graphics driver.

use eframe::egui::{Color32, Mesh, Pos2};

use crate::energy::{CoreState, Scene};
use crate::orb::{self, Design, Quality};
use crate::theme;

/// The orb's outer edge, where the state's outline is, just fits in the picture.
pub const RADIUS: f32 = 0.5;
/// The ring under the mouse, just inside that outline so that it does not hide it.
pub const HOVER_RADIUS: f32 = 0.86;

pub struct Canvas {
    size: usize,
    /// Red, green, blue and solidity of each pixel, 0 to 255; light may go over that.
    pixels: Vec<[f32; 4]>,
    bytes: Vec<u8>,
}

impl Canvas {
    pub fn new(size: usize) -> Self {
        Self {
            size,
            pixels: vec![[0.0; 4]; size * size],
            bytes: vec![0; size * size * 4],
        }
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// Same rule as the graphics card: the new colour is added to what the
    /// new solidity leaves of the old one.
    fn lay(&mut self, x: usize, y: usize, new: [f32; 4]) {
        let old = &mut self.pixels[y * self.size + x];
        let left = 1.0 - new[3] / 255.0;
        for (o, n) in old.iter_mut().zip(new) {
            *o = *o * left + n;
        }
    }

    pub fn mesh(&mut self, mesh: &Mesh) {
        for corners in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|i| &mesh.vertices[corners[i] as usize]);
            let colours = [a, b, c].map(|v| v.color.to_array().map(f32::from));
            self.triangle([a.pos, b.pos, c.pos], &colours);
        }
    }

    fn triangle(&mut self, mut p: [Pos2; 3], colours: &[[f32; 4]; 3]) {
        let mut order = [0, 1, 2];
        let mut area = side(p[0], p[1], p[2]);
        if area < 0.0 {
            p.swap(1, 2);
            order.swap(1, 2);
            area = -area;
        }
        if !area.is_finite() || area < 1e-9 {
            return;
        }
        let range = |f: fn(&Pos2) -> f32| {
            let (low, high) = p
                .iter()
                .map(f)
                .fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
            let end = self.size as f32;
            ((low - 0.5).ceil().clamp(0.0, end) as usize)..((high + 0.5).floor().clamp(0.0, end) as usize)
        };
        let (columns, rows) = (range(|p| p.x), range(|p| p.y));
        // A pixel on a line shared by two triangles belongs to one of them only.
        let owns = [(1, 2), (2, 0), (0, 1)].map(|(i, j)| {
            let (dx, dy) = (p[j].x - p[i].x, p[j].y - p[i].y);
            dy < 0.0 || (dy == 0.0 && dx > 0.0)
        });
        for y in rows {
            for x in columns.clone() {
                let at = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
                let share = [side(p[1], p[2], at), side(p[2], p[0], at), side(p[0], p[1], at)];
                if (0..3).any(|i| share[i] < 0.0 || (share[i] == 0.0 && !owns[i])) {
                    continue;
                }
                let mix = |k: usize| (0..3).map(|i| colours[order[i]][k] * share[i] / area).sum();
                self.lay(x, y, [0, 1, 2, 3].map(mix));
            }
        }
    }

    /// A thin soft ring at `radius`, where 1 is the edge of the picture.
    pub fn ring(&mut self, colour: Color32, radius: f32, width: f32) {
        let middle = self.size as f32 * 0.5;
        let colour = colour.to_array().map(f32::from);
        for y in 0..self.size {
            for x in 0..self.size {
                let from_middle = (x as f32 + 0.5 - middle).hypot(y as f32 + 0.5 - middle);
                let off = (from_middle - middle * radius).abs();
                let strength = (width * 0.5 + 0.5 - off).clamp(0.0, 1.0);
                if strength > 0.0 {
                    self.lay(x, y, colour.map(|c| c * strength));
                }
            }
        }
    }

    /// The bytes as Windows wants them (blue, green, red, solidity), from the
    /// top left. The canvas is empty afterwards.
    pub fn finish(&mut self) -> &[u8] {
        for (out, p) in self.bytes.chunks_exact_mut(4).zip(&mut self.pixels) {
            let [r, g, b, a] = p.map(|v| v.clamp(0.0, 255.0).round() as u8);
            // Light that shines beyond the disc has to be solid enough to be seen.
            out.copy_from_slice(&[b, g, r, a.max(r).max(g).max(b)]);
            *p = [0.0; 4];
        }
        &self.bytes
    }
}

/// Twice the area of a triangle; positive when it turns clockwise on the screen.
/// Swapping `a` and `b` gives exactly the opposite, so that rounding never
/// leaves a hole between two triangles.
fn side(a: Pos2, b: Pos2, c: Pos2) -> f32 {
    let from = |a: Pos2, b: Pos2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if (a.x, a.y) <= (b.x, b.y) {
        from(a, b)
    } else {
        -from(b, a)
    }
}

pub fn draw_small_orb(canvas: &mut Canvas, scene: &Scene, state: CoreState, hovered: bool) {
    let size = canvas.size() as f32;
    let (centre, radius) = (Pos2::new(size * 0.5, size * 0.5), size * RADIUS);
    canvas.mesh(&orb::backing_disc(centre, radius));
    canvas.mesh(&orb::build(Design::Companion, Quality::Low, scene).to_mesh(centre, radius));
    if hovered {
        canvas.ring(theme::state_colour(state), HOVER_RADIUS, size / 64.0);
    }
}
