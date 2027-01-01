//! `propose_code_repair` (`core/tools/codeRepairTool.ts`). Its risk asks for a
//! typed yes; and whatever the owner allows the voice, this one takes none that
//! was spoken. It works in the background and tells the owner at the end.

use std::sync::{Arc, Mutex, PoisonError};

use jarvis_base::stop::Stop;
use jarvis_guard::Guard;
use jarvis_guard::gate::Decider;
use jarvis_health::improve::{Improvements, Outcome};
use jarvis_health::problems::{Problem, Problems};
use jarvis_models::talk::Later;
use jarvis_tools::{Tool, Work};
use serde_json::{Value, json};

use crate::compare::compare;
use crate::mend::{End, Mender, Report, why_not};

const NAME: &str = "propose_code_repair";

pub struct Propose {
    pub mender: Arc<Mender>,
    pub guard: Arc<Guard>,
    pub problems: Arc<Problems>,
    pub improve: Arc<Improvements>,
    /// Tells the owner, as soon as nobody speaks.
    pub tell: Box<dyn Fn(&str) + Send + Sync>,
    /// The end of JARVIS.
    pub ends: Stop,
    pub work: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

fn no(why: &str) -> String {
    json!({"started": false, "spoken": why}).to_string()
}

impl Propose {
    /// The last word on this tool was a yes, typed at the console or given on the owner's phone: never a spoken one.
    fn is_typed(&self) -> bool {
        let all = self.guard.gate.decisions(50);
        let last = all.iter().rev().find(|one| one.tool.as_deref() == Some(NAME));
        last.is_some_and(|one| one.approved && matches!(one.by, Decider::Console | Decider::Phone))
    }

    /// What fails most and was not helped yet, or the newest mistake in the code.
    fn worth_most(&self) -> Option<Problem> {
        let open = |repair: Option<Outcome>| matches!(repair, None | Some(Outcome::NoHelp));
        let all = self.improve.view();
        let first = all
            .into_iter()
            .find(|one| one.can_try && open(one.repair.as_ref().map(|repair| repair.result)));
        first.and_then(|one| self.problems.get(&one.id)).or_else(|| {
            self.problems
                .active()
                .into_iter()
                .find(|issue| why_not(Some(issue)).is_none())
        })
    }

    /// Begins with this problem, or the one that is worth most (`wanted` empty).
    /// What the owner is told at once.
    pub fn begin(self: &Arc<Self>, wanted: &str) -> String {
        if !self.is_typed() {
            return no(
                "A code repair needs your approval typed at the console, sir; a spoken approval is not accepted for it.",
            );
        }
        let mut work = self.work.lock().unwrap_or_else(PoisonError::into_inner);
        if work.as_ref().is_some_and(|work| !work.is_finished()) {
            return no("A code repair proposal is already running, sir.");
        }
        let issue = if wanted.is_empty() {
            self.worth_most()
        } else {
            self.problems.get(wanted)
        };
        let Some(issue) = issue.as_ref().filter(|issue| why_not(Some(issue)).is_none()) else {
            let why = if wanted.is_empty() && issue.is_none() {
                "no open issue is a code defect at a known line".into()
            } else {
                why_not(issue.as_ref()).unwrap_or_default()
            };
            return no(&format!("I cannot propose a code repair, sir: {why}."));
        };
        let (me, id) = (self.clone(), issue.issue_id.clone());
        *work = Some(tokio::spawn(async move {
            let report = me.mender.propose(&id, &me.ends).await;
            let told = me.told(&report).await;
            if !me.ends.is_stopped() {
                (me.tell)(&told);
            }
        }));
        let part = &issue.component;
        json!({
            "started": true,
            "issueId": issue.issue_id,
            "spoken": format!("Preparing a repair for {part} in a separate copy of the code, sir. Your running code is not changed; I will tell you when the branch is ready."),
        })
        .to_string()
    }

    async fn told(&self, report: &Report) -> String {
        let (End::Proposed, Some(branch), Some(commit), Some(base)) =
            (report.status, &report.branch, &report.commit, &report.base_commit)
        else {
            return format!("I could not propose a working repair, sir: {}", report.reason);
        };
        let mender = &self.mender;
        let compared = compare(&mender.jarvis, base, commit, &mender.shells, &self.ends).await;
        let compared = compared.told();
        let commit = jarvis_base::text::first(commit, 12);
        // The problem may be gone.
        let _ = self
            .problems
            .say(&report.issue_id, true, &format!("Repair {commit}: {compared}"));
        format!(
            "A repair is ready for your review, sir, on branch {branch}. It passed the checks and the review. {compared} I have not merged it."
        )
    }

    /// Until the work in the background is over.
    pub async fn finish(&self) {
        let work = self.work.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(work) = work {
            let _ = work.await;
        }
    }
}

impl Tool for Propose {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let wanted = work.args.get("issueId").and_then(Value::as_str).unwrap_or_default();
            Ok(self.begin(wanted.trim()))
        })
    }
}
