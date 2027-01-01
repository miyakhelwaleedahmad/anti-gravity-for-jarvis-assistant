//! The contents of the window's screens (`system/interfaceViews.ts`). Every one
//! copies what a part already keeps: looking starts and changes nothing. What
//! is not known is null. Arguments of tools are left out: they can hold the
//! contents of files and pages. The door takes keys out of every answer.

use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;
use std::sync::PoisonError;

use jarvis_agents::roles::SPECIALISTS;
use jarvis_base::hits;
use jarvis_base::text::length;
use jarvis_core::plan::PlanState;
use jarvis_core::plan::run::Shared;
use jarvis_goals::life::Goal;
use jarvis_guard::gate::Decided;
use jarvis_health::picture::part_name;
use jarvis_mind::facts::{Picture, Standing};
use jarvis_models::status::{State as Model, title};
use jarvis_tools::registry::Tried;
use jarvis_voice::line::Role;
use serde_json::{Value, json};

use super::{House, Rest};

/// How busy the PC and JARVIS were.
#[derive(Clone, Copy, Debug)]
pub struct Load {
    pub at: i64,
    pub cpu: f64,
    pub memory_mb: f64,
    /// How much later than planned this was measured: how long others wait for JARVIS.
    pub late_ms: f64,
    pub free_mb: f64,
    pub total_mb: f64,
}

fn cut(text: &str, most: usize) -> String {
    if length(text) <= most {
        return text.to_owned();
    }
    format!("{}…", jarvis_base::text::first(text, most - 1))
}

fn some(text: Option<&str>, most: usize) -> Value {
    text.filter(|text| !text.is_empty())
        .map_or(Value::Null, |text| cut(text, most).into())
}

/// "2026-12-28T12:00:00.000Z" in milliseconds since 1970.
fn moment(text: &str) -> Option<i64> {
    text.parse::<jiff::Timestamp>()
        .ok()
        .map(jiff::Timestamp::as_millisecond)
}

/// What the self-aware layer concluded.
fn mind(picture: Option<&Picture>, at: Option<i64>) -> Value {
    let Some(picture) = picture else { return Value::Null };
    let count = |of: &[Standing]| picture.tools.iter().filter(|tool| of.contains(&tool.standing)).count();
    let failing: Vec<&str> = jarvis_health::picture::failing(picture).into_iter().take(20).collect();
    let parts: Vec<Value> = picture
        .parts
        .iter()
        .map(|part| json!({"name": part_name(part.id), "standing": part.standing}))
        .collect();
    json!({
        "at": at, "parts": parts, "total": picture.tools.len(),
        "worked": count(&[Standing::Works, Standing::WorkedBefore]),
        "neverTried": count(&[Standing::NeverTried]), "off": count(&[Standing::Off, Standing::Blocked]),
        "failing": failing,
    })
}

/// The last whole lines of a file, the newest first. It reads at most the last 128 KB.
fn last_lines(file: &Path, most: usize) -> Vec<Value> {
    const MOST: u64 = 128 * 1024;
    let read = || -> std::io::Result<(Vec<u8>, bool)> {
        let mut file = std::fs::File::open(file)?;
        let size = file.metadata()?.len();
        file.seek(SeekFrom::Start(size.saturating_sub(MOST)))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok((bytes, size > MOST))
    };
    let Ok((bytes, is_cut)) = read() else { return Vec::new() };
    let text = String::from_utf8_lossy(&bytes);
    let lines = text.lines().skip(usize::from(is_cut));
    let lines: Vec<&str> = lines.collect();
    lines
        .into_iter()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(Value::is_object)
        .take(most)
        .collect()
}

fn plan(plan: &Shared, begun: u64) -> Value {
    let plan = plan.lock().unwrap_or_else(PoisonError::into_inner);
    let is_over = !matches!(plan.state, PlanState::Building | PlanState::Running);
    let ended = plan.steps.iter().filter_map(|step| step.ended).max();
    let steps: Vec<Value> = plan
        .steps
        .iter()
        .take(100)
        .map(|step| {
            json!({
                "id": step.id, "tool": step.tool, "description": step.tool.replace('_', " "), "status": step.state,
                "retries": step.tries.saturating_sub(1), "maxRetries": step.may_retry, "startedAt": step.started,
                "endedAt": step.ended, "error": some(step.error.as_deref(), 300),
                "checked": step.check.as_ref().map(|check| if check.verified { "VERIFIED" } else { "NOT_VERIFIED" }),
            })
        })
        .collect();
    json!({
        "id": plan.id, "goal": cut(&plan.goal, 300), "status": plan.state, "startedAt": begun,
        "endedAt": ended.filter(|_| is_over), "steps": steps,
    })
}

fn decision(one: &Decided) -> Value {
    json!({
        "id": one.question, "at": one.at, "action": one.action, "target": cut(&one.target, 200), "risk": one.risk,
        "approved": one.approved, "by": one.by.word(),
    })
}

fn call(one: &Tried) -> Value {
    json!({
        "at": one.timestamp, "tool": one.tool, "ok": one.success, "ms": one.duration_ms,
        "error": some(one.error.as_deref(), 300),
    })
}

fn goal(goal: &Goal) -> Value {
    let tasks: Vec<Value> = goal
        .tasks
        .iter()
        .take(40)
        .map(|task| json!({"title": cut(&task.title, 200), "status": task.status, "by": task.specialist, "attempts": task.attempts}))
        .collect();
    let progress = goal
        .progress
        .as_ref()
        .map(|progress| json!({"percent": progress.percent, "note": cut(&progress.note, 200)}));
    json!({
        "id": goal.id, "kind": goal.kind, "title": cut(&goal.description, 300),
        "objective": some(goal.objective.as_deref(), 500), "status": goal.status, "progress": progress,
        "waitingFor": goal.waiting_for, "blocked": some(goal.blocked_reason.as_deref(), 300),
        "nextRunAt": goal.next_run_at, "dueAt": goal.policy.deadline, "updatedAt": goal.updated_at,
        "outcome": some(goal.outcome.as_deref().or(goal.last_error.as_deref()), 400), "tasks": tasks,
    })
}

fn model_word(state: Model) -> &'static str {
    match state {
        Model::Online => "online",
        Model::Degraded => "degraded",
        Model::Offline => "offline",
        Model::Unknown => "unknown",
    }
}

impl House {
    fn permission(rest: &Rest) -> Value {
        let session = &rest.guard.session;
        json!({"level": session.level(), "fullControlSecondsLeft": session.left()})
    }

    fn lines(&self) -> Vec<Value> {
        let all = self.ledger.all(Some(&self.connected()), (self.now)());
        let line = |one: &jarvis_health::ledger::Status| {
            json!({
                "name": one.pipeline.label(), "state": one.state, "detail": cut(&one.detail, 240),
                "failuresInRow": one.failures_in_row,
            })
        };
        all.iter().map(line).collect()
    }

    fn mind(&self) -> Value {
        let known = self.rest().and_then(|rest| rest.layer.picture());
        let (picture, at) = known.unzip();
        mind(picture.as_ref(), at)
    }

    fn told_alerts(&self, most: usize) -> Vec<Value> {
        let all = self.aloud.alerts(most).into_iter();
        all.map(|one| {
            json!({
                "id": one.id, "at": one.at, "severity": one.severity, "from": cut(&one.from, 60),
                "message": cut(&one.message, 400),
            })
        })
        .collect()
    }

    pub(super) fn model_view(&self) -> Value {
        let (status, health) = (&self.router.status, self.router.status.health());
        json!({
            "status": model_word(health.state), "detail": health.detail, "provider": title(status.provider()),
            "name": status.model(),
        })
    }

    /// The services, as they are known without asking anybody.
    fn services(&self) -> (Value, &'static str) {
        let health = self.router.status.health();
        let connected = self.connected();
        let voices = [Role::WakeWord, Role::Hearing, Role::Speaking];
        let mut all = vec![json!({
            "name": "llm", "status": model_word(health.state), "ms": null, "detail": some(Some(&health.detail), 240),
        })];
        all.extend(voices.map(|role| {
            let is = connected.iter().any(|name| name == role.name());
            json!({"name": role.name(), "status": if is { "online" } else { "offline" }, "ms": null, "detail": null})
        }));
        let is_well = matches!(health.state, Model::Online | Model::Unknown) && connected.len() == voices.len();
        (all.into(), if is_well { "online" } else { "degraded" })
    }

    fn loads(rest: &Rest) -> Vec<Load> {
        let loads = rest.loads.lock().unwrap_or_else(PoisonError::into_inner);
        loads.iter().copied().collect()
    }

    /// One screen. `None`: there is none of this name.
    pub(super) async fn view(&self, name: &str) -> Option<Result<Value, String>> {
        const ALL: [&str; 14] = [
            "overview",
            "conversation",
            "voice",
            "tasks",
            "agents",
            "tools",
            "browser",
            "pc",
            "memory",
            "goals",
            "health",
            "approvals",
            "notifications",
            "activity",
        ];
        if !ALL.contains(&name) && name != "models" {
            return None;
        }
        let Some(rest) = self.rest() else {
            return Some(Err("JARVIS is still starting".into()));
        };
        let calls = |most: usize, only: &dyn Fn(&str) -> bool| -> Vec<Value> {
            let all = rest.registry.books().latest(200);
            let mine = all.iter().rev().filter(|one| only(&one.tool));
            mine.take(most).map(call).collect()
        };
        let decisions = |most| -> Vec<Value> { rest.guard.gate.decisions(most).iter().rev().map(decision).collect() };
        Some(Ok(match name {
            "overview" => self.overview(rest).await,
            "conversation" => {
                let lines = rest.keeper.store.lines(80);
                let lines = lines.iter().filter(|line| line.role != "system").map(|line| {
                    json!({"id": line.id, "from": line.role, "at": line.timestamp, "text": cut(&line.content, 6_000)})
                });
                json!({"messages": lines.collect::<Vec<_>>()})
            }
            "voice" => self.voice(rest),
            "tasks" => {
                let plans: Vec<Value> = rest
                    .requests
                    .plans()
                    .iter()
                    .rev()
                    .map(|(one, at)| plan(one, *at))
                    .collect();
                json!({"tasks": plans, "calls": calls(30, &|_| true)})
            }
            "agents" => self.agents_view(rest),
            "tools" => self.tools_view(rest),
            "browser" => {
                let is_web = |tool: &str| hits!("browser|tab|web|page|youtube|obscura|chrome", "i", tool);
                let chrome = match rest.hands.browser.chrome.running().await {
                    Ok(running) => json!({"running": running.is_some(), "note": null}),
                    Err(_) => json!({"running": null, "note": "Chrome did not answer in time."}),
                };
                json!({
                    "chrome": chrome, "obscura": {"running": rest.hands.obscura.is_running().is_some()},
                    "calls": calls(25, &is_web),
                })
            }
            "pc" => self.pc_view(rest),
            "memory" => {
                let store = &rest.keeper.store;
                let facts: Vec<Value> = store
                    .facts(200)
                    .iter()
                    .map(|one| {
                        json!({
                            "id": one.id, "text": cut(&one.fact, 500), "source": cut(&one.source, 60),
                            "at": one.timestamp, "importance": one.importance, "confidence": one.confidence,
                        })
                    })
                    .collect();
                json!({
                    "facts": facts, "factCount": store.all().0.len(), "recentMessages": store.lines(usize::MAX).len(),
                })
            }
            "goals" => {
                let all = rest.book.all();
                let mut goals: Vec<&Goal> = all.managed().collect();
                goals.sort_by_key(|goal| std::cmp::Reverse(goal.updated_at));
                json!({"goals": goals.into_iter().take(60).map(goal).collect::<Vec<_>>()})
            }
            "health" => self.health_view(rest),
            "approvals" => json!({"decisions": decisions(40)}),
            "notifications" => self.first_words(rest),
            "activity" => {
                let mut all: Vec<Value> = calls(60, &|_| true)
                    .into_iter()
                    .map(|one| json!({"at": one["at"], "kind": "tool", "what": one["tool"], "ok": one["ok"], "detail": one["error"]}))
                    .collect();
                all.extend(decisions(20).into_iter().map(|one| {
                    let word = |name: &str| one[name].as_str().unwrap_or_default().to_owned();
                    json!({
                        "at": one["at"], "kind": "approval", "what": format!("{}: {}", word("action"), word("target")),
                        "ok": one["approved"], "detail": format!("answered by {}", word("by")),
                    })
                }));
                let agents = rest.crew.recent(40);
                all.extend(agents.iter().map(
                    |one| json!({"at": one.at, "kind": "agent", "what": one.kind, "ok": null, "detail": one.agent_id}),
                ));
                let moves = rest.requests.states.moves();
                all.extend(moves.iter().map(
                    |(state, at)| json!({"at": at, "kind": "state", "what": state.name(), "ok": null, "detail": null}),
                ));
                all.sort_by_key(|one| std::cmp::Reverse(one["at"].as_i64()));
                all.truncate(120);
                json!({"entries": all})
            }
            _ => self.models_view(rest),
        }))
    }

    async fn overview(&self, rest: &Rest) -> Value {
        use jarvis_goals::life::Status;
        let scene = rest.layer.scene();
        rest.world.look(&[jarvis_health::now::Part::You], false).await;
        let facts: Vec<Value> = rest
            .world
            .facts(scene.as_ref())
            .iter()
            .take(12)
            .map(|fact| {
                let mut one = json!(fact);
                one["value"] = cut(&fact.value, 400).into();
                one
            })
            .collect();
        let goals: Vec<Value> = self
            .open_goals()
            .iter()
            .take(5)
            .map(|goal| {
                let mut one = json!(goal);
                one["title"] = cut(&goal.title, 200).into();
                one["waitingFor"] = some(goal.waiting_for.as_deref(), 200);
                one
            })
            .collect();
        let (open, waiting) = {
            let all = rest.book.all();
            let open = all.managed().filter(|goal| !goal.status.is_over());
            open.fold((0, 0), |(open, waiting), goal| {
                (open + 1, waiting + usize::from(goal.status == Status::Waiting))
            })
        };
        let mind = self.mind();
        let load = Self::loads(rest).last().copied();
        let offset = {
            let now = jiff::Timestamp::from_millisecond((self.now)()).unwrap_or_default();
            self.zone.to_offset(now).seconds() / 60
        };
        let [(running, _, waits), _] = rest.crew.places();
        let (services, overall) = self.services();
        let disks: Vec<Value> = {
            let disks = rest.disks.lock().unwrap_or_else(PoisonError::into_inner);
            let disk = |one: &jarvis_pc::machine::Disk| {
                json!({
                    "name": one.mount.trim_end_matches('\\'), "freeGb": one.room.free_gb, "totalGb": one.room.total_gb,
                })
            };
            disks.iter().map(disk).collect()
        };
        json!({
            "meters": {
                "cpu": load.map(|load| load.cpu),
                "pc": load.map(|load| json!({"freeMb": load.free_mb, "totalMb": load.total_mb})),
                "disks": disks,
                "tools": (!mind.is_null()).then(|| json!({
                    "total": mind["total"], "worked": mind["worked"],
                    "failing": mind["failing"].as_array().map_or(0, Vec::len),
                })),
                "zoneMinutes": offset,
            },
            "now": {"facts": facts, "goals": goals},
            "uptimeSeconds": self.begun.elapsed().as_secs(),
            "permission": Self::permission(rest),
            "task": rest.requests.plans().last().map(|(one, at)| plan(one, *at)),
            "goals": {"open": open, "waiting": waiting},
            "agents": {"active": self.at_work().len(), "running": running, "waiting": waits},
            "system": {"status": overall, "at": load.map(|load| load.at), "services": services},
            "model": self.model_view(),
            "alerts": self.told_alerts(3),
        })
    }

    fn voice(&self, rest: &Rest) -> Value {
        let services = [
            ("Wake word", Role::WakeWord),
            ("Speech recognition", Role::Hearing),
            ("Speaking", Role::Speaking),
        ];
        let services = services.map(|(name, role)| json!({"name": name, "connected": self.line.is_here(role)}));
        let spoke = self.mouth.outcome();
        let planned = self
            .mouth
            .online()
            .map_or_else(|| "edge-tts".into(), |online| online.told());
        json!({
            "state": rest.requests.states.now().name(), "speaking": self.mouth.is_heard(), "services": services,
            "engines": {
                "hearing": rest.way.heard_by(), "speaking": spoke.as_ref().and_then(|spoke| spoke.engine.clone()),
                "hearingPlanned": "Whisper", "speakingPlanned": planned,
            },
            "lastSpeech": spoke.map(|spoke| json!({
                "outcome": spoke.outcome, "detail": cut(&spoke.detail, 200), "at": spoke.at,
            })),
            "followUpSeconds": rest.way.follow_up(), "pipelines": self.lines(),
        })
    }

    fn agents_view(&self, rest: &Rest) -> Value {
        let at_work = self.at_work();
        let [(running, limit, waiting), _] = rest.crew.places();
        let agents: Vec<Value> = at_work
            .iter()
            .take(60)
            .map(|one| {
                json!({
                    "id": one.agent_id, "name": one.name, "role": one.role, "status": one.status, "depth": one.depth,
                    "task": some(Some(&one.task), 300), "progress": some(one.progress.as_deref(), 300),
                })
            })
            .collect();
        let roster = SPECIALISTS
            .iter()
            .map(|role| json!({"role": role.role, "name": role.name, "about": cut(role.description, 200)}));
        let events = rest.crew.recent(40);
        let events = events
            .iter()
            .rev()
            .map(|one| json!({"id": one.id, "at": one.at, "type": one.kind, "agent": one.agent_id}));
        json!({
            "counts": {
                "active": at_work.len(), "running": running, "waiting": waiting,
                "starting": at_work.len().saturating_sub(running + waiting), "limit": limit,
            },
            "roster": roster.collect::<Vec<_>>(), "agents": agents, "events": events.collect::<Vec<_>>(),
        })
    }

    fn tools_view(&self, rest: &Rest) -> Value {
        let (picture, books) = (self.picture(), rest.registry.books());
        let mut names: Vec<&str> = rest.registry.names().collect();
        names.sort_unstable();
        let tools = names.into_iter().filter_map(|name| {
            let about = rest.registry.about(name)?;
            let past = books.past(name);
            let known = picture
                .as_ref()
                .and_then(|p| p.tools.iter().find(|tool| tool.name == name));
            Some(json!({
                "name": name, "about": cut(&about.description, 200), "risk": about.risks(), "calls": past.calls,
                "failures": past.calls - past.good, "averageMs": (past.calls > 0).then_some(past.usual_ms.round()),
                "failing": past.broken, "lastError": some(past.last_failure.as_deref(), 200),
                "everOk": known.map(|tool| tool.ok), "everFailed": known.map(|tool| tool.failed),
                "proof": known.map(|tool| tool.proof),
            }))
        });
        json!({"tools": tools.collect::<Vec<_>>()})
    }

    fn pc_view(&self, rest: &Rest) -> Value {
        let file = self.data.join("..").join("logs").join("jarvis-actions.jsonl");
        let lines = last_lines(&file, 60);
        let actions: Vec<Value> = lines
            .iter()
            .filter(|line| line["action"].is_string())
            .take(40)
            .map(|line| {
                let word = |name: &str, most| cut(line[name].as_str().unwrap_or_default(), most);
                json!({
                    "at": line["timestamp"].as_str().and_then(moment), "action": word("action", 80),
                    "target": word("target", 200), "request": word("userCommand", 200), "risk": word("riskLevel", 20),
                    "allowed": line["allowed"] == true, "result": word("result", 20),
                    "error": some(line["error"].as_str(), 200),
                })
            })
            .collect();
        json!({"permission": Self::permission(rest), "seen": rest.layer.scene(), "actions": actions})
    }

    fn health_view(&self, rest: &Rest) -> Value {
        let loads = Self::loads(rest);
        let last = loads.last();
        let (services, overall) = self.services();
        let issues: Vec<Value> = self
            .problems
            .active()
            .iter()
            .take(25)
            .map(|one| {
                json!({
                    "id": one.issue_id, "status": one.status, "severity": one.severity, "part": one.component,
                    "summary": cut(&one.summary, 300), "times": one.occurrence_count, "lastSeen": one.last_seen(),
                })
            })
            .collect();
        let improve: Vec<Value> = rest
            .improve
            .view()
            .iter()
            .take(12)
            .map(|one| {
                json!({
                    "id": one.id, "why": one.why, "part": one.part, "summary": cut(&one.summary, 300),
                    "times": one.times, "canTry": one.can_try, "repair": one.repair,
                })
            })
            .collect();
        let history: Vec<Value> = loads
            .iter()
            .map(|one| json!({"at": one.at, "cpu": one.cpu, "memoryMb": one.memory_mb, "delayMs": one.late_ms}))
            .collect();
        json!({
            "checkedAt": last.map(|load| load.at), "overall": overall, "services": services,
            "pipelines": self.lines(), "mind": self.mind(), "issues": issues, "improve": improve, "history": history,
            "pc": last.map(|load| json!({"freeMb": load.free_mb, "totalMb": load.total_mb})),
        })
    }

    fn first_words(&self, rest: &Rest) -> Value {
        let first = rest.first.view();
        let words: Vec<Value> = first
            .words
            .iter()
            .take(20)
            .map(|word| {
                json!({
                    "id": word.id, "kind": word.kind, "at": word.at, "spoken": word.how == "spoken",
                    "verdict": word.verdict, "text": some(word.text.as_deref(), 300),
                })
            })
            .collect();
        json!({
            "first": {
                "mode": first.mode, "since": first.since, "trialOver": first.trial_over, "today": first.today,
                "words": words,
            },
            "alerts": self.told_alerts(60),
        })
    }

    fn models_view(&self, rest: &Rest) -> Value {
        let status = &self.router.status;
        let mut now = self.model_view();
        now["fast"] = status.fast_model().into();
        now["keySet"] = status.has_key().into();
        let all = rest.hands.selection.status();
        let specialists = all["specialists"].as_array().into_iter().flatten().map(|one| {
            json!({
                "name": one["label"], "model": one["current"], "chosen": one["selected"]["name"],
                "unavailable": some(one["unavailable"].as_str(), 200),
            })
        });
        let calls = self.router.usage.latest(40);
        let calls = calls.iter().rev().map(|one| {
            json!({
                "at": moment(&one.at), "use": one.category, "provider": title(&one.provider),
                "model": one.served_model.as_ref().unwrap_or(&one.model), "ok": one.ok, "ms": one.latency_ms,
                "wordsIn": one.prompt_tokens, "wordsOut": one.completion_tokens, "costUsd": one.estimated_cost_usd,
                "error": some(one.error.as_deref(), 200),
            })
        });
        let fallback = status.last_backup().map(
            |(from, to, at, why)| json!({"at": at, "from": title(&from), "to": title(&to), "reason": cut(&why, 200)}),
        );
        json!({
            "status": now, "fallback": fallback, "specialists": specialists.collect::<Vec<_>>(),
            "calls": calls.collect::<Vec<_>>(),
        })
    }
}
