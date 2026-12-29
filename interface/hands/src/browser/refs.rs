//! The elements of a page that JARVIS has looked at (`perception/browserRefs.ts`).
//! A look at a page gives each a short name ("e12"). An action takes such a name
//! and never a place on the screen, so it can only touch what was seen. A new look
//! at the tab ends the names of the last one, and after ten minutes they end anyway.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jarvis_base::text::first;
use jarvis_base::{Url, replaced};
use jarvis_guard::risk::PageElement;
use serde::Deserialize;
use tokio::time::Instant;

const HOLDS: Duration = Duration::from_secs(10 * 60);
const MOST: usize = 2_000;

/// What the page said about an element.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Info {
    /// link, button, field, heading, table, form
    pub kind: String,
    /// Where it is. Never told to a model.
    pub css: String,
    /// What it was, to know it again.
    pub fp: String,
    pub label: String,
    /// Of a field: text, password, file, …
    #[serde(rename = "type")]
    pub field: Option<String>,
    pub href: Option<String>,
    pub download: bool,
    pub submits: bool,
    pub password_form: bool,
    pub in_form: bool,
    pub credential: bool,
    pub search: bool,
}

#[derive(Clone, Debug)]
pub struct Element {
    pub name: String,
    pub tab: String,
    /// The page's address when it was looked at.
    pub page: String,
    pub info: Info,
    at: Instant,
}

impl Element {
    /// `button "Send" on example.com`
    pub fn words(&self) -> String {
        let site = Url::parse(&self.page).ok().and_then(|url| {
            let host = url.host_str()?;
            Some(
                url.port()
                    .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}")),
            )
        });
        let kind = match (self.info.kind.as_str(), &self.info.field) {
            ("field", field) => format!("{} field", field.as_deref().unwrap_or("text")),
            (kind, _) => kind.to_owned(),
        };
        let label = replaced!(&self.info.label, r#"[<>"]"#, "g", "");
        let label = match first(&label, 60) {
            "" => String::new(),
            label => format!(" \"{label}\""),
        };
        let site = site.map(|site| format!(" on {site}")).unwrap_or_default();
        format!("{kind}{label}{site}")
    }
}

#[derive(Default)]
struct All {
    last: u64,
    /// The oldest first.
    seen: Vec<Element>,
}

#[derive(Default)]
pub struct Refs(Mutex<All>);

impl Refs {
    fn all(&self) -> MutexGuard<'_, All> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One look at a tab. Gives the names, in the same order.
    pub fn remember(&self, tab: &str, page: &str, infos: Vec<Info>) -> Vec<String> {
        let mut all = self.all();
        all.seen.retain(|one| one.tab != tab);
        let mut names = Vec::new();
        for info in infos {
            all.last += 1;
            let name = format!("e{}", all.last);
            names.push(name.clone());
            all.seen.push(Element {
                name,
                tab: tab.to_owned(),
                page: page.to_owned(),
                info,
                at: Instant::now(),
            });
        }
        let too_many = all.seen.len().saturating_sub(MOST);
        all.seen.drain(..too_many);
        names
    }

    pub fn get(&self, name: &str) -> Option<Element> {
        let mut all = self.all();
        all.seen.retain(|one| one.at.elapsed() <= HOLDS);
        all.seen.iter().find(|one| one.name == name.trim()).cloned()
    }

    pub fn forget(&self, tab: &str) {
        self.all().seen.retain(|one| one.tab != tab);
    }

    /// What the guard has to know about it.
    pub fn for_the_guard(&self, name: &str) -> Option<PageElement> {
        let Element { info, page, .. } = self.get(name)?;
        Some(PageElement {
            kind: info.kind,
            label: info.label,
            field: info.field,
            page,
            downloads: info.download,
            submits: info.submits,
            in_sign_in: info.password_form,
            in_form: info.in_form,
            credential: info.credential,
            search: info.search,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(label: &str) -> Info {
        Info {
            kind: "button".into(),
            label: label.into(),
            ..Info::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_name_ends_with_the_next_look_and_after_ten_minutes() {
        let refs = Refs::default();
        let one = refs.remember("a", "http://localhost:3000/x", vec![info("Send"), info("Stop")]);
        let two = refs.remember("b", "https://example.com/", vec![info("<b>\"Go\"")]);
        assert_eq!((one, two), (vec!["e1".to_owned(), "e2".into()], vec!["e3".to_owned()]));
        assert_eq!(refs.get(" e1 ").unwrap().words(), "button \"Send\" on localhost:3000");
        assert_eq!(refs.get("e3").unwrap().words(), "button \"bGo\" on example.com");
        assert_eq!(refs.remember("a", "", vec![info("Send")]), ["e4"]);
        assert!(refs.get("e1").is_none() && refs.get("e3").is_some());
        refs.forget("b");
        assert!(refs.get("e3").is_none());
        tokio::time::advance(HOLDS + Duration::from_secs(1)).await;
        assert!(refs.get("e4").is_none());
        let many = refs.remember("c", "", (0..2_100).map(|n| info(&n.to_string())).collect());
        assert!(refs.get(&many[99]).is_none() && refs.get(&many[100]).is_some());
    }
}
