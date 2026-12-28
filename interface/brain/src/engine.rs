//! Which brain works: `JARVIS_BRAIN_ENGINE`.

use jarvis_base::settings::Settings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    /// The TypeScript brain. The normal one until phase 9.
    Legacy,
    /// The TypeScript brain works, and the Rust one writes down what it would do.
    Shadow,
    Rust,
}

impl Engine {
    /// A word nobody knows means the brain that is proved, and is said.
    pub fn of(settings: &Settings) -> (Self, Option<String>) {
        let word = settings.text("JARVIS_BRAIN_ENGINE").unwrap_or("legacy").to_lowercase();
        match word.as_str() {
            "legacy" => (Self::Legacy, None),
            "shadow" => (Self::Shadow, None),
            "rust" => (Self::Rust, None),
            _ => (
                Self::Legacy,
                Some("JARVIS_BRAIN_ENGINE is not legacy, shadow or rust: the old brain is taken.".to_owned()),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_brain_unless_another_is_named() {
        let of = |word: &str| Engine::of(&Settings::of([("JARVIS_BRAIN_ENGINE", word)]));
        assert_eq!(Engine::of(&Settings::default()), (Engine::Legacy, None));
        assert_eq!(of(" Rust "), (Engine::Rust, None));
        assert_eq!(of("shadow").0, Engine::Shadow);
        let (engine, note) = of("rusty");
        assert_eq!(engine, Engine::Legacy);
        assert!(note.is_some());
    }
}
