//! What each screen shows. Only data JARVIS sent; empty areas say why.

use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, Ui};

use crate::live::Approval;
use crate::parts::{self, Item, Tone, card, dim, fact, millis, nothing, plain, status};
use crate::theme;
use crate::views::{
    Activity, Agents, Approvals, Browser, Call, Conversation, Goals, Health, Improvement, Memory, Mind, Models, Notice,
    Notifications, Now, OpenGoal, Overview, Page, Pc, Permission, Pipeline, SpeakFirst, Task, Tasks, Tools, Voice,
};

/// Something the owner clicked. JARVIS decides about it with its own checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    PauseGoal(String),
    ResumeGoal(String),
    CancelGoal(String),
    StopAgents,
    EndFullControl,
    /// "off", "show" or "speak".
    SpeakFirst(&'static str),
    /// A message JARVIS had without being asked: "useful" or "unwanted".
    Verdict(&'static str, String),
    /// About a problem JARVIS proposes to repair: "write", "not_now" or "done".
    Improve(&'static str, String),
}

impl Act {
    /// The request to the Control Center (`CONTROL_CENTER_ACTIONS`).
    pub fn body(&self) -> serde_json::Value {
        use serde_json::json;
        match self {
            Self::PauseGoal(id) => json!({ "action": "pause_goal", "goal": id }),
            Self::ResumeGoal(id) => json!({ "action": "resume_goal", "goal": id }),
            Self::CancelGoal(id) => json!({ "action": "cancel_goal", "goal": id }),
            Self::StopAgents => json!({ "action": "stop_agents" }),
            Self::EndFullControl => json!({ "action": "disable_full_control" }),
            Self::SpeakFirst(to) => json!({ "action": "speak_first", "to": to }),
            Self::Verdict(to, id) => json!({ "action": "speak_first", "to": to, "id": id }),
            Self::Improve(to, id) => json!({ "action": "improve", "to": to, "id": id }),
        }
    }
}

/// A button that needs a second click, for what cannot be taken back.
pub fn sure(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, words: &str, question: &str) -> bool {
    let id = ui.make_persistent_id(("sure", id));
    let asked: bool = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    if !asked {
        if ui.button(words).clicked() {
            ui.data_mut(|d| d.insert_temp(id, true));
        }
        return false;
    }
    ui.label(RichText::new(question).color(theme::AMBER));
    let yes = ui.button("Yes").clicked();
    if yes || ui.button("No").clicked() {
        ui.data_mut(|d| d.insert_temp(id, false));
    }
    yes
}

/// Draws a page and returns what was clicked. `filter` is the search text of long lists; `approval` waits for an answer now.
pub fn show(ui: &mut Ui, page: &Page, filter: &mut String, approval: Option<&Approval>) -> Option<Act> {
    let mut act = None;
    match page {
        Page::Overview(p) => overview(ui, p),
        Page::Conversation(p) => conversation(ui, p),
        Page::Voice(p) => voice(ui, p),
        Page::Tasks(p) => tasks(ui, p),
        Page::Agents(p) => agents(ui, p, &mut act),
        Page::Tools(p) => tools(ui, p, filter),
        Page::Browser(p) => browser(ui, p),
        Page::Pc(p) => pc(ui, p, &mut act),
        Page::Memory(p) => memory(ui, p, filter),
        Page::Goals(p) => goals(ui, p, &mut act),
        Page::Health(p) => health(ui, p, &mut act),
        Page::Approvals(p) => approvals(ui, p, approval),
        Page::Activity(p) => activity(ui, p),
        Page::Notifications(p) => notifications(ui, p, &mut act),
        Page::Models(p) => models(ui, p),
        Page::Unreadable(why) => card(ui, "Unavailable", |ui| {
            ui.label("JARVIS cannot show this right now.");
            dim(ui, format!("Reason: {why}"));
        }),
    }
    act
}

/// Two columns side by side, or one when the window is narrow.
fn columns(ui: &Ui) -> usize {
    if ui.available_width() < 660.0 { 1 } else { 2 }
}

fn unknown(text: &str) -> String {
    if text.trim().is_empty() {
        "Unknown".into()
    } else {
        text.into()
    }
}

fn permission_card(ui: &mut Ui, p: &Permission) {
    card(ui, "Permission", |ui| {
        let tone = if p.level >= 2 { Tone::Warn } else { Tone::Good };
        status(ui, tone, &format!("Level {}: {}", p.level, parts::permission(p.level)));
        if let Some(s) = p.full_control_seconds_left {
            dim(ui, format!("Full control ends in {}.", parts::lasts(s)));
        }
    });
}

fn overview(ui: &mut Ui, p: &Overview) {
    let n = columns(ui);
    ui.columns(n, |c| {
        if let Some(now) = &p.now {
            card(&mut c[0], "Now", |ui| facts_of_now(ui, now));
        }
        card(&mut c[0], "System", |ui| {
            match &p.system {
                // JARVIS runs, or this window would not be connected: "offline" means a main part is missing.
                Some(s) if s.status == "offline" => {
                    status(ui, Tone::Bad, "A main part does not work, see System health")
                }
                Some(s) => status(ui, Tone::of(&s.status), &plain(&s.status)),
                None => status(ui, Tone::Off, "Unknown: JARVIS has not checked yet"),
            }
            fact(ui, "Running for", parts::lasts(p.uptime_seconds));
        });
        card(&mut c[0], "AI model", |ui| {
            status(ui, Tone::of(&p.model.status), &plain(&p.model.status));
            fact(ui, "Model", unknown(&p.model.name));
            fact(ui, "Provider", unknown(&p.model.provider));
            dim(ui, &p.model.detail);
        });
        permission_card(&mut c[0], &p.permission);
        card(&mut c[n - 1], "Latest task", |ui| match &p.task {
            Some(t) => task_lines(ui, t, 4),
            None => nothing(ui, "No task since this window first connected."),
        });
        card(&mut c[n - 1], "Agents and goals", |ui| {
            fact(
                ui,
                "Agents working",
                format!("{} running, {} waiting", p.agents.running, p.agents.waiting),
            );
            match &p.goals {
                Some(g) => fact(ui, "Open goals", format!("{}, {} of them waiting", g.open, g.waiting)),
                None => fact(ui, "Open goals", "Unknown: still loading"),
            }
        });
        card(&mut c[n - 1], "Latest notifications", |ui| {
            notices(ui, &p.alerts, "None since JARVIS started.")
        });
    });
}

fn facts_of_now(ui: &mut Ui, p: &Now) {
    if p.facts.is_empty() {
        nothing(ui, "JARVIS has not looked at anything yet.");
    }
    let now = parts::now();
    for f in &p.facts {
        let long = f
            .since
            .map(|at| now.saturating_sub(at) / 1000)
            .filter(|s| *s >= 60)
            .map(|s| format!(", for {}", parts::lasts(s)));
        fact(ui, &f.what, format!("{}{}", f.value, long.unwrap_or_default()));
        let how = if f.guessed { "A guess" } else { "Seen" };
        let old = if f.old {
            ". Old: JARVIS looks again before it uses this"
        } else {
            ""
        };
        dim(ui, format!("{how} by {}, {}{old}", f.source, parts::ago(f.at, now)));
        ui.add_space(2.0);
    }
    if !p.goals.is_empty() {
        ui.separator();
        ui.label("Your open goals");
    }
    for g in &p.goals {
        open_goal(ui, g);
    }
}

fn when_due(ui: &mut Ui, due: Option<u64>) {
    if let Some(at) = due {
        let left = at.saturating_sub(parts::now()) / 1000;
        let words = if left == 0 {
            "Its time is over".into()
        } else {
            format!("In {}", parts::lasts(left))
        };
        fact(ui, "Must be done", words);
    }
}

fn open_goal(ui: &mut Ui, g: &OpenGoal) {
    ui.add_space(4.0);
    ui.label(&g.title);
    status(ui, Tone::of(&g.status), &plain(&g.status));
    when_due(ui, g.due);
    if let Some(at) = g.next_run {
        fact(ui, "Next run", next_run(at));
    }
    if let Some(what) = &g.waiting_for {
        fact(ui, "Waiting for", what);
    }
}

fn next_run(at: u64) -> String {
    match at.saturating_sub(parts::now()) / 1000 {
        0 => "Due now".into(),
        left => format!("In {}", parts::lasts(left)),
    }
}

fn task_lines(ui: &mut Ui, t: &Task, most: usize) {
    ui.label(&t.goal);
    let ended = t
        .steps
        .iter()
        .filter(|s| matches!(s.status.as_str(), "done" | "failed" | "skipped"))
        .count();
    let words = format!("{}, {ended} of {} steps ended", plain(&t.status), t.steps.len());
    ui.horizontal_wrapped(|ui| {
        status(ui, Tone::of(&t.status), &words);
        dim(ui, parts::ago(t.ended_at.unwrap_or(t.started_at), parts::now()));
    });
    ui.add_space(4.0);
    for s in t.steps.iter().take(most) {
        let mut details = Vec::new();
        // JARVIS also counts the last failed try, after which it gives up.
        let again = s.retries.min(s.max_retries);
        if again > 0 {
            details.push(format!("Tried again {again} of {} times", s.max_retries));
        }
        match s.checked.as_deref() {
            Some("verified") => details.push("Checked: it really happened".into()),
            Some("failed") => details.push("Checked: it did not happen".into()),
            _ => {}
        }
        details.extend(s.error.clone());
        let title = if s.description.is_empty() {
            &s.tool
        } else {
            &s.description
        };
        let time = match (s.started_at, s.ended_at) {
            (Some(a), Some(b)) => format!(", {}", millis(b.saturating_sub(a) as f64)),
            _ => String::new(),
        };
        let word = format!("{} ({}{time})", plain(&s.status), s.tool);
        Item {
            tone: Tone::of(&s.status),
            title,
            word,
            when: None,
            details,
        }
        .show(ui);
    }
    if t.steps.len() > most {
        dim(ui, format!("and {} more steps, see Tasks", t.steps.len() - most));
    }
}

fn conversation(ui: &mut Ui, p: &Conversation) {
    if p.messages.is_empty() {
        nothing(ui, "Nothing said yet. Say \"Jarvis\" or type below.");
    }
    for m in &p.messages {
        let mine = m.from == "user";
        let layout = Layout::top_down(if mine { Align::Max } else { Align::Min });
        ui.with_layout(layout, |ui| {
            let fill = if mine {
                Color32::from_rgb(12, 46, 64)
            } else {
                theme::PANEL
            };
            egui::Frame::new()
                .fill(fill)
                .corner_radius(CornerRadius::same(10))
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_max_width((ui.available_width() * 0.82).max(200.0));
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        let who = if mine { "You" } else { "JARVIS" };
                        let when = parts::ago(m.at, parts::now());
                        ui.label(RichText::new(format!("{who}, {when}")).small().color(theme::TEXT_DIM));
                        ui.label(&m.text);
                    });
                });
        });
        ui.add_space(4.0);
    }
}

fn pipelines(ui: &mut Ui, list: &[Pipeline]) {
    for p in list {
        let again = (p.failures_in_row > 1).then(|| format!("Failed {} times in a row", p.failures_in_row));
        let details = std::iter::once(p.detail.clone())
            .filter(|d| !d.is_empty())
            .chain(again)
            .collect();
        Item {
            tone: Tone::of(&p.state),
            title: &plain(&p.name),
            word: plain(&p.state),
            when: None,
            details,
        }
        .show(ui);
    }
}

fn voice(ui: &mut Ui, p: &Voice) {
    let n = columns(ui);
    ui.columns(n, |c| {
        card(&mut c[0], "Voice services", |ui| {
            for s in &p.services {
                let (tone, word) = if s.connected {
                    (Tone::Good, "Connected")
                } else {
                    (Tone::Bad, "Not connected")
                };
                Item {
                    tone,
                    title: &s.name,
                    word: word.into(),
                    when: None,
                    details: vec![],
                }
                .show(ui);
            }
        });
        card(&mut c[0], "Engines", |ui| {
            let last = |used: &Option<String>, planned: &str| match used {
                Some(e) => format!("{e} (last used)"),
                None => format!("Not used yet, planned: {}", unknown(planned)),
            };
            fact(ui, "Hearing", last(&p.engines.hearing, &p.engines.hearing_planned));
            fact(ui, "Speaking", last(&p.engines.speaking, &p.engines.speaking_planned));
            fact(ui, "Microphone level", "Unavailable: JARVIS does not report it");
            fact(
                ui,
                "Follow-up time",
                format!("{} s without saying \"Jarvis\"", p.follow_up_seconds),
            );
        });
        card(&mut c[n - 1], "Last known results", |ui| pipelines(ui, &p.pipelines));
        card(&mut c[n - 1], "Last spoken reply", |ui| match &p.last_speech {
            Some(s) => {
                fact(ui, "Result", plain(&s.outcome));
                fact(ui, "When", parts::ago(s.at, parts::now()));
                if !s.detail.is_empty() {
                    dim(ui, &s.detail);
                }
            }
            None => nothing(ui, "Nothing spoken yet."),
        });
    });
}

fn calls(ui: &mut Ui, list: &[Call], none: &str) {
    if list.is_empty() {
        nothing(ui, none);
    }
    for c in list {
        let (tone, word) = if c.ok {
            (Tone::Good, "Worked")
        } else {
            (Tone::Bad, "Failed")
        };
        let word = format!("{word}, {}", millis(c.ms));
        Item {
            tone,
            title: &c.tool,
            word,
            when: Some(c.at),
            details: c.error.iter().cloned().collect(),
        }
        .show(ui);
    }
}

fn tasks(ui: &mut Ui, p: &Tasks) {
    let n = columns(ui);
    ui.columns(n, |c| {
        if p.tasks.is_empty() {
            card(&mut c[0], "Tasks", |ui| {
                nothing(ui, "No task since this window first connected.")
            });
        }
        for (i, t) in p.tasks.iter().enumerate() {
            card(&mut c[0], if i == 0 { "Newest task" } else { "Earlier" }, |ui| {
                task_lines(ui, t, 40)
            });
        }
        card(&mut c[n - 1], "Tool calls", |ui| {
            calls(ui, &p.calls, "No tool was used yet.")
        });
    });
}

fn agents(ui: &mut Ui, p: &Agents, act: &mut Option<Act>) {
    let n = columns(ui);
    ui.columns(n, |c| {
        card(&mut c[0], "Working now", |ui| {
            fact(
                ui,
                "Agents",
                format!(
                    "{} running, {} waiting, {} starting",
                    p.counts.running, p.counts.waiting, p.counts.starting
                ),
            );
            fact(ui, "Most at once", p.counts.limit.to_string());
            if p.agents.is_empty() {
                nothing(ui, "No agent is working.");
            } else if ui.button("Stop all agents").clicked() {
                *act = Some(Act::StopAgents);
            }
            for a in &p.agents {
                let mut details: Vec<String> = a.task.iter().cloned().collect();
                details.extend(a.progress.iter().map(|x| format!("Now: {x}")));
                Item {
                    tone: Tone::of(&a.status),
                    title: &a.name,
                    word: plain(&a.status),
                    when: None,
                    details,
                }
                .show(ui);
            }
        });
        card(&mut c[0], "Latest events", |ui| {
            if p.events.is_empty() {
                nothing(ui, "None since JARVIS started.");
            }
            for e in p.events.iter().take(15) {
                let word = e.agent.clone().unwrap_or_else(|| "JARVIS".into());
                Item {
                    tone: Tone::Off,
                    title: &plain(&e.kind),
                    word,
                    when: Some(e.at),
                    details: vec![],
                }
                .show(ui);
            }
        });
        card(&mut c[n - 1], "Permanent specialists", |ui| {
            for s in &p.roster {
                let busy = p.agents.iter().any(|a| a.role == s.role);
                let (tone, word) = if busy {
                    (Tone::Busy, "Working")
                } else {
                    (Tone::Off, "Not working now")
                };
                Item {
                    tone,
                    title: &s.name,
                    word: word.into(),
                    when: None,
                    details: vec![s.about.clone()],
                }
                .show(ui);
            }
        });
    });
}

fn search(ui: &mut Ui, filter: &mut String) {
    let field = egui::TextEdit::singleline(filter)
        .hint_text("Search")
        .desired_width(280.0);
    ui.add(field);
    ui.add_space(4.0);
}

fn tools(ui: &mut Ui, p: &Tools, filter: &mut String) {
    let failing = p.tools.iter().filter(|t| t.failing).count();
    ui.horizontal_wrapped(|ui| {
        ui.label(format!("{} tools", p.tools.len()));
        if failing > 0 {
            status(ui, Tone::Bad, &format!("{failing} failing again and again"));
        }
    });
    search(ui, filter);
    let wanted = filter.to_lowercase();
    let list = p
        .tools
        .iter()
        .filter(|t| t.name.to_lowercase().contains(&wanted) || t.about.to_lowercase().contains(&wanted));
    let mut any = false;
    for t in list {
        any = true;
        let (tone, word) = match (t.failing, t.calls) {
            (true, n) => (Tone::Bad, format!("Failing: used {n} times, {} failed", t.failures)),
            (_, 0) => (Tone::Off, "Not used yet".to_owned()),
            (_, n) => (Tone::Good, format!("Used {n} times, {} failed", t.failures)),
        };
        let mut word = word;
        if let Some(ms) = t.average_ms {
            word += &format!(", {} on average", millis(ms));
        }
        word += &format!(". {}", t.risk.map_or("Risk unknown", parts::risk));
        let mut details = vec![t.about.clone()];
        if let (Some(ok), Some(failed), Some(proof)) = (t.ever_ok, t.ever_failed, &t.proof) {
            let says = match proof.as_str() {
                "enough" => "enough proof that it works",
                "little" => "little proof",
                _ if ok + failed == 0 => "no proof: never tried",
                _ => "it has never worked",
            };
            details.push(format!("In all: worked {ok}, failed {failed}, {says}"));
        }
        details.extend(t.last_error.iter().map(|e| format!("Last error: {e}")));
        Item {
            tone,
            title: &t.name,
            word,
            when: None,
            details,
        }
        .show(ui);
    }
    if !any {
        nothing(ui, "No tool matches.");
    }
}

fn browser(ui: &mut Ui, p: &Browser) {
    let n = columns(ui);
    ui.columns(n, |c| {
        card(&mut c[0], "Browsers", |ui| {
            let (tone, word) = match p.chrome.running {
                Some(true) => (Tone::Good, "Running"),
                Some(false) => (Tone::Off, "Not running. JARVIS opens it when needed"),
                None => (Tone::Warn, "Unknown"),
            };
            let details = p.chrome.note.iter().cloned().collect();
            Item {
                tone,
                title: "JARVIS's Chrome",
                word: word.into(),
                when: None,
                details,
            }
            .show(ui);
            let (tone, word) = if p.obscura.running {
                (Tone::Good, "Running")
            } else {
                (Tone::Off, "Not running")
            };
            Item {
                tone,
                title: "Obscura",
                word: word.into(),
                when: None,
                details: vec![],
            }
            .show(ui);
            dim(ui, "Open tabs: not shown here yet. Ask JARVIS \"which tabs are open\".");
        });
        card(&mut c[n - 1], "Browser work", |ui| {
            calls(ui, &p.calls, "No browser tool was used yet.")
        });
    });
}

fn pc(ui: &mut Ui, p: &Pc, act: &mut Option<Act>) {
    permission_card(ui, &p.permission);
    if p.permission.level >= 2 && ui.button("End full control now").clicked() {
        *act = Some(Act::EndFullControl);
    }
    card(ui, "What JARVIS sees here", |ui| match &p.seen {
        None => nothing(
            ui,
            "Nothing: the self-aware layer is not running, or its eyes are closed.",
        ),
        Some(s) => {
            let front = match &s.app {
                Some(name) => name.clone(),
                None if s.private => "A private program (its name is not told)".into(),
                None => "Nothing".into(),
            };
            fact(ui, "Program in front", front);
            let owner = match s.owner.as_str() {
                "here" => "At the PC",
                "away" => "Away",
                "locked" => "The PC is locked",
                _ => "Unknown",
            };
            fact(ui, "You", owner);
            fact(
                ui,
                "Full screen",
                if s.full_screen {
                    "Yes: JARVIS does not speak up by itself"
                } else {
                    "No"
                },
            );
            dim(
                ui,
                "Only this. No window titles, no pictures, no keys. JARVIS_EYES=off in .env closes the eyes.",
            );
        }
    });
    card(ui, "Actions on this PC", |ui| {
        if p.actions.is_empty() {
            nothing(ui, "No action is recorded.");
        }
        for a in &p.actions {
            let (tone, word) = match (a.allowed, a.result.as_str()) {
                (false, _) | (_, "blocked") => (Tone::Warn, "Refused"),
                (_, "success") => (Tone::Good, "Done"),
                (_, "failure") => (Tone::Bad, "Failed"),
                _ => (Tone::Off, "Result unknown"),
            };
            let mut details = vec![format!("You asked: {}", a.request)];
            details.extend(a.error.clone());
            let title = format!("{} {}", plain(&a.action), a.target);
            Item {
                tone,
                title: &title,
                word: word.into(),
                when: a.at,
                details,
            }
            .show(ui);
        }
    });
}

fn memory(ui: &mut Ui, p: &Memory, filter: &mut String) {
    ui.label(format!(
        "{} saved facts, {} recent messages",
        p.fact_count, p.recent_messages
    ));
    dim(
        ui,
        "To change or forget one, tell JARVIS: \"forget that I live in ...\"",
    );
    search(ui, filter);
    let wanted = filter.to_lowercase();
    let mut any = false;
    for f in p.facts.iter().filter(|f| f.text.to_lowercase().contains(&wanted)) {
        any = true;
        let word = format!("Importance {:.0} of 10, from {}", f.importance, unknown(&f.source));
        Item {
            tone: Tone::Off,
            title: &f.text,
            word,
            when: Some(f.at),
            details: vec![],
        }
        .show(ui);
    }
    if !any {
        nothing(
            ui,
            if p.facts.is_empty() {
                "JARVIS has saved no facts yet."
            } else {
                "No fact matches."
            },
        );
    }
}

fn goals(ui: &mut Ui, p: &Goals, act: &mut Option<Act>) {
    if p.goals.is_empty() {
        card(ui, "Goals", |ui| {
            nothing(ui, "No background goals. Ask JARVIS to work on something for you.")
        });
    }
    for g in &p.goals {
        card(ui, &g.title, |ui| {
            ui.horizontal_wrapped(|ui| {
                status(ui, Tone::of(&g.status), &plain(&g.status));
                dim(
                    ui,
                    format!("{}, changed {}", plain(&g.kind), parts::ago(g.updated_at, parts::now())),
                );
            });
            if let Some(x) = &g.progress {
                let bar = egui::ProgressBar::new(x.percent / 100.0)
                    .text(format!("{:.0}%", x.percent))
                    .fill(theme::CONTROL_HOVER);
                ui.add(bar.desired_width(320.0));
                dim(ui, &x.note);
            }
            for (name, text) in [
                ("Waiting for", &g.waiting_for),
                ("Blocked", &g.blocked),
                ("Outcome", &g.outcome),
            ] {
                if let Some(t) = text {
                    fact(ui, name, t);
                }
            }
            if let Some(at) = g.next_run_at {
                fact(ui, "Next run", next_run(at));
            }
            when_due(ui, g.due_at);
            let over = matches!(g.status.as_str(), "completed" | "failed" | "cancelled" | "expired");
            if !over {
                ui.horizontal_wrapped(|ui| {
                    if g.status == "paused" {
                        if ui.button("Resume").clicked() {
                            *act = Some(Act::ResumeGoal(g.id.clone()));
                        }
                    } else if ui.button("Pause").clicked() {
                        *act = Some(Act::PauseGoal(g.id.clone()));
                    }
                    if sure(ui, &g.id, "Cancel this goal", "Cancel it for good?") {
                        *act = Some(Act::CancelGoal(g.id.clone()));
                    }
                });
            }
            for t in &g.tasks {
                let word = format!("{}, {}", plain(&t.status), plain(&t.by));
                Item {
                    tone: Tone::of(&t.status),
                    title: &t.title,
                    word,
                    when: None,
                    details: vec![],
                }
                .show(ui);
            }
        });
    }
    card(ui, "Projects", |ui| {
        nothing(ui, "Not implemented: JARVIS keeps no list of projects.")
    });
}

/// What fails again and again, and whether repairs helped.
fn improve(ui: &mut Ui, list: &[Improvement], act: &mut Option<Act>) {
    if list.is_empty() {
        nothing(ui, "Nothing fails often enough to need a repair.");
        return;
    }
    dim(
        ui,
        "JARVIS changes nothing in itself. \"Write it down\" makes a text for whoever repairs it.",
    );
    // JARVIS takes the first one it can try.
    let mut told = false;
    for i in list {
        ui.add_space(6.0);
        ui.label(&i.summary);
        let why = match i.why.as_str() {
            "came_back" => "Came back after it was solved",
            "growing" => "Happens more and more",
            "often" => "Happens often",
            _ => "Worth a repair",
        };
        dim(ui, format!("{why}, {} times, in {}", i.times, unknown(&i.part)));
        if let Some(r) = &i.repair {
            let (tone, words) = match r.result.as_str() {
                "helped" => (Tone::Good, "The repair helped"),
                "some" => (Tone::Busy, "The repair helped a little"),
                "no_help" => (Tone::Bad, "The repair did not help"),
                _ => (Tone::Off, "Repaired; too early to say if it helped"),
            };
            status(ui, tone, words);
            let since = parts::ago(r.at, parts::now());
            dim(
                ui,
                format!("{} times in the 14 days before, {} since ({since})", r.before, r.after),
            );
        }
        if i.repair.as_ref().is_none_or(|r| r.result == "no_help") {
            ui.horizontal_wrapped(|ui| {
                for (to, words) in [
                    ("write", "Write it down"),
                    ("not_now", "Not now"),
                    ("done", "It is repaired"),
                ] {
                    if ui.button(words).clicked() {
                        *act = Some(Act::Improve(to, i.id.clone()));
                    }
                }
            });
            if i.can_try && !told {
                told = true;
                dim(ui, "Or type in the console: propose a code repair");
            }
        }
    }
}

fn health(ui: &mut Ui, p: &Health, act: &mut Option<Act>) {
    let n = columns(ui);
    ui.columns(n, |c| {
        card(&mut c[0], "Services", |ui| {
            match (&p.overall, p.checked_at) {
                (Some(o), Some(at)) => {
                    status(ui, Tone::of(o), &plain(o));
                    dim(ui, format!("Checked {}", parts::ago(at, parts::now())));
                }
                _ => status(ui, Tone::Off, "Unknown: not checked yet"),
            }
            ui.add_space(4.0);
            for s in &p.services {
                let word = s.ms.map_or_else(
                    || plain(&s.status),
                    |ms| format!("{}, {}", plain(&s.status), millis(ms)),
                );
                let details = s.detail.iter().cloned().collect();
                Item {
                    tone: Tone::of(&s.status),
                    title: &parts::service(&s.name),
                    word,
                    when: None,
                    details,
                }
                .show(ui);
            }
        });
        card(&mut c[n - 1], "JARVIS on this PC", |ui| {
            if p.history.is_empty() {
                nothing(ui, "Not measured yet.");
            } else {
                let of = |f: fn(&crate::views::Sample) -> f32| p.history.iter().map(f).collect::<Vec<_>>();
                parts::history(ui, "Processor", "%", &of(|s| s.cpu), 100.0, theme::CYAN);
                let memory = of(|s| s.memory_mb);
                let top = memory.iter().copied().fold(256.0, f32::max) * 1.1;
                parts::history(ui, "Memory", " MB", &memory, top, theme::GREEN);
                parts::history(ui, "Reaction delay", " ms", &of(|s| s.delay_ms), 500.0, theme::AMBER);
            }
            if let Some(r) = &p.pc {
                let total = r.total_mb / 1024.0;
                fact(
                    ui,
                    "RAM of this PC",
                    format!("{:.1} of {total:.1} GB free", r.free_mb / 1024.0),
                );
            }
        });
        card(&mut c[n - 1], "Last known results", |ui| pipelines(ui, &p.pipelines));
        card(&mut c[n - 1], "What JARVIS knows about itself", |ui| match &p.mind {
            Some(m) => mind(ui, m),
            None => nothing(ui, "The self-aware layer is not running. JARVIS works without it."),
        });
        if let Some(list) = &p.improve {
            card(&mut c[0], "What JARVIS should improve", |ui| improve(ui, list, act));
        }
        card(&mut c[0], "Open problems", |ui| {
            if p.issues.is_empty() {
                nothing(ui, "None recorded.");
            }
            for i in &p.issues {
                let word = format!("{}, {} severity, {} times", plain(&i.status), i.severity, i.times);
                let details = vec![format!("In {}", unknown(&i.part))];
                Item {
                    tone: Tone::of(&i.severity),
                    title: &i.summary,
                    word,
                    when: i.last_seen,
                    details,
                }
                .show(ui);
            }
        });
    });
}

fn mind(ui: &mut Ui, m: &Mind) {
    for part in &m.parts {
        Item {
            tone: Tone::of(&part.standing),
            title: &plain(&part.name),
            word: plain(&part.standing),
            when: None,
            details: vec![],
        }
        .show(ui);
    }
    ui.add_space(4.0);
    fact(ui, "Tools that worked", format!("{} of {}", m.worked, m.total));
    fact(ui, "Not tried yet", m.never_tried.to_string());
    if m.off > 0 {
        fact(ui, "Cannot run here", m.off.to_string());
    }
    for name in &m.failing {
        Item {
            tone: Tone::Bad,
            title: name,
            word: "Fails".into(),
            when: None,
            details: vec![],
        }
        .show(ui);
    }
    dim(ui, format!("From counted results, {}", parts::ago(m.at, parts::now())));
}

fn approvals(ui: &mut Ui, p: &Approvals, waiting: Option<&Approval>) {
    card(ui, "Waiting for you", |ui| match waiting {
        None => nothing(ui, "Nothing is waiting."),
        Some(a) => approval(ui, a),
    });
    card(ui, "Earlier answers", |ui| {
        if p.decisions.is_empty() {
            nothing(ui, "None since JARVIS started.");
        }
        for d in &p.decisions {
            let (tone, word) = if d.approved {
                (Tone::Good, "Approved")
            } else {
                (Tone::Warn, "Not approved")
            };
            let by = match d.by.as_str() {
                "console" => "typed",
                "voice" => "by voice",
                "timeout" => "no answer in time",
                "scope" => "part of an approved action",
                "cancelled" => "the action was stopped",
                _ => "nobody could be asked",
            };
            let title = format!("{}: {}", d.action, d.target);
            let word = format!("{word}, {by}. {}", parts::risk(d.risk));
            Item {
                tone,
                title: &title,
                word,
                when: Some(d.at),
                details: vec![],
            }
            .show(ui);
        }
    });
}

pub fn approval(ui: &mut Ui, a: &Approval) {
    status(ui, Tone::Warn, &format!("{}: {}", a.action, parts::risk(a.risk)));
    ui.add_space(4.0);
    fact(ui, "On", unknown(&a.target));
    fact(ui, "Why", unknown(&a.why));
    fact(ui, "What will happen", unknown(&a.effect));
    let undo = match a.reversible.as_str() {
        "yes" => "Yes",
        "partial" => "Partly",
        "no" => "No",
        _ => "Unknown",
    };
    fact(ui, "Can be undone", undo);
    if let Some(agent) = &a.agent {
        fact(ui, "Asked by", agent);
    }
    ui.add_space(4.0);
    ui.label(if a.needs_code {
        "Answer in the JARVIS CMD window: type the code shown there."
    } else if a.risk >= 3 {
        "Answer in the JARVIS CMD window: type approve or deny."
    } else {
        "Answer by voice when JARVIS asks, or type approve or deny in the JARVIS CMD window."
    });
}

fn notices(ui: &mut Ui, list: &[Notice], none: &str) {
    if list.is_empty() {
        nothing(ui, none);
    }
    for n in list {
        let word = format!("{}, from {}", plain(&n.severity), unknown(&n.from));
        Item {
            tone: Tone::of(&n.severity),
            title: &n.message,
            word,
            when: Some(n.at),
            details: vec![],
        }
        .show(ui);
    }
}

fn speak_first(ui: &mut Ui, p: &SpeakFirst, act: &mut Option<Act>) {
    let (tone, now) = match p.mode.as_str() {
        "off" => (Tone::Off, "JARVIS does not speak first"),
        "show" => (Tone::Busy, "JARVIS only shows here what it would have said"),
        "speak" => (Tone::Good, "JARVIS may speak first"),
        _ => (Tone::Warn, "Unknown"),
    };
    status(ui, tone, now);
    dim(
        ui,
        "At most 3 a day, none from 22:00 to 08:00, only when you are there and watch nothing in full screen.",
    );
    ui.horizontal_wrapped(|ui| {
        for (mode, words) in [("off", "Off"), ("show", "Only show"), ("speak", "Speak")] {
            if ui.add_enabled(p.mode != mode, egui::Button::new(words)).clicked() {
                *act = Some(Act::SpeakFirst(mode));
            }
        }
    });
    if p.trial_over {
        ui.label("Two weeks of only showing are over. Were the messages useful? Then JARVIS may speak: click Speak.");
    }
    fact(ui, "Today", format!("{} of 3", p.today));
    if p.words.is_empty() {
        nothing(ui, "Nothing yet.");
    }
    for w in &p.words {
        ui.add_space(6.0);
        let subject = match w.kind.as_str() {
            "goal_due" => "A goal was due",
            "goal_needs_you" => "A goal waited for you",
            "while_away" => "Something ended while you were away",
            "tool_stopped" => "A tool stopped working",
            _ => "Something else",
        };
        ui.label(w.text.as_deref().unwrap_or(subject));
        let how = if w.spoken { "Said" } else { "Only shown" };
        dim(ui, format!("{how}, {}", parts::ago(w.at, parts::now())));
        ui.horizontal_wrapped(|ui| {
            for (verdict, words) in [("useful", "Useful"), ("unwanted", "Not wanted")] {
                let chosen = w.verdict.as_deref() == Some(verdict);
                if ui.selectable_label(chosen, words).clicked() && !chosen {
                    *act = Some(Act::Verdict(verdict, w.id.clone()));
                }
            }
        });
    }
}

fn notifications(ui: &mut Ui, p: &Notifications, act: &mut Option<Act>) {
    if let Some(first) = &p.first {
        card(ui, "Speaking first", |ui| speak_first(ui, first, act));
    }
    card(ui, "Notifications", |ui| {
        notices(ui, &p.alerts, "None since JARVIS started.")
    });
}

fn activity(ui: &mut Ui, p: &Activity) {
    card(ui, "Latest first", |ui| {
        if p.entries.is_empty() {
            nothing(ui, "Nothing yet.");
        }
        for e in &p.entries {
            let kind = match e.kind.as_str() {
                "tool" => "Tool",
                "approval" => "Approval",
                "agent" => "Agent",
                "state" => "JARVIS",
                _ => "Other",
            };
            let (tone, word) = match (e.ok, e.kind.as_str()) {
                (Some(true), "approval") => (Tone::Good, "approved"),
                (Some(false), "approval") => (Tone::Warn, "not approved"),
                (Some(true), _) => (Tone::Good, "worked"),
                (Some(false), _) => (Tone::Bad, "failed"),
                (None, _) => (Tone::Off, ""),
            };
            let title = if e.kind == "tool" || e.kind == "approval" {
                e.what.clone()
            } else {
                plain(&e.what)
            };
            let word = if word.is_empty() {
                kind.to_owned()
            } else {
                format!("{kind}, {word}")
            };
            Item {
                tone,
                title: &title,
                word,
                when: Some(e.at),
                details: e.detail.iter().cloned().collect(),
            }
            .show(ui);
        }
    });
}

fn models(ui: &mut Ui, p: &Models) {
    let n = columns(ui);
    ui.columns(n, |c| {
        card(&mut c[0], "Now", |ui| {
            status(ui, Tone::of(&p.status.status), &plain(&p.status.status));
            fact(ui, "Model", unknown(&p.status.name));
            fact(ui, "Quick model", unknown(&p.status.fast));
            fact(ui, "Provider", unknown(&p.status.provider));
            fact(
                ui,
                "Key",
                if p.status.key_set {
                    "Set (never shown)"
                } else {
                    "Not set"
                },
            );
            dim(ui, &p.status.detail);
            if let Some(f) = &p.fallback {
                let when = parts::ago(f.at, parts::now());
                status(
                    ui,
                    Tone::Warn,
                    &format!("{when} {} answered instead of {}", f.to, f.from),
                );
                dim(ui, &f.reason);
            }
        });
        card(&mut c[0], "Model of each specialist", |ui| {
            for s in &p.specialists {
                let word = match &s.chosen {
                    Some(name) => format!("{} (your choice: {name})", s.model),
                    None => format!("{} (automatic)", s.model),
                };
                let tone = if s.unavailable.is_some() { Tone::Warn } else { Tone::Off };
                Item {
                    tone,
                    title: &s.name,
                    word,
                    when: None,
                    details: s.unavailable.iter().cloned().collect(),
                }
                .show(ui);
            }
            dim(ui, "To change one, type in the CMD window: model help");
        });
        card(&mut c[n - 1], "Latest calls", |ui| {
            let known: Vec<f64> = p.calls.iter().filter_map(|c| c.cost_usd).collect();
            let cost = if known.is_empty() {
                "Unknown: no price is set".to_owned()
            } else {
                format!(
                    "about ${:.4} for {} of {} calls",
                    known.iter().sum::<f64>(),
                    known.len(),
                    p.calls.len()
                )
            };
            fact(ui, "Cost", cost);
            if p.calls.is_empty() {
                nothing(ui, "No call is recorded.");
            }
            for m in &p.calls {
                let (tone, word) = if m.ok {
                    (Tone::Good, "Answered")
                } else {
                    (Tone::Bad, "Failed")
                };
                let tokens = match (m.words_in, m.words_out) {
                    (Some(i), Some(o)) => format!("{i} tokens in, {o} out"),
                    _ => "tokens unknown".into(),
                };
                let word = format!("{word} in {}, {tokens}", millis(m.ms));
                let mut details = vec![format!("{}, for {}", m.provider, plain(&m.purpose).to_lowercase())];
                details.extend(m.error.clone());
                Item {
                    tone,
                    title: &m.model,
                    word,
                    when: m.at,
                    details,
                }
                .show(ui);
            }
        });
    });
}
