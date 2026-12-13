//! The state of the terminal UI and what each key does to it.

use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};

use crate::branches::BranchTab;
use crate::cache::LogStore;
use crate::recent::{self, Recent};
use crate::svn::{ChangedPath, Depth, FileStatus, Info, Item, LogEntry, Property, Svn, SvnError};
use crate::ui::Areas;

/// How many log entries one `svn log` call reads.
pub const LOG_PAGE: u32 = 100;

type LogPage = Result<Vec<LogEntry>, SvnError>;

/// Which part of the log a background read asks the server for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LogRead {
    /// The next page below the oldest revision shown.
    Older,
    /// Every revision newer than the newest stored one, `since`.
    Newer { since: u64 },
    /// Every revision the server finds for the text of `log_search`.
    Search,
}

/// The log as it was before a server search replaced it.
struct SavedLog {
    log: Vec<LogEntry>,
    selected: usize,
    done: bool,
}

/// The changed paths of one revision, which the Log shows instead of the revisions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionPaths {
    pub revision: u64,
    pub paths: Vec<ChangedPath>,
    pub selected: usize,
}

/// One file's history, which the Log shows instead of the working copy's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogTarget {
    /// What `svn log` is asked for: a working-copy path, or a URL with a peg revision.
    pub arg: String,
    /// The file in the working copy, when it is in it.
    pub wc_path: Option<String>,
    /// The name in the panel title.
    pub label: String,
    /// The branch or tag to merge from, matched to the working copy's folder; `None`
    /// for a file's history.
    pub merge_source: Option<String>,
}

/// The panels of the left column, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Info,
    Files,
    /// The project's branches and tags, in two tabs.
    Branches,
    Log,
    /// lazysvn's own stash of local changes.
    Stash,
    /// The command log under the main pane; Tab passes it by.
    Commands,
}

impl Panel {
    pub fn title(self) -> &'static str {
        match self {
            Panel::Info => "Working copy",
            Panel::Files => "Files",
            Panel::Branches => "Branches",
            Panel::Log => "Log",
            Panel::Stash => "Stash",
            Panel::Commands => "Command log",
        }
    }

    fn next(self) -> Panel {
        match self {
            Panel::Info => Panel::Files,
            Panel::Files => Panel::Branches,
            Panel::Branches => Panel::Log,
            Panel::Log => Panel::Stash,
            Panel::Stash | Panel::Commands => Panel::Info,
        }
    }

    fn previous(self) -> Panel {
        match self {
            Panel::Info => Panel::Stash,
            Panel::Files => Panel::Info,
            Panel::Branches => Panel::Files,
            Panel::Log => Panel::Branches,
            Panel::Stash => Panel::Log,
            Panel::Commands => Panel::Stash,
        }
    }
}

/// A change that waits for a confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pending {
    /// `svn update -r revision path`.
    UpdateTo { revision: u64, path: String },
    /// `svn merge source`: every change of a branch not merged yet.
    MergeBranch { source: String },
    /// `svn update`, offered before a merge into a mixed-revision working copy.
    Update,
    /// `svn switch url`: the working copy moves to another branch or tag.
    Switch { url: String },
    /// `svn update --set-depth`: a folder holds less than before.
    SetDepth { path: String, depth: Depth },
    /// `svn patch file`: applies a patch file to the working copy.
    Patch { file: String },
    /// Deletes a stash's patch file.
    DropStash { file: std::path::PathBuf },
    /// `svn merge -c -revision source target`: takes a revision's changes back.
    Undo {
        revision: u64,
        source: String,
        target: String,
    },
}

/// One row of the Files panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRow {
    /// The file at this index of `App::files`.
    File(usize),
    /// The header of a changelist, above its files.
    Changelist(String),
}

/// The line of the new branch or tag popup that takes the keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyField {
    Name,
    Message,
    Source,
}

/// The line of the checkout popup that takes the keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckoutField {
    Url,
    Target,
    /// Checkout or export.
    Kind,
    Depth,
}

/// A window over the panels that takes the keys while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Popup {
    /// The commit message being typed.
    Commit {
        message: String,
        /// Commit only this changelist.
        changelist: Option<String>,
    },
    /// The changelist the marked files, or the selected one, are put into: one of the
    /// existing ones, or a typed new name.
    Changelist {
        names: Vec<String>,
        selected: usize,
        name: String,
    },
    /// The new log message of a revision being typed.
    Reword { revision: u64, message: String },
    /// A new branch or tag: its name, the log message and where it is copied from.
    NewCopy {
        tab: BranchTab,
        name: String,
        message: String,
        field: CopyField,
        /// The revision selected in the Log, which can be copied instead of HEAD.
        selected: Option<u64>,
        /// Copy `selected` instead of HEAD.
        from_selected: bool,
    },
    /// The log message for deleting a branch on the server.
    DeleteBranch {
        name: String,
        url: String,
        message: String,
    },
    /// The new repository root URL of a working copy whose server moved.
    Relocate { from: String, to: String },
    /// Asks before a change: `y` runs it, any other key cancels.
    Confirm { question: String, action: Pending },
    /// Asks before `svn revert` throws local changes away.
    ConfirmRevert { paths: Vec<String> },
    /// How to resolve the conflict of one file.
    Resolve { path: String },
    /// The name or pattern added to the `svn:ignore` of `folder`.
    Ignore { folder: String, pattern: String },
    /// The new path of a file being renamed or moved.
    Rename { from: String, to: String },
    /// A URL to check out into a new working copy, or to export to a folder.
    Checkout {
        url: String,
        target: String,
        field: CheckoutField,
        /// Only write the files: `svn export`.
        export: bool,
        depth: Depth,
    },
    /// The new depth of a folder of the working copy.
    Depth {
        path: String,
        /// The depth it has now.
        current: Depth,
        depth: Depth,
    },
    /// A local folder to import into the server folder `into`, as a new folder named
    /// like the local one.
    Import {
        into: String,
        path: String,
        message: String,
        /// The log message takes the keys, not the path.
        on_message: bool,
    },
    /// The properties of a file or folder: of the working copy, which can be changed, or
    /// on the server, read-only.
    Properties {
        /// A working-copy path, or a URL on the server.
        target: String,
        /// `target` is in the working copy: the properties can be changed.
        local: bool,
        props: Vec<Property>,
        selected: usize,
        /// The name of a new property being typed.
        new_name: Option<String>,
    },
    /// The comment of a lock on `paths` being typed.
    Lock { paths: Vec<String>, comment: String },
    /// The name of a new stash of the local changes being typed.
    Stash { name: String },
    /// The patch file to write the local changes to, or to apply.
    Patch {
        /// Write the marked files' changes, or all of them; otherwise apply the file.
        write: bool,
        path: String,
    },
    /// Every action and the key it is bound to.
    Help,
    /// Picks a recent working copy, or takes a typed path, to switch to.
    Switch {
        entries: Vec<std::path::PathBuf>,
        selected: usize,
        path: String,
    },
}

/// A property value being edited in the editor; it is set when the editor exits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyEdit {
    pub path: String,
    pub name: String,
    /// The file the editor has open, holding the value.
    pub file: std::path::PathBuf,
    /// The value before the edit.
    pub before: String,
}

/// The value the editor left in a property's file: the editor's final newline is dropped
/// when the value had none before.
pub fn edited_value(before: &str, after: &str) -> String {
    match after.strip_suffix('\n') {
        Some(stripped) if !before.ends_with('\n') => stripped.to_string(),
        _ => after.to_string(),
    }
}

/// A program that needs the terminal for itself; the UI is left while it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum External {
    /// The user's editor on one file.
    Edit { path: std::path::PathBuf },
    /// `svn <args>` without `--non-interactive`, so svn can ask for a login.
    Interactive { args: Vec<String> },
}

/// The editor command: `$EDITOR`, else `$VISUAL`, else `vi`, split into program and arguments.
pub fn editor_command(editor: Option<String>, visual: Option<String>) -> Vec<String> {
    let words: Vec<String> = [editor, visual]
        .into_iter()
        .flatten()
        .map(|e| e.split_whitespace().map(str::to_string).collect::<Vec<_>>())
        .find(|w| !w.is_empty())
        .unwrap_or_default();
    if words.is_empty() {
        vec!["vi".to_string()]
    } else {
        words
    }
}

/// The name of the folder an import of the local folder `path` makes: the local one's.
pub fn import_name(path: &str) -> String {
    std::path::Path::new(path.trim().trim_end_matches(['/', '\\']))
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The URL an import of the local folder `path` into the server folder `into` makes.
pub fn import_url(into: &str, path: &str) -> String {
    format!("{}/{}", into.trim_end_matches('/'), import_name(path))
}

/// What a key did to a one-line text being typed.
enum Typed {
    Enter,
    Esc,
    Edited,
}

/// Types `key` into `text`: characters are added, Backspace removes the last one.
fn type_into(text: &mut String, key: KeyEvent) -> Typed {
    match key.code {
        KeyCode::Enter => return Typed::Enter,
        KeyCode::Esc => return Typed::Esc,
        KeyCode::Backspace => {
            text.pop();
        }
        KeyCode::Char(c) => text.push(c),
        _ => {}
    }
    Typed::Edited
}

/// Whether a revision's message, author or number (`r123`) contains `needle`,
/// which is lower case.
fn entry_matches(entry: &LogEntry, needle: &str) -> bool {
    entry.message.to_lowercase().contains(needle)
        || entry.author.to_lowercase().contains(needle)
        || format!("r{}", entry.revision).contains(needle)
}

/// The first row a list of `rows` visible rows shows when row `selected` is selected:
/// the list scrolls only as far as needed to keep the selection at its bottom.
pub fn list_offset(selected: usize, rows: u16) -> usize {
    selected.saturating_add(1).saturating_sub(usize::from(rows))
}

/// The rows inside a bordered area.
pub fn inner_rows(area: Rect) -> u16 {
    area.height.saturating_sub(2)
}

/// How many lines one wheel step scrolls the main pane.
const WHEEL_LINES: usize = 3;

fn control(key: KeyEvent) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL)
}

/// Half the rows inside a bordered area of `height`, at least one.
fn half_page(height: u16) -> usize {
    (usize::from(height.saturating_sub(2)) / 2).max(1)
}

/// The branches and tags of the project, or why they could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchLists {
    pub branches: std::result::Result<Vec<String>, String>,
    pub tags: std::result::Result<Vec<String>, String>,
}

impl Default for BranchLists {
    fn default() -> Self {
        BranchLists {
            branches: Ok(Vec::new()),
            tags: Ok(Vec::new()),
        }
    }
}

impl BranchLists {
    /// The list of `tab`, or the error reading it.
    pub fn of(&self, tab: BranchTab) -> &std::result::Result<Vec<String>, String> {
        match tab {
            BranchTab::Branches => &self.branches,
            BranchTab::Tags => &self.tags,
        }
    }
}

pub struct App {
    pub svn: Svn,
    pub focus: Panel,
    pub info: Option<Info>,
    pub files: Vec<FileStatus>,
    pub file_selected: usize,
    /// The Files panel lists every file of the working copy, not only the changes.
    pub all_files: bool,
    /// Paths marked with Space; a commit takes these, or every change when empty.
    pub marks: BTreeSet<String>,
    pub popup: Option<Popup>,
    /// A program to run outside the UI, taken by the main loop.
    pub external: Option<External>,
    /// The property whose value the editor has open.
    pub property_edit: Option<PropertyEdit>,
    /// A checkout that svn runs again on the terminal for a login: lazysvn switches to it
    /// once it is a working copy.
    pub checkout_target: Option<std::path::PathBuf>,
    pub log: Vec<LogEntry>,
    pub log_selected: usize,
    /// Text the Files list is filtered by, ignoring case; empty shows every file.
    pub files_filter: String,
    /// Text the Log is filtered by: message, author or revision, ignoring case.
    pub log_filter: String,
    /// The focused list's filter is being typed: every key goes to it.
    pub filtering: bool,
    /// The text the server searched the whole log for; the Log shows its results.
    pub log_search: Option<String>,
    /// The log the search results stand in for, shown again when the search ends.
    saved_log: Option<SavedLog>,
    /// The part of the log being read in the background.
    log_loading: Option<(LogRead, Receiver<LogPage>)>,
    /// The revision whose changed paths the Log shows instead of the revisions.
    pub log_paths: Option<RevisionPaths>,
    /// The revision marked as the base: the main pane shows the diff from it to the
    /// selected revision.
    pub diff_base: Option<u64>,
    /// The file whose history the Log shows; `None` shows the working copy's.
    pub log_target: Option<LogTarget>,
    /// The project root above `trunk`, `branches` and `tags`; `None` without that layout.
    pub branch_root: Option<String>,
    /// The tab the Branches panel shows.
    pub branch_tab: BranchTab,
    pub branch_lists: BranchLists,
    pub branch_selected: usize,
    /// The Branches panel shows its third tab, the repository browser.
    pub browsing: bool,
    pub browse: crate::browse::Browse,
    /// The working copy's stashes, newest first.
    pub stashes: Vec<crate::stash::Shelf>,
    pub stash_selected: usize,
    /// The revisions of the open branch's log not merged into the working copy yet.
    pub eligible: BTreeSet<u64>,
    /// Revisions of the open branch's log marked with Space, to merge together.
    pub log_marks: BTreeSet<u64>,
    /// The branches and tags being read in the background.
    branches_loading: Option<Receiver<BranchLists>>,
    /// The working copy's log while a file's history stands in for it.
    saved_history: Option<SavedLog>,
    /// Where the log is kept between starts; `None` keeps nothing.
    pub cache_dir: Option<std::path::PathBuf>,
    /// Where the recent working copies are kept; `None` keeps nothing.
    pub state_dir: Option<std::path::PathBuf>,
    /// Where `config.toml` is read from; `None` reads no settings.
    pub config_dir: Option<std::path::PathBuf>,
    /// What was wrong in `config.toml`, for the command log.
    pub config_warnings: Vec<String>,
    /// The key of each action: the defaults, or what `config.toml` binds.
    pub keymap: crate::keys::Keymap,
    /// The colour of each role: the defaults, or what `config.toml` sets.
    pub theme: crate::theme::Theme,
    /// The stored log of the working copy's repository and path.
    log_store: Option<LogStore>,
    /// The last page was shorter than a full one: there is no older history.
    pub log_done: bool,
    /// What the main pane shows for the selection: a diff, or a revision's details.
    pub main: Vec<String>,
    /// What the main pane showed for each file, kept until a reload or a change.
    file_views: HashMap<String, Vec<String>>,
    pub main_scroll: u16,
    /// The main pane has the keys: `j`/`k` scroll it, Esc or `h` go back to the panel.
    pub main_focused: bool,
    /// Where the panels were drawn last, for half pages and the mouse.
    pub areas: Areas,
    /// The command log is shown under the main pane; `@` hides and shows it.
    pub show_commands: bool,
    /// The selected line of the command log.
    pub command_selected: usize,
    /// How many journal lines the command log has taken in, to follow new ones.
    journal_seen: usize,
    /// The last error, shown in the status line until the next key.
    pub message: Option<String>,
    pub quit: bool,
}

impl App {
    pub fn new(svn: Svn) -> Self {
        App {
            svn,
            focus: Panel::Files,
            info: None,
            files: Vec::new(),
            file_selected: 0,
            all_files: false,
            marks: BTreeSet::new(),
            popup: None,
            external: None,
            property_edit: None,
            checkout_target: None,
            log: Vec::new(),
            log_selected: 0,
            files_filter: String::new(),
            log_filter: String::new(),
            filtering: false,
            log_search: None,
            saved_log: None,
            log_loading: None,
            log_paths: None,
            diff_base: None,
            log_target: None,
            branch_root: None,
            branch_tab: BranchTab::Branches,
            branch_lists: BranchLists::default(),
            branch_selected: 0,
            branches_loading: None,
            browsing: false,
            browse: crate::browse::Browse::default(),
            stashes: Vec::new(),
            stash_selected: 0,
            eligible: BTreeSet::new(),
            log_marks: BTreeSet::new(),
            saved_history: None,
            cache_dir: None,
            state_dir: None,
            config_dir: None,
            config_warnings: Vec::new(),
            keymap: crate::keys::Keymap::default(),
            theme: crate::theme::Theme::default(),
            log_store: None,
            log_done: false,
            main: Vec::new(),
            file_views: HashMap::new(),
            main_scroll: 0,
            main_focused: false,
            areas: Areas::default(),
            show_commands: true,
            command_selected: 0,
            journal_seen: 0,
            message: None,
            quit: false,
        }
    }

    /// Writes the startup lines into the command log: versions, folders, where the keys are.
    /// Reads `config.toml` from the config folder and takes its settings.
    pub fn load_config(&mut self) {
        let Some(dir) = &self.config_dir else {
            return;
        };
        let (config, mut warnings) = crate::config::load(dir);
        let (keymap, key_warnings) = crate::keys::Keymap::from_table(&config.keys);
        self.keymap = keymap;
        warnings.extend(key_warnings);
        let (theme, theme_warnings) = crate::theme::Theme::from_table(&config.theme);
        self.theme = theme;
        warnings.extend(theme_warnings);
        self.config_warnings = warnings;
    }

    pub fn welcome(&mut self) {
        let journal = self.svn.journal().clone();
        let version = self.svn.version();
        journal.push(format!("lazysvn {}", env!("CARGO_PKG_VERSION")));
        journal.push("Inspired by Jesse Duffield's lazygit");
        match version {
            Ok(version) => journal.push(format!("svn client {version}")),
            Err(_) => journal.push("svn client: version unknown"),
        }
        journal.push(match &self.cache_dir {
            Some(dir) => format!("Cache folder: {}", dir.display()),
            None => "Cache folder: none, the log is not stored".to_string(),
        });
        journal.push(match &self.state_dir {
            Some(dir) => format!("State folder: {}", dir.display()),
            None => "State folder: none, recent working copies are not kept".to_string(),
        });
        journal.push(match &self.config_dir {
            Some(dir) => format!("Settings: {}", dir.join("config.toml").display()),
            None => "Settings: none, no config folder".to_string(),
        });
        for warning in &self.config_warnings {
            journal.push(format!("  ! {warning}"));
        }
        journal.push("The status line shows the keys of the focused panel; @ hides this log.");
        self.follow_journal();
    }

    /// Takes in new journal lines: the selection follows them when it was on the last
    /// line or the command log is not focused. Returns whether there were new lines.
    pub fn follow_journal(&mut self) -> bool {
        let len = self.svn.journal().len();
        if len == self.journal_seen {
            return false;
        }
        let at_end = self.command_selected.saturating_add(1) >= self.journal_seen;
        if at_end || self.focus != Panel::Commands {
            self.command_selected = len.saturating_sub(1);
        }
        self.journal_seen = len;
        true
    }

    /// The lines of the command log.
    pub fn command_lines(&self) -> Vec<String> {
        self.svn.journal().lines()
    }

    /// Puts the working copy first in the list of recent ones.
    pub fn remember_working_copy(&mut self) {
        let Some(recent) = self.state_dir.as_deref().map(Recent::new) else {
            return;
        };
        let dir = self.svn.dir();
        let path = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        if let Err(e) = recent.write(&recent::remember(recent.read(), path)) {
            self.message = Some(format!(
                "cannot keep the recent working copies in {}: {e}",
                recent.file().display()
            ));
        }
    }

    /// Opens the switch popup with the recent working copies that still exist; the
    /// others are dropped from the list.
    fn open_switch(&mut self) {
        let mut entries = Vec::new();
        if let Some(recent) = self.state_dir.as_deref().map(Recent::new) {
            let all = recent.read();
            entries = all
                .iter()
                .filter(|p| recent::is_working_copy(p))
                .cloned()
                .collect();
            if entries.len() < all.len()
                && let Err(e) = recent.write(&entries)
            {
                self.message = Some(format!(
                    "cannot keep the recent working copies in {}: {e}",
                    recent.file().display()
                ));
            }
        }
        self.popup = Some(Popup::Switch {
            entries,
            selected: 0,
            path: String::new(),
        });
    }

    /// Starts outside a working copy, which `svn info` refused with `error`: the switch
    /// popup offers the recent working copies, a path and a checkout.
    pub fn start_outside(&mut self, error: &str) {
        self.svn
            .journal()
            .push(format!("  ! {}", error.lines().next().unwrap_or_default()));
        self.follow_journal();
        self.open_switch();
        self.message = Some(format!(
            "{} is no working copy: pick one, type a path, or Tab to check one out.",
            self.svn.dir().display()
        ));
    }

    /// Switches lazysvn to the working copy at `path`, which stays as it is when `path`
    /// is not one.
    pub fn switch_to(&mut self, path: std::path::PathBuf) {
        if !path.is_dir() {
            self.message = Some(format!("{} is not a folder.", path.display()));
            return;
        }
        let svn = self.svn.at(&path);
        if let Err(e) = svn.info() {
            self.message = Some(e.to_string());
            return;
        }
        svn.journal()
            .push(format!("── switched to {} ──", path.display()));
        self.svn = svn;
        // The browser's folder may not exist in the other working copy's repository.
        self.browse = crate::browse::Browse::default();
        self.marks.clear();
        self.files_filter.clear();
        self.log_filter.clear();
        self.filtering = false;
        self.file_selected = 0;
        self.main_focused = false;
        self.focus = Panel::Files;
        self.remember_working_copy();
        self.reload();
    }

    fn handle_switch_key(
        &mut self,
        entries: Vec<std::path::PathBuf>,
        mut selected: usize,
        mut path: String,
        key: KeyEvent,
    ) {
        match key.code {
            KeyCode::Esc => return,
            KeyCode::Enter => {
                let target = if path.trim().is_empty() {
                    entries.get(selected).cloned()
                } else {
                    Some(std::path::PathBuf::from(path.trim()))
                };
                match target {
                    Some(target) => return self.switch_to(target),
                    None => self.message = Some("Type the path of a working copy.".into()),
                }
            }
            KeyCode::Down => {
                selected = selected
                    .saturating_add(1)
                    .min(entries.len().saturating_sub(1))
            }
            KeyCode::Up => selected = selected.saturating_sub(1),
            KeyCode::Tab => return self.open_checkout(String::new(), String::new()),
            KeyCode::Backspace => {
                path.pop();
            }
            KeyCode::Char(c) => path.push(c),
            _ => {}
        }
        self.popup = Some(Popup::Switch {
            entries,
            selected,
            path,
        });
    }

    /// The folder a new working copy goes into by default: the one the working copy is in.
    fn checkout_base(&self) -> std::path::PathBuf {
        let dir = self.svn.dir();
        let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        // Started outside a working copy: the folder lazysvn was started in.
        if self.info.is_none() {
            return dir;
        }
        dir.parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or(dir)
    }

    /// Opens the checkout popup for `url`, into a folder `name` next to the working copy.
    fn open_checkout(&mut self, url: String, name: String) {
        let base = self.checkout_base();
        let target = if name.is_empty() {
            format!("{}{}", base.display(), std::path::MAIN_SEPARATOR)
        } else {
            base.join(name).display().to_string()
        };
        let field = if url.is_empty() {
            CheckoutField::Url
        } else {
            CheckoutField::Target
        };
        self.popup = Some(Popup::Checkout {
            url,
            target,
            field,
            export: false,
            depth: Depth::Infinity,
        });
    }

    /// `o` in the browser: checks out or exports the selected folder, at the browser's
    /// revision.
    fn ask_checkout(&mut self) {
        match self.selected_browse_entry() {
            Some((url, entry)) if entry.folder => {
                let url = crate::browse::pinned(&url, self.browse.revision);
                self.open_checkout(url, entry.name)
            }
            Some(_) => self.message = Some("Select a folder to check out or export.".into()),
            None => {}
        }
    }

    /// Checks `url` out into `target` and switches lazysvn to it, or only exports it.
    /// A relative `target` is taken from the folder the working copy is in.
    fn checkout(&mut self, url: &str, target: &str, export: bool, depth: Depth) {
        let path = self.checkout_base().join(target);
        let target = path.display().to_string();
        let result = if export {
            self.svn.export(url, &target, depth)
        } else {
            self.svn.checkout(url, &target, depth)
        };
        match result {
            Ok(_) if export => self.message = Some(format!("Exported to {target}.")),
            Ok(_) => self.switch_to(path),
            Err(e) => {
                self.after_change::<String>(Err(e));
                if !export && self.external.is_some() {
                    self.checkout_target = Some(path);
                }
            }
        }
    }

    fn handle_checkout_key(
        &mut self,
        mut url: String,
        mut target: String,
        mut field: CheckoutField,
        mut export: bool,
        mut depth: Depth,
        key: KeyEvent,
    ) {
        match (key.code, field) {
            (KeyCode::Esc, _) => return,
            (KeyCode::Tab, CheckoutField::Url) => field = CheckoutField::Target,
            (KeyCode::Tab, CheckoutField::Target) => field = CheckoutField::Kind,
            (KeyCode::Tab, CheckoutField::Kind) => field = CheckoutField::Depth,
            (KeyCode::Tab, CheckoutField::Depth) => field = CheckoutField::Url,
            (KeyCode::Enter, _) if url.trim().is_empty() => {
                self.message = Some("Type the URL to check out first.".into());
            }
            (KeyCode::Enter, _) if target.trim().is_empty() => {
                self.message = Some("Type the target folder first.".into());
            }
            (KeyCode::Enter, _) => {
                return self.checkout(url.trim(), target.trim(), export, depth);
            }
            (KeyCode::Char('h') | KeyCode::Left, CheckoutField::Depth) => depth = depth.previous(),
            (KeyCode::Char(' ' | 'l') | KeyCode::Right, CheckoutField::Depth) => {
                depth = depth.next()
            }
            (_, CheckoutField::Depth) => {}
            (_, CheckoutField::Kind) => {
                if matches!(
                    key.code,
                    KeyCode::Char(' ' | 'h' | 'l') | KeyCode::Left | KeyCode::Right
                ) {
                    export = !export;
                }
            }
            (_, CheckoutField::Url) => {
                type_into(&mut url, key);
            }
            (_, CheckoutField::Target) => {
                type_into(&mut target, key);
            }
        }
        self.popup = Some(Popup::Checkout {
            url,
            target,
            field,
            export,
            depth,
        });
    }

    /// `I` in the browser: asks for a local folder and a log message to import into the
    /// selected folder, or into the folder shown when no folder is selected.
    fn ask_import(&mut self) {
        let Some(root) = self.info.as_ref().map(|i| i.root.clone()) else {
            return;
        };
        let into = match self.selected_browse_entry() {
            Some((url, entry)) if entry.folder => url,
            _ => crate::browse::url(&root, &self.browse.path),
        };
        self.popup = Some(Popup::Import {
            into,
            path: format!(
                "{}{}",
                self.checkout_base().display(),
                std::path::MAIN_SEPARATOR
            ),
            message: String::new(),
            on_message: false,
        });
    }

    /// Imports the local folder `path` into `into`, as a folder named like `path`.
    fn import(&mut self, into: &str, path: &str, message: &str) {
        let local = self.checkout_base().join(path);
        if !local.is_dir() {
            self.message = Some(format!("{} is not a folder.", local.display()));
            return;
        }
        let url = import_url(into, path);
        let result = self.svn.import(&local.display().to_string(), &url, message);
        self.after_change(result);
    }

    fn handle_import_key(
        &mut self,
        into: String,
        mut path: String,
        mut message: String,
        mut on_message: bool,
        key: KeyEvent,
    ) {
        match key.code {
            KeyCode::Esc => return,
            KeyCode::Tab => on_message = !on_message,
            KeyCode::Enter if import_name(&path).is_empty() => {
                self.message = Some("Type the local folder first.".into());
            }
            KeyCode::Enter if message.trim().is_empty() => {
                self.message = Some("Type a log message first.".into());
            }
            KeyCode::Enter => return self.import(&into, path.trim(), &message),
            _ if on_message => {
                type_into(&mut message, key);
            }
            _ => {
                type_into(&mut path, key);
            }
        }
        self.popup = Some(Popup::Import {
            into,
            path,
            message,
            on_message,
        });
    }

    /// `p`: the properties of the selected file or folder; in the browser, of the selected
    /// entry on the server, read-only.
    fn ask_properties(&mut self) {
        match self.focus {
            Panel::Files => {
                if let Some(path) = self.selected_file().map(|f| f.path.clone()) {
                    self.open_properties(path, true, 0);
                }
            }
            Panel::Branches if self.browsing => {
                if let Some((url, _)) = self.selected_browse_entry() {
                    let target = crate::browse::pinned(&url, self.browse.revision);
                    self.open_properties(target, false, 0);
                }
            }
            _ => {}
        }
    }

    /// Reads the properties of `target` and shows them, `selected` selected.
    fn open_properties(&mut self, target: String, local: bool, selected: usize) {
        match self.svn.properties(&target) {
            Ok(props) => {
                let selected = selected.min(props.len().saturating_sub(1));
                self.popup = Some(Popup::Properties {
                    target,
                    local,
                    props,
                    selected,
                    new_name: None,
                });
            }
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    /// Opens the value of property `name` of `path` in the editor.
    fn edit_property(&mut self, path: String, name: String, before: String) {
        let safe: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let file = std::env::temp_dir().join(format!("lazysvn-{}-{safe}.txt", std::process::id()));
        if let Err(e) = std::fs::write(&file, &before) {
            self.message = Some(format!("cannot write {}: {e}", file.display()));
            return;
        }
        self.external = Some(External::Edit { path: file.clone() });
        self.property_edit = Some(PropertyEdit {
            path,
            name,
            file,
            before,
        });
    }

    /// After a program outside the UI: sets the property value the editor changed, reads
    /// the working copy again, and shows the properties again.
    pub fn after_external(&mut self) {
        if let Some(path) = self.checkout_target.take()
            && path.join(".svn").is_dir()
        {
            return self.switch_to(path);
        }
        let Some(edit) = self.property_edit.take() else {
            return self.reload();
        };
        let after = std::fs::read_to_string(&edit.file);
        // The file was only a place for the editor; it is not needed any more.
        let _ = std::fs::remove_file(&edit.file);
        let result = match after {
            Ok(after) => {
                let value = edited_value(&edit.before, &after);
                if value == edit.before {
                    Ok(String::new())
                } else {
                    self.svn
                        .set_property(&edit.name, &value, &edit.path)
                        .map_err(|e| e.to_string())
                }
            }
            Err(e) => Err(format!("cannot read {}: {e}", edit.file.display())),
        };
        self.reload();
        let error = result.err();
        self.open_properties(edit.path, true, 0);
        if let Some(Popup::Properties {
            props, selected, ..
        }) = &mut self.popup
        {
            *selected = props
                .iter()
                .position(|p| p.name == edit.name)
                .unwrap_or_default();
        }
        if error.is_some() {
            self.message = error;
        }
    }

    fn handle_properties_key(
        &mut self,
        target: String,
        local: bool,
        props: Vec<Property>,
        mut selected: usize,
        new_name: Option<String>,
        key: KeyEvent,
    ) {
        if let Some(mut name) = new_name {
            let reopen = |name| Popup::Properties {
                target: target.clone(),
                local,
                props: props.clone(),
                selected,
                new_name: name,
            };
            match type_into(&mut name, key) {
                Typed::Esc => self.popup = Some(reopen(None)),
                Typed::Enter if name.trim().is_empty() || name.contains(char::is_whitespace) => {
                    self.message = Some("Type a property name without spaces.".into());
                    self.popup = Some(reopen(Some(name)));
                }
                Typed::Enter => {
                    let before = props
                        .iter()
                        .find(|p| p.name == name.trim())
                        .map(|p| p.value.clone())
                        .unwrap_or_default();
                    self.edit_property(target, name.trim().to_string(), before);
                }
                Typed::Edited => self.popup = Some(reopen(Some(name))),
            }
            return;
        }
        let changes = matches!(key.code, KeyCode::Char('a' | 'e' | 'd') | KeyCode::Enter);
        if changes && !local {
            self.message = Some("Properties on the server are read-only here.".into());
        } else {
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') => return,
                KeyCode::Char('j') | KeyCode::Down => {
                    selected = selected
                        .saturating_add(1)
                        .min(props.len().saturating_sub(1))
                }
                KeyCode::Char('k') | KeyCode::Up => selected = selected.saturating_sub(1),
                KeyCode::Char('a') => {
                    self.popup = Some(Popup::Properties {
                        target,
                        local,
                        props,
                        selected,
                        new_name: Some(String::new()),
                    });
                    return;
                }
                KeyCode::Char('e') | KeyCode::Enter => {
                    if let Some(p) = props.get(selected) {
                        return self.edit_property(target, p.name.clone(), p.value.clone());
                    }
                }
                KeyCode::Char('d') => {
                    if let Some(p) = props.get(selected) {
                        let result = self.svn.delete_property(&p.name, &target);
                        self.reload();
                        self.open_properties(target, local, selected);
                        if let Err(e) = result {
                            self.message = Some(e.to_string());
                        }
                        return;
                    }
                }
                _ => {}
            }
        }
        self.popup = Some(Popup::Properties {
            target,
            local,
            props,
            selected,
            new_name: None,
        });
    }

    /// Hides or shows the command log; a hidden log gives the focus back to the files.
    fn toggle_commands(&mut self) {
        self.show_commands = !self.show_commands;
        if !self.show_commands && self.focus == Panel::Commands {
            self.focus(Panel::Files);
        }
    }

    /// Reads the working copy again.
    pub fn reload(&mut self) {
        self.file_views.clear();
        match self.svn.info() {
            Ok(info) => self.info = Some(info),
            Err(e) => self.message = Some(e.to_string()),
        }
        self.read_files();
        self.log.clear();
        self.log_selected = 0;
        self.log_done = false;
        self.log_loading = None;
        self.log_search = None;
        self.saved_log = None;
        self.log_paths = None;
        self.diff_base = None;
        self.log_target = None;
        self.eligible.clear();
        self.log_marks.clear();
        self.saved_history = None;
        self.log_store = self.open_log_store();
        self.load_stored_log();
        self.read_branches();
        self.read_stashes();
        self.browse.read = false;
        if self.browsing {
            self.read_browse();
        }
        self.show_selected();
    }

    /// Reads the project's branches and tags in the background.
    fn read_branches(&mut self) {
        self.branch_root = self
            .info
            .as_ref()
            .and_then(|i| crate::branches::project_root(&i.url));
        self.branch_lists = BranchLists::default();
        self.branches_loading = None;
        let Some(root) = self.branch_root.clone() else {
            return;
        };
        let svn = self.svn.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let read = |tab: BranchTab| {
                svn.list_folders(&format!("{root}/{}", tab.folder()))
                    .map_err(|e| e.to_string())
            };
            let lists = BranchLists {
                // Trunk is listed first, so the working copy can be switched back to it.
                branches: read(BranchTab::Branches).map(|mut names| {
                    names.insert(0, crate::branches::TRUNK.to_string());
                    names
                }),
                tags: read(BranchTab::Tags),
            };
            // The receiver is gone when a reload started over.
            let _ = sender.send(lists);
        });
        self.branches_loading = Some(receiver);
    }

    pub fn branches_loading(&self) -> bool {
        self.branches_loading.is_some()
    }

    /// Takes the branches and tags once they are read. Returns whether they were.
    fn take_branches(&mut self) -> bool {
        let Some(receiver) = &self.branches_loading else {
            return false;
        };
        let lists = match receiver.try_recv() {
            Ok(lists) => lists,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => BranchLists {
                branches: Err("the branch reader stopped".into()),
                tags: Err("the branch reader stopped".into()),
            },
        };
        self.branches_loading = None;
        self.branch_lists = lists;
        self.branch_selected = self
            .branch_selected
            .min(self.branch_names().len().saturating_sub(1));
        if self.focus == Panel::Branches {
            self.show_selected();
        }
        true
    }

    /// The names the Branches panel lists in its current tab.
    pub fn branch_names(&self) -> &[String] {
        match self.branch_lists.of(self.branch_tab) {
            Ok(names) => names,
            Err(_) => &[],
        }
    }

    /// The selected branch's or tag's counterpart of the working copy's folder: the
    /// branch itself, or the same folder inside it for a checkout below the top.
    fn selected_branch_target(&self) -> Option<String> {
        let url = self.selected_branch_url()?;
        let inner = self
            .info
            .as_ref()
            .and_then(|i| crate::branches::line_and_inner(&i.url))
            .map(|(_, inner)| inner)
            .unwrap_or_default();
        Some(if inner.is_empty() {
            url
        } else {
            format!("{url}/{inner}")
        })
    }

    /// The URL of the selected branch or tag.
    fn selected_branch_url(&self) -> Option<String> {
        let root = self.branch_root.as_ref()?;
        let name = self.branch_names().get(self.branch_selected)?;
        Some(if self.on_trunk_row() {
            format!("{root}/{}", crate::branches::TRUNK)
        } else {
            crate::branches::url_of(root, self.branch_tab, name)
        })
    }

    /// Whether the selection is on the trunk row, the first of the Branches tab.
    fn on_trunk_row(&self) -> bool {
        !self.browsing
            && self.branch_tab == BranchTab::Branches
            && self.branch_selected == 0
            && self
                .branch_names()
                .first()
                .is_some_and(|n| n == crate::branches::TRUNK)
    }

    /// The selected branch or tag as the messages name it: `branches/fix`, `trunk`.
    fn selected_branch_label(&self) -> String {
        let name = self
            .branch_names()
            .get(self.branch_selected)
            .cloned()
            .unwrap_or_default();
        if self.on_trunk_row() {
            name
        } else {
            format!("{}/{name}", self.branch_tab.folder())
        }
    }

    /// How many files have local changes; unversioned files and externals do not count.
    fn local_changes(&self) -> usize {
        self.files
            .iter()
            .filter(|f| !matches!(f.item, Item::Normal | Item::Unversioned | Item::External))
            .count()
    }

    /// Asks before switching the working copy to the selected branch or tag.
    fn ask_switch_branch(&mut self) {
        let Some(url) = self.selected_branch_target() else {
            return;
        };
        let label = self.selected_branch_label();
        let along = match self.local_changes() {
            0 => "No local changes.".to_string(),
            1 => "1 local change goes along.".to_string(),
            n => format!("{n} local changes go along."),
        };
        self.popup = Some(Popup::Confirm {
            question: format!("Switch the working copy to {label}? {along}"),
            action: Pending::Switch { url },
        });
    }

    /// Opens the popup for a new branch or tag, of the tab the Branches panel shows.
    fn ask_new_copy(&mut self) {
        if self.focus != Panel::Branches || self.branch_root.is_none() {
            return;
        }
        self.popup = Some(Popup::NewCopy {
            tab: self.branch_tab,
            name: String::new(),
            message: String::new(),
            field: CopyField::Name,
            selected: self.selected_log_entry().map(|e| e.revision),
            from_selected: false,
        });
    }

    /// Copies the working copy's line (trunk or a branch), at HEAD or at `revision`, to
    /// a new branch or tag `name` on the server. The working copy switches to a new
    /// branch, never to a tag.
    fn create_copy(&mut self, tab: BranchTab, name: &str, message: &str, revision: Option<u64>) {
        let Some(root) = &self.branch_root else {
            return;
        };
        let Some((line, inner)) = self
            .info
            .as_ref()
            .and_then(|i| crate::branches::line_and_inner(&i.url))
        else {
            return;
        };
        let to = crate::branches::url_of(root, tab, name);
        let mut result = self.svn.copy_url(&line, revision, &to, message);
        if result.is_ok() && tab == BranchTab::Branches {
            let target = if inner.is_empty() {
                to
            } else {
                format!("{to}/{inner}")
            };
            result = self.svn.switch(&target);
        }
        self.after_change(result);
    }

    /// Asks for the log message of deleting the selected branch. Tags are never deleted,
    /// nor the branch the working copy is on.
    fn ask_delete_branch(&mut self) {
        if self.on_trunk_row() {
            return;
        }
        if self.branch_tab == BranchTab::Tags {
            self.message = Some("Tags cannot be deleted from lazysvn.".to_string());
            return;
        }
        let Some(url) = self.selected_branch_url() else {
            return;
        };
        let name = self
            .branch_names()
            .get(self.branch_selected)
            .cloned()
            .unwrap_or_default();
        let on_it = self
            .info
            .as_ref()
            .is_some_and(|i| i.url == url || i.url.starts_with(&format!("{url}/")));
        if on_it {
            self.message = Some(format!(
                "The working copy is on branches/{name}: switch away from it first."
            ));
            return;
        }
        self.popup = Some(Popup::DeleteBranch {
            name,
            url,
            message: String::new(),
        });
    }

    /// Opens the popup for the new repository root URL, filled in with the current one.
    fn ask_relocate(&mut self) {
        if let Some(root) = self.info.as_ref().map(|i| i.root.clone()) {
            self.popup = Some(Popup::Relocate {
                from: root.clone(),
                to: root,
            });
        }
    }

    /// Shows the next tab of the Branches panel, or the one before: Branches, Tags and
    /// Browse, round.
    fn cycle_branch_tab(&mut self, forward: bool) {
        if self.focus != Panel::Branches {
            return;
        }
        match (self.browsing, self.branch_tab, forward) {
            (true, _, true) => {
                self.browsing = false;
                self.branch_tab = BranchTab::Branches;
            }
            (true, _, false) => {
                self.browsing = false;
                self.branch_tab = BranchTab::Tags;
            }
            (false, BranchTab::Tags, true) | (false, BranchTab::Branches, false) => {
                self.browsing = true;
            }
            (false, tab, _) => self.branch_tab = tab.other(),
        }
        self.branch_selected = 0;
        if self.browsing && !self.browse.read {
            self.read_browse();
        }
        self.show_selected();
    }

    /// Reads the folder the browser shows, at its revision.
    fn read_browse(&mut self) {
        let Some(root) = self.info.as_ref().map(|i| i.root.clone()) else {
            return;
        };
        let url = crate::browse::url(&root, &self.browse.path);
        let target = crate::browse::pinned(&url, self.browse.revision);
        self.browse.entries = self
            .svn
            .list(&target)
            .map(|text| crate::browse::entries(&text))
            .map_err(|e| e.to_string());
        self.browse.read = true;
        self.browse.selected = self
            .browse
            .selected
            .min(self.browse.shown().len().saturating_sub(1));
    }

    /// The URL of the selected entry of the browser, without a revision, and the entry.
    pub fn selected_browse_entry(&self) -> Option<(String, crate::browse::Entry)> {
        let root = &self.info.as_ref()?.root;
        let entry = self.browse.selected_entry()?.clone();
        Some((
            crate::browse::url(root, &self.browse.child(&entry.name)),
            entry,
        ))
    }

    /// What the main pane shows for the browser's selection: a file's content, or a
    /// folder's URL.
    fn browse_view(&mut self) -> Vec<String> {
        let Some((url, entry)) = self.selected_browse_entry() else {
            return Vec::new();
        };
        if entry.folder {
            return vec![url];
        }
        let target = crate::browse::pinned(&url, self.browse.revision);
        let result = self.svn.cat(&target);
        self.cached_view(format!("cat {target}"), result)
    }

    /// Enter in the browser: goes into the selected folder, or scrolls a file's content.
    fn browse_enter(&mut self) {
        let Some(entry) = self.browse.selected_entry().cloned() else {
            return;
        };
        if !entry.folder {
            self.main_focused = true;
            return;
        }
        self.browse.path = self.browse.child(&entry.name);
        self.browse.selected = 0;
        self.read_browse();
        self.show_selected();
    }

    /// Backspace or `h` in the browser: goes up one folder, selecting the one left.
    fn browse_up(&mut self) {
        if self.browse.path.is_empty() {
            return;
        }
        let (parent, name) = crate::browse::parent(&self.browse.path);
        self.browse.path = parent;
        self.read_browse();
        self.browse.selected = self
            .browse
            .shown()
            .iter()
            .position(|e| e.name == name)
            .unwrap_or_default();
        self.show_selected();
    }

    /// `v` in the browser: shows the tree at the revision selected in the Log, or at
    /// HEAD again when it shows that revision already.
    fn browse_at_log_revision(&mut self) {
        let selected = self.selected_log_entry().map(|e| e.revision);
        self.browse.revision = if self.browse.revision == selected {
            None
        } else {
            selected
        };
        self.read_browse();
        self.show_selected();
    }

    /// The keys of the browser tab. Returns whether the key was one of them; the keys of
    /// the branch tabs do nothing here.
    fn handle_browse_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Enter => self.browse_enter(),
            KeyCode::Backspace | KeyCode::Char('h') => self.browse_up(),
            KeyCode::Char('v') => self.browse_at_log_revision(),
            KeyCode::Char('o') => self.ask_checkout(),
            KeyCode::Char('I') => self.ask_import(),
            KeyCode::Char('p') => self.ask_properties(),
            KeyCode::Char(' ' | 'M' | 'n' | 'd') if !control(key) => {}
            _ => return false,
        }
        true
    }

    /// Shows the selected branch's or tag's log in the Log panel.
    fn open_branch_log(&mut self) {
        let Some(url) = self.selected_branch_url() else {
            return;
        };
        let label = self.selected_branch_label();
        // Trunk's log is only shown: nothing is merged from it.
        let source = if self.on_trunk_row() {
            None
        } else {
            self.selected_branch_target()
        };
        self.open_log(LogTarget {
            merge_source: source.clone(),
            arg: url,
            wc_path: None,
            label,
        });
        if let Some(source) = source {
            match self.svn.eligible(&source) {
                Ok(revisions) => self.eligible = revisions.into_iter().collect(),
                Err(e) => self.message = Some(e.to_string()),
            }
        }
    }

    /// The branch or tag whose log is open, to merge from.
    fn merge_source(&self) -> Option<String> {
        self.log_target.as_ref()?.merge_source.clone()
    }

    /// Whether a merge has to wait: svn refuses to merge into a working copy with
    /// local changes or mixed revisions. Mixed revisions get an update offered.
    fn merge_blocked(&mut self) -> bool {
        if self.local_changes() > 0 {
            self.message = Some("Commit or revert the local changes before merging.".to_string());
            return true;
        }
        let revisions = match self.svn.revisions() {
            Ok(revisions) => revisions.into_iter().collect::<BTreeSet<u64>>(),
            Err(e) => {
                self.message = Some(e.to_string());
                return true;
            }
        };
        if revisions.len() > 1 {
            self.popup = Some(Popup::Confirm {
                question: "The working copy has mixed revisions, which svn does not merge into. \
                           Update it first?"
                    .to_string(),
                action: Pending::Update,
            });
            return true;
        }
        false
    }

    /// Marks or unmarks the selected revision of an open branch's log for a merge.
    fn toggle_log_mark(&mut self) {
        if let Some(revision) = self.selected_log_entry().map(|e| e.revision)
            && !self.log_marks.remove(&revision)
        {
            self.log_marks.insert(revision);
        }
    }

    /// Asks before merging the selected branch, naming how many revisions come in.
    fn ask_merge_branch(&mut self) {
        if self.on_trunk_row() {
            return;
        }
        let Some(source) = self.selected_branch_target() else {
            return;
        };
        if self.merge_blocked() {
            return;
        }
        let name = self
            .branch_names()
            .get(self.branch_selected)
            .cloned()
            .unwrap_or_default();
        let count = match self.svn.eligible(&source) {
            Ok(revisions) => revisions.len(),
            Err(e) => {
                self.message = Some(e.to_string());
                return;
            }
        };
        if count == 0 {
            self.message = Some(format!(
                "{}/{name} has nothing left to merge.",
                self.branch_tab.folder()
            ));
            return;
        }
        let revisions = if count == 1 { "revision" } else { "revisions" };
        self.popup = Some(Popup::Confirm {
            question: format!(
                "Merge {}/{name} into the working copy? {count} {revisions} come in.",
                self.branch_tab.folder()
            ),
            action: Pending::MergeBranch { source },
        });
    }

    /// Merges the marked revisions of the open branch's log, or the selected one.
    fn merge_selected_revisions(&mut self) {
        let Some(source) = self.merge_source() else {
            return;
        };
        let revisions: Vec<u64> = if self.log_marks.is_empty() {
            self.selected_log_entry()
                .map(|e| e.revision)
                .into_iter()
                .collect()
        } else {
            self.log_marks.iter().copied().collect()
        };
        if revisions.is_empty() || self.merge_blocked() {
            return;
        }
        let result = self.svn.merge_revisions(&source, &revisions);
        self.after_change(result);
    }

    /// Reads the Files list: the changes, or every file when `all_files` is on.
    fn read_files(&mut self) {
        let files = if self.all_files {
            self.svn.status_all()
        } else {
            self.svn.status()
        };
        match files {
            Ok(mut files) => {
                // svn keeps a file that needs a lock read-only until it is locked.
                for file in files
                    .iter_mut()
                    .filter(|f| f.lock.is_none() && f.item != Item::Unversioned)
                {
                    file.needs_lock = std::fs::metadata(self.svn.dir().join(&file.path))
                        .is_ok_and(|m| m.is_file() && m.permissions().readonly());
                }
                self.files = files;
            }
            Err(e) => self.message = Some(e.to_string()),
        }
        let shown = self.file_rows().len();
        self.file_selected = self.file_selected.min(shown.saturating_sub(1));
        let files = &self.files;
        self.marks.retain(|m| files.iter().any(|f| &f.path == m));
    }

    /// Switches the Files list between the changes and every file.
    fn toggle_all_files(&mut self) {
        if self.focus != Panel::Files {
            return;
        }
        self.all_files = !self.all_files;
        self.file_selected = 0;
        self.read_files();
        self.show_selected();
    }

    fn open_log_store(&self) -> Option<LogStore> {
        let dir = self.cache_dir.as_ref()?;
        let info = self.info.as_ref()?;
        LogStore::open(dir, &info.uuid, &info.relative_url)
    }

    /// Shows the stored log and asks the server only for newer revisions; without a
    /// stored log, reads the first page.
    fn load_stored_log(&mut self) {
        let stored = match self.log_store.as_ref().map(LogStore::read) {
            Some(Ok(entries)) => entries,
            Some(Err(e)) => {
                self.message = Some(format!("cannot read the stored log: {e}"));
                Vec::new()
            }
            None => Vec::new(),
        };
        match stored.first().map(|e| e.revision) {
            Some(since) => {
                self.log = stored;
                self.read_log(LogRead::Newer { since });
            }
            None => self.load_log_page(),
        }
    }

    /// Adds revisions read from the server to the stored log.
    fn store_log(&mut self, entries: &[LogEntry]) {
        // A file's history is read again each time; only the working copy's is kept.
        if self.log_target.is_some() {
            return;
        }
        if let Some(store) = &self.log_store
            && let Err(e) = store.append(entries)
        {
            self.message = Some(format!(
                "cannot store the log in {}: {e}",
                store.file().display()
            ));
        }
    }

    pub fn log_is_loading(&self) -> bool {
        self.log_loading.is_some()
    }

    /// Starts reading the next page of the log in the background.
    fn load_log_page(&mut self) {
        if self.log_done || self.log_loading.is_some() {
            return;
        }
        self.read_log(LogRead::Older);
    }

    /// What the Log reads: the open file's history, or the working copy's URL.
    fn log_url(&self) -> Option<String> {
        match &self.log_target {
            Some(target) => Some(target.arg.clone()),
            None => self.info.as_ref().map(|i| i.url.clone()),
        }
    }

    fn read_log(&mut self, read: LogRead) {
        let Some(url) = self.log_url() else {
            return;
        };
        let below = self.log.last().map(|e| e.revision);
        let search = self.log_search.clone().unwrap_or_default();
        let svn = self.svn.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let page = match read {
                LogRead::Older => svn.log(&url, below, LOG_PAGE),
                LogRead::Newer { since } => svn.log_since(&url, since),
                LogRead::Search => svn.log_search(&url, &search),
            };
            // The receiver is gone when a reload started over; then the page is not needed.
            let _ = sender.send(page);
        });
        self.log_loading = Some((read, receiver));
    }

    /// Takes a finished log page, if any. Returns whether the screen changed.
    pub fn tick(&mut self) -> bool {
        let journal = self.follow_journal() | self.take_branches();
        let Some((read, receiver)) = &self.log_loading else {
            return journal;
        };
        let read = *read;
        let page = match receiver.try_recv() {
            Ok(page) => page,
            Err(TryRecvError::Empty) => return journal,
            Err(TryRecvError::Disconnected) => {
                Err(SvnError::Parse("the log reader stopped".into()))
            }
        };
        self.log_loading = None;
        self.add_log_result(read, page);
        true
    }

    fn add_log_result(&mut self, read: LogRead, page: LogPage) {
        let kept = self.selected_log_entry().map(|e| e.revision);
        match (read, page) {
            (LogRead::Older, Ok(entries)) => {
                self.log_done = entries.len() < LOG_PAGE as usize;
                self.store_log(&entries);
                self.log.extend(entries);
            }
            (LogRead::Search, Ok(entries)) => self.log = entries,
            (LogRead::Newer { .. }, Ok(mut entries)) => {
                self.store_log(&entries);
                entries.append(&mut self.log);
                self.log = entries;
                // Keep the revision the user is looking at selected.
                let log = &self.log;
                if let Some(position) = self
                    .visible_log()
                    .iter()
                    .position(|&i| log.get(i).map(|e| e.revision) == kept)
                {
                    self.log_selected = position;
                }
            }
            (_, Err(e)) if e.is_auth() => {
                // Let svn ask for the login once; the reload after it reads the log again.
                self.log_done = true;
                if let Some(info) = &self.info {
                    self.external = Some(External::Interactive {
                        args: vec!["info".into(), info.url.clone()],
                    });
                }
            }
            (read, Err(e)) => {
                if !matches!(read, LogRead::Newer { .. }) {
                    self.log_done = true;
                }
                self.message = Some(e.to_string());
            }
        }
        if self.focus == Panel::Log {
            self.show_selected();
        }
    }

    /// The positions in `log` of the revisions the Log filter lets through.
    pub fn visible_log(&self) -> Vec<usize> {
        if self.log_search.is_some() {
            return (0..self.log.len()).collect();
        }
        let needle = self.log_filter.to_lowercase();
        (0..self.log.len())
            .filter(|&i| self.log.get(i).is_some_and(|e| entry_matches(e, &needle)))
            .collect()
    }

    pub fn selected_log_entry(&self) -> Option<&LogEntry> {
        let visible = self.visible_log();
        visible
            .get(self.log_selected)
            .and_then(|&i| self.log.get(i))
    }

    fn log_view(&self) -> Vec<String> {
        let Some(entry) = self.selected_log_entry() else {
            return Vec::new();
        };
        let mut lines = vec![
            format!("r{} | {} | {}", entry.revision, entry.author, entry.date),
            String::new(),
        ];
        lines.extend(entry.message.lines().map(str::to_string));
        lines.push(String::new());
        lines.push("Changed paths:".to_string());
        lines.extend(
            entry
                .paths
                .iter()
                .map(|p| format!("  {} {}", p.action, p.path)),
        );
        lines
    }

    /// The positions in `files` of the files the Files filter lets through.
    /// The rows of the Files panel: the files the filter lets through that are in no
    /// changelist, then a header for each changelist followed by its files.
    pub fn file_rows(&self) -> Vec<FileRow> {
        let needle = self.files_filter.to_lowercase();
        let shown: Vec<(usize, &FileStatus)> = self
            .files
            .iter()
            .enumerate()
            .filter(|(_, f)| f.path.to_lowercase().contains(&needle))
            .collect();
        let mut rows: Vec<FileRow> = shown
            .iter()
            .filter(|(_, f)| f.changelist.is_none())
            .map(|&(i, _)| FileRow::File(i))
            .collect();
        let names: BTreeSet<&String> = shown
            .iter()
            .filter_map(|(_, f)| f.changelist.as_ref())
            .collect();
        for name in names {
            rows.push(FileRow::Changelist(name.clone()));
            rows.extend(
                shown
                    .iter()
                    .filter(|(_, f)| f.changelist.as_ref() == Some(name))
                    .map(|&(i, _)| FileRow::File(i)),
            );
        }
        rows
    }

    pub fn selected_file(&self) -> Option<&FileStatus> {
        match self.file_rows().get(self.file_selected) {
            Some(FileRow::File(i)) => self.files.get(*i),
            _ => None,
        }
    }

    /// The changelist whose header is selected in the Files panel.
    fn selected_changelist(&self) -> Option<String> {
        match self.file_rows().get(self.file_selected) {
            Some(FileRow::Changelist(name)) => Some(name.clone()),
            _ => None,
        }
    }

    /// Opens the popup for the depth of the selected folder, in the all-files list.
    fn ask_depth(&mut self) {
        if self.focus != Panel::Files {
            return;
        }
        let Some(file) = self.selected_file() else {
            return;
        };
        let path = file.path.clone();
        if !self.all_files || !self.svn.dir().join(&path).is_dir() {
            self.message = Some("Select a folder in the all-files list (A) first.".to_string());
            return;
        }
        match self.svn.depth(&path) {
            Ok(current) => {
                self.popup = Some(Popup::Depth {
                    path,
                    current,
                    depth: current,
                })
            }
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    /// Opens the popup for the changelist of the marked files, or the selected one.
    fn ask_changelist(&mut self) {
        if self.focus != Panel::Files || self.targets().is_empty() {
            return;
        }
        let names: BTreeSet<String> = self
            .files
            .iter()
            .filter_map(|f| f.changelist.clone())
            .collect();
        self.popup = Some(Popup::Changelist {
            names: names.into_iter().collect(),
            selected: 0,
            name: String::new(),
        });
    }

    /// Fills the main pane for the focused panel's selection.
    pub fn show_selected(&mut self) {
        self.main_scroll = 0;
        self.main = match self.focus {
            Panel::Files => self.file_view(),
            Panel::Log if self.log_paths.is_some() => self.path_view(),
            Panel::Log => self.compare_view().unwrap_or_else(|| self.log_view()),
            Panel::Stash => self.stash_view(),
            Panel::Commands => self
                .command_lines()
                .get(self.command_selected)
                .cloned()
                .into_iter()
                .collect(),
            Panel::Branches if self.browsing => self.browse_view(),
            Panel::Branches => self.selected_branch_url().into_iter().collect(),
            Panel::Info => Vec::new(),
        };
    }

    /// The selected changed path of the open revision, as a URL pinned to a revision
    /// where it exists: a deleted path is looked up just before its deletion.
    fn selected_change(&self) -> Option<(u64, ChangedPath, String)> {
        let open = self.log_paths.as_ref()?;
        let path = open.paths.get(open.selected)?.clone();
        let root = &self.info.as_ref()?.root;
        let peg = if path.action == "D" {
            open.revision.saturating_sub(1)
        } else {
            open.revision
        };
        let url = format!("{root}{}@{peg}", path.path);
        Some((open.revision, path, url))
    }

    /// The diff of the selected changed path in its revision, kept like a file's.
    fn path_view(&mut self) -> Vec<String> {
        let Some((revision, path, url)) = self.selected_change() else {
            return Vec::new();
        };
        let key = format!("r{revision}:{}", path.path);
        let result = self.svn.diff_change(revision, &url);
        self.cached_view(key, result)
    }

    /// The view kept under `key`, or `result` split into lines and kept there; an
    /// error is shown in the status line and nothing is kept.
    fn cached_view(&mut self, key: String, result: crate::svn::Result<String>) -> Vec<String> {
        if let Some(view) = self.file_views.get(&key) {
            return view.clone();
        }
        match result {
            Ok(text) if text.trim().is_empty() => vec!["(no text changes)".to_string()],
            Ok(text) => {
                let view: Vec<String> = text.lines().map(str::to_string).collect();
                self.file_views.insert(key, view.clone());
                view
            }
            Err(e) => {
                self.message = Some(e.to_string());
                Vec::new()
            }
        }
    }

    /// The working-copy path of `repo_path` (`/trunk/a.txt`), when the working copy
    /// holds it.
    fn wc_path_of(&self, repo_path: &str) -> Option<String> {
        let base = self.info.as_ref()?.relative_url.strip_prefix('^')?;
        let base = base.trim_end_matches('/');
        if repo_path == base {
            return Some(".".to_string());
        }
        repo_path
            .strip_prefix(base)?
            .strip_prefix('/')
            .map(str::to_string)
    }

    /// The history to open for the selection: the selected file, or the selected
    /// changed path of an open revision.
    fn history_target(&self) -> Option<LogTarget> {
        match self.focus {
            Panel::Files => self.selected_file().map(|f| LogTarget {
                merge_source: None,
                arg: f.path.clone(),
                wc_path: Some(f.path.clone()),
                label: f.path.clone(),
            }),
            Panel::Log => self.selected_change().map(|(_, path, url)| LogTarget {
                merge_source: None,
                arg: url,
                wc_path: self.wc_path_of(&path.path),
                label: path.path,
            }),
            _ => None,
        }
    }

    /// Shows who last changed each line of the selected file in the main pane, focused
    /// for scrolling.
    fn blame(&mut self) {
        let Some(target) = self.history_target() else {
            return;
        };
        match self.svn.blame(&target.arg) {
            Ok(text) => {
                self.main = text.lines().map(str::to_string).collect();
                self.main_scroll = 0;
                self.main_focused = true;
            }
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    /// Shows the history of the selected file in the Log, in place of the working copy's.
    fn open_history(&mut self) {
        if let Some(target) = self.history_target() {
            self.open_log(target);
        }
    }

    /// Shows the log of `target` in the Log, in place of the working copy's.
    fn open_log(&mut self, target: LogTarget) {
        self.eligible.clear();
        self.log_marks.clear();
        self.end_search();
        self.log_filter.clear();
        self.log_paths = None;
        if self.log_target.is_none() {
            self.saved_history = Some(SavedLog {
                log: std::mem::take(&mut self.log),
                selected: self.log_selected,
                done: self.log_done,
            });
        }
        self.log_target = Some(target);
        self.log.clear();
        self.log_selected = 0;
        self.log_done = false;
        self.log_loading = None;
        self.focus = Panel::Log;
        self.main_focused = false;
        self.load_log_page();
        self.show_selected();
    }

    /// Shows the working copy's log again. Returns whether a file's history was open.
    fn end_history(&mut self) -> bool {
        if self.log_target.take().is_none() {
            return false;
        }
        self.eligible.clear();
        self.log_marks.clear();
        self.end_search();
        self.log_filter.clear();
        self.log_paths = None;
        self.log_loading = None;
        if let Some(saved) = self.saved_history.take() {
            self.log = saved.log;
            self.log_selected = saved.selected;
            self.log_done = saved.done;
        }
        // A page still being read when the history opened was dropped: read it again.
        if self.log.is_empty() {
            self.load_log_page();
        }
        self.show_selected();
        true
    }

    /// The diff from the marked base revision to the selected one; `None` without a
    /// base, or on the base itself.
    fn compare_view(&mut self) -> Option<Vec<String>> {
        let base = self.diff_base?;
        let selected = self.selected_log_entry()?.revision;
        if selected == base {
            return None;
        }
        let url = self.log_url()?;
        let key = format!("{url} {base}:{selected}");
        let result = self.svn.diff_revisions(base, selected, &url);
        Some(self.cached_view(key, result))
    }

    /// Marks the selected revision as the base to compare others with, or unmarks it.
    fn mark_base(&mut self) {
        if self.focus != Panel::Log || self.log_paths.is_some() {
            return;
        }
        let Some(selected) = self.selected_log_entry().map(|e| e.revision) else {
            return;
        };
        self.diff_base = if self.diff_base == Some(selected) {
            None
        } else {
            Some(selected)
        };
        self.show_selected();
    }

    /// Opens the changed paths of the selected revision in the Log.
    fn open_paths(&mut self) {
        let Some(entry) = self.selected_log_entry() else {
            return;
        };
        self.log_paths = Some(RevisionPaths {
            revision: entry.revision,
            paths: entry.paths.clone(),
            selected: 0,
        });
        self.show_selected();
    }

    fn file_view(&mut self) -> Vec<String> {
        let Some(file) = self.selected_file().cloned() else {
            return vec!["No changes.".to_string()];
        };
        if let Some(view) = self.file_views.get(&file.path) {
            return view.clone();
        }
        let text = match file.item {
            Item::Unversioned | Item::Normal => {
                let path = self.svn.dir().join(&file.path);
                if path.is_dir() && file.item == Item::Normal {
                    Ok("(directory)".to_string())
                } else if path.is_dir() {
                    Ok("(unversioned directory)".to_string())
                } else {
                    std::fs::read(&path)
                        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                        .map_err(|e| e.to_string())
                }
            }
            Item::TreeConflict => self
                .svn
                .tree_conflict(&file.path)
                .map_err(|e| e.to_string()),
            // Where the external comes from, as svn info tells it.
            Item::External => self.svn.info_text(&file.path).map_err(|e| e.to_string()),
            _ => self.svn.diff(&file.path).map_err(|e| e.to_string()),
        };
        match text {
            Ok(text) => {
                let mut view: Vec<String> = self.lock_lines(&file);
                view.extend(text.lines().map(str::to_string));
                self.file_views.insert(file.path, view.clone());
                view
            }
            Err(e) => {
                self.message = Some(e);
                Vec::new()
            }
        }
    }

    /// What the main pane says about the lock of `file`, above its content: the
    /// repository's lock, whoever holds it, for a file that is locked or needs a lock.
    fn lock_lines(&mut self, file: &FileStatus) -> Vec<String> {
        if file.lock.is_none() && !file.needs_lock {
            return Vec::new();
        }
        let line = match self.svn.repository_lock(&file.path) {
            Ok(Some(lock)) if lock.comment.is_empty() => format!("Locked by {}.", lock.owner),
            Ok(Some(lock)) => format!("Locked by {}: {}", lock.owner, lock.comment),
            Ok(None) => "Not locked; svn:needs-lock asks for a lock (K) before editing.".into(),
            Err(e) => format!("The lock cannot be read: {}", e.to_string().trim()),
        };
        vec![line, String::new()]
    }

    /// Locks the marked files, or the selected one, after a popup for the comment; when
    /// this working copy holds the lock of every one of them, gives the locks back.
    fn toggle_lock(&mut self) {
        if self.focus != Panel::Files {
            return;
        }
        let paths = self.targets();
        if paths.is_empty() {
            return;
        }
        let all_locked = paths
            .iter()
            .all(|p| self.files.iter().any(|f| &f.path == p && f.lock.is_some()));
        if all_locked {
            let result = self.svn.unlock(&paths);
            self.after_change(result);
        } else {
            self.popup = Some(Popup::Lock {
                paths,
                comment: String::new(),
            });
        }
    }

    /// The selected row of the focused list and its number of rows.
    fn selection(&self) -> Option<(usize, usize)> {
        match self.focus {
            Panel::Files => Some((self.file_selected, self.file_rows().len())),
            Panel::Log => match &self.log_paths {
                Some(open) => Some((open.selected, open.paths.len())),
                None => Some((self.log_selected, self.visible_log().len())),
            },
            Panel::Stash => Some((self.stash_selected, self.stashes.len())),
            Panel::Commands => Some((self.command_selected, self.svn.journal().len())),
            Panel::Branches if self.browsing => {
                Some((self.browse.selected, self.browse.shown().len()))
            }
            Panel::Branches => Some((self.branch_selected, self.branch_names().len())),
            Panel::Info => None,
        }
    }

    /// Selects row `index` of the focused list, or its last row when there are fewer.
    /// Reaching the end of the log reads the next page.
    fn select(&mut self, index: usize) {
        let Some((_, len)) = self.selection() else {
            return;
        };
        if len == 0 {
            return;
        }
        let last = len.saturating_sub(1);
        let index = index.min(last);
        match self.focus {
            Panel::Files => self.file_selected = index,
            Panel::Log if self.log_paths.is_some() => {
                if let Some(open) = &mut self.log_paths {
                    open.selected = index;
                }
            }
            Panel::Log => {
                self.log_selected = index;
                if index == last {
                    self.load_log_page();
                }
            }
            Panel::Stash => self.stash_selected = index,
            Panel::Commands => self.command_selected = index,
            Panel::Branches if self.browsing => self.browse.selected = index,
            Panel::Branches => self.branch_selected = index,
            Panel::Info => {}
        }
        self.show_selected();
    }

    fn move_selection(&mut self, down: bool) {
        self.move_by(1, down);
    }

    fn move_by(&mut self, rows: usize, down: bool) {
        if let Some((selected, _)) = self.selection() {
            self.select(if down {
                selected.saturating_add(rows)
            } else {
                selected.saturating_sub(rows)
            });
        }
    }

    /// Half the rows the focused list shows, at least one.
    fn half_list(&self) -> usize {
        let area = match self.focus {
            Panel::Files => self.areas.files,
            Panel::Log => self.areas.log,
            Panel::Stash => self.areas.stash,
            Panel::Commands => self.areas.commands,
            Panel::Branches => self.areas.branches,
            Panel::Info => self.areas.info,
        };
        half_page(area.height)
    }

    /// The main pane's last useful scroll position: its last line at the bottom.
    fn main_end(&self) -> u16 {
        let shown = usize::from(self.areas.main.height.saturating_sub(2));
        u16::try_from(self.main.len().saturating_sub(shown)).unwrap_or(u16::MAX)
    }

    fn scroll_main_by(&mut self, lines: usize, down: bool) {
        let lines = u16::try_from(lines).unwrap_or(u16::MAX);
        self.main_scroll = if down {
            self.main_scroll.saturating_add(lines)
        } else {
            self.main_scroll.saturating_sub(lines)
        };
    }

    fn focus(&mut self, panel: Panel) {
        self.focus = panel;
        self.main_focused = false;
        self.show_selected();
    }

    fn toggle_mark(&mut self) {
        if self.focus != Panel::Files {
            return;
        }
        if let Some(path) = self.selected_file().map(|f| f.path.clone())
            && !self.marks.remove(&path)
        {
            self.marks.insert(path);
        }
    }

    fn handle_popup_key(&mut self, popup: Popup, key: KeyEvent) {
        match popup {
            // Any key closes the help.
            Popup::Help => {}
            Popup::Commit {
                mut message,
                changelist,
            } => {
                let new_line = key
                    .modifiers
                    .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT);
                match key.code {
                    KeyCode::Esc => return,
                    KeyCode::Enter if new_line => message.push('\n'),
                    KeyCode::Enter => {
                        if message.trim().is_empty() {
                            self.message = Some("Type a commit message first.".to_string());
                        } else {
                            self.commit(&message, changelist.as_deref());
                            return;
                        }
                    }
                    KeyCode::Backspace => {
                        message.pop();
                    }
                    KeyCode::Char(c) => message.push(c),
                    _ => {}
                }
                self.popup = Some(Popup::Commit {
                    message,
                    changelist,
                });
            }
            Popup::Changelist {
                names,
                mut selected,
                mut name,
            } => {
                match key.code {
                    KeyCode::Esc => return,
                    KeyCode::Enter => {
                        let chosen = if name.trim().is_empty() {
                            names.get(selected).cloned()
                        } else {
                            Some(name.trim().to_string())
                        };
                        match chosen {
                            Some(chosen) => {
                                let result = self.svn.changelist(&chosen, &self.targets());
                                return self.after_change(result);
                            }
                            None => self.message = Some("Type a changelist name.".into()),
                        }
                    }
                    KeyCode::Down => {
                        selected = selected
                            .saturating_add(1)
                            .min(names.len().saturating_sub(1))
                    }
                    KeyCode::Up => selected = selected.saturating_sub(1),
                    KeyCode::Backspace => {
                        name.pop();
                    }
                    KeyCode::Char(c) => name.push(c),
                    _ => {}
                }
                self.popup = Some(Popup::Changelist {
                    names,
                    selected,
                    name,
                });
            }
            Popup::Resolve { path } => {
                let accept = match key.code {
                    KeyCode::Char('m') => "mine-full",
                    KeyCode::Char('t') => "theirs-full",
                    KeyCode::Char('r') => "working",
                    KeyCode::Char('e') => {
                        self.external = Some(External::Edit {
                            path: self.svn.dir().join(&path),
                        });
                        return;
                    }
                    KeyCode::Char('l') => {
                        // svn 1.14 refuses `--accept launch`; its interactive resolver
                        // starts the tool with `l`.
                        if crate::merge_tool::is_set_up() {
                            self.external = Some(External::Interactive {
                                args: ["resolve", "--", &path].map(str::to_string).to_vec(),
                            });
                        } else {
                            self.message = Some(crate::merge_tool::HOW_TO_SET_UP.to_string());
                        }
                        return;
                    }
                    KeyCode::Esc => return,
                    _ => {
                        self.popup = Some(Popup::Resolve { path });
                        return;
                    }
                };
                let result = self.svn.resolve(&path, accept);
                self.after_change(result);
            }
            Popup::Switch {
                entries,
                selected,
                path,
            } => self.handle_switch_key(entries, selected, path, key),
            Popup::Checkout {
                url,
                target,
                field,
                export,
                depth,
            } => self.handle_checkout_key(url, target, field, export, depth, key),
            Popup::Depth {
                path,
                current,
                mut depth,
            } => match key.code {
                KeyCode::Esc => {}
                KeyCode::Enter if depth == current => {}
                KeyCode::Enter if depth < current => {
                    self.popup = Some(Popup::Confirm {
                        question: format!(
                            "Lower {path} from {} to {}? What it no longer holds leaves the \
                             working copy; changed files stay as unversioned.",
                            current.name(),
                            depth.name()
                        ),
                        action: Pending::SetDepth { path, depth },
                    });
                }
                KeyCode::Enter => {
                    let result = self.svn.set_depth(&path, depth);
                    self.after_change(result);
                }
                code => {
                    match code {
                        KeyCode::Char('k' | 'h') | KeyCode::Up | KeyCode::Left => {
                            depth = depth.previous()
                        }
                        KeyCode::Char('j' | 'l' | ' ') | KeyCode::Down | KeyCode::Right => {
                            depth = depth.next()
                        }
                        _ => {}
                    }
                    self.popup = Some(Popup::Depth {
                        path,
                        current,
                        depth,
                    });
                }
            },
            Popup::Import {
                into,
                path,
                message,
                on_message,
            } => self.handle_import_key(into, path, message, on_message, key),
            Popup::Properties {
                target,
                local,
                props,
                selected,
                new_name,
            } => self.handle_properties_key(target, local, props, selected, new_name, key),
            Popup::Ignore {
                folder,
                mut pattern,
            } => match type_into(&mut pattern, key) {
                Typed::Esc => {}
                Typed::Enter if pattern.trim().is_empty() || pattern.contains('/') => {
                    self.message = Some(
                        "Type a name or pattern without /; it applies to the file's folder.".into(),
                    );
                    self.popup = Some(Popup::Ignore { folder, pattern });
                }
                Typed::Enter => {
                    let result = self.svn.ignore(&folder, pattern.trim());
                    self.after_change(result);
                }
                Typed::Edited => self.popup = Some(Popup::Ignore { folder, pattern }),
            },
            Popup::Lock { paths, mut comment } => match type_into(&mut comment, key) {
                Typed::Esc => {}
                Typed::Enter => {
                    let result = self.svn.lock(comment.trim(), &paths);
                    self.after_change(result);
                }
                Typed::Edited => self.popup = Some(Popup::Lock { paths, comment }),
            },
            Popup::Stash { mut name } => match type_into(&mut name, key) {
                Typed::Esc => {}
                Typed::Enter => self.stash(&name),
                Typed::Edited => self.popup = Some(Popup::Stash { name }),
            },
            Popup::Patch { write, mut path } => match type_into(&mut path, key) {
                Typed::Esc => {}
                Typed::Enter if path.trim().is_empty() => {
                    self.message = Some("Type the patch file's path first.".into());
                    self.popup = Some(Popup::Patch { write, path });
                }
                Typed::Enter if write => self.write_patch(path.trim()),
                Typed::Enter => self.preview_patch(path.trim()),
                Typed::Edited => self.popup = Some(Popup::Patch { write, path }),
            },
            Popup::Rename { from, mut to } => match type_into(&mut to, key) {
                Typed::Esc => {}
                Typed::Enter if to.trim().is_empty() || to.trim() == from => {
                    self.message = Some("Type a new path first.".into());
                    self.popup = Some(Popup::Rename { from, to });
                }
                Typed::Enter => {
                    let result = self.svn.rename(&from, to.trim());
                    self.after_change(result);
                }
                Typed::Edited => self.popup = Some(Popup::Rename { from, to }),
            },
            Popup::Reword {
                revision,
                mut message,
            } => {
                let new_line = key
                    .modifiers
                    .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT);
                match key.code {
                    KeyCode::Esc => return,
                    KeyCode::Enter if new_line => message.push('\n'),
                    KeyCode::Enter if message.trim().is_empty() => {
                        self.message = Some("Type a log message first.".to_string());
                    }
                    KeyCode::Enter => return self.reword(revision, message),
                    KeyCode::Backspace => {
                        message.pop();
                    }
                    KeyCode::Char(c) => message.push(c),
                    _ => {}
                }
                self.popup = Some(Popup::Reword { revision, message });
            }
            Popup::NewCopy {
                tab,
                mut name,
                mut message,
                mut field,
                selected,
                mut from_selected,
            } => {
                match (key.code, field) {
                    (KeyCode::Esc, _) => return,
                    (KeyCode::Tab, CopyField::Name) => field = CopyField::Message,
                    (KeyCode::Tab, CopyField::Message) if selected.is_some() => {
                        field = CopyField::Source
                    }
                    (KeyCode::Tab, _) => field = CopyField::Name,
                    (KeyCode::Enter, _) if name.trim().is_empty() => {
                        self.message = Some("Type a name first.".to_string());
                    }
                    (KeyCode::Enter, _) if message.trim().is_empty() => {
                        self.message = Some("Type a log message first.".to_string());
                    }
                    (KeyCode::Enter, _) => {
                        let revision = selected.filter(|_| from_selected);
                        return self.create_copy(tab, name.trim(), &message, revision);
                    }
                    (_, CopyField::Source) => {
                        if matches!(
                            key.code,
                            KeyCode::Char(' ' | 'h' | 'l') | KeyCode::Left | KeyCode::Right
                        ) {
                            from_selected = !from_selected;
                        }
                    }
                    (_, CopyField::Name) => {
                        type_into(&mut name, key);
                    }
                    (_, CopyField::Message) => {
                        type_into(&mut message, key);
                    }
                }
                self.popup = Some(Popup::NewCopy {
                    tab,
                    name,
                    message,
                    field,
                    selected,
                    from_selected,
                });
            }
            Popup::DeleteBranch {
                name,
                url,
                mut message,
            } => match type_into(&mut message, key) {
                Typed::Esc => {}
                Typed::Enter if message.trim().is_empty() => {
                    self.message = Some("Type a log message first.".to_string());
                    self.popup = Some(Popup::DeleteBranch { name, url, message });
                }
                Typed::Enter => {
                    let result = self.svn.delete_url(&url, &message);
                    self.after_change(result);
                }
                Typed::Edited => self.popup = Some(Popup::DeleteBranch { name, url, message }),
            },
            Popup::Relocate { from, mut to } => match type_into(&mut to, key) {
                Typed::Esc => {}
                Typed::Enter if to.trim() == from => {
                    self.message = Some("The URL is unchanged.".to_string());
                    self.popup = Some(Popup::Relocate { from, to });
                }
                Typed::Enter => {
                    let result = self.svn.relocate(&from, to.trim());
                    self.after_change(result);
                }
                Typed::Edited => self.popup = Some(Popup::Relocate { from, to }),
            },
            Popup::Confirm { action, .. } => {
                if key.code == KeyCode::Char('y') {
                    self.run_pending(action);
                }
            }
            Popup::ConfirmRevert { paths } => {
                if key.code == KeyCode::Char('y') {
                    let result = self.svn.revert(&paths);
                    self.after_change(result);
                }
            }
        }
    }

    /// Commits the marked files, or every change when nothing is marked.
    fn commit(&mut self, message: &str, changelist: Option<&str>) {
        if let Some(name) = changelist {
            let result = self.svn.commit_changelist(message, name);
            return self.after_change(result);
        }
        let marked: Vec<String> = self.marks.iter().cloned().collect();
        let unversioned: Vec<String> = self
            .files
            .iter()
            .filter(|f| f.item == Item::Unversioned && self.marks.contains(&f.path))
            .map(|f| f.path.clone())
            .collect();
        let result = if unversioned.is_empty() {
            Ok(String::new())
        } else {
            self.svn.add(&unversioned)
        }
        .and_then(|_| self.svn.commit(message, &marked));
        if result.is_ok() {
            self.marks.clear();
        }
        self.after_change(result);
    }

    /// Reloads after a change, keeping the change's error over any reload error.
    /// A change that failed on the login is run again interactively instead.
    fn after_change<T>(&mut self, result: crate::svn::Result<T>) {
        let error_is_auth = result.as_ref().is_err_and(SvnError::is_auth);
        let error = match result {
            Ok(_) => None,
            Err(SvnError::Failed { args, .. }) if error_is_auth => {
                self.external = Some(External::Interactive { args });
                None
            }
            Err(e) => Some(e.to_string()),
        };
        self.reload();
        if error.is_some() {
            self.message = error;
        }
    }

    /// The marked files, or the selected file when nothing is marked.
    fn targets(&self) -> Vec<String> {
        if self.marks.is_empty() {
            self.selected_file()
                .map(|f| f.path.clone())
                .into_iter()
                .collect()
        } else {
            self.marks.iter().cloned().collect()
        }
    }

    fn on_targets(&mut self, action: fn(&Svn, &[String]) -> crate::svn::Result<String>) {
        if self.focus != Panel::Files {
            return;
        }
        let paths = self.targets();
        if paths.is_empty() {
            return;
        }
        let result = action(&self.svn, &paths);
        self.after_change(result);
    }

    /// The stash folder of this working copy; `None` without a state folder.
    fn stash_dir(&self) -> Option<std::path::PathBuf> {
        let dir = self.svn.dir();
        let wc = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        Some(crate::stash::dir(self.state_dir.as_ref()?, &wc))
    }

    /// Reads the stashes of the working copy again.
    fn read_stashes(&mut self) {
        self.stashes = self
            .stash_dir()
            .map(|dir| crate::stash::list(&dir))
            .unwrap_or_default();
        self.stash_selected = self
            .stash_selected
            .min(self.stashes.len().saturating_sub(1));
    }

    /// Opens the popup for the name of a new stash, when there is anything to stash.
    fn ask_stash(&mut self) {
        if self.focus != Panel::Files {
            return;
        }
        if self.state_dir.is_none() {
            self.message = Some("No state folder to keep a stash in.".to_string());
        } else if self.local_changes() == 0 {
            self.message = Some("No local changes to stash.".to_string());
        } else {
            self.popup = Some(Popup::Stash {
                name: String::new(),
            });
        }
    }

    /// Saves the changes of the marked files, or all local changes, as a stash named
    /// `name`, then reverts them. Added files are removed, as svn leaves them behind.
    fn stash(&mut self, name: &str) {
        let Some(dir) = self.stash_dir() else {
            return;
        };
        let paths: Vec<String> = self.marks.iter().cloned().collect();
        // svn's patch of a copy or a move cannot be applied back: its files would be lost.
        let moved = self
            .files
            .iter()
            .any(|f| f.copied && (paths.is_empty() || paths.contains(&f.path)));
        if moved {
            self.message = Some(
                "Moved or copied files cannot be stashed: commit or revert them first.".to_string(),
            );
            return;
        }
        let patch = match self.svn.diff_git(&paths) {
            Ok(patch) if patch.trim().is_empty() => {
                self.message = Some("No local changes to stash.".to_string());
                return;
            }
            Ok(patch) => patch,
            Err(e) => {
                self.message = Some(e.to_string());
                return;
            }
        };
        let name = if name.trim().is_empty() {
            "stash"
        } else {
            name.trim()
        };
        if let Err(e) = crate::stash::save(&dir, name, &patch) {
            self.message = Some(format!("Cannot save the stash: {e}"));
            return;
        }
        let mut added: Vec<String> = self
            .files
            .iter()
            .filter(|f| f.item == Item::Added && (paths.is_empty() || paths.contains(&f.path)))
            .map(|f| f.path.clone())
            .collect();
        let targets = if paths.is_empty() {
            vec![".".to_string()]
        } else {
            paths
        };
        let result = self.svn.revert(&targets);
        if result.is_ok() {
            // Deepest first, so a folder is empty once its files are gone; a folder that
            // still holds anything stays.
            added.sort();
            for path in added.iter().rev() {
                let path = self.svn.dir().join(path);
                if path.is_dir() {
                    let _ = std::fs::remove_dir(&path);
                } else {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
        self.marks.clear();
        self.after_change(result);
        if self.message.is_none() {
            self.message = Some(format!("Stashed as {name}."));
        }
    }

    /// Puts the selected stash back with `svn patch` and drops it; a stash whose
    /// changes did not all apply is kept.
    fn unshelve(&mut self) {
        let Some(shelf) = self.stashes.get(self.stash_selected).cloned() else {
            return;
        };
        let file = shelf.file.display().to_string();
        let result = self.svn.patch(&file, self.patch_strip(), false);
        // A conflict (`C`), a rejected hunk or a skipped path: the output is in English.
        let partial = result.as_ref().is_ok_and(|out| {
            out.lines().any(|l| {
                l.starts_with("C ")
                    || l.starts_with("Skipped")
                    || l.contains("rejected hunk")
                    || l.starts_with("svn: ")
            })
        });
        let applied = result.is_ok();
        self.after_change(result);
        if partial {
            self.message = Some(format!(
                "Not every change of {} applied: the stash is kept.",
                shelf.name
            ));
        } else if applied && let Err(e) = std::fs::remove_file(&shelf.file) {
            self.message = Some(format!("Cannot drop the stash: {e}"));
        }
        self.read_stashes();
        self.show_selected();
    }

    /// Asks before deleting the selected stash.
    fn ask_drop_stash(&mut self) {
        if let Some(shelf) = self.stashes.get(self.stash_selected) {
            self.popup = Some(Popup::Confirm {
                question: format!("Drop the stash {}? Its changes are lost.", shelf.name),
                action: Pending::DropStash {
                    file: shelf.file.clone(),
                },
            });
        }
    }

    /// The selected stash's patch.
    fn stash_view(&self) -> Vec<String> {
        self.stashes
            .get(self.stash_selected)
            .map(|shelf| match std::fs::read_to_string(&shelf.file) {
                Ok(text) => text.lines().map(str::to_string).collect(),
                Err(e) => vec![format!("Cannot read {}: {e}", shelf.file.display())],
            })
            .unwrap_or_default()
    }

    /// Opens the popup for a patch file to write or to apply, filled in with a file
    /// named like the working copy next to it.
    fn ask_patch(&mut self, write: bool) {
        if self.focus != Panel::Files {
            return;
        }
        let dir = self.svn.dir();
        let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "changes".to_string());
        let path = self.checkout_base().join(format!("{name}.patch"));
        self.popup = Some(Popup::Patch {
            write,
            path: path.display().to_string(),
        });
    }

    /// How many folders `svn patch` leaves out of a git-format patch's paths: svn writes
    /// them from the repository root, so the working copy's own path, `trunk/sub` for
    /// a checkout of `^/trunk/sub`.
    fn patch_strip(&self) -> usize {
        self.info
            .as_ref()
            .map(|i| {
                i.relative_url
                    .trim_start_matches('^')
                    .split('/')
                    .filter(|s| !s.is_empty())
                    .count()
            })
            .unwrap_or_default()
    }

    /// A typed path, relative to the working copy unless it is absolute.
    fn wc_relative(&self, path: &str) -> std::path::PathBuf {
        self.svn.dir().join(path)
    }

    /// Writes the changes of the marked files, or all local changes, to `path` as a patch.
    fn write_patch(&mut self, path: &str) {
        let paths: Vec<String> = self.marks.iter().cloned().collect();
        let diff = match self.svn.diff_git(&paths) {
            Ok(diff) => diff,
            Err(e) => {
                self.message = Some(e.to_string());
                return;
            }
        };
        if diff.trim().is_empty() {
            self.message = Some("No local changes to write.".to_string());
            return;
        }
        let file = self.wc_relative(path);
        self.message = Some(match std::fs::write(&file, diff) {
            Ok(()) => format!("Patch written to {}.", file.display()),
            Err(e) => format!("Cannot write {}: {e}", file.display()),
        });
    }

    /// Shows what the patch `path` would change in the main pane, and asks before
    /// applying it.
    fn preview_patch(&mut self, path: &str) {
        let file = self.wc_relative(path).display().to_string();
        match self.svn.patch(&file, self.patch_strip(), true) {
            Ok(output) => {
                self.main = if output.trim().is_empty() {
                    vec!["The patch changes nothing here.".to_string()]
                } else {
                    output.lines().map(str::to_string).collect()
                };
                self.main_scroll = 0;
                self.popup = Some(Popup::Confirm {
                    question: format!("Apply {file}? The main pane shows what it changes."),
                    action: Pending::Patch { file },
                });
            }
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    fn ask_revert(&mut self) {
        let paths = self.targets();
        if self.focus == Panel::Files && !paths.is_empty() {
            self.popup = Some(Popup::ConfirmRevert { paths });
        }
    }

    /// Opens the selected file in the editor; the main loop reloads when it exits.
    fn edit_selected(&mut self) {
        if self.focus != Panel::Files {
            return;
        }
        let Some(file) = self.selected_file() else {
            return;
        };
        let path = self.svn.dir().join(&file.path);
        if path.is_file() {
            self.external = Some(External::Edit { path });
        } else {
            self.message = Some(format!("{} is not a file to edit.", file.path));
        }
    }

    /// Opens the ignore popup with the selected file's name filled in.
    fn ask_ignore(&mut self) {
        if self.focus != Panel::Files {
            return;
        }
        let Some(file) = self.selected_file() else {
            return;
        };
        let path = std::path::Path::new(&file.path);
        let pattern = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let folder = match path.parent().map(|p| p.to_string_lossy().into_owned()) {
            Some(parent) if !parent.is_empty() => parent,
            _ => ".".to_string(),
        };
        self.popup = Some(Popup::Ignore { folder, pattern });
    }

    /// Opens the rename popup with the selected file's path filled in.
    fn ask_rename(&mut self) {
        if self.focus != Panel::Files {
            return;
        }
        if let Some(file) = self.selected_file() {
            self.popup = Some(Popup::Rename {
                from: file.path.clone(),
                to: file.path.clone(),
            });
        }
    }

    fn ask_resolve(&mut self) {
        if self.focus != Panel::Files {
            return;
        }
        match self.selected_file() {
            // svn's interactive resolver knows the ways out of a tree conflict.
            Some(file) if file.item == Item::TreeConflict => {
                self.external = Some(External::Interactive {
                    args: vec!["resolve".into(), "--".into(), file.path.clone()],
                })
            }
            Some(file) if file.item == Item::Conflicted => {
                self.popup = Some(Popup::Resolve {
                    path: file.path.clone(),
                })
            }
            Some(_) => self.message = Some("Only a conflicted file (C) can be resolved.".into()),
            None => {}
        }
    }

    /// Drops the stored log and reads the log from the server again, for revisions
    /// whose message or author was changed on the server after they were stored.
    fn read_log_again(&mut self) {
        self.end_search();
        self.log_filter.clear();
        if let Some(store) = &self.log_store
            && let Err(e) = store.clear()
        {
            self.message = Some(format!(
                "cannot delete the stored log {}: {e}",
                store.file().display()
            ));
            return;
        }
        self.log.clear();
        self.log_selected = 0;
        self.log_done = false;
        self.log_loading = None;
        self.load_log_page();
        self.show_selected();
    }

    fn run_pending(&mut self, action: Pending) {
        let result = match &action {
            Pending::UpdateTo { revision, path } => self.svn.update_to(*revision, path),
            Pending::Switch { url } => self.svn.switch(url),
            Pending::Update => self.svn.update(),
            Pending::MergeBranch { source } => self.svn.merge(source),
            Pending::SetDepth { path, depth } => self.svn.set_depth(path, *depth),
            Pending::Patch { file } => self.svn.patch(file, self.patch_strip(), false),
            Pending::DropStash { file } => {
                if let Err(e) = std::fs::remove_file(file) {
                    self.message = Some(format!("Cannot drop the stash: {e}"));
                }
                self.read_stashes();
                self.show_selected();
                return;
            }
            Pending::Undo {
                revision,
                source,
                target,
            } => self.svn.reverse_merge(*revision, source, target),
        };
        self.after_change(result);
    }

    /// The working-copy path the Log is about: `.`, or the open file when the working
    /// copy holds it.
    fn log_wc_path(&mut self) -> Option<String> {
        match &self.log_target {
            None => Some(".".to_string()),
            Some(target) => match &target.wc_path {
                Some(path) => Some(path.clone()),
                None => {
                    self.message = Some(format!("{} is not in this working copy.", target.label));
                    None
                }
            },
        }
    }

    /// Asks before bringing what the Log shows to the selected revision.
    fn ask_update_to(&mut self) {
        if self.focus != Panel::Log || self.log_paths.is_some() {
            return;
        }
        let Some(revision) = self.selected_log_entry().map(|e| e.revision) else {
            return;
        };
        let Some(path) = self.log_wc_path() else {
            return;
        };
        let what = if path == "." {
            "the working copy".to_string()
        } else {
            path.clone()
        };
        self.popup = Some(Popup::Confirm {
            question: format!("Update {what} to r{revision}?"),
            action: Pending::UpdateTo { revision, path },
        });
    }

    /// Asks before taking back the selected revision, or only the selected path of an
    /// open revision, as local changes.
    fn ask_undo(&mut self) {
        if self.focus != Panel::Log {
            return;
        }
        let pending = if self.log_paths.is_some() {
            let Some((revision, path, source)) = self.selected_change() else {
                return;
            };
            let Some(target) = self.wc_path_of(&path.path) else {
                self.message = Some(format!("{} is not in this working copy.", path.path));
                return;
            };
            Pending::Undo {
                revision,
                source,
                target,
            }
        } else {
            let Some(revision) = self.selected_log_entry().map(|e| e.revision) else {
                return;
            };
            let Some(source) = self.info.as_ref().map(|i| i.url.clone()) else {
                return;
            };
            Pending::Undo {
                revision,
                source,
                target: ".".to_string(),
            }
        };
        let Pending::Undo {
            revision, target, ..
        } = &pending
        else {
            return;
        };
        let what = if target == "." {
            "the working copy".to_string()
        } else {
            target.clone()
        };
        self.popup = Some(Popup::Confirm {
            question: format!("Take back the changes of r{revision} in {what}, as local changes?"),
            action: pending,
        });
    }

    /// Opens the reword popup with the selected revision's message filled in.
    fn ask_reword(&mut self) {
        if self.focus != Panel::Log || self.log_paths.is_some() {
            return;
        }
        if let Some(entry) = self.selected_log_entry() {
            self.popup = Some(Popup::Reword {
                revision: entry.revision,
                message: entry.message.clone(),
            });
        }
    }

    /// Saves the new message of `revision` on the server, then in every log shown or
    /// kept, the stored one included.
    fn reword(&mut self, revision: u64, message: String) {
        let Some(root) = self.info.as_ref().map(|i| i.root.clone()) else {
            return;
        };
        if let Err(e) = self.svn.set_log_message(revision, &message, &root) {
            self.message = Some(e.to_string());
            return;
        }
        let saved = [&mut self.saved_log, &mut self.saved_history];
        let logs =
            std::iter::once(&mut self.log).chain(saved.into_iter().flatten().map(|s| &mut s.log));
        for log in logs {
            for entry in log.iter_mut().filter(|e| e.revision == revision) {
                entry.message.clone_from(&message);
            }
        }
        // The working copy's own log: the one shown, or the one a history stands in for.
        let own = match (&self.log_target, &self.saved_history) {
            (None, _) => &self.log,
            (Some(_), Some(saved)) => &saved.log,
            (Some(_), None) => return self.show_selected(),
        };
        let changed: Vec<LogEntry> = own
            .iter()
            .filter(|e| e.revision == revision)
            .cloned()
            .collect();
        if let Some(store) = &self.log_store
            && let Err(e) = store.append(&changed)
        {
            self.message = Some(format!(
                "cannot store the log in {}: {e}",
                store.file().display()
            ));
        }
        self.show_selected();
    }

    fn cleanup(&mut self) {
        let result = self.svn.cleanup();
        self.after_change(result);
    }

    fn update(&mut self) {
        let result = self.svn.update();
        self.after_change(result);
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        self.message = None;
        if let Some(popup) = self.popup.take() {
            self.handle_popup_key(popup, key);
            return;
        }
        if self.filtering {
            self.handle_filter_key(key);
            return;
        }
        // Outside popups and filters every key goes through the keymap.
        let Some(key) = self.keymap.translate(key) else {
            return;
        };
        if key.code == KeyCode::Char('?') {
            self.popup = Some(Popup::Help);
            return;
        }
        if self.main_focused && self.handle_main_key(key) {
            return;
        }
        if self.focus == Panel::Branches && self.browsing && self.handle_browse_key(key) {
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('c') if control(key) => self.quit = true,
            KeyCode::Tab => self.focus(self.focus.next()),
            KeyCode::BackTab => self.focus(self.focus.previous()),
            KeyCode::Char('1') => self.focus(Panel::Info),
            KeyCode::Char('2') => self.focus(Panel::Files),
            KeyCode::Char('3') => self.focus(Panel::Branches),
            KeyCode::Char('4') => self.focus(Panel::Log),
            KeyCode::Char('5') => self.focus(Panel::Stash),
            KeyCode::Char('6') if self.show_commands => self.focus(Panel::Commands),
            KeyCode::Char(']') => self.cycle_branch_tab(true),
            KeyCode::Char('[') => self.cycle_branch_tab(false),
            KeyCode::Char('@') => self.toggle_commands(),
            KeyCode::Char('r') => self.reload(),
            KeyCode::Char('d') if control(key) => self.move_by(self.half_list(), true),
            KeyCode::Char('u') if control(key) => self.move_by(self.half_list(), false),
            KeyCode::Char('g') | KeyCode::Home => self.select(0),
            KeyCode::Char('G') | KeyCode::End => self.select(usize::MAX),
            KeyCode::Char(' ') if self.focus == Panel::Branches => self.ask_switch_branch(),
            KeyCode::Char(' ') if self.focus == Panel::Stash => self.unshelve(),
            KeyCode::Char('d') if self.focus == Panel::Stash => self.ask_drop_stash(),
            KeyCode::Char('s') => self.ask_stash(),
            KeyCode::Char(' ') if self.focus == Panel::Log && self.merge_source().is_some() => {
                self.toggle_log_mark()
            }
            KeyCode::Char('M') if self.focus == Panel::Log && self.log_paths.is_none() => {
                self.merge_selected_revisions()
            }
            KeyCode::Char('M') if self.focus == Panel::Branches => self.ask_merge_branch(),
            KeyCode::Char('n') => self.ask_new_copy(),
            KeyCode::Char('d') if self.focus == Panel::Branches => self.ask_delete_branch(),
            KeyCode::Char(' ') => self.toggle_mark(),
            KeyCode::Char('a') => self.on_targets(Svn::add),
            KeyCode::Char('A') => self.toggle_all_files(),
            KeyCode::Char('m') => self.ask_rename(),
            KeyCode::Char('i') => self.ask_ignore(),
            KeyCode::Char('p') => self.ask_properties(),
            KeyCode::Char('P') => self.ask_patch(true),
            KeyCode::Char('F') => self.ask_patch(false),
            KeyCode::Char('L') => self.open_history(),
            KeyCode::Char('b') => self.blame(),
            KeyCode::Char('W') => self.mark_base(),
            KeyCode::Char('U') => self.ask_update_to(),
            KeyCode::Char('t') => self.ask_undo(),
            KeyCode::Char('w') => self.ask_reword(),
            KeyCode::Char('e') => self.edit_selected(),
            KeyCode::Char('d') => self.on_targets(Svn::delete),
            KeyCode::Char('x') => self.ask_revert(),
            KeyCode::Char('u') => self.update(),
            KeyCode::Char('C') => self.cleanup(),
            KeyCode::Char('R') if self.focus == Panel::Log => self.read_log_again(),
            KeyCode::Char('R') if self.focus == Panel::Info => self.ask_relocate(),
            KeyCode::Char('R') => self.ask_resolve(),
            KeyCode::Char('c') => {
                let changelist = match self.focus {
                    Panel::Files => self.selected_changelist(),
                    _ => None,
                };
                self.popup = Some(Popup::Commit {
                    message: String::new(),
                    changelist,
                })
            }
            KeyCode::Char('v') => self.ask_changelist(),
            KeyCode::Char('K') => self.toggle_lock(),
            KeyCode::Char('D') => self.ask_depth(),
            KeyCode::Enter if self.focus == Panel::Info => self.open_switch(),
            KeyCode::Enter if self.focus == Panel::Branches => self.open_branch_log(),
            KeyCode::Enter if self.focus == Panel::Log && self.log_paths.is_none() => {
                self.open_paths()
            }
            KeyCode::Enter | KeyCode::Char('l') => self.main_focused = true,
            KeyCode::Char('/') => self.filtering = self.filter_mut().is_some(),
            KeyCode::Esc => self.escape(),
            KeyCode::Char('j') | KeyCode::Down => self.move_selection(true),
            KeyCode::Char('k') | KeyCode::Up => self.move_selection(false),
            KeyCode::PageDown => self.main_scroll = self.main_scroll.saturating_add(10),
            KeyCode::PageUp => self.main_scroll = self.main_scroll.saturating_sub(10),
            _ => {}
        }
    }

    /// Esc in a panel: clears its filter first, then closes what the Log has opened.
    fn escape(&mut self) {
        let filtered = self.filter_mut().is_some_and(|f| !f.is_empty())
            || (self.focus == Panel::Log && self.log_search.is_some() && self.log_paths.is_none());
        if filtered {
            return self.set_filter(String::new());
        }
        if self.focus != Panel::Log {
            return;
        }
        if self.log_paths.take().is_some() || self.diff_base.take().is_some() {
            self.show_selected();
        } else {
            self.end_history();
        }
    }

    /// The filter of the focused list; the working copy panel and a revision's
    /// changed paths have none.
    fn filter_mut(&mut self) -> Option<&mut String> {
        match self.focus {
            Panel::Files => Some(&mut self.files_filter),
            Panel::Log if self.log_paths.is_some() => None,
            Panel::Log => Some(&mut self.log_filter),
            Panel::Info | Panel::Branches | Panel::Stash | Panel::Commands => None,
        }
    }

    /// Filters the focused list by `text` and selects its first row.
    fn set_filter(&mut self, text: String) {
        let Some(filter) = self.filter_mut() else {
            return;
        };
        if *filter == text {
            return;
        }
        let cleared = text.is_empty();
        *filter = text;
        // Clearing the filter after a search goes back to where the log was.
        let back = self.focus == Panel::Log && self.end_search() && cleared;
        match self.focus {
            Panel::Files => self.file_selected = 0,
            Panel::Log if back => {}
            Panel::Log => self.log_selected = 0,
            Panel::Info | Panel::Branches | Panel::Stash | Panel::Commands => {}
        }
        self.show_selected();
    }

    fn handle_filter_key(&mut self, key: KeyEvent) {
        // The arrows pick a row of the filtered list without leaving the filter.
        match key.code {
            KeyCode::Down => return self.move_selection(true),
            KeyCode::Up => return self.move_selection(false),
            _ => {}
        }
        let mut text = self.filter_mut().cloned().unwrap_or_default();
        match key.code {
            KeyCode::Esc => {
                self.filtering = false;
                text.clear();
            }
            KeyCode::Enter => {
                self.filtering = false;
                if self.focus == Panel::Log && !text.trim().is_empty() {
                    self.set_filter(text.clone());
                    self.search_log(text);
                    return;
                }
            }
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Char(c) => text.push(c),
            _ => {}
        }
        self.set_filter(text);
    }

    /// Asks the server for every revision matching `text`; the results replace the
    /// Log until the filter changes.
    fn search_log(&mut self, text: String) {
        self.end_search();
        self.saved_log = Some(SavedLog {
            log: std::mem::take(&mut self.log),
            selected: self.log_selected,
            done: self.log_done,
        });
        self.log_search = Some(text);
        self.log_selected = 0;
        // The results come in one piece: there is no next page.
        self.log_done = true;
        self.read_log(LogRead::Search);
        self.show_selected();
    }

    /// Shows the log again that a search replaced. Returns whether a search ended.
    fn end_search(&mut self) -> bool {
        if self.log_search.take().is_none() {
            return false;
        }
        if matches!(self.log_loading, Some((LogRead::Search, _))) {
            self.log_loading = None;
        }
        if let Some(saved) = self.saved_log.take() {
            self.log = saved.log;
            self.log_selected = saved.selected;
            self.log_done = saved.done;
        }
        true
    }

    /// The keys of the focused main pane. Returns whether the key was one of them.
    fn handle_main_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc | KeyCode::Char('h') => self.main_focused = false,
            KeyCode::Char('j') | KeyCode::Down => self.scroll_main_by(1, true),
            KeyCode::Char('k') | KeyCode::Up => self.scroll_main_by(1, false),
            KeyCode::Char('g') | KeyCode::Home => self.main_scroll = 0,
            KeyCode::Char('G') | KeyCode::End => self.main_scroll = self.main_end(),
            KeyCode::Char('d') if control(key) => {
                self.scroll_main_by(half_page(self.areas.main.height), true)
            }
            KeyCode::Char('u') if control(key) => {
                self.scroll_main_by(half_page(self.areas.main.height), false)
            }
            _ => return false,
        }
        true
    }

    /// A click focuses the panel under the pointer and selects the row clicked; the
    /// wheel moves the list under the pointer or scrolls the main pane.
    pub fn handle_mouse(&mut self, mouse: MouseEvent) {
        if self.popup.is_some() || self.filtering {
            return;
        }
        let at = Position::new(mouse.column, mouse.row);
        let areas = self.areas;
        let panel = [
            (Panel::Info, areas.info),
            (Panel::Files, areas.files),
            (Panel::Branches, areas.branches),
            (Panel::Log, areas.log),
            (Panel::Stash, areas.stash),
            (Panel::Commands, areas.commands),
        ]
        .into_iter()
        .find(|(_, area)| area.contains(at));
        let on_main = areas.main.contains(at);
        match (mouse.kind, panel) {
            (MouseEventKind::Down(MouseButton::Left), Some((panel, area))) => {
                self.message = None;
                if self.focus != panel || self.main_focused {
                    self.focus(panel);
                }
                self.click_row(area, at.y);
            }
            (MouseEventKind::Down(MouseButton::Left), None) if on_main => {
                self.message = None;
                self.main_focused = true;
            }
            (MouseEventKind::ScrollDown | MouseEventKind::ScrollUp, Some((panel, _))) => {
                if self.focus != panel || self.main_focused {
                    self.focus(panel);
                }
                self.move_selection(mouse.kind == MouseEventKind::ScrollDown);
            }
            (MouseEventKind::ScrollDown, None) if on_main => self.scroll_main_by(WHEEL_LINES, true),
            (MouseEventKind::ScrollUp, None) if on_main => self.scroll_main_by(WHEEL_LINES, false),
            _ => {}
        }
    }

    /// Selects the row of the focused list drawn at screen row `y` of `area`.
    fn click_row(&mut self, area: Rect, y: u16) {
        let Some((selected, len)) = self.selection() else {
            return;
        };
        let top = area.y.saturating_add(1);
        if y < top || y >= top.saturating_add(inner_rows(area)) {
            return;
        }
        let row = list_offset(selected, inner_rows(area))
            .saturating_add(usize::from(y.saturating_sub(top)));
        if row < len {
            self.select(row);
        }
    }

    /// The keys of the focused panel with the keys in effect, for the status line.
    pub fn key_hints(&self) -> String {
        // Popups and filters take their keys as they are.
        if self.popup.is_some() || self.filtering {
            return self.key_help().to_string();
        }
        self.keymap.hints(self.key_help())
    }

    /// The keys of the focused panel, for the status line, with the default keys.
    pub fn key_help(&self) -> &'static str {
        match self.popup {
            Some(Popup::Changelist { .. }) => {
                return "Up/Down: select  type a new name  Enter: put into the changelist  Esc: cancel";
            }
            Some(Popup::Commit { .. }) => {
                return "Enter: commit  Alt-Enter: new line  Esc: cancel";
            }
            Some(Popup::ConfirmRevert { .. }) => return "y: revert  any other key: cancel",
            Some(Popup::Confirm { .. }) => return "y: yes  any other key: cancel",
            Some(Popup::NewCopy { .. }) => {
                return "Tab: next line  Space: HEAD or the Log's revision  Enter: create  Esc: cancel";
            }
            Some(Popup::Reword { .. }) => {
                return "Enter: save the message  Alt-Enter: new line  Esc: cancel";
            }
            Some(Popup::Rename { .. }) => return "Enter: rename or move  Esc: cancel",
            Some(Popup::Help) => return "any key: close",
            Some(Popup::Lock { .. }) => return "type a comment  Enter: lock  Esc: cancel",
            Some(Popup::Stash { .. }) => return "type a name  Enter: stash and revert  Esc: cancel",
            Some(Popup::Patch { write: true, .. }) => return "Enter: write the patch  Esc: cancel",
            Some(Popup::Patch { .. }) => return "Enter: show what it changes  Esc: cancel",
            Some(Popup::DeleteBranch { .. }) => return "Enter: delete the branch  Esc: cancel",
            Some(Popup::Relocate { .. }) => return "Enter: relocate  Esc: cancel",
            Some(Popup::Ignore { .. }) => return "Enter: add to svn:ignore  Esc: cancel",
            Some(Popup::Switch { .. }) => {
                return "Up/Down: select  type a path  Enter: switch  Tab: check out a URL  Esc: cancel";
            }
            Some(Popup::Properties {
                local: true,
                new_name: Some(_),
                ..
            }) => return "type the property name  Enter: edit its value  Esc: back",
            Some(Popup::Properties { local: true, .. }) => {
                return "j/k: select  e/Enter: edit in $EDITOR  a: add  d: delete  Esc: close";
            }
            Some(Popup::Properties { .. }) => return "j/k: select  Esc: close (read-only)",
            Some(Popup::Import { .. }) => {
                return "Tab: folder or log message  Enter: import  Esc: cancel";
            }
            Some(Popup::Depth { .. }) => {
                return "j/k: choose the depth  Enter: set it  Esc: cancel";
            }
            Some(Popup::Checkout { .. }) => {
                return "Tab: next line  Space: checkout or export, or the depth  Enter: run  Esc: cancel";
            }
            Some(Popup::Resolve { .. }) => {
                return "m: mine  t: theirs  r: resolved  e: edit  l: merge tool  Esc: cancel";
            }
            None => {}
        }
        if self.filtering && self.focus == Panel::Log {
            return "type to filter  Up/Down: select  Enter: search the server  Esc: clear";
        }
        if self.filtering {
            return "type to filter  Up/Down: select  Enter: keep the filter  Esc: clear";
        }
        if self.main_focused {
            return "j/k: scroll  PgUp/PgDn: page  Esc/h: back to the panel  q: quit";
        }
        match self.focus {
            Panel::Files => {
                "Space: mark  c: commit  a: add  d: delete  x: revert  e: edit  m: move  i: ignore  p: properties  v: changelist  K: lock/unlock  D: depth  s: stash  P/F: write/apply patch  L: history  b: blame  R: resolve  A: all files  /: filter"
            }
            Panel::Log if self.log_paths.is_some() => {
                "j/k: select  Enter/l: scroll the diff  L: history  b: blame  t: undo  Esc: back"
            }
            Panel::Log if self.merge_source().is_some() => {
                "j/k: select  Space: mark  M: merge  Enter: changed files  l: details  W: compare  Esc: back"
            }
            Panel::Log => {
                "j/k: select  Enter: changed files  l: details  W: compare  U: update to  t: undo  w: reword  R: read again"
            }
            Panel::Info => {
                "Enter: switch working copy  u: update  C: cleanup  R: relocate  Tab/1-6: panel  r: reload  ?: all keys"
            }
            Panel::Branches if self.browsing => {
                "[/]: tabs  Enter: open  Backspace/h: up  v: at the Log's revision  o: check out  I: import  p: properties"
            }
            Panel::Branches => {
                "[/]: tabs  j/k: select  Enter: log  Space: switch  M: merge  n: new  d: delete"
            }
            Panel::Stash => "j/k: select  Space: put back and drop  d: drop  s in Files: stash",
            Panel::Commands => "j/k: select  g/G: first/last  @: hide  Tab: panels  q: quit",
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyEvent;

    pub(crate) fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    impl App {
        fn add_log_page(&mut self, page: LogPage) {
            self.add_log_result(LogRead::Older, page);
        }
    }

    pub(crate) fn app() -> App {
        App::new(Svn::new("/nonexistent"))
    }

    #[test]
    fn tab_cycles_the_panels_both_ways() {
        let mut app = app();
        assert_eq!(app.focus, Panel::Files);
        app.handle_key(key(KeyCode::Tab));
        assert_eq!(app.focus, Panel::Branches);
        app.handle_key(key(KeyCode::Tab));
        assert_eq!(app.focus, Panel::Log);
        app.handle_key(key(KeyCode::Tab));
        assert_eq!(app.focus, Panel::Stash);
        app.handle_key(key(KeyCode::Tab));
        assert_eq!(app.focus, Panel::Info);
        app.handle_key(key(KeyCode::BackTab));
        assert_eq!(app.focus, Panel::Stash);
        app.handle_key(key(KeyCode::BackTab));
        assert_eq!(app.focus, Panel::Log);
        app.handle_key(key(KeyCode::BackTab));
        assert_eq!(app.focus, Panel::Branches);
    }

    #[test]
    fn the_branches_panel_cycles_through_three_tabs() {
        let mut app = app();
        app.focus = Panel::Branches;
        app.handle_key(key(KeyCode::Char(']')));
        assert_eq!((app.browsing, app.branch_tab), (false, BranchTab::Tags));
        app.handle_key(key(KeyCode::Char(']')));
        assert!(app.browsing);
        assert!(app.key_help().contains("Backspace/h: up"));
        // The keys of the branch tabs do nothing in the browser.
        app.handle_key(key(KeyCode::Char('n')));
        assert_eq!(app.popup, None);
        app.handle_key(key(KeyCode::Char(']')));
        assert_eq!((app.browsing, app.branch_tab), (false, BranchTab::Branches));
        app.handle_key(key(KeyCode::Char('[')));
        assert!(app.browsing);
        app.handle_key(key(KeyCode::Char('[')));
        assert_eq!((app.browsing, app.branch_tab), (false, BranchTab::Tags));
    }

    #[test]
    fn ctrl_d_pages_down_in_the_browser() {
        let mut app = app();
        app.focus = Panel::Branches;
        app.browsing = true;
        app.browse.entries = Ok(crate::browse::entries("a/\nb/\nc/\nd/\ne/\n"));
        app.areas.branches = Rect::new(0, 0, 30, 8);
        app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL));
        assert_eq!(app.browse.selected, 3);
    }

    #[test]
    fn an_import_makes_a_folder_named_like_the_local_one() {
        assert_eq!(import_name("/home/me/project/"), "project");
        assert_eq!(import_name(" project "), "project");
        assert_eq!(import_name("/"), "");
        assert_eq!(
            import_url("file:///r/trunk/", "/home/me/project"),
            "file:///r/trunk/project"
        );
    }

    #[test]
    fn the_editors_final_newline_is_dropped_only_when_the_value_had_none() {
        assert_eq!(edited_value("native", "native\n"), "native");
        assert_eq!(edited_value("", "me\n"), "me");
        assert_eq!(edited_value("*.o\n", "*.o\nbuild\n"), "*.o\nbuild\n");
        assert_eq!(edited_value("a", "a\n\n"), "a\n");
    }

    #[test]
    fn number_keys_pick_a_panel() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('1')));
        assert_eq!(app.focus, Panel::Info);
        app.handle_key(key(KeyCode::Char('3')));
        assert_eq!(app.focus, Panel::Branches);
        app.handle_key(key(KeyCode::Char('4')));
        assert_eq!(app.focus, Panel::Log);
        app.handle_key(key(KeyCode::Char('2')));
        assert_eq!(app.focus, Panel::Files);
    }

    fn files(app: &mut App) {
        app.files = ["a", "b", "c"]
            .iter()
            .map(|p| FileStatus::new(p.to_string(), Item::Unversioned))
            .collect();
    }

    #[test]
    fn j_and_k_move_within_the_files() {
        let mut app = app();
        files(&mut app);
        app.handle_key(key(KeyCode::Char('k')));
        assert_eq!(app.file_selected, 0);
        app.handle_key(key(KeyCode::Char('j')));
        app.handle_key(key(KeyCode::Down));
        app.handle_key(key(KeyCode::Down));
        assert_eq!(app.file_selected, 2);
        app.handle_key(key(KeyCode::Up));
        assert_eq!(app.selected_file().map(|f| f.path.as_str()), Some("b"));
    }

    #[test]
    fn page_keys_scroll_the_main_pane() {
        let mut app = app();
        app.handle_key(key(KeyCode::PageDown));
        assert_eq!(app.main_scroll, 10);
        app.handle_key(key(KeyCode::PageUp));
        app.handle_key(key(KeyCode::PageUp));
        assert_eq!(app.main_scroll, 0);
    }

    fn entry(revision: u64) -> LogEntry {
        LogEntry {
            revision,
            author: "alice".into(),
            date: "2026-12-12T13:41:45.991512Z".into(),
            message: format!("Change {revision}\n\nbody"),
            paths: vec![crate::svn::ChangedPath {
                action: "M".into(),
                path: "/trunk/a.txt".into(),
            }],
        }
    }

    #[test]
    fn a_short_page_ends_the_log() {
        let mut app = app();
        app.add_log_page(Ok((1..=3).rev().map(entry).collect()));
        assert!(app.log_done);
        let mut app = super::tests::app();
        app.add_log_page(Ok((1..=LOG_PAGE as u64).rev().map(entry).collect()));
        assert!(!app.log_done);
    }

    #[test]
    fn the_main_pane_shows_the_selected_revision() {
        let mut app = app();
        app.focus = Panel::Log;
        app.add_log_page(Ok(vec![entry(5), entry(4)]));
        app.handle_key(key(KeyCode::Char('j')));
        assert_eq!(app.main[0], "r4 | alice | 2026-12-12T13:41:45.991512Z");
        assert!(app.main.contains(&"Change 4".to_string()));
        assert!(app.main.contains(&"  M /trunk/a.txt".to_string()));
    }

    #[test]
    fn a_failed_page_shows_the_error_and_stops_paging() {
        let mut app = app();
        app.add_log_page(Err(SvnError::Failed {
            args: vec!["log".into()],
            stderr: "svn: E170013: no server".into(),
        }));
        assert!(app.log_done);
        assert_eq!(app.message.as_deref(), Some("svn: E170013: no server"));
        assert_eq!(app.external, None);
    }

    #[test]
    fn space_toggles_the_mark_of_the_selected_file() {
        let mut app = app();
        files(&mut app);
        app.handle_key(key(KeyCode::Char(' ')));
        app.handle_key(key(KeyCode::Char('j')));
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(app.marks.iter().collect::<Vec<_>>(), vec!["a", "b"]);
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(app.marks.iter().collect::<Vec<_>>(), vec!["a"]);
    }

    #[test]
    fn the_commit_popup_takes_a_multi_line_message() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('c')));
        for c in "Fix it".chars() {
            app.handle_key(key(KeyCode::Char(c)));
        }
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT));
        app.handle_key(key(KeyCode::Char('q')));
        app.handle_key(key(KeyCode::Backspace));
        app.handle_key(key(KeyCode::Char('x')));
        assert!(!app.quit);
        assert_eq!(
            app.popup,
            Some(Popup::Commit {
                message: "Fix it\nx".into(),
                changelist: None,
            })
        );
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.popup, None);
    }

    #[test]
    fn an_empty_message_is_refused() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('c')));
        app.handle_key(key(KeyCode::Char(' ')));
        app.handle_key(key(KeyCode::Enter));
        assert!(app.popup.is_some());
        assert_eq!(app.message.as_deref(), Some("Type a commit message first."));
    }

    #[test]
    fn revert_asks_first_for_the_marked_files() {
        let mut app = app();
        files(&mut app);
        app.marks.insert("b".into());
        app.marks.insert("c".into());
        app.handle_key(key(KeyCode::Char('x')));
        assert_eq!(
            app.popup,
            Some(Popup::ConfirmRevert {
                paths: vec!["b".into(), "c".into()]
            })
        );
        app.handle_key(key(KeyCode::Char('n')));
        assert_eq!(app.popup, None);
    }

    #[test]
    fn without_marks_the_selected_file_is_the_target() {
        let mut app = app();
        files(&mut app);
        app.handle_key(key(KeyCode::Char('j')));
        assert_eq!(app.targets(), vec!["b".to_string()]);
    }

    #[test]
    fn resolve_opens_only_on_a_conflicted_file() {
        let mut app = app();
        files(&mut app);
        app.handle_key(key(KeyCode::Char('R')));
        assert_eq!(app.popup, None);
        assert!(app.message.is_some());
        app.files[0].item = Item::Conflicted;
        app.handle_key(key(KeyCode::Char('R')));
        assert_eq!(app.popup, Some(Popup::Resolve { path: "a".into() }));
    }

    #[test]
    fn e_in_the_resolve_menu_opens_the_editor() {
        let mut app = app();
        app.popup = Some(Popup::Resolve { path: "a".into() });
        app.handle_key(key(KeyCode::Char('z')));
        assert!(app.popup.is_some());
        app.handle_key(key(KeyCode::Char('e')));
        assert_eq!(app.popup, None);
        assert_eq!(
            app.external,
            Some(External::Edit {
                path: std::path::Path::new("/nonexistent").join("a")
            })
        );
    }

    #[test]
    fn the_editor_comes_from_editor_then_visual_then_vi() {
        assert_eq!(
            editor_command(Some("code -w".into()), Some("vim".into())),
            vec!["code", "-w"]
        );
        assert_eq!(
            editor_command(Some(" ".into()), Some("vim".into())),
            vec!["vim"]
        );
        assert_eq!(editor_command(None, None), vec!["vi"]);
    }

    fn auth_error(args: &[&str]) -> SvnError {
        SvnError::Failed {
            args: args.iter().map(|a| a.to_string()).collect(),
            stderr: "svn: E215004: No more credentials or we tried too many times.".into(),
        }
    }

    #[test]
    fn a_change_that_needs_a_login_is_run_again_interactively() {
        let mut app = app();
        app.after_change::<String>(Err(auth_error(&["commit", "-m", "msg", "--", "a"])));
        assert_eq!(
            app.external,
            Some(External::Interactive {
                args: vec![
                    "commit".into(),
                    "-m".into(),
                    "msg".into(),
                    "--".into(),
                    "a".into()
                ]
            })
        );
    }

    #[test]
    fn a_log_that_needs_a_login_stores_it_with_svn_info() {
        let mut app = app();
        app.info = Some(Info {
            url: "https://svn.example/trunk".into(),
            relative_url: "^/trunk".into(),
            root: "https://svn.example".into(),
            uuid: "1280617a-0d77-4d1c-9834-544e47f3f0e5".into(),
            revision: 1,
        });
        app.add_log_page(Err(auth_error(&["log"])));
        assert_eq!(
            app.external,
            Some(External::Interactive {
                args: vec!["info".into(), "https://svn.example/trunk".into()]
            })
        );
        assert_eq!(app.message, None);
    }

    #[test]
    fn enter_focuses_the_main_pane_and_esc_goes_back() {
        let mut app = app();
        files(&mut app);
        app.handle_key(key(KeyCode::Enter));
        assert!(app.main_focused);
        app.handle_key(key(KeyCode::Char('j')));
        app.handle_key(key(KeyCode::Char('j')));
        app.handle_key(key(KeyCode::Down));
        app.handle_key(key(KeyCode::Up));
        assert_eq!(app.main_scroll, 2);
        assert_eq!(app.file_selected, 0);
        app.handle_key(key(KeyCode::Esc));
        assert!(!app.main_focused);
        app.handle_key(key(KeyCode::Char('l')));
        assert!(app.main_focused);
        app.handle_key(key(KeyCode::Char('h')));
        assert!(!app.main_focused);
        app.handle_key(key(KeyCode::Char('j')));
        assert_eq!(app.file_selected, 1);
    }

    #[test]
    fn switching_panels_leaves_the_main_pane() {
        let mut app = app();
        app.handle_key(key(KeyCode::Enter));
        app.handle_key(key(KeyCode::Tab));
        assert!(!app.main_focused);
        assert_eq!(app.focus, Panel::Branches);
    }

    fn many_files(app: &mut App, count: usize) {
        app.files = (0..count)
            .map(|i| FileStatus::new(format!("f{i}"), Item::Unversioned))
            .collect();
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    #[test]
    fn g_and_shift_g_jump_to_the_ends_of_a_list() {
        let mut app = app();
        many_files(&mut app, 30);
        app.handle_key(key(KeyCode::Char('G')));
        assert_eq!(app.file_selected, 29);
        app.handle_key(key(KeyCode::Char('g')));
        assert_eq!(app.file_selected, 0);
        app.handle_key(key(KeyCode::End));
        assert_eq!(app.file_selected, 29);
        app.handle_key(key(KeyCode::Home));
        assert_eq!(app.file_selected, 0);
    }

    #[test]
    fn ctrl_d_and_ctrl_u_move_half_the_list() {
        let mut app = app();
        many_files(&mut app, 30);
        app.areas = crate::ui::layout(ratatui::layout::Rect::new(0, 0, 100, 30), true);
        // The Files panel is 8 rows high: 6 inside the border, half of it 3.
        app.handle_key(ctrl('d'));
        assert_eq!(app.file_selected, 3);
        app.handle_key(ctrl('d'));
        app.handle_key(ctrl('u'));
        assert_eq!(app.file_selected, 3);
        assert!(app.marks.is_empty());
        assert!(!app.quit);
    }

    #[test]
    fn half_a_page_is_at_least_one_row() {
        let mut app = app();
        many_files(&mut app, 3);
        app.handle_key(ctrl('d'));
        assert_eq!(app.file_selected, 1);
    }

    #[test]
    fn the_focused_main_pane_jumps_too() {
        let mut app = app();
        app.areas = crate::ui::layout(ratatui::layout::Rect::new(0, 0, 100, 30), true);
        app.main = (0..100).map(|i| i.to_string()).collect();
        app.main_focused = true;
        app.handle_key(key(KeyCode::Char('G')));
        // 20 rows high, 18 inside the border: the last line is at the bottom.
        assert_eq!(app.main_scroll, 82);
        app.handle_key(key(KeyCode::Char('g')));
        assert_eq!(app.main_scroll, 0);
        app.handle_key(ctrl('d'));
        assert_eq!(app.main_scroll, 9);
        app.handle_key(ctrl('u'));
        assert_eq!(app.main_scroll, 0);
        app.handle_key(key(KeyCode::End));
        app.handle_key(key(KeyCode::Home));
        assert_eq!(app.main_scroll, 0);
    }

    #[test]
    fn shift_g_in_the_log_reads_the_next_page() {
        let mut app = app();
        app.focus = Panel::Log;
        app.info = Some(Info {
            url: "file:///nonexistent".into(),
            relative_url: "^/".into(),
            root: "file:///nonexistent".into(),
            uuid: "1280617a-0d77-4d1c-9834-544e47f3f0e5".into(),
            revision: 1,
        });
        app.add_log_page(Ok((1..=LOG_PAGE as u64).rev().map(entry).collect()));
        app.handle_key(key(KeyCode::Char('G')));
        assert_eq!(app.log_selected, LOG_PAGE as usize - 1);
        assert!(app.log_is_loading());
    }

    fn type_text(app: &mut App, text: &str) {
        for c in text.chars() {
            app.handle_key(key(KeyCode::Char(c)));
        }
    }

    #[test]
    fn slash_filters_the_files_by_path_ignoring_case() {
        let mut app = app();
        app.files = ["src/Main.rs", "README.md", "src/lib.rs"]
            .iter()
            .map(|p| FileStatus::new(p.to_string(), Item::Modified))
            .collect();
        app.handle_key(key(KeyCode::Char('/')));
        assert!(app.filtering);
        type_text(&mut app, "SRC/jq");
        app.handle_key(key(KeyCode::Backspace));
        app.handle_key(key(KeyCode::Backspace));
        assert_eq!(app.files_filter, "SRC/");
        assert!(!app.quit);
        assert_eq!(app.file_rows(), vec![FileRow::File(0), FileRow::File(2)]);
        app.handle_key(key(KeyCode::Enter));
        assert!(!app.filtering);
        app.handle_key(key(KeyCode::Char('j')));
        assert_eq!(
            app.selected_file().map(|f| f.path.as_str()),
            Some("src/lib.rs")
        );
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(app.targets(), vec!["src/lib.rs".to_string()]);
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.files_filter, "");
        assert_eq!(app.file_rows().len(), 3);
        assert_eq!(app.file_selected, 0);
    }

    #[test]
    fn the_arrows_select_while_the_filter_is_typed() {
        let mut app = app();
        app.focus = Panel::Log;
        app.add_log_page(Ok(vec![entry(12), entry(11), entry(2)]));
        app.handle_key(key(KeyCode::Char('/')));
        type_text(&mut app, "r1");
        app.handle_key(key(KeyCode::Down));
        assert!(app.filtering);
        assert_eq!(app.log_filter, "r1");
        assert_eq!(app.selected_log_entry().map(|e| e.revision), Some(11));
        app.handle_key(key(KeyCode::Up));
        assert_eq!(app.selected_log_entry().map(|e| e.revision), Some(12));
    }

    #[test]
    fn esc_while_typing_clears_the_filter() {
        let mut app = app();
        files(&mut app);
        app.handle_key(key(KeyCode::Char('/')));
        type_text(&mut app, "b");
        assert_eq!(app.file_rows(), vec![FileRow::File(1)]);
        app.handle_key(key(KeyCode::Esc));
        assert!(!app.filtering);
        assert_eq!(app.file_rows().len(), 3);
    }

    #[test]
    fn the_log_filter_matches_message_author_and_revision() {
        let mut app = app();
        app.focus = Panel::Log;
        let mut bob = entry(12);
        bob.author = "Bob".into();
        bob.message = "Fix the parser".into();
        app.add_log_page(Ok(vec![entry(30), bob, entry(7)]));
        app.handle_key(key(KeyCode::Char('/')));
        type_text(&mut app, "bob");
        assert_eq!(app.visible_log(), vec![1]);
        assert_eq!(app.selected_log_entry().map(|e| e.revision), Some(12));
        assert_eq!(
            app.main.first().map(String::as_str),
            Some("r12 | Bob | 2026-12-12T13:41:45.991512Z")
        );
        app.set_filter("PARSER".into());
        assert_eq!(app.visible_log(), vec![1]);
        app.set_filter("r7".into());
        assert_eq!(app.visible_log(), vec![2]);
        app.set_filter("change".into());
        assert_eq!(app.visible_log(), vec![0, 2]);
    }

    #[test]
    fn esc_in_the_main_pane_goes_back_before_clearing_the_filter() {
        let mut app = app();
        files(&mut app);
        app.files_filter = "a".into();
        app.handle_key(key(KeyCode::Enter));
        app.handle_key(key(KeyCode::Esc));
        assert!(!app.main_focused);
        assert_eq!(app.files_filter, "a");
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.files_filter, "");
    }

    #[test]
    fn the_working_copy_panel_has_no_filter() {
        let mut app = app();
        app.focus = Panel::Info;
        app.handle_key(key(KeyCode::Char('/')));
        assert!(!app.filtering);
    }

    #[test]
    fn a_file_is_read_once_until_the_next_reload() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("new.txt"), "first\n").unwrap();
        let mut app = App::new(Svn::new(dir.path()));
        app.files = vec![FileStatus::new("new.txt", Item::Unversioned)];
        app.show_selected();
        assert_eq!(app.main, vec!["first"]);
        std::fs::write(dir.path().join("new.txt"), "second\n").unwrap();
        app.show_selected();
        assert_eq!(app.main, vec!["first"]);
        app.reload();
        app.files = vec![FileStatus::new("new.txt", Item::Unversioned)];
        app.show_selected();
        assert_eq!(app.main, vec!["second"]);
    }

    #[test]
    fn a_failed_diff_is_not_kept() {
        let mut app = app();
        app.files = vec![FileStatus::new("a.txt", Item::Modified)];
        app.show_selected();
        assert!(app.message.is_some());
        assert!(app.file_views.is_empty());
    }

    fn trunk() -> Info {
        Info {
            url: "file:///nonexistent/trunk".into(),
            relative_url: "^/trunk".into(),
            root: "file:///nonexistent".into(),
            uuid: "1280617a-0d77-4d1c-9834-544e47f3f0e5".into(),
            revision: 1,
        }
    }

    fn revisions(log: &[LogEntry]) -> Vec<u64> {
        log.iter().map(|e| e.revision).collect()
    }

    fn reading(app: &App) -> Option<LogRead> {
        app.log_loading.as_ref().map(|(read, _)| *read)
    }

    #[test]
    fn a_stored_log_shows_at_once_and_only_newer_revisions_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let store = LogStore::open(dir.path(), &trunk().uuid, "^/trunk").unwrap();
        store.append(&[entry(5), entry(4)]).unwrap();
        let mut app = app();
        app.cache_dir = Some(dir.path().to_path_buf());
        app.info = Some(trunk());
        app.reload();
        assert_eq!(revisions(&app.log), vec![5, 4]);
        assert_eq!(reading(&app), Some(LogRead::Newer { since: 5 }));
        app.focus = Panel::Log;
        app.handle_key(key(KeyCode::Char('j')));
        app.add_log_result(LogRead::Newer { since: 5 }, Ok(vec![entry(7), entry(6)]));
        assert_eq!(revisions(&app.log), vec![7, 6, 5, 4]);
        assert_eq!(app.selected_log_entry().map(|e| e.revision), Some(4));
        assert_eq!(revisions(&store.read().unwrap()), vec![7, 6, 5, 4]);
    }

    #[test]
    fn pages_read_from_the_server_are_stored() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app();
        app.cache_dir = Some(dir.path().to_path_buf());
        app.info = Some(trunk());
        app.reload();
        assert_eq!(reading(&app), Some(LogRead::Older));
        app.add_log_page(Ok(vec![entry(3), entry(1)]));
        let store = LogStore::open(dir.path(), &trunk().uuid, "^/trunk").unwrap();
        assert_eq!(revisions(&store.read().unwrap()), vec![3, 1]);
    }

    #[test]
    fn without_a_cache_folder_nothing_is_stored() {
        let mut app = app();
        app.info = Some(trunk());
        app.reload();
        assert_eq!(app.log_store, None);
        assert_eq!(reading(&app), Some(LogRead::Older));
    }

    #[test]
    fn a_store_that_cannot_be_written_only_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("file");
        std::fs::write(&blocker, "").unwrap();
        let mut app = app();
        app.cache_dir = Some(blocker);
        app.info = Some(trunk());
        app.reload();
        app.add_log_page(Ok(vec![entry(2)]));
        assert_eq!(revisions(&app.log), vec![2]);
        assert!(
            app.message
                .as_deref()
                .is_some_and(|m| m.starts_with("cannot store the log in"))
        );
    }

    #[test]
    fn a_failed_newer_read_keeps_paging_the_stored_log() {
        let mut app = app();
        app.add_log_result(
            LogRead::Newer { since: 5 },
            Err(SvnError::Failed {
                args: vec!["log".into()],
                stderr: "svn: E170013: no server".into(),
            }),
        );
        assert!(!app.log_done);
        assert_eq!(app.message.as_deref(), Some("svn: E170013: no server"));
    }

    #[test]
    fn shift_r_in_the_log_drops_the_stored_log_and_reads_it_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = LogStore::open(dir.path(), &trunk().uuid, "^/trunk").unwrap();
        store.append(&[entry(5), entry(4)]).unwrap();
        let mut app = app();
        app.cache_dir = Some(dir.path().to_path_buf());
        app.info = Some(trunk());
        app.reload();
        app.focus = Panel::Log;
        app.handle_key(key(KeyCode::Char('R')));
        assert_eq!(app.popup, None);
        assert!(app.log.is_empty());
        assert!(!store.file().exists());
        assert_eq!(reading(&app), Some(LogRead::Older));
    }

    #[test]
    fn enter_in_the_log_filter_searches_the_server_and_esc_comes_back() {
        let mut app = app();
        app.info = Some(trunk());
        app.focus = Panel::Log;
        app.add_log_page(Ok((1..=LOG_PAGE as u64).rev().map(entry).collect()));
        app.handle_key(key(KeyCode::Char('j')));
        app.handle_key(key(KeyCode::Char('/')));
        type_text(&mut app, "needle");
        assert!(app.visible_log().is_empty());
        app.handle_key(key(KeyCode::Enter));
        assert!(!app.filtering);
        assert_eq!(app.log_search.as_deref(), Some("needle"));
        assert_eq!(reading(&app), Some(LogRead::Search));
        assert!(app.log.is_empty());
        app.add_log_result(LogRead::Search, Ok(vec![entry(1000), entry(3)]));
        assert_eq!(app.visible_log(), vec![0, 1]);
        assert_eq!(app.selected_log_entry().map(|e| e.revision), Some(1000));
        app.handle_key(key(KeyCode::Char('G')));
        assert_eq!(app.log_selected, 1);
        assert!(app.log_done);
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.log_search, None);
        assert_eq!(app.log_filter, "");
        assert_eq!(app.log.len(), LOG_PAGE as usize);
        // The selection as it was when the search started; typing had reset it.
        assert_eq!(app.log_selected, 0);
        assert!(!app.log_done);
    }

    #[test]
    fn search_results_are_not_stored() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app();
        app.cache_dir = Some(dir.path().to_path_buf());
        app.info = Some(trunk());
        app.reload();
        app.focus = Panel::Log;
        app.log_filter = "x".into();
        app.search_log("x".into());
        app.add_log_result(LogRead::Search, Ok(vec![entry(9)]));
        let store = LogStore::open(dir.path(), &trunk().uuid, "^/trunk").unwrap();
        assert!(store.read().unwrap().is_empty());
    }

    #[test]
    fn enter_in_the_files_filter_does_not_search() {
        let mut app = app();
        files(&mut app);
        app.handle_key(key(KeyCode::Char('/')));
        type_text(&mut app, "a");
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.log_search, None);
        assert_eq!(app.files_filter, "a");
    }

    #[test]
    fn a_new_filter_or_a_reload_ends_the_search() {
        let mut app = app();
        app.focus = Panel::Log;
        app.add_log_page(Ok(vec![entry(2), entry(1)]));
        app.log_filter = "x".into();
        app.search_log("x".into());
        app.handle_key(key(KeyCode::Char('/')));
        type_text(&mut app, "y");
        assert_eq!(app.log_search, None);
        assert_eq!(app.log.len(), 2);
        app.search_log("xy".into());
        app.reload();
        assert_eq!(app.log_search, None);
    }

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn click(column: u16, row: u16) -> MouseEvent {
        mouse(MouseEventKind::Down(MouseButton::Left), column, row)
    }

    fn screen(app: &mut App) {
        app.areas = crate::ui::layout(Rect::new(0, 0, 100, 30), true);
    }

    #[test]
    fn a_click_focuses_a_panel_and_selects_the_row() {
        let mut app = app();
        screen(&mut app);
        files(&mut app);
        app.add_log_page(Ok(vec![entry(3), entry(2), entry(1)]));
        // The Files panel starts at row 4; its first file is drawn on row 5.
        app.handle_mouse(click(3, 7));
        assert_eq!(app.focus, Panel::Files);
        assert_eq!(app.file_selected, 2);
        // A click on the border or below the last row changes nothing.
        app.handle_mouse(click(3, 4));
        app.handle_mouse(click(3, 9));
        assert_eq!(app.file_selected, 2);
        // The Log panel starts at row 16; its third revision is drawn on row 19.
        app.handle_mouse(click(3, 19));
        assert_eq!(app.focus, Panel::Log);
        assert_eq!(app.selected_log_entry().map(|e| e.revision), Some(1));
        app.handle_mouse(click(3, 1));
        assert_eq!(app.focus, Panel::Info);
        app.handle_mouse(click(50, 10));
        assert!(app.main_focused);
        app.handle_mouse(click(99, 29));
        assert!(app.main_focused);
    }

    #[test]
    fn a_click_counts_rows_from_the_scrolled_list() {
        let mut app = app();
        screen(&mut app);
        many_files(&mut app, 30);
        app.handle_key(key(KeyCode::Char('G')));
        // 6 rows shown, the last one selected: the list shows f24 to f29.
        assert_eq!(
            list_offset(app.file_selected, inner_rows(app.areas.files)),
            24
        );
        app.handle_mouse(click(3, 5));
        assert_eq!(app.file_selected, 24);
    }

    #[test]
    fn the_wheel_moves_the_list_or_scrolls_the_main_pane() {
        let mut app = app();
        screen(&mut app);
        files(&mut app);
        app.add_log_page(Ok(vec![entry(3), entry(2), entry(1)]));
        app.handle_mouse(mouse(MouseEventKind::ScrollDown, 3, 6));
        assert_eq!(app.file_selected, 1);
        app.handle_mouse(mouse(MouseEventKind::ScrollDown, 3, 20));
        assert_eq!(app.focus, Panel::Log);
        assert_eq!(app.log_selected, 1);
        app.handle_mouse(mouse(MouseEventKind::ScrollUp, 3, 20));
        assert_eq!(app.log_selected, 0);
        app.handle_mouse(mouse(MouseEventKind::ScrollDown, 50, 10));
        app.handle_mouse(mouse(MouseEventKind::ScrollDown, 50, 10));
        app.handle_mouse(mouse(MouseEventKind::ScrollUp, 50, 10));
        assert_eq!(app.main_scroll, 3);
        assert!(!app.main_focused);
    }

    #[test]
    fn the_mouse_does_nothing_over_a_popup_or_while_typing_a_filter() {
        let mut app = app();
        screen(&mut app);
        files(&mut app);
        app.popup = Some(Popup::Resolve { path: "a".into() });
        app.handle_mouse(click(3, 1));
        assert_eq!(app.focus, Panel::Files);
        app.popup = None;
        app.filtering = true;
        app.handle_mouse(click(3, 1));
        assert_eq!(app.focus, Panel::Files);
    }

    #[test]
    fn four_focuses_the_command_log_and_at_hides_it() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('6')));
        assert_eq!(app.focus, Panel::Commands);
        app.handle_key(key(KeyCode::Tab));
        assert_eq!(app.focus, Panel::Info);
        app.focus = Panel::Commands;
        app.handle_key(key(KeyCode::Char('@')));
        assert!(!app.show_commands);
        assert_eq!(app.focus, Panel::Files);
        app.handle_key(key(KeyCode::Char('6')));
        assert_eq!(app.focus, Panel::Files);
        app.handle_key(key(KeyCode::Char('@')));
        assert!(app.show_commands);
    }

    #[test]
    fn the_command_log_follows_new_lines_unless_scrolled_back() {
        let mut app = app();
        let journal = app.svn.journal().clone();
        for i in 0..5 {
            journal.push(format!("line {i}"));
        }
        assert!(app.follow_journal());
        assert!(!app.follow_journal());
        assert_eq!(app.command_selected, 4);
        app.handle_key(key(KeyCode::Char('6')));
        assert_eq!(app.main, ["line 4"]);
        app.handle_key(key(KeyCode::Char('k')));
        assert_eq!(app.main, ["line 3"]);
        journal.push("line 5");
        assert!(app.tick());
        assert_eq!(app.command_selected, 3);
        app.handle_key(key(KeyCode::Char('G')));
        journal.push("line 6");
        app.follow_journal();
        assert_eq!(app.command_selected, 6);
        app.handle_key(key(KeyCode::Char('/')));
        assert!(!app.filtering);
    }

    #[test]
    fn a_click_or_the_wheel_on_the_command_log_focuses_it() {
        let mut app = app();
        screen(&mut app);
        let journal = app.svn.journal().clone();
        for i in 0..3 {
            journal.push(format!("line {i}"));
        }
        app.follow_journal();
        // The command log starts at row 20; its first line is drawn on row 21.
        app.handle_mouse(click(50, 21));
        assert_eq!(app.focus, Panel::Commands);
        assert_eq!(app.command_selected, 0);
        app.handle_mouse(mouse(MouseEventKind::ScrollDown, 50, 22));
        assert_eq!(app.command_selected, 1);
        app.show_commands = false;
        app.areas = crate::ui::layout(Rect::new(0, 0, 100, 30), false);
        app.handle_mouse(click(50, 21));
        assert!(app.main_focused);
    }

    #[test]
    fn welcome_names_the_version_and_the_cache_folder() {
        let mut app = app();
        app.cache_dir = Some("/tmp/c/lazysvn".into());
        let config = tempfile::tempdir().unwrap();
        std::fs::write(config.path().join("config.toml"), "[nope]\n").unwrap();
        app.config_dir = Some(config.path().to_path_buf());
        app.load_config();
        app.welcome();
        let lines = app.command_lines();
        assert!(lines.contains(&format!(
            "Settings: {}",
            config.path().join("config.toml").display()
        )));
        assert!(
            lines.contains(
                &"  ! config.toml: unknown setting nope (known: keys, theme)".to_string()
            )
        );
        assert!(lines.contains(&format!("lazysvn {}", env!("CARGO_PKG_VERSION"))));
        assert!(lines.contains(&"Cache folder: /tmp/c/lazysvn".to_string()));
        assert_eq!(app.command_selected, lines.len() - 1);
    }

    #[test]
    fn enter_on_the_working_copy_opens_the_switch_popup_without_gone_entries() {
        let state = tempfile::tempdir().unwrap();
        let wc = state.path().join("wc");
        std::fs::create_dir_all(wc.join(".svn")).unwrap();
        let gone = state.path().join("gone");
        let recent = Recent::new(state.path());
        recent.write(&[gone, wc.clone()]).unwrap();
        let mut app = app();
        app.state_dir = Some(state.path().to_path_buf());
        app.handle_key(key(KeyCode::Char('1')));
        app.handle_key(key(KeyCode::Enter));
        assert!(!app.main_focused);
        assert_eq!(
            app.popup,
            Some(Popup::Switch {
                entries: vec![wc.clone()],
                selected: 0,
                path: String::new()
            })
        );
        assert_eq!(recent.read(), vec![wc]);
        app.handle_key(key(KeyCode::Down));
        app.handle_key(key(KeyCode::Char('q')));
        app.handle_key(key(KeyCode::Char('x')));
        app.handle_key(key(KeyCode::Backspace));
        assert!(!app.quit);
        assert!(matches!(&app.popup, Some(Popup::Switch { selected: 0, path, .. }) if path == "q"));
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.popup, None);
    }

    #[test]
    fn switching_to_a_folder_that_is_no_working_copy_keeps_the_current_one() {
        let mut app = app();
        app.popup = Some(Popup::Switch {
            entries: Vec::new(),
            selected: 0,
            path: String::new(),
        });
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(
            app.message.as_deref(),
            Some("Type the path of a working copy.")
        );
        assert!(app.popup.is_some());
        for c in "/nonexistent/wc".chars() {
            app.handle_key(key(KeyCode::Char(c)));
        }
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.popup, None);
        assert_eq!(
            app.message.as_deref(),
            Some("/nonexistent/wc is not a folder.")
        );
        assert_eq!(app.svn.dir(), std::path::Path::new("/nonexistent"));
    }

    #[test]
    fn the_working_copy_is_remembered_in_the_state_folder() {
        let state = tempfile::tempdir().unwrap();
        let mut app = app();
        app.remember_working_copy();
        app.state_dir = Some(state.path().join("lazysvn"));
        app.remember_working_copy();
        let recent = Recent::new(&state.path().join("lazysvn"));
        assert_eq!(
            recent.read(),
            vec![std::path::PathBuf::from("/nonexistent")]
        );
        assert_eq!(app.message, None);
    }

    #[test]
    fn shift_a_in_the_files_switches_to_every_file_and_back() {
        let mut app = app();
        files(&mut app);
        app.file_selected = 2;
        app.handle_key(key(KeyCode::Char('A')));
        assert!(app.all_files);
        assert_eq!(app.file_selected, 0);
        app.handle_key(key(KeyCode::Char('A')));
        assert!(!app.all_files);
        app.handle_key(key(KeyCode::Char('4')));
        app.handle_key(key(KeyCode::Char('A')));
        assert!(!app.all_files);
    }

    #[test]
    fn m_opens_the_rename_popup_with_the_path_filled_in() {
        let mut app = app();
        files(&mut app);
        app.handle_key(key(KeyCode::Char('j')));
        app.handle_key(key(KeyCode::Char('m')));
        assert_eq!(
            app.popup,
            Some(Popup::Rename {
                from: "b".into(),
                to: "b".into()
            })
        );
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.message.as_deref(), Some("Type a new path first."));
        app.handle_key(key(KeyCode::Backspace));
        app.handle_key(key(KeyCode::Char('q')));
        assert!(!app.quit);
        assert!(matches!(&app.popup, Some(Popup::Rename { to, .. }) if to == "q"));
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.popup, None);
        app.handle_key(key(KeyCode::Char('4')));
        app.handle_key(key(KeyCode::Char('m')));
        assert_eq!(app.popup, None);
    }

    #[test]
    fn i_opens_the_ignore_popup_with_the_name_and_its_folder() {
        let mut app = app();
        app.files = vec![FileStatus::new("build/out.log", Item::Unversioned)];
        app.handle_key(key(KeyCode::Char('i')));
        assert_eq!(
            app.popup,
            Some(Popup::Ignore {
                folder: "build".into(),
                pattern: "out.log".into()
            })
        );
        app.handle_key(key(KeyCode::Char('/')));
        app.handle_key(key(KeyCode::Enter));
        assert!(
            app.message
                .as_deref()
                .is_some_and(|m| m.contains("without /"))
        );
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.popup, None);
        app.files[0].path = "top.log".into();
        app.handle_key(key(KeyCode::Char('i')));
        assert!(matches!(&app.popup, Some(Popup::Ignore { folder, .. }) if folder == "."));
    }

    #[test]
    fn e_opens_the_selected_file_but_not_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "a").unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        let mut app = App::new(Svn::new(dir.path()));
        app.files = ["a.txt", "sub", "gone.txt"]
            .iter()
            .map(|p| FileStatus::new(p.to_string(), Item::Normal))
            .collect();
        app.handle_key(key(KeyCode::Char('e')));
        assert_eq!(
            app.external,
            Some(External::Edit {
                path: dir.path().join("a.txt")
            })
        );
        app.external = None;
        for _ in 0..2 {
            app.handle_key(key(KeyCode::Char('j')));
            app.handle_key(key(KeyCode::Char('e')));
            assert_eq!(app.external, None);
            assert!(
                app.message
                    .as_deref()
                    .is_some_and(|m| m.ends_with("is not a file to edit."))
            );
        }
        app.handle_key(key(KeyCode::Char('4')));
        app.handle_key(key(KeyCode::Char('e')));
        assert_eq!(app.external, None);
    }

    #[test]
    fn shift_p_and_shift_f_open_the_patch_popups_only_in_the_files() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('P')));
        assert!(
            matches!(&app.popup, Some(Popup::Patch { write: true, path }) if path.ends_with("nonexistent.patch"))
        );
        app.handle_key(key(KeyCode::Esc));
        app.handle_key(key(KeyCode::Char('F')));
        assert!(matches!(
            &app.popup,
            Some(Popup::Patch { write: false, .. })
        ));
        app.handle_key(key(KeyCode::Esc));
        app.focus = Panel::Log;
        app.handle_key(key(KeyCode::Char('P')));
        assert_eq!(app.popup, None);
    }

    #[test]
    fn s_asks_for_a_stash_name_only_with_local_changes_and_a_state_folder() {
        let mut app = app();
        app.files = vec![FileStatus::new("a", Item::Modified)];
        app.handle_key(key(KeyCode::Char('s')));
        assert_eq!(app.popup, None);
        assert_eq!(
            app.message.as_deref(),
            Some("No state folder to keep a stash in.")
        );
        let state = tempfile::tempdir().unwrap();
        app.state_dir = Some(state.path().to_path_buf());
        app.handle_key(key(KeyCode::Char('s')));
        assert_eq!(
            app.popup,
            Some(Popup::Stash {
                name: String::new()
            })
        );
        app.handle_key(key(KeyCode::Esc));
        app.files.clear();
        app.handle_key(key(KeyCode::Char('s')));
        assert_eq!(app.message.as_deref(), Some("No local changes to stash."));
    }

    #[test]
    fn the_stash_panel_shows_a_patch_and_d_asks_before_dropping_it() {
        let mut app = app();
        let state = tempfile::tempdir().unwrap();
        app.state_dir = Some(state.path().to_path_buf());
        let dir = app.stash_dir().unwrap();
        crate::stash::save(&dir, "wip", "+new line\n").unwrap();
        app.read_stashes();
        app.handle_key(key(KeyCode::Char('5')));
        assert_eq!(app.focus, Panel::Stash);
        assert_eq!(app.main, ["+new line"]);
        app.handle_key(key(KeyCode::Char('d')));
        assert!(
            matches!(&app.popup, Some(Popup::Confirm { question, .. }) if question.contains("wip"))
        );
        app.handle_key(key(KeyCode::Char('y')));
        assert!(app.stashes.is_empty());
        assert_eq!(app.main, Vec::<String>::new());
    }

    #[test]
    fn changelists_group_the_files_under_headers_and_c_on_one_commits_it() {
        let mut app = app();
        let mut b = FileStatus::new("b", Item::Modified);
        b.changelist = Some("feat".into());
        app.files = vec![b, FileStatus::new("a", Item::Modified)];
        assert_eq!(
            app.file_rows(),
            vec![
                FileRow::File(1),
                FileRow::Changelist("feat".into()),
                FileRow::File(0)
            ]
        );
        app.handle_key(key(KeyCode::Char('v')));
        assert_eq!(
            app.popup,
            Some(Popup::Changelist {
                names: vec!["feat".into()],
                selected: 0,
                name: String::new()
            })
        );
        app.handle_key(key(KeyCode::Esc));
        app.handle_key(key(KeyCode::Char('j')));
        assert_eq!(app.selected_file(), None);
        app.handle_key(key(KeyCode::Char('v')));
        assert_eq!(app.popup, None);
        app.handle_key(key(KeyCode::Char('c')));
        assert_eq!(
            app.popup,
            Some(Popup::Commit {
                message: String::new(),
                changelist: Some("feat".into())
            })
        );
    }

    #[test]
    fn shift_k_asks_for_a_lock_comment_unless_every_target_is_locked_here() {
        let mut app = app();
        let mut locked = FileStatus::new("a", Item::Normal);
        locked.lock = Some(crate::svn::Lock {
            owner: "me".into(),
            comment: String::new(),
        });
        app.files = vec![locked, FileStatus::new("b", Item::Normal)];
        app.handle_key(key(KeyCode::Char('j')));
        app.handle_key(key(KeyCode::Char('K')));
        assert_eq!(
            app.popup,
            Some(Popup::Lock {
                paths: vec!["b".into()],
                comment: String::new()
            })
        );
        app.handle_key(key(KeyCode::Esc));
        app.handle_key(key(KeyCode::Char('k')));
        app.handle_key(key(KeyCode::Char('K')));
        assert_eq!(app.popup, None);
        assert!(
            app.command_lines()
                .iter()
                .any(|l| l.ends_with("unlock -- a"))
        );
    }

    #[test]
    fn keys_from_config_toml_take_over_and_question_mark_lists_them() {
        let mut app = app();
        let config = tempfile::tempdir().unwrap();
        std::fs::write(
            config.path().join("config.toml"),
            "[keys]\ncommit = \"ctrl-k\"\nquit = \"x\"\n",
        )
        .unwrap();
        app.config_dir = Some(config.path().to_path_buf());
        app.load_config();
        assert_eq!(
            app.config_warnings,
            ["keys.quit: x is also the key of revert; the default stays"]
        );
        std::fs::write(
            config.path().join("config.toml"),
            "[keys]\ncommit = \"ctrl-k\"\n[theme]\nerror = \"#00ff00\"\nhints = \"nope\"\n",
        )
        .unwrap();
        app.load_config();
        assert_eq!(app.theme.error, ratatui::style::Color::Rgb(0, 255, 0));
        assert_eq!(app.config_warnings, ["theme.hints: \"nope\" is no colour"]);
        app.handle_key(key(KeyCode::Char('c')));
        assert_eq!(app.popup, None);
        app.handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(matches!(app.popup, Some(Popup::Commit { .. })));
        app.handle_key(key(KeyCode::Esc));
        assert!(app.key_hints().contains("Ctrl-k: commit"));
        app.popup = Some(Popup::Commit {
            message: String::new(),
            changelist: None,
        });
        assert!(app.key_hints().starts_with("Enter: commit"));
        app.popup = None;
        app.handle_key(key(KeyCode::Char('?')));
        assert_eq!(app.popup, Some(Popup::Help));
        app.handle_key(key(KeyCode::Char('q')));
        assert_eq!(app.popup, None);
        assert!(!app.quit);
    }

    #[test]
    fn shift_c_runs_svn_cleanup() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('C')));
        assert!(app.command_lines().iter().any(|l| l == "svn cleanup"));
        assert!(app.message.is_some());
    }

    #[test]
    fn enter_on_a_revision_lists_its_changed_paths_and_esc_goes_back() {
        let mut app = app();
        app.info = Some(trunk());
        app.focus = Panel::Log;
        let mut two = entry(5);
        two.paths.push(crate::svn::ChangedPath {
            action: "D".into(),
            path: "/trunk/old.txt".into(),
        });
        app.add_log_page(Ok(vec![two, entry(4)]));
        app.handle_key(key(KeyCode::Enter));
        assert!(!app.main_focused);
        let open = app.log_paths.clone().unwrap();
        assert_eq!(open.revision, 5);
        assert_eq!(open.paths.len(), 2);
        app.handle_key(key(KeyCode::Char('j')));
        assert_eq!(app.log_paths.as_ref().map(|o| o.selected), Some(1));
        assert_eq!(app.log_selected, 0);
        // A deleted path is looked up in the revision before.
        let (_, _, url) = app.selected_change().unwrap();
        assert_eq!(url, "file:///nonexistent/trunk/old.txt@4");
        app.handle_key(key(KeyCode::Char('/')));
        assert!(!app.filtering);
        app.handle_key(key(KeyCode::Enter));
        assert!(app.main_focused);
        app.handle_key(key(KeyCode::Esc));
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.log_paths, None);
        assert_eq!(
            app.main.first().map(String::as_str),
            Some("r5 | alice | 2026-12-12T13:41:45.991512Z")
        );
        app.handle_key(key(KeyCode::Char('l')));
        assert!(app.main_focused);
    }

    #[test]
    fn shift_l_opens_a_files_history_and_esc_brings_the_log_back() {
        let mut app = app();
        app.info = Some(trunk());
        files(&mut app);
        app.add_log_page(Ok(vec![entry(5), entry(4)]));
        app.log_selected = 1;
        app.handle_key(key(KeyCode::Char('j')));
        app.handle_key(key(KeyCode::Char('L')));
        assert_eq!(app.focus, Panel::Log);
        assert_eq!(
            app.log_target,
            Some(LogTarget {
                merge_source: None,
                arg: "b".into(),
                wc_path: Some("b".into()),
                label: "b".into()
            })
        );
        assert!(app.log.is_empty());
        app.add_log_result(LogRead::Older, Ok(vec![entry(3)]));
        assert_eq!(revisions(&app.log), [3]);
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.log_target, None);
        assert_eq!(revisions(&app.log), [5, 4]);
        assert_eq!(app.log_selected, 1);
    }

    #[test]
    fn a_changed_path_opens_its_history_pinned_to_the_revision() {
        let mut app = app();
        app.info = Some(trunk());
        app.focus = Panel::Log;
        app.add_log_page(Ok(vec![entry(5)]));
        app.handle_key(key(KeyCode::Enter));
        app.handle_key(key(KeyCode::Char('L')));
        assert_eq!(
            app.log_target,
            Some(LogTarget {
                merge_source: None,
                arg: "file:///nonexistent/trunk/a.txt@5".into(),
                wc_path: Some("a.txt".into()),
                label: "/trunk/a.txt".into()
            })
        );
        assert_eq!(app.log_paths, None);
        assert_eq!(app.wc_path_of("/trunk"), Some(".".into()));
        assert_eq!(app.wc_path_of("/branches/x/a.txt"), None);
        assert_eq!(app.wc_path_of("/trunkish/a.txt"), None);
    }

    #[test]
    fn a_files_history_is_not_stored() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app();
        app.info = Some(trunk());
        app.cache_dir = Some(dir.path().to_path_buf());
        app.log_store = app.open_log_store();
        app.log_target = Some(LogTarget {
            merge_source: None,
            arg: "a.txt".into(),
            wc_path: Some("a.txt".into()),
            label: "a.txt".into(),
        });
        app.add_log_page(Ok(vec![entry(2)]));
        assert!(app.log_store.as_ref().unwrap().read().unwrap().is_empty());
    }

    #[test]
    fn b_blames_only_a_file_or_a_changed_path() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('b')));
        assert_eq!(app.message, None);
        files(&mut app);
        app.handle_key(key(KeyCode::Char('b')));
        assert!(app.message.is_some());
        assert!(app.command_lines().iter().any(|l| l == "svn blame -- a"));
        assert!(!app.main_focused);
    }

    #[test]
    fn shift_w_marks_a_base_and_other_revisions_diff_against_it() {
        let mut app = app();
        app.info = Some(trunk());
        app.focus = Panel::Log;
        app.add_log_page(Ok(vec![entry(5), entry(4), entry(3)]));
        app.handle_key(key(KeyCode::Char('W')));
        assert_eq!(app.diff_base, Some(5));
        assert_eq!(
            app.main.first().map(String::as_str),
            Some("r5 | alice | 2026-12-12T13:41:45.991512Z")
        );
        app.file_views
            .insert("file:///nonexistent/trunk 5:3".into(), vec!["-five".into()]);
        app.handle_key(key(KeyCode::Char('G')));
        assert_eq!(app.main, ["-five"]);
        app.handle_key(key(KeyCode::Char('k')));
        assert!(
            app.command_lines()
                .iter()
                .any(|l| l == "svn diff -r 5:4 -- file:///nonexistent/trunk")
        );
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.diff_base, None);
        app.handle_key(key(KeyCode::Char('W')));
        app.handle_key(key(KeyCode::Char('W')));
        assert_eq!(app.diff_base, None);
    }

    #[test]
    fn shift_u_asks_before_updating_what_the_log_shows() {
        let mut app = app();
        app.info = Some(trunk());
        app.focus = Panel::Log;
        app.add_log_page(Ok(vec![entry(5), entry(4)]));
        app.handle_key(key(KeyCode::Char('j')));
        app.handle_key(key(KeyCode::Char('U')));
        assert_eq!(
            app.popup,
            Some(Popup::Confirm {
                question: "Update the working copy to r4?".into(),
                action: Pending::UpdateTo {
                    revision: 4,
                    path: ".".into()
                }
            })
        );
        app.handle_key(key(KeyCode::Char('n')));
        assert_eq!(app.popup, None);
        app.log_target = Some(LogTarget {
            merge_source: None,
            arg: "file:///nonexistent/branches/b/x.txt@4".into(),
            wc_path: None,
            label: "/branches/b/x.txt".into(),
        });
        app.handle_key(key(KeyCode::Char('U')));
        assert_eq!(app.popup, None);
        assert_eq!(
            app.message.as_deref(),
            Some("/branches/b/x.txt is not in this working copy.")
        );
    }

    #[test]
    fn t_asks_before_taking_back_a_revision_or_one_of_its_paths() {
        let mut app = app();
        app.info = Some(trunk());
        app.focus = Panel::Log;
        app.add_log_page(Ok(vec![entry(5)]));
        app.handle_key(key(KeyCode::Char('t')));
        assert_eq!(
            app.popup,
            Some(Popup::Confirm {
                question: "Take back the changes of r5 in the working copy, as local changes?"
                    .into(),
                action: Pending::Undo {
                    revision: 5,
                    source: "file:///nonexistent/trunk".into(),
                    target: ".".into()
                }
            })
        );
        app.handle_key(key(KeyCode::Esc));
        app.handle_key(key(KeyCode::Enter));
        app.handle_key(key(KeyCode::Char('t')));
        assert!(matches!(
            &app.popup,
            Some(Popup::Confirm { action: Pending::Undo { source, target, .. }, .. })
                if source == "file:///nonexistent/trunk/a.txt@5" && target == "a.txt"
        ));
    }

    #[test]
    fn w_opens_the_reword_popup_with_the_message() {
        let mut app = app();
        app.focus = Panel::Log;
        app.add_log_page(Ok(vec![entry(5)]));
        app.handle_key(key(KeyCode::Char('w')));
        assert_eq!(
            app.popup,
            Some(Popup::Reword {
                revision: 5,
                message: "Change 5\n\nbody".into()
            })
        );
        for _ in 0.."Change 5\n\nbody".len() {
            app.handle_key(key(KeyCode::Backspace));
        }
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.message.as_deref(), Some("Type a log message first."));
        app.handle_key(key(KeyCode::Char('q')));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT));
        assert!(!app.quit);
        assert!(matches!(&app.popup, Some(Popup::Reword { message, .. }) if message == "q\n"));
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.popup, None);
    }

    #[test]
    fn a_saved_message_replaces_the_shown_and_the_stored_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(Svn::new(".").with_program("true"));
        app.info = Some(trunk());
        app.cache_dir = Some(dir.path().to_path_buf());
        app.log_store = app.open_log_store();
        app.add_log_page(Ok(vec![entry(5), entry(4)]));
        app.reword(4, "Better".into());
        assert_eq!(app.message, None);
        assert_eq!(app.log[1].message, "Better");
        let stored = app.log_store.as_ref().unwrap().read().unwrap();
        assert_eq!(stored[1].message, "Better");
        assert_eq!(stored.len(), 2);
    }

    /// An app on trunk with two branches and one tag read.
    fn with_branches() -> App {
        let mut app = app();
        app.info = Some(trunk());
        app.branch_root = Some("file:///nonexistent".into());
        app.branch_lists = BranchLists {
            branches: Ok(vec!["fix".into(), "ui".into()]),
            tags: Ok(vec!["1.0".into()]),
        };
        app.focus = Panel::Branches;
        app
    }

    #[test]
    fn the_branches_panel_has_two_tabs_and_enter_shows_a_log() {
        let mut app = with_branches();
        app.handle_key(key(KeyCode::Char('j')));
        assert_eq!(app.main, ["file:///nonexistent/branches/ui"]);
        app.handle_key(key(KeyCode::Char(']')));
        assert_eq!(app.branch_tab, BranchTab::Tags);
        assert_eq!(app.branch_selected, 0);
        assert_eq!(app.main, ["file:///nonexistent/tags/1.0"]);
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.focus, Panel::Log);
        assert_eq!(
            app.log_target,
            Some(LogTarget {
                merge_source: Some("file:///nonexistent/tags/1.0".into()),
                arg: "file:///nonexistent/tags/1.0".into(),
                wc_path: None,
                label: "tags/1.0".into()
            })
        );
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.log_target, None);
    }

    #[test]
    fn space_asks_before_switching_and_counts_the_local_changes() {
        let mut app = with_branches();
        app.files = vec![
            FileStatus::new("a", Item::Modified),
            FileStatus::new("b", Item::Unversioned),
        ];
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(
            app.popup,
            Some(Popup::Confirm {
                question: "Switch the working copy to branches/fix? 1 local change goes along."
                    .into(),
                action: Pending::Switch {
                    url: "file:///nonexistent/branches/fix".into()
                }
            })
        );
        assert!(app.marks.is_empty());
    }

    #[test]
    fn the_trunk_row_switches_back_and_shows_trunks_log_only() {
        let mut app = with_branches();
        app.info = Some(Info {
            url: "file:///nonexistent/branches/fix/src".into(),
            relative_url: "^/branches/fix/src".into(),
            ..trunk()
        });
        app.branch_lists.branches = Ok(vec!["trunk".into(), "fix".into()]);
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(
            app.popup,
            Some(Popup::Confirm {
                question: "Switch the working copy to trunk? No local changes.".into(),
                action: Pending::Switch {
                    url: "file:///nonexistent/trunk/src".into()
                }
            })
        );
        app.popup = None;
        app.handle_key(key(KeyCode::Char('d')));
        app.handle_key(key(KeyCode::Char('M')));
        assert_eq!(app.popup, None);
        assert_eq!(app.message, None);
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(
            app.log_target,
            Some(LogTarget {
                merge_source: None,
                arg: "file:///nonexistent/trunk".into(),
                wc_path: None,
                label: "trunk".into()
            })
        );
    }

    #[test]
    fn n_opens_a_new_branch_popup_that_needs_a_name_and_a_message() {
        let mut app = with_branches();
        app.add_log_page(Ok(vec![entry(7)]));
        app.handle_key(key(KeyCode::Char('n')));
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.message.as_deref(), Some("Type a name first."));
        for c in "new".chars() {
            app.handle_key(key(KeyCode::Char(c)));
        }
        app.handle_key(key(KeyCode::Tab));
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.message.as_deref(), Some("Type a log message first."));
        app.handle_key(key(KeyCode::Char('m')));
        app.handle_key(key(KeyCode::Tab));
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(
            app.popup,
            Some(Popup::NewCopy {
                tab: BranchTab::Branches,
                name: "new".into(),
                message: "m".into(),
                field: CopyField::Source,
                selected: Some(7),
                from_selected: true
            })
        );
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.popup, None);
        assert!(app.command_lines().iter().any(|l| l.ends_with(
            "copy -r 7 -m m -- file:///nonexistent/trunk file:///nonexistent/branches/new"
        )));
    }

    #[test]
    fn d_deletes_only_a_branch_the_working_copy_is_not_on() {
        let mut app = with_branches();
        app.handle_key(key(KeyCode::Char('d')));
        assert_eq!(
            app.popup,
            Some(Popup::DeleteBranch {
                name: "fix".into(),
                url: "file:///nonexistent/branches/fix".into(),
                message: String::new()
            })
        );
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.message.as_deref(), Some("Type a log message first."));
        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.popup, None);
        if let Some(info) = &mut app.info {
            info.url = "file:///nonexistent/branches/fix/src".into();
        }
        app.handle_key(key(KeyCode::Char('d')));
        assert_eq!(app.popup, None);
        assert_eq!(
            app.message.as_deref(),
            Some("The working copy is on branches/fix: switch away from it first.")
        );
        app.handle_key(key(KeyCode::Char(']')));
        app.handle_key(key(KeyCode::Char('d')));
        assert_eq!(
            app.message.as_deref(),
            Some("Tags cannot be deleted from lazysvn.")
        );
    }

    #[test]
    fn shift_r_on_the_working_copy_asks_for_the_new_root() {
        let mut app = app();
        app.info = Some(trunk());
        app.focus = Panel::Info;
        app.handle_key(key(KeyCode::Char('R')));
        assert_eq!(
            app.popup,
            Some(Popup::Relocate {
                from: "file:///nonexistent".into(),
                to: "file:///nonexistent".into()
            })
        );
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.message.as_deref(), Some("The URL is unchanged."));
        app.handle_key(key(KeyCode::Char('2')));
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.popup, None);
        assert!(
            app.command_lines()
                .iter()
                .any(|l| l.ends_with("relocate -- file:///nonexistent file:///nonexistent2"))
        );
    }

    #[test]
    fn a_branch_log_marks_revisions_to_merge_and_m_checks_the_working_copy_first() {
        let mut app = with_branches();
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(
            app.log_target.as_ref().and_then(|t| t.merge_source.clone()),
            Some("file:///nonexistent/branches/fix".into())
        );
        assert!(app.command_lines().iter().any(|l| {
            l.ends_with("mergeinfo --show-revs eligible -- file:///nonexistent/branches/fix .")
        }));
        app.add_log_page(Ok(vec![entry(5), entry(4)]));
        app.handle_key(key(KeyCode::Char(' ')));
        app.handle_key(key(KeyCode::Char('j')));
        app.handle_key(key(KeyCode::Char(' ')));
        app.handle_key(key(KeyCode::Char('k')));
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(app.log_marks, BTreeSet::from([4]));
        app.files = vec![FileStatus::new("a", Item::Modified)];
        app.handle_key(key(KeyCode::Char('M')));
        assert_eq!(
            app.message.as_deref(),
            Some("Commit or revert the local changes before merging.")
        );
        app.files.clear();
        app.handle_key(key(KeyCode::Char('M')));
        assert!(app.message.is_some());
        assert!(
            app.command_lines()
                .iter()
                .any(|l| l.ends_with("info -R --show-item revision"))
        );
        app.handle_key(key(KeyCode::Esc));
        assert!(app.log_marks.is_empty());
    }

    #[test]
    fn shift_m_on_a_branch_checks_the_working_copy_before_counting() {
        let mut app = with_branches();
        app.files = vec![FileStatus::new("a", Item::Added)];
        app.handle_key(key(KeyCode::Char('M')));
        assert_eq!(
            app.message.as_deref(),
            Some("Commit or revert the local changes before merging.")
        );
        assert!(!app.command_lines().iter().any(|l| l.contains("mergeinfo")));
    }

    #[test]
    fn l_in_the_resolve_popup_launches_the_merge_tool_or_says_how_to_set_one_up() {
        let mut app = app();
        app.popup = Some(Popup::Resolve {
            path: "a.txt".into(),
        });
        app.handle_key(key(KeyCode::Char('l')));
        assert_eq!(app.popup, None);
        let launched = External::Interactive {
            args: ["resolve", "--", "a.txt"].map(str::to_string).to_vec(),
        };
        if crate::merge_tool::is_set_up() {
            assert_eq!(app.external, Some(launched));
        } else {
            assert_eq!(app.external, None);
            assert_eq!(
                app.message.as_deref(),
                Some(crate::merge_tool::HOW_TO_SET_UP)
            );
        }
    }

    #[test]
    fn shift_r_on_a_tree_conflict_steps_aside_for_svns_resolver() {
        let mut app = app();
        app.files = vec![FileStatus::new("gone.txt", Item::TreeConflict)];
        app.handle_key(key(KeyCode::Char('R')));
        assert_eq!(app.popup, None);
        assert_eq!(
            app.external,
            Some(External::Interactive {
                args: vec!["resolve".into(), "--".into(), "gone.txt".into()]
            })
        );
    }

    #[test]
    fn the_branches_come_from_the_folders_beside_trunk() {
        let mut app = App::new(Svn::new(".").with_program("true"));
        app.info = Some(trunk());
        app.read_branches();
        assert_eq!(app.branch_root.as_deref(), Some("file:///nonexistent"));
        while app.branches_loading() {
            app.tick();
        }
        assert_eq!(
            app.branch_lists,
            BranchLists {
                branches: Ok(vec!["trunk".into()]),
                tags: Ok(Vec::new()),
            }
        );
        assert!(
            app.command_lines()
                .iter()
                .any(|l| l.ends_with("list -- file:///nonexistent/branches"))
        );
    }

    #[test]
    fn q_quits() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('q')));
        assert!(app.quit);
    }
}
