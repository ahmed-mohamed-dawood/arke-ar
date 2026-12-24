//! Short names for paths (#14): `docs` typed in the path bar, the palette or a jump asks for the
//! folder the user gave that name, and `docs\2026` for a folder inside it.
//!
//! The names live in the settings, one per entry as `name=path`
//! (`docs=C:\Users\ahmed\Documents`), and are read by [`parse`]. A name is matched whatever its
//! case, and only when the typed text is the name alone or the name followed by a separator: a
//! folder really called `docs2` or a file `docs.txt` is still that, since neither is the name.

use std::path::PathBuf;

/// Longest name, in characters. A name is typed, so it stays short.
pub const NAME_MAX: usize = 32;

/// A name the user gave a path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alias {
    /// The name typed (`docs`).
    pub name: String,
    /// The path it stands for.
    pub path: PathBuf,
}

/// The aliases of `entries`, each `name=path`: a line that isn't one is skipped, and a name given
/// twice keeps its last path, so a later line corrects an earlier one.
pub fn parse(entries: &[String]) -> Vec<Alias> {
    let mut out: Vec<Alias> = Vec::new();
    for entry in entries {
        let Some(alias) = parse_one(entry) else {
            continue;
        };
        match out
            .iter_mut()
            .find(|a| a.name.eq_ignore_ascii_case(&alias.name))
        {
            Some(slot) => *slot = alias,
            None => out.push(alias),
        }
    }
    out
}

/// One entry as an alias, or `None` when it isn't `name=path` with a name that can be typed.
fn parse_one(entry: &str) -> Option<Alias> {
    let entry = entry.trim();
    if entry.is_empty() || entry.starts_with('#') {
        return None;
    }
    let (name, path) = entry.split_once('=')?;
    let name = name.trim();
    let path = path.trim().trim_matches('"').trim();
    if !valid_name(name) || path.is_empty() {
        return None;
    }
    Some(Alias {
        name: name.to_owned(),
        path: PathBuf::from(path),
    })
}

/// Whether `name` can be an alias: no separator, no `=` or `:`, and not too long.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= NAME_MAX
        && !name.contains(['\\', '/', '=', ':', '*', '?', '"', '<', '>', '|'])
}

/// The path `input` asks for, when it starts with one of `aliases`: the name alone, or the name
/// and a separator and the rest (`docs\2026`, `docs/2026`).
pub fn resolve(aliases: &[Alias], input: &str) -> Option<PathBuf> {
    let input = input.trim().trim_matches('"').trim();
    if input.is_empty() {
        return None;
    }
    let (head, rest) = match input.find(['\\', '/']) {
        Some(at) => (&input[..at], &input[at + 1..]),
        None => (input, ""),
    };
    let alias = aliases.iter().find(|a| a.name.eq_ignore_ascii_case(head))?;
    let mut path = alias.path.clone();
    // Both separators, joined the way the system writes paths, so a name typed with either one
    // lands in the same place.
    for part in rest.split(['\\', '/']).filter(|part| !part.is_empty()) {
        path.push(part);
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| (*line).to_owned()).collect()
    }

    #[test]
    fn an_entry_is_a_name_and_a_path() {
        let aliases = parse(&entries(&[
            "docs=C:\\Users\\ahmed\\Documents",
            "  pics = D:\\Photos  ",
            "net=\\\\server\\share",
        ]));
        assert_eq!(aliases.len(), 3);
        assert_eq!(aliases[0].name, "docs");
        assert_eq!(
            aliases[0].path,
            PathBuf::from("C:\\Users\\ahmed\\Documents")
        );
        assert_eq!(aliases[1].name, "pics");
        assert_eq!(aliases[1].path, PathBuf::from("D:\\Photos"));
        assert_eq!(aliases[2].path, PathBuf::from("\\\\server\\share"));
    }

    /// A line that isn't `name=path` is skipped rather than taken as a name.
    #[test]
    fn lines_that_are_not_aliases_are_skipped() {
        let aliases = parse(&entries(&[
            "",
            "   ",
            "# a comment",
            "no separator here",
            "=C:\\nopath",
            "name=",
            "bad\\name=C:\\x",
            "ok=C:\\x",
        ]));
        assert_eq!(aliases.len(), 1);
        assert_eq!(aliases[0].name, "ok");
    }

    /// The same name twice keeps the last path: a later line corrects an earlier one.
    #[test]
    fn a_name_given_twice_keeps_its_last_path() {
        let aliases = parse(&entries(&["docs=C:\\one", "DOCS=C:\\two"]));
        assert_eq!(aliases.len(), 1);
        assert_eq!(aliases[0].path, PathBuf::from("C:\\two"));
    }

    #[test]
    fn a_name_alone_or_with_a_folder_inside_it() {
        let aliases = parse(&entries(&["docs=C:\\Users\\ahmed\\Documents"]));
        assert_eq!(
            resolve(&aliases, "docs"),
            Some(PathBuf::from("C:\\Users\\ahmed\\Documents"))
        );
        let year = PathBuf::from("C:\\Users\\ahmed\\Documents").join("2026");
        assert_eq!(resolve(&aliases, "docs\\2026"), Some(year));
        let report = PathBuf::from("C:\\Users\\ahmed\\Documents")
            .join("2026")
            .join("report");
        assert_eq!(resolve(&aliases, "docs/2026/report"), Some(report.clone()));
        assert_eq!(resolve(&aliases, "docs\\2026\\report"), Some(report));
        // The case of the typed name doesn't matter.
        assert_eq!(
            resolve(&aliases, "  DOCS  "),
            Some(PathBuf::from("C:\\Users\\ahmed\\Documents"))
        );
        // A quoted path bar entry.
        assert_eq!(
            resolve(&aliases, "\"docs\""),
            Some(PathBuf::from("C:\\Users\\ahmed\\Documents"))
        );
    }

    /// A name that only starts like an alias is a name of its own: `docs2` and `docs.txt` are not
    /// the alias `docs`.
    #[test]
    fn a_name_that_only_starts_like_an_alias_is_not_one() {
        let aliases = parse(&entries(&["docs=C:\\Users\\ahmed\\Documents"]));
        assert_eq!(resolve(&aliases, "docs2"), None);
        assert_eq!(resolve(&aliases, "docs.txt"), None);
        assert_eq!(resolve(&aliases, "C:\\Windows"), None);
        assert_eq!(resolve(&aliases, ""), None);
        assert_eq!(resolve(&[], "docs"), None);
    }
}
