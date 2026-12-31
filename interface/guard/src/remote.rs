//! Requests from another device: the owner's paired phone, through Tailscale.
//! Every port of JARVIS listens on this PC only, and this is the one rule for
//! that. What a request from elsewhere may do stands here, too; without the
//! owner's setting it is nothing (`security/remoteAccess.ts`).
//!
//! Never from elsewhere, whatever a device may do: saying yes, anything above
//! level 1, and changing permissions, devices or these rules.

use std::collections::{HashMap, HashSet};

use jarvis_base::fault::{Fault, Kind};
use jarvis_base::numbers::trim;
use jarvis_base::settings::Settings;

/// The highest risk a device could ever be given.
pub const HIGHEST_RISK: u8 = 1;
/// How old a signed request may be, in milliseconds.
pub const OLDEST: u64 = 60_000;

/// Only this PC.
///
/// # Errors
/// `Refused` for any other address.
pub fn only_this_pc(host: &str, service: &str) -> Result<(), Fault> {
    if ["127.0.0.1", "::1", "localhost"].contains(&trim(host).to_lowercase().as_str()) {
        return Ok(());
    }
    Err(Fault::new(
        Kind::Refused,
        format!(
            "{service} listens only on this PC (127.0.0.1, ::1 or localhost), not \"{host}\". Remote access is not available."
        ),
    ))
}

/// Off, until the owner writes `JARVIS_PHONE=on`.
#[must_use]
pub fn is_switched_on(settings: &Settings) -> bool {
    settings.is_on("JARVIS_PHONE")
}

#[derive(Clone, Debug, Default)]
pub struct Device {
    /// Of its key, written down when it was paired at the PC.
    pub fingerprint: String,
    pub revoked_at: Option<u64>,
    pub highest_risk: u8,
    pub tools: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    Tool,
    Approve,
    Admin,
    Status,
    Stop,
}

#[derive(Clone, Debug)]
pub struct Request {
    pub encrypted: bool,
    pub device: Option<String>,
    pub signed_by: Option<String>,
    pub signature_holds: bool,
    pub sent_at: u64,
    /// Used once.
    pub once: String,
    pub wants: Wants,
    pub tool: Option<String>,
    pub risk: Option<u8>,
}

/// What a request from elsewhere may do.
///
/// # Errors
/// Why not.
pub fn decide(
    request: &Request,
    devices: &HashMap<String, Device>,
    used: &mut HashSet<String>,
    now: u64,
    switched_on: bool,
) -> Result<&'static str, String> {
    let no = |why: &str| Err(why.to_owned());
    if !switched_on {
        return no("Remote access is not available.");
    }
    if !request.encrypted {
        return no("Remote requests need TLS.");
    }
    let Some(device) = request.device.as_ref().and_then(|id| devices.get(id)) else {
        return no("Unknown device.");
    };
    if device.revoked_at.is_some_and(|at| at <= now) {
        return no("This device was revoked.");
    }
    if !request.signature_holds || request.signed_by.as_ref() != Some(&device.fingerprint) {
        return no("The request is not signed by this device's key.");
    }
    if now.abs_diff(request.sent_at) > OLDEST {
        return no("The request is too old or from the future.");
    }
    if request.once.is_empty() || !used.insert(request.once.clone()) {
        return no("The request was already used.");
    }
    match request.wants {
        Wants::Approve => return no("Approvals are given at the PC only."),
        Wants::Admin => return no("Permissions, full control and devices are changed at the PC only."),
        Wants::Status => return Ok("Status is read-only."),
        Wants::Stop => return Ok("Stopping is always allowed."),
        Wants::Tool => {}
    }
    if !request.tool.as_ref().is_some_and(|tool| device.tools.contains(tool)) {
        return no("This device may not call that tool.");
    }
    let most = device.highest_risk.min(HIGHEST_RISK);
    if !request.risk.is_some_and(|risk| risk <= most) {
        return Err(format!("Remote calls are limited to risk level {most}."));
    }
    Ok("Within this device's tools and risk cap.")
}
