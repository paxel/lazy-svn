//! The named actions of the panels and the keys they are bound to: the defaults, and
//! the `[keys]` table of `config.toml` over them.

use std::collections::BTreeMap;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Every action a key starts outside popups and filters, with its default key. A key
/// does one action, which can mean different things in different panels: `delete`
/// deletes a file, a branch or a stash, and `changelist` shows the browser at the Log's
/// revision.
pub const ACTIONS: [(&str, &str); 56] = [
    ("quit", "q"),
    ("help", "?"),
    ("next_panel", "tab"),
    ("previous_panel", "backtab"),
    ("panel_1", "1"),
    ("panel_2", "2"),
    ("panel_3", "3"),
    ("panel_4", "4"),
    ("panel_5", "5"),
    ("panel_6", "6"),
    ("next_tab", "]"),
    ("previous_tab", "["),
    ("command_log", "@"),
    ("reload", "r"),
    ("down", "j"),
    ("up", "k"),
    ("first", "g"),
    ("last", "G"),
    ("half_page_down", "ctrl-d"),
    ("half_page_up", "ctrl-u"),
    ("page_down", "pgdn"),
    ("page_up", "pgup"),
    ("open", "enter"),
    ("main_pane", "l"),
    ("back", "esc"),
    ("filter", "/"),
    ("mark", "space"),
    ("commit", "c"),
    ("add", "a"),
    ("delete", "d"),
    ("revert", "x"),
    ("edit", "e"),
    ("move", "m"),
    ("ignore", "i"),
    ("properties", "p"),
    ("history", "L"),
    ("blame", "b"),
    ("resolve", "R"),
    ("all_files", "A"),
    ("changelist", "v"),
    ("lock", "K"),
    ("depth", "D"),
    ("stash", "s"),
    ("write_patch", "P"),
    ("apply_patch", "F"),
    ("update", "u"),
    ("cleanup", "C"),
    ("compare", "W"),
    ("update_to", "U"),
    ("undo", "t"),
    ("reword", "w"),
    ("merge", "M"),
    ("new", "n"),
    ("checkout", "o"),
    ("import", "I"),
    ("parent_folder", "backspace"),
];

/// One key, as the keymap compares them: Shift is part of the character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    code: KeyCodeOrd,
    ctrl: bool,
}

/// The key codes a keymap can name, in an order for maps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum KeyCodeOrd {
    Char(char),
    Named(u8),
}

/// The names of keys that are no character, in the order of [`KeyCodeOrd::Named`].
const NAMED: [(&str, KeyCode, &str); 14] = [
    ("space", KeyCode::Char(' '), "Space"),
    ("enter", KeyCode::Enter, "Enter"),
    ("esc", KeyCode::Esc, "Esc"),
    ("tab", KeyCode::Tab, "Tab"),
    ("backtab", KeyCode::BackTab, "Shift-Tab"),
    ("backspace", KeyCode::Backspace, "Backspace"),
    ("up", KeyCode::Up, "Up"),
    ("down", KeyCode::Down, "Down"),
    ("left", KeyCode::Left, "Left"),
    ("right", KeyCode::Right, "Right"),
    ("home", KeyCode::Home, "Home"),
    ("end", KeyCode::End, "End"),
    ("pgup", KeyCode::PageUp, "PgUp"),
    ("pgdn", KeyCode::PageDown, "PgDn"),
];

impl Key {
    /// The key of a pressed key event.
    pub fn of(event: KeyEvent) -> Key {
        let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
        let code = match event.code {
            KeyCode::Char(' ') => KeyCodeOrd::Named(0),
            KeyCode::Char(c) => KeyCodeOrd::Char(c),
            code => NAMED
                .iter()
                .position(|(_, named, _)| *named == code)
                .and_then(|i| u8::try_from(i).ok())
                .map(KeyCodeOrd::Named)
                .unwrap_or(KeyCodeOrd::Named(u8::MAX)),
        };
        Key { code, ctrl }
    }

    /// Reads a key name: one character (`c`, `C`, `?`), a name (`space`, `enter`,
    /// `pgdn`, …), either one after `ctrl-`.
    pub fn parse(text: &str) -> Option<Key> {
        let (ctrl, rest) = match text.strip_prefix("ctrl-") {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let mut chars = rest.chars();
        let code = match (chars.next(), chars.next()) {
            (Some(c), None) if c != ' ' => KeyCodeOrd::Char(c),
            _ => NAMED
                .iter()
                .position(|(name, _, _)| *name == rest.to_lowercase())
                .and_then(|i| u8::try_from(i).ok())
                .map(KeyCodeOrd::Named)?,
        };
        Some(Key { code, ctrl })
    }

    /// The key event this key stands for.
    pub fn event(self) -> KeyEvent {
        let code = match self.code {
            KeyCodeOrd::Char(c) => KeyCode::Char(c),
            KeyCodeOrd::Named(i) => NAMED
                .get(usize::from(i))
                .map(|(_, code, _)| *code)
                .unwrap_or(KeyCode::Null),
        };
        let modifiers = if self.ctrl {
            KeyModifiers::CONTROL
        } else {
            KeyModifiers::NONE
        };
        KeyEvent::new(code, modifiers)
    }

    /// The key as the help shows it: `c`, `Space`, `Ctrl-d`.
    pub fn label(self) -> String {
        let name = match self.code {
            KeyCodeOrd::Char(c) => c.to_string(),
            KeyCodeOrd::Named(i) => NAMED
                .get(usize::from(i))
                .map(|(_, _, label)| label.to_string())
                .unwrap_or_default(),
        };
        if self.ctrl {
            format!("Ctrl-{name}")
        } else {
            name
        }
    }
}

/// The key of each action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap {
    keys: BTreeMap<&'static str, Key>,
}

/// The default key of `action`.
fn default_key(action: &str) -> Option<Key> {
    ACTIONS
        .iter()
        .find(|(name, _)| *name == action)
        .and_then(|(_, key)| Key::parse(key))
}

impl Default for Keymap {
    fn default() -> Self {
        Keymap {
            keys: ACTIONS
                .iter()
                .filter_map(|(name, key)| Some((*name, Key::parse(key)?)))
                .collect(),
        }
    }
}

impl Keymap {
    /// The defaults with the `[keys]` table over them, and a warning for each entry
    /// that keeps its default: an unknown action, an unknown key, a key used twice.
    pub fn from_table(table: &BTreeMap<String, String>) -> (Keymap, Vec<String>) {
        let mut keymap = Keymap::default();
        let mut warnings = Vec::new();
        let mut bound: Vec<&'static str> = Vec::new();
        for (action, text) in table {
            let Some(name) = ACTIONS.iter().map(|(n, _)| *n).find(|n| n == action) else {
                warnings.push(format!("keys.{action}: no such action"));
                continue;
            };
            let Some(key) = Key::parse(text) else {
                warnings.push(format!("keys.{action}: unknown key {text:?}"));
                continue;
            };
            keymap.keys.insert(name, key);
            bound.push(name);
        }
        // Clashes are looked for once every entry is in, so two keys can be swapped. A
        // clashing entry goes back to its default, which may clash in turn.
        while let Some((name, other)) = bound.iter().find_map(|name| {
            let key = keymap.key(name)?;
            keymap
                .keys
                .iter()
                .find(|(other, k)| *other != name && **k == key)
                .map(|(other, _)| (*name, *other))
        }) {
            let label = keymap.key(name).map(Key::label).unwrap_or_default();
            warnings.push(format!(
                "keys.{name}: {label} is also the key of {other}; the default stays"
            ));
            if let Some(default) = default_key(name) {
                keymap.keys.insert(name, default);
            }
            bound.retain(|b| *b != name);
        }
        (keymap, warnings)
    }

    /// The action `key` is bound to.
    pub fn action(&self, key: Key) -> Option<&'static str> {
        self.keys
            .iter()
            .find(|(_, k)| **k == key)
            .map(|(name, _)| *name)
    }

    /// The key of `action`.
    pub fn key(&self, action: &str) -> Option<Key> {
        self.keys.get(action).copied()
    }

    /// The pressed key as the panels know it: the default key of the action it is bound
    /// to. A default key whose action moved to another key does nothing; any other key
    /// (an arrow, Home) passes as it is.
    pub fn translate(&self, event: KeyEvent) -> Option<KeyEvent> {
        let key = Key::of(event);
        if let Some(action) = self.action(key) {
            return default_key(action).map(Key::event);
        }
        let moved = ACTIONS
            .iter()
            .any(|(_, default)| Key::parse(default) == Some(key));
        (!moved).then_some(event)
    }

    /// `text`, a line of key hints like `c: commit  j/k: select`, with each default key
    /// replaced by the key its action is bound to now.
    pub fn hints(&self, text: &str) -> String {
        text.split("  ")
            .map(|hint| match hint.split_once(": ") {
                Some((keys, what)) => {
                    let keys: Vec<String> = keys.split('/').map(|k| self.relabel(k)).collect();
                    format!("{}: {what}", keys.join("/"))
                }
                None => hint.to_string(),
            })
            .collect::<Vec<_>>()
            .join("  ")
    }

    /// The label of the key now bound to the action whose default key is labelled
    /// `label`; other labels stay.
    fn relabel(&self, label: &str) -> String {
        ACTIONS
            .iter()
            .find(|(_, default)| Key::parse(default).is_some_and(|k| k.label() == label))
            .and_then(|(name, _)| self.key(name))
            .map(|key| key.label())
            .unwrap_or_else(|| label.to_string())
    }

    /// Every action with the key in effect, in the order of [`ACTIONS`].
    pub fn bindings(&self) -> Vec<(&'static str, String)> {
        ACTIONS
            .iter()
            .map(|(name, _)| (*name, self.key(name).map(Key::label).unwrap_or_default()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(a, k)| (a.to_string(), k.to_string()))
            .collect()
    }

    #[test]
    fn every_default_key_parses_and_is_used_once() {
        let keymap = Keymap::default();
        assert_eq!(keymap.keys.len(), ACTIONS.len());
        for (name, key) in ACTIONS {
            let key = Key::parse(key).unwrap();
            assert_eq!(keymap.action(key), Some(name));
            assert_eq!(Key::of(key.event()), key);
        }
    }

    #[test]
    fn keys_parse_and_label() {
        assert_eq!(Key::parse("ctrl-d").unwrap().label(), "Ctrl-d");
        assert_eq!(Key::parse("Space").unwrap().label(), "Space");
        assert_eq!(Key::parse("C").unwrap().label(), "C");
        assert_eq!(Key::parse("pgdn").unwrap().event().code, KeyCode::PageDown);
        assert_eq!(Key::parse("nope"), None);
        assert_eq!(Key::parse(""), None);
        let shifted = KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT);
        assert_eq!(Key::of(shifted), Key::parse("G").unwrap());
    }

    #[test]
    fn a_rebound_key_stands_for_its_actions_default_and_the_old_key_does_nothing() {
        let (keymap, warnings) = Keymap::from_table(&table(&[("commit", "ctrl-k")]));
        assert!(warnings.is_empty());
        let ctrl_k = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL);
        assert_eq!(
            keymap.translate(ctrl_k),
            Some(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE))
        );
        assert_eq!(keymap.translate(KeyEvent::from(KeyCode::Char('c'))), None);
        let down = KeyEvent::from(KeyCode::Down);
        assert_eq!(keymap.translate(down), Some(down));
        assert_eq!(
            keymap.hints("c: commit  j/k: select"),
            "Ctrl-k: commit  j/k: select"
        );
    }

    #[test]
    fn two_keys_can_be_swapped() {
        let (keymap, warnings) = Keymap::from_table(&table(&[("commit", "x"), ("revert", "c")]));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(keymap.key("commit").map(Key::label).as_deref(), Some("x"));
        assert_eq!(keymap.key("revert").map(Key::label).as_deref(), Some("c"));
        let (keymap, warnings) = Keymap::from_table(&table(&[("add", "x"), ("revert", "X")]));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(keymap.key("add").map(Key::label).as_deref(), Some("x"));
    }

    #[test]
    fn bad_entries_keep_the_default_with_a_warning() {
        let (keymap, warnings) = Keymap::from_table(&table(&[
            ("commit", "x"),
            ("fly", "f"),
            ("quit", "hyper-q"),
            ("stash", "z"),
        ]));
        assert_eq!(
            warnings,
            [
                "keys.fly: no such action",
                "keys.quit: unknown key \"hyper-q\"",
                "keys.commit: x is also the key of revert; the default stays",
            ]
        );
        assert_eq!(keymap.key("commit").map(Key::label).as_deref(), Some("c"));
        assert_eq!(keymap.key("stash").map(Key::label).as_deref(), Some("z"));
    }
}
