//! Finding faces and comparing them, on this PC alone (camera step 5.5).
//!
//! Two small models: YuNet (Shiqi Yu, MIT, `model/YUNET-LICENSE`) finds faces
//! with the places of eyes, nose and mouth. `SFace` (Zhong and others, Apache
//! License 2.0, `model/SFACE-LICENSE`) turns one face into 128 numbers that
//! are close to each other for one person. They cannot tell a person from a
//! photo of that person, so a known face never opens or allows anything.

use tract_onnx::prelude::*;

use crate::picture::Picture;

const FIND: &[u8] = include_bytes!("../model/yunet.onnx");
const COMPARE: &[u8] = include_bytes!("../model/sface.onnx");
/// The finder looks at squares of this many points: enough for a face up to about three metres away.
const SIDE: usize = 320;
/// Below this it is no face.
const SURE_ENOUGH: f32 = 0.8;
/// Two boxes that cover each other more than this are one face.
const SAME_FACE: f32 = 0.3;
/// The face that is compared: a square of this many points, eyes, nose and mouth always in these places.
const CUT: usize = 112;
const PLACES: [(f32, f32); 5] = [
    (38.2946, 51.6963),
    (73.5318, 51.5014),
    (56.0252, 71.7366),
    (41.5493, 92.3655),
    (70.7299, 92.2041),
];

/// One face, in points of the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub sure: f32,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    /// The eye on the left of the picture, the other eye, the nose, and the corners of the mouth from the left.
    pub points: [(f32, f32); 5],
}

impl Face {
    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn middle(&self) -> (f32, f32) {
        (self.left.midpoint(self.right), self.top.midpoint(self.bottom))
    }
}

/// What a face looks like, as 128 numbers of length 1. No picture can be made from it with this program.
#[derive(Clone, Debug, PartialEq)]
pub struct Look(pub [f32; Self::SIZE]);

impl Look {
    pub const SIZE: usize = 128;

    /// `None` when the numbers are none.
    pub fn new(numbers: &[f32]) -> Option<Self> {
        let mut look: [f32; Self::SIZE] = numbers.try_into().ok()?;
        let length = look.iter().map(|v| v * v).sum::<f32>().sqrt();
        if !(length.is_finite() && length > 1e-6) {
            return None;
        }
        look.iter_mut().for_each(|v| *v /= length);
        Some(Self(look))
    }

    /// 1 is the same, 0 nothing alike. The makers call 0.363 and more one person.
    pub fn alike(&self, other: &Self) -> f32 {
        self.0.iter().zip(&other.0).map(|(a, b)| a * b).sum()
    }
}

pub struct Faces {
    find: Arc<TypedRunnableModel>,
    compare: Arc<TypedRunnableModel>,
}

fn model(bytes: &[u8], side: usize) -> TractResult<Arc<TypedRunnableModel>> {
    tract_onnx::onnx()
        .model_for_read(&mut &*bytes)?
        .with_input_fact(0, f32::fact([1, 3, side, side]).into())?
        .into_optimized()?
        .into_runnable()
}

impl Faces {
    pub fn new() -> TractResult<Self> {
        Ok(Self {
            find: model(FIND, SIDE)?,
            compare: model(COMPARE, CUT)?,
        })
    }

    /// The faces in the picture, the largest first.
    pub fn find(&self, picture: &Picture) -> TractResult<Vec<Face>> {
        let (input, scale) = picture.squared(SIDE, 0.0);
        let input = Tensor::from_shape(&[1, 3, SIDE, SIDE], &input)?;
        let answer = self.find.run(tvec!(input.into()))?;
        let parts = answer
            .iter()
            .map(|part| Ok(part.to_plain_array_view::<f32>()?.iter().copied().collect()))
            .collect::<TractResult<Vec<Vec<f32>>>>()?;
        Ok(read(&parts, scale))
    }

    /// What this face looks like; `None` when the face cannot be cut out.
    pub fn look(&self, picture: &Picture, face: &Face) -> TractResult<Option<Look>> {
        let Some(cut) = cut(picture, &face.points) else {
            return Ok(None);
        };
        let input = Tensor::from_shape(&[1, 3, CUT, CUT], &cut)?;
        let answer = self.compare.run(tvec!(input.into()))?;
        let numbers: Vec<f32> = answer[0].to_plain_array_view::<f32>()?.iter().copied().collect();
        Ok(Look::new(&numbers))
    }
}

/// The model's numbers as faces. For each square of three grids it says: how
/// sure of a face (two numbers), its box, and its five points.
fn read(parts: &[Vec<f32>], scale: f32) -> Vec<Face> {
    let mut found = Vec::new();
    for (grid, step) in [8_usize, 16, 32].into_iter().enumerate() {
        let part = |n: usize| parts.get(n * 3 + grid).map_or(&[][..], Vec::as_slice);
        let side = SIDE / step;
        let rows = part(0)
            .iter()
            .zip(part(1))
            .zip(part(2).chunks_exact(4))
            .zip(part(3).chunks_exact(10));
        for (n, (((face, thing), place), points)) in rows.take(side * side).enumerate() {
            let sure = (face.clamp(0.0, 1.0) * thing.clamp(0.0, 1.0)).sqrt();
            // Written so that a number that is none is left out too.
            if !(sure >= SURE_ENOUGH && place.iter().chain(points).all(|v| v.is_finite())) {
                continue;
            }
            let (column, line) = ((n % side) as f32, (n / side) as f32);
            let step = step as f32;
            let at = |x: f32, y: f32| ((x + column) * step / scale, (y + line) * step / scale);
            let (x, y) = at(place[0], place[1]);
            let half = |v: f32| v.exp() * step / scale / 2.0;
            let (w, h) = (half(place[2]), half(place[3]));
            found.push(Face {
                sure,
                left: x - w,
                top: y - h,
                right: x + w,
                bottom: y + h,
                points: std::array::from_fn(|p| at(points[p * 2], points[p * 2 + 1])),
            });
        }
    }
    found.sort_by(|a, b| b.sure.total_cmp(&a.sure));
    let mut kept: Vec<Face> = Vec::new();
    for face in found {
        if !kept.iter().any(|k| shared(k, &face) > SAME_FACE) {
            kept.push(face);
        }
    }
    kept.sort_by(|a, b| b.width().total_cmp(&a.width()));
    kept
}

fn shared(a: &Face, b: &Face) -> f32 {
    let area = |f: &Face| f.width() * (f.bottom - f.top);
    let w = (a.right.min(b.right) - a.left.max(b.left)).max(0.0);
    let h = (a.bottom.min(b.bottom) - a.top.max(b.top)).max(0.0);
    let all = area(a) + area(b) - w * h;
    if all > 0.0 { w * h / all } else { 0.0 }
}

/// The face turned upright and made to size, so that its five points lie as
/// near as possible to `PLACES`: red, green and blue, one colour after the
/// other, black beside the picture. `None` when the points lie on one spot.
fn cut(p: &Picture, points: &[(f32, f32); 5]) -> Option<Vec<f32>> {
    let middle = |of: &[(f32, f32); 5]| {
        let (x, y) = of.iter().fold((0.0, 0.0), |s, v| (s.0 + v.0, s.1 + v.1));
        (x / 5.0, y / 5.0)
    };
    let (seen, wanted) = (middle(points), middle(&PLACES));
    // Least squares: how much the face is turned and made larger or smaller.
    let (mut along, mut across, mut size) = (0.0, 0.0, 0.0);
    for (at, place) in points.iter().zip(&PLACES) {
        let (sx, sy) = (at.0 - seen.0, at.1 - seen.1);
        let (dx, dy) = (place.0 - wanted.0, place.1 - wanted.1);
        along += dx * sx + dy * sy;
        across += dy * sx - dx * sy;
        size += sx * sx + sy * sy;
    }
    let (a, b) = (along / size, across / size);
    let back = a * a + b * b;
    if !(back.is_finite() && back > 1e-9) {
        return None;
    }
    let colour = |x: i64, y: i64, c: usize| match (usize::try_from(x), usize::try_from(y)) {
        (Ok(x), Ok(y)) if x < p.width && y < p.height => f32::from(p.bgr[(y * p.width + x) * 3 + c]),
        _ => 0.0,
    };
    let mut out = vec![0.0; 3 * CUT * CUT];
    for y in 0..CUT {
        for x in 0..CUT {
            let (dx, dy) = (x as f32 - wanted.0, y as f32 - wanted.1);
            let (sx, sy) = (seen.0 + (a * dx + b * dy) / back, seen.1 + (a * dy - b * dx) / back);
            let (left, top) = (sx.floor(), sy.floor());
            let (right, down) = (sx - left, sy - top);
            let (left, top) = (left as i64, top as i64);
            for (n, c) in [2, 1, 0].into_iter().enumerate() {
                let upper = colour(left, top, c) * (1.0 - right) + colour(left + 1, top, c) * right;
                let lower = colour(left, top + 1, c) * (1.0 - right) + colour(left + 1, top + 1, c) * right;
                out[(n * CUT + y) * CUT + x] = upper * (1.0 - down) + lower * down;
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All parts of an answer, empty but for these faces: square of the first grid, how sure, place.
    fn answer(faces: &[(usize, f32, [f32; 4])]) -> Vec<Vec<f32>> {
        let squares = [40 * 40, 20 * 20, 10 * 10];
        let mut parts: Vec<Vec<f32>> = [1, 1, 4, 10]
            .iter()
            .flat_map(|numbers| squares.map(|s| vec![0.0; s * numbers]))
            .collect();
        for (n, sure, place) in faces {
            parts[0][*n] = *sure;
            parts[3][*n] = *sure;
            parts[6][n * 4..][..4].copy_from_slice(place);
            for (i, v) in parts[9][n * 10..][..10].iter_mut().enumerate() {
                *v = i as f32;
            }
        }
        parts
    }

    #[test]
    fn a_square_becomes_a_face_in_points_of_the_picture() {
        // Third square of the second line, 8 points each; the picture is twice the size.
        let found = read(&answer(&[(42, 0.9, [0.5, 0.5, 2f32.ln(), 4f32.ln()])]), 0.5);
        assert_eq!(found.len(), 1);
        let f = &found[0];
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(near(f.sure, 0.9) && near(f.left, 24.0) && near(f.right, 56.0), "{f:?}");
        assert!(near(f.top, -8.0) && near(f.bottom, 56.0), "{f:?}");
        assert!(near(f.points[1].0, 64.0) && near(f.points[1].1, 64.0), "{f:?}");
        assert_eq!(f.middle(), (40.0, 24.0));
    }

    #[test]
    fn one_face_seen_twice_is_one_the_largest_comes_first_and_doubtful_ones_do_not() {
        let small = [0.5, 0.5, 1.0, 1.0];
        let large = [0.5, 0.5, 2.0, 2.0];
        let faces = answer(&[
            (5, 0.99, small),
            (6, 0.9, [-0.4, 0.5, 1.0, 1.0]),
            (900, 0.85, large),
            (300, 0.7, small),
            (1500, f32::NAN, small),
            (1200, 0.9, [0.0, f32::NAN, 1.0, 1.0]),
        ]);
        let found = read(&faces, 1.0);
        assert_eq!(found.iter().map(|f| f.sure).collect::<Vec<_>>().len(), 2);
        assert!(found[0].width() > found[1].width());
        assert!(read(&[], 1.0).is_empty());
    }

    #[test]
    fn a_face_that_already_lies_right_is_cut_out_as_it_is() {
        let mut p = Picture {
            width: 200,
            height: 150,
            bgr: vec![0; 200 * 150 * 3],
        };
        for (i, v) in p.bgr.iter_mut().enumerate() {
            *v = (i / 3 % 200) as u8 + (i % 3) as u8;
        }
        let moved = PLACES.map(|(x, y)| (x + 30.0, y + 20.0));
        let out = cut(&p, &moved).unwrap();
        // Blue is the column, red two more.
        assert!((out[50 * CUT + 60] - 92.0).abs() < 0.01, "{}", out[50 * CUT + 60]);
        assert!((out[(2 * CUT + 50) * CUT + 60] - 90.0).abs() < 0.01);
        // Twice as large and lying on its side: the same points again.
        let turned = PLACES.map(|(x, y)| (190.0 - y, x));
        let out = cut(&p, &turned).unwrap();
        assert!((out[(2 * CUT + 50) * CUT + 60] - 140.0).abs() < 0.01);
    }

    #[test]
    fn points_on_one_spot_are_no_face() {
        let p = Picture {
            width: 4,
            height: 4,
            bgr: vec![9; 48],
        };
        assert_eq!(cut(&p, &[(2.0, 2.0); 5]), None);
        assert_eq!(cut(&p, &[(f32::NAN, 2.0); 5]), None);
    }

    #[test]
    fn looks_are_compared_by_direction_only() {
        let look = |v: f32, w: f32| {
            let mut n = vec![0.0; Look::SIZE];
            (n[0], n[1]) = (v, w);
            Look::new(&n).unwrap()
        };
        assert!((look(3.0, 0.0).alike(&look(9.0, 0.0)) - 1.0).abs() < 1e-6);
        assert!((look(1.0, 0.0).alike(&look(1.0, 1.0)) - 0.5f32.sqrt()).abs() < 1e-6);
        assert_eq!(Look::new(&[0.0; Look::SIZE]), None);
        assert_eq!(Look::new(&[f32::NAN; Look::SIZE]), None);
        assert_eq!(Look::new(&[1.0; 5]), None);
    }
}
