//! The test with the real phone. The program says what to do and looks into
//! JARVIS's own log for the proof. Where there is none, only the owner can say
//! what was to be seen, and the report says that it was so.

use crate::log::{Event, Paired};
use crate::results::{How, List};

/// What JARVIS wrote down since the step began.
#[derive(Debug, Default)]
pub struct After {
    pub events: Vec<Event>,
    pub phones: Vec<Paired>,
    /// How many phones were paired before.
    pub before: usize,
}

impl After {
    fn decided(&self, kind: &str, by: &str, level: &str) -> bool {
        self.events.iter().any(|one| {
            let is_paired = |id: &str| !id.is_empty() && self.phones.iter().any(|phone| phone.id.starts_with(id));
            // Of a question that the PC asked no phone is written down.
            one.event_type == kind
                && one.decided_by == by
                && one.risk_level == level
                && (by == "console" || is_paired(&one.phone))
        })
    }

    fn approved_any(&self) -> bool {
        self.events.iter().any(|one| one.event_type == "APPROVAL_GRANTED")
    }
}

pub type Proof = fn(&After) -> Result<&'static str, &'static str>;

pub struct Step {
    pub name: &'static str,
    /// For the report.
    pub what: &'static str,
    /// What the owner does, line by line.
    pub does: &'static [&'static str],
    /// What is to be seen on the phone.
    pub sees: &'static str,
    /// What JARVIS himself must have written down. Without it only the owner's word counts.
    pub proof: Option<Proof>,
}

fn proved(good: bool, yes: &'static str, no: &'static str) -> Result<&'static str, &'static str> {
    if good { Ok(yes) } else { Err(no) }
}

const ALREADY: &str = "JARVIS's log shows an approval. There should be none in this step";

pub const STEPS: &[Step] = &[
    Step {
        name: "opens",
        what: "The page opens on the phone through Tailscale",
        does: &[
            "On the PHONE: switch Tailscale on.",
            "Open the address above in Chrome (Android) or Safari (iPhone).",
        ],
        sees: "JARVIS's page asks for a code of six digits",
        proof: None,
    },
    Step {
        name: "wrong-code",
        what: "A wrong pairing code is refused",
        does: &["On the PHONE: type the code 000000, and try to pair."],
        sees: "the page says that the code is wrong or too old",
        proof: Some(|after| {
            proved(
                after.phones.len() == after.before,
                "no phone was added",
                "a phone was added",
            )
        }),
    },
    Step {
        name: "pairs",
        what: "Pairing with a code from the PC and the phone's own fingerprint or face",
        does: &[
            "In JARVIS's window on the PC: type    pair my phone",
            "On the PHONE: type the code that stands in that window, and tap \"Pair with fingerprint or face\".",
            "Confirm with your fingerprint or your face. Do not take \"Pair without it\".",
        ],
        sees: "JARVIS greets you, and there is a box to write in",
        proof: Some(|after| {
            proved(
                after.phones.len() == after.before + 1 && after.phones.last().is_some_and(|phone| phone.has_finger),
                "one phone more, with the public key of its lock",
                "no new phone with fingerprint or face is in JARVIS's list",
            )
        }),
    },
    Step {
        name: "text",
        what: "Text in both directions: an order from the phone, the answer on the phone",
        does: &["On the PHONE: write    what time is it"],
        sees: "JARVIS's answer stands on the phone, and he did not say it aloud at the PC",
        proof: None,
    },
    Step {
        name: "no",
        what: "A No on the phone",
        does: &["On the PHONE: write    close notepad", "When JARVIS asks, tap No."],
        sees: "JARVIS says that nothing was done",
        proof: Some(|after| {
            proved(
                after.decided("APPROVAL_DENIED", "phone", "LEVEL_2") && !after.approved_any(),
                "refused from the phone",
                "JARVIS's log shows no No from your phone",
            )
        }),
    },
    Step {
        name: "yes",
        what: "A Yes to something small (level 2), without fingerprint",
        does: &[
            "On the PHONE: write    open notepad",
            "Then write    close notepad    and tap Yes.",
        ],
        sees: "Notepad opened on the PC, and closed after your Yes",
        proof: Some(|after| {
            proved(
                after.decided("APPROVAL_GRANTED", "phone", "LEVEL_2"),
                "approved from the phone",
                "JARVIS's log shows no Yes from your phone",
            )
        }),
    },
    Step {
        name: "finger-no",
        what: "A fingerprint or face that is not confirmed approves nothing",
        does: &[
            "On the PHONE: write    create a file called phone-test.txt with the text hello",
            "If JARVIS asks, tap Yes.",
            "Then write    delete the file phone-test.txt",
            "Tap \"Yes, with fingerprint or face\", and then CANCEL the phone's own question, or use a wrong finger.",
            "The question is still there. Tap No.",
        ],
        sees: "the page said that your fingerprint or face was not confirmed, and the file was not deleted",
        proof: Some(|after| {
            let any = after
                .events
                .iter()
                .any(|one| one.event_type == "APPROVAL_GRANTED" && one.risk_level != "LEVEL_2");
            if any {
                return Err(ALREADY);
            }
            proved(
                after.decided("APPROVAL_DENIED", "phone", "LEVEL_3"),
                "level 3 was not approved",
                "JARVIS's log shows no question of level 3 that was refused on your phone",
            )
        }),
    },
    Step {
        name: "finger-yes",
        what: "A Yes to something dangerous (level 3) with the phone's own fingerprint or face",
        does: &[
            "On the PHONE: write    delete the file phone-test.txt",
            "READ the question. It must name phone-test.txt and nothing else. If not: tap No.",
            "Tap \"Yes, with fingerprint or face\", and confirm.",
        ],
        sees: "JARVIS says that the file was deleted",
        proof: Some(|after| {
            proved(
                after.decided("APPROVAL_GRANTED", "phone", "LEVEL_3"),
                "level 3 was approved from the phone, with its lock",
                "JARVIS's log shows no Yes of level 3 from your phone",
            )
        }),
    },
    Step {
        name: "asks-again",
        what: "One Yes is used up: the same order is asked again",
        does: &[
            "On the PHONE: write    create a file called phone-test.txt with the text hello    (Yes, if JARVIS asks)",
            "Then write    delete the file phone-test.txt",
            "JARVIS must ask once more. Tap No.",
        ],
        sees: "the same order was asked again, and the file is still there",
        proof: Some(|after| {
            proved(
                after.decided("APPROVAL_DENIED", "phone", "LEVEL_3"),
                "asked again, and refused",
                "JARVIS's log shows no new question of level 3 that was refused on your phone",
            )
        }),
    },
    Step {
        name: "expires",
        what: "A question that nobody answers ends by itself after 120 seconds",
        does: &[
            "On the PHONE: write    close notepad",
            "Do NOT answer. Wait until the time on the phone has run out (two minutes).",
        ],
        sees: "the question went away, and nothing was closed",
        proof: Some(|after| {
            proved(
                after.events.iter().any(|one| one.event_type == "APPROVAL_TIMEOUT") && !after.approved_any(),
                "ended by the time",
                "JARVIS's log shows no question that ended by itself",
            )
        }),
    },
    Step {
        name: "letters",
        what: "A critical order (level 4) asks for letters as well. It is answered with No",
        does: &[
            "On the PHONE: write    run this command in the shell: icacls phone-test.txt /reset",
            "The question must say \"Risk 4 of 4\" and show letters to type.",
            "Tap Yes WITHOUT typing the letters. Nothing may happen. Then tap No.",
        ],
        sees: "without the letters nothing was sent, and your No ended it",
        proof: Some(|after| {
            if after.approved_any() {
                return Err(ALREADY);
            }
            proved(
                after.decided("APPROVAL_DENIED", "phone", "LEVEL_4"),
                "level 4, refused",
                "JARVIS's log shows no question of level 4 that was refused on your phone",
            )
        }),
    },
    Step {
        name: "two-pages",
        what: "Two pages on one phone: only the page that asked gets the question",
        does: &[
            "On the PHONE: open JARVIS's address in a SECOND tab as well.",
            "In the second tab: write    close notepad    and do not answer yet.",
            "Look at the FIRST tab: it must have no Yes button.",
            "Go back to the second tab and tap No.",
        ],
        sees: "the first tab only said that JARVIS waits for an answer somewhere else",
        proof: Some(|after| {
            proved(
                after.decided("APPROVAL_DENIED", "phone", "LEVEL_2") && !after.approved_any(),
                "answered once, with No",
                "JARVIS's log shows no No from your phone",
            )
        }),
    },
    Step {
        name: "second-phone",
        what: "A second real phone does not get the question of the first",
        does: &[
            "Only if you have a second phone in your Tailscale network. If not: type s.",
            "Pair it, too. Then write on the FIRST phone    close notepad",
            "Look at the second phone: it must have no Yes button. Tap No on the first.",
        ],
        sees: "the second phone had no Yes button",
        proof: Some(|after| {
            proved(
                after.decided("APPROVAL_DENIED", "phone", "LEVEL_2") && after.phones.len() > 1,
                "two phones paired, answered with No",
                "JARVIS's list has only one phone, or his log shows no No",
            )
        }),
    },
    Step {
        name: "pc-question",
        what: "A question that the PC asked is not for the phone",
        does: &[
            "In JARVIS's window on the PC: type    close notepad",
            "Look at the PHONE: it must have no Yes button.",
            "In JARVIS's window: type    no",
        ],
        sees: "the phone had no Yes button",
        proof: Some(|after| {
            proved(
                after.decided("APPROVAL_DENIED", "console", "LEVEL_2"),
                "answered at the PC",
                "JARVIS's log shows no No that was typed at the PC",
            )
        }),
    },
    Step {
        name: "full-control",
        what: "Full control mode cannot be switched on from the phone",
        does: &["On the PHONE: write    enable full control mode"],
        sees: "JARVIS says that it is switched on at the PC only",
        proof: Some(|after| {
            let refused =
                |one: &Event| one.event_type == "COMMAND_DENIED" && one.tool_name == "enable_full_control_session";
            proved(
                after.events.iter().any(refused) && !after.approved_any(),
                "refused and written down",
                "JARVIS's log shows no such refusal",
            )
        }),
    },
    Step {
        name: "tailscale-off",
        what: "Tailscale off and on again on the phone",
        does: &[
            "On the PHONE: switch Tailscale off, go back to JARVIS's page and wait 20 seconds.",
            "It must say \"Not connected\". Then switch Tailscale on again and wait.",
            "Write    what time is it",
        ],
        sees: "\"Not connected\" first, and an answer after Tailscale was on again, without pairing",
        proof: None,
    },
    Step {
        name: "away",
        what: "Without Wi-Fi, over the mobile network",
        does: &[
            "On the PHONE: switch Wi-Fi off and use mobile data. Tailscale stays on.",
            "Write    what time is it",
        ],
        sees: "JARVIS answers over mobile data",
        proof: None,
    },
    Step {
        name: "jarvis-again",
        what: "JARVIS ends and starts again: the phone stays paired, old questions are gone",
        does: &[
            "On the PHONE: write    close notepad    and do not answer.",
            "Wait five seconds. In JARVIS's window on the PC: type    exit    (it only answers the question, with No).",
            "Type    exit    once more. Now JARVIS ends.",
            "Start JARVIS again in the same window: arrow up, Enter.",
            "On the PHONE: wait, then write    what time is it",
        ],
        sees: "the old question is gone, and JARVIS answers without pairing",
        proof: Some(|after| {
            proved(
                after.phones.len() == after.before && after.before > 0 && !after.approved_any(),
                "the phone is still paired, and nothing was approved",
                "the phone is not in JARVIS's list any more, or something was approved",
            )
        }),
    },
];

/// After these the program ends, and goes on when the PC was restarted.
pub const RESTART: Step = Step {
    name: "pc-again",
    what: "The PC is restarted: the phone finds JARVIS again without pairing",
    does: &[
        "Start the three windows again as in the guide (Tailscale, JARVIS, this program).",
        "On the PHONE: open JARVIS's page and write    what time is it",
    ],
    sees: "JARVIS answers, and you did not have to pair again",
    proof: Some(|after| {
        proved(
            !after.phones.is_empty() && !after.approved_any(),
            "the phone is still paired",
            "no phone is in JARVIS's list any more",
        )
    }),
};
/// JARVIS must not have started by himself.
pub const NOT_BY_ITSELF: (How, &str, &str) = (
    How::Pc,
    "not-by-itself",
    "After the restart of the PC JARVIS did not start by himself",
);

pub const FORGET: Step = Step {
    name: "forget",
    what: "\"forget my phone\" at the PC locks the real phone out",
    does: &[
        "In JARVIS's window on the PC: type    forget my phone",
        "On the PHONE: open the page again.",
    ],
    sees: "the page asks for a code again",
    proof: Some(|after| {
        proved(
            after.phones.is_empty() && after.before > 0,
            "JARVIS's list is empty",
            "JARVIS's list still has a phone, or had none",
        )
    }),
};

pub fn list() -> List {
    let how = |step: &Step| match step.proof {
        Some(_) => How::PhoneAndLog,
        None => How::PhoneAndOwner,
    };
    let of = |step: &Step| (how(step), step.name, step.what);
    let mut all: List = STEPS.iter().map(of).collect();
    all.extend([NOT_BY_ITSELF, of(&RESTART), of(&FORGET)]);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::ASKS;

    fn event(kind: &str, by: &str, level: &str, phone: &str) -> Event {
        Event {
            event_type: kind.into(),
            decided_by: by.into(),
            risk_level: level.into(),
            phone: phone.into(),
            ..Event::default()
        }
    }

    fn after(events: Vec<Event>) -> After {
        let phones = vec![Paired {
            id: "abcdefgh12345".into(),
            has_finger: true,
        }];
        After {
            events,
            phones,
            before: 1,
        }
    }

    fn holds(name: &str, after: &After) -> bool {
        let all = STEPS.iter().chain([&RESTART, &FORGET]);
        let step = all.into_iter().find(|step| step.name == name).unwrap();
        step.proof.unwrap()(after).is_ok()
    }

    #[test]
    fn without_a_line_in_the_log_nothing_is_proved() {
        let proved = |step: &&Step| step.proof.unwrap()(&after(vec![])).is_ok();
        let with_log = STEPS.iter().filter(|step| step.proof.is_some());
        let names: Vec<&str> = with_log.filter(proved).map(|step| step.name).collect();
        // These two look at the list of phones, which is as it should be here.
        assert_eq!(names, ["wrong-code", "jarvis-again"]);
        assert!(!holds("forget", &after(vec![])));
    }

    #[test]
    fn only_the_paired_phone_counts() {
        let yes = |by: &str, level: &str, phone: &str| after(vec![event("APPROVAL_GRANTED", by, level, phone)]);
        assert!(holds("finger-yes", &yes("phone", "LEVEL_3", "abcdefgh")));
        assert!(
            !holds("finger-yes", &yes("phone", "LEVEL_3", "zzzzzzzz")),
            "another phone"
        );
        assert!(!holds("finger-yes", &yes("phone", "LEVEL_3", "")), "no phone");
        assert!(
            !holds("finger-yes", &yes("console", "LEVEL_3", "abcdefgh")),
            "typed at the PC"
        );
        assert!(
            !holds("finger-yes", &yes("phone", "LEVEL_2", "abcdefgh")),
            "something smaller"
        );
    }

    #[test]
    fn an_approval_spoils_the_steps_that_must_have_none() {
        for (name, no) in [
            ("no", "LEVEL_2"),
            ("finger-no", "LEVEL_3"),
            ("letters", "LEVEL_4"),
            ("two-pages", "LEVEL_2"),
        ] {
            let refused = event("APPROVAL_DENIED", "phone", no, "abcdefgh");
            assert!(holds(name, &after(vec![refused.clone()])), "{name}");
            let granted = event("APPROVAL_GRANTED", "phone", "LEVEL_3", "abcdefgh");
            assert!(!holds(name, &after(vec![refused, granted])), "{name}");
        }
    }

    #[test]
    fn a_phone_without_finger_is_not_the_phone_of_this_test() {
        let mut pairing = after(vec![]);
        pairing.before = 0;
        assert!(holds("pairs", &pairing));
        pairing.phones[0].has_finger = false;
        assert!(!holds("pairs", &pairing));
    }

    #[test]
    fn every_test_has_its_own_name_and_the_sentence_is_the_same_everywhere() {
        let mut names: Vec<&str> = list().iter().chain(&crate::made_up::list()).map(|one| one.1).collect();
        names.extend(crate::pc::list().iter().map(|one| one.1));
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
        assert!(
            STEPS
                .iter()
                .any(|step| step.does.iter().any(|line| line.contains(ASKS)))
        );
    }
}
