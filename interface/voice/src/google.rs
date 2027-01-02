//! Google writes down what was said, as it does for `voice/wakeWords.py` today: the same
//! service with the same sound, but encrypted and with a time limit. `hearing.rs` uses it.
//!
//! The service is the free one that the Python package `SpeechRecognition` uses. Google
//! promises nothing for it. The key is given by whoever uses this and stands nowhere here.

use std::fmt;
use std::time::Duration;

use jarvis_base::secrets::Secret;
use jarvis_base::text::first;
use reqwest::redirect::Policy;
use reqwest::{Client, Url};
use serde_json::Value;

use crate::flac::flac;
use crate::whisper::RATE;

const ADDRESS: &str = "https://www.google.com/speech-api/v2/recognize";
const LANGUAGE: &str = "en-US";
/// For one phrase in all, the second try too. What is said later waits behind it.
const LIMIT: Duration = Duration::from_secs(8);

/// Why nothing was written down. The key is in none of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Google cannot be reached, or the connection broke twice.
    NoWay(String),
    TooLate(Duration),
    /// Google's number for it: 403 when the key is not taken, 429 when it was too much.
    Refused(u16),
    /// Google's answer is not as it always was.
    NotUnderstood,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoWay(why) => write!(f, "Google cannot be reached: {why}"),
            Self::TooLate(limit) => write!(f, "Google did not answer in {} seconds", limit.as_secs_f32()),
            Self::Refused(number) => write!(f, "Google refused it ({number})"),
            Self::NotUnderstood => write!(f, "Google answered something unknown"),
        }
    }
}

pub struct Google {
    client: Client,
    /// The key is in it.
    address: Secret,
    limit: Duration,
}

impl Google {
    /// # Errors
    /// This PC's encryption cannot be used.
    pub fn new(key: &Secret) -> Result<Self, String> {
        Self::at(ADDRESS, key, LIMIT)
    }

    /// Another server that answers as Google does.
    ///
    /// # Errors
    /// The same, or the address would send speech without encryption. Only to this PC itself
    /// it may go so, for tests.
    pub fn at(address: &str, key: &Secret, limit: Duration) -> Result<Self, String> {
        let asks = [
            ("client", "chromium"),
            ("lang", LANGUAGE),
            ("key", key.reveal()),
            ("pFilter", "0"),
        ];
        let address = Url::parse_with_params(address, asks).map_err(|why| why.to_string())?;
        let is_here = address.host_str() == Some("127.0.0.1");
        if address.scheme() != "https" && !is_here {
            return Err("speech is only sent encrypted, to an address with https".into());
        }
        // The development machine chooses its encryption there. Windows has its own.
        #[cfg(not(windows))]
        drop(jarvis_models::wire::Internet::new());
        let client = Client::builder()
            .user_agent("jarvis")
            .https_only(!is_here)
            .redirect(Policy::none())
            .build()
            .map_err(told)?;
        Ok(Self {
            client,
            address: Secret::new(address.as_str()),
            limit,
        })
    }

    /// What was said in a sound with [`RATE`]. Empty: nothing that Google understands.
    ///
    /// # Errors
    /// Google could not be asked. After a broken connection it is asked once more.
    pub async fn write_down(&self, sound: &[i16]) -> Result<String, Fault> {
        if sound.is_empty() {
            return Ok(String::new());
        }
        let sound = flac(sound);
        let asked = async {
            match self.ask(sound.clone()).await {
                Err(Fault::NoWay(_)) => self.ask(sound).await,
                answer => answer,
            }
        };
        let answer = tokio::time::timeout(self.limit, asked).await;
        answer.unwrap_or(Err(Fault::TooLate(self.limit)))
    }

    async fn ask(&self, sound: Vec<u8>) -> Result<String, Fault> {
        let no_way = |why| Fault::NoWay(told(why));
        let request = self
            .client
            .post(self.address.reveal())
            .header("content-type", format!("audio/x-flac; rate={RATE}"))
            .body(sound);
        let answer = request.send().await.map_err(no_way)?;
        if !answer.status().is_success() {
            return Err(Fault::Refused(answer.status().as_u16()));
        }
        words(&answer.bytes().await.map_err(no_way)?)
    }
}

/// The whole chain of reasons without the address, for the key stands in that.
fn told(why: reqwest::Error) -> String {
    let why = why.without_url();
    let mut words = vec![];
    let mut next: Option<&dyn std::error::Error> = Some(&why);
    while let Some(reason) = next {
        words.push(reason.to_string());
        next = reason.source();
    }
    first(&words.join(": "), 300).to_owned()
}

/// Google's answer: one JSON in each line, the first ones often with nothing in them. Of the
/// texts in the first that has some, the first is Google's best.
fn words(answer: &[u8]) -> Result<String, Fault> {
    let answer = std::str::from_utf8(answer).map_err(|_| Fault::NotUnderstood)?;
    for line in answer.lines().filter(|line| !line.trim().is_empty()) {
        let line: Value = serde_json::from_str(line).map_err(|_| Fault::NotUnderstood)?;
        let results = line["result"].as_array().ok_or(Fault::NotUnderstood)?;
        if let Some(one) = results.first() {
            let text = one["alternative"][0]["transcript"].as_str();
            return Ok(text.unwrap_or_default().trim().to_owned());
        }
    }
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_google_answers() {
        let read = |answer: &str| words(answer.as_bytes());
        let usual = "{\"result\":[]}\n{\"result\":[{\"alternative\":[{\"transcript\":\"Jarvis open YouTube\",\
            \"confidence\":0.9},{\"transcript\":\"Travis open YouTube\"}],\"final\":true}],\"result_index\":0}\n";
        assert_eq!(read(usual).unwrap(), "Jarvis open YouTube");
        for nothing in [
            "",
            "\n",
            "{\"result\":[]}\n",
            "{\"result\":[{\"alternative\":[]}]}",
            "{\"result\":[{}]}",
        ] {
            assert_eq!(read(nothing).unwrap(), "", "{nothing}");
        }
        for wrong in ["<html>", "{}", "[1]", "{\"result\":5}"] {
            assert_eq!(read(wrong), Err(Fault::NotUnderstood), "{wrong}");
        }
        assert_eq!(words(&[0xFF, 0xFE]), Err(Fault::NotUnderstood));
    }

    #[test]
    fn speech_never_goes_out_open() {
        let key = Secret::new("a-key");
        let at = |address: &str| Google::at(address, &key, LIMIT).map(|_| ());
        at(ADDRESS).unwrap();
        at("http://127.0.0.1:9").unwrap();
        for open in [
            "http://www.google.com/speech-api/v2/recognize",
            "http://127.0.0.1.example.com/",
            "http://192.168.1.5/",
            "http://localhost/",
        ] {
            assert!(at(open).unwrap_err().contains("encrypted"), "{open}");
        }
    }
}
