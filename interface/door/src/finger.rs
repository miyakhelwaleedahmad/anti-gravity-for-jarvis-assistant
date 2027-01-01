//! The owner's fingerprint or face, by the phone's own lock (WebAuthn).
//!
//! The phone looks at the finger or the face itself. Here arrives a signature of
//! a key that the phone uses only after that, and the sign "the user was
//! verified" inside what is signed. No picture, no template and no fingerprint
//! ever leaves the phone; this PC keeps a number and a public key.
//!
//! What is signed is the seal of one question (`jarvis_guard::question`), so a
//! finger given for one thing counts for nothing else.

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

/// Somebody touched the phone.
const PRESENT: u8 = 0x01;
/// The phone's own lock said who it was.
const VERIFIED: u8 = 0x04;
/// A new key is in it.
const HAS_KEY: u8 = 0x40;
/// A P-256 key as every phone writes it (COSE): up to x, and between x and y.
const KEY_X: &[u8] = &[0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20];
const KEY_Y: &[u8] = &[0x22, 0x58, 0x20];

/// The key behind the owner's finger on one phone: its number, and its public half.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finger {
    id: String,
    key: String,
}

fn sum(parts: &[&[u8]]) -> [u8; 32] {
    let mut sum = Sha256::new();
    for part in parts {
        sum.update(part);
    }
    sum.finalize().into()
}

/// What the finger signs when the phone is paired: this PC, its code, and the phone's own key.
pub fn to_pair(host: &str, code: &str, key: &str) -> [u8; 32] {
    sum(&[format!("jarvis-finger-1\n{host}\n{code}\n{key}").as_bytes()])
}

fn bytes(of: &Value, name: &str) -> Option<Vec<u8>> {
    STANDARD.decode(of[name].as_str()?).ok()
}

/// What the browser says of itself: for this page, and for this one thing.
fn is_for(client: &[u8], kind: &str, host: &str, challenge: &[u8]) -> bool {
    let client: Value = serde_json::from_slice(client).unwrap_or_default();
    client["type"] == kind
        && client["challenge"] == URL_SAFE_NO_PAD.encode(challenge)
        && client["origin"].as_str().and_then(|from| from.strip_prefix("https://")) == Some(host)
        && client["crossOrigin"] != true
}

/// For this PC, and the phone's lock knew the owner. What follows is left.
fn verified<'d>(data: &'d [u8], host: &str, also: u8) -> Option<&'d [u8]> {
    let (site, rest) = data.split_at_checked(32)?;
    let (flags, rest) = rest.split_first()?;
    let needed = PRESENT | VERIFIED | also;
    let holds = site == sum(&[host.as_bytes()]) && flags & needed == needed;
    // Four bytes are a count, which phones leave at nought. A yes cannot be
    // used twice all the same: its question is gone.
    rest.get(4..).filter(|_| holds)
}

impl Finger {
    /// A new one, from what the phone sent while it was paired.
    pub fn new(asked: &Value, host: &str, challenge: &[u8]) -> Option<Self> {
        let (data, client) = (bytes(asked, "data")?, bytes(asked, "client")?);
        if !is_for(&client, "webauthn.create", host, challenge) {
            return None;
        }
        // The maker's number of the phone's lock, the length of the key's number, and that.
        let rest = verified(&data, host, HAS_KEY)?.get(16..)?;
        let (long, rest) = rest.split_first_chunk::<2>()?;
        let (id, rest) = rest.split_at_checked(u16::from_be_bytes(*long).into())?;
        let (x, rest) = rest.strip_prefix(KEY_X)?.split_first_chunk::<32>()?;
        let (y, _) = rest.strip_prefix(KEY_Y)?.split_first_chunk::<32>()?;
        (!id.is_empty()).then(|| Self {
            id: STANDARD.encode(id),
            key: STANDARD.encode([&[4], &x[..], &y[..]].concat()),
        })
    }

    /// The number of the key, which the phone wants to hear when it asks for the finger.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The owner gave the finger for just this.
    pub fn holds(&self, given: &Value, host: &str, challenge: &[u8]) -> bool {
        let check = || {
            let (data, client) = (bytes(given, "data")?, bytes(given, "client")?);
            let (signature, key) = (bytes(given, "signature")?, STANDARD.decode(&self.key).ok()?);
            verified(&data, host, 0)?;
            let is_ours = given["id"] == *self.id && is_for(&client, "webauthn.get", host, challenge);
            let signed = [&data[..], &sum(&[&client])].concat();
            let key = UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, key);
            (is_ours && key.verify(&signed, &signature).is_ok()).then_some(())
        };
        check().is_some()
    }
}
