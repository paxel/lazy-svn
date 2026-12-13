//! Runs the `svn` command-line client and reads its `--xml` output.

mod xml;

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

pub use xml::{
    ChangedPath, FileStatus, Info, Item, Lock, LogEntry, Property, parse_info, parse_lock,
    parse_log, parse_properties, parse_status, parse_status_all,
};

/// How much of a folder a working copy holds, from nothing to everything below it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Depth {
    /// Only the folder itself.
    Empty,
    /// Its files, no folders.
    Files,
    /// Its files and folders, each folder empty.
    Immediates,
    /// Everything below it.
    #[default]
    Infinity,
}

impl Depth {
    pub const ALL: [Depth; 4] = [
        Depth::Empty,
        Depth::Files,
        Depth::Immediates,
        Depth::Infinity,
    ];

    /// The name svn uses.
    pub fn name(self) -> &'static str {
        match self {
            Depth::Empty => "empty",
            Depth::Files => "files",
            Depth::Immediates => "immediates",
            Depth::Infinity => "infinity",
        }
    }

    /// The depth svn calls `name`.
    pub fn parse(name: &str) -> Option<Depth> {
        Depth::ALL.into_iter().find(|d| d.name() == name.trim())
    }

    /// The next depth, round: Space in a popup steps through them.
    pub fn next(self) -> Depth {
        match self {
            Depth::Empty => Depth::Files,
            Depth::Files => Depth::Immediates,
            Depth::Immediates => Depth::Infinity,
            Depth::Infinity => Depth::Empty,
        }
    }

    /// The depth before, round.
    pub fn previous(self) -> Depth {
        match self {
            Depth::Empty => Depth::Infinity,
            Depth::Files => Depth::Empty,
            Depth::Immediates => Depth::Files,
            Depth::Infinity => Depth::Immediates,
        }
    }
}

/// What went wrong when running `svn`.
#[derive(Debug)]
pub enum SvnError {
    /// The svn binary `program` could not be started, usually because it is not installed.
    Spawn {
        program: String,
        error: std::io::Error,
    },
    /// `svn <args>` ran and failed; `stderr` holds its message.
    Failed { args: Vec<String>, stderr: String },
    /// `svn` answered with XML this program does not understand.
    Parse(String),
}

impl fmt::Display for SvnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SvnError::Spawn { program, error } if error.kind() == std::io::ErrorKind::NotFound => {
                write!(
                    f,
                    "{program} not found; install Subversion's command-line client, \
                     or pass its path with --svn"
                )
            }
            SvnError::Spawn { program, error } => write!(f, "cannot run {program}: {error}"),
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

/// svn's warning for a property that is not set.
const NO_PROPERTY: &str = "W200017";

/// svn's error when the repository has no `pre-revprop-change` hook.
const NO_REVPROP_HOOK: &str = "E165006";

/// svn's error for a path that did not exist in the revision asked for.
const NO_LOCATION: &str = "E195012";

pub type Result<T> = std::result::Result<T, SvnError>;

/// The svn commands run so far, each followed by the first line of its error when it
/// failed. Every clone of an [`Svn`] writes to the same journal, threads included.
#[derive(Debug, Clone, Default)]
pub struct Journal(Arc<Mutex<Vec<String>>>);

impl Journal {
    pub fn push(&self, line: impl Into<String>) {
        if let Ok(mut lines) = self.0.lock() {
            lines.push(line.into());
        }
    }

    /// A copy of every line so far.
    pub fn lines(&self) -> Vec<String> {
        self.0.lock().map(|l| l.clone()).unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.0.lock().map(|l| l.len()).unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The first non-empty line of an error message.
fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default()
}

/// A Subversion working copy, driven through the `svn` command.
#[derive(Debug, Clone)]
pub struct Svn {
    dir: PathBuf,
    program: PathBuf,
    journal: Journal,
}

impl Svn {
    /// The working copy `dir`, driven through `svn` from `PATH`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Svn {
            dir: dir.into(),
            program: PathBuf::from("svn"),
            journal: Journal::default(),
        }
    }

    /// The working copy `dir`, driven by the same program and writing the same journal.
    pub fn at(&self, dir: impl Into<PathBuf>) -> Svn {
        Svn {
            dir: dir.into(),
            program: self.program.clone(),
            journal: self.journal.clone(),
        }
    }

    pub fn journal(&self) -> &Journal {
        &self.journal
    }

    /// Runs `program` instead of `svn` from `PATH`.
    pub fn with_program(mut self, program: impl Into<PathBuf>) -> Self {
        self.program = program.into();
        self
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The command `svn --non-interactive <args>`, run in the working copy.
    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(&self.program);
        command
            .arg("--non-interactive")
            .args(args)
            .current_dir(&self.dir);
        command
    }

    /// The command `svn <args>` without `--non-interactive`, so svn can ask for a login.
    pub fn interactive(&self, args: &[String]) -> Command {
        self.journal.push(self.command_line(args));
        let mut command = Command::new(&self.program);
        command.args(args).current_dir(&self.dir);
        command
    }

    /// `svn <args>` as the user would type it.
    pub fn command_line(&self, args: &[String]) -> String {
        std::iter::once(self.program.display().to_string())
            .chain(args.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Runs `svn --non-interactive <args>` and returns its standard output.
    /// Every run is written to the journal, and a failure's first line after it.
    pub fn run(&self, args: &[&str]) -> Result<String> {
        self.run_in(args, false)
    }

    /// [`Svn::run`], with svn's messages in English when `english`, for output that is
    /// read word by word.
    fn run_in(&self, args: &[&str], english: bool) -> Result<String> {
        let words: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        self.journal.push(self.command_line(&words));
        let result = self.run_quietly(args, words, english);
        if let Err(e) = &result {
            self.journal
                .push(format!("  ! {}", first_line(&e.to_string())));
        }
        result
    }

    fn run_quietly(&self, args: &[&str], words: Vec<String>, english: bool) -> Result<String> {
        let mut command = self.command(args);
        if english {
            command.env("LC_ALL", "C");
        }
        let output = command.output().map_err(|error| SvnError::Spawn {
            program: self.program.display().to_string(),
            error,
        })?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(SvnError::Failed {
                args: words,
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            })
        }
    }

    /// Points the working copy at `url`, another branch or tag of the same project. Local
    /// changes go along.
    pub fn switch(&self, url: &str) -> Result<String> {
        self.run(&["switch", "--", url, "."])
    }

    /// What `svn info` says about a tree conflict of `path`: its description and the two
    /// sides, or all of `svn info` when it names none.
    pub fn tree_conflict(&self, path: &str) -> Result<String> {
        let text = self.run(&["info", "--", path])?;
        Ok(match text.find("Tree conflict:") {
            Some(at) => text.get(at..).unwrap_or_default().to_string(),
            None => text,
        })
    }

    /// What `svn info` says about `path`, as text.
    pub fn info_text(&self, path: &str) -> Result<String> {
        self.run(&["info", "--", path])
    }

    /// The revisions of the working copy's items; more than one is a mixed-revision
    /// working copy.
    pub fn revisions(&self) -> Result<Vec<u64>> {
        let text = self.run(&["info", "-R", "--show-item", "revision"])?;
        Ok(text
            .lines()
            .filter_map(|l| l.split_whitespace().next()?.parse().ok())
            .collect())
    }

    /// The revisions of `source` not merged into the working copy yet.
    pub fn eligible(&self, source: &str) -> Result<Vec<u64>> {
        let text = self.run(&["mergeinfo", "--show-revs", "eligible", "--", source, "."])?;
        Ok(text
            .lines()
            .filter_map(|l| l.trim().strip_prefix('r')?.parse().ok())
            .collect())
    }

    /// Merges every change of `source` not merged yet: svn's automatic merge.
    pub fn merge(&self, source: &str) -> Result<String> {
        self.run(&["merge", "--", source, "."])
    }

    /// Merges the changes of `revisions` of `source` into the working copy.
    pub fn merge_revisions(&self, source: &str, revisions: &[u64]) -> Result<String> {
        let list: Vec<String> = revisions.iter().map(u64::to_string).collect();
        let list = list.join(",");
        self.run(&["merge", "-c", &list, "--", source, "."])
    }

    /// Copies `from`, at HEAD or at `revision`, to `to` in the repository, as one commit
    /// with `message`: a new branch or tag. The revision follows `from`'s history back, so
    /// a branch can be copied as it was before it existed.
    pub fn copy_url(
        &self,
        from: &str,
        revision: Option<u64>,
        to: &str,
        message: &str,
    ) -> Result<String> {
        let revision = revision.map_or("HEAD".to_string(), |r| r.to_string());
        self.run(&["copy", "-r", &revision, "-m", message, "--", from, to])
    }

    /// Deletes `url` on the server, as one commit with `message`.
    pub fn delete_url(&self, url: &str, message: &str) -> Result<String> {
        self.run(&["delete", "-m", message, "--", url])
    }

    /// Points the working copy at a repository that moved from `from` to `to`.
    pub fn relocate(&self, from: &str, to: &str) -> Result<String> {
        self.run(&["relocate", "--", from, to])
    }

    /// The folders directly under `url`, such as the branches of a project.
    pub fn list_folders(&self, url: &str) -> Result<Vec<String>> {
        Ok(crate::branches::folders(&self.run(&["list", "--", url])?))
    }

    /// Checks `url` out into the new working copy `target`.
    pub fn checkout(&self, url: &str, target: &str, depth: Depth) -> Result<String> {
        self.run(&["checkout", "--depth", depth.name(), "--", url, target])
    }

    /// The depth `path` of the working copy is checked out at.
    pub fn depth(&self, path: &str) -> Result<Depth> {
        let text = self.run(&["info", "--show-item", "depth", "--", path])?;
        Depth::parse(&text).ok_or_else(|| SvnError::Parse(format!("unknown depth {text:?}")))
    }

    /// Makes the working copy hold `path` at `depth`: more is fetched, less is removed.
    pub fn set_depth(&self, path: &str, depth: Depth) -> Result<String> {
        self.run(&["update", "--set-depth", depth.name(), "--", path])
    }

    /// Writes the files of `url` to `target`, without making it a working copy.
    pub fn export(&self, url: &str, target: &str, depth: Depth) -> Result<String> {
        self.run(&["export", "--depth", depth.name(), "--", url, target])
    }

    /// Puts the unversioned folder `path` on the server as `url`, as one commit.
    pub fn import(&self, path: &str, url: &str, message: &str) -> Result<String> {
        self.run(&["import", "-m", message, "--", path, url])
    }

    /// The properties of `target`, a working-copy path or a URL.
    pub fn properties(&self, target: &str) -> Result<Vec<Property>> {
        xml::parse_properties(&self.run(&["proplist", "-v", "--xml", "--", target])?)
    }

    /// Sets property `name` of the working-copy `path` to `value`; it goes in with the
    /// next commit.
    pub fn set_property(&self, name: &str, value: &str, path: &str) -> Result<String> {
        self.run(&["propset", "--", name, value, path])
    }

    /// Removes property `name` from the working-copy `path`; it goes in with the next
    /// commit.
    pub fn delete_property(&self, name: &str, path: &str) -> Result<String> {
        self.run(&["propdel", "--", name, path])
    }

    /// The files and folders directly under `url`, folders ending with `/`.
    pub fn list(&self, url: &str) -> Result<String> {
        self.run(&["list", "--", url])
    }

    /// The content of the file `url`, a URL with or without a peg revision.
    pub fn cat(&self, url: &str) -> Result<String> {
        self.run(&["cat", "--", url])
    }

    /// The svn client's version, such as `1.14.5`.
    pub fn version(&self) -> Result<String> {
        Ok(self.run(&["--version", "--quiet"])?.trim().to_string())
    }

    pub fn status(&self) -> Result<Vec<FileStatus>> {
        xml::parse_status(&self.run(&["status", "--xml"])?)
    }

    /// Every path of the working copy, read locally: `svn status -v`.
    pub fn status_all(&self) -> Result<Vec<FileStatus>> {
        xml::parse_status_all(&self.run(&["status", "-v", "--xml"])?)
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
        match self.run(&args) {
            Ok(text) => xml::parse_log(&text),
            // Below the oldest revision the path did not exist yet: the log is complete.
            Err(SvnError::Failed { stderr, .. })
                if below.is_some() && stderr.contains(NO_LOCATION) =>
            {
                Ok(Vec::new())
            }
            Err(e) => Err(e),
        }
    }

    /// Every log entry of `url` newer than `revision`, newest first. `revision` must be
    /// one of `url`'s log: it is asked for too, as `HEAD:<revision+1>` fails at HEAD.
    pub fn log_since(&self, url: &str, revision: u64) -> Result<Vec<LogEntry>> {
        let range = format!("HEAD:{revision}");
        let entries = xml::parse_log(&self.run(&["log", "--xml", "-v", "-r", &range, url])?)?;
        Ok(entries
            .into_iter()
            .filter(|e| e.revision > revision)
            .collect())
    }

    /// Every log entry of `url` whose author, date, message or changed paths contain
    /// `text`, searched by the server over the whole history, newest first.
    pub fn log_search(&self, url: &str, text: &str) -> Result<Vec<LogEntry>> {
        xml::parse_log(&self.run(&["log", "--xml", "-v", "--search", text, url])?)
    }

    /// Puts unversioned paths under version control.
    pub fn add(&self, paths: &[String]) -> Result<String> {
        self.run(&with_paths(&["add", "--"], paths))
    }

    /// Schedules versioned paths for deletion and removes them from disk.
    pub fn delete(&self, paths: &[String]) -> Result<String> {
        self.run(&with_paths(&["delete", "--"], paths))
    }

    /// Renames or moves the versioned path `from` to `to`, keeping its history.
    pub fn rename(&self, from: &str, to: &str) -> Result<String> {
        self.run(&["move", "--", from, to])
    }

    /// Adds `pattern` as a line of `folder`'s `svn:ignore`, unless it is there already.
    pub fn ignore(&self, folder: &str, pattern: &str) -> Result<String> {
        let current = match self.run(&["propget", "svn:ignore", "--", folder]) {
            Ok(text) => text,
            Err(SvnError::Failed { stderr, .. }) if stderr.contains(NO_PROPERTY) => String::new(),
            Err(e) => return Err(e),
        };
        let mut lines: Vec<&str> = current
            .lines()
            .map(str::trim_end)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.contains(&pattern) {
            return Ok(String::new());
        }
        lines.push(pattern);
        let value = lines.join("\n");
        self.run(&["propset", "svn:ignore", &value, "--", folder])
    }

    /// Undoes the local changes of `paths`, including everything below a directory.
    pub fn revert(&self, paths: &[String]) -> Result<String> {
        self.run(&with_paths(&["revert", "--depth", "infinity", "--"], paths))
    }

    /// Brings `path` of the working copy to `revision`, newer or older.
    pub fn update_to(&self, revision: u64, path: &str) -> Result<String> {
        let revision = revision.to_string();
        self.run(&["update", "-r", &revision, "--", path])
    }

    /// Takes back what `revision` changed in `source` (a URL), as local changes to
    /// `target` in the working copy: a reverse merge.
    pub fn reverse_merge(&self, revision: u64, source: &str, target: &str) -> Result<String> {
        let change = format!("-{revision}");
        self.run(&["merge", "-c", &change, "--", source, target])
    }

    /// Replaces the log message of `revision` in the repository of `url`.
    pub fn set_log_message(&self, revision: u64, message: &str, url: &str) -> Result<String> {
        let revision = revision.to_string();
        let args = [
            "propset",
            "--revprop",
            "-r",
            &revision,
            "--",
            "svn:log",
            message,
            url,
        ];
        match self.run(&args) {
            Err(SvnError::Failed { args, stderr }) if stderr.contains(NO_REVPROP_HOOK) => {
                Err(SvnError::Failed {
                    args,
                    stderr: "The repository refuses to change log messages: it needs a \
                             pre-revprop-change hook."
                        .to_string(),
                })
            }
            other => other,
        }
    }

    /// Removes stale working-copy locks and finishes interrupted operations.
    pub fn cleanup(&self) -> Result<String> {
        self.run(&["cleanup"])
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

    /// Commits the changes of the changelist `name`; the changelist is cleared.
    pub fn commit_changelist(&self, message: &str, name: &str) -> Result<String> {
        self.run(&["commit", "-m", message, "--changelist", name, "--", "."])
    }

    /// Locks `paths` in the repository with `comment`; a lock someone else holds is
    /// left alone.
    pub fn lock(&self, comment: &str, paths: &[String]) -> Result<String> {
        self.run(&with_paths(&["lock", "-m", comment, "--"], paths))
    }

    /// Gives back this working copy's locks on `paths`.
    pub fn unlock(&self, paths: &[String]) -> Result<String> {
        self.run(&with_paths(&["unlock", "--"], paths))
    }

    /// The lock the repository holds on `path`, whoever owns it.
    pub fn repository_lock(&self, path: &str) -> Result<Option<Lock>> {
        xml::parse_lock(&self.run(&["info", "--xml", "-r", "HEAD", "--", path])?)
    }

    /// Puts `paths` into the changelist `name`, out of any other.
    pub fn changelist(&self, name: &str, paths: &[String]) -> Result<String> {
        self.run(&with_paths(&["changelist", "--", name], paths))
    }

    /// The changes of `target` from revision `from` to revision `to`.
    pub fn diff_revisions(&self, from: u64, to: u64, target: &str) -> Result<String> {
        let range = format!("{from}:{to}");
        self.run(&["diff", "-r", &range, "--", target])
    }

    /// Each line of `target` with the revision and author that last changed it.
    pub fn blame(&self, target: &str) -> Result<String> {
        self.run(&["blame", "--", target])
    }

    /// What revision `revision` changed in `target`, a URL with a peg revision.
    pub fn diff_change(&self, revision: u64, target: &str) -> Result<String> {
        let change = revision.to_string();
        self.run(&["diff", "-c", &change, "--", target])
    }

    /// The local changes of `paths`, or of the whole working copy when it is empty, as a
    /// patch in git's format, which keeps binary files. Its paths start at the
    /// repository root: [`Svn::patch`] strips the working copy's own folders again.
    pub fn diff_git(&self, paths: &[String]) -> Result<String> {
        if paths.is_empty() {
            return self.run(&["diff", "--git", "--", "."]);
        }
        self.run(&with_paths(&["diff", "--git", "--"], paths))
    }

    /// Applies the patch `file` to the working copy, leaving out the first `strip`
    /// folders of its paths; with `dry_run` only says what it would change. svn's
    /// messages come in English, so the output can be read.
    pub fn patch(&self, file: &str, strip: usize, dry_run: bool) -> Result<String> {
        let strip = strip.to_string();
        let mut args = vec!["patch", "--strip", strip.as_str()];
        if dry_run {
            args.push("--dry-run");
        }
        args.extend(["--", file, "."]);
        self.run_in(&args, true)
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
        let spawn = |kind| SvnError::Spawn {
            program: "/opt/svn/bin/svn".into(),
            error: std::io::Error::from(kind),
        };
        assert_eq!(
            spawn(std::io::ErrorKind::NotFound).to_string(),
            "/opt/svn/bin/svn not found; install Subversion's command-line client, \
             or pass its path with --svn"
        );
        assert!(
            spawn(std::io::ErrorKind::PermissionDenied)
                .to_string()
                .starts_with("cannot run /opt/svn/bin/svn: ")
        );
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

    #[test]
    fn the_interactive_rerun_lets_svn_ask() {
        let svn = Svn::new("wc").with_program("/opt/svn/bin/svn");
        let args = vec!["commit".to_string(), "-m".to_string(), "msg".to_string()];
        let command = svn.interactive(&args);
        assert_eq!(command.get_program(), "/opt/svn/bin/svn");
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["commit", "-m", "msg"]
        );
        assert_eq!(command.get_current_dir(), Some(Path::new("wc")));
        assert_eq!(svn.command_line(&args), "/opt/svn/bin/svn commit -m msg");
    }

    #[test]
    fn every_run_and_the_first_line_of_its_error_go_to_the_journal() {
        let svn = Svn::new(".").with_program("/nonexistent/svn");
        let clone = svn.at("elsewhere");
        assert!(svn.journal().is_empty());
        assert!(clone.info().is_err());
        assert_eq!(
            svn.journal().lines(),
            [
                "/nonexistent/svn info --xml",
                "  ! /nonexistent/svn not found; install Subversion's command-line client, or pass its path with --svn",
            ]
        );
        let _ = svn.interactive(&["update".to_string()]);
        assert_eq!(svn.journal().len(), 3);
        assert_eq!(clone.dir(), Path::new("elsewhere"));
    }

    #[test]
    fn the_first_line_skips_blank_lines() {
        assert_eq!(first_line("\n  svn: E1: a\nsvn: E2: b"), "svn: E1: a");
        assert_eq!(first_line(""), "");
    }

    #[test]
    fn runs_the_chosen_binary() {
        let svn = Svn::new("wc").with_program("/opt/svn/bin/svn");
        assert_eq!(svn.command(&["info"]).get_program(), "/opt/svn/bin/svn");
        let err = Svn::new(".")
            .with_program("/nonexistent/svn")
            .info()
            .unwrap_err();
        assert!(err.to_string().starts_with("/nonexistent/svn not found"));
    }
}
