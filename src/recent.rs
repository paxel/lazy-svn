//! The working copies lazysvn has opened, newest first, kept in the state folder.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// How many working copies the list keeps.
pub const KEEP: usize = 20;

/// The folder for state that should outlive a cleared cache: the platform's state
/// folder plus `lazysvn`. `os` is `std::env::consts::OS`; `env` reads a variable.
pub fn state_dir(os: &str, env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let absolute = |name: &str| {
        env(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let base = match os {
        "windows" => absolute("APPDATA"),
        "macos" => absolute("HOME").map(|home| home.join("Library").join("Application Support")),
        _ => absolute("XDG_STATE_HOME")
            .or_else(|| absolute("HOME").map(|home| home.join(".local").join("state"))),
    };
    base.map(|base| base.join("lazysvn"))
}

/// Whether `path` is a folder inside a working copy: it or a folder above it has `.svn`.
pub fn is_working_copy(path: &Path) -> bool {
    path.is_dir() && path.ancestors().any(|dir| dir.join(".svn").is_dir())
}

/// `list` with `path` moved to the front, at most [`KEEP`] entries long.
pub fn remember(list: Vec<PathBuf>, path: PathBuf) -> Vec<PathBuf> {
    let rest: Vec<PathBuf> = list.into_iter().filter(|p| *p != path).collect();
    std::iter::once(path).chain(rest).take(KEEP).collect()
}

/// The list file, `recent.json` in the state folder: a JSON array of paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recent {
    file: PathBuf,
}

impl Recent {
    pub fn new(dir: &Path) -> Recent {
        Recent {
            file: dir.join("recent.json"),
        }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The remembered working copies, newest first; a missing or broken file is empty.
    pub fn read(&self) -> Vec<PathBuf> {
        fs::read_to_string(&self.file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn write(&self, list: &[PathBuf]) -> io::Result<()> {
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(list).map_err(io::Error::other)?;
        fs::write(&self.file, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            vars.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn the_state_folder_follows_each_platform() {
        assert_eq!(
            state_dir("linux", env(&[("XDG_STATE_HOME", "/s"), ("HOME", "/h")])),
            Some(PathBuf::from("/s/lazysvn"))
        );
        assert_eq!(
            state_dir("linux", env(&[("XDG_STATE_HOME", "rel"), ("HOME", "/h")])),
            Some(PathBuf::from("/h/.local/state/lazysvn"))
        );
        assert_eq!(
            state_dir("macos", env(&[("HOME", "/Users/a")])),
            Some(PathBuf::from(
                "/Users/a/Library/Application Support/lazysvn"
            ))
        );
        assert_eq!(state_dir("linux", env(&[])), None);
        let windows = state_dir(
            "windows",
            env(&[("APPDATA", r"C:\Users\a\AppData\Roaming")]),
        );
        assert_eq!(windows.is_some(), cfg!(windows));
    }

    #[test]
    fn remember_puts_the_path_first_once_and_keeps_twenty() {
        let paths: Vec<PathBuf> = (0..25).map(|i| PathBuf::from(format!("/wc{i}"))).collect();
        let list = paths.iter().cloned().fold(Vec::new(), remember);
        assert_eq!(list.len(), KEEP);
        assert_eq!(list.first(), Some(&PathBuf::from("/wc24")));
        let list = remember(list, PathBuf::from("/wc10"));
        assert_eq!(list.first(), Some(&PathBuf::from("/wc10")));
        assert_eq!(list.iter().filter(|p| **p == Path::new("/wc10")).count(), 1);
        assert_eq!(list.len(), KEEP);
    }

    #[test]
    fn the_list_survives_a_round_trip_and_a_broken_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let recent = Recent::new(&dir.path().join("state"));
        assert!(recent.read().is_empty());
        let list = vec![PathBuf::from("/a"), PathBuf::from("/b c")];
        recent.write(&list).unwrap();
        assert_eq!(recent.read(), list);
        fs::write(recent.file(), "not json").unwrap();
        assert!(recent.read().is_empty());
    }

    #[test]
    fn a_working_copy_has_svn_in_it_or_above_it() {
        let dir = tempfile::tempdir().unwrap();
        let wc = dir.path().join("wc");
        fs::create_dir_all(wc.join(".svn")).unwrap();
        fs::create_dir_all(wc.join("src")).unwrap();
        assert!(is_working_copy(&wc));
        assert!(is_working_copy(&wc.join("src")));
        assert!(!is_working_copy(dir.path()));
        assert!(!is_working_copy(&wc.join("gone")));
    }
}
