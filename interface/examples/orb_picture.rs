//! Writes the small orb as Windows gets it, one picture for each state:
//! `cargo run --example orb_picture -- <folder>` (PAM files, with solidity).

use jarvis_interface::energy::{Core, CoreState};
use jarvis_interface::picture::{Canvas, draw_small_orb};

fn main() -> std::io::Result<()> {
    let folder = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let size = 96;
    let mut canvas = Canvas::new(size);
    let started = std::time::Instant::now();
    let mut pictures = 0u32;
    for state in CoreState::ALL {
        let mut core = Core::new(state);
        for _ in 0..40 {
            core.advance(0.05, true);
            draw_small_orb(&mut canvas, core.scene(), state, false);
            canvas.finish();
            pictures += 1;
        }
        draw_small_orb(&mut canvas, core.scene(), state, false);
        let mut file =
            format!("P7\nWIDTH {size}\nHEIGHT {size}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes();
        for p in canvas.finish().chunks_exact(4) {
            // Picture files keep colour and solidity apart.
            let plain = |c: u8| (u32::from(c) * 255 / u32::from(p[3].max(1))) as u8;
            file.extend([plain(p[2]), plain(p[1]), plain(p[0]), p[3]]);
        }
        std::fs::write(format!("{folder}/{state:?}.pam"), file)?;
    }
    println!(
        "{:.2} ms for one picture",
        started.elapsed().as_secs_f64() * 1000.0 / f64::from(pictures)
    );
    Ok(())
}
