//! The camera (`core/tools/cameraTool.ts`, `photoTool.ts`, `faceTool.ts`): one
//! look, one photo, the owner's face. The camera is on only while the program
//! `jarvis-camera` runs, and it is started only for the owner's own words: not
//! for an agent, a goal or a repair. A picture is never logged, kept here or
//! told to a model that plans.

pub mod online;
pub mod say;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use jarvis_base::hits;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use jarvis_core::words::camera::{Face, Look as Wanted, asks_for_photo, face, look};
use jarvis_guard::Who;
use jarvis_guard::question::{About, Question, Undo};
use jarvis_guard::risk::Args;
use jarvis_models::talk::Later;
use jarvis_tools::{Look, Tool, Work};
use serde_json::{Value, json};

use crate::looks::ask;
use crate::report::Report;
use crate::run::Program;
use crate::steer::{Desktop, apps};
use online::{Named, Online, called};
use say::{TOO_DARK, Thing};

/// What the camera program is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    /// What is there, without a picture.
    Look,
    /// With the picture, for a question that may go online.
    See,
    Photo,
    Learn,
    Who,
    Forget,
}

impl Word {
    pub fn name(self) -> &'static str {
        match self {
            Self::Look => "look",
            Self::See => "see",
            Self::Photo => "photo",
            Self::Learn => "learn",
            Self::Who => "who",
            Self::Forget => "forget",
        }
    }

    /// It ends by itself after 15 seconds, and after 30 when it learns. This is for one that does not.
    pub fn limit(self) -> Duration {
        Duration::from_secs(if self == Self::Learn { 33 } else { 18 })
    }
}

/// Why the program gave no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Stopped,
    TooLong,
    Broken,
}

/// The camera program. The tests put one in its place that turns nothing on.
pub trait Camera: Send + Sync {
    fn is_there(&self) -> bool;
    /// What it wrote.
    fn run<'a>(&'a self, word: Word, stop: &'a Stop) -> Later<'a, Result<String, Ended>>;
}

/// `jarvis-camera.exe` in JARVIS's folder.
pub struct ThisCamera {
    jarvis: PathBuf,
}

impl ThisCamera {
    pub fn new(jarvis: &Path) -> Self {
        Self {
            jarvis: jarvis.to_owned(),
        }
    }

    /// The one put there for the owner first, then the one built here.
    fn program(&self) -> Option<PathBuf> {
        let built = self.jarvis.join("interface").join("dist");
        let places = [
            built.join("jarvis-camera.exe"),
            built.join("release").join("jarvis-camera.exe"),
        ];
        places.into_iter().find(|file| file.is_file())
    }
}

impl Camera for ThisCamera {
    fn is_there(&self) -> bool {
        self.program().is_some()
    }

    fn run<'a>(&'a self, word: Word, stop: &'a Stop) -> Later<'a, Result<String, Ended>> {
        Box::pin(async move {
            let program = self.program().ok_or(Ended::Broken)?;
            let begun = Instant::now();
            let limit = word.limit();
            let run = Program {
                name: &program.to_string_lossy(),
                args: &[word.name()],
                folder: Some(&self.jarvis),
                with: &[],
                limit,
            };
            match run.run(stop).await {
                Ok(ran) => Ok(ran.out),
                Err(_) if stop.is_stopped() => Err(Ended::Stopped),
                Err(_) if begun.elapsed() >= limit => Err(Ended::TooLong),
                Err(why) => {
                    tracing::warn!("the camera program: {why}");
                    Err(Ended::Broken)
                }
            }
        })
    }
}

/// Said aloud while a tool goes on.
pub type Say = Arc<dyn Fn(&str) + Send + Sync>;

/// `is_broken`: the camera or its program failed. Otherwise the owner can put it
/// right, and saying so is the answer.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Problem {
    said: String,
    is_broken: bool,
    /// The program is from before this was made.
    is_old: bool,
}

const DID_NOT_WORK: &str = "The camera did not work, sir.";
const TOO_LONG: &str = "The camera took too long, sir, so I turned it off.";

fn broken(said: &str) -> Problem {
    Problem {
        said: said.to_owned(),
        is_broken: true,
        is_old: false,
    }
}

fn for_the_owner(said: &str) -> Problem {
    Problem {
        is_broken: false,
        ..broken(said)
    }
}

/// What the owner can put right.
fn reason(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "in_use" => {
            "Another program is using the camera, sir, or my own camera screen is on. Close it and ask me again."
        }
        "no_camera" => "Windows finds no camera, sir.",
        "not_allowed" => {
            "Windows does not let programs use the camera, sir. Allow desktop apps in Settings, Privacy, Camera."
        }
        _ => return None,
    })
}

/// One look. The picture is there only for a question that may go online.
#[derive(Clone)]
struct Seen {
    dark: bool,
    things: Vec<Thing>,
    jpeg: Option<String>,
}

fn read_look(answer: &Value) -> Option<Result<Seen, Problem>> {
    if answer["answer"] != "seen" {
        return None;
    }
    let things: Vec<Thing> = serde_json::from_value(answer["things"].clone()).ok()?;
    if !things.iter().all(Thing::is_right) {
        return None;
    }
    let jpeg = answer["jpeg"].as_str().filter(|text| hits!("^[A-Za-z0-9+/]+=*$", text));
    Some(Ok(Seen {
        dark: answer["dark"] == true,
        things,
        jpeg: jpeg.map(str::to_owned),
    }))
}

/// One look for all who ask while the camera is on.
#[derive(Default)]
struct Shared {
    /// Who else waits for the camera. What was seen is kept only for them.
    waiting: usize,
    seen: Option<(Instant, bool, Result<Seen, Problem>)>,
}

/// What the camera tools share.
pub struct Eyes {
    pub camera: Arc<dyn Camera>,
    pub desktop: Arc<dyn Desktop>,
    pub online: Online,
    pub say: Say,
    /// The voice needs about this long to begin.
    pub to_begin: Duration,
    /// What the program keeps of the owner's face. JARVIS never reads what is in it.
    face: Option<PathBuf>,
    is_on: bool,
    /// The camera is one: the next one waits.
    turn: tokio::sync::Mutex<()>,
    shared: Mutex<Shared>,
    /// The last request for which the camera broke. It is not tried again for the same one.
    broke: Mutex<Option<(String, Problem)>>,
}

impl Eyes {
    pub fn new(
        camera: Arc<dyn Camera>,
        desktop: Arc<dyn Desktop>,
        online: Online,
        say: Say,
        settings: &Settings,
    ) -> Self {
        let face = settings.text("LOCALAPPDATA").map(|folder| {
            let folder = Path::new(folder).join("JARVIS");
            folder.join("owner-face.bin")
        });
        Self {
            camera,
            desktop,
            online,
            say,
            to_begin: Duration::from_secs(3),
            face,
            is_on: settings.not_off("JARVIS_CAMERA"),
            turn: tokio::sync::Mutex::default(),
            shared: Mutex::default(),
            broke: Mutex::default(),
        }
    }

    /// Whether a face is learned.
    pub fn knows_a_face(&self) -> bool {
        self.face.as_ref().is_some_and(|file| file.exists())
    }

    /// Why the camera cannot be used at all. `needs_it`: not for work of its program without the camera.
    fn not_now(&self, needs_it: bool) -> Option<&'static str> {
        if needs_it && !self.is_on {
            Some("My camera is switched off, sir (JARVIS_CAMERA=off in .env).")
        } else if self.camera.is_there() {
            None
        } else {
            Some("My camera program is not on this PC, sir: interface\\dist\\jarvis-camera.exe is missing.")
        }
    }

    /// Whether Windows' own Camera app is open: it keeps the camera for itself.
    async fn app_has_it(&self) -> bool {
        let open = ask(&self.desktop, |desktop| desktop.windows()).await;
        open.is_ok_and(|open| apps::matching("camera", &open).0 != apps::By::Nothing)
    }

    /// Asks the program once. When it breaks, it is not tried again for the same request.
    async fn asks<T>(
        &self,
        word: Word,
        work: &Work,
        read: impl Fn(&Value) -> Option<Result<T, Problem>>,
    ) -> Result<T, Problem> {
        let who = &work.who;
        let request = who.trace.clone().or_else(|| who.request.clone()).unwrap_or_default();
        {
            let broke = self.broke.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((_, problem)) = broke.as_ref().filter(|(for_this, _)| *for_this == request) {
                return Err(problem.clone());
            }
        }
        let got = self.once(word, &work.stop, read).await;
        let problem = got.as_ref().err().filter(|problem| problem.is_broken);
        *self.broke.lock().unwrap_or_else(PoisonError::into_inner) = problem.map(|problem| (request, problem.clone()));
        got
    }

    async fn once<T>(
        &self,
        word: Word,
        stop: &Stop,
        read: impl Fn(&Value) -> Option<Result<T, Problem>>,
    ) -> Result<T, Problem> {
        let out = self.camera.run(word, stop).await.map_err(|ended| match ended {
            Ended::Stopped => for_the_owner("I stopped, sir. The camera is off."),
            Ended::TooLong => broken(TOO_LONG),
            Ended::Broken => broken(DID_NOT_WORK),
        })?;
        // It explains itself when it does not know the word.
        if hits!(r"^jarvis-camera check\b", out.trim()) {
            return Err(Problem {
                is_old: true,
                ..for_the_owner("My camera program is older than this, sir. It needs its update first.")
            });
        }
        let line = out.trim().lines().next_back().unwrap_or_default();
        let answer: Value = serde_json::from_str(line).unwrap_or_default();
        match read(&answer) {
            Some(Ok(got)) => Ok(got),
            _ if answer["answer"] != "problem" => Err(broken(DID_NOT_WORK)),
            told => {
                let kind = answer["kind"].as_str().unwrap_or_default();
                // The program's own words, for finding out why; what JARVIS says is chosen here.
                let why = answer["why"].as_str().unwrap_or_default();
                tracing::info!("the camera, {}: {}: {}", word.name(), first(kind, 40), first(why, 200));
                if let Some(Err(problem)) = told {
                    return Err(problem);
                }
                if kind == "in_use" && self.app_has_it().await {
                    return Err(for_the_owner(
                        "The Camera app is using the camera, sir. Say \"close the camera\", then ask me again.",
                    ));
                }
                Err(match reason(kind) {
                    Some(said) => for_the_owner(said),
                    None => broken(if kind == "slow" { TOO_LONG } else { DID_NOT_WORK }),
                })
            }
        }
    }

    /// One look at a time. A second question while the camera is on gets the same look.
    async fn sees(&self, with_picture: bool, work: &Work) -> Result<Seen, Problem> {
        let asked = Instant::now();
        let shared = || self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        shared().waiting += 1;
        let _turn = self.turn.lock().await;
        let known = {
            let mut shared = shared();
            shared.waiting -= 1;
            let of_now = |(at, picture, _): &&(Instant, bool, _)| *at >= asked && (*picture || !with_picture);
            let known = shared.seen.as_ref().filter(of_now).map(|(_, _, seen)| seen.clone());
            if shared.waiting == 0 {
                shared.seen = None;
            }
            known
        };
        if let Some(seen) = known {
            return seen;
        }
        let mut seen = self.looks(with_picture, work).await;
        let mut shared = shared();
        shared.seen = (shared.waiting > 0).then(|| (Instant::now(), with_picture, seen.clone()));
        if !with_picture && let Ok(seen) = &mut seen {
            seen.jpeg = None;
        }
        seen
    }

    async fn looks(&self, with_picture: bool, work: &Work) -> Result<Seen, Problem> {
        if with_picture {
            match self.asks(Word::See, work, read_look).await {
                // A program from before this gives no picture, and turns nothing on: then the look alone.
                Err(problem) if problem.is_old => {}
                seen => return seen,
            }
        }
        self.asks(Word::Look, work, read_look).await
    }
}

/// The owner's yes to one thing about the camera. No rule and no yes to the call answers it.
async fn may(work: &Work, tool: &str, action: &str, about: About<'_>) -> bool {
    let question = Question::new(About {
        tool: Some(tool),
        action: Some(action),
        request: work.who.request.as_deref().unwrap_or_default(),
        risk: 2,
        source: work.who.source.unwrap_or_default(),
        ..about
    });
    work.ask(question).await.approved
}

/// The owner's own words, when it is they who ask: no agent, no goal, no repair.
fn own_words(who: &Who) -> Option<&str> {
    let request = who.request.as_deref().filter(|request| !request.is_empty())?;
    (who.agent.is_none() && who.goal.is_none() && who.repairs.is_none()).then_some(request)
}

fn is_taken(output: &str, name: &str) -> bool {
    let report: Value = serde_json::from_str(output).unwrap_or_default();
    report[name] == true
}

/// Asked once: a second try is the owner's to ask for. Its question does not count against the time.
const TO_LOOK: Duration = Duration::from_secs(50);

/// `look_through_camera`
pub struct LookTool(pub Arc<Eyes>);

fn named(named: &Named, here: &str) -> String {
    let by = &named.by;
    if named.name.is_empty() {
        let too = if here.contains("looks like") {
            format!(" {here}")
        } else {
            String::new()
        };
        return format!("{by} sees nothing held up to the camera, sir.{too}");
    }
    let detail = match named.detail.as_str() {
        "" => String::new(),
        detail if detail.ends_with(['.', '!', '?', '…']) => format!(" {detail}"),
        detail => format!(" {detail}."),
    };
    let is = if named.sure { "That is" } else { "That may be" };
    format!("{is} {}, sir.{detail} {by} told me.", named.name)
}

impl LookTool {
    async fn look(&self, work: &Work) -> Report {
        let eyes = &self.0;
        let Some(wanted) = own_words(&work.who).and_then(look) else {
            return Report::bad("I look through the camera only when you ask me to, sir.");
        };
        // The owner's question is answered with the reason; nothing failed.
        let not_now = |said: &str| {
            Report::default()
                .with("success", true)
                .with("looked", false)
                .with("message", said)
        };
        if let Some(why) = eyes.not_now(true) {
            return not_now(why);
        }
        let online = if wanted == Wanted::Held {
            eyes.online.models()
        } else {
            Vec::new()
        };
        let seen = match eyes.sees(!online.is_empty(), work).await {
            Ok(seen) => seen,
            Err(problem) if problem.is_broken => return Report::bad(&problem.said),
            Err(problem) => return not_now(&problem.said),
        };
        let here = say::look(&seen.things, seen.dark, &wanted);
        let mut message = here.clone();
        let mut helped = None;
        if let Some(jpeg) = seen.jpeg.as_ref().filter(|_| !seen.dark && !online.is_empty())
            && Self::sends(work, &online).await
        {
            match eyes.online.name(jpeg, &work.stop).await {
                Ok(thing) => {
                    message = named(&thing, &here);
                    helped = Some(thing);
                }
                Err(trouble) => message = format!("{} {here}", trouble.said()),
            }
        }
        let things = seen.things.iter().map(|thing| {
            #[allow(clippy::cast_possible_truncation)]
            let sure = (thing.sure * 100.0).round() as i64;
            let mut one = json!({"name": thing.name, "sure": sure, "where": thing.side()});
            if thing.name == "person" {
                one["distance"] = thing.distance().into();
            }
            one
        });
        let mut report = Report::default()
            .with("success", true)
            .with("looked", true)
            .with("message", message);
        if let Some(thing) = helped {
            let thing = json!({"name": thing.name, "detail": thing.detail, "sure": thing.sure, "by": thing.by});
            report = report.with("online", thing);
        }
        report.with("things", things.collect::<Vec<Value>>())
    }

    /// The owner's yes to sending this one picture. A picture that is sent cannot be taken back.
    async fn sends(work: &Work, models: &[String]) -> bool {
        let names: Vec<String> = models.iter().map(|model| called(model)).collect();
        let target = format!("the internet, to {}", names.join(" or "));
        let effect = "An online model names what you hold. Only this picture is sent. After a no I answer with the \
                      model on this PC.";
        let about = About {
            title: Some("Send this one picture"),
            target: &target,
            effect,
            undo: Undo::No,
            ..About::default()
        };
        may(work, "look_through_camera", "send", about).await
    }
}

impl Tool for LookTool {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move { Ok(self.look(&work).await.line()) })
    }

    fn look<'a>(&'a self, _: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let evidence = if is_taken(output, "looked") {
                "the camera program has ended, so the camera is off"
            } else {
                "nothing was looked at"
            };
            Some(Ok(Look::Verified(evidence.into())))
        })
    }

    fn needs(&self, _: &Args) -> Option<Duration> {
        Some(TO_LOOK)
    }
}

/// `take_photo`
pub struct PhotoTool(pub Arc<Eyes>);

fn read_photo(answer: &Value) -> Option<Result<(String, bool), Problem>> {
    let kind = answer["kind"].as_str().unwrap_or_default();
    match answer["answer"].as_str()? {
        "saved" => {
            let file = answer["file"].as_str().filter(|file| file.ends_with(".jpg"))?;
            Some(Ok((file.to_owned(), answer["dark"] == true)))
        }
        "problem" => Some(Err(for_the_owner(match kind {
            "no_folder" => "Windows names no Pictures folder, sir, so I took no picture.",
            "not_saved" => "I could not save the picture, sir. Is the disk full, or the Pictures folder locked?",
            _ => return None,
        }))),
        _ => None,
    }
}

impl PhotoTool {
    async fn take(&self, work: &Work) -> Report {
        if !own_words(&work.who).is_some_and(asks_for_photo) {
            return Report::bad("I take a picture only when you ask me to, sir.");
        }
        let not_now = |said: &str| {
            Report::default()
                .with("success", true)
                .with("taken", false)
                .with("message", said)
        };
        if let Some(why) = self.0.not_now(true) {
            return not_now(why);
        }
        let _turn = self.0.turn.lock().await;
        match self.0.asks(Word::Photo, work, read_photo).await {
            Err(problem) if problem.is_broken => Report::bad(&problem.said),
            Err(problem) => not_now(&problem.said),
            Ok((file, dark)) => {
                let dark = if dark {
                    " It is nearly black, though. Is something in front of the camera?"
                } else {
                    ""
                };
                let said = format!("I took your picture, sir. It is in your Pictures folder, under JARVIS.{dark}");
                Report::default()
                    .with("success", true)
                    .with("taken", true)
                    .with("message", said)
                    .with("file", file)
            }
        }
    }
}

impl Tool for PhotoTool {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move { Ok(self.take(&work).await.line()) })
    }

    fn look<'a>(&'a self, _: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let report: Value = serde_json::from_str(output).unwrap_or_default();
            if report["taken"] == false {
                return Some(Ok(Look::Verified("no picture was taken".into())));
            }
            let file = report["file"].as_str().unwrap_or_default();
            let size = tokio::fs::metadata(file).await.map_or(0, |about| about.len());
            Some(Ok(if size > 0 {
                let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
                let kb = size.div_ceil(1024);
                Look::Verified(format!("the photo {name} is on the disk, {kb} KB"))
            } else {
                Look::Failed("the photo is not on the disk".into())
            }))
        })
    }
}

/// `owner_face`: it names nobody else, and never approves anything.
pub struct FaceTool(pub Arc<Eyes>);

fn face_problem(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "not_learned" => "I do not know your face yet, sir. Say \"learn my face\" when you sit in front of the camera.",
        "unreadable" => {
            "I cannot open what I learned of your face, sir. The file is damaged, or it belongs to another Windows \
             account. Say \"learn my face\" again."
        }
        "no_face" => {
            "I did not see your face clearly enough, sir, so I learned nothing. Look at the camera with light on your \
             face, and ask me again."
        }
        "two_faces" => {
            "I saw more than one face, sir, so I learned nothing. Ask me again when you are alone in front of the \
             camera."
        }
        "too_far" => "You are too far from the camera, sir, so I learned nothing. Come closer and ask me again.",
        "dark" => "It is too dark, sir, so I learned nothing. Is something in front of the camera?",
        "not_one_person" => {
            "The faces I saw were not alike enough, sir, so I learned nothing. Turn your head only a little, and ask \
             me again."
        }
        "not_saved" => "I could not save your face, sir, so I do not know it. Is the disk full?",
        "not_deleted" => {
            "I could not delete your face, sir. It is still there. Ask me again after a restart of the PC."
        }
        "no_folder" => "Windows names no folder for it, sir, so I learned nothing.",
        _ => return None,
    })
}

struct Known {
    said: String,
    /// How many faces, whether one is the owner's, and how like it is.
    who: Option<(u64, String, f64)>,
}

fn who_is_there(dark: bool, faces: u64, owner: &str) -> String {
    match (dark, faces, owner) {
        (true, ..) => TOO_DARK.into(),
        (_, 0, _) => "I see no face, sir. Look at the camera and ask me again.".into(),
        (_, 1, "yes") => "It is you, sir.".into(),
        (_, 2, "yes") => "It is you, sir, and somebody I do not know.".into(),
        (_, _, "yes") => "It is you, sir, and other people I do not know.".into(),
        (_, _, "unsure") => {
            "It may be you, sir, but I am not sure. Look straight at the camera, with light on your face.".into()
        }
        (_, 1, _) => "I see somebody I do not know, sir.".into(),
        _ => "I see more than one person, sir, and I know none of them.".into(),
    }
}

/// The answer to what was asked. "learned" is none to "who is it?".
fn read_face(wanted: Face, answer: &Value) -> Option<Result<Known, Problem>> {
    let said = |said: String| Some(Ok(Known { said, who: None }));
    match (wanted, answer["answer"].as_str()?) {
        (Face::Learn, "learned") => {
            let now = if answer["again"] == true { "anew" } else { "now" };
            said(format!(
                "I know your face {now}, sir. I kept only numbers, on this PC, and no picture. It never unlocks \
                 anything, because a photo of you could fool me."
            ))
        }
        (Face::Forget, "forgotten") => said(if answer["had"] == true {
            "I forgot your face, sir. What I had kept is deleted.".into()
        } else {
            "I had not learned your face, sir. There is nothing to forget.".into()
        }),
        (Face::Who, "who") => {
            let faces = answer["faces"].as_f64().filter(|n| n.fract() == 0.0 && *n >= 0.0)?;
            let like = answer["like"].as_f64().filter(|like| (0.0..=1.001).contains(like))?;
            let owner = answer["owner"]
                .as_str()
                .filter(|owner| matches!(*owner, "yes" | "unsure" | "no"))?;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let faces = faces as u64;
            Some(Ok(Known {
                said: who_is_there(answer["dark"] == true, faces, owner),
                who: Some((faces, owner.to_owned(), (like * 100.0).round() / 100.0)),
            }))
        }
        (_, "problem") => Some(Err(for_the_owner(face_problem(answer["kind"].as_str()?)?))),
        _ => None,
    }
}

const LOOK_NOW: &str = "Look at the camera now, sir, and turn your head slowly to both sides until I speak again.";

impl FaceTool {
    async fn does(&self, work: &Work) -> Report {
        let eyes = &self.0;
        let wanted = own_words(&work.who).and_then(|request| face(request, eyes.knows_a_face()));
        let Some(wanted) = wanted else {
            return Report::bad("I look at your face only when you ask me to, sir.");
        };
        let says = |said: &str| Report::default().with("success", true).with("message", said);
        if let Some(why) = eyes.not_now(wanted != Face::Forget) {
            return says(why);
        }
        if wanted == Face::Learn {
            let target = if eyes.knows_a_face() {
                "this PC only, in place of the face I know now"
            } else {
                "this PC only"
            };
            let effect = "The camera is on for about ten seconds: look at it and turn your head slowly a little to \
                          both sides. I keep numbers and no picture.";
            let about = About {
                title: Some("Learn your face"),
                target,
                effect,
                undo: Undo::Yes,
                ..About::default()
            };
            if !may(work, "owner_face", "save", about).await {
                return says("Then I do not learn your face, sir.");
            }
            (eyes.say)(LOOK_NOW);
            tokio::time::sleep(eyes.to_begin).await;
        }
        let (word, did) = match wanted {
            Face::Learn => (Word::Learn, "learn"),
            Face::Who => (Word::Who, "who"),
            Face::Forget => (Word::Forget, "forget"),
        };
        let _turn = eyes.turn.lock().await;
        match eyes.asks(word, work, |answer| read_face(wanted, answer)).await {
            Err(problem) if problem.is_broken => Report::bad(&problem.said),
            Err(problem) => says(&problem.said),
            Ok(known) => {
                let report = says(&known.said).with("did", did);
                match known.who {
                    None => report,
                    Some((faces, owner, like)) => report.with("faces", faces).with("owner", owner).with("like", like),
                }
            }
        }
    }
}

impl Tool for FaceTool {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move { Ok(self.does(&work).await.line()) })
    }

    fn look<'a>(&'a self, _: &'a Args, output: &'a str) -> Later<'a, Option<Result<Look, String>>> {
        Box::pin(async move {
            let report: Value = serde_json::from_str(output).unwrap_or_default();
            let did = report["did"].as_str();
            let Some(learned) = did.filter(|did| *did != "who").map(|did| did == "learn") else {
                let evidence = if did.is_some() {
                    "the camera program has ended, so the camera is off"
                } else {
                    "nothing was learned or forgotten"
                };
                return Some(Ok(Look::Verified(evidence.into())));
            };
            let known = self.0.knows_a_face();
            let evidence = if known {
                "a learned face is on this PC"
            } else {
                "no learned face is on this PC"
            };
            Some(Ok(if known == learned {
                Look::Verified(evidence.into())
            } else {
                Look::Failed(evidence.into())
            }))
        })
    }

    fn needs(&self, _: &Args) -> Option<Duration> {
        Some(TO_LOOK)
    }
}
