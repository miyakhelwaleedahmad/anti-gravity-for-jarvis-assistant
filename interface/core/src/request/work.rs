//! A plan at work: looked at before it starts, run, judged, repaired, and at
//! most a few times anew.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use jarvis_base::replaced;
use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use jarvis_models::talk::Later;
use tokio::time::Instant;

use super::around::End;
use super::planning::Planned;
use super::states::State;
use super::{Errand, NAMED, is_action, lock};
use crate::plan::check::{self, Outlook, Signal, Verdict};
use crate::plan::judge::{Judgement, Outcome as Judged, Remedy, judge, plain_reason};
use crate::plan::recover::{self, Diagnosis};
use crate::plan::run::{Done, Hands, Shared, look};
use crate::plan::{Plan, State as StepState, Step};
use crate::words::input::asks_back;

/// Judged and repaired so often.
const REPAIRS: usize = 3;
/// Known repairs in a row for one request.
const RECOVERIES: usize = 2;
/// A step that runs longer than this hangs.
const HANGS_MS: u64 = 30_000;
const NO_PLAN: &str = "Planning produced no tool execution graph";
const STOPPED: &str = "Planning interrupted by watchdog/abort";
const NO_END: &str = "agent loop ended without success";

/// Runs the steps of one plan.
struct Doing<'d> {
    errand: &'d Errand<'d>,
    plan: Shared,
    /// Ends this plan, and not the request.
    enough: Stop,
}

/// The registry's words for a refusal, which the answer explains.
fn is_explained(code: &str) -> bool {
    [
        "PERMISSION_DENIED",
        "APPROVAL_DENIED",
        "RISK_REFUSED",
        "RATE_LIMITED",
        "VERIFICATION_FAILED",
    ]
    .contains(&code)
}

impl Hands for Doing<'_> {
    fn run<'a>(&'a self, step: &'a Step, stop: &'a Stop) -> Later<'a, Result<Done, String>> {
        Box::pin(async move {
            let errand = self.errand;
            let tool = step.tool.as_str();
            let parts = errand.parts();
            let outcome = parts.tools.execute(tool, &step.args, &errand.who, stop).await;
            let (kind, how, weight) = if outcome.success {
                ("tool_used", "success", 4)
            } else {
                ("tool_failed", outcome.error.as_deref().unwrap_or("failed"), 7)
            };
            parts.memory.happened(kind, &format!("{tool}: {how}"), weight);
            if !outcome.success {
                let code = outcome.code();
                return Err(if is_explained(code) {
                    format!("{code}: {}", outcome.output)
                } else {
                    outcome.error.unwrap_or(outcome.output)
                });
            }
            let (signal, why) = check::during(&look(&self.plan), HANGS_MS, Some(&step.id));
            if signal == Signal::Abort {
                tracing::error!("the plan is stopped: {why}");
                self.enough.stop(why);
                errand.mention("I detected a critical failure mid-execution and stopped, sir.");
            }
            let check = outcome.check();
            Ok(Done {
                result: outcome.output,
                check,
            })
        })
    }
}

/// What a known repair came to.
enum Recovery {
    /// Nothing is known about this failure.
    None,
    Repaired,
    Stop {
        say: String,
        end: End,
    },
}

impl Errand<'_> {
    pub(super) async fn planned(&mut self) -> End {
        self.starts_planning();
        if self.is_over() {
            return End::Failed(STOPPED.into());
        }
        // The owner may ask for the same again.
        self.all.runner.forget(self.input);
        let mut plan = match self.plan(self.input).await {
            Planned::Plan(plan) => plan,
            Planned::Words(words) => {
                self.go(State::Idle);
                return if asks_back(&words) {
                    End::AskedBack
                } else if is_action(self.input) && self.creative.is_none() {
                    End::Failed(NO_PLAN.into())
                } else {
                    End::Done
                };
            }
            Planned::Nothing => {
                self.go(State::Idle);
                return End::Failed(NO_PLAN.into());
            }
            Planned::Stopped => return End::Failed(STOPPED.into()),
        };

        let tools = Arc::clone(&self.parts().tools);
        let before = check::before(&mut plan, &*tools);
        tracing::info!("the plan: {}", before.summary);
        if before.verdict == Verdict::Rejected {
            let why = before.issues.first().map_or("Unknown issue.", String::as_str);
            self.say(&format!("My plan was invalid before it started, sir. {why}"));
            return End::Failed(before.summary);
        }
        if check::outlook(&plan, &*tools) == Outlook::High {
            let doubt = check::likely_to_fail(&plan, &*tools);
            self.mention(&match &doubt {
                Some(doubt) => format!(
                    "Part of my plan is likely to fail, sir: the {} step{}. I'll plan it again.",
                    doubt.tool,
                    doubt.why().map(|why| format!(" ({why})")).unwrap_or_default()
                ),
                None => "I am not confident in this plan, sir. I'll plan it again.".into(),
            });
            if !self.all.runner.may_plan_anew(self.input) {
                return End::Failed("PlannerIntelligence: low confidence plan rejected".into());
            }
            let why = doubt.map_or_else(
                || "plan confidence below threshold".into(),
                |doubt| doubt.reasons.join("; "),
            );
            match self.anew(&why).await {
                Planned::Plan(better) => plan = better,
                Planned::Words(_) => return End::Done,
                Planned::Nothing | Planned::Stopped => return End::Failed(NO_END.into()),
            }
        }
        if let Some(doubt) = self.doubt(&plan) {
            self.mention(&doubt);
        }
        // Tools run now: this is work, whatever the words were.
        self.begin_goal();
        if let Some(goal) = &self.goal {
            self.parts().goals.planned(goal, &before.summary);
        }
        self.work(plan).await
    }

    /// A new plan after a failure: the model hears what went wrong.
    async fn anew(&mut self, why: &str) -> Planned {
        self.go(State::Planning);
        let input = format!(
            "{}\n\n[SYSTEM NOTE: Previous attempt failed. {why} Please use a different approach.]",
            self.input
        );
        self.plan(&input).await
    }

    /// What fails is said before the work, and not found out in the middle.
    fn doubt(&self, plan: &Plan) -> Option<String> {
        let tools = &self.parts().tools;
        let mut wanted: Vec<&str> = Vec::new();
        for step in plan.steps.iter().filter(|step| step.state == StepState::Pending) {
            if !wanted.contains(&step.tool.as_str()) {
                wanted.push(&step.tool);
            }
        }
        let failing = wanted.into_iter().map(|tool| (tool, tools.past(tool)));
        let failing: Vec<_> = failing.filter(|(_, past)| past.failed_in_a_row >= 3).collect();
        if failing.is_empty() {
            return None;
        }
        let mut names: Vec<&str> = failing.iter().map(|(tool, _)| *tool).collect();
        names.sort_unstable();
        let names = names.join(",");
        let mut named = lock(&self.all.named);
        if named
            .as_ref()
            .is_some_and(|(n, at)| *n == names && at.elapsed() < NAMED)
        {
            return None;
        }
        *named = Some((names, Instant::now()));
        let mut said: Vec<String> = failing
            .iter()
            .take(2)
            .map(|(tool, past)| {
                let record = if past.good == 0 {
                    "has never worked yet".into()
                } else {
                    format!("failed the last {} times", past.failed_in_a_row)
                };
                let why = match plain_reason(past.last_failure.as_deref().unwrap_or_default()) {
                    "" => String::new(),
                    why => format!(", because {why}"),
                };
                format!("{} {record}{why}", tool.replace('_', " "))
            })
            .collect();
        match failing.len() {
            0..=2 => {}
            3 => said.push("1 more step fails too".into()),
            n => said.push(format!("{} more steps fail too", n - 2)),
        }
        Some(format!("Before I start, sir: {}. I'll try anyway.", said.join("; ")))
    }

    /// Runs the plan to its end, with whatever repairs it needs.
    async fn work(&mut self, plan: Plan) -> End {
        let mut plan: Shared = Arc::new(Mutex::new(plan));
        let (mut repairs, mut recoveries) = (0, 0);
        loop {
            if self.is_over() {
                return End::Failed(NO_END.into());
            }
            self.all.planned(&plan);
            self.go(State::Executing);
            let doing = Doing {
                errand: self,
                plan: Arc::clone(&plan),
                enough: self.stop.child(),
            };
            self.all.runner.run(&plan, &doing, &doing.enough).await;
            if self.is_over() {
                return End::Failed(NO_END.into());
            }
            self.go(State::Observing);
            let ran = look(&plan).clone();
            tracing::info!("{}", ran.in_short());
            self.go(State::Reflecting);
            let judged = judge(&ran, Some(&*self.parts().thinks)).await;
            if judged.outcome == Judged::Success {
                self.succeed(&ran).await;
                return End::Done;
            }
            tracing::info!("{}", judged.summary);
            if self.is_over() {
                return End::Failed(NO_END.into());
            }
            match self.recover(&plan, &ran, recoveries).await {
                Recovery::Repaired => {
                    recoveries += 1;
                    continue;
                }
                Recovery::Stop { say, end } => {
                    self.say(&say);
                    return end;
                }
                Recovery::None => {}
            }
            if judged.repair_strategy == Remedy::Abort || repairs >= REPAIRS {
                if let Some(words) = judged.voice_message.as_ref().filter(|_| judged.should_speak) {
                    self.say(words);
                }
                if judged.summary.contains("APPROVAL_DENIED") {
                    return End::NotApproved(judged.summary);
                }
                self.parts().memory.happened("task_failed", &judged.summary, 8);
                return End::Failed(judged.summary);
            }
            self.go(State::Repairing);
            repairs += 1;
            self.parts().memory.happened(
                "repair",
                &format!("Repair cycle {repairs}: {:?}", judged.repair_strategy),
                7,
            );
            if judged.repair_strategy == Remedy::Replan {
                if !self.all.runner.may_plan_anew(self.input) {
                    self.say("I have attempted multiple strategies and was unable to complete the task, sir.");
                    return End::Failed("max replans exceeded".into());
                }
                let why = judged.repair_args.as_ref().and_then(|args| args["context"].as_str());
                match self.anew(why.unwrap_or_default()).await {
                    Planned::Plan(better) => plan = Arc::new(Mutex::new(better)),
                    // It was said already how this ends.
                    _ => return End::Failed(NO_END.into()),
                }
            } else {
                self.try_again(&plan, &judged).await;
            }
        }
    }

    /// The same steps once more: later, or with another tool.
    async fn try_again(&self, plan: &Shared, judged: &Judgement) {
        if judged.repair_strategy == Remedy::RetryWithDelay {
            let ms = judged.repair_args.as_ref().and_then(|args| args["delayMs"].as_u64());
            let wait = Duration::from_millis(ms.unwrap_or(1_000));
            let _ = self.stop.unless(tokio::time::sleep(wait)).await;
        }
        let mut plan = look(plan);
        if judged.repair_strategy == Remedy::FallbackTool {
            let tools = &*self.parts().tools;
            for step in &mut plan.steps {
                if !judged.failed_nodes.contains(&step.id) {
                    continue;
                }
                let ways = check::other_ways(step, tools);
                let other = ways.into_iter().find(|way| way.kind == "use_fallback");
                let Some(tool) = other.and_then(|way| way.replacement_tool) else {
                    continue;
                };
                if tool != step.tool && tools.can(&tool) {
                    tracing::info!("{} instead of {}", tool, step.tool);
                    step.tool = tool;
                    step.error = None;
                    step.trouble = None;
                }
            }
        }
        plan.reset(&judged.failed_nodes);
    }

    /// A failure JARVIS knows gets its repair. Each step of it goes the way of
    /// every call, with the failure as the reason; then the plan goes on.
    async fn recover(&self, plan: &Shared, ran: &Plan, rounds: usize) -> Recovery {
        let parts = self.parts();
        for step in ran.steps.iter().filter(|step| step.state == StepState::Failed) {
            if !recover::never_ran(step.error.as_deref().unwrap_or_default()) {
                parts.world.look_again(recover::looks_again_at(&step.tool)).await;
            }
            let (failure, repairs) = match recover::diagnose(step, &|port| parts.world.server(port)) {
                Diagnosis::None => continue,
                Diagnosis::Ask { failure, message } => {
                    return Recovery::Stop {
                        say: message,
                        end: End::Failed(failure),
                    };
                }
                Diagnosis::Repair { failure, steps } => (failure, steps),
            };
            if rounds >= RECOVERIES {
                return Recovery::Stop {
                    say: format!("I repaired it {rounds} times, sir, but the step still fails: {failure}."),
                    end: End::Failed(format!("still failing after {rounds} repairs: {failure}")),
                };
            }
            let why = format!("To finish your request, JARVIS needs to repair this: {failure}.");
            self.go(State::Repairing);
            for repair in &repairs {
                parts.memory.happened("repair", &format!("Repair: {}", repair.says), 7);
                let args = repair.args.as_object().cloned().unwrap_or_default();
                let outcome = self.repair(&why, repair.tool, &args).await;
                if outcome.success {
                    continue;
                }
                let refused = matches!(outcome.code(), "RISK_REFUSED" | "PERMISSION_DENIED");
                let reason = if outcome.code() == "APPROVAL_DENIED" {
                    "it was not approved".to_owned()
                } else if refused {
                    let why = replaced!(&outcome.output, "^Refused by safety policy: ", "", "");
                    format!("the safety policy refused it ({})", first(&why, 160))
                } else {
                    let why = outcome.evidence().unwrap_or(&outcome.output);
                    format!("that failed as well ({})", first(why, 160))
                };
                let why = format!("{failure}; repair not done: {reason}");
                return Recovery::Stop {
                    say: format!(
                        "I could not finish, sir: {failure}. I wanted to {}, but {reason}.",
                        repair.says
                    ),
                    end: if refused { End::Blocked(why) } else { End::Failed(why) },
                };
            }
            let did: Vec<&str> = repairs.iter().map(|repair| repair.did.as_str()).collect();
            self.mention(&format!("I {} first, because {failure}, sir.", did.join(" and ")));
            look(plan).reset(std::slice::from_ref(&step.id));
            return Recovery::Repaired;
        }
        Recovery::None
    }
}
