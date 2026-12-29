//! `jarvis-brain memory <question>`: what the new brain finds in JARVIS's memory
//! about a question. It works on a copy that is thrown away: searching makes a
//! fact stronger, and nothing of the owner may change here.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use jarvis_base::settings::Settings;
use jarvis_base::text::first;
use jarvis_base::time::now_ms;
use jarvis_memory::index::NoIndex;
use jarvis_memory::notes::Notes;
use jarvis_memory::store::{Store, Time};

/// A folder of its own that goes when this is over.
struct Copy(std::path::PathBuf);

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `root`: the folder that holds `memory` and `data`.
///
/// # Errors
/// The memory cannot be read, or not copied.
pub fn memory(root: &Path, settings: &Settings, question: &str) -> std::io::Result<String> {
    let copy = Copy(std::env::temp_dir().join(format!("jarvis-memory-copy-{}", std::process::id())));
    std::fs::create_dir_all(copy.0.join("memory"))?;
    std::fs::copy(
        root.join("memory/jarvis_memory.json"),
        copy.0.join("memory/jarvis_memory.json"),
    )?;
    let now: Time = Arc::new(|| i64::try_from(now_ms()).unwrap_or_default());
    let store = Store::open(&copy.0, Arc::new(NoIndex), now.clone(), settings)?;
    let (facts, before) = store.all();
    let mut text = format!(
        "Read from a copy: {} facts, {} that were true before, {} lines of the talk.\n",
        facts.len(),
        before.len(),
        store.lines(usize::MAX).len()
    );
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let found = runtime.block_on(store.search(question, 5));
    let _ = writeln!(text, "\nFacts (found by their words, not by their meaning):");
    for (fact, score) in &found {
        let _ = writeln!(text, "  {score:.2}  {}", first(&fact.fact, 200));
    }
    if found.is_empty() {
        text.push_str("  none\n");
    }
    let before = store.before(question, 3);
    if !before.is_empty() {
        text.push_str("True before:\n");
        for one in before {
            let _ = writeln!(text, "  {}", first(&one.fact, 200));
        }
    }
    // Searching the notes only reads.
    let notes = Notes::new(settings, &copy.0, now);
    text.push_str("Notes in the vault:\n");
    match notes.vault.open() {
        Err(away) => {
            let _ = writeln!(text, "  {}", away.why);
        }
        Ok(_) => {
            let found = notes.search(question, 5);
            for note in &found {
                let _ = writeln!(text, "  {:.1}  {}", note.score, note.path);
            }
            if found.is_empty() {
                text.push_str("  none\n");
            }
        }
    }
    text.push_str("Nothing was changed.");
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_finds_something_and_changes_nothing() {
        let root = std::env::temp_dir().join(format!("jarvis-brain-memory-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("memory")).unwrap();
        std::fs::create_dir_all(root.join("vault/.obsidian")).unwrap();
        std::fs::write(root.join("vault/Shop.md"), "The mango shop opens at nine.").unwrap();
        let file = root.join("memory/jarvis_memory.json");
        let old = r#"{"longTerm":[{"id":"a","fact":"User LIKES mangoes","timestamp":1,"source":"conversation"}]}"#;
        std::fs::write(&file, old).unwrap();
        let settings = Settings::of([("JARVIS_OBSIDIAN_VAULT", root.join("vault").to_str().unwrap())]);
        let text = memory(&root, &settings, "which mango shop do I like").unwrap();
        assert!(
            text.contains("1 facts") && text.contains("User LIKES mangoes") && text.contains("Shop.md"),
            "{text}"
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), old);
        assert_eq!(std::fs::read_dir(root.join("memory")).unwrap().count(), 1);
        assert_eq!(std::fs::read_dir(root.join("vault")).unwrap().count(), 2);
        assert!(!root.join("data").exists() && !root.join("brain").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
