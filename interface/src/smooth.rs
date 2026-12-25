//! Keeps the movement smooth: when this PC cannot keep up, less is drawn.

use std::time::Duration;

use crate::orb::Quality;

/// Pictures that must be late, on average, before anything changes (about 3 seconds).
const WINDOW: u32 = 60;

#[derive(Clone, Debug, Default)]
pub struct Governor {
    pictures: u32,
    late: f32,
}

impl Governor {
    /// `gap`: time since the last picture. `wanted`: the time that was asked for.
    /// Returns a lower quality when the pictures keep coming much too late.
    /// It never raises the quality by itself, so it cannot swing back and forth.
    pub fn picture(&mut self, gap: Duration, wanted: Duration, now: Quality) -> Option<Quality> {
        let ratio = gap.as_secs_f32() / wanted.as_secs_f32().max(0.001);
        // One long pause is a hidden window or a sleeping PC, not a slow one.
        if ratio > 12.0 {
            self.reset();
            return None;
        }
        self.pictures += 1;
        self.late += ratio;
        if self.pictures < WINDOW {
            return None;
        }
        let average = self.late / self.pictures as f32;
        self.reset();
        match now {
            Quality::High if average > 1.6 => Some(Quality::Normal),
            Quality::Normal if average > 1.6 => Some(Quality::Low),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
