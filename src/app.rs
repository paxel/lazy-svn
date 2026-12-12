//! The state of the terminal UI and what each key does to it.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::svn::{Info, Svn};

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
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        self.message = None;
        match key.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => self.quit = true,
            KeyCode::Tab => self.focus = self.focus.next(),
            KeyCode::BackTab => self.focus = self.focus.previous(),
            KeyCode::Char('1') => self.focus = Panel::Info,
            KeyCode::Char('2') => self.focus = Panel::Files,
            KeyCode::Char('3') => self.focus = Panel::Log,
            KeyCode::Char('r') => self.reload(),
            _ => {}
        }
    }

    /// The keys of the focused panel, for the status line.
    pub fn key_help(&self) -> &'static str {
        "Tab/1-3: panel  r: reload  q: quit"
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

    #[test]
    fn q_quits() {
        let mut app = app();
        app.handle_key(key(KeyCode::Char('q')));
        assert!(app.quit);
    }
}
