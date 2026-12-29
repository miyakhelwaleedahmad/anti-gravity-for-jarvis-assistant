//! How much two short texts have in common (`core/agents/similarity.ts`): the
//! words that say something, without their order.

use std::collections::BTreeSet;

use jarvis_base::replaced;

const SAYS_NOTHING: &str = " a an the and or of to for in on at by with from about is are be it its this that these \
                            those please jarvis me my find get give show tell what which how all any some ";

/// Small letters, no signs, and an address without what follows its path.
pub fn plain(text: &str) -> String {
    let text = text.to_lowercase();
    let text = replaced!(&text, r"(https?://[^\s?#]*)\S*", "g", "$1");
    let text = replaced!(&text, r"(https?://\S*?)/+(\s|$)", "g", "$1$2");
    let text = replaced!(&text, r"[^a-z0-9:/._\- ]+", "g", " ");
    replaced!(&text, r"\s+", "g", " ").trim().to_owned()
}

/// Numbers count, also of one digit: "level 2" and "level 3" are two things.
pub fn words(text: &str) -> BTreeSet<String> {
    plain(text)
        .split(' ')
        .filter(|word| word.len() > 1 || word.bytes().any(|sign| sign.is_ascii_digit()))
        .filter(|word| !SAYS_NOTHING.contains(&format!(" {word} ")))
        .map(|word| {
            let one = word.strip_suffix('s').filter(|_| word.len() > 4);
            one.unwrap_or(word).to_owned()
        })
        .collect()
}

/// 0: nothing in common. 1: the same words.
#[allow(clippy::cast_precision_loss)]
pub fn alike(a: &str, b: &str) -> f64 {
    if plain(a) == plain(b) {
        return 1.0;
    }
    let (a, b) = (words(a), words(b));
    let shared = a.intersection(&b).count();
    if shared == 0 {
        return 0.0;
    }
    shared as f64 / (a.len() + b.len() - shared) as f64
}
