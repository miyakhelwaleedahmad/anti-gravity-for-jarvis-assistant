//! Colours and spacing used by every screen.

use eframe::egui::{self, Color32, CornerRadius, FontId, Stroke, TextStyle};

use crate::energy::CoreState;

pub const BACKGROUND: Color32 = Color32::from_rgb(3, 7, 13);
pub const PANEL: Color32 = Color32::from_rgb(8, 17, 27);
pub const PANEL_EDGE: Color32 = Color32::from_rgb(24, 58, 78);
pub const CONTROL: Color32 = Color32::from_rgb(14, 36, 50);
pub const CONTROL_HOVER: Color32 = Color32::from_rgb(20, 58, 78);
pub const TEXT: Color32 = Color32::from_rgb(214, 236, 245);
pub const TEXT_DIM: Color32 = Color32::from_rgb(136, 168, 184);
pub const CYAN: Color32 = Color32::from_rgb(62, 208, 240);
pub const AMBER: Color32 = Color32::from_rgb(245, 178, 72);
pub const GREEN: Color32 = Color32::from_rgb(84, 222, 178);
pub const RED: Color32 = Color32::from_rgb(255, 118, 108);
pub const OFFLINE: Color32 = Color32::from_rgb(150, 160, 168);

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::proportional(24.0)),
            (TextStyle::Body, FontId::proportional(16.0)),
            (TextStyle::Button, FontId::proportional(16.0)),
            (TextStyle::Small, FontId::proportional(14.0)),
            (TextStyle::Monospace, FontId::monospace(14.0)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 8.0);

        let v = &mut style.visuals;
        v.override_text_color = Some(TEXT);
        v.panel_fill = BACKGROUND;
        v.window_fill = PANEL;
        v.selection.bg_fill = Color32::from_rgb(16, 84, 108);
        v.selection.stroke = Stroke::new(1.0, CYAN);
        v.hyperlink_color = CYAN;
        for (state, fill, edge) in [
            (&mut v.widgets.inactive, CONTROL, PANEL_EDGE),
            (&mut v.widgets.hovered, CONTROL_HOVER, CYAN),
            (&mut v.widgets.active, CONTROL_HOVER, CYAN),
            (&mut v.widgets.open, CONTROL_HOVER, CYAN),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, edge);
            state.corner_radius = CornerRadius::same(8);
        }
    });
}

/// The colour of a state's words. The words themselves carry the meaning.
pub fn state_colour(state: CoreState) -> Color32 {
    match state {
        CoreState::Offline | CoreState::Stopped => OFFLINE,
        CoreState::NeedsApproval | CoreState::Warning | CoreState::Fixing => AMBER,
        CoreState::Error => RED,
        CoreState::Done => GREEN,
        _ => CYAN,
    }
}

/// A framed area for one group of information.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, PANEL_EDGE))
        .corner_radius(12)
        .inner_margin(16)
}

/// WCAG contrast ratio between two opaque colours (1 to 21).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let lum = |c: Color32| {
        let f = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}
