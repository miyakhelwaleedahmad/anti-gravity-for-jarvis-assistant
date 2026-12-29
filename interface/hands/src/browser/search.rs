//! Searches for the owner's eyes (`core/tools/youtubeTools.ts`,
//! `core/everydaySearch.ts`), and which browser is the usual one
//! (`core/tools/browserSettingsTool.ts`).
//!
//! In JARVIS's own Chrome the results are read from the page. In the owner's
//! everyday Chrome JARVIS sees nothing: there it opens the page, and Obscura
//! reads the same address by itself, without a sign-in. JARVIS says that these
//! are two things, and never that they show the same.

use std::sync::Arc;
use std::time::Duration;

use jarvis_base::numbers::trim;
use jarvis_base::text::first;
use jarvis_base::time::{iso, now_ms};
use jarvis_base::untrusted::untrusted;
use jarvis_base::{Url, hits, replaced};
use jarvis_core::plan::run::OUTCOME_UNKNOWN;
use jarvis_core::say::commands::desktop;
use jarvis_core::tool::Outcome;
use jarvis_core::words::browser::{Browser as Which, from_word};
use jarvis_guard::question::Source;
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_tools::{Look, Tool, Work};
use serde_json::{Value, json};

use super::Browser;
use super::act::Did;
use super::everyday::Everyday;
use super::line::escaped;
use super::tabs::clean;
use super::youtube::{self, Pick};
use crate::obscura::{Obscura, Said};
use crate::report::{Report, check, looked, said};

/// A site: the word for it, its name, and the address of a search up to the words.
const SITES: [(&str, &str, &str); 9] = [
    ("google", "Google", "https://www.google.com/search?q="),
    ("bing", "Bing", "https://www.bing.com/search?q="),
    ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q="),
    ("wikipedia", "Wikipedia", "https://en.wikipedia.org/w/index.php?search="),
    ("github", "GitHub", "https://github.com/search?q="),
    ("amazon", "Amazon", "https://www.amazon.com/s?k="),
    ("reddit", "Reddit", "https://www.reddit.com/search/?q="),
    ("stackoverflow", "Stack Overflow", "https://stackoverflow.com/search?q="),
    ("youtube", "YouTube", ""),
];

const NOT_REPOSITORIES: &str = " about apps collections contact customer-stories enterprise events explore features github login marketplace new \
     notifications orgs organizations pricing pulls issues readme resources search security settings signup site \
     solutions sponsors team topics trending codespaces join premium-support ";

/// The word for a site, from what was said: "Stack Overflow", "git-hub".
pub fn site(said: &str) -> Option<&'static str> {
    let word = replaced!(&said.to_lowercase(), r"[\s._-]", "g", "");
    let word = if word == "stackoverflowcom" {
        "stackoverflow"
    } else {
        &word
    };
    SITES.iter().map(|(known, ..)| *known).find(|known| *known == word)
}

/// The address of the results. `youtube`: where YouTube is.
pub fn address(site: &str, query: &str, youtube: &str) -> Option<String> {
    let (key, _, begins) = SITES.iter().find(|(known, ..)| *known == site)?;
    Some(match *key {
        "youtube" => youtube::results(youtube, query),
        "github" => format!("{begins}{}&type=repositories", escaped(trim(query))),
        _ => format!("{begins}{}", escaped(trim(query))),
    })
}

/// The hosts of all these addresses: the only ones that are shown in the everyday Chrome.
pub fn hosts(youtube: &str) -> Vec<String> {
    let all = SITES.iter().filter_map(|(site, ..)| address(site, "x", youtube));
    all.filter_map(|url| Url::parse(&url).ok()?.host_str().map(str::to_lowercase))
        .collect()
}

fn plain(text: &str, most: usize) -> String {
    let text = replaced!(text, r"[\x00-\x1f\x7f]+", "g", " ");
    first(replaced!(&text, r"\s+", "g", " ").trim(), most).to_owned()
}

/// The first five results that the links of a page name.
pub fn names(site: &str, links: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for link in links
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
    {
        let name = plain(&link.get("text").map(|text| said(Some(text))).unwrap_or_default(), 100);
        let Some(url) = link["href"].as_str().and_then(|url| Url::parse(url).ok()) else {
            continue;
        };
        let host = url.host_str().unwrap_or_default();
        let is_result = match site {
            "github" => {
                let parts: Vec<&str> = url.path().split('/').filter(|part| !part.is_empty()).collect();
                let is_a_page = |owner: &str| NOT_REPOSITORIES.contains(&format!(" {} ", owner.to_lowercase()));
                host == "github.com"
                    && matches!(parts[..], [owner, _] if !is_a_page(owner))
                    && url.query().is_none_or(str::is_empty)
            }
            "youtube" => {
                (host == "youtube.com" || host.ends_with(".youtube.com"))
                    && url.path() == "/watch"
                    && url.query_pairs().any(|(name, value)| name == "v" && !value.is_empty())
            }
            _ => false,
        };
        if is_result && !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
        if names.len() == 5 {
            break;
        }
    }
    names
}

fn listed(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
    match quoted.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, others)) => format!("{} and {last}", others.join(", ")),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// `site_search`
    Site,
    /// `youtube_search`
    YouTube,
    /// `youtube_play`
    Play,
}

pub struct SearchTool {
    pub browser: Arc<Browser>,
    pub obscura: Arc<Obscura>,
    pub everyday: Arc<Everyday>,
    pub what: What,
    /// Obscura reads the results in this time or not at all.
    pub to_read: Duration,
}

/// A search that is shown in the everyday Chrome.
struct Shown<'a> {
    site: &'static str,
    query: &'a str,
    /// Obscura was meant, and has no window.
    not_obscura: bool,
    /// A video was to be played.
    play: bool,
}

const APART: &str = "Read separately by Obscura, without your sign-in or anything of your Chrome's; your Chrome window \
                     may show different results.";

impl SearchTool {
    fn arg(args: &Args, name: &str) -> String {
        args.get(name).map(|value| said(Some(value))).unwrap_or_default()
    }

    /// Obscura's own look at the address: what it read, and the names of the results.
    async fn read_apart(
        obscura: Arc<Obscura>,
        site: &'static str,
        url: String,
    ) -> Result<(Report, Vec<String>), String> {
        let why = |did: Said| plain(&did.text.replace(&format!("{OUTCOME_UNKNOWN}: "), ""), 200);
        let mut args = Args::new();
        args.insert("url".into(), url.into());
        let opened = obscura.call("browser_navigate", args).await;
        if !opened.is_good() {
            return Err(why(opened));
        }
        let mut args = Args::new();
        args.insert("limit".into(), 300.into());
        let links = obscura.call("browser_links", args).await;
        if !links.is_good() {
            return Err(why(links));
        }
        let names = names(site, &links.text);
        let mut report = Report::default().with("read", true).with("note", APART);
        if let Some((url, title)) = opened.page {
            report = report.with("address", url).with("title", plain(&title, 160));
        }
        let text = if names.is_empty() { links.text } else { names.join("\n") };
        let report = report
            .with("results", names.clone())
            .with("page_text", untrusted("obscura-page", &text, 4_000));
        Ok((report, names))
    }

    async fn show(&self, search: Shown<'_>) -> Report {
        let Shown { site, query, .. } = search;
        let base = &self.browser.youtube;
        let url = address(site, query, base).unwrap_or_default();
        if let Err(why) = self.everyday.show(&url, &hosts(base)).await {
            return Report::default()
                .with("success", false)
                .with("action", "search")
                .with("query", query)
                .with("url", url)
                .with("error", why);
        }
        self.browser.choice.goes_on_in(Some(Which::Everyday));
        // It goes on by itself when it takes too long, and Obscura's next call waits for it.
        let reading = tokio::spawn(Self::read_apart(Arc::clone(&self.obscura), site, url.clone()));
        let read = match tokio::time::timeout(self.to_read, reading).await {
            Ok(Ok(read)) => read,
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => {
                let seconds = self.to_read.as_secs_f64().round();
                Err(format!("Obscura did not finish reading it within {seconds} s"))
            }
        };
        let name = SITES
            .iter()
            .find(|(known, ..)| *known == site)
            .map_or(site, |(_, name, _)| name);
        let short = plain(query, 80);
        let mut spoken = String::from(if search.not_obscura {
            "Obscura has no window, so I opened"
        } else {
            "I opened"
        });
        spoken += &format!(" the {name} search for \"{short}\" in your everyday Chrome, sir.");
        if search.play {
            spoken += " I can't pick or play a video in your Chrome, so please choose one there.";
        }
        spoken += &match &read {
            Err(why) => {
                let why = why.strip_suffix('.').unwrap_or(why);
                format!(" I could not read the results myself: {}.", first(why, 120))
            }
            Ok((_, names)) if names.is_empty() => " Separately, Obscura read that search without your sign-in but \
                                                   found no results it could name; your Chrome may show different \
                                                   results."
                .into(),
            Ok((_, names)) => format!(
                " Separately, Obscura read that search without your sign-in; the first results it saw were {}. Your \
                 Chrome may show different results.",
                listed(&names[..names.len().min(3)])
            ),
        };
        let mut report = Report::good("search")
            .with("query", query)
            .with("url", url.as_str())
            .with(
                "did",
                format!("opened {name} results for \"{short}\" in the everyday Chrome"),
            )
            .with(
                "shown",
                json!({"browser": "everyday", "url": url,
                       "note": "Shown in your everyday Chrome; JARVIS cannot read that window."}),
            );
        if search.not_obscura {
            let note = "Obscura has no window, so I opened this in your everyday Chrome.";
            report = report.with("windowNote", note);
        }
        let read = match read {
            Ok((report, _)) => report,
            Err(why) => Report::default().with("read", false).with("why", why),
        };
        let evidence = "it is shown in your everyday Chrome, which JARVIS cannot read";
        report
            .with("obscura", serde_json::to_value(read).unwrap_or_default())
            .with("check", json!({"status": "unverifiable", "evidence": evidence}))
            .with("spoken", spoken.as_str())
            .with("message", spoken)
    }

    fn failed(action: &str, query: &str, why: &str) -> Report {
        let report = Report::default().with("success", false).with("action", action);
        let report = if query.is_empty() {
            report
        } else {
            report.with("query", query)
        };
        report.with("error", clean(why, 400))
    }

    /// With the sentence JARVIS says about it.
    fn with_message(kind: &str, asked: &Value, report: Report) -> Report {
        let outcome = Outcome {
            success: true,
            output: report.line(),
            ..Outcome::default()
        };
        let message = desktop(kind, asked, &outcome);
        report.with("message", message)
    }

    fn on(did: &Did) -> Value {
        super::tools::page_of(did)
    }

    async fn youtube(&self, work: &Work, query: &str, pick: Pick) -> Report {
        let action = match pick {
            Pick::None => "search",
            Pick::First => "play first",
            Pick::Best => "play best",
        };
        if query.is_empty() {
            return Self::failed(action, "", "Say what to search for on YouTube.");
        }
        if let Some(not_obscura) = self.browser.choice.everyday_screen(&work.who) {
            let play = pick != Pick::None;
            let site = "youtube";
            return self
                .show(Shown {
                    site,
                    query,
                    not_obscura,
                    play,
                })
                .await;
        }
        if let Some(limit) = self.browser.choice.limit(&work.who) {
            return Self::failed(action, query, limit);
        }
        let found = match Box::pin(self.browser.youtube(query, pick)).await {
            Ok(found) => found,
            Err(why) => return Self::failed(action, query, &why.to_string()),
        };
        let mut report = Report::good(action)
            .with("query", query)
            .with("did", found.did.did.as_str());
        if let Some(videos) = &found.videos {
            report = report.with("results", json!(videos));
            if let Some((n, why)) = found.chosen {
                let mut chosen = json!(videos[n]);
                chosen["rank"] = json!(n + 1);
                chosen["why"] = json!(why);
                report = report.with("chosen", chosen);
            }
        }
        let report = report.with("check", check(found.did.good, &found.did.evidence));
        let report = report.with("page", Self::on(&found.did));
        Self::with_message("youtube_search", &json!({"query": query}), report)
    }

    async fn site(&self, work: &Work) -> Report {
        let (asked, query) = (Self::arg(&work.args, "site"), Self::arg(&work.args, "query"));
        let query = trim(&query);
        if query.is_empty() {
            return Self::failed("search", "", "Say what to search for.");
        }
        let Some(site) = site(&asked) else {
            let known: Vec<&str> = SITES.iter().map(|(known, ..)| *known).collect();
            let why = format!(
                "JARVIS has no search address for \"{asked}\". Known sites: {}.",
                known.join(", ")
            );
            return Self::failed("search", "", &why);
        };
        if site == "youtube" {
            return self.youtube(work, query, Pick::None).await;
        }
        if let Some(not_obscura) = self.browser.choice.everyday_screen(&work.who) {
            let play = false;
            return self
                .show(Shown {
                    site,
                    query,
                    not_obscura,
                    play,
                })
                .await;
        }
        if let Some(limit) = self.browser.choice.limit(&work.who) {
            return Self::failed("search", query, limit);
        }
        let url = address(site, query, &self.browser.youtube).unwrap_or_default();
        match Box::pin(self.browser.new_tab(&url)).await {
            Err(why) => Self::failed("search", query, &why.to_string()),
            Ok((did, _)) => {
                let report = Report::good("search")
                    .with("query", query)
                    .with("url", url)
                    .with("did", format!("{} ({asked} search)", did.did))
                    .with("check", check(did.good, &did.evidence))
                    .with("page", Self::on(&did));
                Self::with_message("site_search", &json!({"site": asked, "query": query}), report)
            }
        }
    }

    async fn play(&self, work: &Work) -> Report {
        let pause = Self::arg(&work.args, "action") == "pause";
        let action = if pause { "pause" } else { "play" };
        if let Some(limit) = self.browser.choice.limit(&work.who) {
            return Self::failed(action, "", limit);
        }
        let name = work.args.get("tab").and_then(Value::as_str).unwrap_or_default();
        match Box::pin(self.browser.playback(pause, name)).await {
            Err(why) => Self::failed(action, "", &why.to_string()),
            Ok(did) => Report::good(action)
                .with("did", did.did.as_str())
                .with("check", check(did.good, &did.evidence))
                .with("page", Self::on(&did)),
        }
    }
}

impl Tool for SearchTool {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let report = match self.what {
                What::Site => Box::pin(self.site(&work)).await,
                What::Play => Box::pin(self.play(&work)).await,
                What::YouTube => {
                    let query = Self::arg(&work.args, "query");
                    let pick = match work.word("open") {
                        "first" => Pick::First,
                        "best" => Pick::Best,
                        _ => Pick::None,
                    };
                    Box::pin(self.youtube(&work, trim(&query), pick)).await
                }
            };
            Ok(report.line())
        })
    }

    fn look<'a>(&'a self, _: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let nothing = || Look::Unverifiable("the action reported no check".into());
            Some(Ok(looked(output).unwrap_or_else(nothing)))
        })
    }

    /// Chrome may have to start, the results and a video to load, and the video to begin.
    fn needs(&self, _: &Args) -> Option<Duration> {
        Some(2 * self.browser.to_load + Duration::from_secs(75))
    }
}

/// `browser_settings`
pub struct SettingsTool {
    pub browser: Arc<Browser>,
    pub obscura: Arc<Obscura>,
}

fn can_do(browser: Which) -> &'static str {
    match browser {
        Which::Everyday => {
            "I can open pages there, but I can't read, search or click in it yet; for that, say \"in JARVIS Chrome\""
        }
        Which::Jarvis => {
            "I can open, read, search and click there; say \"in my Chrome\" to open a page in your everyday Chrome"
        }
        Which::Obscura => {
            "I can open and read public pages there in the background, without your sign-ins; it has no window, so a \
             page you ask to see on screen opens in your everyday Chrome, and I say so"
        }
    }
}

impl SettingsTool {
    fn tell(&self, good: bool, changed: bool, text: &str) -> Report {
        let usual = serde_json::to_value(self.browser.choice.usual()).unwrap_or_default();
        Report::default()
            .with("ok", good)
            .with("changed", changed)
            .with("default", usual)
            .with("text", text)
    }

    fn set(&self, work: &Work) -> Result<Report, String> {
        let source = match work.who.source {
            Some(source) if work.who.agent.is_none() => source,
            _ => {
                let why = "Refused by safety policy: only the owner's own request can change the default browser.";
                return Err(why.into());
            }
        };
        let choice = &self.browser.choice;
        let still = choice.usual().name();
        let word = work
            .args
            .get("browser")
            .map(|word| said(Some(word)))
            .unwrap_or_default();
        let Some(wanted) = from_word(&word) else {
            let text = format!(
                "\"{word}\" is not a browser I know, sir: it is your everyday Chrome, JARVIS Chrome or Obscura. \
                 Nothing was changed."
            );
            return Ok(self.tell(false, false, &text));
        };
        if wanted == Which::Obscura
            && let Some(why) = self.obscura.process.not_set_up()
        {
            let why = replaced!(why, "^Obscura is not set up: s", "", "S");
            let text = format!("Obscura isn't set up on this PC, sir, so the default is still {still}. {why}");
            return Ok(self.tell(false, false, &text));
        }
        if choice.usual() == wanted {
            let text = format!("{} is already your default browser, sir.", capital(wanted.name()));
            return Ok(self.tell(true, false, &text));
        }
        let by = if source == Source::Voice { "voice" } else { "cli" };
        if let Err(why) = choice.save_usual(wanted, by, &iso(now_ms())) {
            let text = format!("The choice could not be saved ({why}), so the default is still {still}, sir.");
            return Ok(self.tell(false, false, &text));
        }
        let text = format!(
            "{} is now your default browser, sir. {}.",
            capital(wanted.name()),
            can_do(wanted)
        );
        Ok(self.tell(true, true, &text))
    }
}

fn capital(text: &str) -> String {
    text.replacen("your", "Your", 1)
}

impl Tool for SettingsTool {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let asked = work.args.get("action");
            Ok(match said(asked).to_lowercase().as_str() {
                "status" => {
                    let usual = self.browser.choice.usual();
                    let text = format!("Your default browser is {}, sir. {}.", usual.name(), can_do(usual));
                    self.tell(true, false, &text)
                }
                "set" => self.set(&work)?,
                _ => Report::default().with("ok", false).with("changed", false).with(
                    "text",
                    format!("Unknown action \"{}\": use status or set.", said(asked)),
                ),
            }
            .line())
        })
    }

    /// A change is looked up in the file again.
    fn look<'a>(&'a self, args: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let was_refused = hits!(r#""ok":false"#, output);
            let wanted = from_word(&said(args.get("browser")));
            let is_change = said(args.get("action")).to_lowercase() == "set" && !was_refused;
            let Some(wanted) = wanted.filter(|_| is_change) else {
                return Some(Ok(Look::Unverifiable("nothing was changed".into())));
            };
            let saved = self.browser.choice.usual();
            let evidence = format!("the saved default is {}", saved.name());
            Some(Ok(if saved == wanted {
                Look::Verified(evidence)
            } else {
                Look::Failed(format!("{evidence}, not {}", wanted.name()))
            }))
        })
    }
}
