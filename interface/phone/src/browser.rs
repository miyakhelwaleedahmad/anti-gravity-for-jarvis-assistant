//! The browser's own parts: the page's elements, the key that cannot leave the
//! phone, the place where it is kept, and the line to the PC.

use std::cell::RefCell;
use std::fmt::Debug;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use js_sys::futures::JsFuture;
use js_sys::{Array, Date, Function, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;
use web_sys::{
    AbortSignal, CryptoKey, CryptoKeyPair, Document, Element, HtmlElement, IdbDatabase, IdbOpenDbRequest, IdbRequest,
    IdbTransactionMode, Node, RequestInit, Response, SubtleCrypto, Window,
};

use crate::words::{Trouble, hex, signed};

const STORE: &str = "jarvis";
const KEYS: &str = "keys";
const ONE: &str = "phone";

pub type Done<T> = Result<T, JsValue>;

fn missing(what: impl Debug) -> JsValue {
    JsValue::from_str(&format!("{what:?} is missing"))
}

pub fn window() -> Done<Window> {
    web_sys::window().ok_or_else(|| missing("window"))
}

pub fn document() -> Done<Document> {
    window()?.document().ok_or_else(|| missing("document"))
}

/// One of the elements of `page/index.html`.
pub fn part<T: JsCast>(id: &str) -> Done<T> {
    let found = document()?.get_element_by_id(id).ok_or_else(|| missing(id))?;
    found.dyn_into().map_err(|_| missing(id))
}

pub fn write(id: &str, text: &str) -> Done<()> {
    let one: Element = part(id)?;
    // A reader aloud says it again only when it is another text.
    if one.text_content().as_deref() != Some(text) {
        one.set_text_content(Some(text));
    }
    Ok(())
}

pub fn show(id: &str, is_shown: bool) -> Done<()> {
    part::<HtmlElement>(id)?.set_hidden(!is_shown);
    Ok(())
}

/// A box with one small line and one text. Whatever comes from the PC goes in as text only.
pub fn block(class: &str, small: (&str, &str), text: &str, small_first: bool) -> Done<Node> {
    let page = document()?;
    let (outer, line) = (page.create_element("div")?, page.create_element("span")?);
    outer.set_class_name(class);
    line.set_class_name(small.0);
    line.set_text_content(Some(small.1));
    let text = page.create_text_node(text);
    if small_first {
        outer.append_child(&line)?;
        outer.append_child(&text)?;
    } else {
        outer.append_child(&text)?;
        outer.append_child(&line)?;
    }
    Ok(outer.into())
}

/// A time of the PC as this phone writes it: "13:04", and with the day when it is not today.
pub fn clock(at: f64) -> String {
    let (then, now) = (Date::new(&at.into()), Date::new_0());
    let time = format!("{:02}:{:02}", then.get_hours(), then.get_minutes());
    let day = |one: &Date| (one.get_date(), one.get_month(), one.get_full_year());
    if day(&then) == day(&now) {
        return time;
    }
    format!("{} on {}.{}.", time, then.get_date(), then.get_month() + 1)
}

/// Does something at each click, for as long as the page is there.
pub fn on_click(id: &str, work: impl FnMut() + 'static) -> Done<()> {
    when_clicked(&part(id)?, work);
    Ok(())
}

pub fn when_clicked(what: &HtmlElement, work: impl FnMut() + 'static) {
    let work = Closure::<dyn FnMut()>::new(work);
    what.set_onclick(Some(work.as_ref().unchecked_ref()));
    work.forget();
}

pub async fn sleep(ms: i32) {
    let wait = Promise::new(&mut |done, _| {
        if let Ok(window) = window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&done, ms);
        }
    });
    let _ = JsFuture::from(wait).await;
}

/// Somebody waits until it rings.
#[derive(Default)]
pub struct Bell(RefCell<Option<Function>>);

impl Bell {
    pub async fn wait(&self) {
        let wait = Promise::new(&mut |done, _| *self.0.borrow_mut() = Some(done));
        let _ = JsFuture::from(wait).await;
    }

    pub fn ring(&self) {
        if let Some(done) = self.0.borrow_mut().take() {
            let _ = done.call0(&JsValue::NULL);
        }
    }
}

/// The answer of the browser's own store.
async fn answer(request: &IdbRequest) -> Done<JsValue> {
    let wait = Promise::new(&mut |yes, no| {
        let done = {
            let request = request.clone();
            Closure::once_into_js(move || {
                let _ = yes.call1(&JsValue::NULL, &request.result().unwrap_or_default());
            })
        };
        request.set_onsuccess(Some(done.unchecked_ref()));
        request.set_onerror(Some(&no));
    });
    JsFuture::from(wait).await
}

async fn store() -> Done<IdbDatabase> {
    let all = window()?.indexed_db()?.ok_or_else(|| missing("indexedDB"))?;
    let open: IdbOpenDbRequest = all.open_with_u32(STORE, 1)?;
    let make = {
        let open = open.clone();
        Closure::once_into_js(move || {
            if let Ok(Ok(new)) = open.result().map(JsCast::dyn_into::<IdbDatabase>) {
                let _ = new.create_object_store(KEYS);
            }
        })
    };
    open.set_onupgradeneeded(Some(make.unchecked_ref()));
    answer(&open).await?.dyn_into()
}

fn subtle() -> Done<SubtleCrypto> {
    Ok(window()?.crypto()?.subtle())
}

fn object(fields: &[(&str, JsValue)]) -> Done<Object> {
    let one = Object::new();
    for (name, value) in fields {
        Reflect::set(&one, &JsValue::from_str(name), value)?;
    }
    Ok(one)
}

/// A key that signs and cannot be copied out of this browser.
pub async fn new_key() -> Done<CryptoKeyPair> {
    let kind = object(&[("name", "ECDSA".into()), ("namedCurve", "P-256".into())])?;
    let uses = Array::of2(&"sign".into(), &"verify".into());
    let made = subtle()?.generate_key_with_object(&kind, false, &uses)?;
    Ok(JsFuture::from(made).await?.unchecked_into())
}

/// Its public half, for the PC.
pub async fn public(pair: &CryptoKeyPair) -> Done<String> {
    let raw = subtle()?.export_key("raw", &pair.get_public_key())?;
    let raw = JsFuture::from(raw).await?;
    Ok(STANDARD.encode(Uint8Array::new(&raw).to_vec()))
}

/// The host of this page: the PC's name in Tailscale.
pub fn host() -> Done<String> {
    window()?.location().host()
}

fn bytes(of: &[u8]) -> JsValue {
    Uint8Array::from(of).into()
}

fn read(from: &JsValue, name: &str) -> Done<String> {
    let found = Reflect::get(from, &name.into())?;
    if found.is_undefined() || found.is_null() {
        return Err(missing(name));
    }
    Ok(STANDARD.encode(Uint8Array::new(&found).to_vec()))
}

/// Whether the phone has a lock that knows its owner by fingerprint or face.
pub async fn has_lock() -> bool {
    let asked = async {
        // An old browser does not have it at all.
        let kind = Reflect::get(&window()?.into(), &"PublicKeyCredential".into())?;
        let asks: Function =
            Reflect::get(&kind, &"isUserVerifyingPlatformAuthenticatorAvailable".into())?.dyn_into()?;
        JsFuture::from(asks.call0(&kind)?.dyn_into::<Promise>()?).await
    };
    asked.await.is_ok_and(|has| has.is_truthy())
}

/// Asks the phone's own lock for the owner: fingerprint or face. Of that
/// nothing comes here; the lock gives a signature, and it signs `what`.
/// Without `known` it makes a new key.
pub async fn finger(what: &[u8], known: Option<&str>) -> Done<serde_json::Value> {
    let site = window()?.location().hostname()?;
    let locks = window()?.navigator().credentials();
    let text = |text: &str| JsValue::from_str(text);
    let minute = || JsValue::from_f64(60_000.0);
    let asked = if let Some(known) = known {
        let id = STANDARD.decode(known).map_err(|_| missing("the key's number"))?;
        let key = object(&[
            ("type", text("public-key")),
            ("id", bytes(&id)),
            ("transports", Array::of1(&text("internal")).into()),
        ])?;
        let wish = object(&[
            ("challenge", bytes(what)),
            ("rpId", text(&site)),
            ("allowCredentials", Array::of1(&key).into()),
            ("userVerification", text("required")),
            ("timeout", minute()),
        ])?;
        let wish = object(&[("publicKey", wish.into())])?;
        locks.get_with_options(wish.unchecked_ref())?
    } else {
        let mut number = [0; 16];
        window()?.crypto()?.get_random_values_with_u8_array(&mut number)?;
        let user = object(&[
            ("id", bytes(&number)),
            ("name", text("JARVIS")),
            ("displayName", text("JARVIS")),
        ])?;
        let kind = object(&[("type", text("public-key")), ("alg", JsValue::from_f64(-7.0))])?;
        // The lock of this phone itself, and no key on a stick or another device.
        let lock = object(&[
            ("authenticatorAttachment", text("platform")),
            ("userVerification", text("required")),
            ("residentKey", text("discouraged")),
        ])?;
        let wish = object(&[
            ("challenge", bytes(what)),
            ("rp", object(&[("id", text(&site)), ("name", text("JARVIS"))])?.into()),
            ("user", user.into()),
            ("pubKeyCredParams", Array::of1(&kind).into()),
            ("authenticatorSelection", lock.into()),
            ("attestation", text("none")),
            ("timeout", minute()),
        ])?;
        let wish = object(&[("publicKey", wish.into())])?;
        locks.create_with_options(wish.unchecked_ref())?
    };
    let given = JsFuture::from(asked).await?;
    let answer = Reflect::get(&given, &"response".into())?;
    let client = read(&answer, "clientDataJSON")?;
    if known.is_some() {
        return Ok(serde_json::json!({
            "id": read(&given, "rawId")?, "client": client, "data": read(&answer, "authenticatorData")?,
            "signature": read(&answer, "signature")?,
        }));
    }
    let data: Function = Reflect::get(&answer, &"getAuthenticatorData".into())?.dyn_into()?;
    let data = Uint8Array::new(&data.call0(&answer)?).to_vec();
    Ok(serde_json::json!({"client": client, "data": STANDARD.encode(data)}))
}

/// The look the owner chose on this phone.
pub fn kept_look() -> Option<String> {
    window().ok()?.local_storage().ok()??.get_item("look").ok()?
}

pub fn keep_look(look: &str) {
    if let Ok(Ok(Some(place))) = window().map(|window| window.local_storage()) {
        let _ = place.set_item("look", look);
    }
}

/// Marks the page, for its style.
pub fn mark(name: &str, value: &str) -> Done<()> {
    let body = document()?.body().ok_or_else(|| missing("body"))?;
    let name = format!("data-{name}");
    if body.get_attribute(&name).as_deref() != Some(value) {
        body.set_attribute(&name, value)?;
    }
    Ok(())
}

/// This phone, once it is paired.
#[derive(Clone)]
pub struct Paired {
    pub id: String,
    pub key: CryptoKey,
}

/// What was kept here, if this phone was paired before.
pub async fn kept() -> Done<Option<Paired>> {
    let place = store().await?.transaction_with_str(KEYS)?.object_store(KEYS)?;
    let one = answer(&place.get(&ONE.into())?).await?;
    if !one.is_object() {
        return Ok(None);
    }
    let of = |name: &str| Reflect::get(&one, &name.into());
    let id = of("id")?.as_string().ok_or_else(|| missing("the phone's id"))?;
    let key = of("key")?.dyn_into().map_err(|_| missing("the phone's key"))?;
    Ok(Some(Paired { id, key }))
}

pub async fn keep(phone: &Paired) -> Done<()> {
    let writes = IdbTransactionMode::Readwrite;
    let place = store()
        .await?
        .transaction_with_str_and_mode(KEYS, writes)?
        .object_store(KEYS)?;
    let one = object(&[("id", phone.id.as_str().into()), ("key", phone.key.clone().into())])?;
    answer(&place.put_with_key(&one, &ONE.into())?).await?;
    // The browser is asked not to clear it away; it may say no.
    if let Ok(asked) = window()?.navigator().storage().persist() {
        let _ = JsFuture::from(asked).await;
    }
    Ok(())
}

/// One call to the PC, without a signature yet.
struct Call<'a> {
    path: &'a str,
    body: Option<&'a str>,
    headers: Vec<(&'a str, String)>,
}

impl Call<'_> {
    async fn send(self, limit: u32) -> Result<String, Trouble> {
        let not_reached = |_| Trouble::NotReached;
        let asked = async {
            let how = RequestInit::new();
            how.set_method(if self.body.is_some() { "POST" } else { "GET" });
            how.set_signal(Some(&AbortSignal::timeout_with_u32(limit)));
            if let Some(body) = self.body {
                how.set_body(&body.into());
                let mut headers = vec![("Content-Type", JsValue::from("application/json"))];
                headers.extend(self.headers.iter().map(|(name, value)| (*name, JsValue::from(value))));
                let headers = object(&headers)?;
                how.set_headers(&headers);
            }
            let got = JsFuture::from(window()?.fetch_with_str_and_init(self.path, &how)).await?;
            let got: Response = got.dyn_into()?;
            let text = JsFuture::from(got.text()?).await?.as_string().unwrap_or_default();
            Done::Ok((got.status(), text))
        };
        match asked.await.map_err(not_reached)? {
            (200..=299, text) => Ok(text),
            (status, text) => Err(Trouble::of(status, &text)),
        }
    }
}

/// Each element that fits.
pub fn all(which: &str) -> Done<Vec<HtmlElement>> {
    let found = document()?.query_selector_all(which)?;
    let found = (0..found.length()).filter_map(|n| found.item(n));
    Ok(found.filter_map(|one| one.dyn_into().ok()).collect())
}

/// The time of the PC.
pub async fn time() -> Result<u64, Trouble> {
    let call = Call {
        path: "/api/time",
        body: None,
        headers: Vec::new(),
    };
    let text = call.send(10_000).await?;
    let told: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    told["now"].as_u64().ok_or(Trouble::NoJarvis)
}

/// The first call of all; it carries the code, and is not signed.
pub async fn pair(body: &str) -> Result<String, Trouble> {
    let call = Call {
        path: "/api/pair",
        body: Some(body),
        headers: Vec::new(),
    };
    call.send(15_000).await
}

/// One order, signed by this phone.
pub async fn order(phone: &Paired, path: &str, body: &str, now: u64, limit: u32) -> Result<String, Trouble> {
    let signs = async {
        let window = window()?;
        let mut once = [0; 16];
        window.crypto()?.get_random_values_with_u8_array(&mut once)?;
        let once = hex(&once);
        let host = window.location().host()?;
        let how = object(&[("name", "ECDSA".into()), ("hash", "SHA-256".into())])?;
        let words = signed(&host, path, now, &once, body.as_bytes()).into_bytes();
        let made = subtle()?.sign_with_object_and_u8_array(&how, &phone.key, &words)?;
        let made = Uint8Array::new(&JsFuture::from(made).await?).to_vec();
        Done::Ok(vec![
            ("X-Phone", phone.id.clone()),
            ("X-Sent", now.to_string()),
            ("X-Once", once),
            ("X-Signature", STANDARD.encode(made)),
        ])
    };
    let refused = |_| Trouble::Refused("This phone could not sign the order.".into());
    let headers = signs.await.map_err(refused)?;
    Call {
        path,
        body: Some(body),
        headers,
    }
    .send(limit)
    .await
}
