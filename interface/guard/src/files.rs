//! Which files JARVIS may touch: the approved folders, compared by their real
//! places, so that a link cannot lead out of them; the folders of Windows; files
//! that hold keys; files that run when they are opened (`security/fsPolicy.ts`,
//! `workspacePathPolicy.ts`, `secretFiles.ts`, `protectedTargets.ts`, and the
//! upload rule of `browserPolicy.ts`).

use jarvis_base::numbers::trim;
use jarvis_base::paths::Style;
use jarvis_base::pattern;

/// What the disk says. The guard asks; it changes nothing.
pub trait Disk: Send + Sync {
    /// The path with its links followed, if there is something.
    fn real(&self, path: &str) -> Option<String>;
    /// The size of a file; `None` for a folder and for nothing.
    fn file_size(&self, path: &str) -> Option<u64>;
}

/// The disk of this PC.
pub struct ThisDisk;

impl Disk for ThisDisk {
    fn real(&self, path: &str) -> Option<String> {
        let real = std::fs::canonicalize(path).ok()?.to_str()?.to_owned();
        // Windows answers with a prefix that no rule expects.
        Some(match real.strip_prefix(r"\\?\UNC\") {
            Some(share) => format!(r"\\{share}"),
            None => real.strip_prefix(r"\\?\").unwrap_or(&real).to_owned(),
        })
    }

    fn file_size(&self, path: &str) -> Option<u64> {
        std::fs::metadata(path)
            .ok()
            .filter(std::fs::Metadata::is_file)
            .map(|m| m.len())
    }
}

/// The folders the rules are about.
#[derive(Clone, Debug)]
pub struct Folders {
    pub style: Style,
    /// JARVIS's own.
    pub jarvis: String,
    pub temp: String,
    pub home: String,
}

pub const OUTSIDE: &str =
    "JARVIS works with files only in the approved folders (the JARVIS folder, Desktop, Documents, Downloads, temp).";
const OUTSIDE_UPLOAD: &str = "JARVIS uploads files only from your approved folders (the JARVIS folder, Desktop, \
    Documents, Downloads, temp).";
pub const SECRET_REFUSAL: &str =
    "JARVIS does not read, index or send files that hold keys, tokens or passwords (judged by the name).";
pub const LARGEST_UPLOAD: u64 = 100 * 1024 * 1024;

// ── The folders of Windows ───────────────────────────────────────────────────

pattern!(DRIVE, r"^[A-Za-z]:(?:[\\/]|$)");
pattern!(SHARE, r"^\\\\[^\\/]+");
pattern!(TWO_SLASHES, r"^[\\/]{2}[^\\/]");
pattern!(SLASHES, r"\/{2,}", "g");
pattern!(
    SYSTEM,
    r"^[a-z]:\/(?:windows|system32|program files|program files \(x86\)|programdata|users\/[^/]+\/appdata)(?:\/|$)|^\/(?:etc|sys|proc|boot)(?:\/|$)"
);

/// Windows' own folders, programs, and the settings of all programs. Read from
/// the text as it was given, so that it holds on every system.
pub fn is_system(path: &str) -> bool {
    let path = trim(path);
    let mut plain = SLASHES.replace(&path.replace('\\', "/"), "/");
    if TWO_SLASHES.hits(path) {
        plain.insert(0, '/');
    }
    let plain = plain.to_lowercase();
    let plain = if plain.len() > 1 {
        plain.strip_suffix('/').unwrap_or(&plain)
    } else {
        &plain
    };
    SYSTEM.hits(plain)
}

/// Absolute by the rules of Windows, and not by the rules of this system.
pub fn is_foreign(style: Style, path: &str) -> bool {
    let path = trim(path);
    !path.is_empty() && !style.is_absolute(path) && (DRIVE.hits(path) || SHARE.hits(path))
}

// ── By the name ──────────────────────────────────────────────────────────────

pattern!(
    SECRET_NAME,
    r"(^|[\\/])(\.env(\.[^\\/]*)?|id_[a-z0-9]+(\.pub)?|credentials(\.json)?|[^\\/]*\.(pem|key|p12|pfx|kdbx|ppk|asc|gpg|keychain|keychain-db))$",
    "i"
);
pattern!(
    SECRET_PAIR,
    r"\b(api|private|access|secret|recovery|seed|backup)[\s_-]+(keys?|codes?|phrase)\b",
    "i"
);
const SECRET_WORDS: [&str; 16] = [
    "token",
    "tokens",
    "secret",
    "secrets",
    "password",
    "passwords",
    "passwd",
    "credential",
    "credentials",
    "apikey",
    "apikeys",
    "privatekey",
    "privatekeys",
    "accesskey",
    "accesskeys",
    "mnemonic",
];
const LIKE_TEXT: [&str; 17] = [
    "", ".txt", ".md", ".csv", ".json", ".yml", ".yaml", ".ini", ".cfg", ".conf", ".log", ".xml", ".toml", ".dat",
    ".bak", ".rtf", ".tsv",
];

/// It holds keys, tokens or passwords, by its name. "github tokens.txt" does;
/// "tokenizer.py" and "password-reset.ts" are programs.
pub fn is_secret(style: Style, path: &str) -> bool {
    if SECRET_NAME.hits(path) {
        return true;
    }
    let name = style.name(path);
    let ending = style.ending(name);
    if !LIKE_TEXT.contains(&ending.to_lowercase().as_str()) {
        return false;
    }
    let stem = &name[..name.len() - ending.len()];
    SECRET_PAIR.hits(&stem.replace(['_', '.'], " "))
        || stem
            .to_lowercase()
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| SECRET_WORDS.contains(&word))
}

pattern!(
    RUNS,
    r"\.(exe|dll|bat|cmd|ps1|psm1|vbs|vbe|jse|wsf|wsh|msi|msp|scr|com|lnk|reg|hta|cpl)$",
    "i"
);

/// It runs when it is opened. The file tools never make or change one.
pub fn runs(path: &str) -> bool {
    RUNS.hits(path)
}

pattern!(
    SOURCE,
    r"\.(ts|tsx|js|jsx|mjs|cjs|json|py|yml|yaml|toml|ini|cfg|config)$|(^|[\\/])(package\.json|tsconfig[^\\/]*)$",
    "i"
);

pub fn is_env(style: Style, path: &str) -> bool {
    let name = style.name(path).to_lowercase();
    name == ".env" || name.starts_with(".env.")
}

const SERVICES: [&str; 6] = [
    "windefend",
    "mpssvc",
    "wscsvc",
    "securityhealthservice",
    "sense",
    "wdnissvc",
];

/// A service that protects the PC: never stopped or started again.
pub fn is_security_service(name: &str) -> bool {
    SERVICES.contains(&trim(name).to_lowercase().as_str())
}

// ── By the place ─────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    /// With all links followed.
    pub real: String,
}

/// Endings `write_file` does not write.
const NOT_WRITTEN: [&str; 11] = [
    ".exe", ".dll", ".bat", ".cmd", ".ps1", ".vbs", ".js", ".jse", ".msi", ".scr", ".com",
];

pattern!(
    OWN_FOLDER,
    r"^(?:~[\\/]|([a-z]:[\\/]users[\\/][^\\/]+)[\\/])?(desktop|documents|downloads)(?=[\\/]|$)",
    "i"
);
pattern!(PATH_PARTS, r"[\\/]+");

pub struct Files<'a> {
    pub folders: &'a Folders,
    pub disk: &'a dyn Disk,
}

impl Files<'_> {
    fn style(&self) -> Style {
        self.folders.style
    }

    /// As a path from JARVIS's folder.
    pub fn resolve(&self, path: &str) -> String {
        self.style().resolve(&self.folders.jarvis, path)
    }

    /// Where `control_file` and the file tools may work.
    pub fn approved(&self) -> Vec<String> {
        let f = self.folders;
        let own = ["Desktop", "Documents", "Downloads"].map(|name| self.style().join(&f.home, name));
        [f.jarvis.clone(), self.resolve(&f.temp)]
            .into_iter()
            .chain(own)
            .collect()
    }

    fn really_approved(&self) -> Vec<String> {
        self.approved()
            .into_iter()
            .map(|root| self.disk.real(&root).unwrap_or(root))
            .collect()
    }

    /// The real path, or that of the nearest folder that exists, with the rest
    /// behind it: for a file that is not made yet.
    pub fn real(&self, path: &str) -> String {
        let mut rest: Vec<&str> = Vec::new();
        let mut folder = path.to_owned();
        let mut left = path;
        loop {
            if let Some(real) = self.disk.real(&folder) {
                return rest.iter().rev().fold(real, |at, name| self.style().join(&at, name));
            }
            let Some(parent) = self.style().parent(&folder) else {
                return path.to_owned();
            };
            let name = self.style().name(left);
            left = &left[..left.len() - name.len()];
            left = left.trim_end_matches(|c| c == '/' || (c == '\\' && self.style() == Style::Windows));
            rest.push(name);
            folder = parent;
        }
    }

    /// "Desktop\x" and "C:\Users\<nobody>\Desktop\x" are the owner's own
    /// Desktop: a model does not know the owner's folder and guesses.
    fn own_folder(&self, path: &str) -> String {
        let Some(hit) = OWN_FOLDER
            .find(path)
            .filter(|h| h.group(1).is_none_or(|user| self.disk.real(user).is_none()))
        else {
            return path.to_owned();
        };
        let name = match hit.text(2).to_lowercase().as_str() {
            "desktop" => "Desktop",
            "documents" => "Documents",
            _ => "Downloads",
        };
        self.style()
            .join(&self.style().join(&self.folders.home, name), &path[hit.end()..])
    }

    /// `raw` as a path in an approved folder.
    ///
    /// # Errors
    /// Why not.
    pub fn check(&self, raw: &str) -> Result<Place, &'static str> {
        let text = trim(raw);
        if text.is_empty() {
            return Err("No path was given.");
        }
        if is_system(text) || is_foreign(self.style(), text) {
            return Err(OUTSIDE);
        }
        let path = self.resolve(&self.own_folder(text));
        let real = self.real(&path);
        if is_system(&path)
            || is_system(&real)
            || !self
                .really_approved()
                .iter()
                .any(|root| self.style().is_inside(root, &real))
        {
            return Err(OUTSIDE);
        }
        Ok(Place { path, real })
    }

    /// An approved folder itself, not something in it.
    pub fn is_root(&self, real: &str) -> bool {
        self.really_approved()
            .iter()
            .any(|root| root.to_lowercase() == real.to_lowercase())
    }

    /// The risk of making or changing `path`: a text file in the temp folder 1,
    /// source, settings and keys 3, any other file 2.
    pub fn change_level(&self, path: &str) -> u8 {
        if is_secret(self.style(), path) || SOURCE.hits(path) {
            return 3;
        }
        let text = self.style().ending(path).eq_ignore_ascii_case(".txt");
        if text && self.style().is_inside(&self.real(&self.folders.temp), &self.real(path)) {
            1
        } else {
            2
        }
    }

    /// A path in JARVIS's own folder, for `read_file` and `write_file`.
    ///
    /// # Errors
    /// Why not.
    pub fn in_jarvis(&self, raw: &str, write: bool) -> Result<String, &'static str> {
        const WINDOWS: &str = "Windows system folder access is blocked.";
        const NOT_HERE: &str = "Path is outside the project workspace.";
        let text = trim(raw);
        if text.is_empty() {
            return Err("Path is empty.");
        }
        if PATH_PARTS.split(text).contains(&Some("..")) {
            return Err("Path traversal using \"..\" is blocked.");
        }
        if is_system(text) {
            return Err(WINDOWS);
        }
        if is_foreign(self.style(), text) {
            return Err(NOT_HERE);
        }
        let path = self.resolve(text);
        if is_system(&path) {
            return Err(WINDOWS);
        }
        if !self.style().is_inside(&self.folders.jarvis, &path) {
            return Err(NOT_HERE);
        }
        if write && NOT_WRITTEN.contains(&self.style().ending(&path).to_lowercase().as_str()) {
            return Err("Writing executable/script file extensions is blocked.");
        }
        Ok(path)
    }

    /// Why `file` cannot be uploaded. The folder comes first: whether a file
    /// outside of them exists is not told.
    pub fn upload_problem(&self, file: &str) -> Option<String> {
        if trim(file).is_empty() {
            return Some("Name the file to upload.".into());
        }
        let inside = |path: &str, roots: &[String]| roots.iter().any(|root| self.style().is_inside(root, path));
        let (given, roots) = (self.resolve(file), self.really_approved());
        if is_system(&given) || !(inside(&given, &self.approved()) || inside(&given, &roots)) {
            return Some(OUTSIDE_UPLOAD.into());
        }
        let Some(real) = self.disk.real(&given) else {
            return Some(format!("{} does not exist.", self.style().name(file)));
        };
        if is_system(&real) || !inside(&real, &roots) {
            return Some(OUTSIDE_UPLOAD.into());
        }
        if SECRET_NAME.hits(&real)
            || SECRET_FOLDER.hits(&real)
            || is_secret(self.style(), &real)
            || is_secret(self.style(), file)
        {
            return Some("JARVIS does not upload keys, passwords or credential files.".into());
        }
        match self.disk.file_size(&real) {
            None => Some("Only a file can be uploaded, not a folder.".into()),
            Some(size) if size > LARGEST_UPLOAD => Some(format!("{} is larger than 100 MB.", self.style().name(&real))),
            Some(_) => None,
        }
    }
}

pattern!(
    SECRET_FOLDER,
    r"(^|[\\/])\.(ssh|aws|gnupg|azure|kube|docker)([\\/]|$)",
    "i"
);
