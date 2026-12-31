//! The page of JARVIS on the owner's phone. All of its logic is Rust; the
//! browser runs it as WebAssembly. `page/` holds the frame (HTML and CSS), and
//! `built/` what the tool `wasm-bindgen` made of this package; the door of the
//! brain carries both (`interface/door/src/phone.rs`).
//!
//! The phone looks, and it can stop JARVIS. It never says yes to anything.

mod browser;
pub mod words;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use js_sys::Date;
use js_sys::futures::spawn_local;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;
use web_sys::{HtmlButtonElement, HtmlElement, HtmlInputElement};

use browser::{Done, Paired, block, on_click, part, show, sleep, write};
use words::{Goals, Status, Talk, Trouble, doing, how, pause};

/// A question to the PC may be held open for ten seconds.
const HOLD: u32 = 10_000;
const LIMIT: u32 = 25_000;
/// Nobody waits long for "stop".
const STOP_LIMIT: u32 = 8_000;

struct Page {
    phone: RefCell<Option<Paired>>,
    /// How much the clock of the PC is ahead, in milliseconds.
    ahead: Cell<f64>,
    /// The last line of the talk that is on the page.
    last: RefCell<Value>,
    sees_goals: Cell<bool>,
}

impl Page {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a time after 1970"
    )]
    fn now(&self) -> u64 {
        (Date::now() + self.ahead.get()).max(0.0) as u64
    }

    #[allow(clippy::cast_precision_loss, reason = "exact for the next 200,000 years")]
    fn set_clock(&self, now: u64) {
        self.ahead.set(now as f64 - Date::now());
    }

    /// One order. When the clocks differ, once more with the time of the PC.
    async fn ask<T: DeserializeOwned>(&self, path: &str, body: &Value, limit: u32) -> Result<T, Trouble> {
        let phone = self.phone.borrow().clone().ok_or(Trouble::Unknown)?;
        let body = body.to_string();
        let mut got = browser::order(&phone, path, &body, self.now(), limit).await;
        if let Err(Trouble::Clock(now)) = got {
            self.set_clock(now);
            got = browser::order(&phone, path, &body, self.now(), limit).await;
        }
        let unclear = |_| Trouble::Refused("The answer of the PC was not understood.".into());
        serde_json::from_str(&got?).map_err(unclear)
    }

    async fn load_talk(&self) -> Result<(), Trouble> {
        let last = self.last.borrow().clone();
        let talk: Talk = self.ask("/api/talk", &json!({ "last": last }), LIMIT).await?;
        if !talk.same {
            let _ = self.draw_talk(&talk);
        }
        Ok(())
    }

    fn draw_talk(&self, talk: &Talk) -> Done<()> {
        let (place, around): (HtmlElement, HtmlElement) = (part("talk")?, main()?);
        // Who reads further up is not pulled down.
        let below = around.scroll_height() - around.scroll_top() - around.client_height();
        place.set_text_content(None);
        for line in &talk.messages {
            let (class, who) = if line.from == "user" {
                ("line mine", "you")
            } else {
                ("line", "JARVIS")
            };
            place.append_child(&block(class, ("who", who), &line.text, true)?)?;
        }
        if talk.messages.is_empty() {
            place.append_child(&block("line", ("who", ""), "Nothing was said yet.", true)?)?;
        }
        let is_first = self.last.borrow().is_null();
        *self.last.borrow_mut() = talk.messages.last().map(|line| line.id.clone()).unwrap_or_default();
        if is_first || below < 80 {
            around.set_scroll_top(around.scroll_height());
        }
        Ok(())
    }

    async fn load_goals(&self) -> Result<(), Trouble> {
        let goals: Goals = self.ask("/api/goals", &json!({}), LIMIT).await?;
        let draw = || -> Done<()> {
            let place: HtmlElement = part("goals")?;
            place.set_text_content(None);
            for goal in &goals.goals {
                let title = goal.title.as_deref().unwrap_or("A goal");
                place.append_child(&block("goal", ("how", &how(goal)), title, false)?)?;
            }
            if goals.goals.is_empty() {
                place.append_child(&block("goal", ("how", ""), "There are no goals.", false)?)?;
            }
            Ok(())
        };
        let _ = draw();
        Ok(())
    }

    fn see(&self, goals: bool) -> Done<()> {
        self.sees_goals.set(goals);
        show("talk", !goals)?;
        show("goals", goals)?;
        for (id, is_seen) in [("see-talk", !goals), ("see-goals", goals)] {
            let is_seen = if is_seen { "true" } else { "false" };
            part::<HtmlElement>(id)?.set_attribute("aria-pressed", is_seen)?;
        }
        Ok(())
    }

    /// Follows JARVIS until the PC does not know this phone any more.
    async fn follow(&self) -> Done<()> {
        let (mut seen, mut failed) = ((String::new(), 0), 0);
        let page = browser::document()?;
        loop {
            if page.hidden() {
                sleep(1_000).await;
                continue;
            }
            let wait = if seen.1 == 0 { 0 } else { HOLD };
            let round = async {
                let now: Status = self
                    .ask("/api/state", &json!({"after": seen.1, "wait": wait}), LIMIT)
                    .await?;
                self.load_talk().await?;
                if self.sees_goals.get() {
                    self.load_goals().await?;
                }
                Ok(now)
            };
            match round.await {
                Ok(now) => {
                    failed = 0;
                    write("state", &doing(&now))?;
                    show("note", false)?;
                    // After a new start of JARVIS the count begins again.
                    let is_new = now.boot != seen.0 && !seen.0.is_empty();
                    seen = (now.boot, if is_new { 0 } else { now.rev });
                }
                Err(Trouble::Unknown) => return Ok(()),
                Err(why) => {
                    failed += 1;
                    seen.1 = 0;
                    write("state", "not connected")?;
                    tell(&why.told())?;
                    sleep(pause(failed)).await;
                }
            }
        }
    }
}

fn main() -> Done<HtmlElement> {
    let all = browser::document()?.query_selector("main")?;
    all.and_then(|one| one.dyn_into().ok())
        .ok_or_else(|| JsValue::from_str("main is missing"))
}

fn tell(text: &str) -> Done<()> {
    write("note", text)?;
    show("note", true)
}

fn see_the_pairing(is_seen: bool) -> Done<()> {
    show("pair", is_seen)?;
    show("here", !is_seen)?;
    show("foot", !is_seen)
}

/// Pairs this phone with the code that stands at the PC.
async fn pair() -> Result<Paired, String> {
    let word = |id: &str| part::<HtmlInputElement>(id).map(|one| one.value().trim().to_owned());
    let broke =
        |_: JsValue| "This browser cannot make or keep a key. On an iPhone use Safari, on Android Chrome.".to_owned();
    let (code, name) = (word("code").map_err(broke)?, word("name").map_err(broke)?);
    if code.len() != 6 || name.is_empty() {
        return Err("Type the six digits from the PC, and a name.".into());
    }
    let pair = browser::new_key().await.map_err(broke)?;
    let key = browser::public(&pair).await.map_err(broke)?;
    let body = json!({"code": code, "name": name, "key": key}).to_string();
    let told = browser::pair(&body).await.map_err(|why| why.told())?;
    let told: Value = serde_json::from_str(&told).unwrap_or_default();
    let id = told["id"].as_str().ok_or("The answer of the PC was not understood.")?;
    let phone = Paired {
        id: id.to_owned(),
        key: pair.get_private_key(),
    };
    browser::keep(&phone).await.map_err(broke)?;
    Ok(phone)
}

async fn run(page: Rc<Page>) -> Done<()> {
    *page.phone.borrow_mut() = browser::kept().await?;
    let ready = Rc::new(browser::Bell::default());
    {
        let (page, ready) = (page.clone(), ready.clone());
        on_click("do-pair", move || {
            let (page, ready) = (page.clone(), ready.clone());
            spawn_local(async move {
                let button = part::<HtmlButtonElement>("do-pair");
                let busy = |is_busy| button.iter().for_each(|button| button.set_disabled(is_busy));
                busy(true);
                match pair().await {
                    Ok(phone) => {
                        *page.phone.borrow_mut() = Some(phone);
                        let _ = show("note", false);
                        ready.ring();
                    }
                    Err(why) => {
                        let _ = tell(&why);
                    }
                }
                busy(false);
            });
        })?;
    }
    for (id, goals) in [("see-talk", false), ("see-goals", true)] {
        let page = page.clone();
        on_click(id, move || {
            let _ = page.see(goals);
            let page = page.clone();
            spawn_local(async move {
                if goals && let Err(why) = page.load_goals().await {
                    let _ = tell(&why.told());
                }
            });
        })?;
    }
    {
        let page = page.clone();
        on_click("stop", move || {
            let page = page.clone();
            spawn_local(async move {
                let _ = write("stop", "stopping …");
                let done: Result<Value, Trouble> = page.ask("/api/stop", &json!({}), STOP_LIMIT).await;
                match done {
                    Ok(_) => {
                        let _ = write("stop", "JARVIS was told to stop");
                    }
                    Err(why) => {
                        let _ = write("stop", "STOP did not arrive. Tap again");
                        let _ = tell(&why.told());
                    }
                }
                sleep(2_500).await;
                let _ = write("stop", "STOP");
            });
        })?;
    }
    if let Ok(now) = browser::time().await {
        page.set_clock(now);
    }
    loop {
        if page.phone.borrow().is_none() {
            see_the_pairing(true)?;
            write("state", "not paired")?;
            ready.wait().await;
        }
        see_the_pairing(false)?;
        page.follow().await?;
        *page.phone.borrow_mut() = None;
        *page.last.borrow_mut() = Value::Null;
        tell(&Trouble::Unknown.told())?;
    }
}

/// The page begins.
#[wasm_bindgen(start)]
pub fn begin() {
    let page = Rc::new(Page {
        phone: RefCell::default(),
        ahead: Cell::new(0.0),
        last: RefCell::default(),
        sees_goals: Cell::new(false),
    });
    spawn_local(async move {
        if run(page).await.is_err() {
            let _ = tell("This browser lacks something the page needs. On an iPhone use Safari, on Android Chrome.");
        }
    });
}
