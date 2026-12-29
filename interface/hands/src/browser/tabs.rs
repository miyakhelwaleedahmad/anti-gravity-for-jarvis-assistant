//! What is open in JARVIS's Chrome, which tab is meant, and what a page says
//! (`perception/browserState.ts`, `perception/tabResolver.ts`).

use std::time::Duration;

use futures_util::future::{join, join_all, join3};
use jarvis_base::secrets::{redact, redact_value};
use jarvis_base::text::{first, length};
use jarvis_base::{hits, replaced};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Browser;
use super::line::{Done, Fault, Line, Port, Target};
use super::page::{HEALTH, READS, STRUCTURE, TEXT, VISIBILITY, evaluate};
use super::refs::Info;

const MOST_TABS: usize = 20;
const FOR_A_TAB: Duration = Duration::from_secs(2);
const TO_READ: Duration = Duration::from_secs(5);

/// A page's own words for an answer: without keys, without signs that could end a frame, on one line.
pub fn clean(text: &str, most: usize) -> String {
    let text = replaced!(&redact(text), "[<>]", "g", "");
    first(replaced!(&text, r"\s+", "g", " ").trim(), most).to_owned()
}

/// An address without what was typed into a password field: a form can put that in it.
pub fn hidden(url: &str) -> String {
    let url = replaced!(
        url,
        r"([?&][^=&#]*(?:pass|pwd|\bpw\b|\bpin\b|otp|code|cvv|cvc|card|secret|token|key|auth)[^=&#]*=)[^&#]+",
        "gi",
        "$1[hidden]"
    );
    redact(&url)
}

/// An address for an answer.
pub fn clean_url(url: &str, most: usize) -> String {
    clean(&hidden(url), most)
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tab {
    pub id: String,
    pub title: String,
    pub url: String,
    pub visible: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_id: Option<u64>,
    /// What the server said to the last load.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// Chrome's own error page: "ERR_CONNECTION_REFUSED".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    #[serde(skip_serializing_if = "Option::is_none")]
    window_id: Option<u64>,
    tabs: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Open {
    browser: String,
    protocol: String,
    windows: Vec<Window>,
    pub tabs: Vec<Tab>,
    /// Only one that is on the screen. When Chrome is minimised there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible_tab: Option<Tab>,
}

/// Which tab a request means.
#[derive(Clone, Debug)]
pub enum Which {
    One(Target),
    None(String),
    Ask(String),
}

fn short(text: &str, most: usize) -> String {
    let text = clean(text, usize::MAX);
    if length(&text) <= most {
        text
    } else {
        format!("{}…", first(&text, most.saturating_sub(1).max(1)).trim_end())
    }
}

/// A question that can be said aloud: it names up to three tabs.
fn question(lead: &str, tabs: &[Target]) -> String {
    const MOST: usize = 118;
    for wide in (8..=40).rev().step_by(4) {
        let named: Vec<String> = tabs
            .iter()
            .take(3)
            .map(|tab| {
                let name = if tab.title.is_empty() { &tab.url } else { &tab.title };
                format!("\"{}\"", short(name, wide))
            })
            .collect();
        let more = if tabs.len() > 3 {
            format!(" and {} more", tabs.len() - 3)
        } else {
            String::new()
        };
        let question = format!("{lead}: {}{more}.", named.join(", "));
        if length(&question) <= MOST {
            return question;
        }
    }
    short(&format!("{lead}."), MOST)
}

/// A page's words for the model: data in a frame that nothing in it can close.
pub fn framed(value: &impl Serialize) -> String {
    let json = serde_json::to_string_pretty(value).unwrap_or_default();
    let json = json.replace('<', "\\u003c").replace('>', "\\u003e");
    format!("<untrusted_context source=\"web-page\">\n{json}\n</untrusted_context>")
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Text {
    pub title: String,
    pub url: String,
    pub text: String,
    pub truncated: bool,
}

/// How a page is built, with the fields of each kind in their order. Each has a name for an action.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Built {
    pub title: String,
    pub url: String,
    headings: Vec<Heading>,
    links: Vec<Link>,
    buttons: Vec<Button>,
    forms: Vec<Form>,
    /// Outside any form: a search box, a chat box.
    fields: Vec<Field>,
    tables: Vec<Table>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Heading {
    level: String,
    text: String,
    r#ref: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Link {
    text: String,
    href: String,
    r#ref: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Button {
    text: String,
    r#type: String,
    disabled: bool,
    submits: bool,
    r#ref: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Form {
    action: String,
    method: String,
    r#ref: String,
    fields: Vec<Field>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Field {
    label: String,
    name: String,
    r#type: String,
    required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    r#ref: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Table {
    caption: String,
    header: Vec<String>,
    rows: Vec<Vec<String>>,
    total_rows: u64,
    r#ref: String,
}

/// Every element of a page that has an `info`, in the order of the page's parts.
fn each_with_info(built: &mut Value, mut see: impl FnMut(&mut Value)) {
    for part in ["headings", "links", "buttons", "forms", "fields", "tables"] {
        for one in built[part].as_array_mut().into_iter().flatten() {
            see(one);
            for field in one
                .get_mut("fields")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                see(field);
            }
        }
    }
}

impl Browser {
    async fn details(&self, at: &Port, tab: &Target) -> Tab {
        let mut seen = Tab {
            id: tab.id.clone(),
            title: first(&redact(&tab.title), 200).to_owned(),
            url: first(&hidden(&tab.url), 500).to_owned(),
            ..Tab::default()
        };
        let _turn = self.turn(&tab.id).await;
        // One that has just been closed is listed without more.
        let Ok(line) = at.line_to(tab).await else {
            return seen;
        };
        // A page that hangs still has a window.
        let window = line.send("Browser.getWindowForTarget", json!({"targetId": tab.id}), FOR_A_TAB);
        let (visible, window, health) = join3(
            evaluate(&line, &VISIBILITY, FOR_A_TAB, READS),
            window,
            evaluate(&line, &HEALTH, FOR_A_TAB, READS),
        )
        .await;
        seen.visible = visible.is_ok_and(|how| how == "visible");
        seen.window_id = window.ok().and_then(|window| window["windowId"].as_u64());
        if let Ok(health) = health {
            let status = health["status"].as_u64().and_then(|status| u16::try_from(status).ok());
            seen.status = status.filter(|status| *status > 0);
            let error = health["error"].as_str().unwrap_or_default();
            seen.error = hits!(r"^(?:NET::)?ERR_[A-Z0-9_]{1,60}$", error).then(|| error.to_owned());
        }
        seen
    }

    /// Everything that is open. The first twenty tabs are looked at, all at once.
    ///
    /// # Errors
    /// Chrome does not answer.
    pub async fn open_tabs(&self, at: &Port) -> Done<Open> {
        let (version, pages) = join(at.version(), at.pages()).await;
        let (version, pages) = (version?, pages?);
        let tabs = pages.iter().take(MOST_TABS).map(|page| self.details(at, page));
        let tabs = join_all(tabs).await;
        let mut windows: Vec<Window> = Vec::new();
        for tab in &tabs {
            match windows.iter_mut().find(|window| window.window_id == tab.window_id) {
                Some(window) => window.tabs.push(tab.id.clone()),
                None => windows.push(Window {
                    window_id: tab.window_id,
                    tabs: vec![tab.id.clone()],
                }),
            }
        }
        Ok(Open {
            browser: version.browser,
            protocol: version.protocol,
            windows,
            visible_tab: tabs.iter().find(|tab| tab.visible).cloned(),
            tabs,
        })
    }

    async fn on_screen(&self, at: &Port, among: &[Target]) -> Done<Vec<Target>> {
        let open = self.open_tabs(at).await?;
        let is_shown = |one: &&Target| open.tabs.iter().any(|tab| tab.visible && tab.id == one.id);
        Ok(among.iter().filter(is_shown).cloned().collect())
    }

    /// The tab a name means: its id, words of its title or address, or without a
    /// name the one on the screen. When that is not clear it is a question, and
    /// never "the first one".
    ///
    /// # Errors
    /// Chrome does not answer.
    pub async fn which(&self, name: &str, at: &Port) -> Done<Which> {
        let pages = at.pages().await?;
        let name = jarvis_base::numbers::trim(name);
        if name.is_empty() {
            if pages.is_empty() {
                return Ok(Which::None("No tab is open in JARVIS's Chrome.".into()));
            }
            let mut shown = self.on_screen(at, &pages).await?;
            return Ok(match shown.len() {
                1 => Which::One(shown.remove(0)),
                0 => Which::Ask(question(
                    "No tab is on screen (is Chrome minimised?). Which tab, sir",
                    &pages,
                )),
                n => Which::Ask(question(&format!("Which tab, sir? {n} are on screen"), &shown)),
            });
        }
        if let Some(page) = pages.iter().find(|page| page.id == name) {
            return Ok(Which::One(page.clone()));
        }
        let words = name.to_lowercase();
        let has = |text: &str| text.to_lowercase().contains(&words);
        let mut some: Vec<Target> = pages
            .into_iter()
            .filter(|page| has(&page.title) || has(&page.url))
            .collect();
        match some.len() {
            0 => Ok(Which::None(format!("No open tab matches \"{}\".", short(name, 60)))),
            1 => Ok(Which::One(some.remove(0))),
            n => {
                let mut shown = self.on_screen(at, &some).await?;
                if shown.len() == 1 {
                    return Ok(Which::One(shown.remove(0)));
                }
                let lead = format!("Which tab, sir? {n} match \"{}\"", short(name, 20));
                Ok(Which::Ask(question(&lead, &some)))
            }
        }
    }

    /// The one tab, or `None` when none matches.
    ///
    /// # Errors
    /// `Which`: a question for the owner.
    pub async fn one_tab(&self, name: &str, at: &Port) -> Done<Option<Target>> {
        match self.which(name, at).await? {
            Which::One(tab) => Ok(Some(tab)),
            Which::None(_) => Ok(None),
            Which::Ask(question) => Err(Fault::Which(question)),
        }
    }

    async fn line(&self, at: &Port, tab: &Target) -> Done<Line> {
        at.line_to(tab).await
    }

    /// What the page says, up to 4000 signs.
    ///
    /// # Errors
    /// The page does not answer.
    pub async fn text(&self, at: &Port, tab: &Target) -> Done<Text> {
        let _turn = self.turn(&tab.id).await;
        let line = self.line(at, tab).await?;
        let mut said = evaluate(&line, &TEXT, TO_READ, READS).await?;
        said["url"] = hidden(said["url"].as_str().unwrap_or_default()).into();
        serde_json::from_value(redact_value(said)).map_err(|e| e.to_string().into())
    }

    /// How the page is built. The names of the last look at this tab end.
    ///
    /// # Errors
    /// The page does not answer.
    pub async fn built(&self, at: &Port, tab: &Target) -> Done<Built> {
        let mut said = {
            let _turn = self.turn(&tab.id).await;
            let line = self.line(at, tab).await?;
            evaluate(&line, &STRUCTURE, TO_READ, READS).await?
        };
        let mut infos: Vec<Info> = Vec::new();
        each_with_info(&mut said, |one| {
            let info = one.get_mut("info").map(Value::take).unwrap_or_default();
            let mut info: Info = serde_json::from_value(info).unwrap_or_default();
            info.label = first(&redact(&info.label), 80).to_owned();
            infos.push(info);
        });
        let page = said["url"].as_str().unwrap_or_default().to_owned();
        let mut names = self.refs.remember(&tab.id, &page, infos).into_iter();
        // First without keys, so that no name is taken for one.
        said["url"] = hidden(&page).into();
        let mut said = redact_value(said);
        each_with_info(&mut said, |one| one["ref"] = names.next().into());
        serde_json::from_value(said).map_err(|e| e.to_string().into())
    }
}
