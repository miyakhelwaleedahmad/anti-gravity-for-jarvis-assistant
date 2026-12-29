//! What becomes of a mistake in JARVIS's own code (a panic). Inside one tool it
//! is a failure of that call, and JARVIS goes on; anywhere else JARVIS saves and
//! ends, for nobody knows any more what is half done (`system/crashPolicy.ts`).
//! In both cases it is kept where it happened: that is what a repair needs.

use std::cell::RefCell;
use std::future::Future;
use std::panic::PanicHookInfo;
use std::sync::{Mutex, PoisonError};

use crate::secrets::redact;
use crate::text::first;

const MOST: usize = 1_000;

tokio::task_local! {
    /// There is one while a tool runs.
    static HERE: RefCell<Option<String>>;
}

/// The first one that ended JARVIS.
static LAST: Mutex<Option<String>> = Mutex::new(None);

/// "panicked at hands/src/web.rs:12:5: index out of bounds …", in one line and
/// without keys.
fn told(broken: &PanicHookInfo<'_>) -> String {
    let place = broken.location().map_or("somewhere".into(), |at| {
        format!("{}:{}:{}", at.file(), at.line(), at.column())
    });
    let words = broken.payload_as_str().unwrap_or("without a word");
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("panicked at {place}: {}", first(&redact(&words), MOST))
}

/// For the hook of the program. `Some`: JARVIS has to end, because of this.
pub fn happened(broken: &PanicHookInfo<'_>) -> Option<String> {
    let told = told(broken);
    let is_kept = HERE.try_with(|here| {
        if let Ok(mut here) = here.try_borrow_mut() {
            *here = Some(told.clone());
        }
    });
    if is_kept.is_ok() {
        return None;
    }
    LAST.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(|| told.clone());
    Some(told)
}

/// What ended JARVIS, for its problems.
pub fn last() -> Option<String> {
    LAST.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Runs something whose mistake is a failure of its own.
///
/// # Errors
/// Where and how it broke, or that it was stopped.
pub async fn apart<T, F>(work: F) -> Result<T, String>
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    // The place for the words lives outside the task, which is gone when it broke.
    let (tell, words) = std::sync::mpsc::channel();
    let run = tokio::spawn(HERE.scope(RefCell::new(None), async move {
        let _keep = Keep(tell);
        work.await
    }));
    match run.await {
        Ok(done) => Ok(done),
        Err(broken) if broken.is_panic() => Err(words.try_recv().ok().flatten().unwrap_or_else(|| "it broke".into())),
        Err(_) => Err("stopped".into()),
    }
}

/// Hands the words over when the task falls.
struct Keep(std::sync::mpsc::Sender<Option<String>>);

impl Drop for Keep {
    fn drop(&mut self) {
        let words = HERE.try_with(|here| here.try_borrow_mut().ok().and_then(|mut here| here.take()));
        let _ = self.0.send(words.ok().flatten());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test: there is one hook for the whole program.
    #[tokio::test]
    async fn in_a_tool_and_anywhere_else() {
        static ENDS: Mutex<Vec<String>> = Mutex::new(Vec::new());
        std::panic::set_hook(Box::new(|broken| {
            ENDS.lock().unwrap().extend(happened(broken));
        }));
        assert_eq!(apart(async { 5 }).await, Ok(5));
        let list: Vec<u8> = Vec::new();
        let why = apart(async move { list[std::hint::black_box(3)] }).await.unwrap_err();
        assert!(why.starts_with("panicked at base"), "{why}");
        assert!(
            why.contains("broken.rs:") && why.ends_with("the len is 0 but the index is 3"),
            "{why}"
        );
        let why = apart(async { panic!("two\n  lines, password=hunter22") }).await;
        let why: String = why.map(|()| String::new()).unwrap_err();
        assert!(why.contains(": two lines,") && !why.contains("hunter22"), "{why}");
        assert!(ENDS.lock().unwrap().is_empty() && last().is_none(), "JARVIS goes on");

        let _ = tokio::spawn(async { panic!("the first") }).await;
        let _ = tokio::spawn(async { panic!("the second") }).await;
        let _ = std::panic::take_hook();
        assert_eq!(ENDS.lock().unwrap().len(), 2);
        assert!(last().unwrap().ends_with("the first"), "it is what began it");
    }
}
