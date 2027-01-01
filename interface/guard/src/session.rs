//! Full control mode: for some minutes, changes run without a question each
//! time (`control/permissionSession.ts`). It lives in
//! `data/security/permission_session.json`, in the form the old brain reads, and
//! goes on after a restart.
//!
//! It is switched on only from inside the call the owner said yes to.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jarvis_base::chance::{in_36, letters};
use jarvis_base::fault::{Fault, Kind};
use jarvis_base::settings::Settings;
use jarvis_base::time::{clock, iso, now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::audit::Audit;
use crate::permit::{By, Running};

/// The longest it runs, and the most that is left after more time was added.
pub const LONGEST_MINUTES: f64 = 30.0;
const MINUTE: u64 = 60_000;
const LONGEST: u64 = 30 * MINUTE;
/// How early the owner is told that it ends.
const WARN: u64 = 5 * MINUTE;
const LOG_LINES: usize = 500;

/// The tool that switches it on.
pub const TOOL: &str = "enable_full_control_session";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    level: u8,
    full_control_expires_at: Option<u64>,
    activated_at: Option<u64>,
    activated_by: Option<String>,
    session_id: Option<String>,
}

/// What the owner should hear about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    EndsSoon { minutes: u64 },
    Ended,
}

pub struct Session {
    /// The level without full control mode: 1, or 0 when the owner says so.
    base: u8,
    state: Mutex<(State, bool)>,
    file: PathBuf,
    log: PathBuf,
    audit: Arc<Audit>,
}

/// From 1 to 30 minutes; what is no number is 30.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "from 1 to 30")]
fn minutes(asked: f64) -> u64 {
    let asked = if asked.is_finite() { asked } else { LONGEST_MINUTES };
    (asked.clamp(1.0, LONGEST_MINUTES) * MINUTE as f64) as u64
}

impl Session {
    pub fn new(data: &Path, settings: &Settings, audit: Arc<Audit>) -> Self {
        let base = u8::from(settings.text("JARVIS_DEFAULT_PERMISSION_LEVEL") != Some("0"));
        let session = Self {
            base,
            state: Mutex::new((Self::off(base), false)),
            file: data.join("security").join("permission_session.json"),
            log: data.join("logs").join("permission_session_log.json"),
            audit,
        };
        session.restore(now_ms());
        session
    }

    fn off(level: u8) -> State {
        State {
            level,
            full_control_expires_at: None,
            activated_at: None,
            activated_by: None,
            session_id: None,
        }
    }

    fn lock(&self) -> MutexGuard<'_, (State, bool)> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The level that holds now.
    pub fn level(&self) -> u8 {
        self.level_at(now_ms())
    }

    fn level_at(&self, now: u64) -> u8 {
        self.end_when_over(now);
        self.lock().0.level
    }

    /// The level while full control mode is off.
    pub fn without_mode(&self) -> u8 {
        self.base
    }

    pub fn is_on(&self) -> bool {
        self.level() == 2
    }

    /// Seconds that are left.
    pub fn left(&self) -> Option<u64> {
        let until = self.lock().0.full_control_expires_at?;
        Some((until.saturating_sub(now_ms()) + 500) / 1000)
    }

    /// Switches it on, from inside the call the owner said yes to.
    ///
    /// # Errors
    /// `Refused` for any other call, and when nobody was asked.
    pub fn switch_on(&self, call: &Running, asked: f64, source: &str) -> Result<u64, Fault> {
        if call.tool() != TOOL || !matches!(call.by(), By::Answer { .. }) {
            return Err(Fault::new(
                Kind::Refused,
                "full control mode needs the owner's yes to exactly this",
            ));
        }
        let (now, length) = (now_ms(), minutes(asked));
        let until = now + length;
        let id = format!("ps_{}_{}", in_36(now), letters(b"0123456789abcdefghijklmnopqrstuv", 5));
        *self.lock() = (
            State {
                level: 2,
                full_control_expires_at: Some(until),
                activated_at: Some(now),
                activated_by: Some(source.to_owned()),
                session_id: Some(id.clone()),
            },
            false,
        );
        let long = length / MINUTE;
        tracing::info!("Full control mode is on for {long} min, until {}.", clock(until));
        self.audit.session(
            "activate",
            true,
            &format!("Full Control Mode enabled for {long} min via {source}."),
            Some(until),
        );
        self.write_log(&json!({
            "ts": iso(now), "sessionId": id, "event": "activate", "level": 2, "expiresAt": iso(until),
            "durationMinutes": long, "activatedBy": source,
        }));
        self.save();
        Ok(until)
    }

    /// Adds time while it is on. Never more than 30 minutes are left afterwards.
    pub fn add(&self, asked: f64) -> bool {
        let now = now_ms();
        self.end_when_over(now);
        let (id, until, more) = {
            let mut state = self.lock();
            let Some(before) = state.0.full_control_expires_at.filter(|_| state.0.level == 2) else {
                return false;
            };
            let wanted = if asked.is_finite() && asked > 0.0 {
                minutes(asked.max(1.0))
            } else {
                0
            };
            let until = (before + wanted).min(now + LONGEST);
            state.0.full_control_expires_at = Some(until);
            state.1 = false;
            (
                state.0.session_id.clone(),
                until,
                (until.saturating_sub(before) + MINUTE / 2) / MINUTE,
            )
        };
        tracing::info!("Full control mode goes on for {more} min more, until {}.", clock(until));
        let id = id.unwrap_or_else(|| "unknown".into());
        self.audit.session(
            "renew",
            true,
            &format!("Session {id} extended by {more} min."),
            Some(until),
        );
        self.write_log(&json!({
            "ts": iso(now), "sessionId": id, "event": "renew", "level": 2, "expiresAt": iso(until), "durationMinutes": more,
        }));
        self.save();
        true
    }

    /// Always possible, for everybody.
    pub fn switch_off(&self, why: &str) {
        self.end(
            "deactivate",
            true,
            &format!("Full Control Mode disabled. Reason: {why}"),
            why,
        );
    }

    fn end(&self, event: &str, approved: bool, audit: &str, why: &str) {
        let before = {
            let mut state = self.lock();
            if state.0.level == self.base && state.0.full_control_expires_at.is_none() {
                return;
            }
            std::mem::replace(&mut *state, (Self::off(self.base), false)).0
        };
        tracing::info!("Full control mode is off ({why}).");
        self.audit.session(event, approved, audit, None);
        self.write_log(&json!({
            "ts": iso(now_ms()), "sessionId": before.session_id.unwrap_or_else(|| "unknown".into()), "event": event,
            "level": 0, "reason": why,
        }));
        self.save();
    }

    fn end_when_over(&self, now: u64) -> bool {
        let over = self.lock().0.full_control_expires_at.is_some_and(|until| now > until);
        if over {
            self.end(
                "expire",
                false,
                "Session auto-revoked due to timeout.",
                "auto_revoke_timeout",
            );
        }
        over
    }

    /// To be called now and then: ends it in time, and says so before.
    pub fn look(&self) -> Option<News> {
        self.look_at(now_ms())
    }

    fn look_at(&self, now: u64) -> Option<News> {
        if self.end_when_over(now) {
            return Some(News::Ended);
        }
        let mut state = self.lock();
        let left = state.0.full_control_expires_at?.saturating_sub(now);
        if left == 0 || left > WARN || std::mem::replace(&mut state.1, true) {
            return None;
        }
        Some(News::EndsSoon {
            minutes: left.div_ceil(MINUTE),
        })
    }

    pub fn status(&self) -> String {
        let level = match self.level() {
            0 => "Level 0: Read Only",
            1 => "Level 1: Safe Control",
            _ => "Level 2: Full Control Session",
        };
        let left = self.left().map_or_else(String::new, |s| {
            let id = self.lock().0.session_id.clone().unwrap_or_else(|| "?".into());
            format!(" ({}m {}s remaining, session: {id})", s / 60, s % 60)
        });
        format!("Current Permission Level: {level}{left}")
    }

    /// The name of the session, and who switched it on.
    pub fn about(&self) -> (Option<String>, Option<String>) {
        let _ = self.level(); // one that is over is no session
        let state = self.lock();
        (state.0.session_id.clone(), state.0.activated_by.clone())
    }

    /// Anybody can write into the file. An end that is further away than the
    /// longest session was not written by JARVIS, and does not count.
    fn restore(&self, now: u64) {
        let Some(saved) = std::fs::read_to_string(&self.file)
            .ok()
            .and_then(|text| serde_json::from_str::<State>(&text).ok())
        else {
            return;
        };
        let (Some(until), 2) = (saved.full_control_expires_at, saved.level) else {
            return;
        };
        let longest = LONGEST + MINUTE;
        let believable = until <= now + longest
            && saved
                .activated_at
                .is_none_or(|from| from <= now && until.saturating_sub(from) <= longest);
        if now >= until {
            tracing::info!("The full control mode of last time is over.");
        } else if believable {
            tracing::info!("Full control mode goes on until {}.", clock(until));
            self.lock().0 = saved;
            return;
        } else {
            tracing::warn!(
                "The saved full control mode claims to last until {}: not taken over.",
                iso(until)
            );
            self.audit.session(
                "restore_refused",
                false,
                "Saved session expiry beyond the session limit; not restored.",
                None,
            );
        }
        self.save();
    }

    fn save(&self) {
        let state = self.lock().0.clone();
        let saved = serde_json::to_string_pretty(&state)
            .map_err(std::io::Error::from)
            .and_then(|text| {
                self.file.parent().map_or(Ok(()), std::fs::create_dir_all)?;
                std::fs::write(&self.file, text)
            });
        if let Err(e) = saved {
            tracing::warn!("Full control mode cannot be saved: {e}");
        }
    }

    fn write_log(&self, line: &Value) {
        let mut lines = std::fs::read_to_string(&self.log)
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<Value>>(&text).ok())
            .unwrap_or_default();
        lines.push(line.clone());
        lines.drain(..lines.len().saturating_sub(LOG_LINES));
        let written = serde_json::to_string_pretty(&lines)
            .map_err(std::io::Error::from)
            .and_then(|text| {
                self.log.parent().map_or(Ok(()), std::fs::create_dir_all)?;
                std::fs::write(&self.log, text)
            });
        if let Err(e) = written {
            tracing::warn!("The log of full control mode cannot be written: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::permit::Permit;

    struct Data(PathBuf);

    impl Data {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("jarvis-session-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(folder.join("security")).unwrap();
            Self(folder)
        }

        fn session(&self) -> Session {
            Session::new(&self.0, &Settings::default(), Arc::new(Audit::new(&self.0)))
        }

        fn write(&self, state: &Value) {
            std::fs::write(self.0.join("security/permission_session.json"), state.to_string()).unwrap();
        }
    }

    impl Drop for Data {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn running(tool: &str, by: By) -> Running {
        let args = serde_json::Map::new();
        Permit::new(tool, &args, None, None, 3, 0, by)
            .open(tool, &args)
            .unwrap()
    }

    fn yes() -> By {
        By::Answer { question: "q".into() }
    }

    #[test]
    fn only_the_owners_yes_to_exactly_this_switches_it_on() {
        let data = Data::new("yes");
        let session = data.session();
        assert_eq!(session.level(), 1);
        for call in [
            running("files", yes()),
            running(TOOL, By::Level),
            running(TOOL, By::Rule),
        ] {
            assert_eq!(session.switch_on(&call, 15.0, "voice").unwrap_err().kind, Kind::Refused);
        }
        assert_eq!(session.level(), 1);
        session.switch_on(&running(TOOL, yes()), 15.0, "voice").unwrap();
        assert!(session.is_on());
        assert!(
            session
                .status()
                .starts_with("Current Permission Level: Level 2: Full Control Session (1")
        );
        // It goes on after a restart, and the old brain's form is kept.
        assert!(data.session().is_on());
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(data.0.join("security/permission_session.json")).unwrap())
                .unwrap();
        assert_eq!((&saved["level"], &saved["activatedBy"]), (&json!(2), &json!("voice")));
        session.switch_off("manual");
        assert_eq!((session.level(), data.session().level()), (1, 1));
    }

    #[test]
    fn it_ends_by_itself_and_is_never_longer_than_half_an_hour() {
        let data = Data::new("ends");
        let session = data.session();
        let until = session.switch_on(&running(TOOL, yes()), 500.0, "cli").unwrap();
        let now = now_ms();
        assert!(until <= now + LONGEST);
        assert!(session.add(20.0) && session.left().unwrap() <= 1_800);
        let until = session.lock().0.full_control_expires_at.unwrap();
        assert_eq!(session.look_at(until - 6 * MINUTE), None);
        assert_eq!(session.look_at(until - 4 * MINUTE), Some(News::EndsSoon { minutes: 4 }));
        assert_eq!(session.look_at(until - 3 * MINUTE), None, "it is said once");
        assert_eq!(session.level_at(until), 2);
        assert_eq!(
            (session.level_at(until + 1), session.is_on(), session.add(5.0)),
            (1, false, false)
        );
    }

    #[test]
    fn a_forged_file_is_not_believed() {
        let data = Data::new("forged");
        let now = now_ms();
        let state = |until: u64, from: Value| json!({"level": 2, "fullControlExpiresAt": until, "activatedAt": from, "activatedBy": "cli", "sessionId": "ps_x"});
        for forged in [
            state(now + 24 * 60 * MINUTE, json!(now)),
            state(now + 24 * 60 * MINUTE, json!(null)),
            state(now + 10 * MINUTE, json!(now - 60 * MINUTE)),
            state(now + 10 * MINUTE, json!(now + 5 * MINUTE)),
            state(now - 1, json!(now - MINUTE)),
            json!({"level": 2, "fullControlExpiresAt": null, "activatedAt": null, "activatedBy": null, "sessionId": null}),
            json!({"level": 4, "fullControlExpiresAt": now + MINUTE, "activatedAt": now, "activatedBy": "x", "sessionId": "x"}),
            json!("nonsense"),
        ] {
            data.write(&forged);
            assert_eq!(data.session().level(), 1, "{forged}");
        }
        data.write(&state(now + 10 * MINUTE, json!(now - MINUTE)));
        assert_eq!(data.session().level(), 2, "a true one goes on");
    }

    #[test]
    fn the_owner_can_start_with_looking_only() {
        let data = Data::new("zero");
        let settings = Settings::of([("JARVIS_DEFAULT_PERMISSION_LEVEL", " 0 ")]);
        assert_eq!(
            Session::new(&data.0, &settings, Arc::new(Audit::new(&data.0))).level(),
            0
        );
    }
}
