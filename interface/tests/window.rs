//! Lays the main window out without a screen, at several sizes.

use eframe::egui::{self, Shape};
use jarvis_interface::app::JarvisApp;
use jarvis_interface::pc_check::Graphics;
use jarvis_interface::views::Screen;

const SIZES: [[f32; 2]; 3] = [[900.0, 560.0], [1240.0, 780.0], [1920.0, 1080.0]];

/// Draws the window a few times and returns every word on it.
fn words(ctx: &egui::Context, app: &mut JarvisApp, size: [f32; 2]) -> String {
    fn add(s: &Shape, out: &mut String) {
        match s {
            Shape::Text(t) => {
                out.push_str(t.galley.text());
                out.push('\n');
            }
            Shape::Vec(v) => v.iter().for_each(|s| add(s, out)),
            _ => {}
        }
    }
    let mut text = String::new();
    for _ in 0..3 {
        let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size.into()));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect,
                ..Default::default()
            },
            |ui| {
                app.think(ui.ctx());
                app.show(ui);
            },
        );
        output.textures_delta.clear(); // no graphics card here to send them to
        text.clear();
        output.shapes.iter().for_each(|s| add(&s.shape, &mut text));
    }
    text
}

#[test]
fn before_it_is_connected_it_shows_offline_and_nothing_else() {
    for size in SIZES {
        let ctx = egui::Context::default();
        let mut app = JarvisApp::new(
            &ctx,
            Graphics {
                card: "Card X".into(),
                ..Graphics::default()
            },
            None,
        );
        let text = words(&ctx, &mut app, size);
        for part in [
            "Looking for JARVIS",
            "Offline",
            "Not connected",
            "it is empty until JARVIS is connected",
        ] {
            assert!(text.contains(part), "{size:?}: missing {part:?} in:\n{text}");
        }
        assert!(!text.contains("Connected to JARVIS"));
        if size[1] > 700.0 {
            for screen in Screen::ALL {
                assert!(text.contains(screen.title()), "{size:?}: {screen:?} is not in the menu");
            }
        }
    }
}

/// The owner's PC, 2026-12-27: the raw answer of a tool stood under "Notifications".
#[test]
fn a_tools_answer_is_shown_as_its_sentence() {
    use jarvis_interface::desk::for_people;
    let raw = r#"{"success":true,"mode":"speak","message":"I may speak first, sir."}"#;
    assert_eq!(for_people(raw).as_deref(), Some("I may speak first, sir."));
    let refused = r#"{"success":false,"error":"There is no such message."}"#;
    assert_eq!(for_people(refused).as_deref(), Some("There is no such message."));
    assert_eq!(for_people(r#"{"success":true}"#), None);
    assert_eq!(for_people("Goal paused.").as_deref(), Some("Goal paused."));
    assert_eq!(for_people("[1]").as_deref(), Some("[1]"));
}

/// …and it was so long that the cards below it ran under the energy core.
#[test]
fn a_long_status_line_wraps_and_does_not_widen_the_page() {
    use jarvis_interface::parts::{Tone, status};
    let ctx = egui::Context::default();
    let mut used = 0.0;
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        used = ui
            .scope(|ui| {
                ui.set_max_width(300.0);
                status(ui, Tone::Good, &"a few words ".repeat(40));
            })
            .response
            .rect
            .width();
    });
    output.textures_delta.clear();
    assert!(used <= 301.0, "{used} points wide");
}
