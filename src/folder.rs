//! The folder a plan works in: paths that stay inside it, patterns, and what it holds.

use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// Whether a path stays inside the folder: not blank, not from the root, no drive and no `..` part.
pub fn inside(path: &str) -> bool {
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic();
    let blank = path.trim().is_empty();
    let rooted = path.starts_with('/') || path.starts_with('\\');
    let up = path.split(['/', '\\']).any(|part| part == "..");
    !(blank || rooted || drive || up)
}

/// Whether a name matches a pattern, where `*` stands for any text.
pub fn matches(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return rest.is_empty();
    };
    for part in middle {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.len() >= last.len() && rest.ends_with(last)
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<PathBuf> = fs::read_dir(folder)
        .map(|read| {
            read.filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default();
    entries.sort();
    entries
}

fn name(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
}

/// The files of the folder that match a pattern, where `*` stands for any text within a name.
pub fn files(folder: &Path, pattern: &str) -> Vec<PathBuf> {
    let parts: Vec<&str> = pattern
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    let Some((last, folders)) = parts.split_last() else {
        return Vec::new();
    };
    let mut places = vec![folder.to_owned()];
    for part in folders {
        places = places
            .iter()
            .flat_map(|place| {
                if part.contains('*') {
                    entries(place)
                        .into_iter()
                        .filter(|entry| entry.is_dir() && matches(part, name(entry)))
                        .collect()
                } else {
                    let next = place.join(part);
                    if next.is_dir() {
                        vec![next]
                    } else {
                        Vec::new()
                    }
                }
            })
            .collect();
    }
    places
        .iter()
        .flat_map(|place| {
            entries(place)
                .into_iter()
                .filter(|entry| entry.is_file() && matches(last, name(entry)))
        })
        .collect()
}

/// A fingerprint of everything the folder holds, leaving out the runner's own `.vpf` and `.git` folders.
pub fn digest(folder: &Path) -> u64 {
    fn walk(path: &Path, base: &Path, hasher: &mut DefaultHasher) {
        for entry in entries(path) {
            let entry_name = name(&entry);
            if entry_name == ".git" || (path == base && entry_name == ".vpf") {
                continue;
            }
            entry.strip_prefix(base).unwrap_or(&entry).hash(hasher);
            if entry.is_dir() {
                walk(&entry, base, hasher);
            } else {
                fs::read(&entry).unwrap_or_default().hash(hasher);
            }
        }
    }
    let mut hasher = DefaultHasher::new();
    walk(folder, folder, &mut hasher);
    hasher.finish()
}

/// What the files that match some patterns hold, by path.
pub fn contents(folder: &Path, patterns: &[String]) -> BTreeMap<PathBuf, u64> {
    patterns
        .iter()
        .flat_map(|pattern| files(folder, pattern))
        .map(|file| {
            let mut hasher = DefaultHasher::new();
            fs::read(&file).unwrap_or_default().hash(&mut hasher);
            (file, hasher.finish())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{inside, matches};

    #[test]
    fn a_star_stands_for_any_text() {
        assert!(matches("*.md", "report.md"));
        assert!(matches("report-*-final.md", "report-2026-final.md"));
        assert!(matches("*", ""));
        assert!(matches("a*a", "aa"));
        assert!(!matches("a*a", "a"));
        assert!(!matches("*.md", "report.txt"));
        assert!(!matches("report.md", "report.mdx"));
    }

    #[test]
    fn paths_stay_inside() {
        assert!(inside("reports/march.md"));
        assert!(inside("a..b/c"));
        for path in ["", " ", "/a", "\\a", "C:/a", "c:a", "a/../b", "..\\a"] {
            assert!(!inside(path), "{path}");
        }
    }
}
