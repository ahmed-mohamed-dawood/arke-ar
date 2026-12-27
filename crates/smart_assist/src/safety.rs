// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The gate every path passes before anything is said about it, and every name passes before it
//! is sent.
//!
//! The spec puts this in Rust, locally, before any byte goes to the internet, and that is what
//! this module is: the ignore list, the refusal of `..`, the scope check and the refusal of
//! `C:\Windows`. A tool call that fails any of them is answered here and never reaches the model
//! as an invitation to try something else.

use std::fmt;
use std::path::{Path, PathBuf};

/// The lines the ignore list starts with: the spec's list, plus the browser profiles and
/// `AppData` it names, plus the files that hold what a browser and a password manager keep.
pub const DEFAULT_PATTERNS: &[&str] = &[
    "passwords*",
    ".ssh",
    "*.kdbx",
    "*.pfx",
    "*.key",
    "*.pem",
    ".env*",
    "*.env",
    "AppData",
    "User Data",
    "Local State",
    "Login Data",
    "Cookies",
    "Web Data",
    "logins.json",
    "key4.db",
    "wallet.dat",
    "*.pfx",
];

/// The patterns a user can add to and take off. Matching is by file or folder name, not by path:
/// `*.key` catches a key wherever it lies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IgnoreList {
    lines: Vec<String>,
}

impl Default for IgnoreList {
    fn default() -> Self {
        Self::with_defaults(&[])
    }
}

impl IgnoreList {
    /// The built-in lines, then the user's own, each once and in that order.
    pub fn with_defaults(extra: &[String]) -> Self {
        let mut lines: Vec<String> = Vec::new();
        for line in DEFAULT_PATTERNS
            .iter()
            .map(|line| (*line).to_owned())
            .chain(extra.iter().cloned())
        {
            let line = line.trim().to_owned();
            if !line.is_empty() && !lines.iter().any(|had| had.eq_ignore_ascii_case(&line)) {
                lines.push(line);
            }
        }
        Self { lines }
    }

    /// Every line, as the settings page shows them.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// The user's own lines (the ones after the built-in ones), as they are stored.
    pub fn extra(&self) -> Vec<String> {
        self.lines
            .iter()
            .filter(|line| {
                !DEFAULT_PATTERNS
                    .iter()
                    .any(|had| had.eq_ignore_ascii_case(line))
            })
            .cloned()
            .collect()
    }

    /// The line that refuses `name`, if one does.
    pub fn refuses_name(&self, name: &str) -> Option<&str> {
        self.lines
            .iter()
            .find(|pattern| glob(pattern, name))
            .map(String::as_str)
    }

    /// The line that refuses any part of `path`, if one does. Every component is checked, so a
    /// file inside a refused folder is refused too.
    pub fn refuses_path(&self, path: &Path) -> Option<&str> {
        let text = path.to_string_lossy();
        text.split(['\\', '/'])
            .filter(|part| !part.is_empty() && *part != ".")
            .find_map(|part| self.refuses_name(part))
    }
}

/// `*` matches any run of characters, `?` one, both case-insensitively; everything else is
/// itself. No regular expressions: a pattern is a line the user typed in a list.
fn glob(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let name: Vec<char> = name.to_lowercase().chars().collect();
    // Iterative, so a long name can't recurse deeply; `star` is the last `*` and where it was.
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, n));
            p += 1;
        } else if let Some((at, from)) = star {
            p = at + 1;
            n = from + 1;
            star = Some((at, from + 1));
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

/// What the assistant may look at: the folder the user is in, and any folder they attached on
/// purpose. A path outside it is refused rather than sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    roots: Vec<String>,
}

impl Scope {
    /// The folder the user is looking at (and everything below it).
    pub fn folder(path: impl AsRef<Path>) -> Self {
        Self::roots([path.as_ref().to_path_buf()])
    }

    /// Several roots: the current folder and the attached ones.
    pub fn roots(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        Self {
            roots: paths
                .into_iter()
                .map(|path| normalise(&path.to_string_lossy()).join("/"))
                .filter(|root| !root.is_empty())
                .collect(),
        }
    }

    /// The whole machine: every drive, every folder. The user asked for it, and the gate's own
    /// refusals (the Windows folder, `..` out of a root) still stand.
    pub fn device() -> Self {
        Self { roots: Vec::new() }
    }

    /// Whether `path` is inside one of the roots. A bare name ("report.pdf") counts as inside:
    /// it is a name in the current folder, which is the only place the app resolves it against.
    pub fn allows(&self, path: &Path) -> bool {
        let text = path.to_string_lossy();
        let parts = normalise(&text);
        if parts.is_empty() {
            return false;
        }
        if parts.len() == 1 && !text.contains(['\\', '/']) && !text.contains(':') {
            return true;
        }
        // No roots at all is the whole machine: the pane starts at a drive, not at one folder.
        if self.roots.is_empty() {
            return true;
        }
        let joined = parts.join("/");
        self.roots
            .iter()
            .any(|root| joined == *root || joined.starts_with(&format!("{root}/")))
    }

    /// Whether nothing has been added to the built-in patterns.
    pub fn is_empty(&self) -> bool {
        self.roots.is_empty()
    }
}

/// A path, lowercased and split, with `.` dropped. `..` is kept: it is the gate's job to refuse
/// it, not this one's to hide.
fn normalise(text: &str) -> Vec<String> {
    text.split(['\\', '/'])
        .filter(|part| !part.is_empty() && *part != ".")
        .map(str::to_lowercase)
        .collect()
}

/// Why a path was refused. Carries no path, so a refusal can be logged or shown as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Nothing to look at.
    Empty,
    /// A `..` anywhere: a way out of the scope by another name.
    ParentTraversal,
    /// `C:\Windows` and everything under it.
    Windows,
    /// Outside the folder the user allowed.
    OutsideScope,
    /// A line of the ignore list.
    Ignored(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("no path"),
            Self::ParentTraversal => f.write_str("a path with .. in it"),
            Self::Windows => f.write_str("the Windows folder"),
            Self::OutsideScope => f.write_str("a path outside the folder the user allowed"),
            Self::Ignored(pattern) => write!(f, "an ignored item ({pattern})"),
        }
    }
}

impl std::error::Error for Refusal {}

/// The gate: the ignore list and the scope together, asked once per path.
#[derive(Clone, Debug, Default)]
pub struct Gate {
    /// What may never leave, whatever the mode.
    pub ignore: IgnoreList,
    /// The folders the assistant may speak about.
    pub scope: Scope,
}

impl Gate {
    /// A gate over `scope`, with the user's own patterns on top of the built-in ones.
    pub fn new(scope: Scope, extra: &[String]) -> Self {
        Self {
            ignore: IgnoreList::with_defaults(extra),
            scope,
        }
    }

    /// Checks `path` and gives it back cleaned up, or says why not.
    pub fn check(&self, path: &Path) -> Result<PathBuf, Refusal> {
        let text = path.to_string_lossy();
        let parts = normalise(&text);
        if parts.is_empty() {
            return Err(Refusal::Empty);
        }
        if parts.iter().any(|part| part == "..") {
            return Err(Refusal::ParentTraversal);
        }
        // `C:\Windows`, `\\?\C:\Windows`, and a relative `Windows` at the top of a path.
        let drive_then_windows =
            parts.len() >= 2 && parts[0].ends_with(':') && parts[1] == "windows";
        let bare_windows = parts[0] == "windows";
        if drive_then_windows || bare_windows {
            return Err(Refusal::Windows);
        }
        if let Some(pattern) = self.ignore.refuses_path(path) {
            return Err(Refusal::Ignored(pattern.to_owned()));
        }
        if !self.scope.allows(path) {
            return Err(Refusal::OutsideScope);
        }
        Ok(path.to_path_buf())
    }
}

/// A file name as the model sees it: wrapped in the untrusted-data tags the system prompt
/// explains, with the characters that could end the tag taken out, and clamped.
pub fn untrusted(name: &str) -> String {
    const LIMIT: usize = 200;
    let mut clean = String::with_capacity(name.len() + 32);
    for ch in name.chars().take(LIMIT) {
        match ch {
            '<' => clean.push('‹'),
            '>' => clean.push('›'),
            c if c.is_control() => clean.push(' '),
            c => clean.push(c),
        }
    }
    format!("<untrusted-data>{clean}</untrusted-data>")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gate() -> Gate {
        Gate::new(Scope::folder(r"C:\Users\ahmed\Downloads"), &[])
    }

    #[test]
    fn the_defaults_refuse_what_the_spec_names() {
        let list = IgnoreList::default();
        for name in [
            "passwords.txt",
            "passwords",
            ".ssh",
            "id_rsa.kdbx",
            "server.pem",
            "a.key",
        ] {
            assert!(
                list.refuses_name(name).is_some(),
                "{name} should be refused"
            );
        }
        for name in [
            ".env",
            ".env.local",
            "AppData",
            "User Data",
            "Login Data",
            "logins.json",
        ] {
            assert!(
                list.refuses_name(name).is_some(),
                "{name} should be refused"
            );
        }
        for name in ["report.pdf", "holiday.mp4", "notes.txt", "keyboard.png"] {
            assert!(
                list.refuses_name(name).is_none(),
                "{name} should be allowed"
            );
        }
    }

    #[test]
    fn the_matching_is_case_insensitive_and_the_whole_name() {
        let list = IgnoreList::default();
        assert!(list.refuses_name("PASSWORDS.TXT").is_some());
        assert!(list.refuses_name("my-passwords.txt").is_none());
        assert!(list.refuses_name("key.pem.bak").is_none());
    }

    #[test]
    fn a_file_inside_an_ignored_folder_is_ignored_too() {
        let list = IgnoreList::default();
        let path = Path::new(r"C:\Users\ahmed\AppData\Roaming\x\settings.json");
        assert!(list.refuses_path(path).is_some());
    }

    #[test]
    fn a_user_line_is_added_once_and_can_be_taken_away() {
        let list = IgnoreList::with_defaults(&["secret*".into(), "  ".into(), "SECRET*".into()]);
        assert_eq!(list.extra(), vec!["secret*".to_owned()]);
        assert!(list.refuses_name("secret-plan.docx").is_some());
    }

    #[test]
    fn a_path_with_two_dots_is_refused() {
        assert_eq!(
            gate().check(Path::new(
                r"C:\Users\ahmed\Downloads\..\..\Windows\System32\x.dll"
            )),
            Err(Refusal::ParentTraversal)
        );
    }

    #[test]
    fn the_windows_folder_is_refused_even_inside_the_scope() {
        let gate = Gate::new(Scope::folder(r"C:\Windows"), &[]);
        assert_eq!(
            gate.check(Path::new(r"C:\Windows\System32\cmd.exe")),
            Err(Refusal::Windows)
        );
    }

    #[test]
    fn a_path_outside_the_scope_is_refused() {
        let gate = gate();
        assert_eq!(
            gate.check(Path::new(r"C:\Users\ahmed\Documents\tax.pdf")),
            Err(Refusal::OutsideScope)
        );
        assert!(
            gate.check(Path::new(r"C:\Users\ahmed\Downloads\a\b\report.pdf"))
                .is_ok()
        );
    }

    #[test]
    fn a_bare_name_is_a_name_in_the_current_folder() {
        let gate = gate();
        assert!(gate.check(Path::new("report.pdf")).is_ok());
        assert_eq!(
            gate.check(Path::new("passwords.txt")),
            Err(Refusal::Ignored("passwords*".into()))
        );
    }

    #[test]
    fn a_refused_name_never_reaches_the_model_as_markup() {
        let tagged = untrusted("a<b>c\u{7}d");
        assert_eq!(tagged, "<untrusted-data>a‹b›c d</untrusted-data>");
        let inner = tagged
            .trim_start_matches("<untrusted-data>")
            .trim_end_matches("</untrusted-data>");
        assert!(!inner.contains('<'));
        assert!(!inner.contains('>'));
    }

    #[test]
    fn a_long_name_is_clamped() {
        let tagged = untrusted(&"x".repeat(500));
        assert!(tagged.len() < 250);
    }
}
