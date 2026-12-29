//! What the self-aware layer concluded about JARVIS (`interface/mind`), as
//! JARVIS says it (`core/selfPicture.ts`).

use jarvis_mind::facts::{PartId, Picture, Standing};

pub fn part_name(id: PartId) -> &'static str {
    match id {
        PartId::WakeWord => "wake word",
        PartId::Hearing => "hearing",
        PartId::Voice => "voice",
        PartId::LanguageModel => "language model",
    }
}

pub fn standing(standing: Standing) -> &'static str {
    match standing {
        Standing::Works => "works",
        Standing::WorkedBefore => "worked before",
        Standing::Fails => "fails",
        Standing::Blocked => "blocked",
        Standing::Off => "off",
        Standing::NeverTried => "never tried",
    }
}

/// The tools that fail now.
pub fn failing(picture: &Picture) -> Vec<&str> {
    let tools = picture.tools.iter().filter(|tool| tool.standing == Standing::Fails);
    tools.map(|tool| tool.name.as_str()).collect()
}

/// "a", "a and b", "a, b and c".
pub fn and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// Up to three names as they are said, and how many more.
pub fn say(names: &[&str]) -> String {
    let mut said: Vec<String> = names.iter().take(3).map(|name| name.replace('_', " ")).collect();
    if names.len() > 3 {
        said.push(format!("{} more", names.len() - 3));
    }
    and(&said)
}

/// "Of my 86 tools, 9 have worked, 1 fails (web search) and 76 were not tried yet."
pub fn sentence(picture: &Picture) -> String {
    let count = |which: &[Standing]| {
        let tools = picture.tools.iter().filter(|tool| which.contains(&tool.standing));
        tools.count()
    };
    if picture.tools.is_empty() {
        return String::new();
    }
    let worked = count(&[Standing::Works, Standing::WorkedBefore]);
    let mut parts = vec![format!("{worked} {} worked", if worked == 1 { "has" } else { "have" })];
    let failing = failing(picture);
    if !failing.is_empty() {
        let fail = if failing.len() == 1 { "fails" } else { "fail" };
        parts.push(format!("{} {fail} ({})", failing.len(), say(&failing)));
    }
    match count(&[Standing::NeverTried]) {
        0 => {}
        1 => parts.push("1 was not tried yet".into()),
        n => parts.push(format!("{n} were not tried yet")),
    }
    match count(&[Standing::Off, Standing::Blocked]) {
        0 => {}
        n => parts.push(format!("{n} cannot run on this computer")),
    }
    format!("Of my {} tools, {}.", picture.tools.len(), and(&parts))
}
