//! A yes from the owner's phone: for the one question it was given for, from the
//! phone, the session and the user that asked, once, in time, and with the
//! owner's finger when it is dangerous. Every other way must fail.
//! The clock is the test's own, so nothing waits.

#[path = "recording/disk.rs"]
#[allow(dead_code, reason = "only the folders are needed here")]
mod disk;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use disk::{Furnished, folders};
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_guard::gate::{Decider, Front, Phoned};
use jarvis_guard::permit::{By, Permit};
use jarvis_guard::projects::Scripts;
use jarvis_guard::question::{About, Caller, Question, Source, Undo};
use jarvis_guard::risk::{Args, PageElement, Seen, WindowElement};
use jarvis_guard::{Call, Guard, No, Who};
use serde_json::{Value, json};
use tokio::time::sleep;

#[derive(Default)]
struct Room(Mutex<Vec<String>>);

impl Front for Room {
    fn show(&self, text: &str) {
        self.0.lock().unwrap().push(text.to_owned());
    }
    fn say(&self, text: &str) {
        panic!("a question of the phone is not said aloud at the PC: {text}");
    }
}

struct Nothing;

impl Seen for Nothing {
    fn page_element(&self, _: &str) -> Option<PageElement> {
        None
    }
    fn window_element(&self, _: &str) -> Option<WindowElement> {
        None
    }
    fn served(&self, _: u16) -> bool {
        false
    }
    fn is_own_server(&self, _: u64) -> bool {
        false
    }
    fn push_target(&self, _: &str) -> String {
        "origin/main".into()
    }
    fn scripts(&self, _: &str) -> Scripts {
        Scripts::new()
    }
    fn script_ran(&self, _: &str, _: &str) -> bool {
        false
    }
}

struct Pc {
    guard: Guard,
    data: std::path::PathBuf,
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

fn pc(name: &str, policy: &str) -> Pc {
    let data = std::env::temp_dir().join(format!("jarvis-from-phone-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let settings = Settings::of([("JARVIS_LEVEL2_POLICY", policy)]);
    let front = Arc::new(Room::default());
    let guard = Guard::new(folders(), Arc::new(Furnished), front, &data, &settings);
    guard.gate.has_phone(true);
    Pc { guard, data }
}

fn caller(phone: &str, session: &str, user: &str) -> Caller {
    Caller {
        phone: phone.into(),
        session: session.into(),
        user: user.into(),
    }
}

fn mine() -> Caller {
    caller("phone", "session", "owner")
}

fn who() -> Who {
    Who {
        request: Some("delete a.txt".into()),
        source: Some(Source::Phone),
        caller: Some(mine()),
        ..Who::default()
    }
}

fn args(value: &Value) -> Args {
    value.as_object().unwrap().clone()
}

fn file(name: &str) -> Args {
    args(&json!({"action": "delete", "path": format!(r"C:\Users\rec-owner\Desktop\{name}")}))
}

impl Pc {
    async fn wants(&self, tool: &str, args: &Args, risk: u8, who: &Who, stop: &Stop) -> Result<Permit, No> {
        let call = Call {
            tool,
            args,
            risk,
            floor: 0,
            effect: "it is done",
            undo: Undo::Unknown,
        };
        self.guard.permit(call, who, &Nothing, stop).await
    }

    /// The owner asks from the phone to delete this file; a second later, `then`.
    async fn asked(&self, args: Args, then: impl AsyncFnOnce(Question)) -> Result<Permit, No> {
        let (who, stop) = (who(), Stop::new());
        let (got, ()) = tokio::join!(self.wants("files", &args, 3, &who, &stop), async {
            sleep(Duration::from_secs(1)).await;
            then(self.guard.gate.asked().expect("JARVIS asks")).await;
        });
        got
    }

    fn says(&self, to: &Question, seal: &[u8], from: &Caller, words: &str, finger: bool) -> bool {
        let reply = Phoned {
            question: &to.id,
            seal,
            from,
            words,
            finger,
        };
        self.guard.gate.phoned(&reply).is_ok()
    }

    fn yes(&self, to: &Question) -> bool {
        self.says(to, &to.seal(), &mine(), "approve", true)
    }
}

#[tokio::test(start_paused = true)]
async fn a_yes_runs_this_one_call_and_no_other() {
    let pc = pc("one", "ask");
    let a = file("a.txt");
    let permit = async || pc.asked(a.clone(), async |q| assert!(pc.yes(&q))).await.unwrap();
    let last = async || {
        let permit = permit().await;
        let last = pc.guard.gate.decisions(1).pop().unwrap();
        (permit, last)
    };
    let (good, last) = last().await;
    assert_eq!((last.approved, last.by), (true, Decider::Phone));
    let run = good.open("files", &a).unwrap();
    assert_eq!(
        run.by(),
        &By::Answer {
            question: last.question
        }
    );
    // Any other argument, an argument more, or another tool.
    let mut more = a.clone();
    more.insert("force".into(), true.into());
    for (tool, other) in [
        ("files", file("b.txt")),
        ("files", more),
        ("files", Args::new()),
        ("control_file", a.clone()),
    ] {
        assert!(permit().await.open(tool, &other).is_err(), "{tool} {other:?}");
    }
    // The same once more is a new question.
    let again = pc.asked(a.clone(), async |q| {
        assert_ne!(
            Some(&q.id),
            pc.guard.gate.decisions(1).pop().map(|d| d.question).as_ref()
        );
        assert!(pc.says(&q, &q.seal(), &mine(), "no", false));
    });
    assert!(again.await.is_err());
}

#[tokio::test(start_paused = true)]
async fn a_yes_that_comes_too_late_or_twice_is_none() {
    let pc = pc("late", "ask");
    let a = file("a.txt");
    let mut old = None;
    let late = pc.asked(a.clone(), async |q| {
        sleep(Duration::from_secs(120)).await;
        assert!(!pc.yes(&q), "after two minutes");
        old = Some(q);
    });
    assert_eq!(late.await.unwrap_err().code(), "APPROVAL_DENIED");
    assert_eq!(pc.guard.gate.decisions(1)[0].by, Decider::Timeout);
    let old = old.unwrap();
    assert!(!pc.yes(&old), "nothing is asked");

    // The yes for the question before is no yes for the same question asked again.
    let mut used = None;
    let next = pc.asked(a.clone(), async |q| {
        assert!(!pc.yes(&old), "the one before");
        assert!(!pc.says(&q, &old.seal(), &mine(), "approve", true), "its seal");
        sleep(Duration::from_secs(100)).await;
        assert!(pc.yes(&q));
        assert!(!pc.yes(&q), "twice");
        used = Some(q);
    });
    assert!(next.await.is_ok());
    let used = used.unwrap();
    let third = pc.asked(a.clone(), async |q| {
        assert!(!pc.yes(&used), "used before");
        assert!(pc.says(&q, &q.seal(), &mine(), "no", false));
    });
    assert!(third.await.is_err());
}

#[tokio::test(start_paused = true)]
async fn another_phone_session_or_user_cannot_answer() {
    let pc = pc("other", "ask");
    let done = pc.asked(file("a.txt"), async |q| {
        for other in [
            caller("phone 2", "session", "owner"),
            caller("phone", "session 2", "owner"),
            caller("phone", "session", "guest"),
            caller("", "", ""),
            Caller::default(),
        ] {
            assert!(!pc.says(&q, &q.seal(), &other, "approve", true), "{other:?}");
            assert!(!pc.says(&q, &q.seal(), &other, "no", true), "{other:?}");
            assert!(pc.guard.gate.asked_of(&other).is_none(), "nor see it");
        }
        // It is still open for the one who asked.
        let (seen, left) = pc.guard.gate.asked_of(&mine()).unwrap();
        assert_eq!((seen.id.clone(), left / 1000), (q.id.clone(), 119));
        assert!(pc.yes(&q));
    });
    assert!(done.await.is_ok());
}

/// What the PC asks for itself, or for work in the background, is not the phone's.
#[tokio::test(start_paused = true)]
async fn a_question_of_the_pc_is_not_the_phones() {
    let pc = pc("pc", "ask");
    pc.guard.gate.has_console(true);
    for source in [Source::Cli, Source::Text, Source::Phone] {
        let who = Who {
            source: Some(source),
            caller: None,
            ..who()
        };
        let (stop, a) = (Stop::new(), file("a.txt"));
        let (got, ()) = tokio::join!(pc.wants("files", &a, 3, &who, &stop), async {
            sleep(Duration::from_secs(1)).await;
            let q = pc.guard.gate.asked().unwrap();
            assert!(pc.guard.gate.asked_of(&mine()).is_none());
            assert!(!pc.yes(&q) && !pc.says(&q, &q.seal(), &Caller::default(), "approve", true));
            assert!(pc.guard.gate.typed("no"));
        });
        assert!(got.is_err());
    }
}

/// Whatever is changed in a question, its seal is another one, and the yes counts for nothing.
#[tokio::test(start_paused = true)]
async fn the_seal_holds_everything_that_is_approved() {
    let about = |path: &str| {
        let args = args(&json!({"action": "modify", "path": path, "text": "one"}));
        Question::new(About {
            tool: Some("files"),
            action: Some("modify"),
            target: path,
            args: Some(&args),
            risk: 3,
            source: Source::Phone,
            caller: Some(mine()),
            ..About::default()
        })
    };
    let q = about("a.txt");
    assert_eq!(q.seal(), q.clone().seal());
    let mut others = vec![about("a.txt"), about("b.txt")];
    let changes: [fn(&mut Question); 10] = [
        |q| q.id.push('x'),
        |q| q.tool = Some("git".into()),
        |q| q.action.push('x'),
        |q| q.target.push('x'),
        |q| q.effect.push('x'),
        |q| q.risk = 2,
        |q| q.asked_at += 1,
        |q| q.caller.as_mut().unwrap().phone.push('x'),
        |q| q.caller.as_mut().unwrap().session.push('x'),
        |q| q.caller = None,
    ];
    for change in changes {
        let mut other = q.clone();
        change(&mut other);
        others.push(other);
    }
    for other in others {
        assert_ne!(q.seal(), other.seal(), "{other:?}");
    }

    // An argument that does not stand in the target counts, too; the phone is shown all of them.
    let pc = pc("seal", "ask");
    let write =
        |text: &str| args(&json!({"action": "modify", "path": r"C:\Users\rec-owner\Desktop\a.txt", "text": text}));
    let mut first = None;
    let one = pc.asked(write("one"), async |q| {
        assert!(
            q.details.as_ref().unwrap().contains(r#""text":"one""#),
            "{:?}",
            q.details
        );
        assert!(pc.says(&q, &q.seal(), &mine(), "no", false));
        first = Some(q);
    });
    assert!(one.await.is_err());
    let first = first.unwrap();
    let two = pc.asked(write("two"), async |q| {
        assert_eq!(q.target, first.target);
        // As if the same number was given to a question with other arguments.
        assert!(!pc.says(&q, &first.seal(), &mine(), "approve", true));
        assert!(!pc.says(&q, &[0; 32], &mine(), "approve", true) && !pc.says(&q, &[], &mine(), "approve", true));
        assert!(pc.says(&q, &q.seal(), &mine(), "no", false));
    });
    assert!(two.await.is_err());
}

#[tokio::test(start_paused = true)]
async fn a_dangerous_yes_needs_the_finger_and_a_critical_one_its_code_too() {
    let pc = pc("finger", "ask");
    let gate = &pc.guard.gate;
    let ask = async |risk: u8, then: &dyn Fn(&Question)| {
        let q = Question::new(About {
            tool: Some("control_system"),
            action: Some("shell"),
            risk,
            source: Source::Phone,
            caller: Some(mine()),
            ..About::default()
        });
        let stop = Stop::new();
        let (decided, ()) = tokio::join!(gate.ask(q, &stop), async {
            sleep(Duration::from_secs(1)).await;
            then(&gate.asked().unwrap());
        });
        decided.approved
    };
    let says = |q: &Question, words: &str, finger| pc.says(q, &q.seal(), &mine(), words, finger);
    assert!(ask(2, &|q| assert!(says(q, "approve", false))).await);
    for risk in [3, 4] {
        let with_finger = |q: &Question| {
            let words = q.code().map_or("approve".to_owned(), |code| format!("approve {code}"));
            assert!(!says(q, &words, false), "no finger");
            assert!(gate.asked().is_some(), "it waits for the finger");
            assert!(says(q, &words, true));
        };
        assert!(ask(risk, &with_finger).await);
    }
    // The finger alone is not enough for a critical one, and a wrong code is a no.
    assert!(!ask(4, &|q| assert!(says(q, "approve", true))).await);
    assert!(!ask(4, &|q| assert!(says(q, "approve 0000", true))).await);
    for word in ["no", "", "approve it all", "ok"] {
        assert!(!ask(3, &|q| assert!(says(q, word, true))).await, "{word}");
    }
}

#[tokio::test(start_paused = true)]
async fn without_the_owners_setting_the_phone_answers_nothing() {
    let pc = pc("off", "ask");
    pc.guard.gate.has_phone(false);
    // Nobody can answer: a no at once.
    let (who, stop) = (who(), Stop::new());
    let no = pc.wants("files", &file("a.txt"), 3, &who, &stop).await;
    assert_eq!(no.unwrap_err().code(), "APPROVAL_DENIED");
    assert_eq!(pc.guard.gate.decisions(1)[0].by, Decider::Unavailable);
    pc.guard.gate.has_console(true);
    let at_the_pc = pc.asked(file("a.txt"), async |q| {
        assert!(!pc.yes(&q) && pc.guard.gate.asked_of(&mine()).is_none());
        assert!(pc.guard.gate.typed("no"));
    });
    assert!(at_the_pc.await.is_err());
}

/// Full control mode is a yes for many calls. It is given at the PC, and it counts there.
#[tokio::test(start_paused = true)]
async fn one_yes_never_becomes_a_lasting_one() {
    let pc = pc("lasting", "ask");
    let stop = Stop::new();
    for action in [None, Some("enable"), Some("renew"), Some("ENABLE "), Some("something")] {
        let mut mode = args(&json!({"durationMinutes": 30}));
        if let Some(action) = action {
            mode.insert("action".into(), action.into());
        }
        let no = pc.wants("enable_full_control_session", &mode, 3, &who(), &stop).await;
        assert_eq!(no.unwrap_err().code(), "PERMISSION_DENIED", "{action:?}");
    }
    assert!(!pc.guard.session.is_on());

    // Switched on at the PC: the PC is not asked for an everyday change, and the phone is.
    pc.guard.gate.has_console(true);
    let mode = args(&json!({"durationMinutes": 30}));
    let at_the_pc = Who {
        source: Some(Source::Cli),
        caller: None,
        ..who()
    };
    let (permit, ()) = tokio::join!(
        pc.wants("enable_full_control_session", &mode, 3, &at_the_pc, &stop),
        async {
            sleep(Duration::from_secs(1)).await;
            assert!(pc.guard.gate.typed("approve"));
        }
    );
    let run = permit.unwrap().open("enable_full_control_session", &mode).unwrap();
    pc.guard.session.switch_on(&run, 30.0, "cli").unwrap();
    assert!(pc.guard.session.is_on());
    let write = args(&json!({"action": "create", "path": r"C:\Users\rec-owner\Desktop\new.md"}));
    assert!(pc.wants("files", &write, 2, &at_the_pc, &stop).await.is_ok());
    let who = who();
    let (got, ()) = tokio::join!(pc.wants("files", &write, 2, &who, &stop), async {
        sleep(Duration::from_secs(1)).await;
        let q = pc.guard.gate.asked().expect("the phone is asked all the same");
        assert!(pc.says(&q, &q.seal(), &mine(), "approve", false));
    });
    assert!(got.is_ok());
    // To look at it, and to end it, is always allowed.
    for action in ["status", "disable"] {
        let end = args(&json!({"action": action}));
        let got = pc.wants("enable_full_control_session", &end, 1, &who, &stop).await;
        assert!(got.is_ok(), "{action}: {got:?}");
    }
}

/// What is refused at the PC is refused on the phone, and no yes helps.
#[tokio::test(start_paused = true)]
async fn what_the_pc_refuses_the_phone_is_refused() {
    let pc = pc("refused", "ask");
    let stop = Stop::new();
    for path in [
        r"C:\Windows\System32\drivers\etc\hosts",
        r"C:\Users\rec-owner\.ssh\id_rsa",
    ] {
        let args = args(&json!({"action": "modify", "path": path, "text": "x"}));
        let at_the_pc = Who {
            source: Some(Source::Cli),
            caller: None,
            ..who()
        };
        let codes = [
            pc.wants("files", &args, 2, &who(), &stop).await.unwrap_err().code(),
            pc.wants("files", &args, 2, &at_the_pc, &stop).await.unwrap_err().code(),
        ];
        assert_eq!(codes, ["RISK_REFUSED"; 2], "{path}");
    }
}
