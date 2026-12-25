//! The windows: main window and small desktop orb, in one program.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, ViewportBuilder, ViewportCommand, ViewportId};
use eframe::glow::HasContext as _;

use crate::energy::{Core, CoreState};
use crate::link::{self, Follower, Link, Place};
use crate::live::Shown;
use crate::orb::{self, Design, Quality};
use crate::pc_check::{Check, Graphics, ORDER, OrbLook, Report, Step, quality_name};
use crate::settings::{self, Settings};
use crate::smooth::Governor;
use crate::theme;

const ORB_SIZE: f32 = 96.0;
const FULL_RATE: Duration = Duration::from_millis(33);
/// Slow looks do not need more.
const CALM_RATE: Duration = Duration::from_millis(50);
const REST_RATE: Duration = Duration::from_millis(66);
const ORB_RATE: Duration = Duration::from_millis(50);

/// The screens of phases 4 to 6. They open when they have real data to show.
pub const SCREENS: [&str; 15] = [
    "Overview",
    "Conversation",
    "Voice",
    "Tasks",
    "Agents",
    "Tools and skills",
    "Browser",
    "PC control",
    "Memory",
    "Goals and projects",
    "System health",
    "Approvals",
    "Activity",
    "Notifications",
    "Settings",
];

/// The energy core with its own clock. Each window has one.
struct Animated {
    core: Core,
    last: Option<Instant>,
}

impl Animated {
    fn new(state: CoreState) -> Self {
        Self {
            core: Core::new(state),
            last: None,
        }
    }

    /// Moves on to now; returns the time since the last picture.
    fn advance(&mut self, state: CoreState, movement: bool) -> Duration {
        let now = Instant::now();
        let gap = self.last.map_or(Duration::ZERO, |last| now - last);
        self.last = Some(now);
        self.core.set(state);
        self.core.advance(gap.as_secs_f32(), movement);
        gap
    }
}

/// What the small orb reads. It draws on its own, also while the main window is minimized.
struct Shared {
    shown: Mutex<Shown>,
    moving: AtomicBool,
    small: Mutex<Animated>,
}

pub struct JarvisApp {
    shared: Arc<Shared>,
    started: Instant,
    core: Animated,
    quality: Quality,
    settings: Settings,
    settings_file: Option<PathBuf>,
    follower: Option<Follower>,
    link: Link,
    shown: Shown,
    folder_text: String,
    folder_refused: bool,
    governor: Governor,
    /// A look chosen by hand, clearly marked as a demo; `None` shows the real state.
    demo: Option<CoreState>,
    play_since: Option<Instant>,
    orb_position: Option<egui::Pos2>,
    frames_waited: u32,
    check: Option<Check>,
    report: Report,
    copied: bool,
}

/// How long "Play all" shows each look.
const PLAY_STEP: f32 = 3.5;

impl JarvisApp {
    /// `settings_file`: where choices are kept; `None` keeps nothing.
    pub fn new(ctx: &egui::Context, graphics: Graphics, settings_file: Option<PathBuf>) -> Self {
        theme::apply(ctx);
        let settings = settings_file.as_deref().map(Settings::load).unwrap_or_default();
        let offline = Shown {
            state: CoreState::Offline,
            detail: None,
            short: false,
        };
        Self {
            shared: Arc::new(Shared {
                shown: Mutex::new(offline.clone()),
                moving: AtomicBool::new(settings.movement),
                small: Mutex::new(Animated::new(CoreState::Offline)),
            }),
            started: Instant::now(),
            core: Animated::new(CoreState::Offline),
            quality: settings.quality.unwrap_or(Quality::Normal),
            governor: Governor::default(),
            follower: None,
            link: Link::Starting,
            shown: offline,
            folder_text: String::new(),
            folder_refused: false,
            demo: None,
            play_since: None,
            orb_position: None,
            frames_waited: 0,
            check: None,
            report: Report {
                graphics,
                ..Report::default()
            },
            copied: false,
            settings,
            settings_file,
        }
    }

    /// Starts following JARVIS.
    pub fn follow(&mut self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        self.follower = Some(Follower::start(self.place(), move || ctx.request_repaint()));
    }

    fn place(&self) -> Place {
        let named = self
            .settings
            .jarvis_folder
            .clone()
            .filter(|f| link::is_jarvis_folder(f));
        Place {
            folder: named.or_else(|| link::find_folder(link::usual_places())),
            port: self.settings.port,
        }
    }

    fn keep_settings(&self) {
        if let Some(file) = &self.settings_file
            && let Err(err) = self.settings.save(file)
        {
            eprintln!("The settings could not be saved: {err}");
        }
    }

    /// What JARVIS is doing, or that it cannot be reached. Never a guess.
    fn read_news(&mut self) {
        let Some(follower) = &self.follower else { return };
        let news = follower.news();
        self.shown = match &news.live {
            Some((live, at)) if news.link == Link::Connected => live.shown(at.elapsed()),
            _ => Shown {
                state: CoreState::Offline,
                detail: news.link.help(),
                short: false,
            },
        };
        self.link = news.link;
    }

    fn movement(&self) -> bool {
        self.shared.moving.load(Ordering::Relaxed)
    }

    /// Passes the state on to the small orb, which may be standing still.
    fn show_state(&self, ctx: &egui::Context, shown: &Shown) {
        let mut shared = locked(&self.shared.shown);
        if *shared != *shown {
            shared.clone_from(shown);
            ctx.request_repaint_of(orb_window());
        }
    }

    fn move_on(&mut self, ctx: &egui::Context, focused: bool) {
        self.read_news();
        if let Some(since) = self.play_since {
            let step = (since.elapsed().as_secs_f32() / PLAY_STEP) as usize;
            self.demo = CoreState::ALL.get(step).copied();
            if self.demo.is_none() {
                self.play_since = None;
            }
        }
        // The small orb is all that is seen while this window is away: it never plays the demo.
        self.show_state(ctx, &self.shown);
        let testing = self.check.is_some();
        // The speed test measures a busy look, not a calm one.
        let state = if testing {
            CoreState::Working
        } else {
            self.demo.unwrap_or(self.shown.state)
        };
        let gap = self.core.advance(state, testing || self.movement());
        if testing || !focused || self.settings.quality.is_some() {
            self.governor.reset();
        } else if let Some(lower) = self.governor.picture(gap, self.rate(focused), self.quality) {
            self.quality = lower;
        }
    }

    fn rate(&self, focused: bool) -> Duration {
        if !focused {
            REST_RATE
        } else if self.core.core.is_calm() {
            CALM_RATE
        } else {
            FULL_RATE
        }
    }

    fn run_check(&mut self) {
        let Some(check) = &mut self.check else { return };
        let processors = std::thread::available_parallelism().map_or(1, usize::from);
        check.picture_drawn(
            self.started.elapsed(),
            cpu_time::ProcessTime::now().as_duration(),
            processors,
        );
        match check.step() {
            Some(Step::Speed(q) | Step::NormalUse(q)) => self.quality = q,
            None => {
                self.report.speeds = check.speeds;
                self.report.cpu_percent = check.cpu_percent;
                self.report.memory_mb = memory_stats::memory_stats().map(|m| m.physical_mem as f32 / 1_048_576.0);
                self.quality = self.settings.quality.unwrap_or_else(|| check.best_quality());
                self.check = None;
            }
        }
    }

    fn header(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("JARVIS").size(24.0).color(theme::CYAN).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let connected = self.link == Link::Connected;
                let colour = if connected { theme::GREEN } else { theme::OFFLINE };
                ui.label(RichText::new(self.link.words()).color(colour));
                let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
                // Filled when connected, only a ring when not.
                if connected {
                    ui.painter().circle_filled(r.center(), 5.0, colour);
                } else {
                    ui.painter()
                        .circle_stroke(r.center(), 5.0, egui::Stroke::new(2.0, colour));
                }
            });
        });
    }

    fn screens(ui: &mut egui::Ui) {
        ui.label(RichText::new("Screens").color(theme::TEXT_DIM));
        for name in SCREENS {
            ui.horizontal(|ui| {
                ui.label(name);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new("Planned").small().color(theme::TEXT_DIM));
                });
            });
        }
    }

    fn core(&mut self, ui: &mut egui::Ui) {
        const WORDS_HEIGHT: f32 = 150.0;
        let space = ui.available_size();
        let side = space.x.min(space.y - WORDS_HEIGHT).clamp(120.0, 760.0);
        ui.add_space(((space.y - side - WORDS_HEIGHT) * 0.5).max(0.0));
        let state = self.core.core.state();
        let demo = self.demo.is_some() || self.check.is_some();
        ui.vertical_centered(|ui| {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(side, side), Sense::hover());
            let kind = if demo { "Energy core demo" } else { "Energy core" };
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Image, true, format!("{kind}: {}", state.words()))
            });
            let light = orb::build(Design::Fusion, self.quality, self.core.core.scene());
            ui.painter()
                .add(egui::Shape::mesh(light.to_mesh(rect.center(), side * 0.52)));
            ui.label(
                RichText::new(state.words())
                    .size(22.0)
                    .color(theme::state_colour(state)),
            );
            if demo {
                ui.label(RichText::new("Demo. This is not what JARVIS is doing.").color(theme::TEXT_DIM));
            } else if let Some(detail) = &self.shown.detail {
                ui.label(RichText::new(detail).color(theme::TEXT_DIM));
            }
            if !demo && self.link == Link::NoFolder {
                self.ask_folder(ui);
            }
        });
    }

    fn ask_folder(&mut self, ui: &mut egui::Ui) {
        let field = egui::TextEdit::singleline(&mut self.folder_text)
            .hint_text("JARVIS folder")
            .desired_width(340.0);
        let entered = ui.add(field).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button("Use this folder").clicked() || entered {
            // Windows' "Copy as path" puts quotes around it.
            let folder = PathBuf::from(self.folder_text.trim().trim_matches('"'));
            self.folder_refused = !link::is_jarvis_folder(&folder);
            if !self.folder_refused {
                self.settings.jarvis_folder = Some(folder);
                self.keep_settings();
                if let Some(follower) = &self.follower {
                    follower.set_place(self.place());
                }
            }
        }
        if self.folder_refused {
            ui.label(
                RichText::new("JARVIS is not in that folder. Its folder has the file jarvis.ts.").color(theme::AMBER),
            );
        }
    }

    fn demo_card(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("Orb looks (demo)").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                ui.spacing_mut().button_padding = egui::vec2(9.0, 4.0);
                for state in CoreState::ALL {
                    if ui
                        .selectable_label(self.demo == Some(state), RichText::new(state.words()).small())
                        .clicked()
                    {
                        self.demo = Some(state);
                        self.play_since = None;
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Play all").clicked() {
                    self.play_since = Some(Instant::now());
                }
                if ui
                    .add_enabled(self.demo.is_some(), egui::Button::new("Back to the real state"))
                    .clicked()
                {
                    self.demo = None;
                    self.play_since = None;
                }
            });
        });
    }

    fn check_card(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("PC check").size(20.0));
        ui.label(RichText::new("1. Speed").strong());
        if let Some(step) = self.check.as_ref().and_then(Check::step) {
            let now = match step {
                Step::Speed(q) => format!("Testing {} quality", quality_name(q).to_lowercase()),
                Step::NormalUse(_) => "Measuring normal use".to_owned(),
            };
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(now);
            });
            ui.label(
                RichText::new("Takes about 20 seconds. Please leave the mouse still.")
                    .small()
                    .color(theme::TEXT_DIM),
            );
        } else if ui.button("Start speed test").clicked() {
            self.copied = false;
            self.check = Some(Check::start(self.started.elapsed()));
        }

        ui.add_space(6.0);
        ui.label(RichText::new("2. Small orb").strong());
        ui.label("Look at the bottom right of your screen. You can drag the small orb. What is around it?");
        for (look, words) in [
            (OrbLook::Clear, "My desktop, no box"),
            (OrbLook::Box, "A black or white box"),
            (OrbLook::NotSeen, "I see no small orb"),
        ] {
            if ui.radio(self.report.orb == Some(look), words).clicked() {
                self.report.orb = Some(look);
                self.copied = false;
            }
        }

        ui.add_space(6.0);
        ui.label(RichText::new("3. Send the result").strong());
        egui::Frame::new()
            .fill(theme::BACKGROUND)
            .corner_radius(8)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.label(RichText::new(self.report.text()).small());
            });
        if ui
            .add_enabled(self.check.is_none(), egui::Button::new("Copy result"))
            .clicked()
        {
            ui.ctx().copy_text(self.report.text());
            self.copied = true;
        }
        if self.copied {
            ui.label("Copied. Paste it in your chat with Claude.");
        }

        ui.add_space(6.0);
        ui.separator();
        self.choices(ui);
        ui.separator();
        self.demo_card(ui);
    }

    fn choices(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.clone();
        ui.checkbox(&mut self.settings.small_orb, "Show the small orb");
        ui.checkbox(&mut self.settings.movement, "Movement");
        ui.label(RichText::new("Quality").strong());
        let automatic = format!("Automatic (now {})", quality_name(self.quality).to_lowercase());
        ui.radio_value(&mut self.settings.quality, None, automatic);
        for q in ORDER {
            ui.radio_value(&mut self.settings.quality, Some(q), quality_name(q));
        }
        if self.settings == before {
            return;
        }
        if self.settings.quality != before.quality && self.check.is_none() {
            self.quality = self.settings.quality.unwrap_or(Quality::Normal);
        }
        self.shared.moving.store(self.settings.movement, Ordering::Relaxed);
        ui.ctx().request_repaint_of(orb_window());
        self.keep_settings();
    }

    /// The small orb. It has its own drawing clock, so it keeps moving when
    /// the main window is minimized.
    fn small_orb(&mut self, ctx: &egui::Context) {
        if !self.settings.small_orb {
            return;
        }
        // The screen size can be missing in the first pictures.
        if self.orb_position.is_none() {
            let screen = ctx.input(|i| i.viewport().monitor_size);
            self.frames_waited += 1;
            match screen {
                Some(size) if size.x > ORB_SIZE => self.orb_position = Some(first_position(size)),
                _ if self.frames_waited < 20 => return,
                _ => self.orb_position = Some(egui::pos2(40.0, 40.0)),
            }
        }
        let shared = Arc::clone(&self.shared);
        let builder = ViewportBuilder::default()
            .with_title("JARVIS orb")
            .with_inner_size([ORB_SIZE, ORB_SIZE])
            .with_position(self.orb_position.unwrap_or_default())
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_has_shadow(false)
            .with_taskbar(false)
            .with_always_on_top();
        ctx.show_viewport_deferred(orb_window(), builder, move |ui, _| {
            let rect = ui.ctx().content_rect();
            let response = ui.interact(rect, ui.scope_id().with("orb"), Sense::drag());
            let state = locked(&shared.shown).state;
            let movement = shared.moving.load(Ordering::Relaxed);
            let mut small = locked(&shared.small);
            small.advance(state, movement);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Image, true, format!("JARVIS orb: {}", state.words()))
            });
            if response.drag_started() {
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }
            let radius = rect.width().min(rect.height()) * 0.5 / 0.93;
            let light = orb::build(Design::Companion, Quality::Low, small.core.scene());
            ui.painter().add(orb::backing_disc(rect.center(), radius));
            ui.painter()
                .add(egui::Shape::mesh(light.to_mesh(rect.center(), radius)));
            if small.core.is_moving(movement) {
                ui.ctx().request_repaint_after(ORB_RATE);
            }
        });
    }
}

fn orb_window() -> ViewportId {
    ViewportId::from_hash_of("jarvis-orb")
}

/// A crash in one window's drawing must not take the other one down with it.
fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Bottom right, clear of the taskbar.
fn first_position(screen: egui::Vec2) -> egui::Pos2 {
    egui::pos2(
        (screen.x - ORB_SIZE - 28.0).max(0.0),
        (screen.y - ORB_SIZE - 72.0).max(0.0),
    )
}

impl eframe::App for JarvisApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // The small window must start empty; the main window paints its own background.
        [0.0; 4]
    }
}

impl JarvisApp {
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (screen, scale, minimized, focused) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.monitor_size,
                i.pixels_per_point(),
                v.minimized.unwrap_or(false),
                v.focused.unwrap_or(true),
            )
        });
        self.report.scale = scale;
        self.report.screen = screen.map(|s| (s.x * scale, s.y * scale));
        self.run_check();
        self.move_on(&ctx, focused);

        let area = |fill: Color32| egui::Frame::new().fill(fill).inner_margin(16);
        egui::Panel::top("header")
            .frame(area(theme::PANEL))
            .show(ui, |ui| self.header(ui));
        egui::Panel::left("screens")
            .frame(area(theme::BACKGROUND))
            .resizable(false)
            .exact_size(220.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, Self::screens);
            });
        egui::Panel::right("check")
            .frame(area(theme::BACKGROUND))
            .resizable(false)
            .exact_size(360.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    theme::card().show(ui, |ui| self.check_card(ui));
                });
            });
        egui::CentralPanel::default()
            .frame(area(theme::BACKGROUND))
            .show(ui, |ui| self.core(ui));
        self.small_orb(&ctx);

        match self.check.as_ref().and_then(Check::step) {
            Some(Step::Speed(_)) => ctx.request_repaint(),
            Some(Step::NormalUse(_)) => ctx.request_repaint_after(FULL_RATE),
            None if minimized => {}
            // A short look ends by itself, also when nothing moves.
            None if self.core.core.is_moving(self.movement()) => ctx.request_repaint_after(self.rate(focused)),
            None if self.play_since.is_some() || self.shown.short => ctx.request_repaint_after(REST_RATE),
            None => {}
        }
    }
}

fn read_graphics(gl: Option<&Arc<eframe::glow::Context>>) -> Graphics {
    let Some(gl) = gl else {
        return Graphics::default();
    };
    let text = |name| gl_text(gl, name);
    Graphics {
        card: text(eframe::glow::RENDERER),
        maker: text(eframe::glow::VENDOR),
        opengl: text(eframe::glow::VERSION),
    }
}

/// The only `unsafe` in the program: asking the graphics driver for its name.
#[allow(unsafe_code)]
fn gl_text(gl: &eframe::glow::Context, name: u32) -> String {
    // SAFETY: called while the program starts, on the thread that owns the
    // current OpenGL context, with one of the three fixed names above.
    unsafe { gl.get_parameter_string(name) }
}

pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("JARVIS")
            .with_inner_size([1240.0, 780.0])
            .with_min_inner_size([900.0, 560.0])
            // OpenGL is set up once for all windows, so the main window has to
            // ask for transparency for the small one to have it.
            .with_transparent(true),
        glow_options: eframe::egui_glow::GlowConfiguration {
            // Two windows would wait for the screen one after the other; each has its own clock instead.
            vsync: false,
            ..Default::default()
        },
        centered: true,
        ..Default::default()
    };
    let result = eframe::run_native(
        "jarvis-interface",
        options,
        Box::new(|cc| {
            let mut app = JarvisApp::new(&cc.egui_ctx, read_graphics(cc.gl.as_ref()), settings::default_file());
            app.follow(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    );
    if let Err(err) = &result {
        explain_failure(&err.to_string());
    }
    result
}

/// There is no console window, so a failed start is explained in Notepad.
fn explain_failure(reason: &str) {
    let text = format!(
        "The JARVIS window could not open on this PC.\r\n\r\nReason: {reason}\r\n\r\n\
         JARVIS itself is not affected: the CMD window works as before.\r\nPlease send this text to Claude.\r\n"
    );
    eprintln!("{text}");
    let file = std::env::temp_dir().join("jarvis-interface-problem.txt");
    if std::fs::write(&file, text).is_ok() && cfg!(windows) {
        let _ = std::process::Command::new("notepad.exe").arg(&file).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_orb_starts_inside_the_screen() {
        for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (100.0, 100.0)] {
            let p = first_position(egui::vec2(w, h));
            assert!(p.x >= 0.0 && p.y >= 0.0);
            assert!(w < 200.0 || (p.x + ORB_SIZE < w && p.y + ORB_SIZE < h - 40.0));
        }
    }
}
