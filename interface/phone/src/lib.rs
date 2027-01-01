//! The page of JARVIS on the owner's phone. All of its logic is Rust; the
//! browser runs it as WebAssembly. `page/` holds the frame (HTML and CSS), and
//! `built/` what the tool `wasm-bindgen` made of this package; the door of the
//! brain carries both (`interface/door/src/phone.rs`).
//!
//! It shows and asks. What the phone may do, whether an answer counts and what
//! needs the owner's finger is decided at the PC, by the door and the guard.

mod browser;
pub mod words;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use js_sys::Date;
use js_sys::futures::spawn_local;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;
use web_sys::{
    HtmlButtonElement, HtmlDetailsElement, HtmlDialogElement, HtmlElement, HtmlInputElement, HtmlTextAreaElement,
};

use browser::{Done, Paired, block, mark, on_click, part, show, sleep, write};
use words::{
    Goals, Meter, Overview, Question, Row, Status, Talk, Trouble, at_work, doing, elsewhere, himself, how, lately,
    left, meters, mood, pause,
};

/// A question to the PC may be held open for ten seconds.
const HOLD: u32 = 10_000;
const LIMIT: u32 = 25_000;
/// Nobody waits long for "stop".
const STOP_LIMIT: u32 = 8_000;
/// The PC measures every ten seconds, so nobody asks more often than this.
const FRESH: f64 = 5_000.0;
/// A question may come up just where the thumb is. Its yes wakes up after this.
const WAKES: i32 = 900;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Talk,
    Goals,
    Pc,
}

impl Screen {
    fn word(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Talk => "talk",
            Self::Goals => "goals",
            Self::Pc => "pc",
        }
    }
}

struct Page {
    phone: RefCell<Option<Paired>>,
    /// How much the clock of the PC is ahead, in milliseconds.
    ahead: Cell<f64>,
    /// The last line of the talk that is on the page.
    last: RefCell<Value>,
    screen: Cell<Screen>,
    /// How the PC was, and when this phone asked last, by its own clock.
    overview: RefCell<Option<Overview>>,
    looked: Cell<f64>,
    /// What the owner is asked to be sure of: a phone to forget, or `None` for the power of all.
    sure: RefCell<Option<words::Known>>,
    /// This page, as the PC knows it. A question is for it alone.
    session: RefCell<String>,
    /// The number of the key behind the owner's finger.
    finger: RefCell<Option<String>>,
    question: RefCell<Option<Question>>,
    /// When the question ends, by the clock of this phone.
    until: Cell<f64>,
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

    async fn open_session(&self) -> Result<(), Trouble> {
        let got: Value = self.ask("/api/session", &json!({}), LIMIT).await?;
        got["session"]
            .as_str()
            .unwrap_or_default()
            .clone_into(&mut self.session.borrow_mut());
        Ok(())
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
        let place: HtmlElement = part("talk")?;
        // Who reads further up is not pulled down.
        let below = place.scroll_height() - place.scroll_top() - place.client_height();
        place.set_text_content(None);
        for line in &talk.messages {
            let (class, who) = if line.from == "user" {
                ("line you", "You: ")
            } else {
                ("line he", "JARVIS: ")
            };
            place.append_child(&block(class, ("who", who), &line.text, true)?)?;
        }
        if talk.messages.is_empty() {
            place.append_child(&block("line he", ("who", ""), "Nothing was said yet.", true)?)?;
        }
        let is_first = self.last.borrow().is_null();
        *self.last.borrow_mut() = talk.messages.last().map(|line| line.id.clone()).unwrap_or_default();
        if is_first || below < 120 {
            place.set_scroll_top(place.scroll_height());
        }
        Ok(())
    }

    async fn load_goals(&self) -> Result<(), Trouble> {
        let goals: Goals = self.ask("/api/goals", &json!({}), LIMIT).await?;
        let draw = || -> Done<()> {
            let place: HtmlElement = part("goals")?;
            place.set_text_content(None);
            let title = browser::document()?.create_element("h2")?;
            title.set_text_content(Some("Goals"));
            place.append_child(&title)?;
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

    /// How the PC is, for the first screen and its own one.
    async fn load_overview(&self) -> Result<(), Trouble> {
        if Date::now() - self.looked.get() < FRESH {
            return Ok(());
        }
        let now: Overview = self.ask("/api/overview", &json!({}), LIMIT).await?;
        self.looked.set(Date::now());
        *self.overview.borrow_mut() = Some(now);
        let _ = self.draw_overview(true);
        Ok(())
    }

    /// The phones, for the screen of the PC.
    async fn load_phones(self: &Rc<Self>) -> Result<(), Trouble> {
        let phones: words::Phones = self.ask("/api/phones", &json!({}), LIMIT).await?;
        let draw = || -> Done<()> {
            let place: HtmlElement = part("phones")?;
            place.set_text_content(None);
            #[allow(clippy::cast_precision_loss, reason = "exact for the next 200,000 years")]
            let now = self.now() as f64;
            for one in phones.phones {
                let about = words::about(&one, now, browser::clock);
                let all = block("phone", ("how", &about), &one.name, false)?;
                let button: HtmlElement = browser::document()?.create_element("button")?.dyn_into()?;
                button.set_text_content(Some("Forget"));
                button.set_attribute("aria-label", &format!("Forget {}", one.name))?;
                all.append_child(&button)?;
                place.append_child(&all)?;
                let page = self.clone();
                browser::when_clicked(&button, move || {
                    let _ = page.make_sure(Some(one.clone()));
                });
            }
            Ok(())
        };
        let _ = draw();
        Ok(())
    }

    /// Asks before something is taken away. `None`: the power of every phone.
    fn make_sure(&self, which: Option<words::Known>) -> Done<()> {
        let (title, text, yes) = match &which {
            Some(phone) => ("Forget this phone?", words::sure(phone), "Forget it"),
            None => (
                "Switch the phones' power off?",
                "Every phone may then only look and stop. An open question is answered with no. What JARVIS works on now \
                 goes on; STOP ends that. Back on goes at the PC only: type \"phone power on\"."
                    .to_owned(),
                "Switch it off",
            ),
        };
        write("sure-title", title)?;
        write("sure-text", &text)?;
        write("sure-yes", yes)?;
        *self.sure.borrow_mut() = which;
        part::<HtmlDialogElement>("sure")?.show_modal()
    }

    /// The owner is sure.
    async fn take_away(self: &Rc<Self>) -> Result<(), Trouble> {
        let which = self.sure.borrow().clone();
        let (path, body) = match &which {
            Some(phone) => ("/api/forget", json!({"phone": phone.phone})),
            None => ("/api/power-off", json!({})),
        };
        let _: Value = self.ask(path, &body, STOP_LIMIT).await?;
        match which {
            // The PC does not know it any more, and the next question finds that out.
            Some(phone) if phone.mine => Ok(()),
            _ => self.load_phones().await,
        }
    }

    /// `is_now`: the PC said so just now. Otherwise it is the last that is known, and says so.
    fn draw_overview(&self, is_now: bool) -> Done<()> {
        let known = self.overview.borrow();
        let Some(now) = known.as_ref() else {
            return Ok(());
        };
        mark("numbers", if is_now { "now" } else { "old" })?;
        let when = now.at.map(browser::clock);
        let when = match (when, is_now) {
            (None, true) => "The PC has measured nothing yet.".to_owned(),
            (None, false) => "Not connected.".to_owned(),
            (Some(at), true) => format!("Measured at {at}"),
            (Some(at), false) => format!("Not connected. This is how it was at {at}."),
        };
        write("measured", &when)?;
        write("glance-when", if is_now { "" } else { &when })?;
        let all = meters(now);
        let glance: HtmlElement = part("glance-numbers")?;
        glance.set_text_content(None);
        // The first disk is the one Windows lives on.
        for one in all.iter().take(3) {
            glance.append_child(&small(one)?)?;
        }
        let place: HtmlElement = part("meters")?;
        place.set_text_content(None);
        for one in &all {
            place.append_child(&large(one)?)?;
        }
        for (id, rows) in [("himself", himself(now)), ("at-work", at_work(now))] {
            let place: HtmlElement = part(id)?;
            place.set_text_content(None);
            for row in &rows {
                place.append_child(&line(row)?)?;
            }
        }
        let place: HtmlElement = part("warnings")?;
        place.set_text_content(None);
        for one in &now.alerts {
            place.append_child(&block(
                "warning",
                ("how", &browser::clock(one.at)),
                &one.message,
                false,
            )?)?;
        }
        #[allow(clippy::cast_precision_loss, reason = "exact for the next 200,000 years")]
        let fresh = lately(now, self.now() as f64).filter(|_| is_now);
        show("glance-warning", fresh.is_some())?;
        write("glance-warning", fresh.map_or("", |one| &one.message))
    }

    fn see(&self, screen: Screen) -> Done<()> {
        self.screen.set(screen);
        self.draw_screen()?;
        if screen == Screen::Talk {
            let talk: HtmlElement = part("talk")?;
            talk.set_scroll_top(talk.scroll_height());
        }
        Ok(())
    }

    /// A question stands in front of everything else.
    fn draw_screen(&self) -> Done<()> {
        let word = if self.question.borrow().is_some() {
            "ask"
        } else {
            self.screen.get().word()
        };
        mark("screen", word)
    }

    /// The question that waits now, or none.
    fn draw_question(self: &Rc<Self>, asked: Option<Question>) -> Done<()> {
        let is_same = asked.as_ref().map(|one| &one.id) == self.question.borrow().as_ref().map(|one| &one.id);
        if let Some(asked) = &asked {
            #[allow(clippy::cast_precision_loss, reason = "two minutes")]
            self.until.set(Date::now() + asked.left as f64);
        }
        if is_same {
            return Ok(());
        }
        let was_open = self.question.replace(asked.clone()).is_some();
        let Some(asked) = asked else {
            if was_open {
                self.see(Screen::Talk)?;
            }
            return Ok(());
        };
        write("ask-what", &format!("{}?", asked.action))?;
        write("ask-target", &asked.target)?;
        write("ask-effect", &asked.effect)?;
        write("ask-risk", &asked.risk())?;
        write("ask-why", &asked.why())?;
        write("ask-details", asked.details.as_deref().unwrap_or_default())?;
        show("ask-more", asked.details.is_some())?;
        part::<HtmlDetailsElement>("ask-more")?.set_open(false);
        show("ask-critical", asked.code.is_some())?;
        write("ask-letters", asked.code.as_deref().unwrap_or_default())?;
        part::<HtmlInputElement>("ask-code")?.set_value("");
        let cannot = asked.cannot(self.finger.borrow().is_some());
        show("ask-cannot", cannot.is_some())?;
        write("ask-cannot", cannot.unwrap_or_default())?;
        show("yes", cannot.is_none())?;
        part::<web_sys::Element>("finger")?.toggle_attribute_with_force("hidden", !asked.finger)?;
        write(
            "yes-text",
            if asked.finger {
                "Yes, with fingerprint or face"
            } else {
                "Yes"
            },
        )?;
        mark("risk", &asked.risk.to_string())?;
        show("note", false)?;
        self.draw_screen()?;
        part::<HtmlElement>("ask")?.set_scroll_top(0);
        let buttons: [HtmlButtonElement; 2] = [part("yes")?, part("no")?];
        buttons.iter().for_each(|one| one.set_disabled(true));
        let (me, id) = (self.clone(), asked.id);
        spawn_local(async move {
            sleep(WAKES).await;
            buttons.iter().for_each(|one| one.set_disabled(false));
            while me.question.borrow().as_ref().is_some_and(|one| one.id == id) {
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "never below nought"
                )]
                let _ = write("ask-left", &left((me.until.get() - Date::now()).max(0.0) as u64));
                sleep(500).await;
            }
        });
        Ok(())
    }

    /// The owner's yes or no to the question on the page.
    async fn answer(self: &Rc<Self>, yes: bool) -> Result<(), String> {
        let Some(asked) = self.question.borrow().clone() else {
            return Ok(());
        };
        let code = part::<HtmlInputElement>("ask-code").map_or_else(|_| String::new(), |one| one.value());
        let code = code.trim().to_uppercase();
        if yes && asked.code.as_ref().is_some_and(|right| *right != code) {
            return Err("Type the letters you see, first.".into());
        }
        let mut body = json!({
            "session": *self.session.borrow(), "question": asked.id, "seal": asked.seal, "yes": yes, "code": code,
        });
        if yes && asked.finger {
            let known = self.finger.borrow().clone();
            let given = browser::finger(&words::unhex(&asked.seal), known.as_deref()).await;
            body["finger"] = given.map_err(|_| {
                "Your fingerprint or face was not confirmed, so nothing was approved. Try again, or say No.".to_owned()
            })?;
        }
        let done: Result<Value, Trouble> = self.ask("/api/answer", &body, LIMIT).await;
        done.map_err(|why| why.told())?;
        let _ = self.draw_question(None);
        Ok(())
    }

    /// What the owner wrote.
    async fn send(&self, text: &str) -> Result<(), Trouble> {
        if self.session.borrow().is_empty() {
            self.open_session().await?;
        }
        let body = |page: &Self| json!({"session": *page.session.borrow(), "text": text});
        let first = body(self);
        let mut done: Result<Value, Trouble> = self.ask("/api/ask", &first, LIMIT).await;
        if done == Err(Trouble::Session) {
            self.open_session().await?;
            let again = body(self);
            done = self.ask("/api/ask", &again, LIMIT).await;
        }
        done?;
        self.load_talk().await?;
        if let Ok(talk) = part::<HtmlElement>("talk") {
            talk.set_scroll_top(talk.scroll_height());
        }
        Ok(())
    }

    /// Follows JARVIS until the PC does not know this phone any more.
    async fn follow(self: &Rc<Self>) -> Done<()> {
        let (mut seen, mut failed) = ((String::new(), 0), 0);
        let page = browser::document()?;
        let mut noted = None;
        loop {
            if page.hidden() {
                sleep(1_000).await;
                continue;
            }
            let wait = if seen.1 == 0 { 0 } else { HOLD };
            let round = async {
                let order = json!({"after": seen.1, "wait": wait, "session": *self.session.borrow()});
                let now: Status = self.ask("/api/state", &order, LIMIT).await?;
                // First what waits for an answer, and then the rest.
                self.finger.borrow_mut().clone_from(&now.phone.finger);
                let _ = self.draw_question(now.phone.asked.clone());
                if now.phone.full && !now.phone.session {
                    self.open_session().await?;
                }
                self.load_talk().await?;
                match self.screen.get() {
                    Screen::Goals => self.load_goals().await?,
                    Screen::Home => self.load_overview().await?,
                    Screen::Pc => {
                        self.load_overview().await?;
                        self.load_phones().await?;
                    }
                    Screen::Talk => {}
                }
                Ok(now)
            };
            match round.await {
                Ok(now) => {
                    failed = 0;
                    write("state", &doing(&now))?;
                    mark("now", mood(&now))?;
                    mark("power", if now.phone.full { "full" } else { "look" })?;
                    show("power-off", now.phone.full)?;
                    show("is-off", now.phone.off)?;
                    let note = elsewhere(&now);
                    if note != noted {
                        show("note", false)?;
                        if let Some(note) = &note {
                            tell(note)?;
                        }
                        noted = note;
                    }
                    // After a new start of JARVIS the count begins again.
                    let is_new = now.boot != seen.0 && !seen.0.is_empty();
                    seen = (now.boot, if is_new { 0 } else { now.rev });
                }
                Err(Trouble::Unknown) => return Ok(()),
                Err(why) => {
                    failed += 1;
                    seen.1 = 0;
                    self.looked.set(0.0);
                    write("state", "Not connected")?;
                    mark("now", "away")?;
                    self.draw_overview(false)?;
                    tell(&why.told())?;
                    noted = Some(String::new());
                    sleep(pause(failed)).await;
                }
            }
        }
    }
}

/// A number of the PC on the first screen.
fn small(one: &Meter) -> Done<web_sys::Node> {
    let name = match (one.full, one.name.split_once(' ')) {
        (Some(_), _) if one.name == "Processor" => one.name.clone(),
        (Some(_), _) => format!("{} free", one.name),
        (None, _) => one.name.clone(),
    };
    block("number", ("how", &name), &one.number, false)
}

/// The same with how full it is.
fn large(one: &Meter) -> Done<web_sys::Node> {
    let number = block("number", ("how", &one.more), &one.number, false)?;
    let all = block("meter", ("name-of", &one.name), "", true)?;
    all.append_child(&number)?;
    if let Some(full) = one.full {
        let bar = browser::document()?.create_element("progress")?;
        bar.set_attribute("max", "100")?;
        bar.set_attribute("value", &format!("{full:.0}"))?;
        bar.set_attribute("aria-label", &format!("{}: {full:.0} percent full", one.name))?;
        bar.set_attribute("data-full", if full >= 90.0 { "much" } else { "some" })?;
        all.append_child(&bar)?;
    }
    Ok(all)
}

fn line(row: &Row) -> Done<web_sys::Node> {
    let class = match row.good {
        Some(true) => "row good",
        Some(false) => "row bad",
        None => "row",
    };
    block(class, ("name-of", &row.name), &row.is, true)
}

fn tell(text: &str) -> Done<()> {
    write("note", text)?;
    show("note", true)
}

/// How the owner's finger goes with the pairing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum With {
    Finger,
    /// The owner said so: this phone then gives no dangerous yes.
    Nothing,
}

/// Pairs this phone with the code that stands at the PC.
async fn pair(with: With) -> Result<Paired, String> {
    let word = |id: &str| part::<HtmlInputElement>(id).map(|one| one.value().trim().to_owned());
    let broke =
        |_: JsValue| "This browser cannot make or keep a key. On an iPhone use Safari, on Android Chrome.".to_owned();
    let (code, name) = (word("code").map_err(broke)?, word("name").map_err(broke)?);
    if code.len() != 6 || name.is_empty() {
        return Err("Type the six digits from the PC, and a name.".into());
    }
    let pair = browser::new_key().await.map_err(broke)?;
    let key = browser::public(&pair).await.map_err(broke)?;
    let mut body = json!({"code": code, "name": name, "key": key});
    if with == With::Finger {
        let without = |why: &str| {
            let _ = write(
                "without-why",
                &format!(
                    "{why} You can pair without it. Then this phone asks, looks and stops, \
                and says yes to small things; a dangerous yes stays at the PC."
                ),
            );
            let _ = show("without", true);
            why.to_owned()
        };
        if !browser::has_lock().await {
            return Err(without("This phone or browser has no fingerprint or face to ask for."));
        }
        let what = words::to_pair(&browser::host().map_err(broke)?, &code, &key);
        let given = browser::finger(&what, None).await;
        body["finger"] = given.map_err(|_| without("Your fingerprint or face was not confirmed."))?;
    }
    let told = browser::pair(&body.to_string()).await.map_err(|why| why.told())?;
    let told: Value = serde_json::from_str(&told).unwrap_or_default();
    let id = told["id"].as_str().ok_or("The answer of the PC was not understood.")?;
    let phone = Paired {
        id: id.to_owned(),
        key: pair.get_private_key(),
    };
    browser::keep(&phone).await.map_err(broke)?;
    Ok(phone)
}

/// Runs this at each click, and the button rests meanwhile.
fn on_press<F: Future<Output = ()> + 'static>(id: &'static str, work: impl Fn() -> F + 'static) -> Done<()> {
    on_click(id, move || {
        let (button, work) = (part::<HtmlButtonElement>(id), work());
        let busy = move |is_busy| button.iter().for_each(|button| button.set_disabled(is_busy));
        busy(true);
        spawn_local(async move {
            work.await;
            busy(false);
        });
    })
}

/// The four looks. The owner's choice stays on this phone.
fn look(which: &str) -> Done<()> {
    let back = match which {
        "film" => "#03080f",
        "chat" => "#1b2145",
        "day" => "#ffffff",
        _ => "#03070d",
    };
    let page = browser::document()?;
    if let Some(root) = page.document_element() {
        root.set_attribute("data-look", which)?;
    }
    if let Some(bar) = page.query_selector("meta[name=theme-color]")? {
        bar.set_attribute("content", back)?;
    }
    for one in browser::all("#looks [data-to]")? {
        let is_it = one.get_attribute("data-to").as_deref() == Some(which);
        one.set_attribute("aria-pressed", if is_it { "true" } else { "false" })?;
    }
    Ok(())
}

fn hear_the_looks() -> Done<()> {
    let chosen = browser::kept_look().filter(|look| ["core", "film", "chat", "day"].contains(&look.as_str()));
    look(chosen.as_deref().unwrap_or("core"))?;
    for one in browser::all("#looks [data-to]")? {
        let which = one.get_attribute("data-to").unwrap_or_default();
        browser::when_clicked(&one, move || {
            let _ = look(&which);
            browser::keep_look(&which);
        });
    }
    on_click("to-look", || {
        let _ = part::<HtmlDialogElement>("looks").map(|looks| looks.show_modal());
    })?;
    on_click("looks-close", || {
        let _ = part::<HtmlDialogElement>("looks").map(|looks| looks.close());
    })
}

/// Everything that can be pressed while the phone is paired.
fn hear_the_buttons(page: &Rc<Page>) -> Done<()> {
    for (id, screen) in [
        ("to-home", Screen::Home),
        ("to-talk", Screen::Talk),
        ("to-goals", Screen::Goals),
        ("glance", Screen::Pc),
    ] {
        let page = page.clone();
        on_click(id, move || {
            if page.phone.borrow().is_none() || page.question.borrow().is_some() {
                return;
            }
            let _ = page.see(screen);
            let page = page.clone();
            spawn_local(async move {
                let done = match screen {
                    Screen::Goals => page.load_goals().await,
                    Screen::Home => page.load_overview().await,
                    Screen::Pc => match page.load_overview().await {
                        Ok(()) => page.load_phones().await,
                        Err(why) => Err(why),
                    },
                    Screen::Talk => Ok(()),
                };
                if let Err(why) = done {
                    let _ = tell(&why.told());
                }
            });
        })?;
    }
    let sends = {
        let page = page.clone();
        move |text: String| {
            let page = page.clone();
            async move {
                let _ = show("note", false);
                let _ = page.see(Screen::Talk);
                let done = page.send(&text).await;
                if let Err(why) = &done {
                    let _ = tell(&why.told());
                }
                done.is_ok()
            }
        }
    };
    for idea in browser::all("#ideas button")? {
        let (sends, text) = (sends.clone(), idea.text_content().unwrap_or_default());
        browser::when_clicked(&idea, move || {
            let sent = sends(text.clone());
            spawn_local(async move {
                sent.await;
            });
        });
    }
    on_press("send", move || {
        let sends = sends.clone();
        async move {
            let Ok(place) = part::<HtmlTextAreaElement>("text") else {
                return;
            };
            let text = place.value().trim().to_owned();
            // What did not arrive stays in the box.
            if !text.is_empty() && sends(text).await {
                place.set_value("");
            }
        }
    })?;
    for (id, yes) in [("yes", true), ("no", false)] {
        let page = page.clone();
        on_press(id, move || {
            let page = page.clone();
            async move {
                let _ = show("note", false);
                if let Err(why) = page.answer(yes).await {
                    let _ = tell(&why);
                }
            }
        })?;
    }
    {
        let page = page.clone();
        on_click("power-off", move || {
            let _ = page.make_sure(None);
        })?;
    }
    on_click("sure-no", || {
        let _ = part::<HtmlDialogElement>("sure").map(|sure| sure.close());
    })?;
    {
        let page = page.clone();
        on_press("sure-yes", move || {
            let page = page.clone();
            async move {
                let _ = show("note", false);
                let done = page.take_away().await;
                let _ = part::<HtmlDialogElement>("sure").map(|sure| sure.close());
                if let Err(why) = done {
                    let _ = tell(&why.told());
                }
            }
        })?;
    }
    for id in ["stop", "stop-small"] {
        let page = page.clone();
        on_press(id, move || {
            let page = page.clone();
            async move {
                let _ = write("stop", "Stopping …");
                let done: Result<Value, Trouble> = page.ask("/api/stop", &json!({}), STOP_LIMIT).await;
                match done {
                    Ok(_) => {
                        let _ = write("stop", "JARVIS was told to stop");
                    }
                    Err(why) => {
                        let _ = write("stop", "STOP did not arrive. Tap again");
                        let _ = tell(&format!("STOP did not arrive. {}", why.told()));
                    }
                }
                sleep(2_500).await;
                let _ = write("stop", "STOP");
            }
        })?;
    }
    Ok(())
}

async fn run(page: Rc<Page>) -> Done<()> {
    hear_the_looks()?;
    write("hello", words::hello(Date::new_0().get_hours()))?;
    *page.phone.borrow_mut() = browser::kept().await?;
    let ready = Rc::new(browser::Bell::default());
    for (id, with) in [("do-pair", With::Finger), ("pair-without", With::Nothing)] {
        let (page, ready) = (page.clone(), ready.clone());
        on_press(id, move || {
            let (page, ready) = (page.clone(), ready.clone());
            async move {
                match pair(with).await {
                    Ok(phone) => {
                        *page.phone.borrow_mut() = Some(phone);
                        let _ = show("note", false);
                        let _ = show("without", false);
                        ready.ring();
                    }
                    Err(why) => {
                        let _ = tell(&why);
                    }
                }
            }
        })?;
    }
    hear_the_buttons(&page)?;
    if let Ok(now) = browser::time().await {
        page.set_clock(now);
    }
    loop {
        if page.phone.borrow().is_none() {
            mark("screen", "pair")?;
            write("state", "Not paired")?;
            ready.wait().await;
        }
        page.see(Screen::Home)?;
        page.follow().await?;
        *page.phone.borrow_mut() = None;
        *page.question.borrow_mut() = None;
        *page.last.borrow_mut() = Value::Null;
        // Nothing of the PC stays on a phone it does not know any more.
        *page.overview.borrow_mut() = None;
        page.looked.set(0.0);
        for id in [
            "talk",
            "goals",
            "glance-numbers",
            "meters",
            "himself",
            "at-work",
            "warnings",
            "glance-warning",
            "phones",
        ] {
            write(id, "")?;
        }
        page.session.borrow_mut().clear();
        mark("power", "look")?;
        mark("now", "ready")?;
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
        screen: Cell::new(Screen::Home),
        overview: RefCell::default(),
        looked: Cell::new(0.0),
        sure: RefCell::default(),
        session: RefCell::default(),
        finger: RefCell::default(),
        question: RefCell::default(),
        until: Cell::new(0.0),
    });
    spawn_local(async move {
        if run(page).await.is_err() {
            let _ = tell("This browser lacks something the page needs. On an iPhone use Safari, on Android Chrome.");
        }
    });
}
