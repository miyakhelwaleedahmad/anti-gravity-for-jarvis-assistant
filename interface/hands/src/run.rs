//! Another program at work: with a time limit, without a window, and without any
//! of JARVIS's keys in its environment (`system/childEnv.ts`).

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use jarvis_base::hits;
use jarvis_base::stop::Stop;
use tokio::io::{AsyncRead, AsyncReadExt as _};
use tokio::process::Command;

/// What a program may write before it is stopped.
const MOST_OUTPUT: u64 = 8 * 1024 * 1024;

/// What a program needs to run: where things are, and the language. Nothing else.
const PASSED: &str = " path pathext systemroot systemdrive windir comspec os processor_architecture \
    processor_identifier number_of_processors psmodulepath home userprofile homedrive homepath username user logname \
    userdomain appdata localappdata programdata programfiles programfiles(x86) programw6432 commonprogramfiles \
    commonprogramfiles(x86) commonprogramw6432 public allusersprofile temp tmp tmpdir lang language tz term shell \
    colorterm no_color force_color node_env nvm_dir nvm_home nvm_symlink pnpm_home npm_config_cache npm_config_prefix \
    java_home python pythonpath pythonhome virtual_env conda_prefix pyenv_root gopath goroot cargo_home rustup_home \
    dotnet_root git_terminal_prompt git_askpass ssh_askpass ssh_auth_sock git_ssh git_ssh_command ci browser port \
    display wayland_display xdg_runtime_dir dbus_session_bus_address ";

/// Whether another program gets this setting. One whose name speaks of a key does not.
pub fn is_passed(name: &str) -> bool {
    let is_key = hits!(
        r"(TOKEN|SECRET|PASSWORD|PASSWD|PASS$|API_?KEY|_KEY$|^KEY$|CREDENTIAL|PRIVATE|AUTH|COOKIE|SESSION)",
        "i",
        name
    );
    let name = name.to_lowercase();
    !is_key && !name.contains(' ') && (PASSED.contains(&format!(" {name} ")) || name.starts_with("lc_"))
}

/// The environment for another program.
pub fn environment() -> impl Iterator<Item = (String, String)> {
    let set =
        std::env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)));
    set.filter(|(name, _)| is_passed(name))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ran {
    /// 0: it went well.
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Ran {
    pub fn is_good(&self) -> bool {
        self.code == 0
    }

    /// Its last two lines, for the owner.
    pub fn last_words(&self) -> String {
        let text = if self.err.trim().is_empty() {
            &self.out
        } else {
            &self.err
        };
        let lines: Vec<&str> = text.trim().split('\n').collect();
        lines[lines.len().saturating_sub(2)..].join(" ")
    }
}

/// A program with its arguments as they are, and never through a shell.
#[derive(Clone, Copy, Debug)]
pub struct Program<'a> {
    pub name: &'a str,
    pub args: &'a [&'a str],
    pub folder: Option<&'a Path>,
    /// Settings on top of the usual ones.
    pub with: &'a [(&'a str, &'a str)],
    pub limit: Duration,
}

async fn read(from: impl AsyncRead + Unpin) -> (Vec<u8>, bool) {
    let mut bytes = Vec::new();
    let _ = from.take(MOST_OUTPUT + 1).read_to_end(&mut bytes).await;
    let whole = bytes.len() as u64 <= MOST_OUTPUT;
    (bytes, whole)
}

impl Program<'_> {
    /// Until it ends, the time is up or `stop` comes. Then it is ended.
    ///
    /// # Errors
    /// It could not start, it took too long, or it wrote too much.
    pub async fn run(&self, stop: &Stop) -> Result<Ran, String> {
        let mut command = Command::new(self.name);
        command
            .args(self.args)
            .env_clear()
            .envs(environment())
            .envs(self.with.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(folder) = self.folder {
            command.current_dir(folder);
        }
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // no window
        let mut child = command
            .spawn()
            .map_err(|e| format!("{} could not start: {e}", self.name))?;
        let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
            return Err(format!("{} could not be heard", self.name));
        };
        let work = async {
            // Whoever is over the limit first ends it; the other pipe closes then.
            let all = async { tokio::join!(read(out), read(err)) };
            let (out, err) = all.await;
            if !(out.1 && err.1) {
                return Err(format!("{} wrote more than {} MB", self.name, MOST_OUTPUT >> 20));
            }
            let status = child.wait().await.map_err(|e| format!("{}: {e}", self.name))?;
            let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
            Ok(Ran {
                code: status.code().unwrap_or(-1),
                out: text(&out.0),
                err: text(&err.0),
            })
        };
        match stop.within(self.limit, self.name, work).await {
            Ok(done) => done,
            // The program ends with `child`.
            Err(fault) => Err(fault.to_string()),
        }
    }
}
