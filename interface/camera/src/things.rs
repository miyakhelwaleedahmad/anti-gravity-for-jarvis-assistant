//! Finding things in a picture: what they are and where, on this PC alone.
//!
//! The model is YOLOX-Nano (Megvii, Apache License 2.0, `model/LICENSE`). It
//! knows 80 everyday things and is often wrong about small or half-hidden ones,
//! so every thing carries how sure the model is.

use serde::Serialize;
use tract_onnx::prelude::*;

use crate::picture::Picture;

const MODEL: &[u8] = include_bytes!("../model/yolox_nano.onnx");
/// The model looks at squares of this many points.
const SIDE: usize = 416;
/// Around a picture that is not square (the model was trained with this grey).
const GREY: f32 = 114.0;
/// Below this a thing is not named.
pub const SURE_ENOUGH: f32 = 0.4;
/// Two boxes of one kind that cover each other more than this are one thing.
const SAME_THING: f32 = 0.45;

/// One thing. The box is in parts of the picture, from 0 to 1.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Thing {
    pub name: &'static str,
    pub sure: f32,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

pub struct Finder {
    model: Arc<TypedRunnableModel>,
}

impl Finder {
    pub fn new() -> TractResult<Self> {
        let model = tract_onnx::onnx()
            .model_for_read(&mut &*MODEL)?
            .with_input_fact(0, f32::fact([1, 3, SIDE, SIDE]).into())?
            .into_optimized()?
            .into_runnable()?;
        Ok(Self { model })
    }

    /// The things in the picture, the surest first.
    pub fn find(&self, picture: &Picture) -> TractResult<Vec<Thing>> {
        let (input, scale) = squared(picture);
        let input = Tensor::from_shape(&[1, 3, SIDE, SIDE], &input)?;
        let answer = self.model.run(tvec!(input.into()))?;
        let answer = answer[0].to_plain_array_view::<f32>()?;
        let rows = answer.as_slice().unwrap_or(&[]);
        Ok(read(rows, scale, picture.width as f32, picture.height as f32))
    }
}

/// The picture made to fit the model's square, grey where it does not reach,
/// and how much smaller it became.
fn squared(p: &Picture) -> (Vec<f32>, f32) {
    let scale = (SIDE as f32 / p.width as f32).min(SIDE as f32 / p.height as f32);
    let (w, h) = ((p.width as f32 * scale) as usize, (p.height as f32 * scale) as usize);
    let mut out = vec![GREY; 3 * SIDE * SIDE];
    // Between which two points each new point lies, and how far.
    let between = |to: usize, size: usize| {
        let at = ((to as f32 + 0.5) / scale - 0.5).clamp(0.0, (size - 1) as f32);
        let first = at as usize;
        (first, (first + 1).min(size - 1), at - first as f32)
    };
    let across: Vec<_> = (0..w).map(|x| between(x, p.width)).collect();
    for y in 0..h {
        let (y0, y1, down) = between(y, p.height);
        for (x, &(x0, x1, right)) in across.iter().enumerate() {
            for colour in 0..3 {
                let at = |x: usize, y: usize| f32::from(p.bgr[(y * p.width + x) * 3 + colour]);
                let upper = at(x0, y0) * (1.0 - right) + at(x1, y0) * right;
                let lower = at(x0, y1) * (1.0 - right) + at(x1, y1) * right;
                out[(colour * SIDE + y) * SIDE + x] = upper * (1.0 - down) + lower * down;
            }
        }
    }
    (out, scale)
}

/// The model's numbers as things. It answers with one row for each square of
/// three grids: middle, size, how sure it is of a thing, and of each kind.
fn read(rows: &[f32], scale: f32, width: f32, height: f32) -> Vec<Thing> {
    let mut found = Vec::new();
    let mut rows = rows.chunks_exact(5 + NAMES.len());
    for step in [8, 16, 32] {
        let side = SIDE / step;
        for (n, row) in rows.by_ref().take(side * side).enumerate() {
            let Some((kind, best)) = row[5..].iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)) else {
                continue;
            };
            let sure = row[4] * best;
            // Written so that a number that is none is left out too.
            if !(sure >= SURE_ENOUGH && row[..4].iter().all(|v| v.is_finite())) {
                continue;
            }
            let step = step as f32;
            let (x, y) = ((row[0] + (n % side) as f32) * step, (row[1] + (n / side) as f32) * step);
            let (w, h) = (row[2].exp() * step / 2.0, row[3].exp() * step / 2.0);
            let part = |v: f32, size: f32| (v / scale / size).clamp(0.0, 1.0);
            found.push(Thing {
                name: NAMES[kind],
                sure,
                left: part(x - w, width),
                top: part(y - h, height),
                right: part(x + w, width),
                bottom: part(y + h, height),
            });
        }
    }
    found.sort_by(|a, b| b.sure.total_cmp(&a.sure));
    let mut kept: Vec<Thing> = Vec::new();
    for thing in found {
        if !kept
            .iter()
            .any(|k| k.name == thing.name && shared(k, &thing) > SAME_THING)
        {
            kept.push(thing);
        }
    }
    kept
}

/// How much two boxes cover each other: 0 not at all, 1 the same box.
pub(crate) fn shared(a: &Thing, b: &Thing) -> f32 {
    let area = |t: &Thing| (t.right - t.left) * (t.bottom - t.top);
    let w = (a.right.min(b.right) - a.left.max(b.left)).max(0.0);
    let h = (a.bottom.min(b.bottom) - a.top.max(b.top)).max(0.0);
    let all = area(a) + area(b) - w * h;
    if all > 0.0 { w * h / all } else { 0.0 }
}

/// What the model was taught (COCO), in its order.
#[rustfmt::skip]
const NAMES: [&str; 80] = [
    "person", "bicycle", "car", "motorcycle", "airplane", "bus", "train", "truck", "boat", "traffic light",
    "fire hydrant", "stop sign", "parking meter", "bench", "bird", "cat", "dog", "horse", "sheep", "cow",
    "elephant", "bear", "zebra", "giraffe", "backpack", "umbrella", "handbag", "tie", "suitcase", "frisbee",
    "skis", "snowboard", "sports ball", "kite", "baseball bat", "baseball glove", "skateboard", "surfboard",
    "tennis racket", "bottle", "wine glass", "cup", "fork", "knife", "spoon", "bowl", "banana", "apple",
    "sandwich", "orange", "broccoli", "carrot", "hot dog", "pizza", "donut", "cake", "chair", "couch",
    "potted plant", "bed", "dining table", "toilet", "tv", "laptop", "mouse", "remote", "keyboard", "cell phone",
    "microwave", "oven", "toaster", "sink", "refrigerator", "book", "clock", "vase", "scissors", "teddy bear",
    "hair drier", "toothbrush",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// All rows of an answer, empty but for the ones given.
    fn answer(rows: &[(usize, [f32; 4], f32, usize, f32)]) -> Vec<f32> {
        let mut all = vec![0.0; (52 * 52 + 26 * 26 + 13 * 13) * 85];
        for (n, place, thing, kind, sure) in rows {
            all[n * 85..][..4].copy_from_slice(place);
            all[n * 85 + 4] = *thing;
            all[n * 85 + 5 + kind] = *sure;
        }
        all
    }

    #[test]
    fn a_row_becomes_a_box_in_parts_of_the_picture() {
        // The second grid, third square of the second line: middle at 40, 24; 32 wide, 16 high. The picture is twice the size.
        let n = 52 * 52 + 26 + 2;
        let found = read(
            &answer(&[(n, [0.5, 0.5, 2f32.ln(), 0.0], 0.9, 39, 0.8)]),
            0.5,
            832.0,
            416.0,
        );
        assert_eq!(found.len(), 1);
        let t = &found[0];
        assert_eq!(t.name, "bottle");
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        assert!(
            near(t.sure, 0.72) && near(t.left, 48.0 / 832.0) && near(t.right, 112.0 / 832.0),
            "{t:?}"
        );
        assert!(near(t.top, 32.0 / 416.0) && near(t.bottom, 64.0 / 416.0), "{t:?}");
    }

    #[test]
    fn one_thing_seen_twice_is_one_and_two_kinds_are_two() {
        let place = [0.5, 0.5, 1.0, 1.0];
        let beside = [-0.4, 0.5, 1.0, 1.0];
        let found = read(
            &answer(&[
                (5, place, 0.9, 39, 0.9),
                (6, beside, 0.9, 39, 0.8),
                (7, place, 0.9, 41, 0.9),
            ]),
            1.0,
            416.0,
            416.0,
        );
        assert_eq!(found.iter().map(|t| t.name).collect::<Vec<_>>(), ["bottle", "cup"]);
    }

    #[test]
    fn unsure_and_broken_numbers_are_not_named() {
        let bad = [f32::NAN, 0.0, 0.0, 0.0];
        assert!(
            read(
                &answer(&[
                    (5, [0.0; 4], 0.5, 1, 0.5),
                    (9, bad, 0.9, 1, 0.9),
                    (12, [0.0; 4], f32::NAN, 1, 0.9)
                ]),
                1.0,
                416.0,
                416.0
            )
            .is_empty()
        );
        assert!(read(&[], 1.0, 416.0, 416.0).is_empty());
    }

    #[test]
    fn a_wide_picture_is_grey_below() {
        let (square, scale) = squared(&Picture {
            width: 832,
            height: 416,
            bgr: [10, 20, 30].repeat(832 * 416),
        });
        assert_eq!(scale, 0.5);
        assert_eq!(
            (square[0], square[SIDE * SIDE], square[2 * SIDE * SIDE]),
            (10.0, 20.0, 30.0)
        );
        assert_eq!((square[207 * SIDE], square[208 * SIDE]), (10.0, GREY));
    }
}
