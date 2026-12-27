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
}
