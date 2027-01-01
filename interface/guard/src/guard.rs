//! The guard itself: one way in for every call of a tool.

use std::path::Path;
use std::sync::Arc;

use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use serde_json::Value;

use crate::audit::Audit;
use crate::files::{Disk, Files, Folders};
use crate::gate::{Decided, Front, Gate};
use crate::permit::{By, Permit, Running};
use crate::projects::{Projects, roots};
use crate::question::{About, AgentIds, Caller, Goal, Question, Source, Undo};
use crate::rate::Rates;
use crate::risk::{Args, Asker, Decision, Policy, Risk, Seen, assess, call_name, decide, word};
use crate::session::{self, Session};
use crate::trust::{said_to_remember, without_asking};

/// One call of a tool, with what the tool says about itself.
#[derive(Clone, Copy, Debug)]
pub struct Call<'a> {
    pub tool: &'a str,
    pub args: &'a Args,
    /// The risk of this action in the tool's own words.
    pub risk: u8,
    /// The session level the tool always needs.
    pub floor: u8,
    pub effect: &'a str,
    pub undo: Undo,
}

/// Who wants it.
#[derive(Clone, Debug, Default)]
pub struct Who {
    /// The owner's words, or the agent's task.
    pub request: Option<String>,
    /// How the owner's request came in; `None` for work nobody asked for just now.
    pub source: Option<Source>,
    /// "Research Agent › Browser Worker"
    pub agent: Option<String>,
    pub agent_ids: Option<AgentIds>,
    pub goal: Option<Goal>,
    /// The failure that is being repaired.
    pub repairs: Option<String>,
    /// The same in every line that is written about one request.
    pub trace: Option<String>,
    /// The phone it was asked from, which then gets the question.
    pub caller: Option<Caller>,
}

impl Who {
    /// Asked from the phone, or on behalf of somebody who did.
    fn is_elsewhere(&self) -> bool {
        self.caller.is_some() || self.source == Some(Source::Phone)
    }

    /// The owner asked for it, in this request.
    fn is_direct(&self) -> bool {
        self.source.is_some() && self.agent.is_none() && self.goal.is_none() && self.repairs.is_none()
    }
}

/// Why a call does not run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum No {
    /// Full control mode is needed first.
    Permission(String),
    /// Refused, whatever the owner says.
    Risk(String),
    /// It ran too often in the last minute.
    TooOften(String),
    /// The owner said no, or nothing.
    Owner(String),
}

impl No {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Permission(_) => "PERMISSION_DENIED",
            Self::Risk(_) => "RISK_REFUSED",
            Self::TooOften(_) => "RATE_LIMITED",
            Self::Owner(_) => "APPROVAL_DENIED",
        }
    }

    pub fn what(&self) -> &str {
        match self {
            Self::Permission(what) | Self::Risk(what) | Self::TooOften(what) | Self::Owner(what) => what,
        }
    }
}

pub struct Guard {
    pub folders: Folders,
    pub gate: Gate,
    pub session: Session,
    disk: Arc<dyn Disk>,
    audit: Arc<Audit>,
    settings: Settings,
    policy: Policy,
    rates: Rates,
}

impl Guard {
    /// `data`: JARVIS's data folder.
    pub fn new(folders: Folders, disk: Arc<dyn Disk>, front: Arc<dyn Front>, data: &Path, settings: &Settings) -> Self {
        let audit = Arc::new(Audit::new(data));
        Self {
            folders,
            gate: Gate::new(front, Arc::clone(&audit), settings),
            session: Session::new(data, settings, Arc::clone(&audit)),
            disk,
            audit,
            policy: Policy::of(settings),
            rates: Rates::new(settings),
            settings: settings.clone(),
        }
    }

    /// Whether the tool may be used at all at the level that is switched on. The
    /// owner's yes can stand for full control mode, and for nothing above it.
    ///
    /// # Errors
    /// Why not.
    pub fn level_fits(&self, tool: &str, floor: u8) -> Result<(), No> {
        if self.session.level() >= floor || (self.policy != Policy::Session && floor <= 2) {
            return Ok(());
        }
        let why = format!("Dispatch denied: requires permission level {floor}");
        self.audit.denied(tool, "HIGH_RISK", &why, tool);
        Err(No::Permission(format!(
            "Tool \"{tool}\" requires permission level {floor}. Enable a full-control session first, sir."
        )))
    }

    /// The rules about paths, for a tool that works with files.
    pub fn files(&self) -> Files<'_> {
        Files {
            folders: &self.folders,
            disk: &*self.disk,
        }
    }

    /// The rules about the owner's project folders.
    pub fn projects<T>(&self, use_them: impl FnOnce(&Projects<'_>) -> T) -> T {
        let files = self.files();
        let roots = roots(&files, &self.settings);
        use_them(&Projects {
            files: &files,
            roots: &roots,
        })
    }

    /// For the log: a tool was let at this, or was not.
    pub fn tells(&self, tool: &str, what: &str, risk: &str, refused: Option<&str>) {
        match refused {
            Some(why) => self.audit.denied(what, risk, why, tool),
            None => self.audit.allowed(what, risk, tool),
        }
    }

    /// The owner said just this in the request, after "remember", and wants to
    /// be asked only about what is dangerous.
    pub fn owner_said(&self, fact: &str, who: &Who) -> bool {
        let said = who
            .request
            .as_deref()
            .is_some_and(|request| said_to_remember(fact, request));
        said && who.is_direct() && self.policy == Policy::Trust
    }

    /// The call really runs now: it counts for the limit of a minute.
    pub fn runs(&self, call: &Running) {
        self.rates.note(call.tool(), call.level());
    }

    /// The risk of a call, and whether the owner's rule covers it.
    fn judge(&self, call: Call<'_>, who: &Who, seen: &dyn Seen) -> (Risk, bool) {
        let files = self.files();
        let roots = roots(&files, &self.settings);
        let projects = Projects {
            files: &files,
            roots: &roots,
        };
        let asker = Asker {
            request: who.request.as_deref(),
            agent: who.agent.as_deref(),
            direct: who.is_direct(),
        };
        let risk = assess(call.tool, call.args, call.risk, &asker, &files, &projects, seen);
        let trusted = self.policy == Policy::Trust && without_asking(call.tool, call.args, &asker, &risk, &files);
        (risk, trusted)
    }

    /// The risk of a call, for a tool that would take over from another one.
    pub fn risk(&self, call: Call<'_>, who: &Who, seen: &dyn Seen) -> u8 {
        self.judge(call, who, seen).0.level
    }

    /// Whether the call may run: at once, by the owner's rule, or after the
    /// owner's yes. Without a permit from here no tool runs.
    ///
    /// # Errors
    /// Why not.
    pub async fn permit(&self, call: Call<'_>, who: &Who, seen: &dyn Seen, stop: &Stop) -> Result<Permit, No> {
        self.level_fits(call.tool, call.floor)?;
        let session = if who.is_elsewhere() {
            // Full control mode is one yes for many calls. It is given at the PC and counts there.
            if call.tool == session::TOOL
                && !["status", "disable"].contains(&&*word(call.args, "action").to_lowercase())
            {
                let why = match self.policy {
                    Policy::Session => {
                        "Full control mode is switched on at the PC only, sir, and counts there. To let your phone \
                         ask for each change, set JARVIS_LEVEL2_POLICY=ask at the PC."
                    }
                    Policy::Ask | Policy::Trust => "Full control mode is switched on at the PC only, sir.",
                };
                self.audit.denied(call.tool, "HIGH_RISK", why, call.tool);
                return Err(No::Permission(why.into()));
            }
            self.session.without_mode()
        } else {
            self.session.level()
        };
        let below = session < call.floor;

        let (risk, trusted) = self.judge(call, who, seen);
        let decision = decide(&risk, session, self.policy, if below { call.floor } else { 0 }, trusted);
        let permit = |stands_for, by| {
            let mut permit = Permit::new(
                call.tool,
                call.args,
                risk.action.clone(),
                risk.target.clone(),
                risk.level,
                stands_for,
                by,
            );
            permit.caller.clone_from(&who.caller);
            permit
        };
        let denied = |why: &str| {
            tracing::warn!("{why}");
            self.audit
                .denied(call.tool, &format!("LEVEL_{}", risk.level), why, call.tool);
        };
        let name = call_name(call.tool, risk.action.as_deref());
        let too_often = || match self.rates.over(call.tool, risk.level) {
            Some(why) => {
                denied(&why);
                Err(No::TooOften(why))
            }
            None => Ok(()),
        };
        let stands_for = match decision {
            Decision::Refuse(why) => {
                denied(&why);
                return Err(No::Risk(why));
            }
            Decision::NeedsSession(why) => {
                denied(&why);
                return Err(No::Permission(why));
            }
            Decision::Run => return too_often().map(|()| permit(0, By::Level)),
            Decision::RunByRule { stands_for } => {
                too_often()?;
                if risk.level < 2 && stands_for == 0 {
                    return Ok(permit(0, By::Level));
                }
                tracing::info!("{name}: done without asking (JARVIS_LEVEL2_POLICY=trust).");
                return Ok(permit(stands_for, By::Rule));
            }
            Decision::Ask { stands_for } => {
                too_often()?;
                stands_for
            }
        };

        let args = Value::Object(call.args.clone()).to_string();
        let question = Question::new(About {
            tool: Some(call.tool),
            action: risk.action.as_deref(),
            title: None,
            target: risk.target.as_deref().unwrap_or(&args),
            args: Some(call.args),
            // A repair shows the failure it repairs as WHY.
            request: if who.repairs.is_some() {
                ""
            } else {
                who.request.as_deref().unwrap_or("")
            },
            reason: who.repairs.as_deref().unwrap_or(&risk.reasons[0]),
            risk: risk.level,
            risk_detail: if risk.reasons.len() > 1 {
                &risk.reasons[risk.reasons.len() - 1]
            } else {
                ""
            },
            effect: call.effect,
            undo: call.undo,
            source: who.source.unwrap_or_default(),
            agent: who.agent.as_deref(),
            agent_ids: who.agent_ids.clone(),
            goal: who.goal.clone(),
            caller: who.caller.clone(),
        });
        let decided = self.gate.ask(question, stop).await;
        if !decided.approved {
            return Err(No::Owner(format!("Action cancelled by user: {name} was not approved.")));
        }
        Ok(permit(
            stands_for,
            By::Answer {
                question: decided.question,
            },
        ))
    }

    /// A question asked inside a running call ("Kill process: notepad.exe"). The
    /// owner's yes to the call answers it once, when it is about the same thing;
    /// anything else is asked like every question.
    pub async fn ask_within(&self, call: &mut Running, mut question: Question, stop: &Stop) -> Decided {
        // Who asked for the call is asked about its parts, and nobody else.
        question.caller = call.caller().cloned();
        if !stop.is_stopped() && call.answers(&question) {
            tracing::info!(
                "\"{}\" is part of the approved {} call: not asked again.",
                question.action,
                call.tool()
            );
            let part_of = match call.by() {
                By::Answer { question } => Some(question.clone()),
                By::Level | By::Rule => None,
            };
            return self.gate.covered(&question, part_of.as_deref());
        }
        self.gate.ask(question, stop).await
    }
}
