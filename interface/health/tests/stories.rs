//! What becomes of a failure: written down, looked into, healed, solved, or shown
//! as something to repair. Held against tests/recordings/health.jsonl, on a clock
//! that is turned by hand. The voice programs follow a script.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jarvis_base::pattern::Pattern;
use jarvis_base::settings::Settings;
use jarvis_health::check::{Agents, AtWork, Before, Chrome, Look, Mode, Service, Waiting, Whole, permission};
use jarvis_health::heal::{Later, Run, Runs, Voice, Voices, Waits};
use jarvis_health::improve::{Improvements, Named};
use jarvis_health::ledger::{Did, Ledger, Part, is_fault};
use jarvis_health::mirror::{Mirror, Notes};
use jarvis_health::own::{Own, Said};
use jarvis_health::problems::{Failure, Problem, Problems, State, With};
use jarvis_health::relations::related;
use jarvis_mind::facts::{PartId, PartPicture, Picture, Proof, Standing, ToolPicture};
use serde_json::{Map, Value, json};
use tokio::task::JoinHandle;

const NOON: i64 = 1_798_459_200_000;

/// The voice programs, as the script wants them.
struct Stage {
    clock: Arc<AtomicI64>,
    ledger: Arc<Ledger>,
    connected: Mutex<Option<Vec<String>>>,
    /// What comes of the check: each word once, the last one always.
    plays: Mutex<Option<(Vec<String>, bool)>>,
    refuses: Mutex<Option<String>>,
    is_slow: AtomicBool,
    did: Mutex<Vec<String>>,
    /// Who writes down what the ledger is told.
    problems: Mutex<Option<Arc<Problems>>>,
}

impl Voices for Stage {
    fn restart(&self, which: Voice) -> Later<'_, Result<(), String>> {
        self.did.lock().unwrap().push(format!("restart {}", which.label()));
        let refuses = self.refuses.lock().unwrap().clone();
        Box::pin(async move { refuses.map_or(Ok(()), Err) })
    }

    fn is_connected(&self, which: Voice) -> bool {
        if self.is_slow.load(Ordering::SeqCst) {
            return false;
        }
        let connected = self.connected.lock().unwrap();
        let is_in = |all: &Vec<String>| all.iter().any(|role| role == which.role());
        let is = connected.as_ref().is_some_and(is_in);
        if !is {
            self.clock.fetch_add(10_000, Ordering::SeqCst);
        }
        is
    }

    fn check(&self, text: &str) {
        self.did.lock().unwrap().push(format!("say \"{text}\""));
        let mut plays = self.plays.lock().unwrap();
        let Some((causes, ok)) = plays.as_mut() else { return };
        let cause = if causes.len() > 1 {
            causes.remove(0)
        } else {
            causes[0].clone()
        };
        let one = did(Part::BrainToTts, *ok, &cause, self.clock.load(Ordering::SeqCst));
        self.ledger.note(one.clone());
        self.problems.lock().unwrap().as_ref().unwrap().follow(&one);
    }

    fn tell(&self, text: &str) {
        self.did.lock().unwrap().push(format!("tell \"{text}\""));
    }
}

fn did(part: Part, ok: bool, cause: &str, at: i64) -> Did {
    Did {
        pipeline: part,
        ok,
        cause: cause.into(),
        correlation_id: None,
        at,
        backup: false,
    }
}

struct Told(String);

struct World {
    root: PathBuf,
    clock: Arc<AtomicI64>,
    settings: Vec<(String, String)>,
    stage: Arc<Stage>,
    ledger: Arc<Ledger>,
    problems: Arc<Problems>,
    own: Arc<Own>,
    improve: Arc<Improvements>,
    commits: Named,
    picture: Option<Picture>,
    later: Option<JoinHandle<Told>>,
    follows: bool,
}

fn build(
    root: &Path,
    settings: &[(String, String)],
    clock: &Arc<AtomicI64>,
    stage: &Arc<Stage>,
) -> (Arc<Problems>, Arc<Own>, Arc<Improvements>) {
    let settings = Settings::of(settings.iter().cloned());
    let notes = |settings: &Settings| -> Arc<dyn Mirror> {
        // The notes that would help are in no recording: the vault holds only JARVIS's own.
        Arc::new(Notes::new(settings, &root.join("brain"), Box::new(|_| Vec::new())))
    };
    let at = clock.clone();
    let now = Arc::new(move || at.load(Ordering::SeqCst));
    let problems = Problems::open(root.to_owned(), &root.join("repo"), notes(&settings), now);
    *stage.problems.lock().unwrap() = Some(problems.clone());
    let waits = Waits {
        look: Duration::from_millis(1),
        back: Duration::from_secs(60),
        sound: Duration::from_millis(30),
    };
    let runs = Runs::open(problems.clone(), stage.ledger.clone(), stage.clone(), &settings, waits);
    let own = Own::new(runs, notes(&settings), &settings);
    let can_try = |_: &Problem| false;
    let improve = Improvements::open(&root.join("mind"), problems.clone(), can_try);
    (problems, own, Arc::new(improve))
}

impl World {
    fn new(root: PathBuf) -> Self {
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        let root = PathBuf::from(root.to_str().unwrap().trim_start_matches(r"\\?\"));
        let clock = Arc::new(AtomicI64::new(NOON));
        let ledger = Arc::new(Ledger::default());
        let stage = Arc::new(Stage {
            clock: clock.clone(),
            ledger: ledger.clone(),
            connected: Mutex::default(),
            plays: Mutex::default(),
            refuses: Mutex::default(),
            is_slow: AtomicBool::default(),
            did: Mutex::default(),
            problems: Mutex::default(),
        });
        let (problems, own, improve) = build(&root, &[], &clock, &stage);
        Self {
            root,
            clock,
            settings: Vec::new(),
            stage,
            ledger,
            problems,
            own,
            improve,
            commits: Named::new(),
            picture: None,
            later: None,
            follows: false,
        }
    }

    /// As after a new start: what is known comes from the files.
    fn again(&mut self) {
        self.problems.save();
        (self.problems, self.own, self.improve) = build(&self.root, &self.settings, &self.clock, &self.stage);
        if self.follows {
            self.own.begin();
        }
    }

    fn now(&self) -> i64 {
        self.clock.load(Ordering::SeqCst)
    }

    fn part(&self, part: &str, ok: bool, cause: &str, ago: i64, backup: bool) {
        let one = Did {
            backup,
            ..did(Part::named(part).unwrap(), ok, cause, self.now() - ago)
        };
        self.ledger.note(one.clone());
        self.problems.follow(&one);
    }

    /// In the order they came up.
    fn ids(&self) -> Vec<String> {
        let mut all = self.problems.all();
        all.sort_by(|a, b| a.first_seen.cmp(&b.first_seen));
        // Two of one moment stand in the file in their order.
        self.problems.save();
        let text = std::fs::read_to_string(self.root.join("issues.json")).unwrap_or("{}".into());
        let file: Value = serde_json::from_str(&text).unwrap();
        let known = file["issues"].as_array().cloned().unwrap_or_default();
        let known: Vec<String> = known
            .iter()
            .map(|one| one["issueId"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(known.len(), all.len());
        known
    }

    fn id(&self, which: &str) -> String {
        match which.parse::<usize>() {
            Ok(n) => self.ids().get(n - 1).cloned().unwrap_or("iss-0123456789ab".into()),
            Err(_) => which.to_owned(),
        }
    }

    fn follow_run(&mut self, end: Option<JoinHandle<Run>>) {
        let Some(end) = end else { return };
        let own = self.own.clone();
        self.later = Some(tokio::spawn(async move { Told(own.report(&end.await.unwrap())) }));
    }

    fn look<T>(&self, at: impl FnOnce(&Look<'_>) -> T, how: &Value) -> T {
        let connected = self.stage.connected.lock().unwrap().clone();
        let level = how["level"].as_u64().unwrap_or(1) as u8;
        // `check` told the old one "nobody is connected" when nothing was known.
        at(&Look {
            runs: &self.own.runs,
            ledger: &self.ledger,
            connected: connected.as_deref(),
            permission: permission(level, how["remainingSeconds"].as_u64()),
            picture: self.picture.as_ref(),
        })
    }

    async fn step(&mut self, step: &Value) -> Result<Option<Value>, String> {
        let text = |name: &str| step[name].as_str();
        let some = |name: &str| step[name].as_str().map(str::to_owned);
        let put = |text: &str| text.replace("<repo>", self.root.join("repo").to_str().unwrap());
        if let Some(ms) = step["wait"].as_i64() {
            self.clock.fetch_add(ms, Ordering::SeqCst);
            return Ok(None);
        }
        if let Some(set) = step["set"].as_object() {
            let new = set
                .iter()
                .map(|(name, value)| (name.clone(), value.as_str().unwrap().to_owned()));
            self.settings.extend(new);
            self.again();
            return Ok(None);
        }
        if let Some(all) = step["connected"].as_array() {
            let all = all.iter().map(|one| one.as_str().unwrap().to_owned()).collect();
            *self.stage.connected.lock().unwrap() = Some(all);
            return Ok(None);
        }
        if let Some(plays) = step.get("plays") {
            let causes = match plays {
                Value::Array(all) => all.iter().map(|one| one.as_str().unwrap().to_owned()).collect(),
                one => vec![one.as_str().unwrap().to_owned()],
            };
            *self.stage.plays.lock().unwrap() = Some((causes, step["ok"] != false));
            return Ok(None);
        }
        if let Some(why) = some("restarts") {
            *self.stage.refuses.lock().unwrap() = Some(why);
            return Ok(None);
        }
        if step["slow"] == true {
            self.stage.is_slow.store(true, Ordering::SeqCst);
            return Ok(None);
        }
        if step["vault"] == true {
            let vault = self.root.join("vault");
            std::fs::create_dir_all(vault.join(".obsidian")).unwrap();
            self.settings
                .push(("JARVIS_OBSIDIAN_VAULT".into(), vault.to_str().unwrap().into()));
            self.again();
            return Ok(None);
        }
        if let Some(which) = text("commit") {
            self.commits.insert(self.id(which), "a".repeat(40));
            return Ok(None);
        }
        if let Some(parts) = step.get("parts") {
            let parts: Option<Vec<String>> = serde_json::from_value(parts.clone()).unwrap();
            return Ok(Some(json!(self.ledger.all(parts.as_deref(), self.now()))));
        }
        if let Some(part) = text("works") {
            self.part(
                part,
                true,
                text("cause").unwrap(),
                step["ago"].as_i64().unwrap_or(0),
                false,
            );
            return Ok(None);
        }
        if let Some(part) = text("helps") {
            self.part(part, step["ok"] != false, text("cause").unwrap(), 0, true);
            return Ok(None);
        }
        if let Some(part) = text("fails") {
            self.part(part, false, &put(text("why").unwrap()), 0, false);
            return Ok(None);
        }
        if let Some(part) = text("broke") {
            self.problems.note(&Failure {
                part: part.into(),
                message: put(text("why").unwrap()),
                tool: some("tool"),
                pipeline: some("pipeline"),
                request: some("request"),
                ..Failure::default()
            });
            return Ok(None);
        }
        if let Some(all) = step["faults"].as_array() {
            let all: Vec<bool> = all.iter().map(|one| is_fault(one.as_str().unwrap())).collect();
            return Ok(Some(json!(all)));
        }
        if step["how"] == true {
            return Ok(Some(json!(self.look(|look| look.how(), &Value::Null))));
        }
        if step["show"] == true {
            self.problems.save();
            return Ok(Some(json!(self.problems.all())));
        }
        if step["log"] == true {
            let all: Vec<usize> = self.ids().iter().map(|id| self.problems.times(id).len()).collect();
            return Ok(Some(json!(all)));
        }
        if let Some(to) = text("turn") {
            let to: State = serde_json::from_value(json!(to)).unwrap();
            let with = With {
                same_as: text("of"),
                ..With::default()
            };
            let id = self.id(text("on").unwrap_or("1"));
            let issue = self.problems.turn(&id, to, text("why").unwrap(), &with)?;
            return Ok(Some(json!(issue.status)));
        }
        if let Some(passed) = step["solve"].as_bool() {
            let issue = self.problems.solve(&self.id("1"), passed, text("why").unwrap(), None)?;
            return Ok(Some(json!(issue.status)));
        }
        if let Some(fact) = text("tells") {
            let issue = self.problems.say(&self.id("1"), step["guess"] != true, fact)?;
            return Ok(Some(json!(issue.status)));
        }
        if step["behind"] == true {
            let all = self.problems.all();
            let related: Map<String, Value> = all
                .iter()
                .map(|issue| (issue.issue_id.clone(), json!(related(issue, &all))))
                .collect();
            return Ok(Some(json!({"related": related, "causes": self.own.runs.causes()})));
        }
        if let Some(text) = text("say") {
            return Ok(Some(self.says(text, step)));
        }
        if let Some(action) = text("heal") {
            let own = self.own.clone();
            self.nobody_is_there();
            let check = || self.look(|look| look.health(None).spoken, &Value::Null);
            let done = own.act(action, None, check);
            let mut told = json!({ "spoken": done.spoken });
            if let Some((id, status)) = done.run {
                (told["runId"], told["status"]) = (json!(id), json!(status));
            }
            self.follow_run(done.end);
            return Ok(Some(told));
        }
        if step["done"] == true {
            let report = match self.later.take() {
                Some(later) => json!(later.await.unwrap().0),
                None => Value::Null,
            };
            let did = std::mem::take(&mut *self.stage.did.lock().unwrap());
            return Ok(Some(
                json!({"report": report, "did": did, "run": self.own.runs.latest()}),
            ));
        }
        if let Some(status) = text("half") {
            let folder = self.root.join("runs");
            let at = self.now();
            std::fs::create_dir_all(&folder).unwrap();
            let n = std::fs::read_dir(&folder).unwrap().count();
            let id = format!("run-half-{}-{n}", status.to_lowercase());
            self.clock.fetch_add(1_000, Ordering::SeqCst);
            let run = json!({"runId": id, "status": status, "scope": "all", "issueIds": self.ids(),
                "startedAt": jarvis_base::time::iso(at as u64),
                "budget": {"maxAttempts": 2, "maxMinutes": 20, "tokenCap": 20000, "tokensUsed": 0},
                "attempts": [], "items": [], "summary": "", "history": []});
            std::fs::write(folder.join(format!("{id}.json")), run.to_string()).unwrap();
            self.again();
            return Ok(None);
        }
        if step["follow"] == true {
            self.follows = true;
            self.own.begin();
            return Ok(None);
        }
        if step["tick"] == true {
            let looked = self.own.look();
            // The repair goes on by itself; its report is the owner's to ask for.
            if let Some(run) = self.own.runs.active() {
                let own = self.own.clone();
                self.later = Some(tokio::spawn(async move {
                    while own.runs.active().is_some() {
                        tokio::time::sleep(Duration::from_millis(1)).await;
                    }
                    Told(own.report(&own.runs.get(&run.run_id).unwrap()))
                }));
            }
            return Ok(Some(json!({ "tick": looked })));
        }
        if let Some(talks) = step.get("talks") {
            self.own.talks(talks != "on");
            return Ok(None);
        }
        if let Some(switches) = step.get("switches") {
            let file = self.root.join("self-heal-settings.json");
            if switches == true {
                let text = std::fs::read_to_string(file).unwrap_or("null".into());
                return Ok(Some(serde_json::from_str(&text).unwrap()));
            }
            std::fs::write(file, switches.as_str().unwrap()).unwrap();
            return Ok(None);
        }
        if let Some(mode) = text("check") {
            return Ok(Some(self.checks(Mode::named(mode).unwrap(), step)));
        }
        if step["file"] == true {
            return Ok(Some(self.vault()));
        }
        if step["foreign"] == true {
            for id in self.ids() {
                let file = format!("vault/JARVIS/01 Active Errors/{id}.md");
                std::fs::write(self.root.join(file), "my own note").unwrap();
            }
            return Ok(None);
        }
        if let Some(offered) = step.get("offered") {
            let list = |list: &Value, name: &str| match list.as_array() {
                Some(all) => {
                    let one = |one: &Value| json!({"issue": self.id(one[0].as_str().unwrap()), name: one[1]});
                    all.iter().map(one).collect()
                }
                None => list.clone(),
            };
            let taken = self
                .improve
                .accept(&list(offered, "why"), &list(&step["judged"], "result"));
            return Ok(Some(match taken {
                Ok(names) => {
                    self.improve.repaired_by(&names, &self.commits);
                    Value::Null
                }
                Err(why) => json!(why),
            }));
        }
        if let Some(action) = text("improve") {
            let id = text("id").map(|id| self.id(id)).unwrap_or_default();
            return Ok(Some(jarvis_health::hand::improve(&self.improve, action, &id, true)));
        }
        if step["proposal"] == true {
            let file = format!("mind/proposals/{}.md", self.id("1"));
            return Ok(Some(json!(std::fs::read_to_string(self.root.join(file)).unwrap())));
        }
        if let Some(tool) = text("ran") {
            self.improve.worked(tool);
            return Ok(None);
        }
        if step["advice"] == true {
            return Ok(Some(
                json!({"told": self.improve.facts(), "shown": self.improve.view()}),
            ));
        }
        panic!("an unknown step: {step}");
    }

    fn says(&mut self, text: &str, step: &Value) -> Value {
        let mut words = text.split(' ');
        let text = match words.next() {
            Some(what @ ("issue" | "close")) => {
                let what = if what == "issue" { "issues" } else { what };
                let ids: Vec<String> = words.map(|which| self.id(which)).collect();
                format!("self-heal {what} {}", ids.join(" "))
            }
            _ => text.to_owned(),
        };
        let said = if step["voice"] == true {
            Said::Spoken {
                woken: step["woken"] == true,
            }
        } else {
            Said::Typed
        };
        let Some(reply) = self.own.answer(&text, said) else {
            return Value::Null;
        };
        let told = json!({"text": reply.text, "spoken": reply.spoken});
        if let Some(later) = reply.later {
            self.later = Some(tokio::spawn(async move { Told(later.await.unwrap()) }));
        }
        told
    }

    /// The old one asked its bridge, and nobody was connected unless the story says so.
    fn nobody_is_there(&self) {
        self.stage.connected.lock().unwrap().get_or_insert_default();
    }

    fn checks(&mut self, mode: Mode, step: &Value) -> Value {
        self.nobody_is_there();
        let how = &step["permission"];
        if step["picture"] == true {
            let tool = |name: &str, standing, ok, failed| ToolPicture {
                name: name.into(),
                standing,
                ok,
                failed,
                failures_in_row: failed,
                proof: Proof::Little,
            };
            let part = |id, standing| PartPicture { id, standing };
            self.picture = Some(Picture {
                v: 1,
                boot: "b".into(),
                parts: vec![
                    part(PartId::Voice, Standing::Fails),
                    part(PartId::Hearing, Standing::Works),
                ],
                tools: vec![
                    tool("files", Standing::Works, 3, 0),
                    tool("web_search", Standing::Fails, 0, 4),
                    tool("dev", Standing::NeverTried, 0, 0),
                ],
            });
        }
        let some = |value: &Value| value.as_str().map(str::to_owned);
        let port = |value: &Value| value.as_u64().map(|port| port as u16);
        let report = match mode {
            Mode::Quick => self.look(|look| look.health(None), how),
            Mode::Full => {
                let services = step["services"].as_array().into_iter().flatten().map(|one| Service {
                    name: some(&one["name"]).unwrap(),
                    status: some(&one["status"]).unwrap(),
                    detail: some(&one["detail"]),
                    fallback: one["fallback"] == true,
                });
                let at = &step["chrome"];
                let whole = Whole {
                    services: services.collect(),
                    chrome: Chrome {
                        running: port(&at["running"]["port"]),
                        fixed: port(&at["fixedPort"]),
                        installed: some(&at["installedPath"]),
                        is_off: at["autostartOff"] == true,
                    },
                    desktop: None,
                };
                self.look(|look| look.health(Some(&whole)), how)
            }
            Mode::Report => self.look(|look| look.repairs(), how),
            Mode::Stuck => {
                let now = self.now();
                let before = step["before"].as_object().map(|one| {
                    let get = |name: &str| one.get(name).and_then(some);
                    let plan = one.get("graph");
                    let ago = |ms: &Value| ms.as_i64().map(|ms| now - ms);
                    Before {
                        at: now,
                        state: get("state").unwrap(),
                        since: one.get("stateSince").and_then(ago),
                        request: get("request"),
                        trace: get("traceId"),
                        plan: plan.map(|plan| {
                            let steps = plan["running"].as_array().unwrap().iter();
                            let one = |one: &Value| (some(&one["tool"]).unwrap(), ago(&one["startedAt"]));
                            steps.map(one).collect()
                        }),
                        failed: plan
                            .map(|plan| serde_json::from_value(plan["failed"].clone()).unwrap())
                            .unwrap_or_default(),
                        approval: get("approval"),
                    }
                });
                let goals = step["goals"].as_array().into_iter().flatten().map(|goal| Waiting {
                    title: ["title", "objective", "id"]
                        .iter()
                        .find_map(|name| some(&goal[*name]))
                        .unwrap(),
                    status: some(&goal["status"]).unwrap(),
                    why: some(&goal["blockedReason"]).or_else(|| some(&goal["waitingFor"])),
                });
                let goals: Vec<Waiting> = goals.collect();
                let all = &step["agents"];
                let agents = Agents {
                    running: all["running"].as_u64().unwrap_or(0) as usize,
                    waiting: all["waiting"].as_u64().unwrap_or(0) as usize,
                    all: all["agents"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|one| AtWork {
                            name: some(&one["name"]).unwrap(),
                            status: some(&one["status"]).unwrap(),
                            task: some(&one["task"]),
                            progress: some(&one["progress"]),
                        })
                        .collect(),
                };
                self.look(|look| look.stuck(before.as_ref(), &goals, &agents), how)
            }
        };
        json!(report)
    }

    fn vault(&self) -> Value {
        fn walk(vault: &Path, folder: &Path, all: &mut BTreeMap<String, String>) {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(vault, &path, all);
                } else {
                    let name = path.strip_prefix(vault).unwrap().to_str().unwrap().replace('\\', "/");
                    all.insert(name, std::fs::read_to_string(path).unwrap());
                }
            }
        }
        self.problems.save();
        let vault = self.root.join("vault");
        let mut notes = BTreeMap::new();
        walk(&vault, &vault, &mut notes);
        let sync: Vec<_> = self.problems.all().into_iter().map(|issue| issue.obsidian).collect();
        json!({"notes": notes, "sync": sync})
    }
}

/// Without what is another one each time, or on each PC.
fn plain(value: &Value, root: &Path) -> Value {
    let mut text = value.to_string();
    for name in [root.join("repo"), root.to_owned()] {
        let as_json = json!(name).to_string();
        let with = if name == root { "<work>" } else { "<repo>" };
        text = text.replace(as_json.trim_matches('"'), with);
    }
    if cfg!(windows) {
        text = text.replace(r"\\", "/");
    }
    for (rule, with) in [
        (r"\b\d{1,2}:\d{2}(?::\d{2})?(?: ?[AP]M)?\b", "<time>"),
        ("occ-[0-9a-z]+-[0-9a-z]+", "<occ>"),
        (r"(run-\d{14})-[0-9a-z]+", "$1"),
        (r#""commit":"(?:unknown|<commit>)""#, r#""commit":"<commit>""#),
        ("commit `unknown`", "commit `<commit>`"),
        ("code of unknown", "code of <commit>"),
        ("<gsk_x+>|gsk_x+", "<key>"),
        // Cut after 160 signs, so it depends on how long the path of this folder is.
        (r"(\| Traceback \(most recent call last\):)[^|]*\|", "$1 … |"),
    ] {
        text = Pattern::fixed(rule, "g").replace(&text, with);
    }
    serde_json::from_str(&text).unwrap()
}

/// What is not compared, or is another one on purpose.
fn as_it_should_be(value: &mut Value) {
    if let Some(text) = value.as_str() {
        // Windows itself is asked now, and no PowerShell.
        let text = text.replace("PowerShell for desktop control", "desktop control");
        let text = text.replace("Chrome and PowerShell are", "Chrome and the desktop are");
        // The head of a note is written as in every other note of JARVIS.
        let quoted = Pattern::fixed(r#"^(component|first_seen|last_seen|resolved_at): "([^"]*)"$"#, "gm");
        let text = quoted.replace(&text, "$1: $2");
        let text = text.replace("tags: [\"jarvis/repair\"]\n---\n#", "tags: [jarvis/repair]\n---\n\n#");
        // A repair that was stopped leaves its problem open. In today's brain it stays "REPAIRING" for ever.
        *value = json!(if text.starts_with("Repair stopped") {
            text.replace(", REPAIRING)", ", OPEN)")
        } else {
            text
        });
    }
    match value {
        Value::Object(all) => {
            if let Some(turns) = all.get_mut("history").and_then(Value::as_array_mut) {
                let stopped = turns
                    .iter()
                    .position(|turn| turn["reason"] == "the repair was stopped by you");
                if let Some(n) = stopped {
                    turns.drain(n - 1..=n);
                    all["status"] = json!("REPAIRING");
                }
            }
            all.remove("environment");
            all.remove("log");
            all.remove("later");
            for one in all.values_mut() {
                as_it_should_be(one);
            }
        }
        Value::Array(all) => {
            all.retain(|one| !one.as_str().is_some_and(|text| text.starts_with("[SelfHeal]")));
            for one in all {
                as_it_should_be(one);
            }
        }
        _ => {}
    }
}

/// Two answers that are other ones on purpose; `tests/problems.rs` tells what they are.
fn is_other(about: &str, step: usize) -> bool {
    matches!(
        (about, step),
        // "The same as another one" without naming it was refused, and done all the same.
        ("how an issue may change", 16)
        // With only a "no" of the owner written down it said that nothing was written down.
        | ("only refusals", 2)
    )
}

fn differences(path: &str, old: &Value, new: &Value, all: &mut Vec<String>) {
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => {
            let names: std::collections::BTreeSet<_> = a.keys().chain(b.keys()).collect();
            for name in names {
                differences(&format!("{path}.{name}"), &old[name], &new[name], all);
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (n, (a, b)) in a.iter().zip(b).enumerate() {
                differences(&format!("{path}.{n}"), a, b, all);
            }
        }
        (Value::String(a), Value::String(b)) if a != b => {
            let same = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
            let from = |text: &str| text.chars().skip(same.saturating_sub(60)).take(400).collect::<String>();
            all.push(format!("{path}\n      old {:?}\n      new {:?}", from(a), from(b)));
        }
        _ if old != new => all.push(format!("{path}\n      old {old}\n      new {new}")),
        _ => {}
    }
}

#[tokio::test(start_paused = true)]
async fn every_story_goes_the_same_way() {
    let only = std::env::var("ONLY").ok();
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/recordings/health.jsonl");
    let text = std::fs::read_to_string(file).unwrap();
    let mut bad = 0;
    for (n, line) in text.lines().enumerate() {
        let story: Value = serde_json::from_str(line).unwrap();
        let about = story["in"]["about"].as_str().unwrap();
        if only.as_ref().is_some_and(|only| !about.contains(only.as_str())) {
            continue;
        }
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
        let mut world = World::new(root.join(format!("health-{n}-{}", std::process::id())));
        let mut old = story["out"].as_array().unwrap().iter();
        let mut wrong = Vec::new();
        let key = format!("gsk_{}", "x".repeat(30));
        for (n, step) in story["in"]["steps"].as_array().unwrap().iter().enumerate() {
            let step: Value = serde_json::from_str(&step.to_string().replace("<key>", &key)).unwrap();
            let new = world.step(&step).await;
            // A repair that began goes as far as it can without waiting.
            for _ in 0..20 {
                tokio::task::yield_now().await;
            }
            let new = match new {
                Ok(None) => continue,
                Ok(Some(new)) => new,
                Err(why) => json!({ "threw": why }),
            };
            let mut old = plain(old.next().unwrap(), &world.root);
            if is_other(about, n) {
                continue;
            }
            let mut new = plain(&new, &world.root);
            as_it_should_be(&mut old);
            as_it_should_be(&mut new);
            differences(&format!("{n} {step}"), &old, &new, &mut wrong);
        }
        assert!(old.next().is_none(), "{about}: something did not happen");
        if !wrong.is_empty() {
            bad += 1;
            let shown: Vec<String> = wrong
                .iter()
                .take(5)
                .map(|one| one.chars().take(1_100).collect())
                .collect();
            println!("## {about}: {}\n   {}", wrong.len(), shown.join("\n   "));
        }
        let _ = std::fs::remove_dir_all(&world.root);
    }
    assert_eq!(bad, 0, "stories that go another way");
}
