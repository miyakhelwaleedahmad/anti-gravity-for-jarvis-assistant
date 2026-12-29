//! What a tool gives back: data with its fields in the order in which they were
//! put, and values in the words JavaScript has for them.

use jarvis_base::numbers::number;
use jarvis_tools::Look;
use serde::ser::{Serialize, SerializeMap as _, Serializer};
use serde_json::{Value, json};

#[derive(Clone, Debug, Default)]
pub struct Report(Vec<(&'static str, Value)>);

impl Report {
    pub fn good(action: &str) -> Self {
        Self::default().with("success", true).with("action", action)
    }

    pub fn bad(why: &str) -> Self {
        Self::default().with("success", false).with("error", why)
    }

    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl Into<Value>) -> Self {
        self.0.push((name, value.into()));
        self
    }

    /// With all fields of `other` behind its own.
    #[must_use]
    pub fn and(mut self, other: Self) -> Self {
        self.0.extend(other.0);
        self
    }

    pub fn line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

impl Serialize for Report {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let mut map = to.serialize_map(Some(self.0.len()))?;
        for (name, value) in &self.0 {
            map.serialize_entry(name, value)?;
        }
        map.end()
    }
}

/// A look the tool made itself, as part of its report.
pub fn check(good: bool, evidence: &str) -> Value {
    json!({"status": if good { "verified" } else { "failed" }, "evidence": evidence})
}

/// That look, read back from the report.
pub fn looked(output: &str) -> Option<Look> {
    let report: Value = serde_json::from_str(output).ok()?;
    let evidence = report["check"]["evidence"].as_str()?.to_owned();
    Some(match report["check"]["status"].as_str()? {
        "verified" => Look::Verified(evidence),
        "failed" => Look::Failed(evidence),
        _ => Look::Unverifiable(evidence),
    })
}

/// `String(value)`; nothing: `undefined`.
pub fn said(value: Option<&Value>) -> String {
    match value {
        None => "undefined".into(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(n)) => n.as_f64().map_or_else(|| n.to_string(), |n| n.to_string()),
        Some(other) => other.to_string(),
    }
}

/// A text that is there and not empty.
pub fn filled<'v>(value: &'v Value, name: &str) -> Option<&'v str> {
    value.get(name)?.as_str().filter(|text| !text.is_empty())
}

/// `Number(value)`; nothing is not a number.
pub fn as_number(value: Option<&Value>) -> f64 {
    match value {
        None | Some(Value::Object(_) | Value::Array(_)) => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(yes)) => f64::from(u8::from(*yes)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(text)) => number(text),
    }
}

/// `Math.max(least, Math.min(most, Number(value) || usual))`
pub fn between(value: Option<&Value>, usual: f64, least: f64, most: f64) -> f64 {
    let n = as_number(value);
    let n = if n.is_nan() || n == 0.0 { usual } else { n };
    n.min(most).max(least)
}

/// A number as JSON: 5, not 5.0.
pub fn whole(n: f64) -> Value {
    #[allow(clippy::cast_possible_truncation)]
    if n.fract() == 0.0 && n.abs() < 9e15 {
        json!(n as i64)
    } else {
        json!(n)
    }
}

/// `Math.round(n)`: a half goes up.
pub fn round(n: f64) -> f64 {
    if (n - n.floor() - 0.5).abs() == 0.0 {
        n.ceil()
    } else {
        n.round()
    }
}
