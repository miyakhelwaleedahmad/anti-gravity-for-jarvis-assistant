//! `control_file` (`control/fileController.ts`): files in the folders JARVIS may
//! work in. The tool `files` does the same with a trash; this one has none.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use jarvis_base::hits;
use jarvis_guard::files::is_secret;
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_tools::{Look, Tool, Work};

use super::{Done, action, may, no_such, told, word};
use crate::report::{check, looked};

pub struct ControlFile;

/// What a model can still read.
const LARGEST: u64 = 8 * 1024 * 1024;
const KEYS: &str =
    "JARVIS does not read, index or send files that hold keys, tokens or passwords (judged by the name).";

/// The path as it is worked with, when JARVIS may work there.
fn allowed(work: &Work, raw: &str, called: &str) -> Result<String, String> {
    let place = work.guard().files().check(raw);
    place.map(|place| place.path).map_err(|_| {
        format!("Access Denied: Path \"{raw}\" is not allowed outside approved directories for action \"{called}\".")
    })
}

fn is_there(path: &str) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn missing(raw: &str) -> String {
    format!("{raw} does not exist.")
}

/// On a thread for the disk.
async fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| "the disk was not asked".into())
}

async fn on_disk(what: impl FnOnce() -> std::io::Result<()> + Send + 'static, done: String) -> Done {
    aside(what).await?.map(|()| done).map_err(|why| why.to_string())
}

impl ControlFile {
    /// Names in the folders themselves, and not deeper.
    async fn search(work: &Work, words: &str) -> Done {
        let (folders, words) = (work.guard().files().approved(), words.to_lowercase());
        let found = aside(move || {
            let mut found = Vec::new();
            for folder in folders {
                let Ok(all) = fs::read_dir(&folder) else {
                    continue; // not there, or not to be read: the others
                };
                let mut names: Vec<String> = all
                    .flatten()
                    .filter_map(|one| one.file_name().into_string().ok())
                    .filter(|name| name.to_lowercase().contains(&words))
                    .collect();
                names.sort();
                found.extend(
                    names
                        .iter()
                        .map(|name| Path::new(&folder).join(name).display().to_string()),
                );
            }
            found
        });
        serde_json::to_string_pretty(&found.await?).map_err(|e| e.to_string())
    }

    async fn read(work: &Work, raw: &str) -> Done {
        let not = |why: &str| format!("Error reading file: {why}");
        let path = allowed(work, raw, "readFile").map_err(|why| not(&why))?;
        let files = work.guard().files();
        // By its name, and by the name of what it leads to.
        if [path.as_str(), &files.real(&path)]
            .iter()
            .any(|path| is_secret(files.folders.style, path))
        {
            return Err(not(KEYS));
        }
        let read = aside(move || {
            let about = fs::metadata(&path).map_err(|e| e.to_string())?;
            if about.is_dir() {
                return Err("it is a folder".into());
            }
            if about.len() > LARGEST {
                return Err(format!("it is larger than {} MB", LARGEST >> 20));
            }
            let bytes = fs::read(&path).map_err(|e| e.to_string())?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        });
        read.await?.map_err(|why: String| not(&why))
    }

    async fn write(work: &Work, raw: &str, text: String) -> Done {
        let path = allowed(work, raw, "writeFile")?;
        if hits!(r"\.(?:env|ts|js|json|py)$|tsconfig", "i", &path) {
            let effect = "Changes source code or settings.";
            if !may(work, "Write Sensitive File", &format!("Modify: {raw}"), effect, false).await {
                return Err(format!("Write cancelled by user for sensitive file: {raw}"));
            }
        }
        let done = format!("File written successfully: {raw}");
        on_disk(move || fs::write(path, text), done).await
    }

    async fn copy(work: &Work, raw: &str, to: &str) -> Done {
        let (from, there) = (
            allowed(work, raw, "copyFile source")?,
            allowed(work, to, "copyFile destination")?,
        );
        if !is_there(&from) {
            return Err(missing(raw));
        }
        let done = format!("Copied {raw} to {to}");
        on_disk(move || fs::copy(from, there).map(drop), done).await
    }

    async fn relocate(work: &Work, raw: &str, to: &str) -> Done {
        let (from, there) = (
            allowed(work, raw, "moveFile source")?,
            allowed(work, to, "moveFile destination")?,
        );
        if !is_there(&from) {
            return Err(missing(raw));
        }
        let done = format!("Moved {raw} to {to}");
        on_disk(move || fs::rename(from, there), done).await
    }

    async fn delete(work: &Work, raw: &str, folder: bool) -> Done {
        let called = if folder { "deleteFolder" } else { "deleteFile" };
        let path = allowed(work, raw, called)?;
        // Looked at before the owner is asked.
        let about = match fs::symlink_metadata(&path) {
            Ok(about) => about,
            Err(why) if why.kind() == ErrorKind::NotFound => return Err(missing(raw)),
            Err(why) => return Err(why.to_string()),
        };
        if about.is_dir() != folder {
            let is = if folder { "not a folder" } else { "not a file" };
            return Err(format!("{raw} is {is}."));
        }
        let (title, what) = if folder {
            ("Delete Folder", format!("Permanently delete folder: {raw}"))
        } else {
            ("Delete File", format!("Permanently delete: {raw}"))
        };
        if !may(work, title, &what, "It is gone for good.", false).await {
            return Err(format!("Delete cancelled by user: {raw}"));
        }
        if folder {
            on_disk(move || fs::remove_dir_all(path), format!("Deleted folder: {raw}")).await
        } else {
            on_disk(move || fs::remove_file(path), format!("Deleted file: {raw}")).await
        }
    }

    async fn make(work: &Work, raw: &str) -> Done {
        let path = allowed(work, raw, "createFolder")?;
        on_disk(move || fs::create_dir_all(path), format!("Created folder: {raw}")).await
    }
}

/// What the disk shows afterwards.
fn look_at(action: &str, path: &Path, to: &Path, text: &str) -> (bool, String) {
    let is_there = |path: &Path| fs::symlink_metadata(path).is_ok();
    let name = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (one, other) = (name(path), name(to));
    match action {
        "write" => match fs::read(path) {
            Ok(bytes) if bytes == text.as_bytes() => (true, format!("{one} holds the text")),
            Ok(_) => (false, format!("{one} holds something else")),
            Err(_) => (false, format!("{one} is not there")),
        },
        "copy" if !is_there(to) => (false, format!("the copy {other} is not there")),
        "copy" if is_there(path) => (true, format!("the copy is there and {one} is still there")),
        "copy" => (false, format!("{one} is gone after a copy")),
        "move" | "rename" if !is_there(to) => (false, format!("{other} is not there")),
        // Only the letters were made large or small: it is the same file.
        "move" | "rename" if is_there(path) && fs::canonicalize(path).ok() != fs::canonicalize(to).ok() => {
            (false, format!("{one} is still there"))
        }
        "move" | "rename" => (true, format!("{other} is there and {one} is gone")),
        "create_folder" if path.is_dir() => (true, format!("the folder {one} is there")),
        "create_folder" => (false, format!("the folder {one} is not there")),
        _ if is_there(path) => (false, format!("{one} is still there")),
        _ => (true, format!("{one} is gone")),
    }
}

impl Tool for ControlFile {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let (action, path, begun) = (action(&work.args), word(&work.args, "path"), Instant::now());
            let to = word(&work.args, "destination");
            let both = format!("{path}->{to}");
            let (called, about, done) = match action.as_str() {
                "search" => ("searchFiles", &path, Self::search(&work, &path).await),
                "read" => ("readFile", &path, Self::read(&work, &path).await),
                "write" => {
                    let text = word(&work.args, "content");
                    ("writeFile", &path, Self::write(&work, &path, text).await)
                }
                "copy" => ("copyFile", &both, Self::copy(&work, &path, &to).await),
                "move" | "rename" => ("moveFile", &both, Self::relocate(&work, &path, &to).await),
                "delete" => ("deleteFile", &path, Self::delete(&work, &path, false).await),
                "create_folder" => ("createFolder", &path, Self::make(&work, &path).await),
                "delete_folder" => ("deleteFolder", &path, Self::delete(&work, &path, true).await),
                _ => return Err(no_such("file", &action)),
            };
            let mut report = told(&work, called, about, begun, &done);
            if done.is_ok() && !matches!(action.as_str(), "search" | "read") {
                let place = |raw: &str| allowed(&work, raw, called).unwrap_or_default();
                let (path, to, text) = (place(&path), place(&to), word(&work.args, "content"));
                let (good, evidence) = aside(move || look_at(&action, Path::new(&path), Path::new(&to), &text)).await?;
                report = report.with("check", check(good, &evidence));
            }
            Ok(report.pretty())
        })
    }

    fn look<'a>(&'a self, _: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let nothing = || Look::Unverifiable("reading or searching changes nothing".into());
            Some(Ok(looked(output).unwrap_or_else(nothing)))
        })
    }
}
