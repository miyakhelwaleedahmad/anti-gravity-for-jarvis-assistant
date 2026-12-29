//! `data_tools`: exact calculations and small analyses (`core/tools/dataTools.ts`).
//! No code is ever run: the reader below knows numbers, signs, brackets and a
//! fixed list of functions, and nothing else.

use std::sync::Arc;

use jarvis_base::numbers::{number, trim};
use jarvis_base::text::{first, length};
use jarvis_base::{hits, pattern, replaced};
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_tools::{Tool, Work};
use serde::Serialize;
use serde_json::{Value, json};

use crate::report::{Report, as_number, round, said, whole};

const LONGEST: usize = 500;
const MOST_NUMBERS: usize = 10_000;
const LONGEST_LOG: usize = 400_000;
const DEEPEST: usize = 100;

pub struct Data;

impl Tool for Data {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move { Ok(data(&work.args)) })
    }
}

/// Six digits after the point.
fn six(n: f64) -> f64 {
    round(n * 1e6) / 1e6
}

pub fn data(args: &Args) -> String {
    let action = args.get("action").map(|action| said(Some(action))).unwrap_or_default();
    let text = |name: &str| args.get(name).map(|value| said(Some(value))).unwrap_or_default();
    let good = Report::good(&action);
    let done = match action.as_str() {
        "calculate" => {
            let sum = text("expression");
            calculate(&sum).map(|n| good.with("expression", sum).with("result", whole(six(n))))
        }
        "stats" => numbers(args.get("numbers")).and_then(|list| Ok(good.and(stats(list)?))),
        "compare" => compare(args).map(|(field, ranking)| good.with("field", field).with("ranking", ranking)),
        "log_summary" => Ok(good.and(log(&text("text")))),
        _ => {
            let why = format!("unknown action \"{action}\"; use calculate, stats, compare or log_summary");
            return Report::bad(&why).line();
        }
    };
    let bad = |why: String| {
        Report::default()
            .with("success", false)
            .with("action", action.as_str())
            .with("error", why)
    };
    done.unwrap_or_else(bad).line()
}

// ── Calculating ──────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Number(f64),
    Name(String),
    Sign(char),
}

impl std::fmt::Display for Piece {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(n) => write!(f, "{n}"),
            Self::Name(name) => f.write_str(name),
            Self::Sign(sign) => write!(f, "{sign}"),
        }
    }
}

pattern!(NUMBER, r"^(\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?", "i");
pattern!(NAME, r"^[a-z][a-z0-9]*", "i");

fn pieces(text: &str) -> Result<Vec<Piece>, String> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some(sign) = rest.chars().next() {
        let taken = if sign.is_whitespace() {
            sign.len_utf8()
        } else if let Some(hit) = NUMBER.find(rest) {
            pieces.push(Piece::Number(number(hit.all())));
            hit.end()
        } else if let Some(hit) = NAME.find(rest) {
            pieces.push(Piece::Name(hit.all().to_lowercase()));
            hit.end()
        } else {
            pieces.push(Piece::Sign(match sign {
                '×' => '*',
                '÷' => '/',
                '+' | '-' | '*' | '/' | '%' | '^' | '(' | ')' | ',' => sign,
                _ => return Err(format!("unexpected character \"{sign}\"")),
            }));
            sign.len_utf8()
        };
        rest = &rest[taken..];
    }
    Ok(pieces)
}

struct Reader {
    pieces: Vec<Piece>,
    at: usize,
    depth: usize,
}

type Sum = Result<f64, String>;

impl Reader {
    fn is(&self, sign: char) -> bool {
        self.pieces.get(self.at) == Some(&Piece::Sign(sign))
    }

    /// Takes the sign when it is next.
    fn takes(&mut self, sign: char) -> bool {
        let is = self.is(sign);
        self.at += usize::from(is);
        is
    }

    fn needs(&mut self, sign: char) -> Result<(), String> {
        if self.takes(sign) {
            Ok(())
        } else {
            Err(format!("expected \"{sign}\""))
        }
    }

    fn sum(&mut self) -> Sum {
        let mut value = self.product()?;
        loop {
            if self.takes('+') {
                value += self.product()?;
            } else if self.takes('-') {
                value -= self.product()?;
            } else {
                return Ok(value);
            }
        }
    }

    fn product(&mut self) -> Sum {
        let mut value = self.signed()?;
        loop {
            let Some(sign) = ['*', '/', '%'].into_iter().find(|sign| self.takes(*sign)) else {
                return Ok(value);
            };
            let other = self.signed()?;
            if sign != '*' && other == 0.0 {
                return Err("division by zero".into());
            }
            value = match sign {
                '*' => value * other,
                '/' => value / other,
                _ => value % other,
            };
        }
    }

    fn signed(&mut self) -> Sum {
        let mut minus = false;
        loop {
            if self.takes('-') {
                minus = !minus;
            } else if !self.takes('+') {
                let value = self.power()?;
                return Ok(if minus { -value } else { value });
            }
        }
    }

    /// `2^3^2` is 2^9, and `-2^2` is -4.
    fn power(&mut self) -> Sum {
        let base = self.one()?;
        if self.takes('^') {
            return Ok(base.powf(self.nested(Self::signed)?));
        }
        Ok(base)
    }

    fn nested(&mut self, read: fn(&mut Self) -> Sum) -> Sum {
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err("expression nested too deeply".into());
        }
        let value = read(self);
        self.depth -= 1;
        value
    }

    fn one(&mut self) -> Sum {
        let Some(piece) = self.pieces.get(self.at).cloned() else {
            return Err("expression ends too early".into());
        };
        match piece {
            Piece::Number(n) => {
                self.at += 1;
                Ok(n)
            }
            Piece::Sign('(') => {
                self.at += 1;
                let value = self.nested(Self::sum)?;
                self.needs(')')?;
                Ok(value)
            }
            Piece::Name(name) => {
                self.at += 1;
                match name.as_str() {
                    "pi" if !self.is('(') => return Ok(std::f64::consts::PI),
                    "e" if !self.is('(') => return Ok(std::f64::consts::E),
                    _ => {}
                }
                let Some((least, most)) = takes(&name) else {
                    return Err(format!("unknown name \"{name}\""));
                };
                self.needs('(')?;
                let mut args = Vec::new();
                if !self.is(')') {
                    args.push(self.nested(Self::sum)?);
                    while self.takes(',') {
                        args.push(self.nested(Self::sum)?);
                    }
                }
                self.needs(')')?;
                if args.len() < least || args.len() > most {
                    return Err(format!("{name} takes {least}–{most} arguments"));
                }
                Ok(function(&name, &args))
            }
            Piece::Sign(sign) => Err(format!("unexpected \"{sign}\"")),
        }
    }
}

/// How many arguments a function takes.
fn takes(name: &str) -> Option<(usize, usize)> {
    Some(match name {
        "sqrt" | "abs" | "floor" | "ceil" | "exp" | "ln" | "log" | "log2" | "sin" | "cos" | "tan" => (1, 1),
        "round" => (1, 2),
        "pow" => (2, 2),
        "min" | "max" => (1, 50),
        _ => return None,
    })
}

fn function(name: &str, args: &[f64]) -> f64 {
    let x = args[0];
    // JavaScript: with anything that is no number the smallest is none either.
    let of_all = |pick: fn(f64, f64) -> f64| {
        if args.iter().any(|n| n.is_nan()) {
            f64::NAN
        } else {
            args.iter().copied().reduce(pick).unwrap_or(f64::NAN)
        }
    };
    match name {
        "sqrt" => x.sqrt(),
        "abs" => x.abs(),
        "floor" => x.floor(),
        "ceil" => x.ceil(),
        "exp" => x.exp(),
        "ln" => x.ln(),
        "log" => x.log10(),
        "log2" => x.log2(),
        "sin" => x.sin(),
        "cos" => x.cos(),
        "tan" => x.tan(),
        "pow" => x.powf(args[1]),
        "round" => {
            let unit = 10f64.powf(args.get(1).copied().unwrap_or(0.0));
            round(x * unit) / unit
        }
        "min" => of_all(f64::min),
        _ => of_all(f64::max),
    }
}

/// # Errors
/// Why it cannot be calculated.
pub fn calculate(text: &str) -> Sum {
    let text = replaced!(text, r",(?=\d{3}\b)", "g", ""); // 1,000
    if trim(&text).is_empty() {
        return Err("empty expression".into());
    }
    if length(&text) > LONGEST {
        return Err(format!("expression longer than {LONGEST} characters"));
    }
    let mut reader = Reader {
        pieces: pieces(&text)?,
        at: 0,
        depth: 0,
    };
    let value = reader.sum()?;
    if let Some(more) = reader.pieces.get(reader.at) {
        return Err(format!("unexpected \"{more}\""));
    }
    if value.is_finite() {
        Ok(value)
    } else {
        Err("the result is not a finite number".into())
    }
}

// ── Lists of numbers ─────────────────────────────────────────────────────────

fn read_list(text: &str, what: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|e| format!("{what} is no valid JSON: {e}"))
}

fn numbers(given: Option<&Value>) -> Result<Vec<f64>, String> {
    let read = match given {
        Some(Value::String(text)) if text.trim_start().starts_with('[') => read_list(text, "numbers")?,
        other => other.cloned().unwrap_or_default(),
    };
    let list: Vec<f64> = match &read {
        Value::Array(list) => list
            .iter()
            .filter(|one| !one.is_null())
            .map(|one| match one {
                Value::Number(_) => as_number(Some(one)),
                other => some_number(&said(Some(other))),
            })
            .collect(),
        Value::Null => Vec::new(),
        other => {
            let text = said(Some(other));
            text.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
                .map(some_number)
                .collect()
        }
    };
    let list: Vec<f64> = list.into_iter().filter(|n| n.is_finite()).collect();
    if list.len() > MOST_NUMBERS {
        return Err(format!("more than {MOST_NUMBERS} numbers"));
    }
    Ok(list)
}

/// An empty text is left out, and not a 0.
fn some_number(text: &str) -> f64 {
    let text = trim(text);
    if text.is_empty() { f64::NAN } else { number(text) }
}

fn stats(mut list: Vec<f64>) -> Result<Report, String> {
    let n = list.len();
    if n == 0 {
        return Err("no numbers given".into());
    }
    list.sort_by(f64::total_cmp);
    let sum: f64 = list.iter().sum();
    let mean = sum / n as f64;
    let middle = if n % 2 == 1 {
        list[n / 2]
    } else {
        f64::midpoint(list[n / 2 - 1], list[n / 2])
    };
    let spread = if n > 1 {
        list.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / (n - 1) as f64
    } else {
        0.0
    };
    Ok(Report::default()
        .with("count", n)
        .with("sum", whole(six(sum)))
        .with("mean", whole(six(mean)))
        .with("median", whole(six(middle)))
        .with("min", whole(list[0]))
        .with("max", whole(list[n - 1]))
        .with("stdDev", whole(six(spread.sqrt()))))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Place {
    name: String,
    value: Value,
    rank: usize,
    diff_from_best: Value,
    percent_of_best: Value,
}

fn compare(args: &Args) -> Result<(String, Value), String> {
    let items = match args.get("items") {
        Some(Value::String(text)) => read_list(text, "items")?,
        other => other.cloned().unwrap_or_default(),
    };
    let Value::Array(items) = items else {
        return Err("items must be a JSON list of objects".into());
    };
    let field = args
        .get("field")
        .map_or_else(|| "value".to_owned(), |field| said(Some(field)));
    let name = |i: usize, item: &Value| {
        let named = ["name", "id"]
            .iter()
            .filter_map(|name| item.get(name))
            .find(|v| !v.is_null());
        named.map_or_else(|| format!("item {}", i + 1), |name| said(Some(name)))
    };
    let mut rows: Vec<(String, f64)> = items
        .iter()
        .enumerate()
        .map(|(i, item)| (name(i, item), as_number(item.get(&field))))
        .filter(|(_, value)| value.is_finite())
        .collect();
    if args.get("higher_is_better") == Some(&Value::Bool(false)) {
        rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    } else {
        rows.sort_by(|a, b| b.1.total_cmp(&a.1));
    }
    let Some(best) = rows.first().map(|(_, value)| *value) else {
        return Err(format!("no item has a numeric \"{field}\""));
    };
    let rows = rows.into_iter().enumerate().map(|(i, (name, value))| Place {
        name,
        value: whole(value),
        rank: i + 1,
        diff_from_best: whole(six(value - best)),
        percent_of_best: if best == 0.0 {
            Value::Null
        } else {
            whole(six(value / best * 100.0))
        },
    });
    let rows: Vec<Place> = rows.collect();
    Ok((field, json!(rows)))
}

// ── A log ────────────────────────────────────────────────────────────────────

fn level(line: &str) -> usize {
    if hits!(r"\bfatal\b", line) {
        0
    } else if hits!(r"\b(error|err|exception|failed|✗)\b", line) {
        1
    } else if hits!(r"\b(warn|warning|⚠)", line) {
        2
    } else if hits!(r"\bdebug\b", line) {
        4
    } else {
        3
    }
}

fn log(text: &str) -> Report {
    let mut lines = 0;
    let mut levels = [0; 5];
    let mut errors: Vec<(String, usize)> = Vec::new();
    for line in first(text, LONGEST_LOG).split('\n') {
        if trim(line).is_empty() {
            continue;
        }
        lines += 1;
        let level = level(&line.to_lowercase());
        levels[level] += 1;
        if level > 1 {
            continue;
        }
        // The same error with other numbers and times is one.
        let key = replaced!(line, r"\d{4}-\d{2}-\d{2}[T ][\d:.]+Z?", "g", "<time>");
        let key = replaced!(&key, r"\b\d+\b", "g", "<n>");
        let key = first(trim(&key), 200);
        match errors.iter_mut().find(|(known, _)| known == key) {
            Some((_, count)) => *count += 1,
            None => errors.push((key.to_owned(), 1)),
        }
    }
    errors.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let errors = errors
        .iter()
        .take(5)
        .map(|(line, count)| json!({"line": line, "count": count}));
    let [fatal, error, warn, info, debug] = levels;
    Report::default()
        .with("lines", lines)
        .with(
            "byLevel",
            json!({"fatal": fatal, "error": error, "warn": warn, "info": info, "debug": debug}),
        )
        .with("topErrors", errors.collect::<Value>())
}
