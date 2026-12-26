use std::time::Duration;

use jarvis_interface::energy::CoreState;
use jarvis_interface::live::{Alert, Approval, Live, Outcome};

fn live(state: &str) -> Live {
    Live {
        v: 1,
        state: state.into(),
        ..Live::default()
    }
}
const NOW: Duration = Duration::ZERO;

#[test]
fn an_answer_from_jarvis_is_read() {
    let text = r#"{"v":1,"boot":"b","rev":7,"state":"PLANNING","speaking":false,"approval":{"id":"a1","action":"End process",
        "target":"notepad.exe","why":"w","effect":"e","risk":3,"reversible":"no","source":"voice","needsCode":true,"ageMs":12},
        "outcome":{"status":"failed","agoMs":900},"alert":null,"somethingNew":1}"#;
    let l: Live = serde_json::from_str(text).unwrap();
    assert_eq!((l.rev, l.state.as_str()), (7, "PLANNING"));
    let a = l.approval.unwrap();
    assert!(a.needs_code && a.risk == 3 && a.id == "a1");
    assert_eq!(l.outcome.unwrap().ago_ms, 900);
}

#[test]
fn every_state_of_jarvis_has_its_look() {
    for (jarvis, look) in [
        ("IDLE", CoreState::Ready),
        ("LISTENING", CoreState::Listening),
        ("PROCESSING_STT", CoreState::Understanding),
        ("PLANNING", CoreState::Thinking),
        ("EXECUTING", CoreState::Working),
        ("OBSERVING", CoreState::Working),
        ("REFLECTING", CoreState::Checking),
        ("REPAIRING", CoreState::Fixing),
        ("SPEAKING", CoreState::Speaking),
        ("INTERRUPTED", CoreState::Stopped),
    ] {
        assert_eq!(live(jarvis).shown(NOW).state, look, "{jarvis}");
    }
}

#[test]
fn an_unknown_state_is_named_and_not_guessed() {
    let shown = live("DREAMING").shown(NOW);
    assert_eq!(shown.state, CoreState::Warning);
    assert!(shown.detail.unwrap().contains("DREAMING"));
}

#[test]
fn a_waiting_approval_comes_before_everything() {
    for state in ["IDLE", "EXECUTING", "SPEAKING", "DREAMING"] {
        let l = Live {
            approval: Some(Approval {
                action: "Delete file".into(),
                target: "a.txt".into(),
                ..Approval::default()
            }),
            alert: Some(Alert {
                severity: "critical".into(),
                ..Alert::default()
            }),
            ..live(state)
        };
        let shown = l.shown(NOW);
        assert_eq!(shown.state, CoreState::NeedsApproval);
        assert_eq!(shown.detail.as_deref(), Some("Delete file: a.txt"));
    }
}

#[test]
fn a_long_question_is_short_at_a_glance_and_says_so() {
    let l = Live {
        approval: Some(Approval {
            action: "Run PowerShell".into(),
            target: "é".repeat(900),
            ..Approval::default()
        }),
        ..live("EXECUTING")
    };
    let detail = l.shown(NOW).detail.unwrap();
    assert!(detail.chars().count() < 200, "{detail}");
    assert!(detail.ends_with("… (long: see the request)"), "{detail}");
}

#[test]
fn done_and_failed_are_short_and_never_hide_new_work() {
    let with = |state, status: &str| Live {
        outcome: Some(Outcome {
            status: status.into(),
            ago_ms: 1000,
        }),
        ..live(state)
    };
    assert_eq!(with("IDLE", "completed").shown(NOW).state, CoreState::Done);
    assert_eq!(
        with("IDLE", "completed").shown(Duration::from_secs(2)).state,
        CoreState::Ready
    );
    assert_eq!(
        with("IDLE", "failed").shown(Duration::from_secs(4)).state,
        CoreState::Error
    );
    assert_eq!(
        with("IDLE", "failed").shown(Duration::from_secs(6)).state,
        CoreState::Ready
    );
    assert_eq!(with("IDLE", "interrupted").shown(NOW).state, CoreState::Ready);
    assert_eq!(with("PLANNING", "failed").shown(NOW).state, CoreState::Thinking);
}

#[test]
fn alerts_show_by_severity_and_then_go() {
    let with = |severity: &str| Live {
        alert: Some(Alert {
            severity: severity.into(),
            message: "Redis is away".into(),
            ago_ms: 0,
        }),
        ..live("IDLE")
    };
    assert_eq!(with("warning").shown(NOW).state, CoreState::Warning);
    assert_eq!(with("critical").shown(NOW).state, CoreState::Error);
    assert_eq!(with("info").shown(NOW).state, CoreState::Ready);
    assert_eq!(with("critical").shown(Duration::from_secs(9)).state, CoreState::Ready);
}
