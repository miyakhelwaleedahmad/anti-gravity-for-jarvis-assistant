//! The backup: any server that speaks the same language, OpenRouter on the
//! owner's PC (`bridge/openaiProvider.ts`). It always sends its own model.

use std::sync::Arc;
use std::time::Duration;

use jarvis_base::secrets::Secret;
use jarvis_base::settings::Settings;
use jarvis_base::{hits, replaced};
use serde_json::json;

use crate::fault::{ModelFault, Why};
use crate::providers::Patience;
use crate::route::Category;
use crate::talk::{Choice, Later, Provider, Reply, Request, Takes, Tell, Tokens, served_model, tool_calls};
use crate::wire::{Ask, Wire};

const USUAL_ADDRESS: &str = "https://api.openai.com/v1";

pub struct Backup {
    address: String,
    key: Secret,
    model: String,
    /// Tokens on top of the caller's limit: a model that thinks first spends
    /// the limit on thinking, and the owner heard half a sentence.
    room_to_think: u64,
    limit: Duration,
    wire: Arc<dyn Wire>,
}

impl Backup {
    pub fn of(settings: &Settings, wire: Arc<dyn Wire>) -> Self {
        let room = settings.text("JARVIS_FALLBACK_THINKING_TOKENS");
        Self {
            address: settings
                .raw("JARVIS_FALLBACK_BASE_URL")
                .unwrap_or(USUAL_ADDRESS)
                .trim_end_matches('/')
                .to_owned(),
            key: settings.secret("JARVIS_FALLBACK_API_KEY"),
            model: settings
                .raw("JARVIS_FALLBACK_MODEL")
                .unwrap_or("gpt-4o-mini")
                .to_owned(),
            room_to_think: room.and_then(|n| n.parse().ok()).unwrap_or(1_000),
            limit: Patience::of(settings).usual,
            wire,
        }
    }

    /// Whether the server answers and offers the model. Some servers show their
    /// list to everybody, so this does not prove the key.
    ///
    /// # Errors
    /// What is wrong.
    pub async fn check(&self) -> Result<(), ModelFault> {
        let ask = Ask {
            url: format!("{}/models", self.address),
            headers: self.key_header(),
            body: None,
        };
        let answer = async { self.wire.send(ask).await.map_err(ModelFault::from) };
        let list = self.in_time(async {
            let answer = answer.await?;
            if !answer.is_good() {
                let status = answer.status;
                return Err(ModelFault::new(
                    Some(status),
                    format!("Request failed with status code {status}"),
                ));
            }
            answer.json().await
        });
        let list = list.await?;
        let mut offered = list["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m["id"].as_str());
        if offered.any(|id| id == self.model) {
            return Ok(());
        }
        Err(ModelFault::of(
            Why::Model,
            format!(
                "The server does not offer the model \"{}\" (JARVIS_FALLBACK_MODEL). Check the name.",
                self.model
            ),
        ))
    }

    fn key_header(&self) -> Vec<(&'static str, String)> {
        if self.key.is_empty() {
            return Vec::new();
        }
        vec![("Authorization", format!("Bearer {}", self.key.reveal()))]
    }

    async fn in_time<T>(&self, work: impl Future<Output = Result<T, ModelFault>>) -> Result<T, ModelFault> {
        tokio::time::timeout(self.limit, work).await.unwrap_or_else(|_| {
            Err(ModelFault::of(
                Why::Timeout,
                format!("timeout of {}ms exceeded", self.limit.as_millis()),
            ))
        })
    }

    async fn answer(&self, request: Request) -> Result<Reply, ModelFault> {
        if !self.is_ready() {
            return Err(ModelFault::of(
                Why::Auth,
                "The backup model is not configured: set JARVIS_FALLBACK_API_KEY or JARVIS_FALLBACK_BASE_URL.",
            ));
        }
        let longest = request.max_tokens.map_or(1_500, |most| most + self.room_to_think);
        let mut messages = request.messages;
        for call in messages.iter_mut().flat_map(|m| &mut m.tool_calls) {
            // Gemini's own signature means nothing here and may be refused.
            call.extra_content = None;
        }
        let mut body = json!({
            "model": self.model,
            "messages": messages,
            "temperature": request.temperature.unwrap_or(0.7),
            "max_tokens": longest,
        });
        if !request.tools.is_empty() {
            body["tools"] = json!(request.tools);
            body["tool_choice"] = json!(request.tool_choice.unwrap_or(Choice::Auto));
        }
        let answer = self
            .wire
            .send(Ask {
                url: format!("{}/chat/completions", self.address),
                headers: self.key_header(),
                body: Some(body),
            })
            .await?;
        if !answer.is_good() {
            let status = answer.status;
            return Err(ModelFault::new(
                Some(status),
                format!("Request failed with status code {status}"),
            ));
        }
        let answer = answer.json().await?;
        let choice = &answer["choices"][0];
        let calls = tool_calls(&choice["message"]);
        let mut content = choice["message"]["content"].as_str().unwrap_or("").to_owned();
        if calls.is_empty() {
            let ended = choice["finish_reason"].as_str();
            let cut_off = ended == Some("length");
            let mut said = without_thinking(&content);
            // A spoken reply never stops inside a sentence. A plan is passed on as it came.
            if cut_off && request.category == Some(Category::Conversation) {
                said = whole_sentences(&said).to_owned();
                content.clone_from(&said);
            }
            if said.is_empty() {
                return Err(ModelFault::of(
                    Why::BadResponse,
                    if cut_off {
                        format!(
                            "The backup model used the whole max_tokens budget ({longest}) before answering. Raise \
                             JARVIS_FALLBACK_THINKING_TOKENS, or use a model that thinks less."
                        )
                    } else {
                        let ended = ended.unwrap_or("none");
                        format!("The backup model returned empty content (finish_reason={ended}).")
                    },
                ));
            }
        }
        Ok(Reply {
            content,
            tool_calls: calls,
            usage: answer["usage"].is_object().then(|| Tokens::read(&answer["usage"])),
            model: served_model(&answer),
        })
    }
}

/// Without the model's thinking, also when it was cut off inside it.
fn without_thinking(text: &str) -> String {
    replaced!(text, r"<think>[\s\S]*?(?:<\/think>|$)", "g", "")
        .trim()
        .to_owned()
}

/// Up to the end of its last whole sentence.
fn whole_sentences(text: &str) -> &str {
    jarvis_base::pattern!(END, r#"[.!?…]+["'”’)\]*]*(?=\s|$)"#, "g");
    let mut end = 0;
    for hit in END.all(text) {
        let (before, after) = (&text[..hit.start()], hit.start() + hit.all().len());
        // "1." begins a list, and "2." at the very end may be the start of "2.5".
        if hits!(r"\d$", before) && (hits!(r"(?:^|\n)\s*\d+$", before) || after == text.len()) {
            continue;
        }
        end = after;
    }
    &text[..end]
}

impl Provider for Backup {
    fn takes(&self) -> Option<Takes> {
        Some(Takes {
            streaming: false,
            tools: true,
            images: false,
            audio: false,
            own_breaker: false,
        })
    }

    /// A server on this PC may need no key.
    fn is_ready(&self) -> bool {
        !self.key.is_empty() || self.address != USUAL_ADDRESS
    }

    fn own_model(&self) -> Option<&str> {
        Some(&self.model)
    }

    fn ask(&self, request: Request) -> Later<'_, Result<Reply, ModelFault>> {
        Box::pin(self.in_time(self.answer(request)))
    }

    /// It has no stream: the whole reply is one piece.
    fn stream<'a>(&'a self, request: Request, tell: Tell<'a>) -> Later<'a, Result<Option<Tokens>, ModelFault>> {
        Box::pin(async move {
            let reply = self.ask(request).await?;
            tell(&reply.content);
            Ok(reply.usage)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_off_reply_ends_with_a_sentence() {
        for (text, whole) in [
            ("One. Two. Thr", "One. Two."),
            ("He said \"no.\" Then he", "He said \"no.\""),
            ("It costs 2.", ""),
            ("Do this:\n1. First\n2", ""),
            ("It is 3.5 km. Go", "It is 3.5 km."),
            ("nothing", ""),
        ] {
            assert_eq!(whole_sentences(text), whole, "{text}");
        }
        assert_eq!(without_thinking("<think>a\nb</think> Yes. <think>cut"), "Yes.");
    }
}
