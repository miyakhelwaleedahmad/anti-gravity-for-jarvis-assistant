//! The copy in which a repair is written: a git worktree on a branch of its own,
//! beside JARVIS's folder. Nothing here merges, sends or touches the branch the
//! owner works on (`WorktreeExecutor` of `core/worktreeExecutor.ts`).

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use jarvis_base::hits;
use jarvis_base::secrets::redact;
use jarvis_base::stop::Stop;
use jarvis_base::text::first;
use jarvis_hands::run::Program;

use crate::patch::{Change, Touched, What, apply, may_be_whole};
use crate::paths;

/// A slow disk, and thousands of files.
const GIT: Duration = Duration::from_secs(5 * 60);

/// Without a page, a colour, a watcher or a question.
///
/// # Errors
/// It did not go well, with git's own last words.
pub async fn git(folder: &Path, args: &[&str], stop: &Stop) -> Result<String, String> {
    let folder = folder.to_string_lossy();
    let mut all = vec![
        "--no-pager",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "color.ui=false",
        "-c",
        "core.quotepath=false",
        "-C",
        &folder,
    ];
    all.extend(args);
    let git = Program {
        name: "git",
        args: &all,
        folder: None,
        with: &[("GIT_TERMINAL_PROMPT", "0"), ("GIT_ASKPASS", ""), ("SSH_ASKPASS", "")],
        limit: GIT,
    };
    let ran = git.run(stop).await?;
    if ran.is_good() {
        return Ok(ran.out);
    }
    let what = args
        .iter()
        .find(|arg| !arg.starts_with('-') && !arg.contains('='))
        .unwrap_or(&"");
    Err(format!("git {what} failed: {}", first(&redact(&ran.last_words()), 300)))
}

/// Where the owner's folder is: branch, commit, and everything not committed.
///
/// # Errors
/// git did not answer.
pub async fn state(jarvis: &Path, stop: &Stop) -> Result<String, String> {
    let head = git(jarvis, &["rev-parse", "HEAD"], stop).await?;
    let branch = git(jarvis, &["rev-parse", "--abbrev-ref", "HEAD"], stop).await?;
    let files = git(jarvis, &["status", "--porcelain=v1", "-uall"], stop).await?;
    Ok(format!("{} {}\n{files}", branch.trim(), head.trim()))
}

pub struct Copy {
    jarvis: PathBuf,
    pub at: PathBuf,
    pub branch: String,
    /// The commit it began from.
    pub base: String,
}

const PACKAGES: &str = "node_modules";

/// The installed packages, as a door into JARVIS's own folder: never copied, and
/// never a part of the patch.
///
/// # Errors
/// The door could not be made.
pub async fn link_packages(jarvis: &Path, copy: &Path, stop: &Stop) -> Result<(), String> {
    let (from, to) = (jarvis.join(PACKAGES), copy.join(PACKAGES));
    if !from.exists() || to.exists() {
        return Ok(());
    }
    #[cfg(windows)]
    {
        // Windows lets everybody make this kind; the other one needs an administrator.
        let (from, to) = (from.to_string_lossy(), to.to_string_lossy());
        let make = Program {
            name: "cmd",
            args: &["/d", "/c", "mklink", "/J", &to, &from],
            folder: None,
            with: &[],
            limit: Duration::from_secs(20),
        };
        let ran = make.run(stop).await?;
        if ran.is_good() { Ok(()) } else { Err(ran.last_words()) }
    }
    #[cfg(not(windows))]
    {
        let _ = stop;
        std::os::unix::fs::symlink(from, to).map_err(|e| e.to_string())
    }
}

/// Takes the door away, and nothing behind it.
///
/// # Errors
/// It is still there. Then the copy must stay too, or the packages would go with it.
pub fn unlink_packages(copy: &Path) -> Result<(), String> {
    let link = copy.join(PACKAGES);
    let Ok(about) = link.symlink_metadata() else {
        return Ok(());
    };
    if !about.is_symlink() {
        // Its own packages, and no door.
        return Ok(());
    }
    // Neither of the two goes through the door.
    std::fs::remove_dir(&link)
        .or_else(|_| std::fs::remove_file(&link))
        .map_err(|e| format!("{} could not be taken away: {e}", link.display()))
}

impl Copy {
    /// # Errors
    /// The name is none, the copy is there already, or git could not make it.
    pub async fn make(jarvis: &Path, beside: &Path, id: &str, stop: &Stop) -> Result<Self, String> {
        if !hits!(r"^[a-z0-9][a-z0-9-]{2,60}$", id) {
            return Err(format!("unexpected repair id {id}"));
        }
        let base = git(jarvis, &["rev-parse", "HEAD"], stop).await?.trim().to_owned();
        let at = beside.join(id);
        if at.exists() {
            return Err(format!("{} already exists", at.display()));
        }
        std::fs::create_dir_all(beside).map_err(|e| format!("{}: {e}", beside.display()))?;
        let branch = format!("jarvis/repair/{id}");
        let to = at.to_string_lossy();
        git(jarvis, &["worktree", "add", "-b", &branch, &to, &base], stop).await?;
        let copy = Self {
            jarvis: jarvis.to_owned(),
            at: at.clone(),
            branch,
            base,
        };
        if let Err(why) = link_packages(jarvis, &copy.at, stop).await {
            tracing::warn!("the packages are not in the copy for the repair: {why}");
        }
        Ok(copy)
    }

    async fn git(&self, args: &[&str], stop: &Stop) -> Result<String, String> {
        git(&self.at, args, stop).await
    }

    /// As it was at the beginning.
    ///
    /// # Errors
    /// git could not do it.
    pub async fn reset(&self, stop: &Stop) -> Result<(), String> {
        self.git(&["reset", "-q", "--hard", &self.base], stop).await?;
        self.git(&["clean", "-q", "-fd", "-e", PACKAGES], stop).await?;
        Ok(())
    }

    /// Writes the files of a patch: all of them, or none.
    ///
    /// # Errors
    /// Why not: a path no repair may change, an edit without a place, a door out of the copy.
    pub fn write(&self, changes: &[Change]) -> Result<(), String> {
        let bad: Vec<String> = changes.iter().filter_map(|one| paths::problem(&one.path)).collect();
        if !bad.is_empty() {
            return Err(bad.join("; "));
        }
        let root = self.at.canonicalize().map_err(|e| format!("the copy is gone: {e}"))?;
        let mut seen = HashSet::new();
        let mut planned = Vec::new();
        for change in changes {
            let path = &change.path;
            let own = paths::plain(path);
            // Once more by the rules of this system, whatever the ones above said.
            let is_inside = Path::new(&own)
                .components()
                .all(|part| matches!(part, Component::Normal(_)));
            if own.is_empty() || !is_inside {
                return Err(format!("{path} leaves the worktree"));
            }
            if !seen.insert(own.to_lowercase()) {
                return Err(format!("{path} is listed twice; send one entry per file"));
            }
            let to = root.join(&own);
            is_no_way_out(&root, &to, path)?;
            let now = to.is_file().then(|| std::fs::read_to_string(&to));
            let now = now.transpose().map_err(|e| format!("{path} cannot be read: {e}"))?;
            let text = match (&change.what, now) {
                (What::Edits(edits), _) if edits.is_empty() => {
                    return Err(format!("{path}: edits must be a non-empty list"));
                }
                (What::Edits(_), None) => {
                    return Err(format!("{path} does not exist; a new file is sent whole, as content"));
                }
                (What::Edits(edits), Some(now)) => apply(path, &now, edits)?,
                (What::Content(text), now) => {
                    if let Some(now) = now {
                        may_be_whole(path, &now)?;
                    }
                    text.clone()
                }
            };
            planned.push((to, text));
        }
        for (to, text) in planned {
            let write = || {
                if let Some(folder) = to.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                std::fs::write(&to, text)
            };
            write().map_err(|e| format!("{} could not be written: {e}", to.display()))?;
        }
        Ok(())
    }

    /// Everything that is changed is in the patch, but not the door to the packages.
    async fn stage(&self, stop: &Stop) -> Result<(), String> {
        self.git(&["add", "-A"], stop).await?;
        let _ = self.git(&["reset", "-q", "--", PACKAGES], stop).await;
        Ok(())
    }

    /// The changed files and the patch as git sees it.
    ///
    /// # Errors
    /// git could not tell.
    pub async fn diff(&self, stop: &Stop) -> Result<(Vec<Touched>, String), String> {
        self.stage(stop).await?;
        let names = ["diff", "--cached", "--name-status", "--no-renames", "-z", &self.base];
        let names = self.git(&names, stop).await?;
        let mut names = names.split('\0');
        let mut files = Vec::new();
        while let (Some(status), Some(path)) = (names.next(), names.next()) {
            let (status, path) = (status.to_owned(), path.to_owned());
            files.push(Touched { status, path });
        }
        let text = ["diff", "--cached", "--no-renames", "--no-ext-diff", "-U0", &self.base];
        Ok((files, self.git(&text, stop).await?))
    }

    /// Keeps the patch on its branch. Gives the commit.
    ///
    /// # Errors
    /// git could not do it.
    pub async fn commit(&self, message: &str, stop: &Stop) -> Result<String, String> {
        self.stage(stop).await?;
        let args = [
            "-c",
            "user.name=JARVIS repair",
            "-c",
            "user.email=jarvis-repair@localhost",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--no-verify",
            "-m",
            message,
        ];
        self.git(&args, stop).await?;
        Ok(self.git(&["rev-parse", "HEAD"], stop).await?.trim().to_owned())
    }

    /// Takes the copy away; `with_branch`: the patch too.
    pub async fn remove(&self, with_branch: bool, stop: &Stop) {
        remove(&self.jarvis, &self.at, stop).await;
        if with_branch && let Err(why) = git(&self.jarvis, &["branch", "-D", &self.branch], stop).await {
            tracing::warn!("the branch of the failed repair is still there: {why}");
        }
    }
}

/// Takes a copy away, and never what a door in it leads to.
pub async fn remove(jarvis: &Path, copy: &Path, stop: &Stop) {
    if let Err(why) = unlink_packages(copy) {
        tracing::warn!("the copy stays: {why}");
        return;
    }
    let at = copy.to_string_lossy();
    if let Err(why) = git(jarvis, &["worktree", "remove", "--force", &at], stop).await {
        tracing::warn!("the copy could not be removed: {why}");
    }
}

/// No folder on the way there is a door that leads out of the copy, and the file
/// itself is none.
fn is_no_way_out(root: &Path, to: &Path, path: &str) -> Result<(), String> {
    let out = || format!("{path} is reached through a link out of the worktree");
    if to.symlink_metadata().is_ok_and(|about| about.is_symlink()) {
        return Err(out());
    }
    let there = to.ancestors().skip(1).find(|folder| folder.exists());
    let real = there.and_then(|folder| folder.canonicalize().ok()).ok_or_else(out)?;
    if real.starts_with(root) { Ok(()) } else { Err(out()) }
}
