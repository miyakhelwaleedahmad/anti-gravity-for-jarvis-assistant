//! What is new in the world (`behaviors/news.ts`): dated news, and not projects
//! on GitHub. The answer is made only from what the search gave.

use jarvis_base::text::first;
use jarvis_base::time::iso;
use jarvis_base::untrusted::{RULE, USUAL_LENGTH, untrusted};
use jarvis_base::{hits, replaced};
use jarvis_models::talk::{Message, Request, Role as Speaker};
use serde_json::json;

use super::{Job, is_stopped, keywords, says_nothing};
use crate::board::{Finding, Source};
use crate::crew::{Made, Trouble};

fn about_youtube(question: &str) -> bool {
    hits!(
        r"\byou ?tube\b[\s\S]*\b(trending|popular|top videos?)\b|\b(trending|popular|top)\b[\s\S]*\byou ?tube\b",
        "i",
        question
    )
}

pub(super) fn is_news(question: &str) -> bool {
    let now = hits!(
        r"\b(latest|recent(?:ly)?|current(?:ly)?|today|this week|news|headlines?|trending|popular right now|developments?|what'?s new|announcements?|breaking)\b",
        "i",
        question
    );
    let software = hits!(
        r"\b(git ?hub|repositor(?:y|ies)|repos|librar(?:y|ies)|frameworks?|sdks?|open[- ]source|npm|packages?)\b",
        "i",
        question
    );
    (now || about_youtube(question)) && !software
}

/// The question without the words around it.
fn searched(question: &str) -> String {
    let mut q = replaced!(
        question,
        r"\b(please|jarvis|research|find(?: out)?|look up|search(?: for)?|tell me|give me|summari[sz]e(?: (?:your|the) findings)?|report back|what is|what are|what's)\b",
        "gi",
        " "
    );
    q = replaced!(&q, r"\b(in the background|while i work|for me)\b", "gi", " ");
    q = replaced!(&q, r"[?.!,;:]+", "g", " ");
    q = replaced!(&q, r"\s+", "g", " ").trim().to_owned();
    q = replaced!(&q, r"^(?:and|then|also)\s+|\s+(?:and|then|also)$", "gi", "")
        .trim()
        .to_owned();
    if q.is_empty() { question.trim().to_owned() } else { q }
}

struct Item {
    title: String,
    url: String,
    /// Who wrote it, and when.
    meta: String,
    text: String,
    place: String,
}

/// "1. title", its address, who and when, and what it says; an empty line after each.
fn items(text: &str) -> Vec<Item> {
    let blocks = jarvis_base::pattern::Pattern::fixed(r"\n\s*\n", "").split(text);
    let read = |block: String| {
        let lines: Vec<&str> = block.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
        let at = lines.iter().position(|line| hits!("^https?://", line))?;
        let title = lines.get(at.checked_sub(1)?)?;
        let place = lines[at].split("://").nth(1)?.split(['/', '?', '#']).next()?;
        Some(Item {
            title: replaced!(title, r"^\d+\.\s*", "", ""),
            url: lines[at].to_owned(),
            meta: lines.get(at + 1).copied().unwrap_or_default().to_owned(),
            text: lines.get(at + 2..).unwrap_or_default().join(" "),
            place: place.strip_prefix("www.").unwrap_or(place).to_lowercase(),
        })
    };
    let blocks = blocks.into_iter().flatten().map(str::to_owned);
    blocks.filter_map(read).take(12).collect()
}

/// Words that several papers have in their titles.
fn shared(items: &[Item]) -> Vec<String> {
    let mut words: Vec<(String, Vec<&str>)> = Vec::new();
    for item in items {
        for word in keywords(&item.title, 12).into_iter().filter(|word| word.len() >= 4) {
            match words.iter_mut().find(|(known, _)| *known == word) {
                Some((_, places)) if !places.contains(&item.place.as_str()) => places.push(&item.place),
                Some(_) => {}
                None => words.push((word, vec![&item.place])),
            }
        }
    }
    words.retain(|(_, places)| places.len() >= 2);
    words.sort_by_key(|(_, places)| std::cmp::Reverse(places.len()));
    words.into_iter().take(6).map(|(word, _)| word).collect()
}

pub(super) async fn answer(job: &Job, question: &str) -> Result<Made, Trouble> {
    let query = searched(question);
    let at = iso(u64::try_from((job.crew.now)()).unwrap_or_default());
    let mut limitations = Vec::new();
    let (mut label, mut text) = ("news", String::new());
    let asks = [
        (
            "youtube_trending",
            json!({}),
            "reading what is popular on YouTube".to_owned(),
        ),
        (
            "news_search",
            json!({"query": query, "period": "week"}),
            format!("searching news: {query}"),
        ),
        (
            "web_search",
            json!({"query": format!("{query} latest")}),
            format!("searching the web: {query}"),
        ),
    ];
    for (tool, args, note) in asks {
        if !text.is_empty() || (tool == "youtube_trending" && !about_youtube(question)) {
            continue;
        }
        job.progress(&note);
        let outcome = job.call(tool, args).await?;
        let empty = says_nothing(&outcome.output) || hits!(r"^\s*No news results", "i", &outcome.output);
        if outcome.success && !empty {
            text = outcome.output;
            match tool {
                "youtube_trending" => label = "YouTube",
                "web_search" => {
                    label = "web";
                    let why = "No news results; these are general web results and may not be recent.";
                    limitations.push(why.to_owned());
                }
                _ => {}
            }
        } else {
            let code = outcome.code();
            let why = if code.is_empty() { &outcome.output } else { code };
            limitations.push(format!("{tool}: {}", first(why, 200)));
        }
    }
    let items = items(&text);
    if items.is_empty() {
        let summary = format!(
            "I could not find current information about \"{query}\": no search source returned results (retrieved {at})."
        );
        let made = Made::new(summary, 0.1).but(limitations);
        return Ok(made.with(json!({"query": query, "retrievedAt": at, "items": 0})));
    }
    for item in &items {
        let (kind, quality) = match label {
            "YouTube" => ("video", 0.6),
            "web" => ("news", 0.45),
            _ => ("news", 0.6),
        };
        let mut source = Source::new(&item.url, &item.title, kind, quality);
        source.metadata.insert("meta".into(), item.meta.clone().into());
        let source = job.source(source);
        let mut said = item.title.clone();
        if !item.meta.is_empty() {
            said += &format!(" ({})", item.meta);
        }
        if !item.text.is_empty() {
            said += &format!(": {}", item.text);
        }
        job.found(Finding::new(first(&said, 400), 0.55, label).from(&source.id));
    }
    let themes = shared(&items);
    if !themes.is_empty() {
        let said = format!("Several independent sources cover: {}.", themes.join(", "));
        job.found(Finding::new(said, 0.6, "comparison"));
    }
    let mut places: Vec<&str> = items.iter().map(|item| item.place.as_str()).collect();
    places.sort_unstable();
    places.dedup();

    let mut summary = in_words(job, question, &items, &mut limitations).await?;
    if summary.is_empty() {
        let from = if label == "YouTube" {
            "On YouTube"
        } else {
            "In the news"
        };
        summary = format!("{from} (retrieved {} UTC):", first(&at, 16).replace('T', " "));
        for (i, item) in items.iter().take(6).enumerate() {
            let meta = if item.meta.is_empty() {
                String::new()
            } else {
                format!(" — {}", item.meta)
            };
            summary += &format!("\n{}. {}{meta}", i + 1, item.title);
        }
        if !themes.is_empty() {
            summary += &format!("\nShared themes: {}.", themes.join(", "));
        }
    }
    let head = text.split('\n').next().unwrap_or_default();
    limitations.push(format!("Source: {}", first(head, 200)));
    limitations.push(
        "Built from headlines and snippets; the articles themselves were not opened, so details should be checked at \
         the links."
            .into(),
    );
    let sure = if items.len() >= 3 && places.len() >= 2 {
        0.65
    } else {
        0.45
    };
    Ok(Made::new(summary, sure).but(limitations).with(json!({
        "query": query, "retrievedAt": at, "items": items.len(), "domains": places.len(), "themes": themes, "kind": label,
    })))
}

/// The model's words for the items; none when it is not there.
async fn in_words(job: &Job, question: &str, items: &[Item], limitations: &mut Vec<String>) -> Result<String, Trouble> {
    let system = format!(
        "You summarise search results for JARVIS's user. Use only the numbered items; cite them as [n]; give dates where \
         the items do; say where items disagree; do not add facts, numbers or rankings that are not in the items. {RULE}"
    );
    let list: Vec<String> = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let text = if item.text.is_empty() {
                String::new()
            } else {
                format!(" — {}", item.text)
            };
            format!("[{}] {} — {}{text} ({})", i + 1, item.title, item.meta, item.url)
        })
        .collect();
    let user = format!(
        "Question: {question}\n\n{}",
        untrusted("search results", &list.join("\n"), USUAL_LENGTH)
    );
    let request = Request {
        messages: vec![Message::new(Speaker::System, system), Message::new(Speaker::User, user)],
        max_tokens: Some(500),
        ..Request::default()
    };
    match job.ask(request).await {
        Ok(reply) => Ok(reply.content.trim().to_owned()),
        Err(trouble) if is_stopped(&trouble) => Err(trouble),
        Err(_) => {
            limitations.push("The model was not available; the summary lists the items as found.".into());
            Ok(String::new())
        }
    }
}
