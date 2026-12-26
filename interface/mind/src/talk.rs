//! Following JARVIS: ask what changed, answer with the picture, again and
//! again. JARVIS never waits for this program.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use jarvis_link::http;
use jarvis_link::place::secret;
use serde::{Deserialize, Serialize};

use crate::attention::{Attention, Reply, Suggestion};
use crate::eyes::Sight;
use crate::facts::{Facts, Picture, VERSION};
use crate::improve::{self, Advice};
use crate::keep;

/// How long JARVIS holds a question open when nothing changes.
const HOLD: Duration = Duration::from_secs(10);
const SILENT: Duration = Duration::from_secs(16);

#[derive(Clone, Debug)]
pub struct Limits {
    /// JARVIS forgets a picture after 90 s, so it is sent again before that.
    pub renew: Duration,
    /// Between two tries while JARVIS does not answer.
    pub pause: Duration,
    /// JARVIS is gone: this program ends too. JARVIS starts it again.
    pub gone: Duration,
    /// The shortest time between two writings of the counts.
    pub keep: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            renew: Duration::from_secs(30),
            pause: Duration::from_secs(2),
            gone: Duration::from_secs(60),
            keep: Duration::from_secs(60),
        }
    }
}

/// Why the program ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    JarvisGone,
    /// JARVIS does not have this connector, or another version of it.
    OtherVersion,
}

pub(crate) enum Trouble {
    /// Try again after a pause.
    Later,
    End(End),
}

pub(crate) struct Talk {
    pub agent: ureq::Agent,
    pub base: String,
    pub key: String,
}

impl Talk {
    fn facts(&self, after: u64) -> Result<Facts, Trouble> {
        let mut answer = self
            .agent
            .get(format!(
                "{}/api/mind/facts?after={after}&wait={}",
                self.base,
                HOLD.as_millis()
            ))
            .header("Authorization", &format!("Bearer {}", self.key))
            .call()
            .map_err(|_| Trouble::Later)?;
        checked(answer.status().as_u16())?;
        let text = http::read_text(&mut answer).map_err(|_| Trouble::Later)?;
        let facts: Facts = serde_json::from_str(&text).map_err(|_| Trouble::End(End::OtherVersion))?;
        if facts.v == VERSION {
            Ok(facts)
        } else {
            Err(Trouble::End(End::OtherVersion))
        }
    }

    /// `what`: "picture" or "scene".
    pub fn send(&self, what: &str, message: &impl Serialize) -> Result<(), Trouble> {
        let body = serde_json::to_string(message).map_err(|_| Trouble::Later)?;
        let answer = self
            .agent
            .post(format!("{}/api/mind/{what}", self.base))
            .header("Authorization", &format!("Bearer {}", self.key))
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|_| Trouble::Later)?;
        checked(answer.status().as_u16())
    }

    /// False: this JARVIS does not take advice.
    fn advise(&self, advice: &Advice) -> Result<bool, Trouble> {
        let body = serde_json::to_string(advice).map_err(|_| Trouble::Later)?;
        let answer = self
            .agent
            .post(format!("{}/api/mind/improve", self.base))
            .header("Authorization", &format!("Bearer {}", self.key))
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|_| Trouble::Later)?;
        match answer.status().as_u16() {
            // 400: a problem was solved in this moment; the next advice is without it.
            200 | 400 => Ok(true),
            // JARVIS before phase 8: the rest goes on.
            404 => Ok(false),
            _ => Err(Trouble::Later),
        }
    }

    fn suggest(&self, s: &Suggestion) -> Result<Reply, Trouble> {
        #[derive(Deserialize)]
        struct Said {
            taken: bool,
            again: Option<String>,
        }
        let body = serde_json::to_string(s).map_err(|_| Trouble::Later)?;
        let mut answer = self
            .agent
            .post(format!("{}/api/mind/suggest", self.base))
            .header("Authorization", &format!("Bearer {}", self.key))
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|_| Trouble::Later)?;
        match answer.status().as_u16() {
            200 => {}
            // JARVIS before phase 6: the rest goes on.
            404 => return Ok(Reply::Never),
            400 => return Ok(Reply::NotThis),
            _ => return Ok(Reply::Later),
        }
        let text = http::read_text(&mut answer).map_err(|_| Trouble::Later)?;
        let said: Said = serde_json::from_str(&text).map_err(|_| Trouble::Later)?;
        Ok(match said.again.as_deref() {
            _ if said.taken => Reply::Taken,
            Some("no") => Reply::NotThis,
            _ => Reply::Later,
        })
    }
}

fn checked(status: u16) -> Result<(), Trouble> {
    match status {
        200 => Ok(()),
        404 => Err(Trouble::End(End::OtherVersion)),
        // Among them 400: the picture was about JARVIS's run before this one.
        _ => Err(Trouble::Later),
    }
}

/// Follows JARVIS until it is gone. `data`: JARVIS's data folder, with the key.
pub fn follow(data: &Path, port: u16, limits: &Limits, sight: &Sight) -> End {
    let agent = http::agent(SILENT);
    let base = http::base(port);
    let mut mind = keep::Keeper::open(data, limits.keep);
    let mut heed = Heed {
        sight,
        attention: Attention::default(),
    };
    let end = until_the_end(data, &agent, &base, limits, &mut mind, &mut heed);
    mind.save();
    end
}

/// What decides when JARVIS could speak first.
struct Heed<'a> {
    sight: &'a Sight,
    attention: Attention,
}

fn until_the_end(
    data: &Path,
    agent: &ureq::Agent,
    base: &str,
    limits: &Limits,
    mind: &mut keep::Keeper,
    heed: &mut Heed,
) -> End {
    let mut heard = Instant::now();
    loop {
        // Read again each time: JARVIS makes the key at its first start.
        if let Some(key) = secret(data, "mind_key") {
            let talk = Talk {
                agent: agent.clone(),
                base: base.to_owned(),
                key,
            };
            if let Trouble::End(end) = exchange(&talk, mind, limits, heed, &mut heard) {
                return end;
            }
        }
        if heard.elapsed() >= limits.gone {
            return End::JarvisGone;
        }
        std::thread::sleep(limits.pause);
    }
}

/// Goes on until something is wrong.
fn exchange(talk: &Talk, mind: &mut keep::Keeper, limits: &Limits, heed: &mut Heed, heard: &mut Instant) -> Trouble {
    let mut after = 0;
    let mut sent: Option<(Picture, Instant)> = None;
    let mut advised: Option<Advice> = None;
    let mut takes_advice = true;
    loop {
        let facts = match talk.facts(after) {
            Ok(facts) => facts,
            Err(trouble) => return trouble,
        };
        *heard = Instant::now();
        after = facts.rev;
        let picture = mind.picture(&facts);
        mind.save_now_and_then();
        let told = heed.sight.now();
        if let Some(s) = heed.attention.next(&facts, &picture, told.as_ref()) {
            match talk.suggest(&s) {
                Ok(reply) => heed.attention.answered(&s, reply, facts.now),
                Err(trouble) => return trouble,
            }
        }
        if sent
            .as_ref()
            .is_none_or(|(last, at)| *last != picture || at.elapsed() >= limits.renew)
        {
            if let Err(trouble) = talk.send("picture", &picture) {
                return trouble;
            }
            sent = Some((picture, Instant::now()));
        }
        let advice = improve::advice(&facts);
        if takes_advice && advised.as_ref() != Some(&advice) {
            takes_advice = match talk.advise(&advice) {
                Ok(taken) => taken,
                Err(trouble) => return trouble,
            };
            advised = Some(advice);
        }
    }
}

/// JARVIS's data folder, from what JARVIS says when it starts this program.
pub fn data_folder(starts: impl IntoIterator<Item = PathBuf>, data_root: Option<PathBuf>) -> Option<PathBuf> {
    let jarvis = jarvis_link::place::find_folder(starts)?;
    Some(jarvis_link::place::data_folder(&jarvis, data_root))
}
