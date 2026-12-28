//! Commands for a shell: how risky one is, whether it hides what it runs, and
//! which ones run at all. The rules stand here as they stand in
//! `security/permissionManager.ts`, `commandObfuscation.ts`,
//! `developerCommands.ts` and `core/commandSafety.ts`, letter for letter.

use std::sync::LazyLock;

use jarvis_base::numbers::trim;
use jarvis_base::pattern;
use jarvis_base::pattern::Pattern;
use jarvis_base::text::first;
use serde::Serialize;

macro_rules! rules {
    ($(#[$note:meta])* $name:ident, [$(($rule:expr, $flags:expr)),* $(,)?]) => {
        $(#[$note])*
        static $name: LazyLock<Vec<Pattern>> = LazyLock::new(|| vec![$(Pattern::fixed($rule, $flags)),*]);
    };
}

fn matching<'a>(rules: &'a [Pattern], text: &str) -> Option<&'a Pattern> {
    rules.iter().find(|rule| rule.hits(text))
}

// ── How risky ────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Class {
    SafeReadOnly,
    LowRisk,
    MediumRisk,
    /// Asked about. Also what nobody knows.
    HighRisk,
    /// Never runs.
    CriticalRisk,
}

impl Class {
    /// The risk level, 0 to 4.
    pub fn level(self) -> u8 {
        self as u8
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::SafeReadOnly => "SAFE_READ_ONLY",
            Self::LowRisk => "LOW_RISK",
            Self::MediumRisk => "MEDIUM_RISK",
            Self::HighRisk => "HIGH_RISK",
            Self::CriticalRisk => "CRITICAL_RISK",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Classed {
    pub class: Class,
    pub why: String,
}

const READS: [&str; 6] = ["dir", "ls", "type", "cat", "git status", "git diff"];
const LITTLE: [&str; 9] = [
    "git", "tsc", "eslint", "jest", "mocha", "ping", "curl", "nslookup", "tracert",
];

rules!(
    NEVER,
    [
        (r"format\s+[a-z]:", "i"),
        (r"diskpart", "i"),
        (r"dd\s+if=", "i"),
        (r"mimikatz", "i"),
        (r"sekurlsa", "i"),
        (r"lsadump", "i"),
        (r"procdump\s+.*lsass", "i"),
        (r"comsvcs.*minidump", "i"),
        (r"reg\s+delete\s+hklm\\system", "i"),
        (r"reg\s+delete\s+hklm\\software\\microsoft\\windows\s+nt", "i"),
        (r"remove-item\s+.*-recurse.*c:\\windows", "i"),
        (r"rd\s+\/s\s+\/q\s+c:\\windows", "i"),
        (r"del\s+\/s\s+\/f\s+.*c:\\windows", "i"),
        (r"sc\s+config\s+windefend\s+start=\s*disabled", "i"),
        (r"set-mppreference\s+.*-disablerealtimemonitoring\s+\$true", "i"),
        (r"netsh\s+advfirewall\s+set\s+allprofiles\s+state\s+off", "i"),
    ]
);
rules!(
    HIGH,
    [
        (r"\bdel\b|\bdelete\b", "i"),
        (r"\brm\s", "i"),
        (r"remove-item", "i"),
        (r"rmdir", "i"),
        (r"rd\s+\/s", "i"),
        (r"shutdown", "i"),
        (r"restart-computer", "i"),
        (r"stop-computer", "i"),
        (r"taskkill", "i"),
        (r"kill\s+\-", "i"),
        (r"stop-process", "i"),
        (r"\breg\s+(add|delete|import|export|load|unload)\b", "i"),
        (r"set-itemproperty.*hklm", "i"),
        (r"new-itemproperty.*hklm", "i"),
        (r"icacls", "i"),
        (r"cacls", "i"),
        (r"takeown", "i"),
        (r"set-acl", "i"),
        (r"attrib\s+.*[-+][rhs]", "i"),
        (r"netsh\s+portproxy", "i"),
        (r"enable-netfirewallrule", "i"),
        (r"disable-netfirewallrule", "i"),
        (r"new-netfirewallrule", "i"),
        (r"sc\s+(start|stop|config|delete)", "i"),
        (r"start-service", "i"),
        (r"stop-service", "i"),
        (r"restart-service", "i"),
        (r#">\s*['""]?c:\\windows\\"#, "i"),
        (r"copy\s+.*c:\\windows\\", "i"),
        (r"move\s+.*c:\\windows\\", "i"),
        (r"xcopy\s+.*c:\\windows\\", "i"),
        (r#">\s*['""]?c:\\program files\\"#, "i"),
        (r#">\s*['""]?c:\\system32\\"#, "i"),
        (r"schtasks\s+\/create", "i"),
        (r"net\s+user\s+.+\s+\/add", "i"),
        (r"net\s+localgroup\s+administrators", "i"),
        (r"add-localGroupmember", "i"),
        (r"powershell.*-enc\b", "i"),
        (r"powershell.*-encodedcommand", "i"),
        (r"invoke-expression", "i"),
        (r"iex\s*[(\[]", "i"),
        (r"downloadstring", "i"),
        (r"webclient.*download", "i"),
    ]
);
rules!(
    MEDIUM,
    [
        (r"^(npm|pnpm|npx|python|python3|node|tsx)(\s|$)", "i"),
        (r"npm\s+(install|uninstall|update|publish|run\s+build)", "i"),
        (r"pnpm\s+(install|remove|update|publish|run\s+build)", "i"),
        (r"pip\s+(install|uninstall)", "i"),
        (r"git\s+(commit|push|merge|rebase|reset|clean)", "i"),
        (r"powershell", "i"),
        (r"cmd\s*\/c", "i"),
        (r"start\s+cmd", "i"),
        (r"invoke-webrequest", "i"),
        (r"curl\b", "i"),
        (r"wget\b", "i"),
        (r"\bchoco\b", "i"),
        (r"\bscoop\b", "i"),
    ]
);
pattern!(SPACE, r"\s+", "g");

/// What nobody knows is asked about.
pub fn class(command: &str) -> Classed {
    let lower = trim(command).to_lowercase();
    let base = lower.split(is_space).next().unwrap_or("");
    let of = |class, why: String| Classed { class, why };
    if let Some(rule) = matching(&NEVER, command) {
        return of(
            Class::CriticalRisk,
            format!("Command matches critical danger pattern: {rule}"),
        );
    }
    if READS.contains(&base) || READS.contains(&lower.as_str()) {
        return of(
            Class::SafeReadOnly,
            "Command is on the safe read-only allowlist.".to_owned(),
        );
    }
    if let Some(rule) = matching(&HIGH, command) {
        return of(Class::HighRisk, format!("Command matches high-risk pattern: {rule}"));
    }
    if let Some(rule) = matching(&MEDIUM, command) {
        return of(
            Class::MediumRisk,
            format!("Command matches medium-risk pattern: {rule}"),
        );
    }
    if LITTLE.contains(&base) {
        return of(
            Class::LowRisk,
            "Command base is a known low-risk development tool.".to_owned(),
        );
    }
    of(
        Class::HighRisk,
        format!("Unknown command \"{base}\" — defaulting to HIGH_RISK (fail-closed policy)."),
    )
}

/// White space as JavaScript counts it.
fn is_space(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}

// ── What it hides ────────────────────────────────────────────────────────────

/// What runs is not in the text.
static HIDDEN: LazyLock<Vec<(Pattern, &str)>> =
    LazyLock::new(|| {
        [
        (r"\b(?:iex|invoke-expression)\b", "i", "it runs text built at run time (Invoke-Expression)"),
        (r"\bfrombase64string\b", "i", "it decodes hidden text (FromBase64String)"),
        (
            r"\b(?:powershell|pwsh)(?:\.exe)?\b[^\n]*\s-e(?:c|nc|ncodedcommand)?\s+[A-Za-z0-9+/]{16,}={0,2}(?=\s|$)",
            "i",
            "it runs an encoded command (-EncodedCommand)",
        ),
        (r"\[char\]\s*\d|\[char\[\]\]", "i", "it builds the command from character codes"),
        (r#"['"]\s*\+\s*['"]"#, "", "it joins pieces of text into a command"),
        (r"%[A-Za-z0-9_]+:~", "", "it builds the command from parts of environment variables"),
        (r#"\.invoke(?:command|script)?\s*\(|&\s*\(\s*['"(]"#, "i", "it calls a command whose name is computed"),
    ]
    .map(|(rule, flags, why)| (Pattern::fixed(rule, flags), why))
    .into()
    });

/// Escapes and quotes inside a bare word: `shut^down`, ``Stop-Comp`uter``,
/// `sh""utdown`. Not those inside a quoted text, and not PowerShell's `'it''s'`.
fn spliced_word(command: &str) -> Option<&'static str> {
    let word = |c: Option<&char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    let signs: Vec<char> = command.chars().collect();
    let before = |at: usize| at.checked_sub(1).and_then(|at| signs.get(at));
    let mut quote: Option<(char, usize)> = None;
    for (at, &c) in signs.iter().enumerate() {
        let next = signs.get(at + 1);
        if let Some((sign, start)) = quote {
            if c == sign {
                if word(before(start)) && word(next) && !(sign == '\'' && next == Some(&'\'')) {
                    return Some("a word is split by quotes");
                }
                quote = None;
            }
            continue;
        }
        if (c == '^' || c == '`') && word(before(at)) && word(next) {
            return Some(if c == '^' {
                "a word is split by ^ escapes"
            } else {
                "a word is split by ` escapes"
            });
        }
        if c == '"' || c == '\'' {
            quote = Some((c, at));
        }
    }
    None
}

/// Why `command` hides what it runs, or `None` when it is written plainly.
pub fn hides(command: &str) -> Option<&'static str> {
    spliced_word(command).or_else(|| HIDDEN.iter().find(|(rule, _)| rule.hits(command)).map(|(_, why)| *why))
}

pattern!(ESCAPES, r#"[\^`"']"#, "g");

/// The command roughly as the shell reads it, in small letters: for the rules
/// to read as well as what was written.
pub fn readable(command: &str) -> String {
    trim(&SPACE.replace(&ESCAPES.replace(command, ""), " ")).to_lowercase()
}

pub fn hides_refusal(command: &str, why: &str) -> String {
    format!(
        "Blocked: this command hides what it runs ({why}). Ask for it written plainly; read plainly it is: {}",
        first(&readable(command), 160)
    )
}

// ── The commands of a developer (run_command) ────────────────────────────────

rules!(
    DANGEROUS,
    [
        (r"^\s*(del|erase|rd|rmdir|format|shutdown)\b", "i"),
        (r"\brm\s+-[^\n]*r", "i"),
        (r"\bremove-item\b[\s\S]*\b-recurse\b[\s\S]*\b-force\b", "i"),
        (r"\bpowershell(?:\.exe)?\b[\s\S]*\s-(?:enc|encodedcommand)\b", "i"),
        (r"\bcurl\b[\s\S]*\|", "i"),
        (r"\bwget\b[\s\S]*\|", "i"),
        (r"\binvoke-expression\b|\biex\b", "i"),
        (r"\bstart-process\b", "i"),
    ]
);
const SAFE_SCRIPTS: [&str; 6] = [
    "test",
    "test:voice-core",
    "test:pc-control",
    "test:all",
    "test:latency",
    "build",
];

pattern!(CONTROL, r"[\u0000-\u0008\u000a-\u001f\u007f\u0085\u2028\u2029]");
pattern!(SHELL_SIGNS, r"[&|;<>`$]|\|\||&&");
pattern!(CMD_SIGNS, r"[\^!]");
pattern!(CMD_VARIABLE, r"%[A-Za-z_][\w()]*(?:%|:~)");
pattern!(WORDS, r#""[^"]*"|'[^']*'|\S+"#, "g");
pattern!(QUOTES_AROUND, r#"^["']|["']$"#, "g");
pattern!(
    BRANCH_CHANGES,
    r"^--(delete|move|copy|force|set-upstream|unset-upstream|edit-description|track|no-track|create-reflog)\b",
    "i"
);
pattern!(SHORT_FLAGS, r"^-[a-z]+$", "i");
pattern!(BRANCH_LETTERS, r"[dDmMcCfut]");
pattern!(
    BRANCH_LISTS,
    r"^(-l|--list|--contains|--no-contains|--merged|--no-merged|--points-at)\b",
    "i"
);
pattern!(WRITES_A_FILE, r"^--output\b", "i");
pattern!(OWN_TEST, r"^tests[\\/][A-Za-z0-9_.-]+\.ts$");

/// The words of a command, without the quotes around them.
pub(crate) fn words(command: &str) -> Vec<String> {
    WORDS
        .all(command)
        .map(|hit| QUOTES_AROUND.replace(hit.all(), ""))
        .collect()
}

/// `git branch …` only lists branches.
fn lists_branches(args: &[String]) -> bool {
    let changes = |a: &String| {
        BRANCH_CHANGES.hits(a) || (SHORT_FLAGS.hits(a) && a.get(1..).is_some_and(|flags| BRANCH_LETTERS.hits(flags)))
    };
    if args.iter().any(changes) {
        return false;
    }
    // A bare name creates a branch; with these flags names are patterns or commits.
    args.iter().all(|a| a.starts_with('-')) || args.iter().any(|a| BRANCH_LISTS.hits(a))
}

/// Whether `run_command` runs it.
///
/// # Errors
/// Why not.
pub fn developer(command: &str) -> Result<(), String> {
    // The shell gets the command as written, and a line break starts a second one.
    if CONTROL.hits(command) {
        return Err("Line breaks and control characters are blocked for run_command.".into());
    }
    let command = SPACE.replace(trim(command), " ");
    if SHELL_SIGNS.hits(&command) {
        return Err("Shell metacharacters are blocked for run_command.".into());
    }
    if CMD_SIGNS.hits(&command) || CMD_VARIABLE.hits(&command) {
        return Err(
            "cmd.exe reads ^, ! and %NAME% as escapes and variables, so they are blocked for run_command \
                    (use HEAD~1 rather than HEAD^)."
                .into(),
        );
    }
    if let Some(rule) = matching(&DANGEROUS, &command) {
        return Err(format!("Command matches blocked pattern: {rule}"));
    }
    let words = words(&command);
    let Some((program, args)) = words.split_first() else {
        return Err("Unable to parse command.".into());
    };
    let program = program.to_lowercase();
    let action = args.first().map(|a| a.to_lowercase()).unwrap_or_default();
    let safe_script = |script: &str| SAFE_SCRIPTS.contains(&script.to_lowercase().as_str());
    let script = args.get(1).filter(|_| action == "run").filter(|s| !s.is_empty());
    let only = |allowed: bool, why: &str| if allowed { Ok(()) } else { Err(why.to_owned()) };
    match (program.as_str(), action.as_str()) {
        ("git", _) => {
            let rest = args.get(1..).unwrap_or_default();
            let writes = rest.iter().any(|a| WRITES_A_FILE.hits(a)) || (action == "branch" && !lists_branches(rest));
            only(
                ["status", "diff", "log", "show", "branch"].contains(&action.as_str()) && !writes,
                "Only read-only git developer commands are allowed.",
            )
        }
        ("npm", _) => {
            let Some(script) = script else {
                return Err("Only npm run <safe-script> is allowed.".into());
            };
            only(
                safe_script(script),
                &format!("npm script \"{script}\" is not on the safe script allowlist."),
            )
        }
        ("pnpm", "install" | "add" | "remove" | "update" | "publish") => {
            Err("Dependency mutation/publish commands are blocked.".into())
        }
        ("pnpm", _) => match script {
            Some(script) => only(
                safe_script(script),
                &format!("pnpm script \"{script}\" is not on the safe script allowlist."),
            ),
            None => only(
                ["test", "build"].contains(&action.as_str()),
                "Only safe pnpm developer commands are allowed.",
            ),
        },
        ("npx", _) => {
            let checks = action == "tsc" && args[1..].iter().all(|a| a == "--noEmit");
            let tests = action == "tsx" && args.len() == 2 && OWN_TEST.hits(&args[1]);
            only(
                checks || tests,
                "Only npx tsc --noEmit or npx tsx tests/<safe-test>.ts are allowed.",
            )
        }
        _ => Err(format!("Command \"{program}\" is not on the developer allowlist.")),
    }
}

// ── What passes without a look at the owner's words (core/commandSafety.ts) ──

const SAFE_WHOLE: [&str; 38] = [
    "tsc",
    "eslint",
    "jest",
    "mocha",
    "ts-node",
    "tsx",
    "node",
    "nodemon",
    "npm",
    "pnpm",
    "npx",
    "yarn",
    "git status",
    "git diff",
    "git log",
    "git show",
    "git stash list",
    "git branch",
    "git remote -v",
    "git fetch",
    "dir",
    "ls",
    "ls -la",
    "ls -l",
    "ls -a",
    "type",
    "cat",
    "echo",
    "ping",
    "nslookup",
    "tracert",
    "ipconfig",
    "ifconfig",
    "whoami",
    "hostname",
    "tasklist",
    "ps",
    "ps aux",
];
const SAFE_WHOLE_TOO: [&str; 5] = [
    "netstat",
    "python --version",
    "python3 --version",
    "pip list",
    "pip show",
];

rules!(
    SAFE_STARTS,
    [
        (r"^git\s+(status|diff|log|show|branch|remote|fetch|stash list)\b", "i"),
        (r"^npm\s+(list|ls|outdated|audit|help|version)\b", "i"),
        (r"^pnpm\s+(list|ls|outdated|audit|help)\b", "i"),
        (r"^tsc\b", "i"),
        (r"^eslint\b", "i"),
        (r"^jest\b", "i"),
        (r"^mocha\b", "i"),
        (r"^ping\s+\S+", "i"),
        (r"^nslookup\s+\S+", "i"),
        (r"^type\s+\S+", "i"),
        (r"^cat\s+\S+", "i"),
    ]
);
rules!(
    /// The profile "readonly", the only one that is ever on.
    READ_ONLY,
    [
        (r"^dir\b", "i"),
        (r"^ls\b", "i"),
        (r"^type\b", "i"),
        (r"^cat\b", "i"),
        (r"^git\s+(status|diff|log)\b", "i"),
        (r"^echo\b", "i"),
        (r"^ping\b", "i"),
        (r"^whoami\b", "i"),
    ]
);
rules!(
    ON_WINDOWS,
    [
        (r"^tasklist\b", "i"),
        (r"^wmic\s+process\s+list", "i"),
        (r"^ipconfig\b", "i"),
        (r"^netstat\b", "i"),
        (r"^systeminfo\b", "i"),
    ]
);
pattern!(ASKED_FOR, r"\b(run|execute|check|list|show me|test|find|search)\b", "i");

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Safety {
    #[serde(rename = "isSafe")]
    pub safe: bool,
    #[serde(rename = "reason")]
    pub why: String,
    pub source: &'static str,
}

/// Whether a command only looks, by its first words, and whether the owner asked
/// for a command at all.
pub fn safety(command: &str, request: &str) -> Safety {
    let of = |safe, why: &str, source| Safety {
        safe,
        why: why.to_owned(),
        source,
    };
    let command = trim(command);
    if command.is_empty() {
        return of(false, "Empty command rejected.", "denied");
    }
    let whole = |c: &str| SAFE_WHOLE.contains(&c) || SAFE_WHOLE_TOO.contains(&c);
    if whole(&SPACE.replace(command, " ").to_lowercase()) || whole(&command.to_lowercase()) {
        return of(
            true,
            "Command is on the hardcoded developer allowlist.",
            "developer_allowlist",
        );
    }
    if let Some(rule) = matching(&SAFE_STARTS, command) {
        return of(
            true,
            &format!("Command matches developer allowlist prefix: {rule}"),
            "developer_allowlist",
        );
    }
    if let Some(rule) = matching(&READ_ONLY, command) {
        return of(
            true,
            &format!("Command matches trusted profile \"readonly\": {rule}"),
            "trusted_profile",
        );
    }
    if let Some(rule) = matching(&ON_WINDOWS, command) {
        return of(
            true,
            &format!("Command matches OS-specific safe pattern (Windows): {rule}"),
            "os_policy",
        );
    }
    if ASKED_FOR.hits(request) {
        of(
            false,
            "Command not on any allowlist. Requires PermissionManager assessment.",
            "denied",
        )
    } else {
        of(
            false,
            "User intent did not explicitly request system execution (hallucination guard).",
            "denied",
        )
    }
}

// ── PowerShell that only looks (security/ownerTrust.ts) ──────────────────────

pattern!(
    LOOKS,
    r"^(?:get-(?:process|service|date|computerinfo|netadapter|netipaddress|netipconfiguration|volume|disk|physicaldisk|psdrive|hotfix|uptime|timezone|culture)|get-(?:ciminstance|wmiobject)(?: -classname)? win32_(?:operatingsystem|computersystem|processor|physicalmemory|logicaldisk|videocontroller|battery|bios|desktopmonitor))\b",
    "i"
);
pattern!(
    SHAPES,
    r"^(?:where-object|select-object|sort-object|measure-object|group-object|format-table|format-list|format-wide|out-string)\b",
    "i"
);
pattern!(
    /// In a filter: `$_.Name`, compared with a word, a number or an empty text.
    FILTER,
    r#"\{ ?\$_\.[a-z]+(?: -(?:eq|ne|gt|lt|ge|le|like|notlike|match) (?:"[^"$`]*"|'[^']*'|\d+))?(?: -(?:and|or) \$_\.[a-z]+(?: -(?:eq|ne|gt|lt|ge|le|like|notlike|match) (?:"[^"$`]*"|'[^']*'|\d+))?)* ?\}"#,
    "gi"
);
pattern!(BLANKS, r"[ \t]+", "g");
pattern!(
    ANOTHER_PC,
    r" -(?:computername|cimsession|session|credential|asjob)",
    "i"
);
pattern!(NOTHING_SPECIAL, r#"^[a-z0-9 _,.|*:'"-]+$"#, "i");

/// A line of known commands that read the PC's state. Files, the clipboard and
/// the registry are not among them.
pub fn only_reads(command: &str) -> bool {
    let line = BLANKS.replace(command, " ");
    let line = trim(&line);
    if line.is_empty() || jarvis_base::text::length(line) > 400 {
        return false;
    }
    let bare = FILTER.replace(line, " ");
    // What is left has no way to start another command, write a file or read a variable.
    if ANOTHER_PC.hits(&bare) || !NOTHING_SPECIAL.hits(&bare) {
        return false;
    }
    let mut parts = bare.split('|').map(trim);
    parts.next().is_some_and(|first| LOOKS.hits(first)) && parts.all(|part| SHAPES.hits(part))
}
