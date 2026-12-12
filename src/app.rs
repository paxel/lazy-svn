//! The state of the terminal UI and what each key does to it.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::svn::{FileStatus, Info, Item, Svn};

/// The panels of the left column, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Info,
    Files,
    Log,
}

impl Panel {
    pub const ALL: [Panel; 3] = [Panel::Info, Panel::Files, Panel::Log];

    pub fn title(self) -> &'static str {
        match self {
            Panel::Info => "Working copy",
            Panel::Files => "Files",
            Panel::Log => "Log",
        }
    }

    fn index(self) -> usize {
        match self {
            Panel::Info => 0,
            Panel::Files => 1,
            Panel::Log => 2,
        }
    }

    fn next(self) -> Panel {
        Panel::ALL[(self.index() + 1) % Panel::ALL.len()]
    }

    fn previous(self) -> Panel {
        Panel::ALL[(self.index() + Panel::ALL.len() - 1) % Panel::ALL.len()]
    }
}

pub struct App {
    pub svn: Svn,
    pub focus: Panel,
    pub info: Option<Info>,
    pub files: Vec<FileStatus>,
    pub file_selected: usize,
    /// What the main pane shows: the diff of the selected file.
    pub main: Vec<String>,
    pub main_scroll: u16,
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
            main: Vec::new(),
            main_scroll: 0,
            message: None,
            quit: false,
        }
    }

    /// Reads the working copy again.
    pub fn reload(&mut self) {
        match self.svn.info() {
            Ok(info) => self.info = Some(info),
            Err(e) => self.message = Some(e.to_string()),
        }
        match self.svn.status() {
            Ok(files) => self.files = files,
            Err(e) => self.message = Some(e.to_string()),
        }
        self.file_selected = self.file_selected.min(self.files.len().saturating_sub(1));
        self.show_selected();
    }

    pub fn selected_file(&self) -> Option<&FileStatus> {
        self.files.get(self.file_selected)
    }

    /// Fills the main pane for the focused panel's selection.
    pub fn show_selected(&mut self) {
        self.main_scroll = 0;
        self.main = match self.focus {
            Panel::Files => self.file_view(),
            _ => Vec::new(),
        };
    }

    fn file_view(&mut self) -> Vec<String> {
        let Some(file) = self.selected_file().cloned() else {
            return vec!["No changes.".to_string()];
        };
        let text = match file.item {
            Item::Unversioned => {
                let path = self.svn.dir().join(&file.path);
                if path.is_dir() {
                    Ok("(unversioned directory)".to_string())
                } else {
                    std::fs::read(&path)
                        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                        .map_err(|e| e.to_string())
                }
            }
            _ => self.svn.diff(&file.path).map_err(|e| e.to_string()),
        };
        match text {
            Ok(text) => text.lines().map(str::to_string).collect(),
            Err(e) => {
                self.message = Some(e);
                Vec::new()
            }
        }
    }

    fn move_selection(&mut self, down: bool) {
        if self.focus == Panel::Files && !self.files.is_empty() {
            self.file_selected = if down {
                (self.file_selected + 1).min(self.files.len() - 1)
            } else {
                self.file_selected.saturating_sub(1)
            };
            self.show_selected();
        }
    }

    fn focus(&mut self, panel: Panel) {
        self.focus = panel;
        self.show_selected();
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        self.message = None;
        match key.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => self.quit = true,
            KeyCode::Tab => self.focus(self.focus.next()),
            KeyCode::BackTab => self.focus(self.focus.previous()),
            KeyCode::Char('1') => self.focus(Panel::Info),
            KeyCode::Char('2') => self.focus(Panel::Files),
            KeyCode::Char('3') => self.focus(Panel::Log),
            KeyCode::Char('r') => self.reload(),
            KeyCode::Char('j') | KeyCode::Down => self.move_selection(true),
            KeyCode::Char('k') | KeyCode::Up => self.move_selection(false),
            KeyCode::PageDown => self.main_scroll = self.main_scroll.saturating_add(10),
            KeyCode::PageUp => self.main_scroll = self.main_scroll.saturating_sub(10),
            _ => {}
        }
    }

    /// The keys of the focused panel, for the status line.
    pub fn key_help(&self) -> &'static str {
        match self.focus {
            Panel::Files => {
                "j/k: select  PgUp/PgDn: scroll diff  Tab/1-3: panel  r: reload  q: quit"
            }
            _ => "Tab/1-3: panel  r: reload  q: quit",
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

    pub(crate) fn app() -> App {
        App::new(Svn::new("/nonexistent"))
    }

    #[test]
    fn tab_cycles_the_panels_both_ways() {
        let mut app = app();
        assert_eq!(app.focus, Panel::Files);
        app.handle_key(key(KeyCode::Tab));
        assert_eq!(app.focus, Panel::Log);
        app.handle_key(key(KeyCode::Tab));
        assert_eq!(app.focus, Panel::Info);
        app.handle_key(key(KeyCode::BackTab));
        assert_eq!(app.focus, Panel::Log);
    }

    #[test]
    fn number_keys_pick_a_panel() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('1')));
        assert_eq!(app.focus, Panel::Info);
        app.handle_key(key(KeyCode::Char('3')));
        assert_eq!(app.focus, Panel::Log);
        app.handle_key(key(KeyCode::Char('2')));
        assert_eq!(app.focus, Panel::Files);
    }

    fn files(app: &mut App) {
        app.files = ["a", "b", "c"]
            .iter()
            .map(|p| FileStatus {
                path: p.to_string(),
                item: Item::Unversioned,
            })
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

    #[test]
    fn q_quits() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('q')));
        assert!(app.quit);
    }
}
