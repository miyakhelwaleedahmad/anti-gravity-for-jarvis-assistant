//! The small orb as a picture of its own, and what the mouse does to it.

use eframe::egui::{Pos2, vec2};
use jarvis_interface::companion::{Did, Press};
use jarvis_interface::energy::{Core, CoreState};
use jarvis_interface::picture::{Canvas, draw_small_orb};

fn picture(state: CoreState, size: usize, hovered: bool) -> Vec<u8> {
    let mut core = Core::new(state);
    for _ in 0..40 {
        core.advance(0.05, true);
    }
    let mut canvas = Canvas::new(size);
    draw_small_orb(&mut canvas, core.scene(), state, hovered);
    canvas.finish().to_vec()
}

fn pixel(p: &[u8], size: usize, x: usize, y: usize) -> [u8; 4] {
    p[(y * size + x) * 4..][..4].try_into().unwrap()
}

#[test]
fn nothing_at_all_is_drawn_outside_the_round_orb() {
    for size in [96, 120, 144, 192] {
        for state in CoreState::ALL {
            for hovered in [false, true] {
                let p = picture(state, size, hovered);
                assert_eq!(p.len(), size * size * 4);
                let middle = size as f32 / 2.0;
                for y in 0..size {
                    for x in 0..size {
                        let (dx, dy) = (x as f32 + 0.5 - middle, y as f32 + 0.5 - middle);
                        if dx.hypot(dy) > middle {
                            let found = pixel(&p, size, x, y);
                            assert_eq!(found, [0; 4], "{state:?} at {size}: {x},{y}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_middle_can_be_seen_and_clicked_on_any_desktop() {
    for state in CoreState::ALL {
        let p = picture(state, 96, false);
        for y in 0..96 {
            for x in 0..96 {
                let [b, g, r, a] = pixel(&p, 96, x, y);
                // Windows asks for colours that are not brighter than the pixel is solid.
                assert!(b.max(g).max(r) <= a, "{state:?} {x},{y}");
                let (dx, dy) = (x as f32 - 47.5, y as f32 - 47.5);
                if dx.hypot(dy) < 38.0 {
                    assert!(a >= 210, "a hole in {state:?} at {x},{y}: {a}");
                }
            }
        }
        let brightest = p.chunks(4).map(|c| c[0].max(c[1]).max(c[2])).max().unwrap();
        assert!(brightest > 60, "{state:?} is too dark: {brightest}");
    }
}

/// The outline says the state without colour, so it must not be cut off.
#[test]
fn the_whole_outline_of_a_state_fits_in_the_picture() {
    let lit = |state| {
        let p = picture(state, 96, false);
        let seen = |x, y| pixel(&p, 96, x, y)[3] > 60;
        // Error has three arcs; needing approval has two, at the top and the bottom.
        ((40..56).any(|x| seen(x, 2)), (40..56).any(|x| seen(x, 93)))
    };
    assert_eq!(lit(CoreState::Ready), (false, false));
    assert_eq!(lit(CoreState::Listening), (true, true));
    assert!(lit(CoreState::NeedsApproval).0);
}

#[test]
fn the_ring_under_the_mouse_does_not_hide_the_outline() {
    let (off, on) = (
        picture(CoreState::NeedsApproval, 96, false),
        picture(CoreState::NeedsApproval, 96, true),
    );
    assert_ne!(off, on, "the mouse can be seen to be on it");
    for i in 0..96 * 96 {
        let (dx, dy) = ((i % 96) as f32 - 47.5, (i / 96) as f32 - 47.5);
        if dx.hypot(dy) > 44.0 {
            assert_eq!(off[i * 4..][..4], on[i * 4..][..4], "changed at {},{}", i % 96, i / 96);
        }
    }
}

#[test]
fn a_used_canvas_starts_empty_again() {
    let core = Core::new(CoreState::Ready);
    let mut canvas = Canvas::new(96);
    draw_small_orb(&mut canvas, core.scene(), CoreState::Ready, true);
    canvas.finish();
    draw_small_orb(&mut canvas, core.scene(), CoreState::Ready, false);
    let second = canvas.finish().to_vec();
    let mut fresh = Canvas::new(96);
    draw_small_orb(&mut fresh, core.scene(), CoreState::Ready, false);
    assert_eq!(second, fresh.finish());
}

#[test]
fn a_click_a_double_click_and_a_drag_are_told_apart() {
    let at = Pos2::new(500.0, 300.0);
    let mut press = Press::default();
    assert_eq!(press.up(), None, "a release without a press does nothing");
    assert_eq!(press.moved(at), None, "so does passing over it");

    press.down(at);
    assert_eq!(press.moved(at + vec2(1.0, 2.0)), None, "a hand is never quite still");
    assert_eq!(press.up(), Some(Did::TogglePanel));

    assert_eq!(press.double(), Did::OpenWindow);
    assert_eq!(press.up(), None, "the second release is part of the double click");

    press.down(at);
    assert_eq!(press.moved(at + vec2(30.0, -8.0)), Some(vec2(30.0, -8.0)));
    assert_eq!(
        press.moved(at + vec2(1.0, 0.0)),
        Some(vec2(1.0, 0.0)),
        "once a drag, always a drag"
    );
    assert!(press.is_drag());
    assert_eq!(press.up(), None, "a drag is not a click");
    assert!(!press.is_drag());
    assert_eq!(press.moved(at), None);
}
