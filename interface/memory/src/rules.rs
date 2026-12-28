//! When a new fact takes the place of an old one, and how well a fact answers a
//! question (`memory/factRules.ts`). Rules, and no model.

use std::collections::HashSet;

use jarvis_base::text::length;
use jarvis_base::{hits, pattern, replaced};
use serde::Serialize;

use crate::polarity::are_opposite;

/// Something one has only one of at a time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct One {
    pub who: String,
    pub slot: String,
    pub value: String,
}

pattern!(
    RELATION,
    r"\b((?:lives?|living|resides?|moved|stays?)(?: now)? (?:in|at|to)|is (?:named|called)|name is|has name|(?:was |is )?born (?:on|in)|birthday is|has birthday(?: on)?|date of birth is|age is|has age|is aged|(?:studies|studying|study) at|favou?rite [a-z ]{2,30} is|has favou?rite [a-z]{2,20})\b"
);
pattern!(
    /// "User FAVORITE_COLOR blue", as the memory tool writes it.
    STORED,
    r"^(\S.*?) ([A-Z]{2,}(?:_[A-Z]+)*) (\S.*)$"
);

fn plain(text: &str) -> String {
    let text = replaced!(&text.replace('_', " "), r"['’]s\b", "g", "");
    let text = replaced!(&text, r"[^\p{L}\p{N}\s-]", "gu", " ");
    replaced!(&text, r"\s+", "g", " ").trim().to_lowercase()
}

fn who(text: &str) -> String {
    let text = plain(text);
    if hits!(r"^(?:the )?(?:user|owner|i|my|me|sir)?$", &text) {
        "owner".into()
    } else {
        text
    }
}

/// "Favourite colour" and "favorite color" are one thing.
fn spelled(text: &str) -> String {
    text.replace("favourite", "favorite")
        .replace("colour", "color")
        .trim()
        .to_owned()
}

/// Born in a place and in a year are two things; living in a city and at an
/// address, too.
fn slot(name: &str, relation: &str, value: &str) -> String {
    match name {
        "born in" if hits!(r"\d", value) => "birth year",
        "born in" => "birthplace",
        "home" if relation.ends_with(" at") => "address",
        name => name,
    }
    .to_owned()
}

/// The value the memory tool wrote in capitals.
fn stored(fact: &str) -> Option<One> {
    let hit = STORED.find(fact.trim())?;
    let relation = spelled(&hit.text(2).to_lowercase().replace('_', " "));
    let relation = replaced!(&relation, r"^(?:has|is|was) (?:an? |the )?", "", "");
    let relation = replaced!(&relation, " is$", "", "");
    let value = plain(hit.text(3));
    let name = if hits!("^favorite [a-z ]{2,30}$", &relation) {
        relation.as_str()
    } else if hits!(
        "^(?:(?:lives?|living|resides?|moved|stays?|located|home) (?:in|at|to)|home|home city|city|current city)$",
        &relation
    ) {
        "home"
    } else if hits!("^(?:name|named|called|full name)$", &relation) {
        "name"
    } else if relation == "born in" {
        "born in"
    } else if hits!("^(?:birthday|birthday on|born on|date of birth|birth date)$", &relation) {
        "birthday"
    } else if hits!("^(?:age|aged)$", &relation) {
        "age"
    } else if hits!("^(?:(?:studies|study|studying) at|university)$", &relation) {
        "study"
    } else {
        return None;
    };
    (!value.is_empty()).then(|| One {
        who: who(hit.text(1)),
        slot: slot(name, &relation, &value),
        value,
    })
}

/// "User LIVES_IN Lahore": the owner's home is lahore. `None`: one can have
/// more than one of it, or it is a wish or long ago.
pub fn one(fact: &str) -> Option<One> {
    let text = plain(fact);
    if hits!(
        r"\b(?:not|never|used to|no longer|want|wants|would|will|before|formerly)\b",
        &text
    ) {
        return None;
    }
    if let Some(one) = stored(fact) {
        return Some(one);
    }
    let hit = RELATION.find(&text)?;
    let relation = hit.text(1);
    let value = text[hit.start() + relation.len()..].trim().to_owned();
    if value.is_empty() {
        return None;
    }
    let name = if hits!(
        "^(?:lives?|living|resides?|moved|stays?)(?: now)? (?:in|at|to)$",
        relation
    ) {
        "home"
    } else if hits!("^(?:is (?:named|called)|name is|is my name|has name)$", relation) {
        "name"
    } else if hits!("^(?:was |is )?born in$", relation) {
        "born in"
    } else if hits!(
        "^(?:(?:was |is )?born on|birthday is|has birthday(?: on)?|date of birth is)$",
        relation
    ) {
        "birthday"
    } else if hits!("^(?:age is|has age|is aged)$", relation) {
        "age"
    } else if hits!("^(?:studies|studying|study) at$", relation) {
        "study"
    } else {
        "favourite"
    };
    let slot = if name == "favourite" {
        let what = replaced!(relation, "^has |favou?rite| is$", "g", "");
        spelled(&format!("favorite {}", what.trim()))
    } else {
        slot(name, relation, &value)
    };
    Some(One {
        who: who(&text[..hit.start()]),
        slot,
        value,
    })
}

/// Why `newer` takes the place of `older`; `None` when both can be true.
pub fn changes(newer: &str, older: &str) -> Option<String> {
    if are_opposite(newer, older) {
        return Some("opposite of a newer fact about the same subject".into());
    }
    let (new, old) = (one(newer)?, one(older)?);
    if new.who != old.who || new.slot != old.slot || new.value == old.value {
        return None;
    }
    // "Lahore" and "Lahore, Pakistan" are one place, said more exactly.
    let (a, b) = (format!(" {} ", new.value), format!(" {} ", old.value));
    (!a.contains(&b) && !b.contains(&a)).then(|| format!("a newer {}", new.slot))
}

// ── A question ───────────────────────────────────────────────────────────────

/// Words of a question that do not say what it is about.
const ASKING: &str = " a an the and or of to in on at by for with from is are was were be been am do does did have has \
    had can could will would shall should may might must i me my mine you your yours he she it we they his her its our \
    their this that these those what which who whom whose where when why how much many please jarvis sir tell know \
    remember about say said again now today really just also there here user owner any some ";
/// Words that ask for the same thing.
const SAME: [&str; 16] = [
    " like love enjoy prefer favourite favorite fan ",
    " dislike hate ",
    " live home reside city town address stay move ",
    " work job employ company employer profession ",
    " study university college school student ",
    " born birthday birth ",
    " age old year ",
    " name call ",
    " wife husband spouse married marry ",
    " brother sister sibling ",
    " car vehicle drive ",
    " eat food diet vegetarian vegan meal dish ",
    " colour color ",
    " phone mobile ",
    " project build develop ",
    " allergy allergic ",
];
/// A question about one of them is not answered by a fact about somebody else.
const PEOPLE: &str = " father dad mother mom mum parent brother sister sibling wife husband spouse son daughter child \
    children kid uncle aunt cousin friend boss teacher neighbour neighbor doctor dentist ";
/// A word that asks for the same thing counts a little less than the word itself.
const SAME_THING: f64 = 0.9;
/// Below this the index found only the nearest text, and no answer.
const LEAST_NEAR: f64 = 0.35;
/// Below this too few of the words that were asked for are in the fact.
const LEAST_FIT: f64 = 0.34;

fn group(word: &str) -> Option<usize> {
    let word = format!(" {word} ");
    SAME.iter().position(|group| group.contains(&word))
}

fn stem(word: &str) -> String {
    if group(word).is_some() {
        return word.to_owned();
    }
    for (end, put) in [
        ("ies", "y"),
        ("ying", "y"),
        ("ing", ""),
        ("ing", "e"),
        ("ied", "y"),
        ("ed", ""),
        ("ed", "e"),
        ("es", ""),
        ("s", ""),
    ] {
        if let Some(begin) = word.strip_suffix(end).filter(|begin| length(begin) >= 2) {
            let stem = format!("{begin}{put}");
            if group(&stem).is_some() {
                return stem;
            }
        }
    }
    if length(word) > 4 {
        replaced!(word, "(?:ing|ed|es|s)$", "", "")
    } else {
        replaced!(word, "s$", "", "")
    }
}

/// What a text is about: each word once, with the group it belongs to.
pub fn subjects(text: &str) -> Vec<(String, Option<usize>)> {
    let mut subjects: Vec<(String, Option<usize>)> = Vec::new();
    for word in plain(text).split(' ') {
        if length(word) < 2 || ASKING.contains(&format!(" {word} ")) {
            continue;
        }
        let stem = stem(word);
        if !subjects.iter().any(|(known, _)| *known == stem) {
            let group = group(&stem);
            subjects.push((stem, group));
        }
    }
    subjects
}

/// How much of what is asked for is in the fact, 0 to 1. A question about
/// nothing in particular fits everything.
pub fn fits(question: &str, fact: &str) -> f64 {
    let asked = subjects(question);
    if asked.is_empty() {
        return 0.5;
    }
    let has = subjects(fact);
    let groups: HashSet<usize> = has.iter().filter_map(|(_, group)| *group).collect();
    let mut found = 0.0;
    for (word, group) in &asked {
        if has.iter().any(|(known, _)| known == word) {
            found += 1.0;
        } else if group.is_some_and(|group| groups.contains(&group)) {
            found += SAME_THING;
        } else if PEOPLE.contains(&format!(" {word} ")) {
            return 0.0;
        }
    }
    found / asked.len() as f64
}

/// How much of the question must be in a fact. A bare list of words ("vegetarian
/// cricket") may be answered by a fact about one of them.
pub fn least_fit(question: &str) -> f64 {
    let is_list = !plain(question)
        .split(' ')
        .any(|word| ASKING.contains(&format!(" {word} ")));
    if is_list {
        LEAST_FIT.min(1.0 / subjects(question).len().max(1) as f64)
    } else {
        LEAST_FIT
    }
}

/// A fact as the order needs to know it.
pub struct Candidate<'f, F> {
    pub fact: &'f F,
    pub text: &'f str,
    /// How near its meaning is, from the index; 0 when that is not known.
    pub near: f64,
    /// 1 to 10.
    pub importance: f64,
    /// When it was used last, in milliseconds since 1970.
    pub used: i64,
    pub from_owner: bool,
}

/// Those that answer the question, the best first, with their points.
pub fn rank<'f, F>(question: &str, candidates: Vec<Candidate<'f, F>>, now: i64) -> Vec<(&'f F, f64)> {
    let least = least_fit(question);
    let mut ranked: Vec<(&F, f64)> = candidates
        .into_iter()
        .filter_map(|c| {
            let words = fits(question, c.text);
            if c.near < LEAST_NEAR && words < least {
                return None;
            }
            let days = (now - c.used) as f64 / 86_400_000.0;
            let small = 0.02 * (c.importance / 10.0).min(1.0)
                + 0.02 * (1.0 - days / 30.0).max(0.0)
                + if c.from_owner { 0.05 } else { 0.0 };
            Some((c.fact, c.near.max(words) + small))
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    ranked
}
