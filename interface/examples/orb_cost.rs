//! How long the processor needs to calculate one picture of the orb, and of the globe.
use jarvis_interface::energy::{Core, CoreState};
use jarvis_interface::film;
use jarvis_interface::orb::{Design, Quality, build};
use std::time::Instant;

fn main() {
    for (d, q) in [
        (Design::Companion, Quality::Low),
        (Design::Fusion, Quality::Low),
        (Design::Fusion, Quality::Normal),
        (Design::Fusion, Quality::High),
    ] {
        let mut core = Core::new(CoreState::Working);
        let start = Instant::now();
        let mut points = 0;
        for _ in 0..200 {
            core.advance(0.05, true);
            let l = build(d, q, core.scene());
            points = l.vertices.len();
            std::hint::black_box(l.to_mesh(eframe::egui::Pos2::ZERO, 300.0));
        }
        println!(
            "{d:?} {q:?}: {:.2} ms, {points} points",
            start.elapsed().as_secs_f64() * 5.0
        );
    }
    // The globe, with everything the graphics card then gets.
    for q in [Quality::Low, Quality::Normal, Quality::High] {
        let ctx = eframe::egui::Context::default();
        let mut core = Core::new(CoreState::Working);
        let start = Instant::now();
        let mut points = 0;
        for _ in 0..200 {
            core.advance(0.05, true);
            let mut out = ctx.run_ui(Default::default(), |ui| {
                film::globe(
                    ui.painter(),
                    eframe::egui::pos2(400.0, 300.0),
                    170.0,
                    core.scene(),
                    core.state(),
                    q,
                );
            });
            out.textures_delta.clear();
            let meshes = ctx.tessellate(out.shapes, 1.0);
            points = meshes
                .iter()
                .map(|m| match &m.primitive {
                    eframe::egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
                    _ => 0,
                })
                .sum();
        }
        println!(
            "Globe {q:?}: {:.2} ms, {points} points",
            start.elapsed().as_secs_f64() * 5.0
        );
    }
}
