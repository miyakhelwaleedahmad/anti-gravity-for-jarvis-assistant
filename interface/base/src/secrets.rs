//! Keys and passwords in a text are replaced by a mark that names their kind,
//! e.g. `[REDACTED:github-token]`, wherever text leaves JARVIS's hands: logs,
//! questions, what a tool gives to a model, memory. The rules are those of
//! `security/redactor.ts`, held against `tests/recordings/secrets.jsonl`. They
//! know the shapes of real keys and no real key.

use std::sync::LazyLock;

use serde_json::Value;

use crate::pattern::Pattern;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Redaction {
    pub text: String,
    /// How many places were replaced.
    pub count: usize,
    /// The kinds found, each once, in the order they were found.
    pub kinds: Vec<&'static str>,
}

struct Rule {
    kind: &'static str,
    pattern: Pattern,
    /// What stays in front of the mark: the first group.
    keep: bool,
    quote: &'static str,
}

const NAMES: &str = "(?:password|passwd|pwd|secret|token|api[_-]?key|access[_-]?key|client[_-]?secret|auth[_-]?token)";

/// The order matters: whole blocks and known shapes first, so that `name = value`
/// does not cut a key in half.
static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let field = format!("[A-Za-z0-9_-]{{0,40}}?{NAMES}(?:[_-][A-Za-z0-9]{{1,20}}){{0,3}}");
    let rule = |kind, pattern: &str, flags, keep, quote| Rule {
        kind,
        pattern: Pattern::fixed(pattern, flags),
        keep,
        quote,
    };
    vec![
        rule(
            "private-key",
            r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)",
            "g",
            false,
            "",
        ),
        rule("google-key", r"\bAIza[0-9A-Za-z_-]{30,}", "g", false, ""),
        rule("google-key", r"\bAQ\.[0-9A-Za-z_-]{20,}", "g", false, ""),
        rule("openai-key", r"\bsk-(?:proj-|ant-)?[A-Za-z0-9_-]{20,}", "g", false, ""),
        rule("groq-key", r"\bgsk_[A-Za-z0-9]{20,}", "g", false, ""),
        rule(
            "github-token",
            r"\b(?:ghp|gho|ghs|ghu|ghr)_[A-Za-z0-9]{30,}|\bgithub_pat_[A-Za-z0-9_]{30,}",
            "g",
            false,
            "",
        ),
        rule("aws-key", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", "g", false, ""),
        rule("slack-token", r"\bxox[abprs]-[A-Za-z0-9-]{10,}", "g", false, ""),
        rule(
            "jwt",
            r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
            "g",
            false,
            "",
        ),
        rule("bearer", r"\b(Bearer\s+)[A-Za-z0-9._~+/=-]{10,}", "gi", true, ""),
        rule("cookie", r"^(\s*(?:set-)?cookie\s*:\s*).+$", "gim", true, ""),
        rule(
            "url-credentials",
            r"\b([a-z][a-z0-9+.-]{0,30}:\/\/)[^\s/:@]+:[^\s/@]+(?=@)",
            "gi",
            true,
            "",
        ),
        // A line of an .env file whose name says what it is.
        rule(
            "env-secret",
            r"^(\s*(?:export\s+)?[A-Za-z0-9_]*(?:KEY|TOKEN|SECRET|PASSWORD|PASSWD)[A-Za-z0-9_]*\s*=\s*)\S.*$",
            "gm",
            true,
            "",
        ),
        // A value in quotes keeps its quotes, so JSON stays JSON.
        rule(
            "secret",
            &format!(r#"\b({field}["']?\s*[:=]\s*)"(?:[^"\\\n]|\\.){{4,}}""#),
            "gi",
            true,
            "\"",
        ),
        rule(
            "secret",
            &format!(r#"\b({field}["']?\s*[:=]\s*)'[^'\n]{{4,}}'"#),
            "gi",
            true,
            "'",
        ),
        rule(
            "secret",
            &format!(r#"\b({field}"\s*:\s*)-?\d{{4,}}(?:\.\d+)?(?=\s*[,}}\]\r\n]|$)"#),
            "gi",
            true,
            "\"",
        ),
        // true, false and null are no secrets.
        rule(
            "secret",
            &format!(r#"\b({field}["']?\s*[:=]\s*)(?!(?:true|false|null)\b)[^\s"',;{{}}]{{4,}}"#),
            "gi",
            true,
            "",
        ),
        rule(
            "secret",
            r#"\b((?:password|passwd|passphrase|passcode)\s+(?:is|was)\s+)["']?[^\s"',;]{4,}["']?"#,
            "gi",
            true,
            "",
        ),
        // A key that was cut short before it came here.
        rule(
            "truncated-key",
            r"\b(?:AIza|AQ\.|sk-(?:proj-|ant-)?|gsk_|gh[posur]_|github_pat_|xox[abprs]-|AKIA|ASIA|eyJ)[A-Za-z0-9_.-]{4,}(?=…|\.\.\.|$)",
            "gm",
            false,
            "",
        ),
    ]
});

pub fn redaction(text: &str) -> Redaction {
    let mut done = Redaction {
        text: text.to_owned(),
        ..Redaction::default()
    };
    for rule in RULES.iter() {
        let mut found = 0;
        let new = rule.pattern.replace_with(&done.text, |hit| {
            // Replaced by an earlier rule already.
            if hit.all().contains("[REDACTED:") {
                return hit.all().to_owned();
            }
            found += 1;
            let kept = if rule.keep { hit.text(1) } else { "" };
            format!("{kept}{q}[REDACTED:{kind}]{q}", q = rule.quote, kind = rule.kind)
        });
        if found > 0 {
            done.text = new;
            done.count += found;
            if !done.kinds.contains(&rule.kind) {
                done.kinds.push(rule.kind);
            }
        }
    }
    done
}

/// The text with its keys and passwords replaced.
pub fn redact(text: &str) -> String {
    redaction(text).text
}

pub fn has_secret(text: &str) -> bool {
    redaction(text).count > 0
}

const DEEPEST: usize = 12;

/// Every text inside a JSON value, redacted. The names of fields stay.
pub fn redact_value(value: Value) -> Value {
    redact_at(value, 0)
}

fn redact_at(value: Value, depth: usize) -> Value {
    match value {
        Value::String(s) => Value::String(redact(&s)),
        Value::Array(_) | Value::Object(_) if depth > DEEPEST => Value::String("[REDACTED]".to_owned()),
        Value::Array(list) => list.into_iter().map(|v| redact_at(v, depth + 1)).collect(),
        Value::Object(fields) => fields.into_iter().map(|(k, v)| (k, redact_at(v, depth + 1))).collect(),
        other => other,
    }
}

/// A key or a password. It is never written by accident: `{:?}` shows only
/// whether there is one, and `{}` does not exist.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// For the one place that sends it.
    pub fn reveal(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.is_empty() {
            "Secret(not set)"
        } else {
            "Secret(set)"
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_secret_does_not_show_itself() {
        assert_eq!(format!("{:?}", Secret::new("hunter2")), "Secret(set)");
        assert_eq!(format!("{:?}", Secret::default()), "Secret(not set)");
    }

    #[test]
    fn inside_a_value_every_text_is_looked_at_and_the_form_stays() {
        let key = format!("AIza{}", "x".repeat(35));
        let value = redact_value(json!({"a": [key, 1, null], "b": {"c": "password: hunter22"}}));
        assert_eq!(
            value,
            json!({"a": ["[REDACTED:google-key]", 1, null], "b": {"c": "password: [REDACTED:secret]"}})
        );
    }

    #[test]
    fn too_deep_to_look_at_is_not_shown() {
        let mut deep = json!("text");
        for _ in 0..20 {
            deep = json!([deep]);
        }
        assert!(redact_value(deep).to_string().contains("[REDACTED]"));
    }

    #[test]
    fn a_very_long_word_is_quick() {
        let start = std::time::Instant::now();
        redact(&"a.b-c_".repeat(20_000));
        assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
    }
}
