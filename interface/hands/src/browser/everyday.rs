//! The owner's everyday Chrome (`control/everydayChrome.ts`). JARVIS can show a
//! page there and nothing else: Chrome's own program with the address, which
//! hands it to the Chrome that runs. Only addresses that JARVIS built itself, of
//! the sites it knows. Nothing of that Chrome is read.

use std::process::Stdio;
use std::time::Duration;

use jarvis_base::Url;
use jarvis_base::settings::Settings;
use tokio::process::Command;
use tokio::time::timeout;

use crate::run::environment;

pub struct Everyday {
    program: Option<String>,
    /// Its starter hands the address over, and ends.
    pub to_hand_over: Duration,
}

/// Why an address is not shown.
pub fn problem(url: &str, hosts: &[String]) -> Option<String> {
    let Ok(url) = Url::parse(url) else {
        return Some("not a web address".into());
    };
    let host = url.host_str().unwrap_or_default().to_lowercase();
    Some(if url.scheme() != "https" {
        "only https addresses are opened".into()
    } else if !url.username().is_empty() || url.password().is_some_and(|word| !word.is_empty()) {
        "an address with a user name or password is not opened".into()
    } else if url.port().is_some() {
        "an address with a port is not opened".into()
    } else if !hosts.contains(&host) {
        format!("{host} is not one of the sites JARVIS builds addresses for")
    } else {
        return None;
    })
}

impl Everyday {
    pub fn new(settings: &Settings) -> Self {
        Self {
            program: super::chrome::program(settings).map(|program| program.to_string_lossy().into_owned()),
            to_hand_over: Duration::from_millis(1_500),
        }
    }

    /// # Errors
    /// It is not shown, or may not be.
    pub async fn show(&self, url: &str, hosts: &[String]) -> Result<(), String> {
        if let Some(why) = problem(url, hosts) {
            return Err(format!("Not opened: {why}."));
        }
        self.bring(Some(url)).await
    }

    /// Chrome itself, or a page of the guard's own list.
    ///
    /// # Errors
    /// It is not shown.
    pub async fn bring(&self, page: Option<&str>) -> Result<(), String> {
        let Some(program) = &self.program else {
            return Err(
                "Your everyday Chrome was not found on this PC. Set JARVIS_CHROME_PATH in .env to the full path of \
                 chrome.exe."
                    .into(),
            );
        };
        tracing::info!("showing {} in the everyday Chrome", page.unwrap_or("a window"));
        let mut command = Command::new(program);
        command.args(page).env_clear().envs(environment());
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        command.creation_flags(0x0000_0208); // detached, a group of its own
        #[cfg(unix)]
        command.process_group(0);
        let mut child = command
            .spawn()
            .map_err(|e| format!("Chrome could not be started: {e}"))?;
        match timeout(self.to_hand_over, child.wait()).await {
            Ok(Ok(status)) if status.code().is_some_and(|code| code != 0) => Err(format!(
                "Chrome's launcher exited with code {}, so the page may not have opened.",
                status.code().unwrap_or_default()
            )),
            Ok(Err(e)) => Err(format!("Chrome could not be started: {e}")),
            // It took it, or it is the Chrome itself and stays.
            _ => Ok(()),
        }
    }
}
