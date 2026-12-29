//! Acting in JARVIS's Chrome (`control/browserAgent.ts`). Each action looks
//! first: the element is still the one JARVIS saw, on the same page, to be seen,
//! usable and not covered. It looks again afterwards, and what it saw is a part of
//! the answer. The guard has decided before; its rules about addresses, passwords
//! and files are looked at once more here.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use jarvis_base::text::{first, length};
use jarvis_base::time::{iso, now_ms};
use jarvis_base::{Url, hits, replaced};
use jarvis_core::plan::run::OUTCOME_UNKNOWN;
use jarvis_guard::Guard;
use jarvis_guard::web::{NO_CREDENTIALS, NOT_OBSERVED, is_private, problem, whole};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};

use super::Browser;
use super::line::{Done, Fault, Line, Port, Target};
use super::page::{
    CHANGES, ELEMENT, FILE_NAMES, FOCUS, READS, RESOLVE, SCROLL, SELECT, SELECTED, STATE, VALUE_IS, VISIBILITY, WATCH,
    call, evaluate, thing, world,
};
use super::refs::Element;
use super::tabs::{clean, clean_url};
use crate::report::{Report, check};

const MOST_TYPED: usize = 2_000;
const TO_WATCH: Duration = Duration::from_secs(2);
const DOWNLOAD_BEGINS: Duration = Duration::from_secs(5);
const DOWNLOAD_ENDS: Duration = Duration::from_secs(120);
const S: Duration = Duration::from_secs(1);

/// What an action did and what it saw afterwards.
#[derive(Clone, Debug, Default)]
pub struct Did {
    pub target: String,
    pub did: String,
    pub good: bool,
    pub evidence: String,
    /// The page afterwards: its address and its title.
    pub page: Option<(String, String)>,
    pub file: Option<PathBuf>,
}

impl Did {
    fn new(target: &str, did: String, (good, evidence): (bool, String)) -> Self {
        Self {
            target: target.to_owned(),
            did,
            good,
            evidence,
            ..Self::default()
        }
    }

    fn on(mut self, page: Option<&State>) -> Self {
        self.page = page.map(|page| (clean_url(&page.url, 300), clean(&page.title, 120)));
        self
    }

    /// Something on a page that is already known.
    pub fn seen(did: String, good: bool, evidence: &str, (url, title): (&str, &str)) -> Self {
        Self {
            page: Some((clean_url(url, 300), clean(title, 120))),
            ..Self::new("", did, (good, evidence.into()))
        }
    }

    /// The same page, after more was done there.
    #[must_use]
    pub fn now(self, did: String, good: bool, evidence: &str) -> Self {
        Self {
            did,
            good,
            evidence: evidence.into(),
            ..self
        }
    }

    pub fn report(&self, action: &str) -> Report {
        let mut report = Report::good(action)
            .with("target", self.target.as_str())
            .with("did", self.did.as_str());
        if let Some(file) = &self.file {
            report = report.with("file", file.to_string_lossy());
        }
        report = report.with("check", check(self.good, &self.evidence));
        if let Some((url, title)) = &self.page {
            report = report.with("page", json!({"url": url, "title": title}));
        }
        report
    }
}

/// What JARVIS asks Chrome for, and what may have happened when nobody can tell.
struct Change {
    did: String,
    may: &'static str,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct State {
    url: String,
    title: String,
    ready_state: String,
    time_origin: f64,
    scroll_y: f64,
}

impl State {
    fn is_loaded(&self) -> bool {
        self.ready_state != "loading"
    }
}

struct Loaded {
    page: Option<State>,
    /// Why it did not load.
    not: Option<String>,
}

fn without_place(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

fn small(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// What has to hold for an element before JARVIS touches it.
#[derive(Clone, Copy, Default)]
struct Needs {
    seen: bool,
    usable: bool,
    free: bool,
}

/// The site of an address, without "www.". `front`: only when it is the site's front page.
fn site(url: &str, front: bool) -> Option<String> {
    let url = Url::parse(url)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))?;
    let is_front = url.path() == "/" && url.query().is_none() && url.fragment().is_none();
    let host = url.host_str()?.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let port = url.port().map(|port| format!(":{port}")).unwrap_or_default();
    (is_front || !front).then(|| format!("{}://{host}{port}", url.scheme()))
}

impl Browser {
    /// The tabs, read again a few times when the network fails: that changes
    /// nothing. When it keeps failing after JARVIS asked for something, nobody
    /// knows whether that happened, and it is not tried again.
    async fn pages(&self, at: &Port, after: Option<&Change>) -> Done<Vec<Target>> {
        let mut tries = 0;
        loop {
            tries += 1;
            match at.pages().await {
                Err(Fault::NotThere { network, .. }) if tries <= 3 => {
                    tracing::warn!("reading Chrome's tabs failed ({network}); once more ({tries}/3)");
                    sleep(Duration::from_millis(250)).await;
                }
                Err(Fault::NotThere { network, why }) => {
                    let Some(change) = after else {
                        return Err(Fault::NotThere { why, network });
                    };
                    return Err(format!(
                        "{OUTCOME_UNKNOWN}: JARVIS lost contact with its Chrome after it asked it to {}, so it does not \
                         know whether that happened; {}. It was not tried again (network error: {network}).",
                        change.did, change.may
                    )
                    .into());
                }
                done => return done,
            }
        }
    }

    async fn tab(&self, at: &Port, id: &str, after: Option<&Change>) -> Done<Option<Target>> {
        Ok(self.pages(at, after).await?.into_iter().find(|page| page.id == id))
    }

    async fn choose_tab(&self, at: &Port, name: &str) -> Done<Target> {
        let mut tries = 0;
        let tab = loop {
            tries += 1;
            match self.one_tab(name, at).await {
                Err(Fault::NotThere { .. }) if tries <= 3 => sleep(Duration::from_millis(250)).await,
                done => break done?,
            }
        };
        tab.ok_or_else(|| {
            if name.is_empty() {
                "No tab is open.".into()
            } else {
                format!("No open tab matches \"{}\".", clean(name, 60)).into()
            }
        })
    }

    async fn state(&self, at: &Port, tab: &Target, limit: Duration) -> Done<State> {
        let line = at.line_to(tab).await?;
        let state = evaluate(&line, &STATE, limit, READS).await?;
        serde_json::from_value(state).map_err(|e| e.to_string().into())
    }

    /// Reads the tab until `is_there` holds, or the time to load is over.
    async fn wait_for(&self, at: &Port, id: &str, change: &Change, is_there: impl Fn(&State) -> bool) -> Done<Loaded> {
        let until = Instant::now() + self.to_load;
        let mut page = None;
        let mut trouble = None;
        while Instant::now() < until {
            let Some(tab) = self.tab(at, id, Some(change)).await? else {
                let not = Some("was closed before it had loaded".into());
                return Ok(Loaded { page, not });
            };
            let left = until.saturating_duration_since(Instant::now());
            match self.state(at, &tab, left.clamp(S / 2, 3 * S)).await {
                Ok(state) => {
                    trouble = None;
                    let is_there = is_there(&state);
                    page = Some(state);
                    if is_there {
                        return Ok(Loaded { page, not: None });
                    }
                }
                // Between two pages, or it does not answer.
                Err(why) => trouble = Some(clean(&why.to_string(), 120).trim_end_matches('.').to_owned()),
            }
            sleep(Duration::from_millis(150)).await;
        }
        let seen = match (trouble, &page) {
            (Some(why), _) => format!("Chrome did not answer in the tab: {why}"),
            (None, None) => "the page had not started to load".into(),
            (None, Some(page)) if page.url == "about:blank" => "the page had not started to load".into(),
            (None, Some(page)) if !page.is_loaded() => "it was still loading".into(),
            (None, Some(page)) => format!("last seen: {}", page.ready_state),
        };
        let seconds = self.to_load.as_secs_f64();
        let not = Some(format!("did not finish loading within {seconds} seconds ({seen})"));
        Ok(Loaded { page, not })
    }

    // ── Elements ─────────────────────────────────────────────────────────────

    fn element(&self, name: &str, kinds: &[&str], verb: &str) -> Done<Element> {
        let Some(element) = self.refs.get(name) else {
            return Err(NOT_OBSERVED.into());
        };
        if !kinds.contains(&element.info.kind.as_str()) {
            return Err(format!(
                "JARVIS can {verb} {} elements; {name} is a {}.",
                kinds.join(", "),
                element.info.kind
            )
            .into());
        }
        Ok(element)
    }

    async fn tab_of(&self, element: &Element) -> Done<(Port, Target)> {
        let at = self.chrome.checked().await?;
        match self.tab(&at, &element.tab, None).await? {
            Some(tab) => Ok((at, tab)),
            None => Err("The tab JARVIS looked at is closed.".into()),
        }
    }

    /// The element is there, the same one, on the same page, and as `needs` says. Its middle.
    async fn found(line: &Line, world: &Value, element: &Element, needs: Needs) -> Done<(f64, f64)> {
        const LOOK_AGAIN: &str = "Look at the page again (browser_page_structure).";
        let name = element.words();
        let info = &element.info;
        let given = [json!(info.css), json!(info.kind), json!(info.fp)];
        let found = call(line, world, &RESOLVE, &given, 3 * S).await?;
        if found["found"] != true {
            let why = found["why"].as_str().unwrap_or("it is not there");
            return Err(format!("JARVIS did not act on the {name}: {why}. {LOOK_AGAIN}").into());
        }
        if without_place(found["url"].as_str().unwrap_or_default()) != without_place(&element.page) {
            return Err(format!("The tab shows another page than when JARVIS looked at it. {LOOK_AGAIN}").into());
        }
        if needs.seen && found["visible"] != true {
            return Err(format!("JARVIS did not act: the {name} cannot be seen on the page.").into());
        }
        if needs.usable && found["disabled"] == true {
            return Err(format!("JARVIS did not act: the {name} is disabled.").into());
        }
        if needs.free && found["covered"] == true {
            return Err(format!("JARVIS did not act: something on the page covers the {name}.").into());
        }
        Ok((
            found["x"].as_f64().unwrap_or_default(),
            found["y"].as_f64().unwrap_or_default(),
        ))
    }

    async fn press(line: &Line, (x, y): (f64, f64), watched: Option<&Watched>) -> Done<()> {
        let mouse = |kind: &str| json!({"type": kind, "x": x, "y": y, "button": "left", "clickCount": 1});
        let event = "Input.dispatchMouseEvent";
        line.send(event, json!({"type": "mouseMoved", "x": x, "y": y}), 2 * S)
            .await?;
        line.send(event, mouse("mousePressed"), 2 * S).await?;
        let asks = || watched.is_some_and(|watched| watched.dialog(line).is_some());
        Ok(line.send_unless(event, mouse("mouseReleased"), 10 * S, asks).await?)
    }

    async fn enter(line: &Line, watched: &Watched) -> Done<()> {
        let mut key = json!({"type": "keyDown", "text": "\r", "key": "Enter", "code": "Enter",
                             "windowsVirtualKeyCode": 13, "nativeVirtualKeyCode": 13});
        let event = "Input.dispatchKeyEvent";
        let asks = || watched.dialog(line).is_some();
        line.send_unless(event, key.clone(), 10 * S, asks).await?;
        if !asks() {
            key["type"] = "keyUp".into();
            if let Some(key) = key.as_object_mut() {
                key.remove("text");
            }
            // The page can be gone by now.
            let _ = line.send(event, key, 2 * S).await;
        }
        Ok(())
    }

    async fn watch(&self, at: &Port, line: &Line, world: &Value, element: &Element) -> Done<Watched> {
        let state = evaluate(line, &STATE, 2 * S, READS).await?;
        let state = serde_json::from_value(state).map_err(|e| e.to_string())?;
        let pages = self.pages(at, None).await?.into_iter().map(|page| page.id).collect();
        line.send("Page.enable", json!({}), 2 * S).await?;
        call(line, world, &WATCH, &[json!(element.info.css)], 2 * S).await?;
        Ok(Watched { state, pages })
    }

    /// What a click or Enter changed, looked at for two seconds: a dialog, a new
    /// tab, a new page, the address, a tick, the page itself, the cursor.
    async fn changed(
        &self,
        at: &Port,
        (line, world): (&Line, &Value),
        element: &Element,
        before: &Watched,
        change: &Change,
    ) -> Done<((bool, String), Option<State>)> {
        let until = Instant::now() + TO_WATCH;
        while Instant::now() < until {
            sleep(Duration::from_millis(100)).await;
            if let Some(asks) = before.dialog(line) {
                return Ok((
                    (
                        true,
                        format!(
                            "the page opened a dialog saying \"{asks}\" — JARVIS does not answer page dialogs; please \
                             answer it in Chrome"
                        ),
                    ),
                    None,
                ));
            }
            let pages = self.pages(at, Some(change)).await?;
            if let Some(new) = pages.iter().find(|page| !before.pages.contains(&page.id)) {
                return Ok(((true, format!("a new tab opened ({})", clean_url(&new.url, 150))), None));
            }
            let now = match call(line, world, &CHANGES, &[json!(element.info.css)], S).await {
                Ok(now) => now,
                Err(why) if why.contains("did not answer within") => continue,
                Err(_) if before.dialog(line).is_some() => continue,
                Err(_) => {
                    // The page is gone: the click opened another one.
                    let origin = before.state.time_origin;
                    let is_new = |page: &State| (page.time_origin - origin).abs() > 0.0 && page.is_loaded();
                    let loaded = Box::pin(self.wait_for(at, &element.tab, change, is_new)).await?;
                    let url = loaded
                        .page
                        .as_ref()
                        .map(|page| clean_url(&page.url, 150))
                        .unwrap_or_default();
                    let saw = match loaded.not {
                        None => (true, format!("the page went to {url}")),
                        Some(why) => (false, format!("the page started to change but {why}")),
                    };
                    return Ok((saw, loaded.page));
                }
            };
            let url = now["url"].as_str().unwrap_or_default();
            let saw = if url != before.state.url {
                format!("the address changed to {}", clean_url(url, 150))
            } else if now["checkedChanged"] == true {
                let now = if now["checked"] == true { "checked" } else { "unchecked" };
                format!("it is now {now}")
            } else if let Some(n) = now["mutations"].as_u64().filter(|n| *n > 0) {
                format!(
                    "the page changed ({})",
                    small(usize::try_from(n).unwrap_or(0), "update")
                )
            } else if element.info.kind == "field" && now["focused"] == true {
                "the field has the focus".into()
            } else {
                continue;
            };
            return Ok(((true, saw), None));
        }
        let seconds = TO_WATCH.as_secs();
        Ok((
            (false, format!("nothing on the page changed within {seconds} seconds")),
            None,
        ))
    }

    /// The names of a page end when another one is there.
    fn left(&self, element: &Element, now: Option<&State>) {
        if now.is_some_and(|now| now.url != element.page) {
            self.refs.forget(&element.tab);
        }
    }

    pub async fn click(&self, name: &str) -> Done<Did> {
        let element = self.element(name, &["link", "button", "field", "heading"], "click")?;
        if element.info.kind == "link" && element.info.download {
            return Err(
                "That link downloads a file: use browser_download, which saves it in the JARVIS download folder."
                    .into(),
            );
        }
        let (at, tab) = self.tab_of(&element).await?;
        let name = element.words();
        let _turn = self.turn(&tab.id).await;
        at.bring_forward(&tab.id).await?;
        let line = at.line_to(&tab).await?;
        let world = world(&line, 3 * S).await?;
        let needs = Needs {
            seen: true,
            usable: true,
            free: true,
        };
        let place = Self::found(&line, &world, &element, needs).await?;
        let watched = Box::pin(self.watch(&at, &line, &world, &element)).await?;
        Self::press(&line, place, Some(&watched)).await?;
        let change = Change {
            did: format!("click the {name}"),
            may: "the click may have worked",
        };
        let (saw, page) = Box::pin(self.changed(&at, (&line, &world), &element, &watched, &change)).await?;
        self.left(&element, page.as_ref());
        Ok(Did::new(&name, format!("clicked the {name}"), saw).on(page.as_ref()))
    }

    pub async fn type_into(&self, name: &str, text: &str, clear: bool, enter: bool) -> Done<Did> {
        let element = self.element(name, &["field"], "type into")?;
        if element.info.credential {
            return Err(NO_CREDENTIALS.into());
        }
        if text.is_empty() {
            return Err("Say what to type.".into());
        }
        let long = length(text);
        if long > MOST_TYPED {
            return Err(format!("JARVIS types at most {MOST_TYPED} characters at a time.").into());
        }
        let (at, tab) = self.tab_of(&element).await?;
        let name = element.words();
        let _turn = self.turn(&tab.id).await;
        at.bring_forward(&tab.id).await?;
        let line = at.line_to(&tab).await?;
        let world = world(&line, 3 * S).await?;
        let needs = Needs {
            seen: true,
            usable: true,
            free: false,
        };
        Self::found(&line, &world, &element, needs).await?;
        let css = json!(element.info.css);
        let focus = call(&line, &world, &FOCUS, &[css.clone(), json!(clear)], 2 * S).await?;
        if focus["editable"] != true {
            return Err(format!("The {name} does not take typed text.").into());
        }
        if focus["focused"] != true {
            return Err(format!("JARVIS could not put the cursor in the {name}.").into());
        }
        line.send("Input.insertText", json!({ "text": text }), 3 * S).await?;
        let holds = call(&line, &world, &VALUE_IS, &[css, json!(text), json!(clear)], 2 * S).await?;
        let did = format!("typed {} into the {name}", small(long, "character"));
        if holds != true {
            return Ok(Did::new(
                &name,
                did,
                (false, "the field does not hold what was typed".into()),
            ));
        }
        if !enter {
            let saw = format!("the field holds the {long} characters typed");
            return Ok(Did::new(&name, did, (true, saw)));
        }
        let watched = Box::pin(self.watch(&at, &line, &world, &element)).await?;
        Self::enter(&line, &watched).await?;
        let change = Change {
            did: format!("press Enter in the {name}"),
            may: "Enter may have been taken",
        };
        let ((good, saw), page) = Box::pin(self.changed(&at, (&line, &world), &element, &watched, &change)).await?;
        self.left(&element, page.as_ref());
        let saw = (good, format!("the field held the text; after Enter {saw}"));
        Ok(Did::new(&name, format!("{did} and pressed Enter"), saw).on(page.as_ref()))
    }

    pub async fn select(&self, name: &str, option: &str) -> Done<Did> {
        let element = self.element(name, &["field"], "choose in")?;
        let name = element.words();
        if !element
            .info
            .field
            .as_deref()
            .is_some_and(|kind| kind.starts_with("select"))
        {
            return Err(format!("The {name} is not a list to choose from.").into());
        }
        if jarvis_base::numbers::trim(option).is_empty() {
            return Err("Say which option to choose.".into());
        }
        let (at, tab) = self.tab_of(&element).await?;
        let _turn = self.turn(&tab.id).await;
        at.bring_forward(&tab.id).await?;
        let line = at.line_to(&tab).await?;
        let world = world(&line, 3 * S).await?;
        let needs = Needs {
            seen: true,
            usable: true,
            free: false,
        };
        Self::found(&line, &world, &element, needs).await?;
        let css = json!(element.info.css);
        let chosen = call(&line, &world, &SELECT, &[css.clone(), json!(option)], 2 * S).await?;
        if chosen["ok"] != true {
            let offers: Vec<String> = chosen["options"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|one| Some(clean(one.as_str()?, 40)))
                .collect();
            let offers = if offers.is_empty() {
                String::new()
            } else {
                format!("; it offers: {}", offers.join(", "))
            };
            let why = chosen["why"].as_str().unwrap_or("no such option");
            return Err(format!("JARVIS did not choose: the {name} — {why}{offers}.").into());
        }
        let now = call(&line, &world, &SELECTED, &[css], 2 * S).await?;
        let text = clean(chosen["text"].as_str().unwrap_or_default(), 60);
        let saw = if now == chosen["value"] {
            (true, format!("the list now shows \"{text}\""))
        } else {
            (false, "the list did not keep the choice".into())
        };
        Ok(Did::new(&name, format!("chose \"{text}\" in the {name}"), saw))
    }

    /// To an element, or the page up, down, to its top or its end.
    pub async fn scroll(&self, name: &str, direction: &str, tab: &str) -> Done<Did> {
        let element = match name {
            "" => None,
            name => Some(self.element(
                name,
                &["link", "button", "field", "heading", "table", "form"],
                "scroll to",
            )?),
        };
        let (at, tab) = match &element {
            Some(element) => self.tab_of(element).await?,
            None => {
                let at = self.chrome.checked().await?;
                let tab = self.choose_tab(&at, tab).await?;
                (at, tab)
            }
        };
        let _turn = self.turn(&tab.id).await;
        let line = at.line_to(&tab).await?;
        let world = world(&line, 3 * S).await?;
        let mut css = "";
        if let Some(element) = &element {
            Self::found(&line, &world, element, Needs::default()).await?;
            css = &element.info.css;
        }
        let moved = call(&line, &world, &SCROLL, &[json!(css), json!(direction)], 2 * S).await?;
        if moved["ok"] != true {
            let why = moved["why"].as_str().unwrap_or("the element is not there");
            return Err(format!("JARVIS did not scroll: {why}.").into());
        }
        if let Some(element) = &element {
            let name = element.words();
            let saw = if moved["inView"] == true {
                (true, format!("the {name} is in view"))
            } else {
                (false, "the element is still out of view".into())
            };
            return Ok(Did::new(&name, format!("scrolled to the {name}"), saw));
        }
        let n = |name: &str| moved[name].as_f64().unwrap_or_default();
        let (before, after, end) = (n("before"), n("after"), n("max"));
        let saw = if (after - before).abs() > 0.0 {
            let (after, before) = (after.round(), before.round());
            (
                true,
                format!("the page is now {after} pixels from the top (it was {before})"),
            )
        } else if matches!(direction, "up" | "top") && after <= 0.0 {
            (true, "the page is already at the top".into())
        } else if matches!(direction, "down" | "bottom") && after >= end - 1.0 {
            (true, "the page is already at the bottom".into())
        } else {
            (
                false,
                "the page did not move; it may scroll inside a panel — name an element to scroll to".into(),
            )
        };
        Ok(Did::new(
            &format!("the page {direction}"),
            format!("scrolled {direction}"),
            saw,
        ))
    }

    // ── Pages and tabs ───────────────────────────────────────────────────────

    /// `go`, `back`, `forward` or `reload`.
    pub async fn navigate(&self, action: &str, url: &str, tab: &str) -> Done<Did> {
        if !matches!(action, "go" | "back" | "forward" | "reload") {
            return Err(format!("Unknown browser_navigate action \"{}\".", clean(action, 20)).into());
        }
        let url = whole(url);
        if action == "go"
            && let Some(why) = problem(&url, false)
        {
            return Err(why.into());
        }
        // Only an address without a named tab starts Chrome: everything else needs a page that is there.
        let at = if action == "go" && tab.is_empty() {
            self.chrome.ensure().await?
        } else {
            self.chrome.checked().await?
        };
        let target = self.choose_tab(&at, tab).await?;
        let title = clean(&target.title, 80);
        let _turn = self.turn(&target.id).await;
        let before = self.state(&at, &target, 3 * S).await?.time_origin;
        let line = at.line_to(&target).await?;
        let shown = clean_url(&url, 150);
        let (did, change, may) = match action {
            "go" => {
                let gone = line.send("Page.navigate", json!({ "url": url }), 10 * S).await?;
                if let Some(why) = gone["errorText"].as_str().filter(|why| !why.is_empty()) {
                    return Err(format!("Chrome could not open {shown}: {}.", clean(why, 80)).into());
                }
                (
                    format!("opened {shown}"),
                    format!("open {shown}"),
                    "the page may have opened",
                )
            }
            "reload" => {
                line.send("Page.reload", json!({}), 5 * S).await?;
                (
                    "reloaded the page".into(),
                    "reload the page".into(),
                    "it may have happened",
                )
            }
            _ => (format!("went {action}"), format!("go {action}"), "it may have happened"),
        };
        let mut to = String::new();
        if matches!(action, "back" | "forward") {
            let past = line.send("Page.getNavigationHistory", json!({}), 3 * S).await?;
            let now = past["currentIndex"].as_i64().unwrap_or_default();
            let wanted = usize::try_from(if action == "back" { now - 1 } else { now + 1 });
            let entry = wanted.ok().and_then(|n| past["entries"].get(n));
            let Some(entry) = entry else {
                return Err(format!("There is no page to go {action} to in this tab.").into());
            };
            to = entry["url"].as_str().unwrap_or_default().to_owned();
            line.send("Page.navigateToHistoryEntry", json!({"entryId": entry["id"]}), 5 * S)
                .await?;
        }
        drop(line);
        self.refs.forget(&target.id);
        let change = Change { did: change, may };
        let is_there = |page: &State| {
            page.is_loaded()
                && if to.is_empty() {
                    (page.time_origin - before).abs() > 0.0
                } else {
                    page.url == to
                }
        };
        let loaded = Box::pin(self.wait_for(&at, &target.id, &change, is_there)).await?;
        let page = loaded.page.unwrap_or_default();
        let saw = if let Some(why) = loaded.not {
            (false, format!("the page {why}"))
        } else if page.url.starts_with("chrome-error://") {
            (
                false,
                "Chrome could not load the page (the tab shows an error page)".into(),
            )
        } else if action == "go" && is_private(&page.url) && !is_private(&url) {
            return Ok(Box::pin(self.leave(&at, &target, &title, did, &page.url)).await);
        } else if action == "reload" {
            (true, "the page loaded again".into())
        } else {
            let host = |url: &str| {
                Url::parse(url)
                    .ok()
                    .map(|url| (url.host_str().map(str::to_owned), url.port()))
            };
            let is_other = action == "go" && host(&page.url) != host(&url);
            let on = if is_other {
                " (the site sent it on to another address)"
            } else {
                ""
            };
            (true, format!("the tab shows {}{on}", clean_url(&page.url, 200)))
        };
        Ok(Did::new(&title, did, saw).on(Some(&page)))
    }

    /// A public page that sends the tab on to a router or a server at home is not followed.
    async fn leave(&self, at: &Port, tab: &Target, title: &str, did: String, landed: &str) -> Did {
        if let Ok(line) = at.line_to(tab).await {
            let _ = line.send("Page.navigate", json!({"url": "about:blank"}), 5 * S).await;
        }
        self.refs.forget(&tab.id);
        let change = Change {
            did: "clear the tab".into(),
            may: "it may have been cleared",
        };
        let _ = self
            .wait_for(at, &tab.id, &change, |page| page.url == "about:blank")
            .await;
        let blank = State {
            url: "about:blank".into(),
            ..State::default()
        };
        let landed = clean_url(landed, 80);
        let saw = format!(
            "the site sent the tab on to a local network address ({landed}); JARVIS did not stay there and cleared the \
             tab"
        );
        Did::new(title, did, (false, saw)).on(Some(&blank))
    }

    /// What it did, and the new tab.
    pub async fn new_tab(&self, url: &str) -> Done<(Did, Target)> {
        let url = match whole(url) {
            empty if empty.is_empty() => "about:blank".to_owned(),
            url => url,
        };
        if let Some(why) = problem(&url, true) {
            return Err(why.into());
        }
        let is_blank = url == "about:blank";
        let shown = clean_url(&url, 150);
        let with = if is_blank {
            String::new()
        } else {
            format!(" with {shown}")
        };
        let at = self.chrome.ensure().await?;
        let made = at.open(&url).await?;
        let change = Change {
            did: format!("open a new tab{with}"),
            may: "the tab may have opened",
        };
        let did = format!("opened a new tab{with}");
        let target = clean_url(&url, 160);
        if is_blank {
            let saw = match self.tab(&at, &made.id, Some(&change)).await? {
                Some(_) => (true, "a new tab shows about:blank".into()),
                None => (false, "the new tab could not be found again".into()),
            };
            return Ok((Did::new(&target, did, saw), made));
        }
        let is_there = |page: &State| page.is_loaded() && page.url != "about:blank";
        let loaded = Box::pin(self.wait_for(&at, &made.id, &change, is_there)).await?;
        let page = loaded.page.unwrap_or_default();
        let saw = if let Some(why) = loaded.not {
            (false, format!("the new tab {why}"))
        } else if page.url.starts_with("chrome-error://") {
            (
                false,
                format!("Chrome could not load {shown} (the tab shows an error page)"),
            )
        } else {
            (true, format!("a new tab shows {}", clean_url(&page.url, 150)))
        };
        Ok((Did::new(&target, did, saw).on(Some(&page)), made))
    }

    /// For the owner's eyes: Chrome itself, or a page in a new tab. The front page
    /// of a site that is open already comes forward instead of a second one.
    pub async fn show(&self, page: Option<&str>) -> Done<(Port, Target)> {
        if let Some(why) = page.and_then(|url| problem(url, false)) {
            return Err(why.into());
        }
        let at = self.chrome.ensure().await?;
        let before = at.pages().await?;
        let front = page.and_then(|url| site(url, true));
        let open = front.and_then(|front| before.iter().find(|tab| site(&tab.url, false).as_ref() == Some(&front)));
        let tab = match (open, page) {
            (Some(tab), _) => tab.clone(),
            (None, Some(url)) => at.open(url).await?,
            (None, None) => match before.first() {
                Some(tab) => tab.clone(),
                None => at.open("about:blank").await?,
            },
        };
        at.bring_forward(&tab.id).await?;
        // A Chrome that has just started shows one empty tab. It is not left behind.
        if let [only] = before.as_slice()
            && only.url == "about:blank"
            && page.is_some()
            && only.id != tab.id
        {
            let _ = at.close(&only.id).await;
        }
        Ok((at, tab))
    }

    /// The tab a name means, for switching to it or closing it.
    pub async fn named_tab(&self, name: &str) -> Done<(Port, Target)> {
        let at = self.chrome.checked().await?;
        let tab = self.choose_tab(&at, name).await?;
        Ok((at, tab))
    }

    pub async fn switch(&self, at: &Port, tab: &Target) -> Done<Did> {
        let title = clean(&tab.title, 80);
        let _turn = self.turn(&tab.id).await;
        at.bring_forward(&tab.id).await?;
        sleep(Duration::from_millis(150)).await;
        let line = at.line_to(tab).await?;
        let saw = if evaluate(&line, &VISIBILITY, 2 * S, READS).await? == "visible" {
            (true, "the tab is on screen".into())
        } else {
            (false, "the tab is not on screen (is Chrome minimized?)".into())
        };
        Ok(Did::new(&title, format!("switched to the tab \"{title}\""), saw))
    }

    /// Closes a tab, after it was looked at whether that is allowed. With the last
    /// tab Chrome would end, so an empty one is opened first.
    pub async fn close_tab(&self, at: &Port, tab: &Target) -> Done<Did> {
        let title = clean(&tab.title, 80);
        let _turn = self.turn(&tab.id).await;
        let change = Change {
            did: format!("close the tab \"{title}\""),
            may: "it may have closed",
        };
        let mut gone = false;
        {
            let _one_at_a_time = self.closing.lock().await;
            let pages = at.pages().await?;
            if matches!(pages.as_slice(), [only] if only.id == tab.id) {
                at.open("about:blank").await?;
            }
            at.close(&tab.id).await?;
            // Chrome lists it for a moment longer.
            for _ in 0..20 {
                gone = self.tab(at, &tab.id, Some(&change)).await?.is_none();
                if gone {
                    break;
                }
                sleep(Duration::from_millis(100)).await;
            }
        }
        self.refs.forget(&tab.id);
        let saw = if gone {
            "the tab is gone"
        } else {
            "the tab is still open"
        };
        Ok(Did::new(
            &title,
            format!("closed the tab \"{title}\""),
            (gone, saw.into()),
        ))
    }

    // ── Pictures and files ───────────────────────────────────────────────────

    /// A picture of the tab, for the owner: it stays on this PC.
    pub async fn picture(&self, tab: &str) -> Done<Did> {
        let at = self.chrome.checked().await?;
        let tab = self.choose_tab(&at, tab).await?;
        let _turn = self.turn(&tab.id).await;
        let line = at.line_to(&tab).await?;
        let shot = line
            .send("Page.captureScreenshot", json!({"format": "png"}), 10 * S)
            .await?;
        drop(line);
        let png = BASE64_STANDARD
            .decode(shot["data"].as_str().unwrap_or_default())
            .unwrap_or_default();
        let name = format!("browser-{}.png", replaced!(&iso(now_ms()), "[:.]", "g", "-"));
        let file = self.pictures.join(&name);
        let written = std::fs::create_dir_all(&self.pictures)
            .and_then(|()| std::fs::write(&file, &png))
            .and_then(|()| std::fs::metadata(&file));
        let written = written
            .map_err(|e| format!("the picture could not be saved: {e}"))?
            .len();
        let is_whole = png.starts_with(b"\x89PNG\r\n\x1a\n") && written == png.len() as u64;
        let saw = if is_whole {
            let kb = (png.len() as f64 / 1024.0).round().max(1.0);
            (true, format!("{kb} KB image saved as {name}"))
        } else {
            (false, "the saved file is not a complete image".into())
        };
        let did = "took a screenshot of the tab (saved on this PC, not sent anywhere)";
        Ok(Did {
            file: Some(file),
            ..Did::new(&clean(&tab.title, 80), did.into(), saw)
        })
    }

    pub async fn download(&self, name: &str) -> Done<Did> {
        let element = self.element(name, &["link"], "download from")?;
        if element
            .info
            .href
            .as_deref()
            .is_some_and(|to| hits!("^javascript:", "i", to))
        {
            return Err("JARVIS does not download from a javascript: link.".into());
        }
        let (at, tab) = self.tab_of(&element).await?;
        let name = element.words();
        let folder = &self.downloads;
        std::fs::create_dir_all(folder).map_err(|e| format!("the download folder could not be made: {e}"))?;
        let _turn = self.turn(&tab.id).await;
        let chrome = at.line_to_chrome().await?;
        let into = json!({"behavior": "allowAndName", "downloadPath": folder.to_string_lossy(), "eventsEnabled": true});
        chrome.send("Browser.setDownloadBehavior", into, 3 * S).await?;
        let done = Box::pin(self.fetch(&at, &tab, &chrome, &element, folder)).await;
        let _ = chrome
            .send("Browser.setDownloadBehavior", json!({"behavior": "default"}), 2 * S)
            .await;
        let (file, saw) = done?;
        let did = format!("clicked the {name} to download it");
        Ok(Did {
            file,
            ..Did::new(&name, did, saw)
        })
    }

    async fn fetch(
        &self,
        at: &Port,
        tab: &Target,
        chrome: &Line,
        element: &Element,
        folder: &Path,
    ) -> Done<(Option<PathBuf>, (bool, String))> {
        at.bring_forward(&tab.id).await?;
        {
            let line = at.line_to(tab).await?;
            let world = world(&line, 3 * S).await?;
            let needs = Needs {
                seen: true,
                usable: true,
                free: true,
            };
            let place = Self::found(&line, &world, element, needs).await?;
            Self::press(&line, place, None).await?;
        }
        let until = Instant::now() + DOWNLOAD_BEGINS;
        let begun = loop {
            if let Some(begun) = chrome.told("Browser.downloadWillBegin").into_iter().next() {
                break begun;
            }
            if Instant::now() > until {
                return Ok((None, (false, "clicking it did not start a download".into())));
            }
            sleep(Duration::from_millis(100)).await;
        };
        let id = begun["guid"].as_str().unwrap_or_default().to_owned();
        let until = Instant::now() + DOWNLOAD_ENDS;
        let end = loop {
            let told = chrome.told("Browser.downloadProgress").into_iter();
            let mut ends = told.filter(|one| one["guid"] == *id && one["state"] != "inProgress");
            if let Some(end) = ends.next_back() {
                break end;
            }
            if Instant::now() > until {
                return Ok((None, (false, "the download did not finish within 2 minutes".into())));
            }
            sleep(Duration::from_millis(150)).await;
        };
        if end["state"] != "completed" {
            return Ok((None, (false, "Chrome cancelled the download".into())));
        }
        let file = free_place(
            folder,
            &safe_name(begun["suggestedFilename"].as_str().unwrap_or_default()),
        );
        // Chrome names it by its own number, which is no path.
        let is_plain = !id.is_empty() && id.chars().all(|sign| sign.is_ascii_alphanumeric() || sign == '-');
        if !is_plain {
            return Err("the downloaded file could not be kept: Chrome gave it no name".into());
        }
        let size = std::fs::rename(folder.join(&id), &file)
            .and_then(|()| std::fs::metadata(&file))
            .map_err(|e| format!("the downloaded file could not be kept: {e}"))?
            .len();
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        #[allow(clippy::cast_precision_loss)]
        let is_whole = end["totalBytes"]
            .as_f64()
            .is_none_or(|all| all <= 0.0 || (all - size as f64).abs() < 0.5);
        let saw = if is_whole {
            (true, format!("{name} ({size} bytes) is in {}", folder.display()))
        } else {
            (false, format!("{name} has {size} of {} bytes", end["totalBytes"]))
        };
        Ok((Some(file), saw))
    }

    /// Puts a file into a file field. Nothing is sent until the form is.
    pub async fn upload(&self, name: &str, path: &str, guard: &Guard) -> Done<Did> {
        let element = self.element(name, &["field"], "upload into")?;
        let name = element.words();
        if element.info.field.as_deref() != Some("file") {
            return Err(format!("The {name} is not a file field.").into());
        }
        let file = {
            let files = guard.files();
            if let Some(why) = files.upload_problem(path) {
                return Err(why.into());
            }
            files.real(&files.resolve(path))
        };
        let (at, tab) = self.tab_of(&element).await?;
        let _turn = self.turn(&tab.id).await;
        let line = at.line_to(&tab).await?;
        let world = world(&line, 3 * S).await?;
        // A file field is often hidden behind a button.
        let needs = Needs {
            usable: true,
            ..Needs::default()
        };
        Self::found(&line, &world, &element, needs).await?;
        let css = [json!(element.info.css)];
        let field = thing(&line, &world, &ELEMENT, &css, 2 * S).await?;
        let put = json!({"files": [file], "objectId": field});
        let put = line.send("DOM.setFileInputFiles", put, 5 * S).await;
        let _ = line
            .send("Runtime.releaseObject", json!({ "objectId": field }), 2 * S)
            .await;
        put?;
        let names = call(&line, &world, &FILE_NAMES, &css, 2 * S).await?;
        let file = jarvis_base::paths::HERE.name(&file);
        let is_in = names
            .as_array()
            .is_some_and(|names| names.iter().any(|name| name == file));
        let saw = if is_in {
            (true, format!("the field holds {file}"))
        } else {
            (false, "the field does not list the file".into())
        };
        let did = format!("put {file} in the {name} (nothing is sent until the form is submitted)");
        Ok(Did::new(&name, did, saw))
    }
}

/// How the page was before a click.
struct Watched {
    state: State,
    pages: HashSet<String>,
}

impl Watched {
    /// What a dialog of the page asks.
    fn dialog(&self, line: &Line) -> Option<String> {
        let told = line.told("Page.javascriptDialogOpening").into_iter().next()?;
        Some(clean(told["message"].as_str().unwrap_or_default(), 120))
    }
}

/// A name that Windows takes, without a path in it.
fn safe_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = replaced!(name, r#"[\x00-\x1f<>:"|?*]"#, "g", "_");
    let name = replaced!(&name, r"^[.\s]+", "", "");
    let name = first(name.trim(), 120).trim_end_matches(['.', ' ']);
    if name.is_empty() || hits!(r"^(con|prn|aux|nul|com\d|lpt\d)(\..*)?$", "i", name) {
        let name = if name.is_empty() {
            now_ms().to_string()
        } else {
            name.to_owned()
        };
        return format!("download-{name}");
    }
    name.to_owned()
}

/// "report (1).txt" when there is a report.txt.
fn free_place(folder: &Path, name: &str) -> PathBuf {
    let ending = Path::new(name)
        .extension()
        .map(|end| format!(".{}", end.to_string_lossy()));
    let ending = ending.unwrap_or_default();
    let stem = name.strip_suffix(ending.as_str()).unwrap_or(name);
    let mut place = folder.join(name);
    let mut n = 0;
    while place.exists() {
        n += 1;
        place = folder.join(format!("{stem} ({n}){ending}"));
    }
    place
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_gets_a_name_windows_takes() {
        assert_eq!(safe_name("report.txt"), "report.txt");
        assert_eq!(safe_name(r"..\..\x\evil?.exe"), "evil_.exe");
        assert!(safe_name("/etc/...").starts_with("download-1"));
        assert_eq!(safe_name("CON.txt"), "download-CON.txt");
        assert_eq!(safe_name("a. . "), "a");
    }
}
