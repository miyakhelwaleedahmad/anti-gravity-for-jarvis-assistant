//! Text as the voice says it (`core/spokenText.ts`): without markdown, at most
//! three sentences, an address as its site. A reply is spoken while it still
//! arrives, and only what can no longer change.

use jarvis_base::pattern::Hit;
use jarvis_base::{found, hits, pattern, replaced};

pub const MOST_SENTENCES: usize = 3;
pub const CONSOLE_NOTE: &str = "I have printed the full details to the console, sir.";

pattern!(
    /// "1. ", "- ", "• ", "## ", "> " at the start of a line.
    LINE_MARK,
    r"^\s*(?:#{1,6}|>|[-*+•]|\d{1,3}[.)])\s+"
);

/// Without the model's thinking, also when its end is not here yet.
fn without_thinking(text: &str) -> String {
    let text = replaced!(text, r"<think>[\s\S]*?<\/think>", "g", "");
    replaced!(&text, r"<think>[\s\S]*", "", "")
}

/// Without JARVIS's own wrapper for text from outside: a model copied it, made
/// up a result inside, and that was spoken.
pub fn without_wrapper(text: &str) -> String {
    let text = replaced!(
        text,
        r"<untrusted[_ ]context\b[^>]*>[\s\S]*?<\/untrusted[_ ]context\s*>",
        "gi",
        ""
    );
    let text = replaced!(&text, r"<untrusted[_ ]context\b[\s\S]*$", "i", "");
    replaced!(&text, r"<\/untrusted[_ ]context\s*>", "gi", "")
}

/// The part of a reply still arriving that is surely no tag: "<", "<thi" and
/// "</untru" at its end wait for the rest.
fn sure_part(text: &str) -> &str {
    let Some(hit) = found!(r"<\/?[a-z_ ]*$", "i", text) else {
        return text;
    };
    let begun = hit.all().to_lowercase().replace(' ', "_").replace("</", "<");
    let is_tag = "<untrusted_context".starts_with(&begun) || "<think".starts_with(&begun);
    if is_tag { &text[..hit.start()] } else { text }
}

/// Without markdown; a list is read as one sentence for each line.
pub fn plain(text: &str) -> String {
    let text = without_wrapper(&without_thinking(text));
    let line = |line: &str| {
        let line = LINE_MARK.replace(line, "");
        let line = replaced!(&line, r"!?\[([^\]]+)\]\([^)]+\)", "g", "$1");
        replaced!(&line, r"```[\w-]*|\*\*|__|[*`~]", "g", "").trim().to_owned()
    };
    let lines: Vec<String> = text.lines().map(line).filter(|line| !line.is_empty()).collect();
    let mut whole = String::new();
    for (i, line) in lines.iter().enumerate() {
        whole.push_str(line);
        if i + 1 < lines.len() {
            whole.push_str(if hits!("[.!?:;,]$", line) { " " } else { ". " });
        }
    }
    replaced!(&whole, r"\s{2,}", "g", " ").trim().to_owned()
}

/// A reply still arriving: whole lines lose their marks and end as sentences.
/// What this gives for a longer text always begins with what it gave before.
fn arriving(text: &str) -> String {
    pattern!(MAYBE_MARK, r"^\s*(?:#{1,6}|>|[-*+•]|\d{1,3}[.)]?)?$");
    let line = |line: &str| {
        let line = LINE_MARK.replace(line, "");
        replaced!(&line, "[*`~]", "g", "").trim_end().to_owned()
    };
    let (whole, open) = text
        .rsplit_once('\n')
        .map_or((None, text), |(whole, open)| (Some(whole), open));
    let mut ready = String::new();
    for line in whole.into_iter().flat_map(|whole| whole.split('\n')).map(line) {
        if line.trim().is_empty() || MAYBE_MARK.hits(&line) {
            continue;
        }
        ready.push_str(&line);
        ready.push_str(if hits!("[.!?:;,]$", &line) { "\n" } else { ".\n" });
    }
    if !MAYBE_MARK.hits(open) {
        ready.push_str(&line(open));
    }
    ready
}

/// A text cut behind ".", "!" and "?".
fn sentences(text: &str) -> Vec<String> {
    pattern!(BETWEEN, r"(?<=[.!?])\s+");
    BETWEEN
        .split(text)
        .into_iter()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

/// A streamed reply, spoken in pieces of a sentence or more. The whole of it is
/// printed; three sentences are spoken, or as many as the owner asked for.
pub struct Speaker<Say, Print> {
    say: Say,
    print: Print,
    full: String,
    /// So much of the text was printed, and so much was taken for speaking.
    printed: usize,
    taken: usize,
    waiting: String,
    left: usize,
    cut: bool,
}

impl<Say: FnMut(&str), Print: FnMut(&str)> Speaker<Say, Print> {
    pub fn new(most_sentences: usize, say: Say, print: Print) -> Self {
        Self {
            say,
            print,
            full: String::new(),
            printed: 0,
            taken: 0,
            waiting: String::new(),
            left: most_sentences,
            cut: false,
        }
    }

    pub fn push(&mut self, piece: &str) {
        self.full.push_str(piece);
        self.go_on(false);
    }

    fn go_on(&mut self, is_whole: bool) {
        // A tag that is still arriving is not known as one yet.
        let sure = if is_whole {
            self.full.as_str()
        } else {
            sure_part(&self.full)
        };
        let shown = without_wrapper(&without_thinking(sure));
        let shown = shown.trim_start();
        if let Some(new) = shown.get(self.printed..).filter(|new| !new.is_empty()) {
            (self.print)(new);
            self.printed = shown.len();
        }
        let ready = arriving(shown);
        let Some(new) = ready.get(self.taken..).filter(|new| !new.is_empty()) else {
            return;
        };
        self.waiting.push_str(new);
        self.taken = ready.len();
        if !hits!(r"[.!?\n]\s", &self.waiting) {
            return;
        }
        pattern!(ENDS, r"(?<=[.!?\n])\s+");
        let mut parts: Vec<String> = ENDS
            .split(&self.waiting)
            .into_iter()
            .flatten()
            .map(str::to_owned)
            .collect();
        let open = parts.pop().unwrap_or_default();
        let only = parts.len() == 1;
        let mut together = String::new();
        for part in parts {
            together.push_str(&part);
            together.push(' ');
            // Very short ones are said with the next: it sounds better.
            if only || jarvis_base::text::length(&together) > 25 {
                self.speak(together.trim());
                together.clear();
            }
        }
        self.waiting = together + &open;
    }

    /// The reply is over.
    pub fn end(mut self) {
        self.go_on(true);
        let rest = std::mem::take(&mut self.waiting);
        if !rest.trim().is_empty() {
            self.speak(rest.trim());
        }
        if self.cut {
            (self.say)(CONSOLE_NOTE);
        }
    }

    fn speak(&mut self, text: &str) {
        let sentences = sentences(text);
        let kept = &sentences[..sentences.len().min(self.left)];
        self.cut |= kept.len() < sentences.len();
        self.left -= kept.len();
        if !kept.is_empty() {
            (self.say)(&kept.join(" "));
        }
    }
}

/// Signs behind an address that belong to the sentence.
fn tail(text: &str) -> &str {
    found!(r"[.,!?;:)\]]+$", text).map_or("", |hit| hit.all())
}

fn site(host: &str) -> String {
    replaced!(host, r"^www\.", "i", "").to_lowercase()
}

/// `text` with every hit of a rule put in another form.
fn each<'t>(text: &'t str, hits: impl Iterator<Item = Hit<'t>>, with: impl Fn(&Hit<'t>) -> String) -> String {
    let (mut out, mut from) = (String::new(), 0);
    for hit in hits {
        out.push_str(&text[from..hit.start()]);
        out.push_str(&with(&hit));
        from = hit.start() + hit.all().len();
    }
    out + &text[from..]
}

/// A whole text as it is spoken; empty when there is nothing to say.
pub fn spoken(text: &str, most_sentences: usize) -> String {
    pattern!(ADDRESS, r#"\b(?:https?:\/\/|www\.)[^\s<>"']+"#, "gi");
    // Without "https" only with a port or a path behind it, so that
    // "github.com" and "notes.txt" stay; not inside a path or an e-mail address.
    pattern!(
        HOST,
        r#"(?<![\w./\\@:-])(localhost|\d{1,3}(?:\.\d{1,3}){3}|[a-z0-9-]+(?:\.[a-z0-9-]+)*\.[a-z]{2,})((?::\d{1,5})?(?:[/?#][^\s<>"']*)?)"#,
        "gi"
    );
    let text = plain(text);
    let text = each(&text, ADDRESS.all(&text), |hit| {
        let tail = tail(hit.all());
        let address = hit.all().strip_suffix(tail).unwrap_or(hit.all());
        let address = replaced!(address, r"^https?:\/\/", "i", "");
        let host = address.split(['/', '?', '#']).next().unwrap_or("");
        let host = site(&replaced!(host, r":\d+$", "", ""));
        if host.is_empty() {
            hit.all().to_owned()
        } else {
            host + tail
        }
    });
    let text = each(&text, HOST.all(&text), |hit| {
        let tail = tail(hit.text(2));
        if hit.text(2).len() == tail.len() {
            hit.all().to_owned()
        } else {
            site(hit.text(1)) + tail
        }
    });
    // "search_memory" is said as two words.
    let text = replaced!(&text, r"(\w)_(?=\w)", "g", "$1 ");
    let text = replaced!(&text, "[*_`#~]", "g", "");
    let text = replaced!(&text, r"-\s+", "g", "");
    let text = text.trim();
    pattern!(BETWEEN, r"(?<=[.!?])\s+");
    let sentences: Vec<&str> = BETWEEN.split(text).into_iter().flatten().collect();
    if sentences.len() > most_sentences {
        return format!("{} {CONSOLE_NOTE}", sentences[..most_sentences].join(" "));
    }
    text.to_owned()
}
