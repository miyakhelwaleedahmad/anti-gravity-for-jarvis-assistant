//! The windows: main window and small desktop orb, in one program.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, ViewportBuilder, ViewportCommand, ViewportId};
use eframe::glow::HasContext as _;

use crate::camera::{Around, Camera};
use crate::companion::{self, Animated, Companion, Did, Given};
use crate::desk::{Desk, Sent, Urgent};
use crate::energy::CoreState;
use crate::film;
use crate::link::{self, Follower, Link, Place};
use crate::live::{Approval, Shown};
use crate::orb::Quality;
use crate::parts;
use crate::pc_check::{Check, Graphics, ORDER, OrbLook, Report, Step, quality_name};
use crate::screens;
use crate::settings::{self, Settings};
use crate::single::{self, Claim};
use crate::smooth::Governor;
use crate::theme;
use crate::views::{Page, Screen};

const FULL_RATE: Duration = Duration::from_millis(33);
/// Slow looks do not need more.
const CALM_RATE: Duration = Duration::from_millis(50);
const REST_RATE: Duration = Duration::from_millis(66);

pub struct JarvisApp {
    companion: Arc<Companion>,
    panel_place: Option<egui::Pos2>,
    /// The panel was asked for and has not been drawn yet.
    panel_waits: bool,
    started: Instant,
    core: Animated,
    quality: Quality,
    settings: Settings,
    settings_file: Option<PathBuf>,
    follower: Option<Follower>,
    desk: Option<Desk>,
    screen: Screen,
    camera: Camera,
    camera_allowed: bool,
    filter: String,
    draft: String,
    approval: Option<Approval>,
    link: Link,
    shown: Shown,
    folder_text: String,
    folder_refused: bool,
    governor: Governor,
    /// A look chosen by hand, clearly marked as a demo; `None` shows the real state.
    demo: Option<CoreState>,
    play_since: Option<Instant>,
    orb_position: Option<egui::Pos2>,
    /// Set when the program was started again while this window was open.
    asked_to_show: Arc<AtomicBool>,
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
            companion: Arc::new(Companion::new()),
            panel_place: None,
            panel_waits: false,
            started: Instant::now(),
            core: Animated::new(CoreState::Offline),
            quality: settings.quality.unwrap_or(Quality::Normal),
            governor: Governor::default(),
            follower: None,
            desk: None,
            screen: Screen::Overview,
            camera: Camera::default(),
            camera_allowed: false,
            filter: String::new(),
            draft: String::new(),
            approval: None,
            link: Link::Starting,
            shown: offline,
            folder_text: String::new(),
            folder_refused: false,
            demo: None,
            play_since: None,
            orb_position: None,
            asked_to_show: Arc::new(AtomicBool::new(false)),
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
        let (news, pages) = (ctx.clone(), ctx.clone());
        let follower = Follower::start(self.place(), move || news.request_repaint());
        self.desk = Some(Desk::start(follower.clone(), move || pages.request_repaint()));
        self.follower = Some(follower);
    }

    fn place(&self) -> Place {
        let named = self
            .settings
            .jarvis_folder
            .clone()
            .filter(|f| link::is_jarvis_folder(f));
        Place {
            folder: named.or_else(|| link::find_folder(link::usual_places())),
            port: link::port(
                std::env::var("JARVIS_CONTROL_CENTER_PORT").ok().as_deref(),
                self.settings.port,
            ),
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
        self.camera_allowed = news.live.as_ref().is_some_and(|(live, _)| live.camera);
        self.approval = news.live.and_then(|(live, _)| live.approval);
        self.link = news.link;
    }

    fn movement(&self) -> bool {
        self.settings.movement
    }

    /// Hands the state to the small orb and its panel. They never play the
    /// demo: while the main window is away they are all that is seen.
    fn inform_companion(&self, ctx: &egui::Context) {
        let messages = match self.desk.as_ref().and_then(|d| d.page(Screen::Conversation)).as_deref() {
            Some(Page::Conversation(c)) if self.panel_place.is_some() => {
                c.messages.iter().rev().take(8).rev().cloned().collect()
            }
            _ => Vec::new(),
        };
        self.companion.give(
            ctx,
            Given {
                shown: self.shown.clone(),
                movement: self.movement(),
                connected: self.link == Link::Connected,
                approval: self.approval.is_some(),
                messages,
                sent: self.desk.as_ref().and_then(|d| d.sent()),
                done: self.desk.as_ref().and_then(|d| d.done()),
            },
        );
    }

    /// Does what was clicked on the small orb and its panel.
    fn obey_companion(&mut self, ctx: &egui::Context) {
        let screen = ctx.input(|i| i.viewport().monitor_size);
        for did in self.companion.take() {
            match did {
                Did::TogglePanel if self.panel_place.is_none() => {
                    let orb = self.companion.orb_place().or(self.orb_position).unwrap_or_default();
                    self.panel_place = Some(companion::panel_place(orb, screen.unwrap_or(egui::vec2(1280.0, 720.0))));
                    self.panel_waits = true;
                }
                Did::TogglePanel | Did::ClosePanel => self.panel_place = None,
                Did::OpenWindow => self.bring_back(ctx),
                Did::SeeRequest => {
                    self.open(Screen::Approvals);
                    self.bring_back(ctx);
                }
                Did::HideOrb => {
                    self.settings.small_orb = false;
                    self.panel_place = None;
                    self.keep_settings();
                    // Without the orb, the window is the only way back.
                    self.bring_back(ctx);
                }
                Did::Moved(at) => {
                    self.settings.orb_place = Some([at.x, at.y]);
                    self.orb_position = Some(at); // so that hiding and showing it keeps the place
                    self.keep_settings();
                }
                Did::Say(text) => {
                    if let Some(desk) = &self.desk {
                        desk.say(text);
                    }
                }
                Did::Stop => {
                    if let Some(desk) = &self.desk {
                        desk.urgent(Urgent::Stop);
                    }
                }
            }
        }
    }

    fn bring_back(&mut self, ctx: &egui::Context) {
        self.panel_place = None;
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
    }

    fn move_on(&mut self, focused: bool) {
        if let Some(since) = self.play_since {
            let step = (since.elapsed().as_secs_f32() / PLAY_STEP) as usize;
            self.demo = CoreState::ALL.get(step).copied();
            if self.demo.is_none() {
                self.play_since = None;
            }
        }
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
            ui.label(
                RichText::new("JARVIS")
                    .font(film::title(20.0))
                    .color(theme::CYAN)
                    .strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let connected = self.link == Link::Connected;
                let colour = if connected { theme::GREEN } else { theme::OFFLINE };
                if ui
                    .add_enabled(connected, egui::Button::new(RichText::new("Stop").strong()))
                    .clicked()
                    && let Some(desk) = &self.desk
                {
                    desk.urgent(Urgent::Stop);
                }
                ui.add_space(8.0);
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

    fn menu(&mut self, ui: &mut egui::Ui) {
        ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for screen in Screen::ALL {
                // The number says it as well as the colour does.
                let waiting = screen == Screen::Approvals && self.approval.is_some();
                let title = if waiting {
                    format!("{} (1 waiting)", screen.title())
                } else {
                    screen.title().to_owned()
                };
                let title = if waiting {
                    RichText::new(title).color(theme::AMBER)
                } else {
                    RichText::new(title)
                };
                if ui.selectable_label(self.screen == screen, title).clicked() {
                    self.open(screen);
                }
            }
        });
    }

    pub fn open(&mut self, screen: Screen) {
        // The camera is on only where it is seen to be on.
        if screen != Screen::Camera {
            self.camera.turn_off();
        }
        self.screen = screen;
        self.filter.clear();
        if let Some(desk) = &self.desk {
            desk.clear_done();
        }
    }

    fn camera_screen(&mut self, ui: &mut egui::Ui) {
        let around = Around {
            connected: self.link == Link::Connected,
            allowed: self.camera_allowed,
            folder: self.place().folder,
            movement: self.movement(),
            scene: self.core.core.scene(),
            state: self.core.core.state(),
        };
        self.camera.show(ui, &around);
    }

    /// The open screen's contents, or why there are none.
    fn page(&mut self, ui: &mut egui::Ui) {
        if self.screen == Screen::Camera {
            return self.camera_screen(ui);
        }
        ui.label(RichText::new(self.screen.title()).font(film::title(18.0)));
        match self.desk.as_ref().and_then(Desk::done) {
            Some(Sent::Sending) => parts::status(ui, parts::Tone::Busy, "Sending"),
            Some(Sent::Accepted(Some(words))) => parts::status(ui, parts::Tone::Good, &words),
            Some(Sent::Refused(why)) => parts::status(ui, parts::Tone::Warn, &why),
            _ => {}
        }
        ui.add_space(6.0);
        let page = self.desk.as_ref().and_then(|d| d.page(self.screen));
        let chat = self.screen == Screen::Conversation;
        if chat {
            egui::Panel::bottom("say")
                .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 8)))
                .show(ui, |ui| {
                    self.say_box(ui);
                });
        }
        egui::ScrollArea::vertical()
            .id_salt(self.screen)
            .stick_to_bottom(chat)
            .auto_shrink(false)
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        right: 12,
                        ..Default::default()
                    })
                    .show(ui, |ui| {
                        if self.screen == Screen::Settings {
                            self.settings_page(ui);
                        } else if let Some(page) = page {
                            let act = screens::show(ui, &page, &mut self.filter, self.approval.as_ref());
                            if let (Some(act), Some(desk)) = (act, &self.desk) {
                                desk.act(act);
                            }
                        } else if self.link == Link::Connected {
                            parts::nothing(ui, "Loading.");
                        } else {
                            not_connected(ui);
                        }
                    });
            });
    }

    fn say_box(&mut self, ui: &mut egui::Ui) {
        let sent = self.desk.as_ref().and_then(|d| d.sent());
        let text = companion::say_box(ui, self.link == Link::Connected, sent.as_ref(), &mut self.draft);
        if let (Some(text), Some(desk)) = (text, &self.desk) {
            desk.say(text);
        }
    }

    fn speed_test(&mut self, ui: &mut egui::Ui, step: Step) {
        let words = match step {
            Step::Speed(q) => format!("Testing {} quality", quality_name(q).to_lowercase()),
            Step::NormalUse(_) => "Measuring normal use".to_owned(),
        };
        let side = ui
            .available_width()
            .min(ui.available_height() - 150.0)
            .clamp(160.0, 760.0);
        ui.vertical_centered(|ui| {
            self.core(ui, side);
            ui.label(format!(
                "Speed test: {words}. It takes about 20 seconds. Please leave the mouse still."
            ));
        });
    }

    /// The orb with its words, beside every screen.
    fn companion(&mut self, ui: &mut egui::Ui) {
        let side = ui.available_width().min(ui.available_height() * 0.6);
        ui.vertical_centered(|ui| self.core(ui, side));
    }

    fn overview(&mut self, ui: &mut egui::Ui) {
        let space = ui.available_size();
        if film::fits(space) {
            return self.film_overview(ui);
        }
        let orb = (space.x * 0.5).min(620.0);
        egui::Panel::left("core")
            .frame(egui::Frame::new())
            .resizable(false)
            .exact_size(orb)
            .show_separator_line(false)
            .show(ui, |ui| {
                let side = (orb - 12.0).min(space.y - 170.0).max(160.0);
                ui.add_space(((space.y - side - 170.0) * 0.5).max(0.0));
                ui.vertical_centered(|ui| self.core(ui, side));
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ui, |ui| self.page(ui));
    }

    /// The first page in the look of the film; a small window keeps the plain one.
    fn film_overview(&mut self, ui: &mut egui::Ui) {
        film::background(ui.painter(), ui.clip_rect());
        let page = self.desk.as_ref().and_then(|d| d.page(Screen::Overview));
        let state = self.core.core.state();
        let known = match page.as_deref() {
            Some(Page::Overview(p)) if self.link == Link::Connected => Some(p),
            _ => None,
        };
        let under = film::overview(ui, known.map(|p| &**p), self.core.core.scene(), state, self.quality);
        ui.scope_builder(egui::UiBuilder::new().max_rect(under), |ui| {
            ui.vertical_centered(|ui| {
                self.core_words(ui, state);
                match page.as_deref() {
                    _ if self.link != Link::Connected => not_connected(ui),
                    Some(Page::Unreadable(why)) => drop(ui.label(RichText::new(why).color(theme::AMBER))),
                    None => parts::nothing(ui, "Loading."),
                    _ => {}
                }
            });
        });
    }

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        parts::card(ui, "Window", |ui| self.choices(ui));
        parts::card(ui, "JARVIS folder", |ui| {
            match self.place().folder {
                Some(f) => ui.label(f.display().to_string()),
                None => ui.label("Not found."),
            };
            self.ask_folder(ui);
        });
        parts::card(ui, "Shut down JARVIS", |ui| {
            parts::dim(
                ui,
                "Closing this window does not stop JARVIS. This does, the same way as typing exit in its CMD window.",
            );
            ui.horizontal_wrapped(|ui| {
                let connected = self.link == Link::Connected;
                ui.add_enabled_ui(connected, |ui| {
                    if screens::sure(ui, "jarvis", "Shut down JARVIS", "Shut JARVIS down now?")
                        && let Some(desk) = &self.desk
                    {
                        desk.urgent(Urgent::ShutDown);
                    }
                });
            });
        });
        parts::card(ui, "PC check", |ui| self.check_card(ui));
        parts::card(ui, "Orb looks (demo)", |ui| self.demo_card(ui));
    }

    fn core(&mut self, ui: &mut egui::Ui, side: f32) {
        let state = self.core.core.state();
        let demo = self.demo.is_some() || self.check.is_some();
        let (rect, response) = ui.allocate_exact_size(egui::vec2(side, side), Sense::hover());
        let kind = if demo { "Energy core demo" } else { "Energy core" };
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, format!("{kind}: {}", state.words())));
        // Fine detail cannot be seen on a small orb; the speed test must measure what it says.
        let quality = if side < 280.0 && self.check.is_none() {
            Quality::Low
        } else {
            self.quality
        };
        film::globe(
            ui.painter(),
            rect.center(),
            side * 0.5 / 1.24,
            self.core.core.scene(),
            state,
            quality,
        );
        self.core_words(ui, state);
    }

    /// What the core means, in words, and what can be done about it.
    fn core_words(&mut self, ui: &mut egui::Ui, state: CoreState) {
        let demo = self.demo.is_some() || self.check.is_some();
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
        if !demo
            && self.approval.is_some()
            && self.screen != Screen::Approvals
            && ui.button("See the request").clicked()
        {
            self.open(Screen::Approvals);
        }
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
        {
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
        }
    }

    fn check_card(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("1. Speed").strong());
        if ui.button("Start speed test").clicked() {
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
    }

    fn choices(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.clone();
        ui.checkbox(&mut self.settings.small_orb, "Show the small orb");
        if ui.button("Put the small orb back in the corner").clicked() {
            self.reset_orb(ui.ctx());
            return;
        }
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
        self.keep_settings();
    }

    /// The small orb and its panel. They keep moving while this window is minimized.
    fn small_windows(&mut self, ctx: &egui::Context) {
        self.panel_waits = false;
        if !self.settings.small_orb {
            self.companion.hide_orb();
            return;
        }
        // The screen size can be missing in the first pictures.
        if self.orb_position.is_none() {
            let screen = ctx.input(|i| i.viewport().monitor_size);
            self.frames_waited += 1;
            match screen {
                Some(size) if size.x > companion::ORB_SIZE => {
                    self.orb_position = Some(companion::start_place(self.settings.orb_place, size));
                }
                _ if self.frames_waited < 20 => return,
                _ => self.orb_position = Some(egui::pos2(40.0, 40.0)),
            }
        }
        self.companion.show_orb(ctx, self.orb_position.unwrap_or_default());
        if let Some(at) = self.panel_place {
            self.companion.show_panel(ctx, at);
        }
    }

    /// Back to the corner, for example when a second screen is gone.
    fn reset_orb(&mut self, ctx: &egui::Context) {
        let screen = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(egui::vec2(1280.0, 720.0));
        let at = companion::first_place(screen);
        self.settings.orb_place = None;
        self.settings.small_orb = true;
        self.orb_position = Some(at);
        self.keep_settings();
        ctx.send_viewport_cmd_to(companion::orb_window(), ViewportCommand::OuterPosition(at));
    }
}

impl eframe::App for JarvisApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.think(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // The small window must start empty; the main window paints its own background.
        [0.0; 4]
    }
}

impl JarvisApp {
    /// Everything that must go on while the main window is minimized and
    /// nothing of it is drawn: the news, the small orb and its panel.
    pub fn think(&mut self, ctx: &egui::Context) {
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if self.asked_to_show.swap(false, Ordering::Relaxed) {
            self.bring_back(ctx);
        }
        self.read_news();
        self.obey_companion(ctx);
        self.inform_companion(ctx);
        if let Some(desk) = &self.desk {
            let mut seen = if minimized { vec![] } else { vec![self.screen] };
            if self.panel_place.is_some() && !seen.contains(&Screen::Conversation) {
                seen.push(Screen::Conversation);
            }
            desk.look_at(seen);
        }
        if !minimized {
            return;
        }
        self.camera
            .turn_off_because("The window was minimized, so I turned the camera off.");
        if self.shown.short {
            ctx.request_repaint_after(REST_RATE); // a short look ends by itself
        }
        if self.panel_waits {
            // The panel can only be opened while the main window is drawn.
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    }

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
        self.move_on(focused);

        let area = |fill: Color32| egui::Frame::new().fill(fill).inner_margin(16);
        egui::Panel::top("header")
            .frame(area(theme::PANEL))
            .show(ui, |ui| self.header(ui));
        egui::Panel::left("menu")
            .frame(area(theme::BACKGROUND))
            .resizable(false)
            .exact_size(216.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.menu(ui));
            });
        if let Some(step) = self.check.as_ref().and_then(Check::step) {
            // The test has to draw the orb as large as it really gets.
            egui::CentralPanel::default()
                .frame(area(theme::BACKGROUND))
                .show(ui, |ui| self.speed_test(ui, step));
        } else if self.screen == Screen::Overview {
            egui::CentralPanel::default()
                .frame(area(theme::BACKGROUND))
                .show(ui, |ui| self.overview(ui));
        } else if self.screen == Screen::Camera && self.camera.is_on() {
            egui::CentralPanel::default()
                .frame(area(theme::BACKGROUND))
                .show(ui, |ui| self.camera_screen(ui));
        } else {
            egui::Panel::right("companion")
                .frame(area(theme::BACKGROUND))
                .resizable(false)
                .exact_size(250.0)
                .show(ui, |ui| self.companion(ui));
            egui::CentralPanel::default()
                .frame(area(theme::BACKGROUND))
                .show(ui, |ui| self.page(ui));
        }
        self.small_windows(&ctx);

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

fn not_connected(ui: &mut egui::Ui) {
    parts::card(ui, "Not connected", |ui| {
        parts::nothing(
            ui,
            "This screen shows real data from JARVIS, so it is empty until JARVIS is connected.",
        );
    });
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

/// Asks the graphics driver for its name. The only other `unsafe` is in `desktop_orb.rs`.
#[allow(unsafe_code)]
fn gl_text(gl: &eframe::glow::Context, name: u32) -> String {
    // SAFETY: called while the program starts, on the thread that owns the
    // current OpenGL context, with one of the three fixed names above.
    unsafe { gl.get_parameter_string(name) }
}

pub fn run() -> eframe::Result {
    let file = settings::default_file();
    let folder = file.as_deref().and_then(Path::parent);
    let guard = match folder.map(single::claim) {
        Some(Claim::AlreadyOpen) => {
            // JARVIS opens the window at every start; then the open one just connects again.
            if let (Some(folder), false) = (folder, std::env::args().any(|a| a == "--with-jarvis")) {
                single::ask_to_show(folder);
            }
            return Ok(());
        }
        Some(Claim::First(guard)) => Some(guard),
        None => None,
    };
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
            let mut app = JarvisApp::new(&cc.egui_ctx, read_graphics(cc.gl.as_ref()), file.clone());
            app.follow(&cc.egui_ctx);
            if let Some(guard) = &guard {
                let (asked, ctx) = (Arc::clone(&app.asked_to_show), cc.egui_ctx.clone());
                guard.watch(move || {
                    asked.store(true, Ordering::Relaxed);
                    ctx.request_repaint_of(ViewportId::ROOT);
                });
            }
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
