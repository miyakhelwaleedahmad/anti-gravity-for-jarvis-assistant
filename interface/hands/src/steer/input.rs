//! `control_keyboard` and `control_mouse` (`control/keyboardController.ts`,
//! `control/mouseController.ts`). Windows gives keys to the window in front, and
//! nobody can look afterwards what a program made of them.

use std::sync::Arc;
use std::time::Instant;

use jarvis_base::numbers::trim;
use jarvis_base::text::first;
use jarvis_models::talk::Later;
use jarvis_pc::input::{Button, Key};
use jarvis_tools::{Tool, Work};
use serde_json::Value;

use super::{Desktop, Done, Hand, action, may, no_such, number, told, word};
use crate::looks::ask;
use crate::report::said;

/// One after the other, until one is not taken.
async fn do_all(desktop: &Arc<dyn Desktop>, hands: Vec<Hand>) -> Result<(), String> {
    let done = ask(desktop, move |desktop| {
        hands.iter().try_for_each(|hand| desktop.hand(hand))
    });
    done.await.map_err(|why| why.to_string())
}

pub struct ControlKeyboard(pub Arc<dyn Desktop>);

/// Shortcuts that close something or run something.
const HARD: [&str; 6] = [
    "alt+f4",
    "ctrl+w",
    "win+r",
    "ctrl+shift+esc",
    "shift+delete",
    "ctrl+a+delete",
];

/// Whether the owner is asked about these keys, however they are written.
fn is_hard(keys: &[String]) -> bool {
    let plain: Vec<String> = keys
        .iter()
        .map(|key| match key.trim().to_lowercase().as_str() {
            "control" => "ctrl".to_owned(),
            "windows" => "win".into(),
            "escape" => "esc".into(),
            "del" => "delete".into(),
            key => key.replace(' ', ""),
        })
        .collect();
    let written = plain.join("+");
    let has = |key: &str| plain.iter().any(|one| one == key);
    HARD.iter()
        .any(|hard| written.contains(hard) || hard.contains(&written) || hard.split('+').all(has))
        || (has("ctrl") && has("f4"))
}

impl ControlKeyboard {
    fn key(&self, name: &str) -> Result<Vec<Key>, String> {
        let mut signs = trim(name).chars();
        let sign = signs.next().filter(|_| signs.next().is_none());
        let found = Key::named(name).map(|key| vec![key]).or_else(|| self.0.sign(sign?));
        found.ok_or_else(|| format!("I don't know a key \"{}\".", first(name, 40)))
    }

    /// The keys that are held, and then each of the others in turn: "ctrl, a,
    /// delete" is Ctrl+A and then Ctrl+Delete.
    fn shortcut(&self, keys: &[String]) -> Result<Vec<Hand>, String> {
        let (mut held, mut others) = (Vec::new(), Vec::new());
        for name in keys {
            match self.key(name)?.as_slice() {
                [key] if key.is_held() => held.push(*key),
                key => others.push(key.to_vec()),
            }
        }
        if held.is_empty() && others.is_empty() {
            return Err("Say which keys to press.".into());
        }
        if others.is_empty() {
            return Ok(vec![Hand::Press(held)]);
        }
        let press = |key: Vec<Key>| Hand::Press(held.iter().copied().chain(key).collect());
        Ok(others.into_iter().map(press).collect())
    }

    async fn hotkey(&self, work: &Work, keys: &[String]) -> Done {
        let written = keys.join("+");
        let hands = self.shortcut(keys)?;
        if is_hard(keys) {
            let what = format!("Shortcut: {written}");
            let effect = "Presses the keys in the window in front.";
            if !may(work, "Execute Dangerous Keyboard Shortcut", &what, effect, false).await {
                return Err(format!(
                    "Dangerous shortcut requires explicit confirmation and was denied: {written}"
                ));
            }
        }
        do_all(&self.0, hands).await?;
        Ok(format!("Pressed {written}"))
    }

    async fn press(&self, name: &str) -> Done {
        do_all(&self.0, vec![Hand::Press(self.key(name)?)]).await?;
        Ok(format!("Pressed key {name}"))
    }

    async fn write(&self, text: &str) -> Done {
        if text.is_empty() {
            return Err("There is no text to type.".into());
        }
        do_all(&self.0, vec![Hand::Write(text.to_owned())]).await?;
        Ok(format!("Typed text: {text}"))
    }
}

impl Tool for ControlKeyboard {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let (action, key, begun) = (action(&work.args), word(&work.args, "key"), Instant::now());
            let keys = work.args.get("keys").and_then(Value::as_array);
            let keys: Vec<String> = keys
                .iter()
                .flat_map(|all| all.iter().map(|key| said(Some(key))))
                .collect();
            let written = keys.join("+");
            let (called, about, done) = match action.as_str() {
                "type" => ("typeText", "keyboard", self.write(&word(&work.args, "text")).await),
                "press_key" => ("pressKey", key.as_str(), self.press(&key).await),
                "press_hotkey" => ("pressHotkey", written.as_str(), self.hotkey(&work, &keys).await),
                _ => return Err(no_such("keyboard", &action)),
            };
            Ok(told(&work, called, about, begun, &done).pretty())
        })
    }
}

pub struct ControlMouse(pub Arc<dyn Desktop>);

/// One step of the wheel.
const STEP: i32 = 120;

impl ControlMouse {
    async fn does(&self, work: &Work, action: &str) -> Option<(&'static str, String, Done)> {
        let two = |x: &str, y: &str| Ok::<_, String>((number(&work.args, x, 0)?, number(&work.args, y, 0)?));
        let click = |button| Hand::Click(button);
        let (called, clicks, did) = match action {
            "move" => ("moveMouse", vec![], "Moved the mouse to"),
            "click" => ("clickMouse", vec![click(Button::Left)], "Clicked at"),
            "right_click" => ("clickMouse", vec![click(Button::Right)], "Right-clicked at"),
            "double_click" => ("doubleClickMouse", vec![click(Button::Left); 2], "Double-clicked at"),
            "scroll" => {
                let amount = number(&work.args, "amount", 0);
                let about = word(&work.args, "amount");
                let done = match amount {
                    Err(why) => Err(why),
                    Ok(0) => Err("Say how far to scroll: more than 0 is up, less is down.".into()),
                    Ok(amount) => {
                        // A small number is meant as steps of the wheel.
                        let by = if amount.abs() < STEP / 2 { amount * STEP } else { amount };
                        let done = do_all(&self.0, vec![Hand::Wheel(by)]).await;
                        done.map(|()| format!("Scrolled the mouse by {amount}"))
                    }
                };
                return Some(("scrollMouse", about, done));
            }
            "drag" => {
                let places = two("fromX", "fromY").and_then(|from| Ok((from, two("toX", "toY")?)));
                let (about, done) = match places {
                    Err(why) => (String::new(), Err(why)),
                    Ok((from, to)) => {
                        let done = do_all(&self.0, vec![Hand::Drag(from, to)]).await;
                        let did = format!("Dragged from {}, {} to {}, {}", from.0, from.1, to.0, to.1);
                        (format!("{},{}->{},{}", from.0, from.1, to.0, to.1), done.map(|()| did))
                    }
                };
                return Some(("dragMouse", about, done));
            }
            _ => return None,
        };
        Some(match two("x", "y") {
            Err(why) => (called, String::new(), Err(why)),
            Ok((x, y)) => {
                let mut hands = vec![Hand::Go(x, y)];
                hands.extend(clicks);
                let done = do_all(&self.0, hands).await;
                (called, format!("{x},{y}"), done.map(|()| format!("{did} {x}, {y}")))
            }
        })
    }
}

impl Tool for ControlMouse {
    fn run(self: Arc<Self>, work: Work) -> Later<'static, Result<String, String>> {
        Box::pin(async move {
            let (action, begun) = (action(&work.args), Instant::now());
            let Some((called, about, done)) = self.does(&work, &action).await else {
                return Err(no_such("mouse", &action));
            };
            Ok(told(&work, called, &about, begun, &done).pretty())
        })
    }
}
