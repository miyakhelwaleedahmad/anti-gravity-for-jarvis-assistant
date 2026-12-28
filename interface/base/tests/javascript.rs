//! Small things where languages differ. Each expected answer is V8's.

use jarvis_base::numbers::{number, trim};
use jarvis_base::pattern::Pattern;
use jarvis_base::secrets::redaction;

fn groups(rule: &str, text: &str) -> Vec<Option<String>> {
    let hit = Pattern::fixed(rule, "").find(text).expect("a hit");
    (0..=hit.groups()).map(|n| hit.group(n).map(str::to_owned)).collect()
}

fn some(parts: &[&str]) -> Vec<Option<String>> {
    parts.iter().map(|p| (*p != "-").then(|| (*p).to_owned())).collect()
}

#[test]
fn a_repetition_that_starts_again_forgets_its_groups() {
    assert_eq!(groups("(?:(a)|b)*", "ab"), some(&["ab", "-"]));
    assert_eq!(
        groups("(z)((a+)?(b+)?(c))*", "zaacbbbcac"),
        some(&["zaacbbbcac", "z", "ac", "a", "-", "c"])
    );
}

#[test]
fn an_empty_round_ends_a_repetition() {
    assert_eq!(groups("(a*)*", "b"), some(&["", "-"]));
    assert_eq!(groups("(?:a?){2,}b", "b"), some(&["b"]));
}

#[test]
fn looking_around_keeps_groups_only_where_javascript_does() {
    assert_eq!(groups("(?!(a))b", "b"), some(&["b", "-"]));
    // Behind, the last group takes first.
    assert_eq!(groups(r"(?<=(\d+)(\d+))$", "1053"), some(&["", "1", "053"]));
}

#[test]
fn replacing_and_splitting() {
    let replace = |rule, flags, text, with| Pattern::fixed(rule, flags).replace(text, with);
    assert_eq!(
        replace(r"(\d)(x)?", "g", "a1b22", "<$1|$2|$&|$$|$3|$01>"),
        "a<1||1|$|$3|1>b<2||2|$|$3|2><2||2|$|$3|2>"
    );
    assert_eq!(replace("x", "i", "aXbX", "-"), "a-bX");
    assert_eq!(replace("x*", "g", "abc", "-"), "-a-b-c-");

    let split = |rule, text| {
        Pattern::fixed(rule, "")
            .split(text)
            .iter()
            .map(|p| p.map(str::to_owned))
            .collect::<Vec<_>>()
    };
    assert_eq!(split(r",\s*", "a, b,c"), some(&["a", "b", "c"]));
    assert_eq!(split("(?:)", "abc"), some(&["a", "b", "c"]));
    assert_eq!(split(r"(\d)|(x)", "a1b"), some(&["a", "1", "-", "b"]));
    assert_eq!((split("x", ""), split("x*", "")), (some(&[""]), vec![]));
    assert_eq!(split(r"<(\/)?([^>]+)>", "A<B>b"), some(&["A", "-", "B", "b"]));
    assert_eq!(split(r"\s+", " a b "), some(&["", "a", "b", ""]));
    assert_eq!(split("b*", "ab"), some(&["a", ""]));
}

#[test]
fn white_space_around_a_number() {
    assert!(number("\u{85} 1").is_nan());
    assert_eq!((number("\u{feff}1"), trim("\u{85}a\u{feff}")), (1.0, "\u{85}a"));
}

#[test]
fn a_rule_that_makes_no_sense_is_refused_with_the_reason() {
    for (rule, flags) in [
        ("(a", ""),
        ("a)", ""),
        ("[a", ""),
        ("*", ""),
        (r"(a)\1", ""),
        (r"\p{Klingon}", "u"),
        ("a", "y"),
    ] {
        assert!(Pattern::new(rule, flags).is_err(), "/{rule}/{flags}");
    }
}

#[test]
fn no_text_makes_a_rule_hang() {
    let start = std::time::Instant::now();
    assert!(!Pattern::fixed("^(?:a+)+$", "").hits(&("a".repeat(5_000) + "b")));
    assert!(!Pattern::fixed(r"(?:\w+\s?)*;", "").hits(&"word ".repeat(1_000)));
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

#[test]
fn a_key_is_found_on_every_line() {
    assert_eq!(redaction("A=1\nMY_KEY=abc\nB=2\nX_SECRET= y z").count, 2);
}
