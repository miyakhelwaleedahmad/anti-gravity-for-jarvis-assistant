//! How long the processor needs to calculate one picture of the orb.
use jarvis_interface::orb::{Design, Quality, build};
use std::time::Instant;

fn main() {
    for (d, q) in [
        (Design::Companion, Quality::Low),
        (Design::Fusion, Quality::Low),
        (Design::Fusion, Quality::Normal),
        (Design::Fusion, Quality::High),
    ] {
        let start = Instant::now();
        let mut points = 0;
        for i in 0..200 {
            let l = build(d, q, i as f32 * 0.05);
            points = l.vertices.len();
            std::hint::black_box(l.to_mesh(eframe::egui::Pos2::ZERO, 300.0));
        }
        println!(
            "{d:?} {q:?}: {:.2} ms, {points} points",
            start.elapsed().as_secs_f64() * 5.0
        );
    }
}
