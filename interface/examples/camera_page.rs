//! Draws the camera screen with a picture instead of a camera, and the real
//! model: `camera_page <picture.jpg> [thing for the ring]`.
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use eframe::egui;
use jarvis_camera::{live, picture::Picture, things::Finder};
use jarvis_interface::camera::{Around, Camera};
use jarvis_interface::energy::{Core, CoreState};
use jarvis_interface::{film, theme};

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let photo = image::open(args.get(1).expect("a picture")).expect("a jpeg picture");
    let photo = photo.to_rgb8();
    let picture = Picture {
        width: photo.width() as usize,
        height: photo.height() as usize,
        bgr: photo.pixels().flat_map(|p| [p[2], p[1], p[0]]).collect(),
    };
    let (reader, writer) = std::io::pipe().expect("a pipe");
    std::thread::spawn(move || {
        let finder = Finder::new().expect("the model");
        let next = || {
            std::thread::sleep(Duration::from_millis(66));
            Ok(picture.clone())
        };
        let find = |p: &Picture| finder.find(p).map_err(|e| e.to_string());
        live::send(&Mutex::new(writer), &AtomicBool::new(false), live::LONGEST, next, find);
    });
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("camera page")
            .with_inner_size([1240.0 - 216.0, 780.0 - 66.0])
            .with_decorations(false),
        ..Default::default()
    };
    let (mut core, mut camera, mut reader) = (Core::new(CoreState::Ready), Camera::default(), Some(reader));
    eframe::run_ui_native("camera-page", options, move |ui, _| {
        if let Some(reader) = reader.take() {
            theme::apply(ui.ctx());
            let ctx = ui.ctx().clone();
            camera.show_from(reader, move || ctx.request_repaint());
            if let Some(name) = args.get(2) {
                camera.choose(name);
            }
            ui.ctx().request_repaint();
            return;
        }
        core.advance(1.0 / 30.0, true);
        film::background(ui.painter(), ui.max_rect());
        let around = Around {
            connected: true,
            allowed: true,
            folder: None,
            movement: true,
            scene: core.scene(),
            state: core.state(),
        };
        let inner = ui.max_rect().shrink(16.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| camera.show(ui, &around));
    })
}
