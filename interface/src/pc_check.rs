//! Measures how this PC runs the interface. Every number comes from this
//! program while it runs; nothing is estimated. The report holds no names,
//! folders, addresses or keys.

use std::fmt::Write as _;
use std::time::Duration;

use crate::orb::Quality;

pub const ORDER: [Quality; 3] = [Quality::Low, Quality::Normal, Quality::High];
/// Drawing slower than this looks jerky.
pub const SMOOTH_FPS: f32 = 30.0;
const WARM_UP: Duration = Duration::from_millis(500);
const SPEED_STEP: Duration = Duration::from_secs(4);
const NORMAL_USE: Duration = Duration::from_secs(6);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graphics {
    pub card: String,
    pub maker: String,
    pub opengl: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speed {
    pub fps: f32,
    /// The slowest 5% of the pictures took at least this long.
    pub slow_ms: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Speed(Quality),
    /// The normal, limited drawing rate: what JARVIS costs while it waits.
    NormalUse(Quality),
}

/// Runs the steps one after another, driven by the clock it is given.
#[derive(Clone, Debug)]
pub struct Check {
    step: usize,
    step_started: Duration,
    frames: Vec<Duration>,
    cpu_at_start: Option<Duration>,
    pub speeds: [Option<Speed>; 3],
    pub cpu_percent: Option<f32>,
}

impl Check {
    pub fn start(now: Duration) -> Self {
        Self {
            step: 0,
            step_started: now,
            frames: Vec::new(),
            cpu_at_start: None,
            speeds: [None; 3],
            cpu_percent: None,
        }
    }

    /// What to draw now; `None` when the check is finished.
    pub fn step(&self) -> Option<Step> {
        match self.step {
            i if i < ORDER.len() => Some(Step::Speed(ORDER[i])),
            i if i == ORDER.len() => Some(Step::NormalUse(self.best_quality())),
            _ => None,
        }
    }

    /// The highest quality that stays smooth here; low when none does.
    pub fn best_quality(&self) -> Quality {
        let smooth = |i: &usize| {
            self.speeds[*i].is_some_and(|s| s.fps >= SMOOTH_FPS && s.slow_ms <= 2000.0 / SMOOTH_FPS)
        };
        (0..ORDER.len())
            .rev()
            .find(smooth)
            .map_or(Quality::Low, |i| ORDER[i])
    }

    /// Call once for each picture drawn. `cpu` is this program's processor time so far.
    pub fn picture_drawn(&mut self, now: Duration, cpu: Duration, processors: usize) {
        let Some(step) = self.step() else { return };
        let since = now.saturating_sub(self.step_started);
        if since < WARM_UP {
            return;
        }
        let cpu_at_start = *self.cpu_at_start.get_or_insert(cpu);
        self.frames.push(now);
        let length = if matches!(step, Step::Speed(_)) {
            SPEED_STEP
        } else {
            NORMAL_USE
        };
        if since < length {
            return;
        }
        match step {
            Step::Speed(_) => self.speeds[self.step] = speed_of(&self.frames),
            Step::NormalUse(_) => {
                let wall = now.saturating_sub(self.frames[0]).as_secs_f32();
                if wall > 0.0 {
                    let used = cpu.saturating_sub(cpu_at_start).as_secs_f32();
                    self.cpu_percent = Some(used / wall / processors.max(1) as f32 * 100.0);
                }
            }
        }
        self.step += 1;
        self.step_started = now;
        self.frames.clear();
        self.cpu_at_start = None;
    }
}

fn speed_of(frames: &[Duration]) -> Option<Speed> {
    let mut gaps: Vec<f32> = frames
        .windows(2)
        .map(|w| (w[1].saturating_sub(w[0])).as_secs_f32() * 1000.0)
        .collect();
    if gaps.is_empty() {
        return None;
    }
    let total: f32 = gaps.iter().sum();
    gaps.sort_by(f32::total_cmp);
    let slow = gaps[(gaps.len() * 95 / 100).min(gaps.len() - 1)];
    Some(Speed {
        fps: 1000.0 * gaps.len() as f32 / total.max(0.001),
        slow_ms: slow,
    })
}

pub fn quality_name(q: Quality) -> &'static str {
    match q {
        Quality::Low => "Low",
        Quality::Normal => "Normal",
        Quality::High => "High",
    }
}

/// What the owner saw around the small orb.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrbLook {
    Clear,
    Box,
    NotSeen,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub graphics: Graphics,
    pub screen: Option<(f32, f32)>,
    pub scale: f32,
    pub memory_mb: Option<f32>,
    pub speeds: [Option<Speed>; 3],
    pub cpu_percent: Option<f32>,
    pub orb: Option<OrbLook>,
}

impl Report {
    pub fn text(&self) -> String {
        let or_unknown = |s: &str| {
            if s.trim().is_empty() {
                "Unknown".to_owned()
            } else {
                s.trim().to_owned()
            }
        };
        let mut t = format!(
            "JARVIS interface PC check, version {}\n",
            env!("CARGO_PKG_VERSION")
        );
        let _ = writeln!(
            t,
            "System: {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        let _ = writeln!(t, "Graphics card: {}", or_unknown(&self.graphics.card));
        let _ = writeln!(t, "Graphics maker: {}", or_unknown(&self.graphics.maker));
        let _ = writeln!(t, "OpenGL: {}", or_unknown(&self.graphics.opengl));
        let screen = self
            .screen
            .map_or_else(|| "Unknown".to_owned(), |(w, h)| format!("{w:.0} x {h:.0}"));
        let _ = writeln!(t, "Screen: {screen}, scale {:.2}", self.scale);
        for (q, s) in ORDER.iter().zip(self.speeds) {
            let line = s.map_or_else(
                || "Not measured".to_owned(),
                |s| {
                    format!(
                        "{:.0} pictures a second (slowest {:.0} ms)",
                        s.fps, s.slow_ms
                    )
                },
            );
            let _ = writeln!(t, "{} quality: {line}", quality_name(*q));
        }
        let number = |v: Option<f32>, unit: &str| {
            v.map_or_else(|| "Not measured".to_owned(), |v| format!("{v:.1}{unit}"))
        };
        let _ = writeln!(
            t,
            "Processor in normal use: {}",
            number(self.cpu_percent, "% of the whole processor")
        );
        let _ = writeln!(t, "Memory: {}", number(self.memory_mb, " MB"));
        let orb = match self.orb {
            Some(OrbLook::Clear) => "Round, desktop visible around it",
            Some(OrbLook::Box) => "A box is visible around it",
            Some(OrbLook::NotSeen) => "Not visible",
            None => "Not answered",
        };
        let _ = writeln!(t, "Small orb: {orb}");
        t
    }
}
