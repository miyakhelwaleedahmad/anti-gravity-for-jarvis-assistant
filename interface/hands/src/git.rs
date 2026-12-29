//! `git`, `git_push` and `git_overview`: repositories in the project folders,
//! with fixed arguments and no shell (`tools/gitTools.ts`, `perception/gitProbe.ts`).
//! Nothing with a key in it is committed, and there is no way to force a push.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use jarvis_base::numbers::trim;
use jarvis_base::secrets::{has_secret, redact};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::text::{first, length};
use jarvis_base::{found, hits};
use jarvis_guard::files::is_secret;
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_tools::{Look, Tool, Work};
use serde_json::{Value, json};

use crate::report::{Report, between, check, looked, said};
use crate::run::{Program, Ran};

const TO_READ: Duration = Duration::from_secs(15);
const TO_WRITE: Duration = Duration::from_secs(60);
const TO_PUSH: Duration = Duration::from_secs(120);
const TO_LOOK: Duration = Duration::from_secs(3);
const DIFF_LINES: usize = 200;
const MOST_FILES: usize = 100;
/// Of a new file, for keys in it.
const LOOKED_THROUGH: u64 = 1024 * 1024;
const MOST_REPOS: usize = 20;
/// Git's own number for "nothing at all": what a first commit is compared with.
const NOTHING: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

type Done = Result<Report, String>;

/// A repository, and the call that works with it.
struct Repo<'a> {
    path: &'a str,
    stop: &'a Stop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Changed {
    path: String,
    state: String,
}

#[derive(Default)]
struct Status {
    branch: Option<String>,
    upstream: Option<String>,
    ahead: Option<u64>,
    behind: Option<u64>,
    files: Vec<Changed>,
}

/// "M." → "modified (staged)"
fn state(signs: &str) -> String {
    let word = |sign: char| match sign {
        'M' => "modified",
        'A' => "added",
        'D' => "deleted",
        'R' => "renamed",
        'C' => "copied",
        'T' => "type changed",
        _ => "",
    };
    let mut signs = signs.chars();
    let mut words = Vec::new();
    if let Some(staged) = signs.next().filter(|sign| *sign != '.') {
        words.push(format!("{} (staged)", word(staged)));
    }
    if let Some(here) = signs.next().filter(|sign| *sign != '.') {
        words.push(word(here).to_owned());
    }
    words.retain(|word| !word.is_empty());
    if words.is_empty() {
        "changed".into()
    } else {
        words.join(", ")
    }
}

fn read_status(text: &str) -> Status {
    let mut status = Status::default();
    // Between two records stands a zero, and a new name is followed by the old one.
    let mut records = text.split('\0');
    while let Some(record) = records.next() {
        let after = |n: usize| record.splitn(n + 1, ' ').nth(n).unwrap_or_default().to_owned();
        let signs = record.split(' ').nth(1).unwrap_or("..");
        let mut file = |path: String, state: String| status.files.push(Changed { path, state });
        if let Some(branch) = record.strip_prefix("# branch.head ") {
            status.branch = Some(branch.trim().to_owned());
        } else if let Some(upstream) = record.strip_prefix("# branch.upstream ") {
            status.upstream = Some(upstream.trim().to_owned());
        } else if record.starts_with("# branch.ab ") {
            if let Some(hit) = found!(r"\+(\d+) -(\d+)", record) {
                (status.ahead, status.behind) = (hit.text(1).parse().ok(), hit.text(2).parse().ok());
            }
        } else if record.starts_with("1 ") {
            file(after(8), state(signs));
        } else if record.starts_with("2 ") {
            file(after(9), state(signs));
            records.next();
        } else if record.starts_with("u ") {
            file(after(10), "conflict".into());
        } else if let Some(path) = record.strip_prefix("? ") {
            file(path.to_owned(), "untracked".into());
        }
    }
    status
}

/// Fixed arguments for every call: no pager, no colours, and no program that
/// the repository's own settings name. Nobody is asked for a password.
async fn git(repo: &str, args: &[&str], limit: Duration, stop: &Stop) -> Result<Ran, String> {
    let mut all = vec![
        "--no-pager",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "color.ui=false",
        "-C",
        repo,
    ];
    all.extend(args);
    let program = Program {
        name: "git",
        args: &all,
        folder: None,
        with: &[("GIT_TERMINAL_PROMPT", "0"), ("GIT_ASKPASS", ""), ("SSH_ASKPASS", "")],
        limit,
    };
    program.run(stop).await
}

fn failed(what: &str, ran: &Ran) -> String {
    format!("git {what} failed: {}", first(&redact(&ran.last_words()), 300))
}

impl Repo<'_> {
    async fn git(&self, args: &[&str], limit: Duration) -> Result<Ran, String> {
        git(self.path, args, limit, self.stop).await
    }

    /// What it writes, when it goes well.
    async fn good(&self, args: &[&str], limit: Duration) -> Result<String, String> {
        let ran = self.git(args, limit).await?;
        if ran.is_good() {
            Ok(ran.out)
        } else {
            Err(failed(args.first().unwrap_or(&""), &ran))
        }
    }

    /// A path in the repository as git expects it.
    fn inside(&self, raw: Option<&Value>) -> Result<String, String> {
        let text = raw.and_then(Value::as_str).map(trim).unwrap_or_default();
        if text.is_empty() || text.starts_with('-') {
            return Err(format!("\"{text}\" is not a path in the repository."));
        }
        let style = jarvis_base::paths::HERE;
        let full = style.resolve(self.path, text);
        if !style.is_inside(self.path, &full) || style.is_inside(&style.join(self.path, ".git"), &full) {
            return Err(format!("{text} is not inside the repository."));
        }
        let rest = full.get(self.path.len()..).unwrap_or_default().replace('\\', "/");
        let rest = rest.trim_matches('/');
        Ok(if rest.is_empty() { ".".into() } else { rest.to_owned() })
    }

    /// `every`: with each file in a folder that is new, and not only the folder's name.
    async fn changes(&self, every: bool) -> Result<Status, String> {
        let untracked = if every {
            "--untracked-files=all"
        } else {
            "--untracked-files=normal"
        };
        let args = ["status", "--porcelain=v2", "-z", "--branch", untracked];
        Ok(read_status(&self.good(&args, TO_READ).await?))
    }

    async fn status(&self) -> Done {
        let status = self.changes(false).await?;
        let files = status.files.iter().take(MOST_FILES);
        let files = files.map(|file| json!({"path": file.path, "state": file.state}));
        let mut report = Report::default()
            .with("repo", self.path)
            .with("files", files.collect::<Value>());
        if let Some(branch) = status.branch {
            report = report.with("branch", branch);
        }
        if let Some(upstream) = status.upstream {
            report = report.with("upstream", upstream);
        }
        if let (Some(ahead), Some(behind)) = (status.ahead, status.behind) {
            report = report.with("ahead", ahead).with("behind", behind);
        }
        Ok(report)
    }

    async fn diff(&self, args: &Args) -> Done {
        let mut words = vec!["diff", "--no-ext-diff", "--no-textconv"];
        if args.get("staged") == Some(&Value::Bool(true)) {
            words.push("--cached");
        }
        let path = match args.get("path") {
            Some(path) if *path != "" => Some(self.inside(Some(path))?),
            _ => None,
        };
        if let Some(path) = &path {
            words.extend(["--", path]);
        }
        let text = self.good(&words, TO_READ).await?;
        let lines: Vec<&str> = text.split('\n').collect();
        Ok(Report::default()
            .with("repo", self.path)
            .with("diff", lines[..lines.len().min(DIFF_LINES)].join("\n"))
            .with("lines", lines.len())
            .with("truncated", lines.len() > DIFF_LINES))
    }

    async fn branches(&self) -> Done {
        let format = "--format=%(HEAD)\t%(refname:short)\t%(upstream:short)";
        let text = self.good(&["branch", "--list", format], TO_READ).await?;
        let branches = text.lines().filter(|line| !line.is_empty()).take(100).map(|line| {
            let mut parts = line.split('\t');
            let mut part = || parts.next().unwrap_or_default();
            let (head, name, upstream) = (part(), part(), part());
            let mut branch = json!({"name": name, "current": head == "*"});
            if !upstream.is_empty() {
                branch["upstream"] = upstream.into();
            }
            branch
        });
        Ok(Report::default()
            .with("repo", self.path)
            .with("branches", branches.collect::<Value>()))
    }

    async fn log(&self, args: &Args) -> Done {
        let count = format!("-n{}", between(args.get("count"), 10.0, 1.0, 30.0) as u8);
        let ran = self
            .git(&["log", &count, "--format=%h%x09%an%x09%ar%x09%s"], TO_READ)
            .await?;
        let is_new = hits!("does not have any commits|bad default revision", "i", &ran.err);
        if !ran.is_good() && !is_new {
            return Err(failed("log", &ran));
        }
        let commits = ran.out.lines().filter(|line| !line.is_empty()).map(|line| {
            let mut parts = line.splitn(4, '\t');
            let mut part = || parts.next().unwrap_or_default();
            json!({"hash": part(), "author": part(), "when": part(), "subject": part()})
        });
        Ok(Report::default()
            .with("repo", self.path)
            .with("commits", commits.collect::<Value>()))
    }

    // ── Changing ─────────────────────────────────────────────────────────────

    /// Why these files are not committed. The old brain looked at the first
    /// hundred only, and not into a folder that is new.
    async fn problem(&self, paths: Option<&[String]>) -> Result<Option<String>, String> {
        let files = self.changes(true).await?.files;
        let is_chosen = |file: &Changed| {
            paths.is_none_or(|paths| {
                paths.iter().any(|path| {
                    let folder = format!("{}/", path.trim_end_matches('/'));
                    path == "." || file.path == *path || file.path.starts_with(&folder)
                })
            })
        };
        let chosen: Vec<Changed> = files.into_iter().filter(is_chosen).collect();
        if chosen.is_empty() {
            return Ok(Some("There is nothing to commit.".into()));
        }
        let style = jarvis_base::paths::HERE;
        let keys: Vec<&str> = chosen
            .iter()
            .filter(|file| is_secret(style, &file.path))
            .map(|file| file.path.as_str())
            .take(3)
            .collect();
        if !keys.is_empty() {
            let keys = keys.join(", ");
            return Ok(Some(format!(
                "JARVIS does not commit key or credential files ({keys}); add them to .gitignore."
            )));
        }
        let holds = |path: &str| {
            let why = "it holds what looks like a key or password";
            Ok(Some(format!("JARVIS does not commit {path}: {why}.")))
        };
        let (new, known): (Vec<&Changed>, Vec<&Changed>) = chosen.iter().partition(|file| file.state == "untracked");
        for file in new {
            let path = Path::new(self.path).join(&file.path);
            let is_small = std::fs::metadata(&path).is_ok_and(|a| a.is_file() && a.len() <= LOOKED_THROUGH);
            let text = if is_small { std::fs::read(&path) } else { Ok(Vec::new()) };
            // What cannot be read cannot be committed either.
            if text.is_ok_and(|text| has_secret(&String::from_utf8_lossy(&text))) {
                return holds(&file.path);
            }
        }
        if known.is_empty() {
            return Ok(None);
        }
        let head = self.git(&["rev-parse", "--verify", "--quiet", "HEAD"], TO_READ).await?;
        let base = if head.is_good() { "HEAD" } else { NOTHING };
        let change = async |paths: &[&str]| {
            let mut words = vec!["diff", "--no-ext-diff", "--no-textconv", base, "--"];
            words.extend(paths);
            self.good(&words, TO_READ).await
        };
        // All of them at once, and one by one only to say which it is.
        if !has_secret(&change(&[]).await?) {
            return Ok(None);
        }
        for file in known {
            if has_secret(&change(&[&file.path]).await?) {
                return holds(&file.path);
            }
        }
        Ok(None)
    }

    async fn commit(&self, args: &Args) -> Done {
        let message = args
            .get("message")
            .and_then(Value::as_str)
            .map(trim)
            .unwrap_or_default();
        if message.is_empty() {
            return Err("Say the commit message.".into());
        }
        if length(message) > 500 {
            return Err("The commit message is longer than 500 characters.".into());
        }
        if has_secret(message) {
            return Err("The commit message holds what looks like a key or password.".into());
        }
        let paths = match args.get("paths") {
            Some(Value::Array(paths)) if !paths.is_empty() => Some(
                paths
                    .iter()
                    .map(|path| self.inside(Some(path)))
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            _ => None,
        };
        if let Some(problem) = self.problem(paths.as_deref()).await? {
            return Err(problem);
        }
        let mut add = vec!["add"];
        match &paths {
            Some(paths) => {
                add.push("--");
                add.extend(paths.iter().map(String::as_str));
            }
            None => add.push("-A"),
        }
        self.good(&add, TO_WRITE).await?;
        self.good(&["commit", "-m", message], TO_WRITE).await?;
        let last = self.good(&["log", "-1", "--format=%h%x09%s"], TO_READ).await?;
        let left = self.git(&["diff", "--cached", "--quiet"], TO_READ).await?;
        let (hash, subject) = last.trim().split_once('\t').unwrap_or((last.trim(), ""));
        let title = message.lines().next().unwrap_or_default();
        let check = if subject == title && left.is_good() {
            let evidence = format!("the last commit is {hash} with that message, and nothing is left staged");
            check(true, &evidence)
        } else {
            check(false, "the last commit is not the one made")
        };
        Ok(Report::default()
            .with("repo", self.path)
            .with("commit", hash)
            .with("did", format!("committed \"{}\" ({hash})", first(title, 80)))
            .with("check", check))
    }

    async fn branch(&self) -> Result<String, String> {
        let branch = self.good(&["rev-parse", "--abbrev-ref", "HEAD"], TO_READ).await?;
        Ok(branch.trim().to_owned())
    }

    async fn switch(&self, args: &Args) -> Done {
        let branch = args.get("branch").and_then(Value::as_str).map(trim).unwrap_or_default();
        if branch.is_empty() || branch.starts_with('-') {
            return Err("Say which branch.".into());
        }
        if !self
            .git(&["check-ref-format", "--branch", branch], TO_READ)
            .await?
            .is_good()
        {
            return Err(format!("\"{branch}\" is not a valid branch name."));
        }
        let is_new = args.get("create") == Some(&Value::Bool(true));
        let words: &[&str] = if is_new {
            &["switch", "-c", branch]
        } else {
            &["switch", branch]
        };
        self.good(words, TO_WRITE).await?;
        let now = self.branch().await.or_else(|why| {
            // A repository without a commit has a branch, and nothing on it yet.
            if is_new { Ok(branch.to_owned()) } else { Err(why) }
        })?;
        let did = if is_new {
            "created and switched to"
        } else {
            "switched to"
        };
        Ok(Report::default()
            .with("repo", self.path)
            .with("branch", branch)
            .with("did", format!("{did} {branch}"))
            .with("check", check(now == branch, &format!("the repository is on {now}"))))
    }

    async fn push(&self) -> Done {
        let branch = self.branch().await?;
        if branch == "HEAD" {
            return Err("The repository is not on a branch (detached HEAD).".into());
        }
        const UPSTREAM: [&str; 4] = ["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"];
        let upstream = self.git(&UPSTREAM, TO_READ).await?;
        let (target, words) = if upstream.is_good() {
            (upstream.out.trim().to_owned(), vec!["push"])
        } else {
            let remotes = self.good(&["remote"], TO_READ).await?;
            if !remotes.lines().any(|remote| remote.trim() == "origin") {
                return Err("The branch has no upstream and there is no \"origin\" remote.".into());
            }
            let words = vec!["push", "--set-upstream", "origin", &branch];
            (format!("origin/{branch}"), words)
        };
        self.good(&words, TO_PUSH).await?;
        let here = self.good(&["rev-parse", "HEAD"], TO_READ).await?;
        let there = self.git(&["rev-parse", "@{u}"], TO_READ).await?;
        let here = here.trim();
        let check = if there.is_good() && there.out.trim() == here {
            let hash = first(here, 7);
            check(true, &format!("{target} has the same commit as {branch} ({hash})"))
        } else {
            check(false, &format!("{target} does not have the pushed commit"))
        };
        Ok(Report::default()
            .with("repo", self.path)
            .with("branch", branch.as_str())
            .with("target", target.as_str())
            .with("did", format!("pushed {branch} to {target}"))
            .with("check", check))
    }
}

/// Where a push from this repository would go, for the guard's judgement. When
/// nobody can tell, the branch that needs the strongest yes.
pub fn push_target(repo: &str) -> String {
    let ask = |args: &[&str]| {
        let mut command = std::process::Command::new("git");
        command
            .args(["--no-pager", "-c", "core.fsmonitor=false", "-C", repo])
            .args(args)
            .env_clear()
            .envs(crate::run::environment())
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command.spawn().ok()?;
        let end = std::time::Instant::now() + TO_LOOK;
        while child.try_wait().ok()?.is_none() {
            if std::time::Instant::now() > end {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let ran = child.wait_with_output().ok().filter(|ran| ran.status.success())?;
        let text = String::from_utf8_lossy(&ran.stdout).trim().to_owned();
        Some(text).filter(|text| !text.is_empty())
    };
    ask(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"])
        .or_else(|| ask(&["rev-parse", "--abbrev-ref", "HEAD"]).map(|branch| format!("origin/{branch}")))
        .unwrap_or_else(|| "origin/main".into())
}

// ── The tools ────────────────────────────────────────────────────────────────

pub struct Git;
pub struct GitPush;

fn reading() -> Look {
    Look::Unverifiable("reading changes nothing".into())
}

fn told(action: &str, done: Done) -> String {
    let report = match done {
        Ok(report) => Report::good(action).and(report),
        Err(why) => Report::default()
            .with("success", false)
            .with("action", action)
            .with("error", why),
    };
    report.pretty()
}

impl Tool for Git {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let action = work.word("action").to_lowercase();
            let named = work.args.get("repo").and_then(Value::as_str);
            let repo = match work.guard().projects(|projects| projects.repo(named)) {
                Ok(repo) => repo,
                Err(why) => return Ok(told(&action, Err(why))),
            };
            let repo = Repo {
                path: &repo,
                stop: &work.stop,
            };
            let done = match action.as_str() {
                "status" => repo.status().await,
                "diff" => repo.diff(&work.args).await,
                "branches" => repo.branches().await,
                "log" => repo.log(&work.args).await,
                "commit" => repo.commit(&work.args).await,
                "switch" => repo.switch(&work.args).await,
                _ => Err(format!("Unknown git action \"{action}\".")),
            };
            Ok(told(&action, done))
        })
    }

    fn look<'a>(&'a self, _: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move { Some(Ok(looked(output).unwrap_or_else(reading))) })
    }

    fn needs(&self, args: &Args) -> Option<Duration> {
        let action = args.get("action").map(|action| said(Some(action)).to_lowercase());
        matches!(action.as_deref(), Some("commit" | "switch")).then_some(TO_WRITE + TO_READ)
    }
}

impl Tool for GitPush {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let named = work.args.get("repo").and_then(Value::as_str);
            let repo = match work.guard().projects(|projects| projects.repo(named)) {
                Ok(repo) => repo,
                Err(why) => return Ok(told("push", Err(why))),
            };
            let repo = Repo {
                path: &repo,
                stop: &work.stop,
            };
            Ok(told("push", repo.push().await))
        })
    }

    fn look<'a>(&'a self, _: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move { Some(Ok(looked(output).unwrap_or_else(reading))) })
    }

    fn needs(&self, _: &Args) -> Option<Duration> {
        Some(TO_PUSH + TO_READ)
    }
}

/// `git_overview`: how all repositories are, in short.
pub struct GitOverview {
    pub settings: Settings,
}

/// Repositories in each project folder, and one step below it.
fn repositories(roots: &[String]) -> Vec<String> {
    let is_repo = |path: &Path| path.join(".git").exists();
    let mut found: Vec<String> = Vec::new();
    for root in roots {
        let root = Path::new(root);
        if is_repo(root) {
            found.push(root.display().to_string());
        }
        let mut below: Vec<_> = std::fs::read_dir(root).into_iter().flatten().flatten().collect();
        below.sort_by_key(std::fs::DirEntry::file_name);
        for entry in below {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
            if is_folder && !name.starts_with('.') && name != "node_modules" && is_repo(&entry.path()) {
                found.push(entry.path().display().to_string());
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    found.retain(|path| seen.insert(path.clone()));
    found.truncate(MOST_REPOS);
    found
}

async fn overview(path: String, stop: Stop) -> Value {
    let ask = |args: &'static [&'static str]| {
        let (path, stop) = (path.clone(), stop.clone());
        async move { git(&path, args, TO_LOOK, &stop).await }
    };
    let (status, log, diff) = tokio::join!(
        ask(&["status", "--porcelain=v2", "-z", "--branch"]),
        ask(&["log", "-5", "--format=%h %s"]),
        ask(&["diff", "--stat", "--no-ext-diff", "--no-textconv"]),
    );
    let mut about = json!({"path": path});
    let status = match status {
        Ok(ran) if ran.is_good() => read_status(&ran.out),
        Ok(ran) => {
            about["error"] = ran.last_words().into();
            return jarvis_base::secrets::redact_value(about);
        }
        Err(why) => {
            about["error"] = why.into();
            return jarvis_base::secrets::redact_value(about);
        }
    };
    let is_new = |file: &&Changed| file.state == "untracked";
    let new = status.files.iter().filter(is_new).count();
    let files = status.files.iter().take(10);
    let files = files.map(|file| format!("{} {}", if is_new(&file) { "?" } else { "M" }, file.path));
    about["changed"] = (status.files.len() - new).into();
    about["untracked"] = new.into();
    about["files"] = files.collect::<Vec<_>>().into();
    if let Some(branch) = status.branch {
        about["branch"] = branch.into();
    }
    if let (Some(ahead), Some(behind)) = (status.ahead, status.behind) {
        about["ahead"] = ahead.into();
        about["behind"] = behind.into();
    }
    // Without a commit there is no log yet.
    let log = log.map(|ran| ran.out).unwrap_or_default();
    let commits: Vec<&str> = log.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    about["lastCommits"] = commits.into();
    let diff = diff.map(|ran| ran.out).unwrap_or_default();
    if let Some(sum) = diff.trim().lines().last().filter(|sum| sum.contains("changed")) {
        about["diffSummary"] = sum.trim().into();
    }
    jarvis_base::secrets::redact_value(about)
}

/// All at once.
async fn look_at(repos: Vec<String>, stop: &Stop) -> Vec<Value> {
    let looks = repos.into_iter().map(|repo| tokio::spawn(overview(repo, stop.clone())));
    let mut all = Vec::new();
    for look in looks.collect::<Vec<_>>() {
        all.extend(look.await.ok());
    }
    all
}

/// The projects in these folders, each as it stands.
pub(crate) async fn projects(roots: &[String], stop: &Stop) -> Vec<Value> {
    look_at(repositories(roots), stop).await
}

impl Tool for GitOverview {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let named = work.word("path");
            let repos = if named.is_empty() {
                let files = work.guard().files();
                repositories(&jarvis_guard::projects::roots(&files, &self.settings))
            } else {
                match work.guard().projects(|projects| projects.repo(Some(named))) {
                    Ok(repo) => vec![repo],
                    Err(why) => return Ok(format!("Error: git_overview refused - {why}")),
                }
            };
            if repos.is_empty() {
                return Ok("No git repository found in the project folders (JARVIS_PROJECT_DIRS).".into());
            }
            let all = look_at(repos, &work.stop).await;
            serde_json::to_string_pretty(&all).map_err(|e| e.to_string())
        })
    }
}
