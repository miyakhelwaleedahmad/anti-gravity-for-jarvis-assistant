//! What becomes of a mistake in JARVIS's own code.

use std::sync::Mutex;

use jarvis_base::broken::{apart, happened, last};

/// Alone in its program: there is one hook for all of it, and other tests break things too.
#[tokio::test]
async fn in_a_tool_and_anywhere_else() {
    static ENDS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |broken| {
        ENDS.lock().unwrap().extend(happened(broken));
        usual(broken);
    }));
    assert_eq!(apart(async { 5 }).await, Ok(5));
    let list: Vec<u8> = Vec::new();
    let why = apart(async move { list[std::hint::black_box(3)] }).await.unwrap_err();
    assert!(why.starts_with("panicked at base") && why.contains("tests"), "{why}");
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
