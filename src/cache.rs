//! The log kept on disk: one JSON Lines file per repository, one revision per line.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::svn::LogEntry;

/// The folder the stored logs go to: the platform's cache folder plus `lazysvn`.
/// `os` is `std::env::consts::OS`; `env` reads an environment variable.
pub fn cache_dir(os: &str, env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let absolute = |name: &str| {
        env(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let base = match os {
        "windows" => absolute("LOCALAPPDATA"),
        "macos" => absolute("HOME").map(|home| home.join("Library").join("Caches")),
        _ => absolute("XDG_CACHE_HOME").or_else(|| absolute("HOME").map(|h| h.join(".cache"))),
    };
    base.map(|base| base.join("lazysvn"))
}

/// One line of the file: a revision, and the log it was read for (`^/trunk`).
/// `svn log` of a path follows its copies, so each log target keeps its own revisions.
#[derive(Serialize)]
struct LineOut<'a> {
    target: &'a str,
    #[serde(flatten)]
    entry: &'a LogEntry,
}

#[derive(Deserialize)]
struct LineIn {
    target: String,
    #[serde(flatten)]
    entry: LogEntry,
}

/// The stored log of one log target in one repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogStore {
    file: PathBuf,
    target: String,
}

impl LogStore {
    /// The store for `target` (`^/trunk`) of the repository `uuid`, in `dir`.
    /// `None` when the uuid is not one, so it cannot name a file outside `dir`.
    pub fn open(dir: &Path, uuid: &str, target: &str) -> Option<LogStore> {
        let valid = !uuid.is_empty() && uuid.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        valid.then(|| LogStore {
            file: dir.join(format!("{uuid}.jsonl")),
            target: target.to_string(),
        })
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The stored revisions of this target, newest first. Lines that cannot be read are
    /// skipped; a revision stored twice counts once.
    pub fn read(&self) -> io::Result<Vec<LogEntry>> {
        let text = match fs::read_to_string(&self.file) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut entries = BTreeMap::new();
        for line in text.lines() {
            if let Ok(line) = serde_json::from_str::<LineIn>(line)
                && line.target == self.target
            {
                entries.insert(line.entry.revision, line.entry);
            }
        }
        Ok(entries.into_values().rev().collect())
    }

    /// Deletes the repository's stored log, of every target.
    pub fn clear(&self) -> io::Result<()> {
        match fs::remove_file(&self.file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Adds revisions of this target to the file.
    pub fn append(&self, entries: &[LogEntry]) -> io::Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut text = String::new();
        for entry in entries {
            let line = LineOut {
                target: &self.target,
                entry,
            };
            text.push_str(&serde_json::to_string(&line).map_err(io::Error::other)?);
            text.push('\n');
        }
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file)?
            .write_all(text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svn::ChangedPath;

    fn env(vars: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let vars: Vec<(String, String)> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |name| vars.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
    }

    #[test]
    fn the_cache_folder_follows_the_platform() {
        let home = [("HOME", "/home/u")];
        assert_eq!(
            cache_dir("linux", env(&home)),
            Some(PathBuf::from("/home/u/.cache/lazysvn"))
        );
        assert_eq!(
            cache_dir(
                "linux",
                env(&[("HOME", "/home/u"), ("XDG_CACHE_HOME", "/c")])
            ),
            Some(PathBuf::from("/c/lazysvn"))
        );
        assert_eq!(
            cache_dir(
                "linux",
                env(&[("HOME", "/home/u"), ("XDG_CACHE_HOME", "rel")])
            ),
            Some(PathBuf::from("/home/u/.cache/lazysvn"))
        );
        assert_eq!(
            cache_dir("macos", env(&home)),
            Some(PathBuf::from("/home/u/Library/Caches/lazysvn"))
        );
        assert_eq!(cache_dir("linux", env(&[])), None);
        assert_eq!(cache_dir("windows", env(&home)), None);
    }

    pub(crate) fn entry(revision: u64) -> LogEntry {
        LogEntry {
            revision,
            author: "alice".into(),
            date: "2026-12-12T13:41:45.991512Z".into(),
            message: format!("Change {revision}\n\"quoted\""),
            paths: vec![ChangedPath {
                action: "M".into(),
                path: "/trunk/a.txt".into(),
            }],
        }
    }

    const UUID: &str = "1280617a-0d77-4d1c-9834-544e47f3f0e5";

    #[test]
    fn only_a_uuid_names_the_file() {
        let dir = Path::new("/c");
        assert_eq!(
            LogStore::open(dir, UUID, "^/trunk").map(|s| s.file().to_path_buf()),
            Some(PathBuf::from(format!("/c/{UUID}.jsonl")))
        );
        assert_eq!(LogStore::open(dir, "../../etc/passwd", "^/trunk"), None);
        assert_eq!(LogStore::open(dir, "", "^/trunk"), None);
    }

    #[test]
    fn stored_revisions_come_back_per_target_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let trunk = LogStore::open(&dir.path().join("sub"), UUID, "^/trunk").unwrap();
        let branch = LogStore::open(&dir.path().join("sub"), UUID, "^/branches/b").unwrap();
        assert_eq!(trunk.read().unwrap(), vec![]);
        trunk.append(&[entry(5), entry(4)]).unwrap();
        branch.append(&[entry(6)]).unwrap();
        trunk.append(&[entry(9), entry(4)]).unwrap();
        trunk.append(&[]).unwrap();
        let mut file = OpenOptions::new().append(true).open(trunk.file()).unwrap();
        file.write_all(b"not json\n").unwrap();
        let revisions = |store: &LogStore| -> Vec<u64> {
            store.read().unwrap().iter().map(|e| e.revision).collect()
        };
        assert_eq!(revisions(&trunk), vec![9, 5, 4]);
        assert_eq!(revisions(&branch), vec![6]);
        assert_eq!(trunk.read().unwrap()[1], entry(5));
        trunk.clear().unwrap();
        assert_eq!(revisions(&branch), Vec::<u64>::new());
        trunk.clear().unwrap();
    }
}
