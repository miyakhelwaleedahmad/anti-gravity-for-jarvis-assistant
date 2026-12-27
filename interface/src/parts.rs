//! The building blocks of the screens.

use eframe::egui::{self, Align, Color32, Layout, Pos2, RichText, Sense, Shape, Stroke, Ui, vec2};

use crate::film;
use crate::theme;
use crate::views::At;

/// How something is going. Each has its own shape as well as its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Busy,
    Warn,
    Bad,
    Off,
}

impl Tone {
    pub fn colour(self) -> Color32 {
        match self {
            Self::Good => theme::GREEN,
            Self::Busy => theme::CYAN,
            Self::Warn => theme::AMBER,
            Self::Bad => theme::RED,
            Self::Off => theme::OFFLINE,
        }
    }

    /// The tone of a status word JARVIS uses. Unknown words are neither good nor bad.
    pub fn of(word: &str) -> Self {
        match word.to_ascii_lowercase().as_str() {
            "online" | "healthy" | "done" | "completed" | "success" | "verified" | "resolved" | "works" => Self::Good,
            "running" | "executing" | "in_progress" | "planning" | "building" | "loading" | "starting"
            | "validating" | "ready" | "repairing" | "verifying" | "diagnosing" => Self::Busy,
            "degraded" | "stale" | "retry" | "waiting" | "paused" | "blocked" | "warning" | "medium"
            | "awaiting_approval" | "interrupted" | "reopened" | "open" | "repair_planned" => Self::Warn,
            "offline" | "failing" | "failed" | "failure" | "fails" | "error" | "critical" | "high" | "timed_out"
            | "expired" => Self::Bad,
            _ => Self::Off,
        }
    }
}

/// A status word as a person writes it.
pub fn plain(word: &str) -> String {
    let lower = word.replace('_', " ").to_lowercase();
    let mut chars = lower.chars();
    chars.next().map_or_else(
        || "Unknown".into(),
        |c| c.to_uppercase().collect::<String>() + chars.as_str(),
    )
}

/// JARVIS's short service names in plain words.
pub fn service(name: &str) -> String {
    match name {
        "llm" => "AI model".into(),
        "stt" => "Speech recognition".into(),
        "tts" => "Speaking".into(),
        "wake_word" => "Wake word".into(),
        "redis" => "Quick memory (Redis)".into(),
        "vector_memory" => "Long-term memory search".into(),
        "tool_registry" => "Tools".into(),
        other => plain(other),
    }
}

pub fn mark(ui: &mut Ui, tone: Tone) {
    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
    let (c, colour) = (r.center(), tone.colour());
    let at = |x: f32, y: f32| Pos2::new(c.x + x, c.y + y);
    let line = Stroke::new(2.0, colour);
    let p = ui.painter();
    match tone {
        Tone::Good => p.circle_filled(c, 4.5, colour),
        Tone::Busy => {
            p.circle_stroke(c, 5.0, Stroke::new(1.5, colour));
            p.circle_filled(c, 2.0, colour)
        }
        Tone::Warn => p.add(Shape::convex_polygon(
            vec![at(0.0, -5.5), at(5.5, 4.5), at(-5.5, 4.5)],
            colour,
            Stroke::NONE,
        )),
        Tone::Bad => {
            p.line_segment([at(-4.0, -4.0), at(4.0, 4.0)], line);
            p.line_segment([at(-4.0, 4.0), at(4.0, -4.0)], line)
        }
        Tone::Off => p.circle_stroke(c, 4.5, Stroke::new(1.5, colour)),
    };
}

/// A mark with its word.
pub fn status(ui: &mut Ui, tone: Tone, words: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        mark(ui, tone);
        // Otherwise long words make the whole page wider than the window.
        ui.add(egui::Label::new(RichText::new(words).color(tone.colour())).wrap());
    });
}

pub fn card(ui: &mut Ui, title: &str, contents: impl FnOnce(&mut Ui)) {
    // The panel goes behind its contents, whose height is known only afterwards.
    let behind = ui.painter().add(Shape::Noop);
    let shown = theme::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        // Columns stretch their text by default, which leaves wide gaps between words.
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.label(RichText::new(title).font(film::title(13.0)));
            ui.add_space(4.0);
            contents(ui);
        });
    });
    let edge = theme::CYAN.gamma_multiply(0.55);
    ui.painter().set(behind, film::panel(shown.response.rect, edge));
    ui.add_space(12.0);
}

pub fn dim(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).color(theme::TEXT_DIM));
}

/// Name on the left, value beside it.
pub fn fact(ui: &mut Ui, name: &str, value: impl Into<String>) {
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(170.0, 18.0), Layout::left_to_right(Align::Min), |ui| {
            ui.set_min_width(170.0);
            dim(ui, name);
        });
        ui.vertical(|ui| ui.label(value.into()));
    });
}

/// One entry of a list: a mark, what it is, when, and details below.
pub struct Item<'a> {
    pub tone: Tone,
    pub title: &'a str,
    /// The word that goes with the mark.
    pub word: String,
    pub when: Option<At>,
    pub details: Vec<String>,
}

impl Item<'_> {
    pub fn show(self, ui: &mut Ui) {
        ui.horizontal_top(|ui| {
            ui.add_space(2.0);
            mark(ui, self.tone);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(self.title);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(RichText::new(self.word).small().color(self.tone.colour()));
                    if let Some(at) = self.when {
                        ui.label(RichText::new(ago(at, now())).small().color(theme::TEXT_DIM));
                    }
                });
                for d in &self.details {
                    ui.label(RichText::new(d).small().color(theme::TEXT_DIM));
                }
            });
        });
        ui.add_space(4.0);
    }
}

/// Said instead of an empty area.
pub fn nothing(ui: &mut Ui, words: &str) {
    dim(ui, words);
}

/// A small line of measured values over time, scaled to `top`.
pub fn history(ui: &mut Ui, name: &str, unit: &str, values: &[f32], top: f32, colour: Color32) {
    let now = values.last().copied().unwrap_or(0.0);
    let highest = values.iter().copied().fold(0.0, f32::max);
    ui.horizontal(|ui| {
        dim(ui, name);
        ui.label(format!("{now:.0}{unit}"));
        dim(ui, format!("highest {highest:.0}{unit}"));
    });
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    let words = format!("{name}: now {now:.0}{unit}, highest {highest:.0}{unit}");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &words));
    let p = ui.painter();
    p.rect_filled(rect, 6.0, theme::BACKGROUND);
    if values.len() > 1 {
        let points = values.iter().enumerate().map(|(i, v)| {
            let x = rect.left() + rect.width() * i as f32 / (values.len() - 1) as f32;
            Pos2::new(
                x,
                rect.bottom() - 3.0 - (rect.height() - 6.0) * (v / top.max(1.0)).clamp(0.0, 1.0),
            )
        });
        p.add(Shape::line(points.collect(), Stroke::new(1.5, colour)));
    }
    ui.add_space(4.0);
}

pub fn now() -> At {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0))
}

pub fn ago(at: At, now: At) -> String {
    match now.saturating_sub(at) / 1000 {
        s if s < 5 => "just now".into(),
        s if s < 90 => format!("{s} s ago"),
        s if s < 90 * 60 => format!("{} min ago", (s + 30) / 60),
        s if s < 36 * 3600 => format!("{} h ago", (s + 1800) / 3600),
        s => format!("{} days ago", (s + 43_200) / 86_400),
    }
}

pub fn lasts(seconds: u64) -> String {
    match seconds {
        s if s < 60 => format!("{s} s"),
        s if s < 3600 => format!("{} min {} s", s / 60, s % 60),
        s => format!("{} h {} min", s / 3600, s % 3600 / 60),
    }
}

pub fn millis(ms: f64) -> String {
    if ms < 1000.0 {
        format!("{ms:.0} ms")
    } else {
        format!("{:.1} s", ms / 1000.0)
    }
}

pub fn risk(level: u8) -> &'static str {
    match level {
        0 => "Safe",
        1 => "Low risk",
        2 => "Moderate risk",
        3 => "High risk",
        _ => "Critical risk",
    }
}

pub fn permission(level: u8) -> &'static str {
    match level {
        0 => "Read only",
        1 => "Safe control",
        2 => "Full control",
        _ => "Unknown",
    }
}
