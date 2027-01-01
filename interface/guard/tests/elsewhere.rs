//! Requests from another device, held against remote.jsonl; and links on a real disk.

use std::collections::{HashMap, HashSet};

use jarvis_base::settings::Settings;
use jarvis_guard::remote::{Device, Request, Wants, decide, has_full_power, is_switched_on, only_this_pc};
use serde_json::{Value, json};

fn device(v: &Value) -> Device {
    Device {
        fingerprint: v["keyFingerprint"].as_str().unwrap().into(),
        revoked_at: v["revokedAt"].as_u64(),
        highest_risk: u8::try_from(v["maxRisk"].as_u64().unwrap()).unwrap(),
        tools: v["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t.as_str().unwrap().into())
            .collect(),
        full: false,
    }
}

fn request(v: &Value) -> Request {
    let text = |name: &str| v[name].as_str().map(str::to_owned);
    Request {
        encrypted: v["tls"] == json!(true),
        device: text("deviceId"),
        signed_by: text("signedBy"),
        signature_holds: v["signatureValid"] == json!(true),
        // No number is no time: far away.
        sent_at: v["sentAt"].as_u64().unwrap_or(u64::MAX),
        once: text("nonce").unwrap_or_default(),
        wants: match v["kind"].as_str().unwrap() {
            "tool" => Wants::Tool,
            "approve" => Wants::Approve,
            "admin" => Wants::Admin,
            _ => Wants::Status,
        },
        tool: text("tool"),
        risk: v["risk"].as_u64().map(|r| u8::try_from(r).unwrap()),
        finger: false,
    }
}

#[test]
fn every_request_from_elsewhere_is_answered_as_before() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/recordings/remote.jsonl");
    let mut cases = 0;
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        cases += 1;
        let (input, was) = (&case["in"], &case["out"]);
        if let Some(host) = input["listenOn"].as_str() {
            let now = only_this_pc(host, "Bridge").map_or_else(|e| e.to_string(), |()| "may listen".into());
            assert_eq!(json!(now), *was);
            continue;
        }
        let today = input.get("switchedOn").is_some();
        let known = input.get("device").map_or_else(
            || json!({"keyFingerprint": "f1", "maxRisk": 3, "tools": ["get_weather"]}),
            Clone::clone,
        );
        let devices = HashMap::from([("phone".to_owned(), device(&known))]);
        let seen = input["seen"].as_array().cloned().unwrap_or_default();
        let mut used: HashSet<String> = seen.iter().map(|s| s.as_str().unwrap().into()).collect();
        let now = decide(
            &request(&input["request"]),
            &devices,
            &mut used,
            100_000,
            !today || is_switched_on(&Settings::default()),
        );
        let (allowed, why) = match &now {
            Ok(why) => (true, (*why).to_owned()),
            Err(why) => (false, why.clone()),
        };
        assert_eq!(
            (json!(allowed), json!(why)),
            (was["allowed"].clone(), was["reason"].clone()),
            "{input}"
        );
    }
    assert_eq!(cases, 30);
}

/// "Stop", and what only takes power away, passes the same locks as everything else, and only the owner's setting opens the first.
#[test]
fn only_the_paired_phone_can_stop_or_take_away_and_only_when_it_is_switched_on() {
    let phone = device(&json!({"keyFingerprint": "f1", "maxRisk": 0, "tools": []}));
    for wants in [Wants::Stop, Wants::Less] {
        let good = Request {
            encrypted: true,
            device: Some("phone".into()),
            signed_by: Some("f1".into()),
            signature_holds: true,
            sent_at: 100_000,
            once: "a".into(),
            wants,
            tool: None,
            risk: None,
            finger: false,
        };
        let ask = |request: &Request, phone: &Device, used: &[&str], on: bool| {
            let devices = HashMap::from([("phone".to_owned(), phone.clone())]);
            let mut used = used.iter().map(|once| (*once).to_owned()).collect();
            decide(request, &devices, &mut used, 100_000, on).is_ok()
        };
        assert!(ask(&good, &phone, &[], true));
        assert!(!ask(&good, &phone, &[], false) && !ask(&good, &phone, &["a"], true));
        let gone = Device {
            revoked_at: Some(99_000),
            ..phone.clone()
        };
        assert!(!ask(&good, &gone, &[], true));
        let wrong: [fn(&mut Request); 5] = [
            |r| r.encrypted = false,
            |r| r.device = Some("another".into()),
            |r| r.signature_holds = false,
            |r| r.signed_by = Some("f2".into()),
            |r| r.sent_at = 30_000,
        ];
        for change in wrong {
            let mut request = good.clone();
            change(&mut request);
            assert!(!ask(&request, &phone, &[], true), "{request:?}");
        }
    }
    let is_on = |value: &str| is_switched_on(&Settings::of([("JARVIS_PHONE", value)]));
    assert!(is_on("on") && !is_on("") && !is_on("off") && !is_switched_on(&Settings::default()));
}

/// The power of the PC is the owner's setting, passes the same locks, and a dangerous yes needs the finger.
#[test]
fn the_phone_has_the_power_of_the_pc_only_when_the_owner_says_so() {
    let phone = |full| Device {
        full,
        ..device(&json!({"keyFingerprint": "f1", "maxRisk": 0, "tools": []}))
    };
    let ask = |wants, full, risk, finger, holds, on| {
        let request = Request {
            encrypted: true,
            device: Some("phone".into()),
            signed_by: Some("f1".into()),
            signature_holds: holds,
            sent_at: 100_000,
            once: "a".into(),
            wants,
            tool: None,
            risk,
            finger,
        };
        let devices = HashMap::from([("phone".to_owned(), phone(full))]);
        decide(&request, &devices, &mut HashSet::new(), 100_000, on).is_ok()
    };
    let (words, yes) = (Wants::Ask, Wants::Approve);
    assert!(ask(words, true, None, false, true, true));
    assert!(ask(yes, true, Some(2), false, true, true));
    assert!(ask(yes, true, Some(3), true, true, true) && ask(yes, true, Some(4), true, true, true));
    // A dangerous one, or one of which nobody knows how dangerous it is.
    for risk in [Some(3), Some(4), Some(9), None] {
        assert!(!ask(yes, true, risk, false, true, true), "{risk:?}");
    }
    // Without the owner's setting, a good signature or the switch: nothing, also with the finger.
    for (full, holds, on) in [(false, true, true), (true, false, true), (true, true, false)] {
        assert!(!ask(words, full, None, true, holds, on) && !ask(yes, full, Some(2), true, holds, on));
    }
    assert!(
        !ask(Wants::Admin, true, Some(0), true, true, true),
        "phones are paired at the PC"
    );
    let full = |value: &str| has_full_power(&Settings::of([("JARVIS_PHONE_POWER", value)]));
    assert!(full("full") && !full("on") && !full("") && !has_full_power(&Settings::default()));
}

/// A link inside an approved folder does not lead out of it.
#[cfg(unix)]
#[test]
fn a_link_cannot_lead_out() {
    use jarvis_base::paths::HERE;
    use jarvis_guard::files::{Files, Folders, ThisDisk};

    let root = std::env::temp_dir().join(format!("jarvis-links-{}", std::process::id()));
    let folder = |name: &str| {
        std::fs::create_dir_all(root.join(name)).unwrap();
        root.join(name).to_str().unwrap().to_owned()
    };
    let folders = Folders {
        style: HERE,
        jarvis: folder("jarvis"),
        temp: folder("temp"),
        home: folder("home"),
    };
    let outside = folder("outside");
    std::fs::write(root.join("outside/secret.txt"), "x").unwrap();
    std::os::unix::fs::symlink(&outside, root.join("jarvis/link")).unwrap();
    std::fs::write(root.join("jarvis/a.txt"), "x").unwrap();
    let files = Files {
        folders: &folders,
        disk: &ThisDisk,
    };
    assert!(files.check("a.txt").is_ok() && files.check("new/b.txt").is_ok());
    for out in [
        "link/secret.txt",
        "link/new.txt",
        "link",
        "../outside/secret.txt",
        "/etc/passwd",
    ] {
        assert!(files.check(out).is_err(), "{out}");
        assert!(files.upload_problem(out).is_some(), "{out}");
    }
    assert_eq!(files.upload_problem("a.txt"), None);
    std::fs::remove_dir_all(&root).unwrap();
}

/// On Windows the disk answers with paths the rules can read.
#[cfg(windows)]
#[test]
fn a_real_path_of_windows_can_be_read_by_the_rules() {
    use jarvis_guard::files::{Disk, ThisDisk};

    let file = std::env::temp_dir().join(format!("jarvis-real-{}.txt", std::process::id()));
    std::fs::write(&file, "abc").unwrap();
    let real = ThisDisk.real(file.to_str().unwrap()).unwrap();
    assert!(real.as_bytes()[1] == b':' && !real.contains('?'), "{real}");
    assert_eq!(ThisDisk.file_size(&real), Some(3));
    std::fs::remove_file(&file).unwrap();
    assert_eq!(ThisDisk.real(file.to_str().unwrap()), None);
}
