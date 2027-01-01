//! The owner's phone, at the PC: opening its door, pairing and forgetting it.
//! What the phone may do stands in `jarvis_door::phone` and `jarvis_guard::remote`.

use std::sync::Arc;
use std::time::Duration;

use jarvis_base::stop::Stop;
use jarvis_door::phone::{PhoneDoor, Phones};
use jarvis_guard::question::Caller;
use jarvis_guard::remote::{has_full_power, is_switched_on};
use jarvis_guard::risk::Policy;
use jarvis_hands::run::{Program, Ran};
use serde_json::Value;

use super::House;
use super::tells::Of;

const PORT: u64 = 7_791;

/// What JARVIS writes into his own window, and what he says.
pub(super) struct Reply {
    pub text: String,
    pub spoken: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    Pair,
    Forget,
}

fn order(text: &str) -> Option<Order> {
    let text = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    let words = text.split([' ', ',']);
    let words: Vec<&str> = words
        .filter(|word| !["", "jarvis", "please", "hey"].contains(word))
        .collect();
    match words.join(" ").as_str() {
        "pair my phone" | "pair a phone" | "pair a new phone" => Some(Order::Pair),
        "forget my phone" | "forget my phones" | "forget all phones" => Some(Order::Forget),
        _ => None,
    }
}

/// Whether Tailscale hands anything on to the open internet, from
/// `tailscale serve status --json`.
fn is_funnel_on(status: &Value) -> bool {
    match status {
        Value::Object(all) => all.iter().any(|(name, value)| {
            let is_on = name == "AllowFunnel"
                && value
                    .as_object()
                    .is_some_and(|all| all.values().any(|on| on == &Value::Bool(true)));
            is_on || is_funnel_on(value)
        }),
        _ => false,
    }
}

async fn asks_tailscale(stop: &Stop) -> Option<Value> {
    let ask = Program {
        name: "tailscale",
        args: &["serve", "status", "--json"],
        folder: None,
        with: &[],
        limit: Duration::from_secs(10),
    };
    let ran = ask.run(stop).await.ok().filter(Ran::is_good)?;
    serde_json::from_str(&ran.out).ok()
}

/// An order about phones. It counts at the PC only.
pub(super) fn is_order(text: &str) -> bool {
    order(text).is_some()
}

impl House {
    /// For the phone that asked, and nobody else.
    pub(super) fn tell_phone(&self, to: &Caller, text: &str) {
        if let Some(phones) = self.rest().and_then(|rest| rest.phones.get()) {
            phones.lines.answered(&to.phone, text, (self.now)());
        }
    }

    /// An order about the phone, from the owner at the PC. `None`: it is none.
    pub(super) fn phone_order(&self, text: &str) -> Option<Reply> {
        let order = order(text)?;
        let both = |text: &str| Reply {
            text: text.to_owned(),
            spoken: text.to_owned(),
        };
        let Some(phones) = self.rest().and_then(|rest| rest.phones.get()) else {
            return Some(both(if is_switched_on(&self.settings) {
                "The door for the phone is not open, sir. My own window says why."
            } else {
                "The phone is switched off, sir. JARVIS_PHONE=on switches it on at my next start."
            }));
        };
        Some(match order {
            Order::Pair => Reply {
                text: format!("Type this code on the phone within two minutes: {}", phones.code()),
                spoken: "The code for your phone stands in my own window, sir. It holds for two minutes.".into(),
            },
            Order::Forget => match phones.forget() {
                Ok(0) => both("No phone was paired, sir."),
                Ok(count) => {
                    let s = if count == 1 { "" } else { "s" };
                    both(&format!("Done, sir. {count} phone{s} forgotten."))
                }
                Err(e) => {
                    tracing::error!("forgetting the phones could not be written down: {e}");
                    both("The phones are locked out now, sir, but I could not write it down. Please say it again.")
                }
            },
        })
    }
}

/// The door for the phone, when the owner switched it on.
pub(super) async fn open(house: &Arc<House>, stop: &Stop) -> Option<tokio::task::JoinHandle<()>> {
    let (rest, settings) = (house.rest()?, &house.settings);
    if !is_switched_on(settings) {
        return None;
    }
    match asks_tailscale(stop).await {
        Some(status) if is_funnel_on(&status) => {
            tracing::error!(
                "no door for the phone: Tailscale Funnel is on, which shows this PC to the open internet. End it with \
                 \"tailscale funnel reset\" and start JARVIS again"
            );
            return None;
        }
        Some(_) => {}
        // A request from the open internet names no owner, and is refused all the same.
        None => tracing::warn!("Tailscale could not be asked whether Funnel is on"),
    }
    let phones = match Phones::open(&house.data, house.now.clone()) {
        Ok(phones) => Arc::new(phones),
        Err(e) => {
            tracing::warn!("no door for the phone: the paired phones cannot be read: {e}. The file is not touched");
            return None;
        }
    };
    let port = settings.whole("JARVIS_PHONE_PORT", PORT, 1, 65_535) as u16;
    let behind = Arc::new(Of(house.clone()));
    let (live, now) = (rest.live.clone(), house.now.clone());
    match PhoneDoor::open(port, behind, live, phones.clone(), now, settings, stop).await {
        Ok((door, serving)) => {
            let paired = match phones.names() {
                names if names.is_empty() => "no phone is paired yet: type \"pair my phone\"".to_owned(),
                names => format!("paired: {}", names.join(", ")),
            };
            let port = door.port();
            tracing::info!(
                "the door for the phone is open on this PC only; \"tailscale serve {port}\" hands it on to your own \
                 devices; {paired}"
            );
            let _ = rest.phones.set(phones);
            if has_full_power(settings) {
                rest.guard.gate.has_phone(true);
                tracing::info!(
                    "the phone has the power of this PC (JARVIS_PHONE_POWER=full): it may ask for anything and answer \
                     the questions that are asked for it"
                );
                if Policy::of(settings) == Policy::Session {
                    tracing::warn!(
                        "changes need full control mode here, and that counts at the PC only: from the phone they are \
                         refused. JARVIS_LEVEL2_POLICY=ask makes JARVIS ask for each of them instead"
                    );
                }
            } else {
                tracing::info!("the phone may look and stop; JARVIS_PHONE_POWER=full gives it the power of this PC");
            }
            Some(serving)
        }
        Err(e) => {
            tracing::warn!("no door for the phone: port {port}: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Order, is_funnel_on, order};

    #[test]
    fn only_the_whole_order_counts() {
        for text in ["pair my phone", "Jarvis, pair my phone.", "Please pair a new phone!"] {
            assert_eq!(order(text), Some(Order::Pair), "{text}");
        }
        for text in ["forget my phone", "JARVIS forget all phones"] {
            assert_eq!(order(text), Some(Order::Forget), "{text}");
        }
        for text in [
            "do not pair my phone",
            "did you forget my phone number",
            "pair",
            "",
            "how do I pair my phone",
        ] {
            assert_eq!(order(text), None, "{text}");
        }
    }

    #[test]
    fn funnel_is_seen_wherever_tailscale_writes_it() {
        let web = json!({"home.x.ts.net:443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:7791"}}}});
        assert!(!is_funnel_on(&json!({"Web": web})) && !is_funnel_on(&json!({})));
        assert!(!is_funnel_on(&json!({"AllowFunnel": {"home.x.ts.net:443": false}})));
        assert!(is_funnel_on(
            &json!({"Web": web, "AllowFunnel": {"home.x.ts.net:443": true}})
        ));
        // While "tailscale funnel" runs in a window of its own.
        assert!(is_funnel_on(
            &json!({"Foreground": {"a": {"AllowFunnel": {"home.x.ts.net:443": true}}}})
        ));
    }
}
