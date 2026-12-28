//! One look, for JARVIS: the camera goes on, takes three pictures, goes off,
//! and only then the things in them are found. The answer is one line of JSON.

use std::time::{Duration, Instant};

use serde::Serialize;

use crate::capture::{Camera, NoPicture};
use crate::picture::Picture;
use crate::things::{Finder, Thing, shared};

/// A camera needs a moment to get used to the light.
const FIRST_PICTURES: usize = 10;
/// Pictures that are looked at, and how many come between two of them.
const LOOKS: usize = 3;
const BETWEEN: usize = 2;
/// A slow camera does not stay on longer than this.
const LONGEST: Duration = Duration::from_secs(8);
/// Darker than this, something probably covers it.
pub(crate) const DARK: u8 = 8;
/// Boxes of one kind that cover each other this much are the same thing, a moment later.
const STILL_THERE: f32 = 0.3;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "answer")]
pub enum Answer {
    Seen { dark: bool, things: Vec<Thing> },
    Problem { kind: &'static str, why: String },
}

pub fn problem(kind: &'static str, why: impl Into<String>) -> Answer {
    Answer::Problem { kind, why: why.into() }
}

pub fn line(answer: &Answer) -> String {
    serde_json::to_string(answer).unwrap_or_else(|_| r#"{"answer":"problem","kind":"failed","why":""}"#.into())
}

pub fn run() -> Answer {
    // The model gets ready while the camera does.
    let finder = std::thread::spawn(Finder::new);
    let pictures = match take() {
        Ok(pictures) => pictures,
        Err(e) => return problem(kind(&e), e.to_string()),
    };
    let found = finder
        .join()
        .map_err(|_| "the model did not start".to_string())
        .and_then(|f| f.map_err(|e| e.to_string()))
        .and_then(|f| {
            pictures
                .iter()
                .map(|p| f.find(p).map_err(|e| e.to_string()))
                .collect::<Result<Vec<_>, _>>()
        });
    match found {
        Ok(looks) => Answer::Seen {
            dark: pictures.iter().all(|p| p.brightness() < DARK),
            things: steady(&looks),
        },
        Err(why) => problem("failed", why),
    }
}

/// The word JARVIS knows the reason by.
pub(crate) fn kind(e: &NoPicture) -> &'static str {
    match e {
        NoPicture::NoCamera => "no_camera",
        NoPicture::NotAllowed => "not_allowed",
        NoPicture::InUse => "in_use",
        NoPicture::Failed(_) => "failed",
    }
}

/// The camera is on in here only.
pub(crate) fn take() -> Result<Vec<Picture>, NoPicture> {
    let mut camera = Camera::open(0)?;
    let mut last = camera.picture()?;
    let on = Instant::now();
    for _ in 1..FIRST_PICTURES {
        if on.elapsed() < LONGEST / 2 {
            last = camera.picture()?;
        }
    }
    let mut kept = vec![last];
    while kept.len() < LOOKS && on.elapsed() < LONGEST {
        for _ in 0..BETWEEN {
            camera.picture()?;
        }
        kept.push(camera.picture()?);
    }
    Ok(kept)
}

/// The things that were there in more than half of the looks, the surest
/// first: a thing the model imagines in one picture is left out. The place is
/// the latest one, how sure it is the middle of the looks that saw it.
pub fn steady(looks: &[Vec<Thing>]) -> Vec<Thing> {
    let mut seen: Vec<Vec<(usize, &Thing)>> = Vec::new();
    for (n, look) in looks.iter().enumerate() {
        for thing in look {
            let same = seen.iter_mut().find(|times| {
                times
                    .last()
                    .is_some_and(|(when, t)| *when < n && t.name == thing.name && shared(t, thing) > STILL_THERE)
            });
            match same {
                Some(times) => times.push((n, thing)),
                None => seen.push(vec![(n, thing)]),
            }
        }
    }
    let mut things: Vec<Thing> = seen
        .iter()
        .filter(|times| times.len() * 2 > looks.len())
        .filter_map(|times| {
            let (_, last) = times.last()?;
            let sure = times.iter().map(|(_, t)| t.sure).sum::<f32>() / times.len() as f32;
            Some(Thing {
                sure,
                ..(*last).clone()
            })
        })
        .collect();
    things.sort_by(|a, b| b.sure.total_cmp(&a.sure));
    things
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(name: &'static str, left: f32, sure: f32) -> Thing {
        Thing {
            name,
            sure,
            left,
            top: 0.2,
            right: left + 0.2,
            bottom: 0.8,
        }
    }

    #[test]
    fn what_is_there_in_most_looks_is_seen_once_at_its_latest_place() {
        let looks = [
            vec![at("person", 0.4, 0.6), at("cat", 0.0, 0.9)],
            vec![at("person", 0.42, 0.7), at("bottle", 0.7, 0.8)],
            vec![at("bottle", 0.71, 0.8), at("person", 0.44, 0.8)],
        ];
        let things = steady(&looks);
        assert_eq!(things.iter().map(|t| t.name).collect::<Vec<_>>(), ["bottle", "person"]);
        assert!((things[1].sure - 0.7).abs() < 1e-5 && (things[1].left - 0.44).abs() < 1e-5);
    }

    #[test]
    fn two_people_stay_two() {
        let look = vec![at("person", 0.0, 0.9), at("person", 0.6, 0.8)];
        assert_eq!(steady(&[look.clone(), look.clone(), look]).len(), 2);
    }

    #[test]
    fn one_look_is_enough_when_there_was_time_for_one_only() {
        assert_eq!(steady(&[vec![at("cup", 0.1, 0.5)]]).len(), 1);
        assert!(steady(&[]).is_empty());
    }

    #[test]
    fn the_answer_is_one_line_of_json() {
        let seen = Answer::Seen {
            dark: false,
            things: vec![at("cup", 0.5, 0.5)],
        };
        assert!(
            line(&seen).starts_with(r#"{"answer":"seen","dark":false,"things":[{"name":"cup","sure":0.5,"left":0.5"#)
        );
        let odd = line(&problem("failed", "a \"quote\"\nand a line"));
        assert_eq!(
            odd,
            r#"{"answer":"problem","kind":"failed","why":"a \"quote\"\nand a line"}"#
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn without_a_camera_it_says_so() {
        assert!(matches!(run(), Answer::Problem { kind: "no_camera", .. }));
    }
}
