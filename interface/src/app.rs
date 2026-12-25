//! The windows: main window and small desktop orb, in one program.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, Layout, RichText, Sense, ViewportBuilder, ViewportCommand, ViewportId,
};
use eframe::glow::HasContext as _;

use crate::orb::{self, Design, Quality};
use crate::pc_check::{Check, Graphics, OrbLook, Report, Step, quality_name};
use crate::theme;

const ORB_SIZE: f32 = 96.0;
const FULL_RATE: Duration = Duration::from_millis(33);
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

/// What both windows read.
struct Shared {
    started: Instant,
    quality: AtomicU8,
    moving: AtomicBool,
}

impl Shared {
    fn quality(&self) -> Quality {
        match self.quality.load(Ordering::Relaxed) {
            0 => Quality::Low,
            1 => Quality::Normal,
            _ => Quality::High,
        }
    }
    fn set_quality(&self, q: Quality) {
        self.quality.store(q as u8, Ordering::Relaxed);
    }
    fn orb_time(&self) -> f32 {
        if !self.moving.load(Ordering::Relaxed) {
            return 0.0;
        }
        (self.started.elapsed().as_secs_f64() % f64::from(orb::PERIOD)) as f32
    }
}

pub struct JarvisApp {
    shared: Arc<Shared>,
    show_orb: bool,
    orb_position: Option<egui::Pos2>,
    frames_waited: u32,
    check: Option<Check>,
    report: Report,
    copied: bool,
}

impl JarvisApp {
    pub fn new(ctx: &egui::Context, graphics: Graphics) -> Self {
        theme::apply(ctx);
        Self {
            shared: Arc::new(Shared {
                started: Instant::now(),
                quality: AtomicU8::new(Quality::Normal as u8),
                moving: AtomicBool::new(true),
            }),
            show_orb: true,
            orb_position: None,
            frames_waited: 0,
            check: None,
            report: Report {
                graphics,
                ..Report::default()
            },
            copied: false,
        }
    }

    fn run_check(&mut self) {
        let Some(check) = &mut self.check else { return };
        let processors = std::thread::available_parallelism().map_or(1, usize::from);
        check.picture_drawn(
            self.shared.started.elapsed(),
            cpu_time::ProcessTime::now().as_duration(),
            processors,
        );
        match check.step() {
            Some(Step::Speed(q) | Step::NormalUse(q)) => self.shared.set_quality(q),
            None => {
                self.report.speeds = check.speeds;
                self.report.cpu_percent = check.cpu_percent;
                self.report.memory_mb =
                    memory_stats::memory_stats().map(|m| m.physical_mem as f32 / 1_048_576.0);
                self.shared.set_quality(check.best_quality());
                self.check = None;
            }
        }
    }

    fn header(ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("JARVIS")
                    .size(24.0)
                    .color(theme::CYAN)
                    .strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("Not connected to JARVIS").color(theme::OFFLINE));
                let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
                ui.painter()
                    .circle_stroke(r.center(), 5.0, egui::Stroke::new(2.0, theme::OFFLINE));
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

    fn core(&self, ui: &mut egui::Ui) {
        let space = ui.available_size();
        let side = (space.x.min(space.y - 96.0)).clamp(120.0, 760.0);
        ui.add_space(((space.y - side - 88.0) * 0.5).max(0.0));
        ui.vertical_centered(|ui| {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(side, side), Sense::hover());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Image, true, "Energy core: offline")
            });
            let light = orb::build(
                Design::Fusion,
                self.shared.quality(),
                self.shared.orb_time(),
            );
            ui.painter()
                .add(egui::Shape::mesh(light.to_mesh(rect.center(), side * 0.52)));
            ui.label(RichText::new("Offline").size(22.0).color(theme::OFFLINE));
            ui.label(
                RichText::new("Test picture. It does not show what JARVIS is doing yet.")
                    .color(theme::TEXT_DIM),
            );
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
            self.check = Some(Check::start(self.shared.started.elapsed()));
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
        ui.checkbox(&mut self.show_orb, "Show the small orb");
        let mut moving = self.shared.moving.load(Ordering::Relaxed);
        if ui.checkbox(&mut moving, "Movement").changed() {
            self.shared.moving.store(moving, Ordering::Relaxed);
        }
    }

    /// The small orb. It has its own drawing clock, so it keeps moving when
    /// the main window is minimized.
    fn small_orb(&mut self, ctx: &egui::Context) {
        if !self.show_orb {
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
        ctx.show_viewport_deferred(
            ViewportId::from_hash_of("jarvis-orb"),
            builder,
            move |ui, _| {
                let rect = ui.ctx().content_rect();
                let response = ui.interact(rect, ui.scope_id().with("orb"), Sense::drag());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Image, true, "JARVIS orb: offline")
                });
                if response.drag_started() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
                }
                let radius = rect.width().min(rect.height()) * 0.5 / 0.93;
                let light = orb::build(Design::Companion, Quality::Low, shared.orb_time());
                ui.painter().add(orb::backing_disc(rect.center(), radius));
                ui.painter()
                    .add(egui::Shape::mesh(light.to_mesh(rect.center(), radius)));
                if shared.moving.load(Ordering::Relaxed) {
                    ui.ctx().request_repaint_after(ORB_RATE);
                }
            },
        );
    }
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

        let area = |fill: Color32| egui::Frame::new().fill(fill).inner_margin(16);
        egui::Panel::top("header")
            .frame(area(theme::PANEL))
            .show(ui, Self::header);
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
            None if minimized || !self.shared.moving.load(Ordering::Relaxed) => {}
            None => ctx.request_repaint_after(if focused { FULL_RATE } else { REST_RATE }),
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
            Ok(Box::new(JarvisApp::new(
                &cc.egui_ctx,
                read_graphics(cc.gl.as_ref()),
            )))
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
