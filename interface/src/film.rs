//! The look of the film screens: thin ice-blue lines, panels with a cut
//! corner, round instruments, and the globe in the middle. The shapes are our
//! own (`docs/implementation/look`). Whatever is drawn shows something real;
//! a value JARVIS does not know is a dash, never a number.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Mesh, Painter, Pos2, Rect, RichText, Shape, Stroke, StrokeKind, Ui,
    pos2, vec2,
};

use crate::energy::{CoreState, Scene};
use crate::orb::Quality;
use crate::parts;
use crate::theme;
use crate::views::{At, Overview};

pub(crate) const ICE: Color32 = Color32::from_rgb(228, 249, 255);
pub(crate) const LINE: Color32 = Color32::from_rgb(127, 221, 242);
const DEEP: Color32 = Color32::from_rgb(44, 156, 192);
const GLASS: Color32 = Color32::from_rgba_premultiplied(4, 20, 28, 88);
/// Smaller than this, the page with plain cards is easier to read.
const SMALLEST: egui::Vec2 = vec2(860.0, 520.0);

/// Wide letters for titles.
pub fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("film title".into()))
}

/// Narrow letters for names and values.
pub fn text(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("film".into()))
}

pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("film strong".into()))
}

/// The three fonts, both under the SIL Open Font License (`fonts/`). A letter
/// they do not have comes from the program's usual font.
pub fn add_fonts(ctx: &egui::Context) {
    let mut all = egui::FontDefinitions::default();
    let usual = all.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (family, bytes) in [
        ("film title", &include_bytes!("../fonts/Michroma-Regular.ttf")[..]),
        ("film", &include_bytes!("../fonts/SairaSemiCondensed-Regular.ttf")[..]),
        (
            "film strong",
            &include_bytes!("../fonts/SairaSemiCondensed-SemiBold.ttf")[..],
        ),
    ] {
        all.font_data
            .insert(family.into(), egui::FontData::from_static(bytes).into());
        let order = std::iter::once(family.to_owned()).chain(usual.iter().cloned());
        all.families.insert(FontFamily::Name(family.into()), order.collect());
    }
    ctx.set_fonts(all);
}

pub(crate) fn faint(c: Color32, strength: f32) -> Color32 {
    c.gamma_multiply(strength.clamp(0.0, 1.0))
}

/// Light that adds to what is below it, as a glow does.
pub(crate) fn glow(c: Color32, strength: f32) -> Color32 {
    let [r, g, b, _] = faint(c, strength).to_array();
    Color32::from_rgba_premultiplied(r, g, b, 0)
}

fn on_circle(c: Pos2, r: f32, a: f32) -> Pos2 {
    c + r * vec2(a.cos(), a.sin())
}

fn arc(p: &Painter, c: Pos2, r: f32, from: f32, to: f32, width: f32, colour: Color32) {
    let steps = ((to - from).abs() * r.sqrt() * 1.6).ceil().clamp(2.0, 120.0);
    let points = (0..=steps as usize)
        .map(|i| on_circle(c, r, from + (to - from) * i as f32 / steps))
        .collect();
    p.add(Shape::line(points, Stroke::new(width, colour)));
}

/// An arc with light around it.
pub(crate) fn lit_arc(p: &Painter, c: Pos2, r: f32, from: f32, to: f32, width: f32, colour: Color32) {
    arc(p, c, r, from, to, width + 7.0, glow(colour, 0.10));
    arc(p, c, r, from, to, width + 3.0, glow(colour, 0.16));
    arc(p, c, r, from, to, width, colour);
}

pub(crate) fn dashes(p: &Painter, c: Pos2, r: f32, (count, filled): (u32, f32), turn: f32, line: Stroke) {
    let part = TAU / count as f32;
    for i in 0..count {
        let a = turn + part * i as f32;
        arc(p, c, r, a, a + part * filled, line.width, line.color);
    }
}

fn ticks(p: &Painter, c: Pos2, from: f32, to: f32, count: u32, turn: f32, stroke: Stroke) {
    for i in 0..count {
        let a = turn + TAU * i as f32 / count as f32;
        p.line_segment([on_circle(c, from, a), on_circle(c, to, a)], stroke);
    }
}

/// A disc that is brightest in the middle.
fn disc(p: &Painter, c: Pos2, r: f32, middle: Color32, edge: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(c, middle);
    const SIDES: u32 = 48;
    for i in 0..SIDES {
        mesh.colored_vertex(on_circle(c, r, TAU * i as f32 / SIDES as f32), edge);
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % SIDES);
    }
    p.add(Shape::mesh(mesh));
}

/// The dark blue light behind everything.
pub fn background(p: &Painter, rect: Rect) {
    p.rect_filled(rect, 0.0, theme::BACKGROUND);
    let far = rect.width().max(rect.height()) * 0.62;
    disc(
        &p.with_clip_rect(rect),
        rect.center(),
        far,
        Color32::from_rgb(6, 26, 42),
        theme::BACKGROUND,
    );
}

/// The outline of a panel: one corner is cut off, and the one across a little.
fn cut(r: Rect, corner: f32) -> Vec<Pos2> {
    let small = corner * 0.25;
    vec![
        r.left_top(),
        pos2(r.right() - corner, r.top()),
        pos2(r.right(), r.top() + corner * 0.75),
        r.right_bottom(),
        pos2(r.left() + small, r.bottom()),
        pos2(r.left(), r.bottom() - small),
    ]
}

/// A panel's glass, its lit edge and the short bar under it.
pub fn panel(r: Rect, edge: Color32) -> Shape {
    let corner = (r.width() * 0.13).min(r.height() * 0.3).clamp(8.0, 38.0);
    let line = cut(r, corner);
    let bar = Rect::from_min_size(
        pos2(r.left() + 16.0, r.bottom() + 5.0),
        vec2((r.width() * 0.4).min(150.0), 3.0),
    );
    Shape::Vec(vec![
        Shape::convex_polygon(line.clone(), GLASS, Stroke::NONE),
        Shape::closed_line(line.clone(), Stroke::new(5.0, glow(LINE, 0.09))),
        Shape::closed_line(line, Stroke::new(1.2, edge)),
        Shape::rect_filled(bar, 0.0, faint(LINE, 0.5)),
    ])
}

/// Darkens what lies under a panel, so that its words can be read on a bright picture.
pub(crate) fn shade(p: &Painter, r: Rect) {
    let corner = (r.width() * 0.13).min(r.height() * 0.3).clamp(8.0, 38.0);
    let dark = Color32::from_rgba_unmultiplied(3, 12, 19, 190);
    p.add(Shape::convex_polygon(cut(r, corner), dark, Stroke::NONE));
}

/// The globe. Everything turns by whole turns, so it never jumps.
///
/// `Low` leaves out the fine lines: on a small globe or a slow PC they are not worth their time.
pub fn globe(p: &Painter, c: Pos2, r: f32, scene: &Scene, state: CoreState, quality: Quality) {
    let fine = quality != Quality::Low;
    let (t, colour) = (scene.flow, theme::state_colour(state));
    let calm = matches!(state, CoreState::Ready | CoreState::Listening | CoreState::Speaking);
    let line = if calm { LINE } else { colour };
    let dim = if state == CoreState::Offline { 0.45 } else { 1.0 };
    let l = |k: f32| faint(line, k * dim);
    let ice = |k: f32| faint(ICE, k * dim);

    disc(p, c, r * 1.55, glow(line, 0.17 * dim), Color32::TRANSPARENT);
    disc(p, c, r * 0.84, l(0.42), l(0.10));
    // Its grid: seven lines from pole to pole that turn, and six level ones.
    for i in 0..if fine { 7 } else { 3 } {
        let wide = (t + PI * i as f32 / if fine { 7.0 } else { 3.0 }).cos().abs() * r * 0.84;
        ellipse(p, c, wide, r * 0.84, Stroke::new(1.0, l(0.38)));
    }
    for i in (1..7).step_by(if fine { 1 } else { 2 }) {
        let y = r * (0.24 * i as f32 - 0.84);
        let wide = ((r * 0.84).powi(2) - y * y).max(0.0).sqrt();
        ellipse(p, c + vec2(0.0, y), wide, wide * 0.15, Stroke::new(1.0, l(0.38)));
    }
    // Three soft bands around it.
    for j in 0..if fine { 3 } else { 1 } {
        let j = j as f32;
        let points = (0..90)
            .map(|i| {
                let a = TAU * i as f32 / 90.0;
                let wave = 0.10 * (3.0 * a + t + j).sin() + 0.06 * (5.0 * a - t + 2.0 * j).sin();
                on_circle(c, r * (0.66 - 0.11 * j) * (1.0 + wave), a)
            })
            .collect();
        let width = if j == 0.0 { 1.6 } else { 1.0 };
        p.add(Shape::closed_line(points, Stroke::new(width, ice(0.55 - 0.14 * j))));
    }
    // The rings.
    lit_arc(p, c, r * 0.86, 0.0, TAU, 1.6, l(0.95));
    arc(p, c, r, 0.0, TAU, 1.1, l(0.75));
    ticks(
        p,
        c,
        r * 0.90,
        r * 0.95,
        if fine { 90 } else { 30 },
        t,
        Stroke::new(1.1, l(0.55)),
    );
    dashes(
        p,
        c,
        r * 0.93,
        (24, 0.6),
        -t,
        Stroke::new(r * 0.032, faint(DEEP, 0.55 * dim)),
    );
    lit_arc(p, c, r * 1.05, 2.4, 5.4, r * 0.032, l(0.5));
    dashes(
        p,
        c,
        r * 1.12,
        (3, 0.5),
        2.0 * t,
        Stroke::new(r * 0.055, faint(DEEP, 0.75 * dim)),
    );
    dashes(p, c, r * 1.2, (5, 0.12), -3.0 * t, Stroke::new(r * 0.028, ice(0.9)));
    // A light that runs round it, longer behind than in front.
    let parts = if quality == Quality::High { 40 } else { 20 };
    for i in 0..parts {
        let k = i as f32 / parts as f32;
        let a = 4.0 * t - 1.9 * k;
        let left = (1.0 - k).powf(1.7);
        arc(
            p,
            c,
            r * 0.7,
            a - 1.9 / parts as f32,
            a,
            r * 0.05 * (1.0 - 0.35 * k),
            ice(0.75 * left),
        );
    }
    // The middle beats while JARVIS listens or speaks.
    let beat = if matches!(state, CoreState::Listening | CoreState::Speaking) {
        0.5 + 0.5 * scene.beat.sin()
    } else {
        0.0
    };
    let middle = r * (0.27 + 0.05 * beat);
    disc(p, c, middle * 1.5, glow(ICE, 0.55 * dim), Color32::TRANSPARENT);
    lit_arc(p, c, middle, 0.0, TAU, r * (0.03 + 0.02 * beat), ice(1.0));
    ticks(
        p,
        c,
        r * 0.36,
        r * (0.39 + 0.05 * beat),
        48,
        0.0,
        Stroke::new(1.4, ice(0.5 + 0.4 * beat)),
    );
}

fn ellipse(p: &Painter, c: Pos2, wide: f32, high: f32, stroke: Stroke) {
    let points = (0..56)
        .map(|i| {
            let a = TAU * i as f32 / 56.0;
            c + vec2(a.cos() * wide, a.sin() * high)
        })
        .collect();
    p.add(Shape::closed_line(points, stroke));
}

/// One round instrument.
#[derive(Clone, Debug, PartialEq)]
pub struct Dial {
    pub name: &'static str,
    /// From 0 to 1; `None`: JARVIS does not know it.
    pub part: Option<f32>,
    pub words: String,
    pub worry: bool,
}

fn dial(p: &Painter, c: Pos2, r: f32, d: &Dial, turn: f32) {
    disc(p, c, r, faint(LINE, 0.03), faint(LINE, 0.16));
    arc(p, c, r, 0.0, TAU, 1.5, faint(LINE, 0.8));
    dashes(p, c, r * 1.13, (2, 0.34), turn, Stroke::new(3.0, faint(DEEP, 0.9)));
    ticks(p, c, r * 0.84, r * 0.92, 48, 0.0, Stroke::new(1.0, faint(LINE, 0.6)));
    // The scale is three quarters of the circle, open at the bottom.
    let (from, all) = (FRAC_PI_2 + PI / 4.0, TAU * 0.75);
    arc(p, c, r * 0.72, from, from + all, 2.0, faint(LINE, 0.25));
    if let Some(part) = d.part {
        let colour = if d.worry { theme::RED } else { LINE };
        lit_arc(p, c, r * 0.72, from, from + all * part.clamp(0.0, 1.0), 6.0, colour);
    }
    p.text(
        c,
        Align2::CENTER_CENTER,
        &d.words,
        strong(r * 0.40),
        if d.worry { theme::RED } else { ICE },
    );
    p.text(
        c + vec2(0.0, r * 1.36),
        Align2::CENTER_CENTER,
        d.name,
        title(10.0),
        LINE,
    );
}

/// What the instruments show, from what JARVIS reported.
pub fn dials(p: &Overview) -> Vec<Dial> {
    let known = |part: Option<f32>, words: Option<String>| (part, words.unwrap_or_else(|| "–".into()));
    let m = &p.meters;
    let cpu = known(m.cpu.map(|v| v / 100.0), m.cpu.map(|v| format!("{v:.0}%")));
    let used =
        m.pc.as_ref()
            .filter(|r| r.total_mb > 0.0)
            .map(|r| 1.0 - r.free_mb / r.total_mb);
    let memory = known(used, used.map(|v| format!("{:.0}%", v * 100.0)));
    let tools = m.tools.as_ref().filter(|t| t.total > 0);
    let worked = known(
        tools.map(|t| t.worked as f32 / t.total as f32),
        tools.map(|t| format!("{}/{}", t.worked, t.total)),
    );
    let failing = tools.is_some_and(|t| t.failing > 0);
    let dial = |name, (part, words), worry| Dial {
        name,
        part,
        words,
        worry,
    };
    vec![
        dial("JARVIS CPU", cpu, m.cpu.is_some_and(|v| v >= 80.0)),
        dial("PC MEMORY", memory, used.is_some_and(|v| v >= 0.9)),
        dial("TOOLS PROVEN", worked, failing),
    ]
}

const HOUR: At = 3_600_000;

/// The day as a curved ruler: now is in the middle, and a mark shows when a goal is due.
fn hours(p: &Painter, area: Rect, now: At, zone_minutes: i32, due: &[At]) {
    let zone_ms = i64::from(zone_minutes) * 60_000;
    let bend = area.width() * 1.9;
    let middle = pos2(area.center().x, area.top() + 26.0 - bend);
    // Six hours to each side.
    let at = |t: f32, r: f32| on_circle(middle, r, FRAC_PI_2 - t / 6.0 * 0.21);
    let line = |r: f32, width: f32, colour: Color32| {
        let points = (0..=48).map(|i| at(i as f32 / 4.0 - 6.0, r)).collect();
        p.add(Shape::line(points, Stroke::new(width, colour)));
    };
    line(bend - 7.0, 5.0, faint(DEEP, 0.55));
    line(bend, 1.4, faint(LINE, 0.85));
    line(bend + 21.0, 1.0, faint(LINE, 0.5));
    let local = now.saturating_add_signed(zone_ms);
    let first = local / (HOUR / 4) * (HOUR / 4);
    for i in -24i64..=24 {
        let mark = first as i64 + i * (HOUR / 4) as i64;
        let away = (mark - local as i64) as f32 / HOUR as f32;
        if away.abs() > 6.0 {
            continue;
        }
        let whole = mark.rem_euclid(HOUR as i64) == 0;
        let to = bend + if whole { 9.0 } else { 5.0 };
        p.line_segment([at(away, bend), at(away, to)], Stroke::new(1.1, faint(LINE, 0.8)));
        if whole {
            let hour = mark.rem_euclid(24 * HOUR as i64) / HOUR as i64;
            p.text(
                at(away, bend + 15.0),
                Align2::CENTER_CENTER,
                hour.to_string(),
                title(7.5),
                LINE,
            );
        }
    }
    let pointer = |away: f32, colour: Color32| {
        let tip = at(away, bend - 1.0);
        let shape = vec![tip, tip + vec2(-5.0, -10.0), tip + vec2(5.0, -10.0)];
        p.add(Shape::convex_polygon(shape, colour, Stroke::NONE));
    };
    for d in due {
        let away = (*d as i64 - now as i64) as f32 / HOUR as f32;
        if away.abs() <= 6.0 {
            pointer(away, if away < 1.0 { theme::RED } else { theme::AMBER });
        }
    }
    pointer(0.0, ICE);
}

/// Seconds would only make these numbers restless.
fn short(seconds: u64) -> String {
    match (seconds / 3600, seconds / 60 % 60) {
        (0, 0) => "under a minute".into(),
        (0, m) => format!("{m} min"),
        (h, m) if h < 10 => format!("{h} h {m} min"),
        (h, _) if h < 48 => format!("{h} h"),
        (h, _) => format!("{} days", h / 24),
    }
}

/// One line of a panel.
pub struct Row {
    pub name: String,
    pub value: String,
    pub colour: Color32,
}

pub(crate) fn row(name: &str, value: impl Into<String>) -> Row {
    Row {
        name: name.into(),
        value: value.into(),
        colour: ICE,
    }
}

/// The panels: title and lines, first the left side, then the right.
pub fn panels(p: &Overview, now: At) -> [Vec<(&'static str, Vec<Row>)>; 2] {
    let mut seen: Vec<Row> = Vec::new();
    for f in p.now.iter().flat_map(|n| &n.facts).filter(|f| !f.old).take(4) {
        let long = f.since.map(|at| now.saturating_sub(at) / 1000).filter(|s| *s >= 60);
        let long = long.map(|s| format!(", {}", short(s))).unwrap_or_default();
        seen.push(row(&f.what, format!("{}{long}", f.value)));
    }
    if seen.is_empty() {
        seen.push(row("Seen", "nothing yet"));
    }
    seen.push(row("Running for", short(p.uptime_seconds)));

    let task = match &p.task {
        None => vec![row("Latest task", "none yet")],
        Some(t) => {
            let done = t.steps.iter().filter(|s| s.status == "done").count();
            let colour = parts::Tone::of(&t.status).colour();
            vec![
                row("Asked", &*t.goal),
                Row {
                    name: "State".into(),
                    value: parts::plain(&t.status),
                    colour,
                },
                row("Steps done", format!("{done} of {}", t.steps.len())),
            ]
        }
    };

    let mut goals: Vec<Row> = Vec::new();
    for g in p.now.iter().flat_map(|n| &n.goals).take(4) {
        let left = g.due.map(|d| d as i64 - now as i64);
        let (value, colour) = match left {
            Some(ms) if ms < 0 => ("late".to_owned(), theme::RED),
            Some(ms) => {
                let colour = if ms < HOUR as i64 { theme::RED } else { ICE };
                (short(ms as u64 / 1000), colour)
            }
            None if g.waiting_for.is_some() => ("waits".to_owned(), theme::AMBER),
            None => ("no date".to_owned(), ICE),
        };
        goals.push(Row {
            name: g.title.clone(),
            value,
            colour,
        });
    }
    if goals.is_empty() {
        let none = if p.goals.is_some() {
            "none open"
        } else {
            "still loading"
        };
        goals.push(row("Goals", none));
    }

    let tone = parts::Tone::of(&p.model.status);
    let system = match &p.system {
        Some(s) => Row {
            name: "JARVIS".into(),
            value: parts::plain(&s.status),
            colour: parts::Tone::of(&s.status).colour(),
        },
        None => row("JARVIS", "not checked yet"),
    };
    let mut state = vec![
        system,
        Row {
            name: "AI model".into(),
            value: parts::plain(&p.model.status),
            colour: tone.colour(),
        },
        row(
            "Name",
            if p.model.name.is_empty() {
                "unknown"
            } else {
                &p.model.name
            },
        ),
        row("Permission", format!("level {}", p.permission.level)),
    ];
    if let Some(a) = p.alerts.first() {
        state.push(Row {
            name: "Notice".into(),
            value: a.message.clone(),
            colour: parts::Tone::of(&a.severity).colour(),
        });
    }
    [
        vec![("NOW", seen), ("TASK", task)],
        vec![("GOALS", goals), ("STATE", state)],
    ]
}

const ROW: f32 = 27.0;

pub(crate) fn height(rows: usize) -> f32 {
    44.0 + ROW * rows as f32 + 10.0
}

/// Where line `i` of a panel is.
pub(crate) fn line(r: Rect, i: usize) -> Rect {
    Rect::from_min_size(r.min + vec2(16.0, 40.0 + ROW * i as f32), vec2(r.width() - 32.0, ROW))
}

pub(crate) fn draw_panel(ui: &mut Ui, r: Rect, name: &str, rows: &[Row]) {
    ui.painter().add(panel(r, faint(ICE, 0.85)));
    ui.painter()
        .text(r.min + vec2(16.0, 24.0), Align2::LEFT_CENTER, name, title(12.0), ICE);
    for (i, line) in rows.iter().enumerate() {
        let at = self::line(r, i);
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(at)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        // A name gets what the value leaves, but never less than its share.
        let share = if line.value.len() > 22 { 0.68 } else { 0.8 };
        let value = RichText::new(&line.value).font(strong(16.0)).color(line.colour);
        ui.scope(|ui| {
            ui.set_max_width(at.width() * share);
            ui.add(egui::Label::new(value).truncate()).on_hover_text(&line.value);
        });
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let words = RichText::new(&line.name).font(text(16.0)).color(LINE);
            ui.add(egui::Label::new(words).truncate()).on_hover_text(&line.name);
        });
    }
}

/// Whether the film page has room here.
pub fn fits(size: egui::Vec2) -> bool {
    size.x >= SMALLEST.x && size.y >= SMALLEST.y
}

/// The first page. Returns the place under the globe, for JARVIS's words and buttons.
pub fn overview(ui: &mut Ui, page: Option<&Overview>, scene: &Scene, state: CoreState, quality: Quality) -> Rect {
    let area = ui.available_rect_before_wrap();
    let p = ui.painter().clone();
    let side = (area.width() * 0.262).clamp(232.0, 380.0);
    // Without news from JARVIS there are no instruments, but more words about what to do.
    let (low, words) = if page.is_some() { (104.0, 96.0) } else { (8.0, 236.0) };
    // Between the ruler and the instruments, with room for JARVIS's words below the globe.
    let (top, bottom) = (area.top() + 56.0, area.bottom() - low - words);
    let r = ((area.width() - 2.0 * side - 44.0) / 2.44)
        .min((bottom - top) / 2.44)
        .max(60.0);
    let c = pos2(area.center().x, (top + bottom) / 2.0);
    let now = parts::now();
    globe(&p, c, r, scene, state, quality);
    let under = Rect::from_min_max(
        pos2(area.center().x - r * 1.35, c.y + r * 1.25 + 8.0),
        pos2(area.center().x + r * 1.35, area.bottom() - low),
    );
    let Some(page) = page else { return under };

    let due: Vec<At> = page.now.iter().flat_map(|n| &n.goals).filter_map(|g| g.due).collect();
    if let Some(zone) = page.meters.zone_minutes {
        hours(&p, area, now, zone, &due);
    }
    for (is_right, panels) in panels(page, now).iter().enumerate() {
        let is_right = is_right == 1;
        let left = if is_right {
            area.right() - side - 4.0
        } else {
            area.left() + 4.0
        };
        let total: f32 = panels.iter().map(|(_, rows)| height(rows.len())).sum::<f32>() + 26.0;
        let mut y = (c.y - total / 2.0).max(area.top() + 56.0);
        for (i, (name, rows)) in panels.iter().enumerate() {
            let at = Rect::from_min_size(pos2(left, y), vec2(side, height(rows.len())));
            draw_panel(ui, at, name, rows);
            // The bent line from the panel to the globe.
            let (from, to) = if is_right {
                (at.left() - 6.0, c.x + r * 1.06)
            } else {
                (at.right() + 6.0, c.x - r * 1.06)
            };
            let end = c.y + r * if i == 0 { -0.36 } else { 0.46 };
            let half = (from + to) / 2.0;
            let points = vec![pos2(from, at.center().y), pos2(half, at.center().y), pos2(to, end)];
            p.add(Shape::line(points, Stroke::new(1.2, faint(LINE, 0.6))));
            y += at.height() + 26.0;
        }
    }
    let dials = dials(page);
    let step = (area.width() / (dials.len() as f32 + 1.0)).min(190.0);
    for (i, d) in dials.iter().enumerate() {
        let x = area.center().x + step * (i as f32 - (dials.len() as f32 - 1.0) / 2.0);
        dial(
            &p,
            pos2(x, area.bottom() - 58.0),
            36.0,
            d,
            scene.flow * if i % 2 == 0 { 1.0 } else { -1.0 } + i as f32,
        );
    }
    under
}

/// A thin frame around a control, for the few that stand on the picture.
pub fn frame(p: &Painter, r: Rect) {
    p.rect_stroke(r, 0.0, Stroke::new(1.0, faint(LINE, 0.6)), StrokeKind::Inside);
}
