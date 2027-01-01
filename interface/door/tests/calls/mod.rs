//! The PC with its door for the phone, and a phone that signs as the page does.

#![allow(dead_code, reason = "each test uses its part of it")]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_door::live::Live;
use jarvis_door::phone::{PhoneDoor, Phones, signed};
use jarvis_health::Time;
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _};
use serde_json::{Value, json};

use super::bench::{Got, Jarvis, NOON, call};

pub const HOST: &str = "home-pc.example.ts.net";

pub struct Pc {
    pub jarvis: Arc<Jarvis>,
    pub phones: Arc<Phones>,
    pub door: Arc<PhoneDoor>,
    pub data: PathBuf,
    pub now: Time,
    pub _stop: Stop,
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

pub async fn pc_with(settings: &[(&str, &str)]) -> Pc {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let count = COUNT.fetch_add(1, Ordering::SeqCst);
    let data = std::env::temp_dir().join(format!("jarvis-phone-{}-{count}", std::process::id()));
    let jarvis = Arc::new(Jarvis::default());
    jarvis.clock.store(NOON, Ordering::SeqCst);
    *jarvis.state.lock().unwrap() = ("IDLE".into(), false);
    let at = jarvis.clone();
    let now: Time = Arc::new(move || at.clock.load(Ordering::SeqCst));
    let live = Arc::new(Live::new(jarvis.clone(), now.clone()));
    let phones = Arc::new(Phones::open(&data, now.clone()).unwrap());
    let stop = Stop::new();
    let settings = Settings::of(settings.iter().copied());
    let door = PhoneDoor::open(0, jarvis.clone(), live, phones.clone(), now.clone(), &settings, &stop);
    let (door, _) = door.await.unwrap();
    Pc {
        jarvis,
        phones,
        door,
        data,
        now,
        _stop: stop,
    }
}

pub async fn pc() -> Pc {
    pc_with(&[("JARVIS_PHONE", "on")]).await
}

/// What Tailscale adds.
pub fn through_tailscale() -> Vec<(&'static str, String)> {
    vec![
        ("host", HOST.into()),
        ("x-forwarded-proto", "https".into()),
        ("tailscale-user-login", "owner@example.com".into()),
        ("content-type", "application/json".into()),
        ("origin", format!("https://{HOST}")),
    ]
}

pub fn with(mut headers: Vec<(&'static str, String)>, name: &'static str, value: &str) -> Vec<(&'static str, String)> {
    headers.retain(|(known, _)| *known != name);
    if !value.is_empty() {
        headers.push((name, value.into()));
    }
    headers
}

pub struct Phone {
    pub id: String,
    pub key: EcdsaKeyPair,
}

pub fn new_key() -> EcdsaKeyPair {
    let (kind, chance) = (&ECDSA_P256_SHA256_FIXED_SIGNING, SystemRandom::new());
    let made = EcdsaKeyPair::generate_pkcs8(kind, &chance).unwrap();
    EcdsaKeyPair::from_pkcs8(kind, made.as_ref(), &chance).unwrap()
}

impl Pc {
    pub async fn post(&self, path: &str, headers: &[(&str, String)], body: &Value) -> Got {
        call(self.door.port(), "POST", path, headers, Some(&body.to_string())).await
    }

    pub async fn pair_with(&self, code: &str, key: &EcdsaKeyPair) -> Got {
        let key = STANDARD.encode(key.public_key().as_ref());
        let body = json!({"code": code, "name": "My phone", "key": key});
        self.post("/api/pair", &through_tailscale(), &body).await
    }

    pub async fn pair(&self) -> Phone {
        let key = new_key();
        let got = self.pair_with(&self.phones.code(), &key).await;
        assert_eq!(got.status, 200, "{got:?}");
        let id = got.json()["id"].as_str().unwrap().to_owned();
        Phone { id, key }
    }

    pub fn at(&self) -> u64 {
        u64::try_from((self.now)()).unwrap()
    }
}

impl Phone {
    pub fn signs(&self, path: &str, sent_at: u64, once: &str, body: &Value) -> Vec<(&'static str, String)> {
        let words = signed(HOST, path, sent_at, once, body.to_string().as_bytes());
        let signature = self.key.sign(&SystemRandom::new(), words.as_bytes()).unwrap();
        let mut headers = through_tailscale();
        headers.extend([
            ("x-phone", self.id.clone()),
            ("x-sent", sent_at.to_string()),
            ("x-once", once.to_owned()),
            ("x-signature", STANDARD.encode(signature.as_ref())),
        ]);
        headers
    }

    pub async fn asks(&self, pc: &Pc, path: &str, once: &str, body: Value) -> Got {
        pc.post(path, &self.signs(path, pc.at(), once, &body), &body).await
    }
}

/// Another one each time, and long enough.
pub fn once() -> String {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    format!("{:032}", COUNT.fetch_add(1, Ordering::SeqCst))
}
