//! The search by meaning: a small model in a program of its own, on port 8000
//! (`memory/vectorMemory.py`), until it moves into the brain (phase 8). It is
//! only a help. Without it facts are found by their words.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use jarvis_base::chance::bits;
use jarvis_base::settings::Settings;
use jarvis_models::talk::Later;
use serde_json::{Value, json};

/// A text that is near in its meaning, from 0 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Near {
    pub text: String,
    pub id: Option<String>,
    pub score: f64,
}

pub trait Index: Send + Sync {
    /// The nearest first.
    fn search<'a>(&'a self, question: &'a str, most: usize) -> Later<'a, Result<Vec<Near>, String>>;
    /// Empty when nothing is near, or when nobody answers.
    fn near<'a>(&'a self, question: &'a str, most: usize) -> Later<'a, Vec<Near>> {
        Box::pin(async move {
            let found = self.search(question, most).await;
            found
                .inspect_err(|e| tracing::debug!("no search by meaning: {e}"))
                .unwrap_or_default()
        })
    }
    fn add<'a>(&'a self, text: &'a str, id: &'a str) -> Later<'a, Result<(), String>>;
    /// What became of it, in words.
    fn remove<'a>(&'a self, text: &'a str) -> Later<'a, String>;
}

/// There is none.
pub struct NoIndex;

impl Index for NoIndex {
    fn search<'a>(&'a self, _: &'a str, _: usize) -> Later<'a, Result<Vec<Near>, String>> {
        Box::pin(async { Err("not running".into()) })
    }
    fn add<'a>(&'a self, _: &'a str, _: &'a str) -> Later<'a, Result<(), String>> {
        Box::pin(async { Err("not running".into()) })
    }
    fn remove<'a>(&'a self, _: &'a str) -> Later<'a, String> {
        Box::pin(async { "not running".into() })
    }
}

const TOO_LONG: Duration = Duration::from_secs(5);

/// The program on this PC. It answers only those who know its word.
pub struct Service {
    address: String,
    token_file: PathBuf,
    token: String,
    agent: ureq::Agent,
}

/// The word both sides know: from the settings, or from a file that whoever
/// comes first makes.
fn token(settings: &Settings, file: &Path) -> std::io::Result<String> {
    if let Some(set) = settings.text("JARVIS_VECTOR_TOKEN") {
        return Ok(set.trim().to_owned());
    }
    let known = || std::fs::read_to_string(file).map(|text| text.trim().to_owned());
    if let Ok(token) = known()
        && !token.is_empty()
    {
        return Ok(token);
    }
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let token: String = (0..4).map(|_| format!("{:016x}", bits())).collect();
    let made = std::fs::OpenOptions::new().write(true).create_new(true).open(file);
    match made {
        Ok(mut out) => {
            std::io::Write::write_all(&mut out, token.as_bytes())?;
            Ok(token)
        }
        // Another program was a moment earlier.
        Err(_) => known(),
    }
}

impl Service {
    /// `data`: JARVIS's data folder.
    pub fn new(data: &Path, settings: &Settings) -> Arc<Self> {
        Self::at("http://127.0.0.1:8000", data, settings)
    }

    pub fn at(address: &str, data: &Path, settings: &Settings) -> Arc<Self> {
        let token_file = data.join("security").join("vector_token");
        let token = token(settings, &token_file).unwrap_or_else(|e| {
            tracing::warn!("the search by meaning has no word to be known by: {e}");
            String::new()
        });
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(TOO_LONG))
            .http_status_as_error(true)
            .build();
        Arc::new(Self {
            address: address.to_owned(),
            token_file,
            token,
            agent: agent.into(),
        })
    }

    async fn ask(&self, what: &'static str, body: Value) -> Result<Value, String> {
        let request = self
            .agent
            .post(format!("{}/{what}", self.address))
            .header("Content-Type", "application/json")
            .header("X-JARVIS-Token", &self.token);
        let asked = tokio::task::spawn_blocking(move || {
            let answer = request.send(body.to_string().as_bytes());
            let mut answer = answer.map_err(|e| e.to_string())?;
            let text = answer.body_mut().read_to_string().map_err(|e| e.to_string())?;
            serde_json::from_str(&text).map_err(|e| e.to_string())
        });
        asked
            .await
            .unwrap_or_else(|_| Err("the question was broken off".into()))
    }

    /// Where the word is kept.
    pub fn token_file(&self) -> &Path {
        &self.token_file
    }
}

impl Index for Service {
    fn search<'a>(&'a self, question: &'a str, most: usize) -> Later<'a, Result<Vec<Near>, String>> {
        Box::pin(async move {
            let found = self.ask("search", json!({"query": question, "top_k": most})).await?;
            let one = |near: &Value| {
                Some(Near {
                    text: near["text"].as_str()?.to_owned(),
                    id: near["fact_id"].as_str().map(str::to_owned),
                    score: near["score"].as_f64()?,
                })
            };
            // Without a list it did not search: the model may still be loading.
            let all = found["results"].as_array().ok_or("it gave no answer to the search")?;
            Ok(all.iter().filter_map(one).collect())
        })
    }

    fn add<'a>(&'a self, text: &'a str, id: &'a str) -> Later<'a, Result<(), String>> {
        Box::pin(async move {
            self.ask("embed", json!({"text": text, "fact_id": id}))
                .await
                .map(|_| ())
        })
    }

    fn remove<'a>(&'a self, text: &'a str) -> Later<'a, String> {
        Box::pin(async move {
            match self.ask("delete", json!({ "text": text })).await {
                Ok(answer) => match answer["error"].as_str() {
                    Some(error) => format!("error: {}", jarvis_base::text::first(error, 120)),
                    None => "deleted".into(),
                },
                Err(why) => format!("not reachable: {}", jarvis_base::text::first(&why, 120)),
            }
        })
    }
}
