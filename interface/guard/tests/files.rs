//! Paths, held against tests/recordings/paths.jsonl.

#[path = "recording/disk.rs"]
mod disk;
mod recording;

use disk::{Furnished, WORK, folders, here, plain};
use jarvis_base::paths::Style::Windows;
use jarvis_guard::files::{Files, is_env, is_foreign, is_secret, is_system, runs};
use serde_json::json;

#[test]
fn every_path_is_judged_as_before() {
    let folders = folders();
    let files = Files {
        folders: &folders,
        disk: &Furnished,
    };
    recording::hold("paths.jsonl", 1_038, |input| {
        let path = here(input);
        let path = path.as_str().unwrap();
        let checked = files.check(path);
        let in_jarvis = |write| match files.in_jarvis(path, write) {
            Ok(path) => json!({"allowed": true, "resolvedPath": path}),
            Err(why) => json!({"allowed": false, "reason": why}),
        };
        plain(&json!({
            "files": checked.as_ref().map_or_else(|why| (*why).to_owned(), |p| p.path.clone()),
            "root": checked.as_ref().is_ok_and(|p| files.is_root(&p.real)),
            "change": checked.as_ref().ok().map(|p| files.change_level(&p.path)),
            "runs": runs(path), "secret": is_secret(Windows, path), "env": is_env(Windows, path),
            "protected": is_system(path), "foreign": is_foreign(Windows, path),
            "inWork": Windows.is_inside(WORK, &files.resolve(path)),
            "read": in_jarvis(false), "write": in_jarvis(true), "upload": files.upload_problem(path),
        }))
    });
}
