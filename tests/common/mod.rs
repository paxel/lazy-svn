//! A throwaway Subversion repository and working copy for integration tests.
// Each test file uses its own part of these helpers.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

/// Whether `svn` and `svnadmin` can be run here. Tests skip themselves without them.
pub fn svn_available() -> bool {
    ["svn", "svnadmin"].iter().all(|tool| {
        Command::new(tool)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

/// A repository with a `trunk` and a checkout of it.
pub struct Fixture {
    _dir: TempDir,
    pub url: String,
    pub wc: PathBuf,
}

pub fn run(dir: &Path, program: &str, args: &[&str]) {
    let output = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{program} {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

impl Fixture {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        run(dir.path(), "svnadmin", &["create", repo.to_str().unwrap()]);
        let url = format!("file://{}/trunk", repo.display());
        run(dir.path(), "svn", &["mkdir", "-q", "-m", "init", &url]);
        let wc = dir.path().join("wc");
        run(
            dir.path(),
            "svn",
            &["checkout", "-q", &url, wc.to_str().unwrap()],
        );
        Fixture { _dir: dir, url, wc }
    }

    /// Lets the repository change log messages, with a `pre-revprop-change` hook that
    /// allows everything.
    pub fn allow_revprop_changes(&self) {
        let hook = self._dir.path().join("repo/hooks/pre-revprop-change");
        std::fs::write(&hook, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    /// Moves the repository to `repo-moved` and returns its new root URL.
    pub fn move_repository(&self) -> String {
        let moved = self._dir.path().join("repo-moved");
        std::fs::rename(self._dir.path().join("repo"), &moved).unwrap();
        format!("file://{}", moved.display())
    }

    pub fn write(&self, name: &str, content: &str) {
        std::fs::write(self.wc.join(name), content).unwrap();
    }

    pub fn svn(&self, args: &[&str]) {
        run(&self.wc, "svn", args);
    }

    /// Commits a new file `name` from a second checkout, so this one is out of date.
    /// Returns the file's path in the second checkout.
    pub fn second_checkout_after_commit(&self, name: &str) -> PathBuf {
        let other = self._dir.path().join("other-wc");
        run(
            self._dir.path(),
            "svn",
            &["checkout", "-q", &self.url, other.to_str().unwrap()],
        );
        let file = other.join(name);
        std::fs::write(&file, "from elsewhere\n").unwrap();
        run(&other, "svn", &["add", "-q", name]);
        run(
            &other,
            "svn",
            &["commit", "-q", "-m", "Commit from elsewhere"],
        );
        file
    }
}
