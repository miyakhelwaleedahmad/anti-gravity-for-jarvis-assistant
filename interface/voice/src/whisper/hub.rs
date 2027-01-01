//! Where Python's programs keep their models on this PC (`huggingface_hub`). The memory
//! finds its own model in the same way (`memory/src/meaning/model.rs`, left as it is).

use std::path::PathBuf;

use jarvis_base::settings::Settings;

/// The folder of a model in the version that is used. `first`: settings with a folder
/// that count before the usual ones.
///
/// # Errors
/// It is not on this PC.
pub(super) fn folder(settings: &Settings, first: &[&str], model: &str) -> Result<PathBuf, String> {
    let set = |name: &str| {
        let own = settings.text(name).map(str::to_owned);
        own.or_else(|| std::env::var(name).ok())
            .filter(|text| !text.trim().is_empty())
    };
    let home = || set(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let whole = |path: String| match path.strip_prefix('~') {
        Some(rest) => home().map(|home| home.join(rest.trim_start_matches(['/', '\\']))),
        None => Some(PathBuf::from(path)),
    };
    let usual = ["HF_HUB_CACHE", "HUGGINGFACE_HUB_CACHE"];
    let hub = match first.iter().chain(&usual).copied().find_map(set) {
        Some(hub) => whole(hub),
        None => {
            let own = set("HF_HOME").and_then(whole);
            let cache = || {
                set("XDG_CACHE_HOME")
                    .and_then(whole)
                    .or_else(|| Some(home()?.join(".cache")))
            };
            own.or_else(|| Some(cache()?.join("huggingface")))
                .map(|home| home.join("hub"))
        }
    };
    let own = hub.ok_or("nobody knows where the models are")?.join(model);
    let version = std::fs::read_to_string(own.join("refs").join("main"));
    let version = version.map_err(|_| "the model is not on this PC")?;
    let version = version.trim();
    if version.is_empty() || !version.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("the model's version has no usable name".into());
    }
    Ok(own.join("snapshots").join(version))
}
