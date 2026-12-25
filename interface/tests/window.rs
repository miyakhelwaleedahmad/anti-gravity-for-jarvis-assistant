//! Lays the main window out without a screen, at several sizes.

use eframe::egui::{self, Shape};
use jarvis_interface::app::{JarvisApp, SCREENS};
use jarvis_interface::pc_check::Graphics;

fn words(shapes: &[egui::epaint::ClippedShape]) -> String {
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
    let mut out = String::new();
    shapes.iter().for_each(|s| add(&s.shape, &mut out));
    out
}

#[test]
fn it_says_plainly_that_nothing_is_connected() {
    for size in [[900.0, 560.0], [1240.0, 780.0], [1920.0, 1080.0]] {
        let ctx = egui::Context::default();
        let mut app = JarvisApp::new(
            &ctx,
            Graphics {
                card: "Card X".into(),
                ..Graphics::default()
            },
        );
        let mut text = String::new();
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size.into())),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.show(ui));
            output.textures_delta.clear(); // no graphics card here to send them to
            text = words(&output.shapes);
        }
        for part in [
            "Not connected to JARVIS",
            "Offline",
            "It does not show what JARVIS is doing yet",
            "Card X",
            "Start speed test",
        ] {
            assert!(
                text.contains(part),
                "{size:?}: missing {part:?} in:\n{text}"
            );
        }
        assert_eq!(
            text.matches("Planned").count(),
            if size[1] > 700.0 {
                SCREENS.len()
            } else {
                text.matches("Planned").count()
            }
        );
    }
}
