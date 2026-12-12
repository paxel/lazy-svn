//! Runs the `svn` command-line client and reads its `--xml` output.

mod xml;

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub use xml::{ChangedPath, FileStatus, Info, Item, LogEntry, parse_info, parse_log, parse_status};

/// What went wrong when running `svn`.
#[derive(Debug)]
pub enum SvnError {
    /// `svn` could not be started, usually because it is not installed.
    Spawn(std::io::Error),
    /// `svn <args>` ran and failed; `stderr` holds its message.
    Failed { args: Vec<String>, stderr: String },
    /// `svn` answered with XML this program does not understand.
    Parse(String),
}

impl fmt::Display for SvnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SvnError::Spawn(e) if e.kind() == std::io::ErrorKind::NotFound => write!(
                f,
                "svn is not installed or not on PATH; install Subversion's command-line client"
            ),
            SvnError::Spawn(e) => write!(f, "cannot run svn: {e}"),
            SvnError::Failed { stderr, .. } => write!(f, "{}", stderr.trim()),
            SvnError::Parse(e) => write!(f, "cannot read svn output: {e}"),
        }
    }
}

impl std::error::Error for SvnError {}

/// svn error codes of a failed login or an untrusted server certificate: authorization
/// failed, no credentials available, server certificate verification failed.
const AUTH_ERRORS: [&str; 3] = ["E170001", "E215004", "E230001"];

impl SvnError {
    /// Whether `svn` failed because it needed to ask for a login or certificate trust,
    /// which `--non-interactive` forbids.
    pub fn is_auth(&self) -> bool {
        match self {
            SvnError::Failed { stderr, .. } => AUTH_ERRORS.iter().any(|code| stderr.contains(code)),
            _ => false,
        }
    }
}

pub type Result<T> = std::result::Result<T, SvnError>;

/// A Subversion working copy, driven through the `svn` command.
#[derive(Debug, Clone)]
pub struct Svn {
    dir: PathBuf,
}

impl Svn {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Svn { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The command `svn --non-interactive <args>`, run in the working copy.
    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new("svn");
        command
            .arg("--non-interactive")
            .args(args)
            .current_dir(&self.dir);
        command
    }

    /// Runs `svn --non-interactive <args>` and returns its standard output.
    pub fn run(&self, args: &[&str]) -> Result<String> {
        let output = self.command(args).output().map_err(SvnError::Spawn)?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(SvnError::Failed {
                args: args.iter().map(|a| a.to_string()).collect(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            })
        }
    }

    pub fn status(&self) -> Result<Vec<FileStatus>> {
        xml::parse_status(&self.run(&["status", "--xml"])?)
    }

    pub fn info(&self) -> Result<Info> {
        xml::parse_info(&self.run(&["info", "--xml"])?)
    }

    /// Up to `limit` log entries of `url`, newest first, starting below
    /// revision `below` when given.
    pub fn log(&self, url: &str, below: Option<u64>, limit: u32) -> Result<Vec<LogEntry>> {
        let limit = limit.to_string();
        let range = below.map(|r| format!("{}:0", r.saturating_sub(1)));
        let mut args = vec!["log", "--xml", "-v", "--limit", &limit];
        if let Some(range) = &range {
            args.push("-r");
            args.push(range);
        }
        args.push(url);
        xml::parse_log(&self.run(&args)?)
    }

    /// Puts unversioned paths under version control.
    pub fn add(&self, paths: &[String]) -> Result<String> {
        self.run(&with_paths(&["add", "--"], paths))
    }

    /// Schedules versioned paths for deletion and removes them from disk.
    pub fn delete(&self, paths: &[String]) -> Result<String> {
        self.run(&with_paths(&["delete", "--"], paths))
    }

    /// Undoes the local changes of `paths`, including everything below a directory.
    pub fn revert(&self, paths: &[String]) -> Result<String> {
        self.run(&with_paths(&["revert", "--depth", "infinity", "--"], paths))
    }

    /// Brings the whole working copy up to the newest revision. Conflicts are postponed.
    pub fn update(&self) -> Result<String> {
        self.run(&["update"])
    }

    /// Marks a conflict of `path` as resolved, keeping the version `accept` names
    /// (`mine-full`, `theirs-full` or `working`).
    pub fn resolve(&self, path: &str, accept: &str) -> Result<String> {
        self.run(&["resolve", "--accept", accept, "--", path])
    }

    /// Commits `paths`, or every change of the working copy when `paths` is empty.
    pub fn commit(&self, message: &str, paths: &[String]) -> Result<String> {
        self.run(&with_paths(&["commit", "-m", message, "--"], paths))
    }

    /// The plain-text diff of one path against its base revision.
    pub fn diff(&self, path: &str) -> Result<String> {
        self.run(&["diff", "--", path])
    }
}

fn with_paths<'a>(args: &[&'a str], paths: &'a [String]) -> Vec<&'a str> {
    args.iter()
        .copied()
        .chain(paths.iter().map(String::as_str))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(stderr: &str) -> SvnError {
        SvnError::Failed {
            args: vec!["update".into()],
            stderr: stderr.into(),
        }
    }

    #[test]
    fn a_missing_svn_says_what_to_install() {
        let missing = SvnError::Spawn(std::io::Error::from(std::io::ErrorKind::NotFound));
        assert_eq!(
            missing.to_string(),
            "svn is not installed or not on PATH; install Subversion's command-line client"
        );
        let denied = SvnError::Spawn(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert!(denied.to_string().starts_with("cannot run svn: "));
    }

    #[test]
    fn login_and_certificate_failures_are_auth_errors() {
        assert!(
            failed("svn: E170013: Unable to connect\nsvn: E215004: No more credentials").is_auth()
        );
        assert!(failed("svn: E170001: Authorization failed").is_auth());
        assert!(failed("svn: E230001: Server SSL certificate verification failed").is_auth());
        assert!(!failed("svn: E155007: not a working copy").is_auth());
    }
}
