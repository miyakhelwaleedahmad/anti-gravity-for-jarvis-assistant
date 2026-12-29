//! What a program that JARVIS starts learns of JARVIS's own settings
//! (`system/childEnv.ts`): where things are, and never a key.

use crate::hits;

/// What a program needs to run: where things are, and the language. Nothing else.
const PASSED: &str = " path pathext systemroot systemdrive windir comspec os processor_architecture \
    processor_identifier number_of_processors psmodulepath home userprofile homedrive homepath username user logname \
    userdomain appdata localappdata programdata programfiles programfiles(x86) programw6432 commonprogramfiles \
    commonprogramfiles(x86) commonprogramw6432 public allusersprofile temp tmp tmpdir lang language tz term shell \
    colorterm no_color force_color node_env nvm_dir nvm_home nvm_symlink pnpm_home npm_config_cache npm_config_prefix \
    java_home python pythonpath pythonhome virtual_env conda_prefix pyenv_root gopath goroot cargo_home rustup_home \
    dotnet_root git_terminal_prompt git_askpass ssh_askpass ssh_auth_sock git_ssh git_ssh_command ci browser port \
    display wayland_display xdg_runtime_dir dbus_session_bus_address ";

/// A name that speaks of a key or a password.
pub fn is_secret(name: &str) -> bool {
    hits!(
        r"(TOKEN|SECRET|PASSWORD|PASSWD|PASS$|API_?KEY|_KEY$|^KEY$|CREDENTIAL|PRIVATE|AUTH|COOKIE|SESSION)",
        "i",
        name
    )
}

/// Whether another program gets this setting. One whose name speaks of a key does not.
pub fn is_passed(name: &str) -> bool {
    if is_secret(name) {
        return false;
    }
    let name = name.to_lowercase();
    !name.contains(' ') && (PASSED.contains(&format!(" {name} ")) || name.starts_with("lc_"))
}

/// The environment for another program.
pub fn environment() -> impl Iterator<Item = (String, String)> {
    let set =
        std::env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)));
    set.filter(|(name, _)| is_passed(name))
}
