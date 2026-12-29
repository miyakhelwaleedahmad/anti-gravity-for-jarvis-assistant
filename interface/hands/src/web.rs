//! Asking the web without opening anything on the screen: `web_search`,
//! `news_search` and `youtube_trending` (`tools/webSearchTool.ts`,
//! `core/tools/webResearchTools.ts`). Every answer says where it is from, and a
//! number a source did not give is never filled in.

use std::sync::Arc;
use std::time::Duration;

use jarvis_base::numbers::trim;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use jarvis_base::time::{iso, now_ms};
use jarvis_base::{Url, hits, replaced};
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_models::wire::{Answer, Ask, Wire};
use jarvis_tools::{Tool, Work};
use serde_json::{Value, json};

use crate::report::{between, filled, said};

const FOR_A_SEARCH: Duration = Duration::from_secs(8);
const FOR_NEWS: Duration = Duration::from_secs(10);

/// The way out, with a time limit. "stop" ends it at once.
#[derive(Clone)]
pub struct Web {
    pub wire: Arc<dyn Wire>,
    pub settings: Settings,
}

impl Web {
    /// # Errors
    /// Nobody answered, or not in time.
    pub async fn ask(&self, ask: Ask, limit: Duration, stop: &Stop) -> Result<Answer, String> {
        match stop.within(limit, "the server", self.wire.send(ask)).await {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(fault)) => Err(fault.to_string()),
            Err(fault) => Err(fault.to_string()),
        }
    }

    /// An answer as data; anything but a good one is a failure.
    async fn json(&self, ask: Ask, limit: Duration, stop: &Stop) -> Result<Value, String> {
        let whole = async {
            let answer = self.wire.send(ask).await.map_err(|fault| fault.to_string())?;
            let (good, status) = (answer.is_good(), answer.status);
            let body = answer.whole().await.map_err(|fault| fault.to_string())?;
            if !good {
                let body = String::from_utf8_lossy(&body);
                let body = replaced!(&body, r"\s+", "g", " ");
                let body = first(&body, 160);
                let colon = if body.is_empty() { "" } else { ": " };
                return Err(format!("HTTP {status}{colon}{body}"));
            }
            serde_json::from_slice(&body).map_err(|e| format!("the answer is no JSON: {e}"))
        };
        match stop.within(limit, "the server", whole).await {
            Ok(done) => done,
            Err(fault) => Err(fault.to_string()),
        }
    }

    /// A question to Serper, which asks Google.
    async fn serper(&self, what: &str, body: Value, limit: Duration, stop: &Stop) -> Result<Value, String> {
        let ask = Ask {
            url: format!("https://google.serper.dev/{what}"),
            headers: vec![("X-API-KEY", self.settings.secret("SERPER_API_KEY").reveal().to_owned())],
            body: Some(body),
        };
        self.json(ask, limit, stop).await
    }

    fn has(&self, key: &str) -> bool {
        self.settings.text(key).is_some()
    }
}

/// An address with its question behind it, written as a form writes it.
pub fn address(base: &str, question: &[(&str, &str)]) -> String {
    Url::parse_with_params(base, question).map_or_else(|_| base.to_owned(), String::from)
}

fn text(args: &Args, name: &str) -> String {
    let text = args.get(name).map(|value| said(Some(value))).unwrap_or_default();
    trim(&text).to_owned()
}

/// The texts of a list that are there, with a dot between them.
fn dotted(parts: &[&str]) -> String {
    let parts: Vec<&str> = parts.iter().copied().filter(|part| !part.is_empty()).collect();
    parts.join(" · ")
}

fn list<'v>(answer: &'v Value, name: &str) -> &'v [Value] {
    answer[name].as_array().map_or(&[], Vec::as_slice)
}

// ── web_search ───────────────────────────────────────────────────────────────

pub struct WebSearch(pub Web);

impl Tool for WebSearch {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let query = work.args.get("query").map(|q| said(Some(q))).unwrap_or_default();
            if trim(&query).is_empty() {
                return Ok("Error: web_search requires a query argument.".into());
            }
            if !self.0.has("SERPER_API_KEY") {
                return Ok("Error: SERPER_API_KEY is not set in the environment.".into());
            }
            let body = json!({"q": query, "num": 5});
            let answer = self.0.serper("search", body, FOR_A_SEARCH, &work.stop).await;
            answer
                .map(|answer| found(&answer))
                .map_err(|why| format!("web_search failed: {why}"))
        })
    }
}

fn found(answer: &Value) -> String {
    let mut text = String::new();
    let direct = &answer["answerBox"];
    if let Some(direct) = filled(direct, "snippet").or_else(|| filled(direct, "answer")) {
        text.push_str(&format!("Answer: {direct}\n\n"));
    }
    let known = &answer["knowledgeGraph"];
    if let Some(title) = filled(known, "title") {
        let about = filled(known, "description")
            .map(|d| format!(" - {d}"))
            .unwrap_or_default();
        text.push_str(&format!("Knowledge: {title}{about}\n\n"));
    }
    let results = list(answer, "organic").iter().enumerate().map(|(i, result)| {
        let line = |name| filled(result, name).unwrap_or_default();
        format!("{}. {}\n{}\n{}", i + 1, line("title"), line("link"), line("snippet"))
    });
    let results: Vec<String> = results.collect();
    if !results.is_empty() {
        text.push_str(&format!("Web Results:\n{}", results.join("\n\n")));
    }
    if text.is_empty() {
        return "No results found for query.".into();
    }
    text
}

// ── news_search ──────────────────────────────────────────────────────────────

pub struct NewsSearch(pub Web);

impl Tool for NewsSearch {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let query = text(&work.args, "query");
            if query.is_empty() {
                return Ok("Error: news_search needs a query.".into());
            }
            if !self.0.has("SERPER_API_KEY") {
                return Ok("Error: SERPER_API_KEY is not set, so news cannot be searched.".into());
            }
            let (period, within) = match text(&work.args, "period").as_str() {
                "day" => ("day", "qdr:d"),
                "month" => ("month", "qdr:m"),
                _ => ("week", "qdr:w"),
            };
            let most = between(work.args.get("limit"), 8.0, 1.0, 15.0) as usize;
            let at = iso(now_ms());
            let body = json!({"q": query, "tbs": within, "num": most});
            let answer = match self.0.serper("news", body, FOR_NEWS, &work.stop).await {
                Ok(answer) => answer,
                Err(why) => return Ok(format!("Error: news search failed ({why}).")),
            };
            let news = list(&answer, "news").iter().filter_map(|one| {
                let line = |name| filled(one, name).unwrap_or_default();
                let head = format!("{}\n{}", filled(one, "title")?, filled(one, "link")?);
                let more = filled(one, "snippet").map(|s| format!("\n{s}")).unwrap_or_default();
                Some(format!("{head}\n{}{more}", dotted(&[line("source"), line("date")])))
            });
            let news: Vec<String> = news.take(most).collect();
            if news.is_empty() {
                return Ok(format!(
                    "No news results for \"{query}\" (period: {period}; retrieved {at})."
                ));
            }
            let head = format!("News results for \"{query}\" (Google News via Serper, last {period}), retrieved {at}:");
            Ok(numbered(&head, &news))
        })
    }
}

fn numbered(head: &str, list: &[String]) -> String {
    let list = list.iter().enumerate().map(|(i, one)| format!("{}. {one}", i + 1));
    format!("{head}\n\n{}", list.collect::<Vec<_>>().join("\n\n"))
}

// ── youtube_trending ─────────────────────────────────────────────────────────

/// YouTube's own numbers for its categories.
const CATEGORIES: [(&str, &str); 15] = [
    ("film", "1"),
    ("autos", "2"),
    ("music", "10"),
    ("pets", "15"),
    ("sports", "17"),
    ("travel", "19"),
    ("gaming", "20"),
    ("people", "22"),
    ("comedy", "23"),
    ("entertainment", "24"),
    ("news", "25"),
    ("howto", "26"),
    ("education", "27"),
    ("science", "28"),
    ("technology", "28"),
];

/// 1234567 → "1,234,567 views"
fn views(count: &str) -> String {
    if count.is_empty() || !count.bytes().all(|b| b.is_ascii_digit()) {
        return String::new();
    }
    let count = count.trim_start_matches('0');
    let count = if count.is_empty() { "0" } else { count };
    let mut text = String::new();
    for (i, digit) in count.chars().enumerate() {
        if i > 0 && (count.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text + " views"
}

pub struct Trending(pub Web);

impl Tool for Trending {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move { Ok(self.trending(&work.args, &work.stop).await) })
    }
}

impl Trending {
    async fn trending(&self, args: &Args, stop: &Stop) -> String {
        let web = &self.0;
        let region = match text(args, "region") {
            asked if !asked.is_empty() => asked,
            _ => web.settings.text("JARVIS_REGION").unwrap_or("US").to_owned(),
        };
        let region = region.to_uppercase();
        if !hits!("^[A-Z]{2}$", &region) {
            return format!("Error: \"{region}\" is not a two-letter country code.");
        }
        let category = text(args, "category").to_lowercase();
        let number = CATEGORIES
            .iter()
            .find(|(name, _)| *name == category)
            .map(|(_, number)| *number);
        if !category.is_empty() && number.is_none() {
            let names: Vec<&str> = CATEGORIES.iter().map(|(name, _)| *name).collect();
            let names = names.join(", ");
            return format!("Error: unknown category \"{category}\". Use one of: {names}.");
        }
        let most = between(args.get("limit"), 10.0, 1.0, 25.0) as usize;
        let at = iso(now_ms());
        if web.has("YOUTUBE_API_KEY") {
            self.chart(&region, &category, number, most, &at, stop).await
        } else if web.has("SERPER_API_KEY") {
            self.searched(&region, &category, most, &at, stop).await
        } else {
            "Error: no source is configured for trending videos. Set YOUTUBE_API_KEY (YouTube Data API v3, for \
             YouTube's most-popular chart) or SERPER_API_KEY (for search results)."
                .into()
        }
    }

    /// YouTube's own list, with its own numbers.
    async fn chart(
        &self,
        region: &str,
        category: &str,
        number: Option<&str>,
        most: usize,
        at: &str,
        stop: &Stop,
    ) -> String {
        let key = self.0.settings.secret("YOUTUBE_API_KEY");
        let count = most.to_string();
        let mut question = vec![
            ("part", "snippet,statistics"),
            ("chart", "mostPopular"),
            ("regionCode", region),
            ("maxResults", &count),
            ("key", key.reveal()),
        ];
        question.extend(number.map(|number| ("videoCategoryId", number)));
        let ask = Ask {
            url: address("https://www.googleapis.com/youtube/v3/videos", &question),
            headers: Vec::new(),
            body: None,
        };
        let answer = match self.0.json(ask, FOR_NEWS, stop).await {
            Ok(answer) => answer,
            Err(why) => {
                let why = why.replace(key.reveal(), "***");
                return format!("Error: the YouTube Data API request failed ({why}).");
            }
        };
        let videos: Vec<String> = list(&answer, "items")
            .iter()
            .map(|video| {
                let about = &video["snippet"];
                let count = views(filled(&video["statistics"], "viewCount").unwrap_or_default());
                let published = filled(about, "publishedAt").map(|at| format!("published {}", first(at, 10)));
                let line = dotted(&[
                    filled(about, "channelTitle").unwrap_or_default(),
                    &count,
                    &published.unwrap_or_default(),
                ]);
                let title = filled(about, "title").unwrap_or("(no title)");
                let id = filled(video, "id").unwrap_or_default();
                format!("{title}\nhttps://www.youtube.com/watch?v={id}\n{line}")
            })
            .collect();
        if videos.is_empty() {
            let of = if category.is_empty() {
                String::new()
            } else {
                format!(" in {category}")
            };
            return format!("YouTube returned no most-popular videos for region {region}{of} (retrieved {at}).");
        }
        let of = if category.is_empty() {
            String::new()
        } else {
            format!(", category {category}")
        };
        let head = format!(
            "YouTube's most-popular chart (YouTube Data API v3, chart=mostPopular) for region {region}{of}, retrieved \
             {at}. View counts are as the API reported them then."
        );
        numbered(&head, &videos)
    }

    /// Without a key for YouTube: what a search finds, and said to be only that.
    async fn searched(&self, region: &str, category: &str, most: usize, at: &str, stop: &Stop) -> String {
        const OWN: &str = "For YouTube's own chart, set YOUTUBE_API_KEY.";
        let space = if category.is_empty() { "" } else { " " };
        let body = json!({
            "q": format!("{category}{space}popular YouTube videos this week"), "gl": region.to_lowercase(),
            "tbs": "qdr:w", "num": most,
        });
        let answer = match self.0.serper("videos", body, FOR_NEWS, stop).await {
            Ok(answer) => answer,
            Err(why) => return format!("Error: video search failed ({why}). {OWN}"),
        };
        let videos = list(&answer, "videos").iter().filter_map(|video| {
            let line = |name| filled(video, name).unwrap_or_default();
            let (title, link) = (filled(video, "title")?, filled(video, "link")?);
            let more = dotted(&[line("channel"), line("date"), line("duration")]);
            hits!(r"youtube\.com|youtu\.be", link).then(|| format!("{title}\n{link}\n{more}"))
        });
        let videos: Vec<String> = videos.take(most).collect();
        if videos.is_empty() {
            return format!(
                "No recent YouTube videos were found by search for region {region} (retrieved {at}). {OWN}"
            );
        }
        let head = format!(
            "NOT YouTube's ranking: no YOUTUBE_API_KEY is set, so these are web search results for recently popular \
             YouTube videos (region {region}, last week), retrieved {at}. The order is the search engine's, and no \
             view counts are given. (YouTube retired its Trending page in July 2025; its most-popular chart needs the \
             YouTube Data API.)"
        );
        numbered(&head, &videos)
    }
}
