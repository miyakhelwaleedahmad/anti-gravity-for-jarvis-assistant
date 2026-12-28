//! One picture from the camera.

/// Three bytes a point (blue, green, red), from the top left, without gaps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub bgr: Vec<u8>,
}

impl Picture {
    /// From Windows' own form: four bytes a point, and `stride` bytes from one
    /// line to the next. A negative stride means the lowest line comes first.
    /// `None` when there are fewer bytes than the size needs.
    pub fn from_bgrx(bytes: &[u8], width: usize, height: usize, stride: isize) -> Option<Self> {
        let line = width.checked_mul(4)?;
        let step = stride.unsigned_abs();
        if width == 0 || height == 0 || step < line || bytes.len() < step.checked_mul(height - 1)?.checked_add(line)? {
            return None;
        }
        let mut bgr = Vec::with_capacity(width * height * 3);
        for y in 0..height {
            let row = if stride < 0 { height - 1 - y } else { y };
            for point in bytes[row * step..][..line].chunks_exact(4) {
                bgr.extend_from_slice(&point[..3]);
            }
        }
        Some(Self { width, height, bgr })
    }

    /// Made to fit a square of `side` points for a model, `beside` where it
    /// does not reach, one colour after the other; and how much smaller it became.
    pub(crate) fn squared(&self, side: usize, beside: f32) -> (Vec<f32>, f32) {
        let scale = (side as f32 / self.width as f32).min(side as f32 / self.height as f32);
        let (w, h) = (
            (self.width as f32 * scale) as usize,
            (self.height as f32 * scale) as usize,
        );
        let mut out = vec![beside; 3 * side * side];
        // Between which two points each new point lies, and how far.
        let between = |to: usize, size: usize| {
            let at = ((to as f32 + 0.5) / scale - 0.5).clamp(0.0, (size - 1) as f32);
            let first = at as usize;
            (first, (first + 1).min(size - 1), at - first as f32)
        };
        let across: Vec<_> = (0..w).map(|x| between(x, self.width)).collect();
        for y in 0..h {
            let (y0, y1, down) = between(y, self.height);
            for (x, &(x0, x1, right)) in across.iter().enumerate() {
                for colour in 0..3 {
                    let at = |x: usize, y: usize| f32::from(self.bgr[(y * self.width + x) * 3 + colour]);
                    let upper = at(x0, y0) * (1.0 - right) + at(x1, y0) * right;
                    let lower = at(x0, y1) * (1.0 - right) + at(x1, y1) * right;
                    out[(colour * side + y) * side + x] = upper * (1.0 - down) + lower * down;
                }
            }
        }
        (out, scale)
    }

    /// How bright it is on average, from 0 (black) to 255. A covered camera gives nearly 0.
    pub fn brightness(&self) -> u8 {
        let sum: u64 = self.bgr.iter().map(|b| u64::from(*b)).sum();
        u8::try_from(sum / (self.bgr.len().max(1) as u64)).unwrap_or(u8::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two points wide, two lines, with four spare bytes after each line.
    const BYTES: [u8; 24] = [
        1, 2, 3, 9, 4, 5, 6, 9, 0, 0, 0, 0, 7, 8, 9, 9, 10, 11, 12, 9, 0, 0, 0, 0,
    ];

    #[test]
    fn spare_bytes_are_left_out() {
        let p = Picture::from_bgrx(&BYTES, 2, 2, 12).unwrap();
        assert_eq!(p.bgr, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
    }

    #[test]
    fn a_picture_from_the_bottom_up_is_turned() {
        let p = Picture::from_bgrx(&BYTES, 2, 2, -12).unwrap();
        assert_eq!(p.bgr, [7, 8, 9, 10, 11, 12, 1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn too_few_bytes_are_no_picture() {
        assert_eq!(Picture::from_bgrx(&BYTES[..19], 2, 2, 12), None);
        assert_eq!(Picture::from_bgrx(&BYTES, 2, 2, 7), None);
        assert_eq!(Picture::from_bgrx(&BYTES, 0, 2, 12), None);
        assert_eq!(Picture::from_bgrx(&BYTES, usize::MAX, 2, 12), None);
        assert!(
            Picture::from_bgrx(&BYTES[..20], 2, 2, 12).is_some(),
            "the last line needs no spare bytes"
        );
    }

    #[test]
    fn a_covered_camera_is_dark() {
        assert_eq!(
            Picture {
                width: 1,
                height: 1,
                bgr: vec![0, 0, 3]
            }
            .brightness(),
            1
        );
        assert_eq!(
            Picture {
                width: 1,
                height: 1,
                bgr: vec![255; 3]
            }
            .brightness(),
            255
        );
    }

    #[test]
    fn a_wide_picture_is_made_to_fit_and_filled_below() {
        const SIDE: usize = 416;
        let wide = Picture {
            width: 832,
            height: 416,
            bgr: [10, 20, 30].repeat(832 * 416),
        };
        let (square, scale) = wide.squared(SIDE, 114.0);
        assert_eq!(scale, 0.5);
        assert_eq!(
            (square[0], square[SIDE * SIDE], square[2 * SIDE * SIDE]),
            (10.0, 20.0, 30.0)
        );
        assert_eq!((square[207 * SIDE], square[208 * SIDE]), (10.0, 114.0));
    }
}
