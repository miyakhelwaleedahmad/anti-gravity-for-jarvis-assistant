//! What runs in a page: the fixed scripts in `page/`, and nothing else
//! (`perception/cdpScripts.ts`). A model never gives a script. A reference or a
//! typed text goes along as data. They run in a world of their own beside the
//! page's scripts, so a page that changes the built-in functions changes nothing here.

use std::sync::LazyLock;
use std::time::Duration;

use jarvis_base::hits;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::line::Line;

/// A script with the helpers in their place.
pub struct Script(LazyLock<String>);

macro_rules! script {
    ($($name:ident = $file:literal;)+) => {
        $(pub static $name: Script = Script(LazyLock::new(|| {
            include_str!(concat!("page/", $file, ".js")).replace("// HELPERS", include_str!("page/helpers.js"))
        }));)+
    };
}

script! {
    // Values: they only read.
    VISIBILITY = "visibility";
    HEALTH = "tab_health";
    TEXT = "page_text";
    STRUCTURE = "page_structure";
    STATE = "page_state";
    // Functions, with what they need as data.
    RESOLVE = "resolve";
    WATCH = "watch";
    CHANGES = "changes";
    FOCUS = "focus";
    VALUE_IS = "value_is";
    SELECT = "select";
    SELECTED = "selected";
    SCROLL = "scroll";
    ELEMENT = "element";
    FILE_NAMES = "file_names";
    // YouTube.
    RESULTS = "youtube_results";
    VIDEO = "video_state";
    PLAY = "video_play";
    PAUSE = "video_pause";
}

impl Script {
    pub fn text(&self) -> &str {
        self.0.trim_end()
    }
}

/// A plain sentence for a page that did not answer in time.
fn slow(why: String, limit: Duration) -> String {
    if hits!("took longer than|Execution was terminated", "i", &why) {
        format!(
            "The page did not answer within {} ms; it may be busy or frozen.",
            limit.as_millis()
        )
    } else {
        why
    }
}

fn result(mut said: Value, handle: bool) -> Result<Value, String> {
    if let Some(broken) = said.get("exceptionDetails") {
        let what = broken["exception"]["description"]
            .as_str()
            .and_then(|text| text.lines().next())
            .or(broken["text"].as_str())
            .unwrap_or("error");
        return Err(format!("The page script failed: {what}"));
    }
    Ok(said["result"][if handle { "objectId" } else { "value" }].take())
}

/// A new world beside the page's own scripts.
///
/// # Errors
/// The page is gone, or does not answer.
pub async fn world(line: &Line, limit: Duration) -> Result<Value, String> {
    let until = Instant::now() + limit;
    let made = async {
        let left = || until.saturating_duration_since(Instant::now());
        let frame = line.send("Page.getFrameTree", json!({}), left()).await?;
        let world = json!({
            "frameId": frame["frameTree"]["frame"]["id"], "worldName": "jarvis",
            "grantUniveralAccess": false, // the protocol writes it like this
        });
        let mut made = line.send("Page.createIsolatedWorld", world, left()).await?;
        Ok(made["executionContextId"].take())
    };
    made.await.map_err(|why| slow(why, limit))
}

#[derive(Clone, Copy, Debug, Default)]
pub struct How {
    /// It only reads, so it is read again when the tab changes to another page under it.
    pub reads: bool,
    /// As if the owner had clicked: a video may begin.
    pub as_a_click: bool,
    /// The script promises its answer for later.
    pub waits: bool,
}

pub const READS: How = How {
    reads: true,
    as_a_click: false,
    waits: false,
};

/// The value of a script that is an expression.
///
/// # Errors
/// The page is gone or busy, or the script failed.
pub async fn evaluate(line: &Line, script: &Script, limit: Duration, how: How) -> Result<Value, String> {
    let until = Instant::now() + limit;
    let mut tries = 0;
    loop {
        tries += 1;
        let once = async {
            let left = || {
                until
                    .saturating_duration_since(Instant::now())
                    .max(Duration::from_millis(1))
            };
            let world = world(line, left()).await?;
            let time = left();
            #[allow(clippy::cast_possible_truncation)]
            let given = json!({
                "expression": script.text(), "contextId": world, "returnByValue": true, "awaitPromise": how.waits,
                "userGesture": how.as_a_click, "timeout": time.as_millis() as u64,
            });
            let said = line.send("Runtime.evaluate", given, time + Duration::from_millis(500));
            result(said.await.map_err(|why| slow(why, limit))?, false)
        };
        match once.await {
            // Chrome says the same when a script that acts had already run: so only for reading.
            Err(why)
                if how.reads
                    && tries < 3
                    && Instant::now() < until
                    && hits!(
                        "Cannot find context with specified id|No frame (?:for|with) given id found",
                        "i",
                        &why
                    ) => {}
            done => return done,
        }
    }
}

async fn call_for(
    line: &Line,
    world: &Value,
    script: &Script,
    given: &[Value],
    limit: Duration,
    handle: bool,
) -> Result<Value, String> {
    let given: Vec<Value> = given.iter().map(|value| json!({ "value": value })).collect();
    let call = json!({
        "functionDeclaration": script.text(), "executionContextId": world, "arguments": given,
        "returnByValue": !handle, "awaitPromise": false,
    });
    let said = line.send("Runtime.callFunctionOn", call, limit).await;
    result(said.map_err(|why| slow(why, limit))?, handle)
}

/// What a script that is a function gives back.
///
/// # Errors
/// The page is gone or busy, or the script failed.
pub async fn call(
    line: &Line,
    world: &Value,
    script: &Script,
    given: &[Value],
    limit: Duration,
) -> Result<Value, String> {
    call_for(line, world, script, given, limit, false).await
}

/// The thing itself that a function gives back, to use it in another command.
///
/// # Errors
/// As with `call`.
pub async fn thing(
    line: &Line,
    world: &Value,
    script: &Script,
    given: &[Value],
    limit: Duration,
) -> Result<Value, String> {
    call_for(line, world, script, given, limit, true).await
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_helpers_stand_in_the_scripts() {
        assert!(super::RESOLVE.text().starts_with("function (css, kind, fp) {"));
        assert!(super::RESOLVE.text().contains("const cssPath") && !super::RESOLVE.text().contains("HELPERS"));
        assert!(super::TEXT.text().ends_with("})()"));
    }
}
