//! What the owner wants from the camera: a look, a photo, their face. The
//! camera goes on only for these words, so a question that is not clearly one
//! stays out (`core/cameraWords.ts`, `core/faceWords.ts`).

use std::sync::LazyLock;

use jarvis_base::numbers::trim;
use jarvis_base::pattern::{Pattern, any};
use jarvis_base::{hits, pattern, replaced, rules};
use serde::Serialize;

use super::input::normal;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "want", rename_all = "lowercase")]
pub enum Look {
    See,
    Held,
    /// Who is there, and where: near or far, on which side.
    People,
    /// One thing. `kinds`: the camera model's names for it.
    Thing {
        said: &'static str,
        kinds: &'static [&'static str],
    },
}

/// The one list of words for "through the camera".
const EYES: &str = "(?:the|my|your) (?:camera|webcam)";
const NOW: &str = r"(?= *$| (?:now|right now|here)\b)";
rules!(
    /// "What do you see", "what am I holding".
    LOOK,
    [
        (r"what (?:do|can) you see(?= *$| (?:now|right now|here|in front of (?:you|the camera)|around|through|with the camera|in (?:my|the) room))"),
        // "can you" is taken off as politeness
        (r"^(?:can you |do you )?see (?:me|us)(?= *$| (?:now|right now|here))"),
        (r"look at (?:me|us|this|my hands?)(?= *$| (?:now|and|with|through))"),
        (format!("(?:look|see) (?:through|with|from) {EYES}")),
        (format!("use {EYES}")),
        (format!("in front of {EYES}")),
        (r"what (?:am i|im|i am) holding"),
        (r"what(?: ?s| is) (?:this )?in my hands?"),
        (r"^(?:please )?(?:recogni[sz]e|identify) (?:this|it|what i am holding)(?: thing)?(?= *$| (?:now|please|for me))"),
        (r"^what(?: ?s| is) this thing(?= *$| (?:here|now|i am holding))"),
    ]
);

const PLACE: &str = "(?:here|there|in (?:the|my|this) room|in front of (?:you|the camera)|behind me|with me|around me)";
const FROM_JARVIS: &str = "(?: (?:to|from) (?:you|the camera|the pc|the computer))?";
rules!(
    PEOPLE,
    [
        (format!("how many (?:people|persons) (?:(?:do|can) you see(?: {PLACE})?|(?:are|is) (?:there )?{PLACE}){NOW}")),
        (format!("(?:is|are) (?:there )?(?:anyone|anybody|someone|somebody)(?: else)? {PLACE}{NOW}")),
        (format!("where am i(?: (?:sitting|standing|in the picture))?{NOW}")),
        (format!("am i (?:too )?(?:near|close|far)(?: (?:or|and) (?:near|close|far))?(?: away)?{FROM_JARVIS}{NOW}")),
        (format!("how (?:near|close|far)(?: away)? am i{FROM_JARVIS}{NOW}")),
    ]
);

/// Things in a room that the camera model knows, as people call them. Not all
/// 80: "where is the train" is no question for a camera.
#[rustfmt::skip]
const THINGS: &[(&str, &[&str])] = &[
    ("cat", &["cat"]), ("dog", &["dog"]), ("bird", &["bird"]), ("backpack", &["backpack"]), ("umbrella", &["umbrella"]),
    ("handbag", &["handbag"]), ("tie", &["tie"]), ("suitcase", &["suitcase"]), ("baseball bat", &["baseball bat"]),
    ("tennis racket", &["tennis racket"]), ("skateboard", &["skateboard"]), ("bottle", &["bottle"]),
    ("wine glass", &["wine glass"]), ("cup", &["cup"]), ("fork", &["fork"]), ("knife", &["knife"]), ("spoon", &["spoon"]),
    ("bowl", &["bowl"]), ("banana", &["banana"]), ("apple", &["apple"]), ("sandwich", &["sandwich"]), ("orange", &["orange"]),
    ("carrot", &["carrot"]), ("pizza", &["pizza"]), ("donut", &["donut"]), ("cake", &["cake"]), ("chair", &["chair"]),
    ("couch", &["couch"]), ("potted plant", &["potted plant"]), ("bed", &["bed"]), ("tv", &["tv"]), ("laptop", &["laptop"]),
    ("mouse", &["mouse"]), ("remote", &["remote"]), ("keyboard", &["keyboard"]), ("cell phone", &["cell phone"]),
    ("book", &["book"]), ("clock", &["clock"]), ("vase", &["vase"]), ("scissors", &["scissors"]),
    ("teddy bear", &["teddy bear"]), ("hair drier", &["hair drier"]), ("toothbrush", &["toothbrush"]),
    ("water bottle", &["bottle"]), ("mug", &["cup"]), ("glass", &["wine glass", "cup"]), ("ball", &["sports ball"]),
    ("bag", &["backpack", "handbag", "suitcase"]), ("school bag", &["backpack"]), ("purse", &["handbag"]),
    ("sofa", &["couch"]), ("plant", &["potted plant"]), ("television", &["tv"]), ("computer mouse", &["mouse"]),
    ("remote control", &["remote"]), ("tv remote", &["remote"]), ("phone", &["cell phone"]), ("mobile", &["cell phone"]),
    ("mobile phone", &["cell phone"]), ("smartphone", &["cell phone"]), ("teddy", &["teddy bear"]),
    ("hair dryer", &["hair drier"]),
];
static THING_RULES: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    // The longest first: "computer mouse" before "mouse".
    let mut names: Vec<&str> = THINGS.iter().map(|(name, _)| *name).collect();
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    let thing = format!("(?:my|the) ({})", names.join("|"));
    [
        format!("where(?: ?s| is| are| did i (?:put|leave)) {thing}"),
        format!("where {thing} (?:is|are)"),
        format!("(?:(?:can|do) you )?see {thing}"),
    ]
    .map(|w| {
        Pattern::fixed(
            &format!(
                "^(?:(?:hey |ok )?jarvis )?(?:please )?(?:tell me )?{w}(?: (?:now|right now|here|anywhere|please))?$"
            ),
            "",
        )
    })
    .into()
});
pattern!(
    NOT_LOOK,
    r"\b(?:dont|don ?t|do not|never|not|stop|screen|display|monitor|desktop|page|website|tabs?|window|code|file|folder|document)\b"
);

fn clean(input: &str) -> String {
    let t = replaced!(&normal(input), r"[?!.,'’]+", "g", " ");
    trim(&replaced!(&t, r"\s+", "g", " ")).to_owned()
}

/// What the owner asks the camera for; `None`: this is no question for it.
pub fn look(input: &str) -> Option<Look> {
    let t = clean(input);
    if NOT_LOOK.hits(&t) {
        return None;
    }
    if let Some(hit) = THING_RULES.iter().find_map(|rule| rule.find(&t)) {
        let (said, kinds) = THINGS.iter().find(|(name, _)| *name == hit.text(1))?;
        return Some(Look::Thing { said, kinds });
    }
    if any(&PEOPLE, &t) {
        return Some(Look::People);
    }
    if !any(&LOOK, &t) {
        return None;
    }
    let held = hits!(
        r"\bhold|\bhands?\b|\b(?:recogni[sz]e|identify)\b|\bthis thing\b|\blook at this\b",
        &t
    );
    Some(if held { Look::Held } else { Look::See })
}

const PICTURE: &str = "(?:picture|photo|photograph|pic|selfie)";
const OF_ME: &str = " of (?:me|mine|myself|us)";
pattern!(
    /// "Take my picture". "Click a picture" is said too; "click the picture" is a button on a page.
    PHOTO,
    format!(
        r"\b(?:(?:take|capture|snap) (?:(?:a|an|one|my|our|the|another) )?{PICTURE}(?:{OF_ME})?|click (?:(?:a|my|our) )?{PICTURE}{OF_ME}|click a {PICTURE})(?= *$| (?:now|right now|please|again|and|then|with (?:the|my|your) (?:camera|webcam))\b)"
    )
);
pattern!(
    /// "How do I take a picture", "remind me to take a photo": no photo now.
    NOT_NOW,
    r"\b(?:how|why|when|who|should|did|would|if|after|before|later|tomorrow|remind|remember|learn|can i|could i|may i)\b"
);

/// Whether the owner asks for a photo that is kept.
pub fn asks_for_photo(input: &str) -> bool {
    let t = clean(input);
    PHOTO.hits(&t) && !NOT_LOOK.hits(&t) && !NOT_NOW.hits(&t)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Face {
    Learn,
    Who,
    Forget,
}

/// Whole sentences only: a face is learned or deleted for these words alone.
fn whole(words: &str) -> Pattern {
    Pattern::fixed(
        &format!(
            "^(?:(?:hey |ok )?jarvis )?(?:please )?(?:(?:can|could|will) you )?(?:please )?(?:{words})(?: (?:now|again|please|jarvis))*$"
        ),
        "",
    )
}

const FACE: &str = "my face(?: data)?";
static LEARN: LazyLock<Pattern> = LazyLock::new(|| {
    whole(&format!(
        "(?:learn|remember|memori[sz]e|register|save|store|scan|add) {FACE}|(?:learn|remember) (?:how|what) i look(?: like)?|learn to (?:recogni[sz]e|know) (?:me|{FACE})"
    ))
});
static FORGET: LazyLock<Pattern> = LazyLock::new(|| {
    whole(&format!(
        "(?:forget|delete|remove|erase|clear) (?:{FACE}|(?:how|what) i look(?: like)?)"
    ))
});
static WHO: LazyLock<Pattern> = LazyLock::new(|| {
    whole(&format!(
        "(?:do you )?recogni[sz]e (?:me|{FACE})|do you know {FACE}|(?:check|look at) {FACE}|is (?:it|this|that) me|who do you see|who(?: is|s) (?:there )?in front of you"
    ))
});
/// Also questions for the memory or for one look. They go to the camera only when it knows a face.
static WHO_WHEN_KNOWN: LazyLock<Pattern> = LazyLock::new(|| {
    whole(
        "(?:tell me )?who (?:am i|i am)|do you know (?:me|who i am)|who is in front of (?:the|my|your) (?:camera|webcam)",
    )
});

/// What the owner wants with their face. `known`: the camera knows it already.
pub fn face(input: &str, known: bool) -> Option<Face> {
    let t = clean(input);
    if LEARN.hits(&t) {
        Some(Face::Learn)
    } else if FORGET.hits(&t) {
        Some(Face::Forget)
    } else {
        (WHO.hits(&t) || (known && WHO_WHEN_KNOWN.hits(&t))).then_some(Face::Who)
    }
}
