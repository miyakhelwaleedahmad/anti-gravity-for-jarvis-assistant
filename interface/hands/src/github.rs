//! `github_search` and `github_repo`: open projects, read only
//! (`tools/githubTools.ts`). The token goes to api.github.com and nowhere else.

use std::sync::Arc;
use std::time::Duration;

use jarvis_base::numbers::trim;
use jarvis_base::stop::Stop;
use jarvis_base::text::{first, length};
use jarvis_base::time::iso;
use jarvis_base::{hits, replaced};
use jarvis_models::talk::Later;
use jarvis_models::wire::{Answer, Ask};
use jarvis_tools::{Tool, Work};
use serde_json::{Value, json};

use crate::report::{Report, as_number, filled, round, said};
use crate::web::{Web, address};

const SITE: &str = "https://api.github.com";
const LIMIT: Duration = Duration::from_secs(15);
const README: usize = 6_000;
const USUAL: &str = "application/vnd.github+json";

async fn get(web: &Web, address: String, accept: &str, stop: &Stop) -> Result<Answer, String> {
    let mut headers = vec![
        ("Accept", accept.to_owned()),
        ("X-GitHub-Api-Version", "2022-11-28".to_owned()),
        ("User-Agent", "JARVIS-assistant".to_owned()),
    ];
    let token = web.settings.secret("GITHUB_TOKEN");
    if !trim(token.reveal()).is_empty() {
        headers.push(("Authorization", format!("Bearer {}", trim(token.reveal()))));
    }
    let ask = Ask {
        url: address,
        headers,
        body: None,
    };
    let answer = web.ask(ask, LIMIT, stop).await;
    answer.map_err(|why| format!("GitHub did not answer: {why}"))
}

/// The rest of an answer, also within the limit.
async fn body(answer: Answer, stop: &Stop) -> Result<Vec<u8>, String> {
    match stop.within(LIMIT, "GitHub", answer.whole()).await {
        Ok(Ok(body)) => Ok(body),
        Ok(Err(fault)) => Err(fault.to_string()),
        Err(fault) => Err(fault.to_string()),
    }
}

async fn data(answer: Answer, stop: &Stop) -> Result<Value, String> {
    let body = body(answer, stop).await?;
    serde_json::from_slice(&body).map_err(|e| format!("GitHub's answer is no JSON: {e}"))
}

fn left(answer: &Answer) -> Option<f64> {
    answer.head("x-ratelimit-remaining")?.parse().ok()
}

/// When GitHub counts from zero again.
fn again(answer: &Answer) -> Option<String> {
    let seconds: f64 = answer.head("x-ratelimit-reset")?.parse().ok()?;
    (seconds.is_finite() && seconds > 0.0).then(|| iso((seconds * 1000.0) as u64))
}

fn refused(answer: &Answer, what: &str) -> String {
    let why = match answer.status {
        403 | 429 if left(answer) == Some(0.0) => {
            let at = again(answer).unwrap_or_else(|| "later".into());
            format!("GitHub rate limit reached for {what}; it resets at {at}. Set GITHUB_TOKEN for a higher limit.")
        }
        404 => format!("{what}: not found on GitHub"),
        status => format!("{what}: GitHub answered {status}"),
    };
    Report::bad(&why).line()
}

fn limit(answer: &Answer) -> Value {
    json!({"remaining": left(answer), "resetAt": again(answer)})
}

fn about(repo: &Value) -> Report {
    let text = |name: &str| {
        repo.get(name)
            .filter(|v| !v.is_null())
            .map(|v| said(Some(v)))
            .unwrap_or_default()
    };
    let count = |name: &str| repo[name].as_u64().unwrap_or(0);
    let license = &repo["license"];
    let license = filled(license, "spdx_id")
        .filter(|id| *id != "NOASSERTION")
        .or_else(|| filled(license, "name"));
    let topics = repo["topics"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|topic| said(Some(topic)));
    Report::default()
        .with("fullName", text("full_name"))
        .with("url", text("html_url"))
        .with("description", text("description"))
        .with("stars", count("stargazers_count"))
        .with("forks", count("forks_count"))
        .with("language", repo["language"].clone())
        .with("license", license)
        .with("topics", topics.collect::<Vec<_>>())
        .with("pushedAt", repo["pushed_at"].clone())
        .with("archived", repo["archived"] == true)
        .with("openIssues", count("open_issues_count"))
}

pub struct GithubSearch(pub Web);

impl Tool for GithubSearch {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let query = work.args.get("query").map(|q| said(Some(q))).unwrap_or_default();
            let query = trim(&query);
            if query.is_empty() {
                return Ok(Report::bad("github_search needs a query").line());
            }
            let asked = round(as_number(work.args.get("limit")));
            let most = if asked.is_nan() || asked == 0.0 { 5.0 } else { asked };
            let most = most.clamp(1.0, 10.0) as usize;
            let count = most.to_string();
            let mut question = vec![("q", query), ("per_page", &count)];
            let sort = work.word("sort");
            if ["stars", "updated"].contains(&sort) {
                question.extend([("sort", sort), ("order", "desc")]);
            }
            let place = address(&format!("{SITE}/search/repositories"), &question);
            let answer = get(&self.0, place, USUAL, &work.stop).await?;
            if !answer.is_good() {
                return Ok(refused(&answer, &format!("search \"{query}\"")));
            }
            let limit = limit(&answer);
            let found = data(answer, &work.stop).await?;
            let items = found["items"].as_array().into_iter().flatten().take(most).map(about);
            let items: Vec<Value> = items.map(|repo| json!(repo)).collect();
            Ok(Report::default()
                .with("success", true)
                .with("query", query)
                .with("total", found["total_count"].as_u64().unwrap_or(0))
                .with("items", items)
                .with("rateLimit", limit)
                .line())
        })
    }
}

pub struct GithubRepo(pub Web);

impl Tool for GithubRepo {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let repo = work.args.get("repo").map(|r| said(Some(r))).unwrap_or_default();
            let repo = replaced!(trim(&repo), r"^https?:\/\/github\.com\/", "", "");
            let repo = repo.strip_suffix(".git").unwrap_or(&repo).trim_end_matches('/');
            let is_name = hits!(r"^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$", repo);
            // "a/.." would be another address.
            if !is_name || repo.split('/').any(|part| part.bytes().all(|b| b == b'.')) {
                return Ok(Report::bad(&format!("\"{repo}\" is not owner/name")).line());
            }
            let place = format!("{SITE}/repos/{repo}");
            let (web, stop) = (&self.0, &work.stop);
            let answer = get(web, place.clone(), USUAL, stop).await?;
            if !answer.is_good() {
                return Ok(refused(&answer, repo));
            }
            let limit = limit(&answer);
            let about = about(&data(answer, stop).await?);

            let contents = get(web, format!("{place}/contents/"), USUAL, stop).await?;
            let contents = if contents.is_good() {
                data(contents, stop).await?
            } else {
                Value::Null
            };
            let files = contents.as_array().into_iter().flatten().take(60).map(|file| {
                let folder = if file["type"] == "dir" { "/" } else { "" };
                format!("{}{folder}", filled(file, "name").unwrap_or_default())
            });
            let files: Vec<String> = files.collect();

            let mut readme = String::new();
            if work.args.get("readme") != Some(&Value::Bool(false)) {
                let answer = get(web, format!("{place}/readme"), "application/vnd.github.raw", stop).await?;
                if answer.is_good() {
                    let text = body(answer, stop).await?;
                    first(&String::from_utf8_lossy(&text), README).clone_into(&mut readme);
                }
            }
            let cut = length(&readme) >= README;
            Ok(Report::default()
                .with("success", true)
                .and(about)
                .with("files", files)
                .with("readme", readme)
                .with("readmeTruncated", cut)
                .with("rateLimit", limit)
                .line())
        })
    }
}
