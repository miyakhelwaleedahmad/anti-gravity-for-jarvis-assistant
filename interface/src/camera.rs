//! The camera screen: what JARVIS's camera sees, with a mark and a name on
//! each thing. The camera belongs to a program of its own, `jarvis-camera`
//! (camera/). It is on only from "Turn the camera on" until this screen is
//! left, the window is minimized or closed, or ten minutes have gone by.
//! Pictures stay in memory; none is saved, and none leaves this PC.

use std::collections::VecDeque;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, ColorImage, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, TextureHandle,
    TextureOptions, Ui, pos2, vec2,
};
use serde::Deserialize;

use crate::energy::{CoreState, Scene};
use crate::film::{self, ICE, LINE, Row, faint};
use crate::orb::Quality;
use crate::{parts, theme};

/// The messages of `jarvis-camera live` (camera/src/live.rs).
const PICTURE: u8 = 1;
const THINGS: u8 = 2;
const PROBLEM: u8 = 3;
/// More than any camera's picture; a broken length must not fill the memory.
const LARGEST: u32 = 40_000_000;
/// The camera program gets this long to end by itself.
const LET_GO: Duration = Duration::from_secs(3);

/// The camera program's name for the owner, once it has learned their face (camera/src/owner.rs).
const OWNER: &str = "you";

const NOT_UNDERSTOOD: &str =
    "The camera program did not answer as expected. It may be older than this window: replace both programs.";

/// One thing. The box is in parts of the picture, from 0 to 1.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Thing {
    pub name: String,
    pub sure: f32,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Thing {
    fn place(&self) -> Rect {
        Rect::from_min_max(pos2(self.left, self.top), pos2(self.right, self.bottom))
    }

    /// How sure the name is. For the owner that would be how sure it is a
    /// person, which says nothing about whose face it is.
    fn certainty(&self) -> String {
        if self.name == OWNER {
            "your face".into()
        } else {
            percent(self.sure)
        }
    }

    fn is_right(&self) -> bool {
        let inside = |v: f32| (0.0..=1.0).contains(&v);
        [self.sure, self.left, self.top, self.right, self.bottom]
            .into_iter()
            .all(inside)
            && self.left <= self.right
            && self.top <= self.bottom
    }
}

/// What came from the camera program so far.
#[derive(Default)]
pub struct Sight {
    picture: Option<ColorImage>,
    came: VecDeque<Instant>,
    /// `None` until the first look is done.
    things: Option<Vec<Thing>>,
    problem: Option<String>,
    over: bool,
}

impl Sight {
    /// Pictures in the last second or so.
    fn speed(&self) -> Option<f32> {
        let (first, last) = (self.came.front()?, self.came.back()?);
        let time = last.duration_since(*first).as_secs_f32();
        (time > 0.5).then(|| (self.came.len() - 1) as f32 / time)
    }
}

fn hold(m: &Mutex<Sight>) -> MutexGuard<'_, Sight> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn message(input: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0; 5];
    if input.read(&mut head[..1])? == 0 {
        return Ok(None);
    }
    input.read_exact(&mut head[1..])?;
    let length = u32::from_le_bytes([head[1], head[2], head[3], head[4]]);
    if !(PICTURE..=PROBLEM).contains(&head[0]) || length > LARGEST {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; length as usize];
    input.read_exact(&mut body)?;
    Ok(Some((head[0], body)))
}

fn picture(body: &[u8]) -> Option<ColorImage> {
    let [w0, w1, h0, h1, points @ ..] = body else {
        return None;
    };
    let size = [
        u16::from_le_bytes([*w0, *w1]) as usize,
        u16::from_le_bytes([*h0, *h1]) as usize,
    ];
    if size.contains(&0) || points.len() != size[0] * size[1] * 3 {
        return None;
    }
    let points = points
        .chunks_exact(3)
        .map(|p| Color32::from_rgb(p[2], p[1], p[0]))
        .collect();
    Some(ColorImage::new(size, points))
}

/// Reads everything the camera program says, until it ends.
pub fn follow(mut input: impl Read, sight: &Mutex<Sight>, news: impl Fn()) {
    let problem = loop {
        let understood = match message(&mut input) {
            Ok(None) => break None,
            // Cut off in the middle: the program ended.
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break None,
            Err(_) => false,
            Ok(Some((PICTURE, body))) => picture(&body).is_some_and(|p| {
                let mut s = hold(sight);
                s.picture = Some(p);
                s.came.push_back(Instant::now());
                if s.came.len() > 20 {
                    s.came.pop_front();
                }
                true
            }),
            Ok(Some((THINGS, body))) => serde_json::from_slice::<Vec<Thing>>(&body).is_ok_and(|things| {
                let right = things.iter().all(Thing::is_right);
                if right {
                    hold(sight).things = Some(things);
                }
                right
            }),
            Ok(Some((_, body))) => {
                hold(sight).problem = Some(String::from_utf8_lossy(&body).chars().take(300).collect());
                true
            }
        };
        if !understood {
            break Some(NOT_UNDERSTOOD.to_owned());
        }
        news();
    };
    let mut s = hold(sight);
    s.over = true;
    s.problem = problem.or(s.problem.take());
    drop(s);
    news();
}

/// The camera program while it runs. Letting go of it turns the camera off.
struct Running {
    sight: Arc<Mutex<Sight>>,
    program: Option<(Child, ChildStdin)>,
}

impl Running {
    fn start(program: &Path, news: impl Fn() + Send + 'static) -> io::Result<Self> {
        let mut command = Command::new(program);
        command
            .arg("live")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const NO_BLACK_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(NO_BLACK_WINDOW);
        }
        let mut child = command.spawn()?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        let mut running = Self::reading(output, news);
        running.program = Some((child, input));
        Ok(running)
    }

    fn reading(from: impl Read + Send + 'static, news: impl Fn() + Send + 'static) -> Self {
        let sight = Arc::new(Mutex::new(Sight::default()));
        let mine = Arc::clone(&sight);
        std::thread::spawn(move || follow(from, &mine, news));
        Self { sight, program: None }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let Some((mut child, input)) = self.program.take() else {
            return;
        };
        // The program ends when this closes, also when this window crashes.
        drop(input);
        std::thread::spawn(move || {
            let since = Instant::now();
            while since.elapsed() < LET_GO {
                if !matches!(child.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
        });
    }
}

/// The mark on one thing, on its way to where the thing was last seen.
#[derive(Clone, Debug)]
pub struct Mark {
    pub thing: Thing,
    pub place: Rect,
    /// 0 is not there, 1 is fully drawn.
    pub light: f32,
}

/// Moves the marks to the things. New looks come only a few times a second;
/// between them the marks glide instead of jumping.
pub fn glide(marks: &mut Vec<Mark>, things: &[Thing], seconds: f32) {
    let part = 1.0 - (-9.0 * seconds).exp();
    let mut free: Vec<bool> = vec![true; marks.len()];
    let mut new = Vec::new();
    for thing in things {
        let to = thing.place();
        let away = |m: &Mark| m.place.center().distance(to.center());
        let best = (0..free.len())
            .filter(|i| free[*i] && marks[*i].thing.name == thing.name && away(&marks[*i]) < 0.35)
            .min_by(|a, b| away(&marks[*a]).total_cmp(&away(&marks[*b])));
        let Some(i) = best else {
            new.push(Mark {
                thing: thing.clone(),
                place: to,
                light: part,
            });
            continue;
        };
        free[i] = false;
        let m = &mut marks[i];
        m.thing = thing.clone();
        m.place = Rect::from_min_max(m.place.min.lerp(to.min, part), m.place.max.lerp(to.max, part));
        m.light += (1.0 - m.light) * part;
    }
    for (m, free) in marks.iter_mut().zip(&free) {
        if *free {
            m.light *= 1.0 - part;
        }
    }
    marks.retain(|m| m.light > 0.04);
    marks.extend(new);
}

/// Where a thing is, as JARVIS says it.
pub fn side(place: Rect) -> &'static str {
    match place.center().x {
        x if x < 1.0 / 3.0 => "on the left",
        x if x > 2.0 / 3.0 => "on the right",
        _ => "in the middle",
    }
}

/// What the screen needs to know from the rest of the window.
pub struct Around<'a> {
    pub connected: bool,
    /// JARVIS's own switch, `JARVIS_CAMERA` in `.env`.
    pub allowed: bool,
    pub folder: Option<PathBuf>,
    pub movement: bool,
    pub scene: &'a Scene,
    pub state: CoreState,
}

#[derive(Default)]
pub struct Camera {
    running: Option<Running>,
    /// Why it went off, when nobody asked for that.
    words: Option<String>,
    texture: Option<TextureHandle>,
    marks: Vec<Mark>,
    drawn: Option<Instant>,
    chosen: Option<(String, Instant)>,
}

impl Camera {
    pub fn is_on(&self) -> bool {
        self.running.is_some()
    }

    pub fn turn_off(&mut self) {
        // Nothing of the last picture stays behind either.
        *self = Self::default();
    }

    /// Turns it off for a reason that the owner should read.
    pub fn turn_off_because(&mut self, why: &str) {
        if self.is_on() {
            self.turn_off();
            self.words = Some(why.to_owned());
        }
    }

    /// Shows what `from` sends, as if it were the camera program: for tests and examples.
    pub fn show_from(&mut self, from: impl Read + Send + 'static, news: impl Fn() + Send + 'static) {
        self.turn_off();
        self.running = Some(Running::reading(from, news));
    }

    pub fn choose(&mut self, name: &str) {
        self.chosen = Some((name.to_owned(), Instant::now()));
    }

    fn turn_on(&mut self, folder: Option<&Path>, ctx: &egui::Context) {
        self.turn_off();
        let Some(program) = find(folder) else {
            self.words =
                Some("jarvis-camera.exe is not on this PC. It belongs in JARVIS's folder interface\\dist.".into());
            return;
        };
        let ctx = ctx.clone();
        match Running::start(&program, move || ctx.request_repaint()) {
            Ok(running) => self.running = Some(running),
            Err(why) => self.words = Some(format!("The camera program did not start: {why}")),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, around: &Around<'_>) {
        if around.connected && !around.allowed {
            self.turn_off_because("The camera is switched off in JARVIS.");
        }
        let over = self
            .running
            .as_ref()
            .and_then(|r| Some(hold(&r.sight)).filter(|s| s.over).map(|s| s.problem.clone()));
        if let Some(problem) = over {
            self.turn_off();
            self.words = Some(problem.unwrap_or_else(|| "The camera program ended. The camera is off.".into()));
        }
        match &self.running {
            None => self.while_off(ui, around),
            Some(_) => self.while_on(ui, around),
        }
    }

    fn while_off(&mut self, ui: &mut Ui, around: &Around<'_>) {
        ui.label(RichText::new("Camera").font(film::title(18.0)));
        ui.add_space(6.0);
        if let Some(words) = &self.words {
            parts::status(ui, parts::Tone::Warn, words);
            ui.add_space(6.0);
        }
        parts::card(ui, "The camera is off", |ui| {
            ui.label("Turn it on to see what JARVIS sees: the picture, with a name on each thing.");
            parts::dim(
                ui,
                "It goes off when you leave this screen, minimize or close the window, and after ten minutes. \
                 No picture is saved or sent. JARVIS knows 80 everyday things and can be wrong.",
            );
            ui.add_space(4.0);
            let can = around.connected && around.allowed;
            if ui
                .add_enabled(can, egui::Button::new(RichText::new("Turn the camera on").strong()))
                .clicked()
            {
                self.turn_on(around.folder.as_deref(), ui.ctx());
            }
            if !around.connected {
                parts::dim(ui, "This needs JARVIS to be connected.");
            } else if !around.allowed {
                parts::dim(ui, "It is switched off in JARVIS: JARVIS_CAMERA=off in the .env file.");
            }
        });
    }

    fn while_on(&mut self, ui: &mut Ui, around: &Around<'_>) {
        let Some(running) = &self.running else { return };
        let mut s = hold(&running.sight);
        if let Some(new) = s.picture.take() {
            match &mut self.texture {
                Some(t) => t.set(new, TextureOptions::LINEAR),
                None => self.texture = Some(ui.ctx().load_texture("camera", new, TextureOptions::LINEAR)),
            }
        }
        let (speed, things, problem) = (s.speed(), s.things.clone(), s.problem.clone());
        drop(s);

        let now = Instant::now();
        let gap = self
            .drawn
            .replace(now)
            .map_or(0.0, |d| now.duration_since(d).as_secs_f32());
        let gap = if around.movement { gap.min(0.2) } else { 10.0 };
        glide(&mut self.marks, things.as_deref().unwrap_or_default(), gap);
        if around.movement {
            ui.ctx().request_repaint_after(Duration::from_millis(40));
        }

        let area = ui.available_rect_before_wrap();
        let shape = self
            .texture
            .as_ref()
            .map_or(vec2(4.0, 3.0), TextureHandle::resolution_vec2);
        let seen = Rect::from_center_size(area.center(), shape * (area.size() / shape).min_elem());
        let p = ui.painter_at(area);
        p.rect_filled(seen, 0.0, theme::PANEL);
        match &self.texture {
            Some(t) => {
                let all = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                // A little darker, so that the thin lines stand out.
                p.image(t.id(), seen, all, Color32::from_gray(215));
            }
            None => {
                let words = "The camera is starting";
                p.text(seen.center(), Align2::CENTER_CENTER, words, film::text(20.0), LINE);
            }
        }
        film::frame(&p, seen);

        // Three round instruments' worth of space, as in the film: JARVIS itself in the corner.
        let r = (seen.height() * 0.13).clamp(40.0, 92.0);
        let globe = seen.left_bottom() + vec2(r * 1.35, -r * 1.35);
        film::globe(&p, globe, r, around.scene, around.state, Quality::Low);

        let to = |place: Rect| {
            let at = |v: Pos2| seen.min + v.to_vec2() * seen.size();
            Rect::from_min_max(at(place.min), at(place.max))
        };
        let clearest = |name: &str| {
            let of = self.marks.iter().filter(|m| m.thing.name == name);
            of.max_by(|a, b| a.thing.sure.total_cmp(&b.thing.sure))
        };
        let locked = self.chosen.as_ref().and_then(|(n, at)| Some((clearest(n)?, *at)));
        for m in &self.marks {
            match locked {
                Some((chosen, _)) if std::ptr::eq(chosen, m) => {}
                Some(_) => mark(&p, to(m.place), m, 0.35),
                None => mark(&p, to(m.place), m, 1.0),
            }
        }
        if let Some((m, since)) = locked {
            let turn = if around.movement { around.scene.flow } else { 0.0 };
            let closing = if around.movement {
                since.elapsed().as_secs_f32() / 0.45
            } else {
                1.0
            };
            ring(&p, to(m.place), m, turn, closing);
            let rows = facts(m, &self.marks);
            let size = vec2(250.0, film::height(rows.len()));
            // On the side with more room, and never on the ring's middle.
            let left = m.place.center().x > 0.5;
            let x = if left {
                seen.left() + 24.0
            } else {
                seen.right() - 24.0 - size.x
            };
            let card = Rect::from_min_size(pos2(x, seen.center().y - size.y / 2.0), size);
            film::shade(&p, card);
            film::draw_panel(ui, card, &m.thing.name.to_uppercase(), &rows);
        }

        let top = seen.min + vec2(18.0, 24.0);
        p.circle_filled(top, 6.0, theme::RED);
        p.text(
            top + vec2(16.0, 0.0),
            Align2::LEFT_CENTER,
            "CAMERA ON",
            film::title(12.0),
            ICE,
        );
        let off = Rect::from_min_size(seen.min + vec2(12.0, 44.0), vec2(150.0, 36.0));
        if ui.put(off, egui::Button::new("Turn it off")).clicked() {
            return self.turn_off();
        }
        self.list(ui, seen, things.is_some(), speed);
        if let Some(problem) = problem {
            let at = pos2(seen.center().x, seen.bottom() - 26.0);
            p.text(at, Align2::CENTER_CENTER, problem, film::strong(17.0), theme::AMBER);
        }
    }

    /// What is seen. A click puts the ring on that thing, another takes it away.
    fn list(&mut self, ui: &mut Ui, seen: Rect, looked: bool, speed: Option<f32>) {
        let mut names: Vec<(&Thing, usize)> = Vec::new();
        for m in self.marks.iter().filter(|m| m.light > 0.5) {
            match names.iter_mut().find(|(t, _)| t.name == m.thing.name) {
                Some((surest, count)) => {
                    *count += 1;
                    if m.thing.sure > surest.sure {
                        *surest = &m.thing;
                    }
                }
                None => names.push((&m.thing, 1)),
            }
        }
        // By name, so that a line does not move away under the mouse.
        names.sort_by(|a, b| a.0.name.cmp(&b.0.name));
        names.truncate(9);
        let mut rows: Vec<Row> = names
            .iter()
            .map(|(thing, count)| Row {
                name: if *count > 1 {
                    format!("{} ({count})", thing.name)
                } else {
                    thing.name.clone()
                },
                value: thing.certainty(),
                colour: ICE,
            })
            .collect();
        let names: Vec<String> = names.iter().map(|(t, _)| t.name.clone()).collect();
        if rows.is_empty() {
            let words = if looked { "nothing I can name" } else { "looking" };
            rows.push(film::row("Seen", words));
        }
        rows.push(film::row(
            "Pictures a second",
            speed.map_or_else(|| "-".into(), |v| format!("{v:.0}")),
        ));
        let size = vec2(218.0, film::height(rows.len()));
        let at = Rect::from_min_size(pos2(seen.right() - size.x - 14.0, seen.top() + 14.0), size);
        film::shade(ui.painter(), at);
        film::draw_panel(ui, at, "SEEN", &rows);
        for (i, name) in names.iter().enumerate() {
            let line = film::line(at, i);
            let response = ui
                .interact(line, ui.scope_id().with(("seen", name)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let on = self.chosen.as_ref().is_some_and(|(n, _)| n == name);
            response
                .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, format!("Show the {name}")));
            if on || response.hovered() || response.has_focus() {
                ui.painter().rect_filled(line, 0.0, faint(LINE, 0.12));
            }
            if response.clicked() {
                self.chosen = (!on).then(|| (name.clone(), Instant::now()));
            }
        }
    }
}

/// Where the camera program is: beside this one, else in JARVIS's folder.
fn find(folder: Option<&Path>) -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "jarvis-camera.exe"
    } else {
        "jarvis-camera"
    };
    let beside = std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.parent()?.to_path_buf()));
    let dist = folder.map(|f| f.join("interface").join("dist"));
    [beside, dist.clone(), dist.map(|d| d.join("release"))]
        .into_iter()
        .flatten()
        .map(|d| d.join(name))
        .find(|f| f.is_file())
}

fn percent(sure: f32) -> String {
    format!("{:.0}%", sure * 100.0)
}

/// What is known about the thing in the ring. Nothing here is guessed from its name.
fn facts(m: &Mark, all: &[Mark]) -> Vec<Row> {
    let gap = |o: &Mark| {
        let (a, b) = (m.place, o.place);
        let across = (a.left() - b.right()).max(b.left() - a.right());
        let down = (a.top() - b.bottom()).max(b.top() - a.bottom());
        across.max(down).max(0.0)
    };
    let near = all
        .iter()
        .filter(|o| !std::ptr::eq(*o, m) && gap(o) < 0.08)
        .min_by(|a, b| {
            let person = |o: &Mark| o.thing.name == "person";
            person(a).cmp(&person(b)).then(gap(a).total_cmp(&gap(b)))
        });
    let mut rows = vec![
        film::row("Where", side(m.place)),
        film::row("Sure", m.thing.certainty()),
    ];
    if let Some(o) = near {
        rows.push(film::row("Near", o.thing.name.clone()));
    }
    rows
}

/// The corners around a thing, and its tag.
fn mark(p: &Painter, r: Rect, m: &Mark, strength: f32) {
    let light = m.light * strength;
    let long = (r.width().min(r.height()) * 0.22).clamp(8.0, 30.0);
    for (corner, x, y) in [
        (r.left_top(), 1.0, 1.0),
        (r.right_top(), -1.0, 1.0),
        (r.right_bottom(), -1.0, -1.0),
        (r.left_bottom(), 1.0, -1.0),
    ] {
        let points = vec![corner + vec2(long * x, 0.0), corner, corner + vec2(0.0, long * y)];
        p.add(Shape::line(
            points.clone(),
            Stroke::new(6.0, film::glow(LINE, 0.16 * light)),
        ));
        p.add(Shape::line(points, Stroke::new(1.8, faint(ICE, light))));
    }
    tag(p, r.left_top() - vec2(0.0, 16.0), m, light);
}

fn tag(p: &Painter, at: Pos2, m: &Mark, light: f32) {
    let edge = p.clip_rect();
    // Kept on the picture when the thing touches its upper edge.
    let at = pos2(at.x.max(edge.left() + 6.0), at.y.max(edge.top() + 16.0));
    let ink = faint(ICE, light);
    let name = p.layout_no_wrap(m.thing.name.to_uppercase(), film::title(10.0), ink);
    let around = Rect::from_min_size(at - vec2(0.0, 10.0), name.size() + vec2(18.0, 7.0));
    p.rect_filled(around, 2.0, faint(Color32::from_rgb(4, 20, 28), 0.72 * light));
    p.rect_stroke(
        around,
        2.0,
        Stroke::new(1.0, faint(LINE, 0.8 * light)),
        egui::StrokeKind::Inside,
    );
    p.galley(around.min + vec2(9.0, 3.5), name, ink);
    let number = around.right_center() + vec2(7.0, 0.0);
    p.text(
        number,
        Align2::LEFT_CENTER,
        m.thing.certainty(),
        film::strong(14.0),
        faint(LINE, light),
    );
}

/// The big ring closes on the thing that was asked for. `closing` is 0 when it starts and 1 when it is there.
fn ring(p: &Painter, r: Rect, m: &Mark, turn: f32, closing: f32) {
    let t = closing.clamp(0.0, 1.0);
    let t = 1.0 - (1.0 - t).powi(3);
    let most = p.clip_rect().height() * 0.46;
    let radius = (r.size().max_elem() * 0.62).clamp(34.0, most) * (1.9 - 0.9 * t);
    let c = r.center();
    let light = m.light * t;
    p.circle_filled(c, radius, faint(ICE, 0.05 * light));
    film::lit_arc(p, c, radius, 0.0, std::f32::consts::TAU, 2.2, faint(ICE, light));
    film::dashes(
        p,
        c,
        radius * 0.93,
        (72, 0.18),
        0.0,
        Stroke::new(4.0, faint(LINE, 0.7 * light)),
    );
    film::dashes(
        p,
        c,
        radius * 1.04,
        (3, 0.3),
        turn * 0.6,
        Stroke::new(5.0, faint(ICE, light)),
    );
    film::dashes(
        p,
        c,
        radius * 1.13,
        (2, 0.24),
        -turn * 0.4,
        Stroke::new(1.6, faint(LINE, light)),
    );
    let text = format!("{}  {}", m.thing.name.to_uppercase(), m.thing.certainty());
    let words = p.layout_no_wrap(text, film::title(11.0), theme::BACKGROUND);
    let size = words.size() + vec2(18.0, 8.0);
    // On the ring, but never outside the picture.
    let room = p.clip_rect().shrink2(size / 2.0 + vec2(6.0, 10.0));
    let plate = Rect::from_center_size(room.clamp(c + vec2(0.0, radius)), size);
    p.rect_filled(plate, 2.0, faint(ICE, light));
    p.galley(plate.min + vec2(9.0, 4.0), words, theme::BACKGROUND);
}
