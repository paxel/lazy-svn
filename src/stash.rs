//! lazysvn's own stash: local changes saved as patch files in the state folder, one
//! folder per working copy, and put back with `svn patch`.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// One stash: a patch file and the name it was saved under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shelf {
    pub file: PathBuf,
    pub name: String,
}

/// A file or folder name made of `text`: every character that is no letter, digit,
/// space, `-` or `_` becomes `_`.
fn safe(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The stash folder of the working copy `wc`, an absolute path, in `state_dir`.
pub fn dir(state_dir: &Path, wc: &Path) -> PathBuf {
    state_dir
        .join("stash")
        .join(safe(&wc.display().to_string()))
}

/// The stashes in `dir`, newest first. A missing folder holds none.
pub fn list(dir: &Path) -> Vec<Shelf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "patch"))
        .collect();
    files.sort();
    files.reverse();
    files
        .into_iter()
        .map(|file| {
            let stem = file
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            // The stem is `<seconds>-<counter>-<name>`.
            let name = stem.splitn(3, '-').nth(2).unwrap_or_default().to_string();
            Shelf { file, name }
        })
        .collect()
}

/// Saves `patch` as a new stash named `name` in `dir`, and returns its file.
pub fn save(dir: &Path, name: &str, patch: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    let name = safe(name.trim());
    let mut counter: u32 = 0;
    loop {
        let file = dir.join(format!("{seconds:012}-{counter:03}-{name}.patch"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file)
        {
            Ok(mut out) => {
                std::io::Write::write_all(&mut out, patch.as_bytes())?;
                return Ok(file);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && counter < 999 => {
                counter = counter.saturating_add(1);
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stashes_are_listed_newest_first_with_their_names() {
        let dir = tempfile::tempdir().unwrap();
        let folder = super::dir(dir.path(), Path::new("/home/me/wc"));
        assert!(folder.ends_with("stash/_home_me_wc"));
        assert_eq!(list(&folder), vec![]);
        let first = save(&folder, "first try", "a").unwrap();
        let second = save(&folder, "fix/2", "b").unwrap();
        let shelves = list(&folder);
        assert_eq!(
            shelves,
            vec![
                Shelf {
                    file: second.clone(),
                    name: "fix_2".into()
                },
                Shelf {
                    file: first,
                    name: "first try".into()
                },
            ]
        );
        assert_eq!(std::fs::read_to_string(second).unwrap(), "b");
    }
}
