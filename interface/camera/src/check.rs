//! The camera check: a few seconds of looking, to learn what this PC can do.
//! It says what it measured and keeps nothing.

use std::time::{Duration, Instant};

use crate::capture::{Camera, NoPicture, names};
use crate::picture::Picture;
use crate::things::{Finder, Thing};

/// A camera needs a moment to get used to the light.
const FIRST_PICTURES: usize = 10;
const PICTURES: u32 = 30;
const LOOKS: usize = 10;
/// The camera is off after this long, whatever happened.
const LONGEST: Duration = Duration::from_secs(20);
/// Darker than this, something probably covers it.
const DARK: u8 = 8;

pub fn run(say: &mut dyn FnMut(&str)) -> bool {
    match look(say) {
        Ok(()) => {
            say("The camera is off again. No picture was kept.");
            true
        }
        Err(why) => {
            say(&format!("PROBLEM: {why}"));
            false
        }
    }
}

fn look(say: &mut dyn FnMut(&str)) -> Result<(), String> {
    let known = names().map_err(|e| e.to_string())?;
    if known.is_empty() {
        return Err(NoPicture::NoCamera.to_string());
    }
    for (n, name) in known.iter().enumerate() {
        say(&format!("Camera {n}: {name}"));
    }
    let start = Instant::now();
    let finder = Finder::new().map_err(|e| format!("the model did not start: {e}"))?;
    say(&format!("Model ready in {} ms", start.elapsed().as_millis()));

    let last = watch(say).map_err(|e| e.to_string())?;
    if last.brightness() < DARK {
        say("The picture is nearly black: is something in front of the camera?");
    }
    let (found, times) = timed(&finder, &last)?;
    say(&format!(
        "Finding things takes {} ms a picture (the slowest {} ms)",
        times.0, times.1
    ));
    say(&describe(&found));
    Ok(())
}

/// Turns the camera on, measures it, turns it off and gives its last picture.
fn watch(say: &mut dyn FnMut(&str)) -> Result<Picture, NoPicture> {
    let on = Instant::now();
    let mut camera = Camera::open(0)?;
    let mut last = camera.picture()?;
    say(&format!(
        "First picture after {} ms, {} x {} points",
        on.elapsed().as_millis(),
        last.width,
        last.height
    ));
    for _ in 1..FIRST_PICTURES {
        if on.elapsed() < LONGEST {
            last = camera.picture()?;
        }
    }
    let from = Instant::now();
    let mut got = 0;
    while got < PICTURES && on.elapsed() < LONGEST {
        last = camera.picture()?;
        got += 1;
    }
    say(&format!(
        "Pictures a second from the camera: {:.1}",
        f64::from(got) / from.elapsed().as_secs_f64()
    ));
    Ok(last)
}

/// What is in the picture, and the middle and longest time over several looks.
fn timed(finder: &Finder, picture: &Picture) -> Result<(Vec<Thing>, (u128, u128)), String> {
    let mut found = Vec::new();
    let mut times = Vec::new();
    for _ in 0..LOOKS {
        let start = Instant::now();
        found = finder.find(picture).map_err(|e| format!("looking failed: {e}"))?;
        times.push(start.elapsed().as_millis());
    }
    times.sort_unstable();
    Ok((found, (times[LOOKS / 2], times[LOOKS - 1])))
}

pub fn describe(found: &[Thing]) -> String {
    if found.is_empty() {
        return "I see nothing I can name.".into();
    }
    let list: Vec<_> = found
        .iter()
        .map(|t| format!("{} ({}, {:.0}% sure)", t.name, side(t), t.sure * 100.0))
        .collect();
    format!("I see: {}", list.join(", "))
}

/// Where in the picture, as the camera sees it.
fn side(t: &Thing) -> &'static str {
    match (t.left + t.right) / 2.0 {
        m if m < 1.0 / 3.0 => "left",
        m if m > 2.0 / 3.0 => "right",
        _ => "middle",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_seen_is_said_with_its_side() {
        let t = |name, left, right| Thing {
            name,
            sure: 0.806,
            left,
            top: 0.0,
            right,
            bottom: 1.0,
        };
        assert_eq!(
            describe(&[t("person", 0.3, 0.7), t("bottle", 0.0, 0.2), t("chair", 0.8, 1.0)]),
            "I see: person (middle, 81% sure), bottle (left, 81% sure), chair (right, 81% sure)"
        );
        assert_eq!(describe(&[]), "I see nothing I can name.");
    }
}
