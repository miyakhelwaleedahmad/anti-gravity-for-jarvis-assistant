//! Paths as texts, by the rules of Windows or of Unix, whatever system this
//! runs on (Node's `path.win32` and `path.posix`). So the guard's rules for the
//! owner's PC are tested everywhere.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Windows,
    Unix,
}

/// The rules of the system this runs on.
pub const HERE: Style = if cfg!(windows) { Style::Windows } else { Style::Unix };

/// A path taken apart. `device` is `C:` or `\\server\share`, and empty on Unix.
struct Taken<'p> {
    device: String,
    rooted: bool,
    rest: &'p str,
}

fn is_unc_root(p: &str) -> bool {
    p.starts_with(['\\', '/'])
}

impl Style {
    fn is_slash(self, c: char) -> bool {
        c == '/' || (self == Self::Windows && c == '\\')
    }

    fn slash(self) -> char {
        if self == Self::Windows { '\\' } else { '/' }
    }

    fn take(self, p: &str) -> Taken<'_> {
        let rooted = |rest: &str| rest.starts_with(|c| self.is_slash(c));
        if self == Self::Unix {
            return Taken {
                device: String::new(),
                rooted: rooted(p),
                rest: p,
            };
        }
        let mut signs = p.chars();
        if let (Some(letter), Some(':')) = (signs.next(), signs.next())
            && letter.is_ascii_alphabetic()
        {
            return Taken {
                device: p[..2].to_owned(),
                rooted: rooted(&p[2..]),
                rest: &p[2..],
            };
        }
        // \\server\share
        if let Some(name) = p
            .strip_prefix(|c| self.is_slash(c))
            .and_then(|r| r.strip_prefix(|c| self.is_slash(c)))
        {
            let mut parts = name.splitn(2, |c| self.is_slash(c));
            if let (Some(server), Some(more)) = (parts.next().filter(|s| !s.is_empty()), parts.next()) {
                let more = more.trim_start_matches(|c| self.is_slash(c));
                let end = more.find(|c| self.is_slash(c)).unwrap_or(more.len());
                if end > 0 {
                    return Taken {
                        device: format!("\\\\{server}\\{}", &more[..end]),
                        rooted: true,
                        rest: &more[end..],
                    };
                }
            }
        }
        Taken {
            device: String::new(),
            rooted: rooted(p),
            rest: p,
        }
    }

    /// `path.isAbsolute`
    pub fn is_absolute(self, p: &str) -> bool {
        self.take(p).rooted
    }

    /// `path.resolve(base, p)`. `base` must be absolute; without a drive in
    /// front it is taken as it is.
    pub fn resolve(self, base: &str, p: &str) -> String {
        let (own, other) = (self.take(p), self.take(base));
        let same = own.device.is_empty() || own.device.eq_ignore_ascii_case(&other.device);
        let device = if own.device.is_empty() {
            other.device
        } else {
            own.device
        };
        let mut parts: Vec<&str> = Vec::new();
        let before = if own.rooted || !same { "" } else { other.rest };
        for part in before
            .split(|c| self.is_slash(c))
            .chain(own.rest.split(|c| self.is_slash(c)))
        {
            match part {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                part => parts.push(part),
            }
        }
        let slash = self.slash().to_string();
        device + &slash + &parts.join(&slash)
    }

    /// The parts of an absolute path that is tidy already.
    fn parts(self, p: &str) -> (String, Vec<String>) {
        let taken = self.take(p);
        let same = |s: &str| {
            if self == Self::Windows {
                s.to_lowercase()
            } else {
                s.to_owned()
            }
        };
        let parts = taken
            .rest
            .split(|c| self.is_slash(c))
            .filter(|s| !s.is_empty())
            .map(same)
            .collect();
        (same(&taken.device), parts)
    }

    /// `child` is `parent` or lies in it. Both must be resolved. "Desktop-evil"
    /// does not lie in "Desktop"; large and small letters are the same on Windows.
    pub fn is_inside(self, parent: &str, child: &str) -> bool {
        let (parent, child) = (self.parts(parent), self.parts(child));
        parent.0 == child.0 && child.1.starts_with(&parent.1)
    }

    pub fn is_same(self, a: &str, b: &str) -> bool {
        self.parts(a) == self.parts(b)
    }

    /// `path.join(folder, name)` for a tidy folder and a plain rest.
    pub fn join(self, folder: &str, name: &str) -> String {
        self.resolve(folder, name.trim_start_matches(|c| self.is_slash(c)))
    }

    /// `path.basename`
    pub fn name(self, p: &str) -> &str {
        let p = if self == Self::Windows && !is_unc_root(p) {
            self.take(p).rest
        } else {
            p
        };
        let p = p.trim_end_matches(|c| self.is_slash(c));
        p.rfind(|c| self.is_slash(c)).map_or(p, |at| &p[at + 1..])
    }

    /// `path.extname`: with its dot, and empty for ".env".
    pub fn ending(self, p: &str) -> &str {
        let name = self.name(p);
        match name.rfind('.') {
            Some(0) | None => "",
            // ".." has none.
            Some(1) if name == ".." => "",
            Some(at) => &name[at..],
        }
    }

    /// `path.dirname` of a resolved path; `None` for a root.
    pub fn parent(self, p: &str) -> Option<String> {
        let taken = self.take(p);
        let rest = taken.rest.trim_end_matches(|c| self.is_slash(c));
        let at = rest.rfind(|c| self.is_slash(c))?;
        Some(if at == 0 {
            format!("{}{}", taken.device, self.slash())
        } else {
            format!("{}{}", taken.device, &rest[..at])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Style::{Unix, Windows};

    #[test]
    fn a_path_is_resolved_as_node_does_it() {
        let w = |p| Windows.resolve(r"C:\jarvis\data", p);
        assert_eq!(w(r"a\.\b\..\c.txt"), r"C:\jarvis\data\a\c.txt");
        assert_eq!(w("../x/"), r"C:\jarvis\x");
        assert_eq!(w(r"\Windows"), r"C:\Windows");
        assert_eq!(w(r"c:..\..\..\x"), r"c:\x");
        assert_eq!(w("D:x"), r"D:\x");
        assert_eq!(w(r"\\pc\share\a\..\..\b"), r"\\pc\share\b");
        assert_eq!(w(""), r"C:\jarvis\data");
        assert_eq!(w("C:"), r"C:\jarvis\data");
        assert_eq!(Unix.resolve("/home/me", r"a\b/../c"), "/home/me/c");
        assert_eq!(Unix.resolve("/home/me", "/etc//x/."), "/etc/x");
    }

    #[test]
    fn inside_goes_by_whole_names_and_not_by_letters() {
        assert!(Windows.is_inside(r"C:\Users\me\Desktop", r"c:\users\ME\desktop\a.txt"));
        assert!(!Windows.is_inside(r"C:\Users\me\Desktop", r"C:\Users\me\Desktop-evil\a.txt"));
        assert!(!Windows.is_inside(r"C:\a", r"D:\a\b") && !Windows.is_inside(r"C:\a\b", r"C:\a"));
        assert!(!Unix.is_inside("/home/me", "/home/ME/x") && Unix.is_inside("/", "/x"));
    }

    #[test]
    fn names_endings_and_parents() {
        assert_eq!((Windows.name(r"C:\a\b.txt\"), Unix.name(r"/x/a\b")), ("b.txt", r"a\b"));
        assert_eq!(
            (Windows.name("C:"), Windows.name("C:x"), Windows.name("a/b")),
            ("", "x", "b")
        );
        let endings = [".env", "a.tar.gz", "a.", "..", "a", ".env.local"].map(|p| Windows.ending(p));
        assert_eq!(endings, ["", ".gz", ".", "", "", ".local"]);
        assert_eq!(Windows.parent(r"C:\a\b").as_deref(), Some(r"C:\a"));
        assert_eq!(Windows.parent(r"C:\a").as_deref(), Some(r"C:\"));
        assert_eq!(Windows.parent(r"C:\"), None);
        assert_eq!(Windows.parent(r"\\pc\share\a").as_deref(), Some(r"\\pc\share\"));
    }
}
