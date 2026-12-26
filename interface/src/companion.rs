//! The small desktop orb and its panel. They draw what the main window hands
//! them and report what was clicked; they decide nothing themselves.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Key, Layout, Pos2, RichText, Sense, Vec2, ViewportBuilder, ViewportCommand, ViewportId, vec2,
};

use crate::desk::Sent;
#[cfg(windows)]
use crate::desktop_orb::DesktopOrb;
use crate::energy::{Core, CoreState};
use crate::live::Shown;
use crate::orb::{self, Design, Quality};
use crate::parts::{self, Tone};
use crate::picture;
use crate::theme;
use crate::views::Message;

pub const ORB_SIZE: f32 = 96.0;
pub const PANEL_SIZE: Vec2 = vec2(350.0, 440.0);
/// The orb's drawing rate.
const RATE: Duration = Duration::from_millis(50);
/// The orb has come to rest when it has not moved for this long.
const AT_REST: Duration = Duration::from_millis(700);

/// What the owner did on the orb or the panel.
#[derive(Clone, Debug, PartialEq)]
pub enum Did {
    TogglePanel,
    ClosePanel,
    OpenWindow,
    SeeRequest,
    HideOrb,
    /// The orb was put somewhere else.
    Moved(Pos2),
    Say(String),
    Stop,
}

/// The energy core with its own clock. Each window has one.
pub struct Animated {
    pub core: Core,
    last: Option<Instant>,
}

impl Animated {
    pub fn new(state: CoreState) -> Self {
        Self {
            core: Core::new(state),
            last: None,
        }
    }

    /// Moves on to now; returns the time since the last picture.
    pub fn advance(&mut self, state: CoreState, movement: bool) -> Duration {
        let now = Instant::now();
        let gap = self.last.map_or(Duration::ZERO, |last| now - last);
        self.last = Some(now);
        self.core.set(state);
        self.core.advance(gap.as_secs_f32(), movement);
        gap
    }
}

/// What the main window hands over.
#[derive(Clone, Debug, PartialEq)]
pub struct Given {
    pub shown: Shown,
    pub movement: bool,
    pub connected: bool,
    pub approval: bool,
    pub messages: Vec<Message>,
    pub sent: Option<Sent>,
    pub done: Option<Sent>,
}

impl Given {
    pub fn offline() -> Self {
        Self {
            shown: Shown {
                state: CoreState::Offline,
                detail: None,
                short: false,
            },
            movement: true,
            connected: false,
            approval: false,
            messages: Vec::new(),
            sent: None,
            done: None,
        }
    }
}

/// Tells a click, a double click and a drag on the orb apart.
#[derive(Debug, Default)]
pub struct Press {
    from: Option<Pos2>,
    drag: bool,
}

impl Press {
    /// A hand is never quite still, so a click may move this far.
    const STILL: f32 = 4.0;

    pub fn down(&mut self, at: Pos2) {
        *self = Self {
            from: Some(at),
            drag: false,
        };
    }

    /// The second press of a double click.
    pub fn double(&mut self) -> Did {
        *self = Self::default();
        Did::OpenWindow
    }

    /// How far the orb is dragged from where it was, once it is a drag.
    pub fn moved(&mut self, at: Pos2) -> Option<Vec2> {
        let far = at - self.from?;
        self.drag |= far.length() > Self::STILL;
        self.drag.then_some(far)
    }

    pub fn is_drag(&self) -> bool {
        self.drag
    }

    pub fn up(&mut self) -> Option<Did> {
        let Self { from, drag } = std::mem::take(self);
        (from.is_some() && !drag).then_some(Did::TogglePanel)
    }
}

struct Place {
    /// Where the orb was when it last came to rest, and where it is now since when.
    rest: Option<Pos2>,
    now: Option<(Pos2, Instant)>,
}

pub struct Companion {
    given: Mutex<Given>,
    did: Mutex<Vec<Did>>,
    orb: Mutex<Animated>,
    place: Mutex<Place>,
    draft: Mutex<String>,
    /// The orb's own Windows window; `None` inside when Windows refused it.
    #[cfg(windows)]
    desktop: std::sync::OnceLock<Option<DesktopOrb>>,
}

/// A crash in one window's drawing must not take the others down with it.
fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a screen reader says for the orb.
pub fn spoken(state: CoreState) -> String {
    format!(
        "JARVIS: {}. Click for the panel, double click for the window.",
        state.words()
    )
}

pub fn orb_window() -> ViewportId {
    ViewportId::from_hash_of("jarvis-orb")
}

pub fn panel_window() -> ViewportId {
    ViewportId::from_hash_of("jarvis-panel")
}

/// Bottom right, clear of the taskbar.
pub fn first_place(screen: Vec2) -> Pos2 {
    Pos2::new(
        (screen.x - ORB_SIZE - 28.0).max(0.0),
        (screen.y - ORB_SIZE - 72.0).max(0.0),
    )
}

/// The remembered place, unless it cannot be seen on this screen (any more).
pub fn start_place(remembered: Option<[f32; 2]>, screen: Vec2) -> Pos2 {
    remembered
        .map(|[x, y]| Pos2::new(x, y))
        .filter(|p| p.is_finite() && p.x >= 0.0 && p.y >= 0.0)
        .filter(|p| p.x + ORB_SIZE <= screen.x && p.y + ORB_SIZE <= screen.y)
        .unwrap_or_else(|| first_place(screen))
}

/// Beside the orb, on the side with room, and inside the screen.
pub fn panel_place(orb: Pos2, screen: Vec2) -> Pos2 {
    let left = orb.x - PANEL_SIZE.x - 10.0;
    let x = if left >= 0.0 { left } else { orb.x + ORB_SIZE + 10.0 };
    let y = orb.y + ORB_SIZE - PANEL_SIZE.y;
    Pos2::new(
        x.clamp(0.0, (screen.x - PANEL_SIZE.x).max(0.0)),
        y.clamp(0.0, (screen.y - PANEL_SIZE.y).max(0.0)),
    )
}

impl Companion {
    pub fn new() -> Self {
        Self {
            given: Mutex::new(Given::offline()),
            did: Mutex::new(Vec::new()),
            orb: Mutex::new(Animated::new(CoreState::Offline)),
            place: Mutex::new(Place { rest: None, now: None }),
            draft: Mutex::new(String::new()),
            #[cfg(windows)]
            desktop: std::sync::OnceLock::new(),
        }
    }

    /// Shows the orb in its own Windows window. `false`: that is not possible here.
    #[cfg(windows)]
    fn show_on_desktop(self: &Arc<Self>, ctx: &egui::Context, at: Pos2) -> bool {
        let start = || {
            DesktopOrb::start(Arc::clone(self), ctx.clone())
                .inspect_err(|err| eprintln!("The small orb gets an ordinary window: {err}"))
                .ok()
        };
        let Some(orb) = self.desktop.get_or_init(start) else {
            return false;
        };
        orb.show(at, ctx.pixels_per_point());
        true
    }

    /// Takes the orb off the desktop. Elsewhere, not showing it is enough.
    pub fn hide_orb(&self) {
        #[cfg(windows)]
        if let Some(Some(orb)) = self.desktop.get() {
            orb.hide();
        }
    }

    /// Moves the orb on to now and draws it. Returns its state and whether it goes on moving.
    pub fn draw(&self, canvas: &mut picture::Canvas, hovered: bool) -> (CoreState, bool) {
        let (state, movement) = {
            let given = locked(&self.given);
            (given.shown.state, given.movement)
        };
        let mut small = locked(&self.orb);
        small.advance(state, movement);
        picture::draw_small_orb(canvas, small.core.scene(), state, hovered);
        (state, small.core.is_moving(movement))
    }

    /// Where the orb's own window is now.
    pub fn is_at(&self, at: Pos2) {
        locked(&self.place).now = Some((at, Instant::now()));
    }

    /// Hands over the newest state; draws again only when it changed.
    pub fn give(&self, ctx: &egui::Context, new: Given) {
        let mut given = locked(&self.given);
        if *given != new {
            *given = new;
            drop(given);
            #[cfg(windows)]
            if let Some(Some(orb)) = self.desktop.get() {
                orb.wake();
            }
            ctx.request_repaint_of(orb_window());
            ctx.request_repaint_of(panel_window());
        }
    }

    /// What was done since the last call.
    pub fn take(&self) -> Vec<Did> {
        std::mem::take(&mut *locked(&self.did))
    }

    /// Where the orb is now, once that is known.
    pub fn orb_place(&self) -> Option<Pos2> {
        locked(&self.place).now.map(|(p, _)| p)
    }

    pub fn report(&self, ctx: &egui::Context, did: Did) {
        locked(&self.did).push(did);
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    pub fn show_orb(self: &Arc<Self>, ctx: &egui::Context, at: Pos2) {
        #[cfg(windows)]
        if self.show_on_desktop(ctx, at) {
            return;
        }
        let builder = ViewportBuilder::default()
            .with_title("JARVIS orb")
            .with_inner_size([ORB_SIZE, ORB_SIZE])
            .with_position(at)
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_has_shadow(false)
            .with_taskbar(false)
            .with_always_on_top();
        let me = Arc::clone(self);
        ctx.show_viewport_deferred(orb_window(), builder, move |ui, _| me.orb(ui));
    }

    pub fn show_panel(self: &Arc<Self>, ctx: &egui::Context, at: Pos2) {
        let builder = ViewportBuilder::default()
            .with_title("JARVIS panel")
            .with_inner_size(PANEL_SIZE)
            .with_position(at)
            .with_resizable(false)
            .with_decorations(false)
            .with_taskbar(false)
            .with_always_on_top();
        let me = Arc::clone(self);
        ctx.show_viewport_deferred(panel_window(), builder, move |ui, _| {
            if ui.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape)) {
                me.report(ui.ctx(), Did::ClosePanel);
            }
            let given = locked(&me.given).clone();
            let frame = egui::Frame::new()
                .fill(theme::PANEL)
                .stroke((1.0, theme::PANEL_EDGE))
                .inner_margin(14);
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                let mut draft = locked(&me.draft);
                for did in panel(ui, &given, &mut draft) {
                    me.report(ui.ctx(), did);
                }
            });
        });
    }

    fn orb(&self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let given = locked(&self.given).clone();
        let state = given.shown.state;
        let rect = ctx.content_rect();
        let response = ui.interact(rect, ui.scope_id().with("orb"), Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, spoken(state)));
        // Neither a click nor a double click ever answers an approval: both only open something.
        if response.double_clicked() {
            self.report(&ctx, Did::OpenWindow);
        } else if response.clicked() {
            self.report(&ctx, Did::TogglePanel);
        }
        if response.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        self.watch_place(&ctx);

        let mut small = locked(&self.orb);
        small.advance(state, given.movement);
        let radius = rect.width().min(rect.height()) * picture::RADIUS;
        let light = orb::build(Design::Companion, Quality::Low, small.core.scene());
        ui.painter()
            .add(egui::Shape::mesh(orb::backing_disc(rect.center(), radius)));
        ui.painter()
            .add(egui::Shape::mesh(light.to_mesh(rect.center(), radius)));
        if response.hovered() || response.has_focus() {
            let edge = egui::Stroke::new(1.5, theme::state_colour(state).gamma_multiply(0.8));
            ui.painter()
                .circle_stroke(rect.center(), radius * picture::HOVER_RADIUS, edge);
        }
        if small.core.is_moving(given.movement) {
            ctx.request_repaint_after(RATE);
        }
    }

    /// Reports a new place once, when the orb has come to rest there.
    fn watch_place(&self, ctx: &egui::Context) {
        let Some(at) = ctx.input(|i| i.viewport().outer_rect).map(|r| r.min) else {
            return;
        };
        let mut place = locked(&self.place);
        match place.now {
            Some((p, _)) if p.distance(at) < 0.5 => {}
            _ => place.now = Some((at, Instant::now())),
        }
        let Some((_, since)) = place.now else { return };
        let moved = match place.rest {
            None => {
                place.rest = Some(at); // where the program put it
                return;
            }
            Some(rest) => rest.distance(at) >= 0.5,
        };
        if moved && since.elapsed() >= AT_REST {
            place.rest = Some(at);
            drop(place);
            self.report(ctx, Did::Moved(at));
        } else if moved {
            ctx.request_repaint_after(AT_REST);
        }
    }
}

impl Default for Companion {
    fn default() -> Self {
        Self::new()
    }
}

/// The small panel's contents. Returns what was clicked.
pub fn panel(ui: &mut egui::Ui, given: &Given, draft: &mut String) -> Vec<Did> {
    let mut did = Vec::new();
    let state = given.shown.state;
    let bar = ui.horizontal(|ui| {
        ui.label(
            RichText::new(state.words())
                .size(18.0)
                .color(theme::state_colour(state)),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Close").clicked() {
                did.push(Did::ClosePanel);
            }
            if ui
                .add_enabled(given.connected, egui::Button::new(RichText::new("Stop").strong()))
                .clicked()
            {
                did.push(Did::Stop);
            }
        });
    });
    // The top line moves the panel, like a title bar.
    if ui
        .interact(bar.response.rect, ui.scope_id().with("move"), Sense::drag())
        .drag_started()
    {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if let Some(detail) = &given.shown.detail {
        parts::dim(ui, detail);
    }
    if given.approval && ui.button("See the request").clicked() {
        did.push(Did::SeeRequest);
    }
    match &given.done {
        Some(Sent::Accepted(Some(words))) => parts::status(ui, Tone::Good, words),
        Some(Sent::Refused(why)) => parts::status(ui, Tone::Warn, why),
        _ => {}
    }
    ui.separator();

    egui::Panel::bottom("buttons").frame(egui::Frame::new()).show(ui, |ui| {
        ui.add_space(6.0);
        if let Some(text) = say_box(ui, given.connected, given.sent.as_ref(), draft) {
            did.push(Did::Say(text));
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Open the window").clicked() {
                did.push(Did::OpenWindow);
            }
            if ui.button("Hide the orb").clicked() {
                did.push(Did::HideOrb);
            }
        });
    });
    egui::ScrollArea::vertical()
        .stick_to_bottom(true)
        .auto_shrink(false)
        .show(ui, |ui| {
            if given.messages.is_empty() {
                parts::nothing(
                    ui,
                    if given.connected {
                        "Nothing said yet."
                    } else {
                        "The conversation shows when JARVIS is connected."
                    },
                );
            }
            for m in &given.messages {
                let who = if m.from == "user" { "You" } else { "JARVIS" };
                ui.label(
                    RichText::new(format!("{who}, {}", parts::ago(m.at, parts::now())))
                        .small()
                        .color(theme::TEXT_DIM),
                );
                ui.label(&m.text);
                ui.add_space(4.0);
            }
        });
    did
}

/// The line for typing to JARVIS. Returns the message when it is to be sent.
pub fn say_box(ui: &mut egui::Ui, connected: bool, sent: Option<&Sent>, draft: &mut String) -> Option<String> {
    match sent {
        Some(Sent::Refused(why)) => parts::status(ui, Tone::Warn, why),
        Some(Sent::Sending) => parts::status(ui, Tone::Busy, "Sending"),
        _ if !connected => parts::status(ui, Tone::Off, "Not connected, so nothing can be sent."),
        _ => {}
    }
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 90.0).max(120.0);
        let field = egui::TextEdit::singleline(draft)
            .hint_text("Type to JARVIS")
            .char_limit(4000);
        let response = ui.add_enabled(
            connected,
            field.desired_width(width).margin(egui::Margin::symmetric(10, 8)),
        );
        let entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let ready = connected && sent != Some(&Sent::Sending) && !draft.trim().is_empty();
        let clicked = ui.add_enabled(ready, egui::Button::new("Send")).clicked();
        if (clicked || entered) && ready {
            response.request_focus();
            Some(std::mem::take(draft))
        } else {
            None
        }
    })
    .inner
}
