//! What JARVIS says of what the camera sees (`core/tools/cameraTool.ts`).

use jarvis_base::hits;
use jarvis_core::words::camera::Look as Wanted;
use serde::Deserialize;

pub const TOO_DARK: &str = "The picture is nearly black, sir. Is something in front of the camera?";
const ONLY_80: &str = "On my own I know only 80 everyday things.";
/// From here on it is "I see", below "I think I see".
const SURE: f64 = 0.7;
/// Closer than this, one thing is said to be near the other.
const NEAR: f64 = 0.08;

/// Its box is in parts of the picture, from 0 to 1.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Thing {
    pub name: String,
    pub sure: f64,
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Thing {
    /// Whether this can be the answer of the camera program at all.
    pub fn is_right(&self) -> bool {
        let parts = [self.sure, self.left, self.top, self.right, self.bottom];
        hits!("^[a-z][a-z ]{1,30}$", &self.name)
            && parts.iter().all(|part| (0.0..=1.0).contains(part))
            && self.left <= self.right
            && self.top <= self.bottom
    }

    fn wide(&self) -> f64 {
        self.right - self.left
    }

    pub fn side(&self) -> &'static str {
        match f64::midpoint(self.left, self.right) {
            middle if middle < 1.0 / 3.0 => "on the left",
            middle if middle > 2.0 / 3.0 => "on the right",
            _ => "in the middle",
        }
    }

    /// An estimate: how much of the picture's width a person takes.
    pub fn distance(&self) -> &'static str {
        match self.wide() {
            wide if wide >= 0.35 => "close to the camera",
            wide if wide >= 0.15 => "a few steps from the camera",
            _ => "far from the camera",
        }
    }

    /// Between two boxes, across or down, whichever is more; 0 when they touch.
    fn apart(&self, other: &Self) -> f64 {
        [
            self.left - other.right,
            other.left - self.right,
            self.top - other.bottom,
            other.top - self.bottom,
        ]
        .into_iter()
        .fold(0.0, f64::max)
    }

    fn is_person(&self) -> bool {
        self.name == "person"
    }
}

fn is_always_many(name: &str) -> bool {
    matches!(name, "scissors" | "skis")
}

fn many(name: &str) -> String {
    match name {
        "person" => "people".into(),
        "knife" => "knives".into(),
        "mouse" => "mice".into(),
        "sheep" => name.into(),
        _ if is_always_many(name) => name.into(),
        _ if hits!("(?:s|ch|sh|x)$", name) => format!("{name}es"),
        _ => format!("{name}s"),
    }
}

fn one(name: &str) -> String {
    if is_always_many(name) {
        name.into()
    } else if name.starts_with(['a', 'e', 'i', 'o', 'u']) {
        format!("an {name}")
    } else {
        format!("a {name}")
    }
}

/// "a person in the middle and 2 cups". The sides are those of the picture, not the owner's.
fn named(things: &[&Thing]) -> String {
    let mut kinds: Vec<&str> = Vec::new();
    for thing in things {
        if !kinds.contains(&thing.name.as_str()) {
            kinds.push(&thing.name);
        }
    }
    let said: Vec<String> = kinds
        .into_iter()
        .map(|kind| {
            let all: Vec<_> = things.iter().filter(|thing| thing.name == kind).collect();
            match all.as_slice() {
                [thing] => format!("{} {}", one(kind), thing.side()),
                all => format!("{} {}", all.len(), many(kind)),
            }
        })
        .collect();
    let text = match said.split_last() {
        Some((last, others)) if !others.is_empty() => format!("{} and {last}", others.join(", ")),
        _ => said.concat(),
    };
    if text.contains("on the left") || text.contains("on the right") {
        format!("{text} of the picture")
    } else {
        text
    }
}

fn see(is_sure: bool) -> &'static str {
    if is_sure { "I see" } else { "I think I see" }
}

fn people(things: &[Thing]) -> String {
    let mut people: Vec<&Thing> = things.iter().filter(|thing| thing.is_person()).collect();
    people.sort_by(|a, b| b.wide().total_cmp(&a.wide()));
    let Some(nearest) = people.first() else {
        return "I see nobody, sir.".into();
    };
    let see = see(people.iter().all(|one| one.sure >= SURE));
    let place = format!("{} of the picture and {}", nearest.side(), nearest.distance());
    let said = match people.len() {
        1 => format!("{see} one person, sir, {place}"),
        n => format!("{see} {n} people, sir. The nearest is {place}"),
    };
    format!("{said}. The distance is an estimate.")
}

fn place(things: &[Thing], said: &str, kinds: &[&str]) -> String {
    let found: Vec<&Thing> = things
        .iter()
        .filter(|thing| kinds.contains(&thing.name.as_str()))
        .collect();
    let Some(best) = found.first().copied() else {
        return format!(
            "I do not see {}, sir. I see only what is in front of the camera.",
            one(said)
        );
    };
    let see = see(best.sure >= SURE);
    if found.len() > 1 {
        let all = named(&found);
        let clearest = if all.ends_with("of the picture") {
            String::new()
        } else {
            format!(", the clearest {} of the picture", best.side())
        };
        return format!("{see} {all}, sir{clearest}.");
    }
    // A thing says more than a person, who is nearly always there.
    let beside = things
        .iter()
        .filter(|thing| !std::ptr::eq(*thing, best) && thing.apart(best) < NEAR)
        .min_by(|a, b| {
            let by_kind = a.is_person().cmp(&b.is_person());
            by_kind.then(a.apart(best).total_cmp(&b.apart(best)))
        });
    let beside = beside.map(|thing| format!(", near {}", one(&thing.name)));
    format!(
        "{see} {} {} of the picture, sir{}.",
        one(&best.name),
        best.side(),
        beside.unwrap_or_default()
    )
}

/// The answer to the owner's question.
pub fn look(things: &[Thing], dark: bool, wanted: &Wanted) -> String {
    if dark {
        return TOO_DARK.into();
    }
    let holding = match wanted {
        Wanted::People => return people(things),
        Wanted::Thing { said, kinds } => return place(things, said, kinds),
        Wanted::Held => true,
        Wanted::See => false,
    };
    let shown: Vec<&Thing> = things.iter().filter(|thing| !(holding && thing.is_person())).collect();
    if shown.is_empty() {
        return if things.is_empty() {
            format!("I see nothing I can name, sir. {ONLY_80}")
        } else {
            format!("I see a person, sir, but nothing in the hand that I can name. {ONLY_80}")
        };
    }
    // The model gives everything the nearest of its 80 names, surely enough: a perfume
    // bottle was a cell phone. So what is held only looks like it.
    if holding {
        return format!(
            "It looks like {}, sir, but I know only 80 everyday things, so it may be something else. Whether it is in \
             your hand I cannot tell.",
            named(&shown)
        );
    }
    let (sure, unsure): (Vec<&Thing>, Vec<&Thing>) = shown.into_iter().partition(|thing| thing.sure >= SURE);
    match (sure.is_empty(), unsure.is_empty()) {
        (true, _) => format!("I think I see {}, sir.", named(&unsure)),
        (false, true) => format!("I see {}, sir.", named(&sure)),
        (false, false) => format!("I see {}, sir, and I think {}.", named(&sure), named(&unsure)),
    }
}
