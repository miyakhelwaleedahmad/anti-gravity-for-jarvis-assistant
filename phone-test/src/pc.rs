//! What this program can see of the PC without a phone. It only asks; Tailscale
//! is asked with the two commands that change nothing.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::path::Path;
use std::process::Command;

use serde_json::Value;

use crate::line::is_open;
use crate::results::{How, List, State};

/// The ports of JARVIS: the phone, the window, the voice programs, his health.
pub const PORTS: [u16; 4] = [7791, 7790, 9000, 9001];

pub fn list() -> List {
    vec![
        (
            How::Pc,
            "own-data",
            "The test has a data folder of its own, not JARVIS's memory",
        ),
        (
            How::Pc,
            "own-notes",
            "The test does not use the owner's Obsidian notes or memory index",
        ),
        (
            How::Pc,
            "door",
            "JARVIS runs and his door for the phone is open on this PC",
        ),
        (
            How::Pc,
            "only-here",
            "No port of JARVIS can be reached at this PC's network addresses",
        ),
        (How::Pc, "tailscale", "Tailscale is connected"),
        (
            How::Pc,
            "serve",
            "Tailscale hands on the door of the phone and nothing else",
        ),
        (
            How::Pc,
            "funnel",
            "Tailscale Funnel is off: nothing is open to the internet",
        ),
    ]
}

pub type Said = (&'static str, State, String);

fn said(name: &'static str, good: bool, note: impl Into<String>) -> Said {
    (name, if good { State::Passed } else { State::Failed }, note.into())
}

/// JARVIS's own folder has a package.json; what is tested there would reach the owner's memory.
pub fn is_own_folder(folder: &Path) -> bool {
    folder.is_dir()
        && !folder
            .ancestors()
            .any(|one| one.join("package.json").is_file() && one.join("skills").is_dir())
}

/// In JARVIS's `.env` stands where the owner's notes are, and a setting that is
/// missing in the window is taken from there. So these must be set in the
/// window: to a folder of the test. Why not, if they are not.
pub fn leads_outside(folder: &Path, setting: impl Fn(&str) -> Option<String>) -> Option<String> {
    ["JARVIS_DATA_ROOT", "JARVIS_OBSIDIAN_VAULT", "JARVIS_VECTOR_STORE_DIR"]
        .into_iter()
        .find_map(|name| {
            let small = |text: &str| text.trim().replace('/', "\\").to_lowercase();
            let (all, value) = (small(&folder.to_string_lossy()), setting(name).unwrap_or_default());
            let rest = small(&value);
            let rest = rest.strip_prefix(all.trim_end_matches('\\'));
            let is_inside =
                rest.is_some_and(|rest| (rest.is_empty() || rest.starts_with('\\')) && !rest.contains(".."));
            (!is_inside).then(|| format!("{name} is not set to this folder in this window; see the guide"))
        })
}

fn tailscale(args: &[&str]) -> Option<String> {
    let usual = r"C:\Program Files\Tailscale\tailscale.exe";
    ["tailscale", usual].iter().find_map(|name| {
        let ran = Command::new(name).args(args).output().ok()?;
        ran.status
            .success()
            .then(|| String::from_utf8_lossy(&ran.stdout).into_owned())
    })
}

/// The address this PC has in the network it is in. Nothing is sent for it.
fn in_network() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()? {
        SocketAddr::V4(at) if !at.ip().is_loopback() && !at.ip().is_unspecified() => Some(*at.ip()),
        _ => None,
    }
}

fn all_named<'v>(value: &'v Value, name: &str, found: &mut Vec<&'v Value>) {
    match value {
        Value::Object(all) => all.iter().for_each(|(key, value)| {
            if key == name {
                found.push(value);
            }
            all_named(value, name, found);
        }),
        Value::Array(all) => all.iter().for_each(|value| all_named(value, name, found)),
        _ => {}
    }
}

/// What `tailscale serve status --json` says: where it leads, and whether the internet gets in.
#[derive(Debug, PartialEq, Eq)]
pub struct Serve {
    pub leads_to: Vec<String>,
    /// How the phone calls this PC. Only for the screen, never for the report.
    pub names: Vec<String>,
    pub funnel: bool,
}

pub fn serve(status: &Value) -> Serve {
    let (mut handlers, mut webs, mut tcp, mut funnels) = (vec![], vec![], vec![], vec![]);
    all_named(status, "Handlers", &mut handlers);
    all_named(status, "Web", &mut webs);
    all_named(status, "TCPForward", &mut tcp);
    all_named(status, "AllowFunnel", &mut funnels);
    let text = |value: &Value| value.as_str().map_or_else(|| value.to_string(), str::to_owned);
    // A handler that is no proxy shows files or a text of this PC.
    let mut leads_to: Vec<String> = handlers
        .iter()
        .filter_map(|all| all.as_object())
        .flat_map(|all| all.values())
        .map(|to| {
            to.get("Proxy")
                .map_or_else(|| "something that is no program".to_owned(), text)
        })
        .chain(tcp.iter().map(|to| text(to)))
        .collect();
    leads_to.sort();
    leads_to.dedup();
    let mut names: Vec<String> = webs
        .iter()
        .filter_map(|all| all.as_object())
        .flat_map(|all| all.keys())
        .map(|name| name.trim_end_matches(":443").to_owned())
        .collect();
    names.sort();
    names.dedup();
    let funnel = funnels
        .iter()
        .filter_map(|all| all.as_object())
        .any(|all| all.values().any(|on| on == &Value::Bool(true)));
    Serve {
        leads_to,
        names,
        funnel,
    }
}

pub fn serve_now() -> Option<Serve> {
    let status = tailscale(&["serve", "status", "--json"])?;
    serde_json::from_str(&status).ok().map(|status| serve(&status))
}

/// Android phones and iPhones of the owner's network that are connected now.
pub fn phones_in(status: &Value) -> Vec<&str> {
    let peers = status["Peer"].as_object().into_iter().flat_map(|all| all.values());
    peers
        .filter(|peer| peer["Online"] == true)
        .filter_map(|peer| peer["OS"].as_str())
        .filter(|os| matches!(os.to_lowercase().as_str(), "android" | "ios"))
        .collect()
}

fn status_now() -> Option<Value> {
    serde_json::from_str(&tailscale(&["status", "--json"])?).ok()
}

/// How many phones Tailscale sees now. `None`: it could not be asked.
pub fn phones_now() -> Option<usize> {
    status_now().map(|status| phones_in(&status).len())
}

/// Everything about the PC, each with a note that names no address.
pub fn look(folder: &Path, port: u16) -> Vec<Said> {
    let outside = leads_outside(folder, |name| std::env::var(name).ok());
    let mut all = vec![
        said(
            "own-data",
            is_own_folder(folder),
            if is_own_folder(folder) {
                ""
            } else {
                "this is JARVIS's own folder, or there is none"
            },
        ),
        said("own-notes", outside.is_none(), outside.unwrap_or_default()),
        said("door", is_open(Ipv4Addr::LOCALHOST, port), format!("port {port}")),
    ];
    let status = status_now();
    let tail = status.iter().flat_map(|status| {
        let own = status["Self"]["TailscaleIPs"].as_array().into_iter().flatten();
        own.filter_map(|ip| ip.as_str()?.parse::<Ipv4Addr>().ok())
    });
    let places: Vec<Ipv4Addr> = in_network().into_iter().chain(tail).collect();
    let mut ports = PORTS.to_vec();
    if !ports.contains(&port) {
        ports.push(port);
    }
    let reached: Vec<String> = ports
        .iter()
        .filter(|port| places.iter().any(|at| is_open(*at, **port)))
        .map(u16::to_string)
        .collect();
    all.push(match (places.len(), reached.is_empty()) {
        (0, _) => ("only-here", State::LeftOut, "this PC is in no network now".into()),
        (count, true) => said("only-here", true, format!("{count} address(es), {} ports", ports.len())),
        (_, false) => said("only-here", false, format!("open: {}", reached.join(", "))),
    });
    let is_on = status
        .as_ref()
        .is_some_and(|status| status["BackendState"] == "Running");
    all.push(said(
        "tailscale",
        is_on,
        if is_on { "" } else { "not connected, or not there" },
    ));
    match serve_now() {
        Some(serve) => {
            let right = [format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}")];
            let good = !serve.leads_to.is_empty() && serve.leads_to.iter().all(|to| right.contains(to));
            let note = match serve.leads_to.len() {
                0 => format!("nothing is handed on; type: tailscale serve {port}"),
                _ if good => format!("only port {port}"),
                _ => format!("it also leads to: {}", serve.leads_to.join(", ")),
            };
            all.push(said("serve", good, note));
            all.push(said(
                "funnel",
                !serve.funnel,
                if serve.funnel { "FUNNEL IS ON" } else { "" },
            ));
        }
        None => {
            all.push(said("serve", false, "Tailscale did not answer"));
            all.push(said("funnel", false, "Tailscale did not answer"));
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn where_tailscale_leads() {
        let web = |to: &str| json!({"home.x.ts.net:443": {"Handlers": {"/": {"Proxy": to}}}});
        let good = serve(&json!({"Foreground": {"a": {"Web": web("http://127.0.0.1:7791")}}}));
        assert_eq!(good.leads_to, ["http://127.0.0.1:7791"]);
        assert_eq!((good.names, good.funnel), (vec!["home.x.ts.net".to_owned()], false));
        let files =
            json!({"Web": {"a:443": {"Handlers": {"/": {"Path": "C:\\"}}}}, "TCP": {"22": {"TCPForward": "x:22"}}});
        assert_eq!(serve(&files).leads_to, ["something that is no program", "x:22"]);
        let open = json!({"Foreground": {"a": {"AllowFunnel": {"home.x.ts.net:443": true}}}});
        assert!(serve(&open).funnel && !serve(&json!({"AllowFunnel": {"a": false}})).funnel);
        assert!(serve(&json!({})).leads_to.is_empty());
    }

    #[test]
    fn only_phones_that_are_connected_count() {
        let peer = |os: &str, online: bool| json!({"OS": os, "Online": online});
        let all = json!({"Peer": {"a": peer("android", true), "b": peer("iOS", true), "c": peer("iOS", false), "d": peer("windows", true)}});
        let mut phones = phones_in(&all);
        phones.sort_unstable();
        assert_eq!(phones, ["android", "iOS"]);
        assert!(phones_in(&json!({"Peer": null})).is_empty());
    }

    #[test]
    fn the_notes_of_the_owner_stay_out() {
        let folder = Path::new(r"W:\jarvis-phone-test");
        let with = |notes: &'static str| {
            move |name: &str| {
                Some(match name {
                    "JARVIS_DATA_ROOT" => r"W:\jarvis-phone-test".to_owned(),
                    "JARVIS_OBSIDIAN_VAULT" => notes.to_owned(),
                    _ => r"w:/Jarvis-Phone-Test/index".to_owned(),
                })
            }
        };
        assert_eq!(leads_outside(folder, with(r"W:\jarvis-phone-test\no-notes")), None);
        for notes in [
            "",
            r"D:\My Notes",
            r"W:\jarvis-phone-test-2",
            r"W:\jarvis-phone-test\..\My Notes",
        ] {
            let why = leads_outside(folder, with(notes)).unwrap();
            assert!(
                why.starts_with("JARVIS_OBSIDIAN_VAULT") && !why.contains("My Notes"),
                "{why}"
            );
        }
        assert!(leads_outside(folder, |_| None).unwrap().starts_with("JARVIS_DATA_ROOT"));
    }

    /// What is not in the list is not in the report.
    #[test]
    fn everything_that_is_looked_at_is_in_the_list() {
        let (list, seen) = (list(), look(Path::new("not there"), 1));
        for (name, ..) in &seen {
            assert!(list.iter().any(|one| one.1 == *name), "{name}");
        }
        assert_eq!(seen.len(), list.len());
    }

    #[test]
    fn jarvis_own_folder_is_not_taken() {
        let folder = std::env::temp_dir().join(format!("phone-test-own-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("skills")).unwrap();
        assert!(is_own_folder(&folder));
        std::fs::write(folder.join("package.json"), "{}").unwrap();
        assert!(!is_own_folder(&folder) && !is_own_folder(&folder.join("skills")));
        assert!(!is_own_folder(&folder.join("not there")));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
