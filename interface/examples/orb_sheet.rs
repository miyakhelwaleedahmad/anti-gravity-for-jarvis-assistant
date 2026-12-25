//! Draws every state side by side, for looking at the design: orb_sheet <main|small>.
use eframe::egui;
use jarvis_interface::energy::{Core, CoreState};
use jarvis_interface::orb::{self, Design, Quality};
use jarvis_interface::theme;

fn main() -> eframe::Result {
    let small = std::env::args().any(|a| a == "small");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("JARVIS orb sheet")
            .with_inner_size([1590.0, 860.0])
            .with_decorations(false),
        ..Default::default()
    };
    let mut cores: Vec<Core> = CoreState::ALL.into_iter().map(Core::new).collect();
    eframe::run_ui_native("orb-sheet", options, move |ui, _| {
        theme::apply(ui.ctx());
        ui.painter().rect_filled(ui.max_rect(), 0.0, theme::BACKGROUND);
        let (w, h) = (ui.max_rect().width() / 5.0, ui.max_rect().height() / 3.0);
        for (i, core) in cores.iter_mut().enumerate() {
            core.advance(1.0 / 60.0, true);
            let middle = egui::pos2(w * ((i % 5) as f32 + 0.5), h * ((i / 5) as f32 + 0.46));
            let (design, quality, radius) = if small {
                (Design::Companion, Quality::Low, 51.0)
            } else {
                (Design::Fusion, Quality::High, h * 0.45)
            };
            if small {
                ui.painter().add(orb::backing_disc(middle, radius));
            }
            let light = orb::build(design, quality, core.scene());
            ui.painter().add(egui::Shape::mesh(light.to_mesh(middle, radius)));
            ui.painter().text(
                egui::pos2(middle.x, middle.y + h * 0.49),
                egui::Align2::CENTER_CENTER,
                core.state().words(),
                egui::FontId::proportional(17.0),
                theme::state_colour(core.state()),
            );
        }
        ui.ctx().request_repaint();
    })
}
