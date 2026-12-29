//! `read_file`, `write_file` and `explain_code`: one file in JARVIS's own
//! folder (`tools/fileTool.ts`, `skills/coding/skill.ts`). The other folders of
//! the owner are the work of `files`.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use jarvis_base::numbers::{fixed, trim};
use jarvis_base::text::{first, length};
use jarvis_guard::files::{Files, SECRET_REFUSAL, is_env, is_secret};
use jarvis_guard::question::{About, Question};
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_tools::{Look, Tool, Work};

use crate::report::said;

/// Not written, wherever they lie: they belong to other programs of the owner.
const PROTECTED: [&str; 8] = [
    ".gitconfig",
    ".bashrc",
    ".zshrc",
    ".bash_profile",
    ".zprofile",
    "credentials.json",
    "id_rsa",
    "id_ed25519",
];
/// For the model, of a file with code.
const SHOWN: usize = 6_000;

fn text(args: &Args, name: &str) -> String {
    args.get(name).map(|value| said(Some(value))).unwrap_or_default()
}

/// A path in JARVIS's folder, by its name and also when its links are followed.
fn own(files: &Files<'_>, named: &str, write: bool) -> Result<String, &'static str> {
    let path = files.in_jarvis(named, write)?;
    let real = files.real(&path);
    if files.folders.style.is_inside(&files.real(&files.folders.jarvis), &real) {
        Ok(path)
    } else {
        Err("Path is outside the project workspace.")
    }
}

/// The disk is slow on some PCs: never in the way of the others.
async fn away<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| "the file could not be read or written".into())
}

pub struct ReadFile;

impl Tool for ReadFile {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let named = text(&work.args, "filePath");
            if trim(&named).is_empty() {
                return Ok("Error: read_file requires a filePath argument.".into());
            }
            let files = work.guard().files();
            let style = files.folders.style;
            let path = match own(&files, &named, false) {
                Ok(path) => path,
                Err(why) => {
                    work.guard().tells("read_file", &named, "HIGH_RISK", Some(why));
                    return Ok(format!("Error: read_file denied - {why}"));
                }
            };
            // What is in it would go to the model.
            if is_env(style, &path) || is_secret(style, &path) {
                let why = "Secret file read refused.";
                work.guard().tells("read_file", &path, "HIGH_RISK", Some(why));
                return Ok(format!("Error: read_file denied - {SECRET_REFUSAL}"));
            }
            work.guard().tells("read_file", &path, "LOW_RISK", None);
            away(move || match fs::read(&path) {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(e) => format!("Error reading file: {path}: {e}"),
            })
            .await
        })
    }
}

pub struct WriteFile;

impl Tool for WriteFile {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let (named, content) = (text(&work.args, "filePath"), text(&work.args, "content"));
            if trim(&named).is_empty() {
                return Ok("Error: write_file requires a filePath argument.".into());
            }
            let files = work.guard().files();
            let style = files.folders.style;
            let name = style.name(&named);
            if PROTECTED.iter().any(|protected| name.contains(protected)) {
                return Ok(format!("Error: write_file denied — \"{name}\" is a protected file."));
            }
            let path = match own(&files, &named, true) {
                Ok(path) => path,
                Err(why) => {
                    work.guard().tells("write_file", &named, "HIGH_RISK", Some(why));
                    return Ok(format!("Error: write_file denied - {why}"));
                }
            };
            if is_env(style, &path) {
                let question = Question::new(About {
                    title: Some("Write Environment File"),
                    target: &path,
                    reason: "Writing .env files can expose or overwrite secrets.",
                    risk: 3,
                    source: work.who.source.unwrap_or_default(),
                    ..About::default()
                });
                if !work.ask(question).await.approved {
                    let why = "Environment file write was not approved.";
                    work.guard().tells("write_file", &path, "HIGH_RISK", Some(why));
                    return Ok("Error: write_file denied - .env writes require explicit approval.".into());
                }
            }
            if work.stop.is_stopped() {
                return Err("ABORTED".into());
            }
            work.guard().tells("write_file", &path, "MEDIUM_RISK", None);
            away(move || {
                let folder = Path::new(&path).parent().map_or(Ok(()), fs::create_dir_all);
                match folder.and_then(|()| fs::write(&path, content)) {
                    Ok(()) => format!("File written: {path}"),
                    Err(e) => format!("Error: {path}: {e}"),
                }
            })
            .await
        })
    }

    fn look<'a>(&'a self, args: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            // The place it says; the guard let it write only there.
            let Some(path) = output.strip_prefix("File written: ") else {
                return Some(Ok(Look::Failed("the file was not written".into())));
            };
            let (path, content) = (path.to_owned(), text(args, "content"));
            let look = away(move || holds(&path, &content)).await;
            Some(look)
        })
    }
}

/// Whether a file holds exactly this. The size first: a large one is not read for nothing.
pub fn holds(path: &str, content: &str) -> Look {
    let name = jarvis_base::paths::HERE.name(path);
    let Ok(about) = fs::metadata(path) else {
        return Look::Failed(format!("{name} is not there"));
    };
    if !about.is_file() {
        return Look::Failed(format!("{name} is not a file"));
    }
    if about.len() != content.len() as u64 {
        let (is, was) = (about.len(), content.len());
        return Look::Failed(format!("{name} has {is} bytes, not the {was} written"));
    }
    match fs::read(path) {
        Ok(bytes) if bytes == content.as_bytes() => {
            Look::Verified(format!("{name} holds the {} characters written", length(content)))
        }
        _ => Look::Failed(format!("{name} holds different text")),
    }
}

pub struct ExplainCode;

fn language(ending: &str) -> &'static str {
    match ending {
        ".ts" => "TypeScript",
        ".tsx" => "TypeScript/React",
        ".js" => "JavaScript",
        ".jsx" => "JavaScript/React",
        ".py" => "Python",
        ".rb" => "Ruby",
        ".rs" => "Rust",
        ".go" => "Go",
        ".java" => "Java",
        ".cpp" => "C++",
        ".c" => "C",
        ".cs" => "C#",
        ".php" => "PHP",
        ".swift" => "Swift",
        ".kt" => "Kotlin",
        ".sh" => "Bash",
        ".ps1" => "PowerShell",
        ".json" => "JSON",
        ".yaml" | ".yml" => "YAML",
        ".toml" => "TOML",
        ".html" => "HTML",
        ".css" => "CSS",
        ".sql" => "SQL",
        ".md" => "Markdown",
        _ => "Unknown",
    }
}

impl Tool for ExplainCode {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let named = text(&work.args, "file_path");
            let (named, focus) = (trim(&named), text(&work.args, "focus"));
            if named.is_empty() {
                return Ok("Error: file_path is required.".into());
            }
            let files = work.guard().files();
            let style = files.folders.style;
            let path = match own(&files, named, false) {
                Ok(path) => path,
                Err(why) => {
                    work.guard().tells("explain_code", named, "HIGH_RISK", Some(why));
                    return Ok(format!("Error: explain_code denied - {why}"));
                }
            };
            if is_env(style, &path) {
                return Ok("Error: explain_code denied - .env files hold keys and are not read.".into());
            }
            // The old brain gave the model a private key when it was asked to explain one.
            if is_secret(style, &path) {
                return Ok(format!("Error: explain_code denied - {SECRET_REFUSAL}"));
            }
            away(move || explained(&path, trim(&focus))).await
        })
    }
}

fn explained(path: &str, focus: &str) -> String {
    let style = jarvis_base::paths::HERE;
    let Ok(about) = fs::metadata(path) else {
        return format!("Error: File not found at \"{path}\".");
    };
    if !about.is_file() {
        return format!("Error: \"{path}\" is not a file.");
    }
    let text = match fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) => return format!("Error: Could not read file — {e}"),
    };
    let ending = style.ending(path).to_lowercase();
    let size = fixed(about.len() as f64 / 1024.0, 1);
    let cut = if length(&text) > SHOWN {
        format!("\n\n... [truncated — file is {size}KB, showing first {SHOWN} chars] ...")
    } else {
        String::new()
    };
    let focus = if focus.is_empty() {
        String::new()
    } else {
        format!("   Focus: {focus}\n")
    };
    format!(
        "📄 File: {}\n   Language: {}  |  Lines: {}  |  Size: {size}KB\n{focus}---\n```{}\n{}{cut}\n```",
        style.name(path),
        language(&ending),
        text.split('\n').count(),
        ending.trim_start_matches('.'),
        first(&text, SHOWN),
    )
}
