//! Web addresses: which ones JARVIS opens, which ones it asks about, and what
//! the words on a button make of a click (`security/browserPolicy.ts`).

use jarvis_base::numbers::trim;
use jarvis_base::pattern::Pattern;
use jarvis_base::text::first;
use jarvis_base::{Url, pattern};

pub const NOT_OBSERVED: &str = "JARVIS acts only on page elements it has looked at: read the page with \
    browser_page_structure, then use one of its references.";
pub const NO_CREDENTIALS: &str =
    "JARVIS does not type passwords, card numbers or one-time codes. Please type it yourself.";

pattern!(OWN_PC, r"^(localhost|127\.0\.0\.1|\[::1\])(:\d+)?([/?#]|$)", "i");
pattern!(HOST_AND_PORT, r"^[a-z0-9.-]+\.[a-z0-9-]+:\d+([/?#]|$)", "i");
pattern!(HAS_SCHEME, r"^[a-z][a-z0-9+.-]*:", "i");
pattern!(HAS_DOT, r"^[^\s/:]+\.[^\s/:]+([/?#:]|$)");

/// An address as it is typed ("example.com/x"), made whole ("https://example.com/x").
pub fn whole(raw: &str) -> String {
    let text = trim(raw);
    if OWN_PC.hits(text) {
        format!("http://{text}")
    } else if HOST_AND_PORT.hits(text) || (!HAS_SCHEME.hits(text) && HAS_DOT.hits(text)) {
        format!("https://{text}")
    } else {
        text.to_owned()
    }
}

/// Why JARVIS will not open `raw`. `blank_too`: an empty new tab is fine.
pub fn problem(raw: &str, blank_too: bool) -> Option<String> {
    let text = whole(raw);
    if blank_too && (text.is_empty() || text == "about:blank") {
        return None;
    }
    let Ok(url) = Url::parse(&text) else {
        return Some(format!("\"{}\" is not a web address.", first(&text, 80)));
    };
    if !matches!(url.scheme(), "http" | "https") {
        return Some(format!(
            "JARVIS opens only http and https addresses, not {}: ones.",
            url.scheme()
        ));
    }
    (!url.username().is_empty() || url.password().is_some_and(|p| !p.is_empty()))
        .then(|| "JARVIS does not open addresses with a user name or password in them.".to_owned())
}

fn host(raw: &str) -> Option<String> {
    Some(Url::parse(&whole(raw)).ok()?.host_str().unwrap_or("").to_lowercase())
}

pattern!(PRIVATE_V6, r"^(fc|fd)[0-9a-f]{2}:");
pattern!(V4, r"^(\d{1,3})\.(\d{1,3})\.\d{1,3}\.\d{1,3}$");

/// This PC, the network at home and the like: pages of a router or of a server
/// here, that a page JARVIS reads could try to make it open.
pub fn is_private(raw: &str) -> bool {
    let Some(host) = host(raw) else { return false };
    let host = host.strip_prefix('[').unwrap_or(&host);
    let host = host.strip_suffix(']').unwrap_or(host);
    if matches!(host, "localhost" | "0.0.0.0" | "::1" | "::")
        || [".localhost", ".local"].iter().any(|end| host.ends_with(end))
        || PRIVATE_V6.hits(host)
        || host.starts_with("fe80:")
    {
        return true;
    }
    let Some(hit) = V4.find(host) else { return false };
    let part = |n| hit.text(n).parse::<u16>().unwrap_or(u16::MAX);
    matches!(
        (part(1), part(2)),
        (0 | 10 | 127, _) | (172, 16..=31) | (192, 168) | (169, 254)
    )
}

/// The address's host stands in `text`: the owner's request, or an agent's task.
pub fn is_named(raw: &str, text: Option<&str>) -> bool {
    let (Some(text), Some(host)) = (text.filter(|t| !t.is_empty()), host(raw)) else {
        return false;
    };
    let text = text.to_lowercase();
    if text.contains(&host) {
        return true;
    }
    // "localhost:3000" or "port 3000" for a server on this PC.
    let port = Url::parse(&whole(raw)).ok().and_then(|u| u.port());
    is_private(raw)
        && port.is_some_and(|port| {
            Pattern::new(&format!(r"\b(?:localhost|port)\s*:?\s*{port}\b"), "").is_ok_and(|rule| rule.hits(&text))
        })
}

/// A level that something has by itself, and why. Level 0: nothing.
pub type Raise = Option<(u8, &'static str)>;

/// The level of opening `raw`, from where it points and who asked. No page and
/// no document read on the way can lower it.
///
/// `served_here`: an address of a server JARVIS itself started.
pub fn opening(raw: &str, request: Option<&str>, by_agent: bool, served_here: impl Fn(&str) -> bool) -> Raise {
    if raw.is_empty() || raw == "about:blank" {
        return None;
    }
    let private = is_private(raw);
    if private && served_here(raw) {
        return None;
    }
    if is_named(raw, request) {
        None
    } else if private {
        Some((2, "a local or private network address the request did not name"))
    } else if by_agent {
        Some((2, "an agent opening a site its task does not name"))
    } else {
        None
    }
}

pattern!(
    PAYS,
    r"\b(pay|pay now|payment|buy|buy now|purchase|place (?:your |my )?order|complete (?:your |my )?(?:order|purchase)|checkout|check out|donate|transfer|send money|confirm (?:and )?pay(?:ment)?)\b",
    "i"
);
pattern!(
    DELETES,
    r"\b(delete|remove|erase|deactivate|close (?:my |your )?account|unsubscribe|cancel (?:my |your )?(?:subscription|order|plan|account))\b",
    "i"
);
pattern!(
    SENDS,
    r"\b(send|submit|post|publish|share|reply|comment|tweet|upload|save|confirm|apply|sign ?up|register|log ?in|sign ?in|follow|like|subscribe|accept|book|reserve|vote|invite)\b",
    "i"
);

/// What the words on a button make of a click. They raise the risk, never lower it.
pub fn label(words: &str) -> Raise {
    if PAYS.hits(words) {
        Some((4, "the button pays, buys or sends money"))
    } else if DELETES.hits(words) {
        Some((3, "the button deletes, removes or cancels something"))
    } else if SENDS.hits(words) {
        Some((2, "the button sends, posts, saves or signs in"))
    } else {
        None
    }
}
