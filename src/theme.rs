//! The colour of each role on screen: the defaults, and the `[theme]` table of
//! `config.toml` over them.

use std::collections::BTreeMap;
use std::str::FromStr;

use ratatui::style::Color;

/// The colours of the screen, one per role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    /// The border of the focused panel or pane, and the shown tab.
    pub active_border: Color,
    /// The background of the selected row.
    pub selected_row: Color,
    /// The border of popups that take text or a choice.
    pub popup_border: Color,
    /// The border of popups that ask before a change.
    pub confirm_border: Color,
    /// The border of popups that ask before something is thrown away.
    pub danger_border: Color,
    pub diff_added: Color,
    pub diff_removed: Color,
    /// The `---` and `+++` lines of a diff.
    pub diff_header: Color,
    /// The `@@` lines of a diff.
    pub diff_hunk: Color,
    /// `M` and `R` in the Files panel, and changed paths of a revision.
    pub status_modified: Color,
    pub status_added: Color,
    /// `D`, `!`, `C` and `~`.
    pub status_deleted: Color,
    pub status_external: Color,
    pub status_unversioned: Color,
    /// Notes, dates and hints in grey.
    pub dim: Color,
    /// The marks of marked files and revisions.
    pub mark: Color,
    /// Revisions of a branch not merged yet.
    pub eligible: Color,
    /// Errors in the status line and the command log.
    pub error: Color,
    /// The key hints of the status line and the keys of the help.
    pub hints: Color,
    pub revision: Color,
    pub author: Color,
    pub changelist: Color,
    pub folder: Color,
    pub locked: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            active_border: Color::Green,
            selected_row: Color::DarkGray,
            popup_border: Color::Green,
            confirm_border: Color::Yellow,
            danger_border: Color::Red,
            diff_added: Color::Green,
            diff_removed: Color::Red,
            diff_header: Color::White,
            diff_hunk: Color::Cyan,
            status_modified: Color::Yellow,
            status_added: Color::Green,
            status_deleted: Color::Red,
            status_external: Color::Cyan,
            status_unversioned: Color::Gray,
            dim: Color::Gray,
            mark: Color::Green,
            eligible: Color::Cyan,
            error: Color::Red,
            hints: Color::Cyan,
            revision: Color::Yellow,
            author: Color::Cyan,
            changelist: Color::Magenta,
            folder: Color::Blue,
            locked: Color::Yellow,
        }
    }
}

impl Theme {
    /// The role named `name`, to be set.
    fn role(&mut self, name: &str) -> Option<&mut Color> {
        Some(match name {
            "active_border" => &mut self.active_border,
            "selected_row" => &mut self.selected_row,
            "popup_border" => &mut self.popup_border,
            "confirm_border" => &mut self.confirm_border,
            "danger_border" => &mut self.danger_border,
            "diff_added" => &mut self.diff_added,
            "diff_removed" => &mut self.diff_removed,
            "diff_header" => &mut self.diff_header,
            "diff_hunk" => &mut self.diff_hunk,
            "status_modified" => &mut self.status_modified,
            "status_added" => &mut self.status_added,
            "status_deleted" => &mut self.status_deleted,
            "status_external" => &mut self.status_external,
            "status_unversioned" => &mut self.status_unversioned,
            "dim" => &mut self.dim,
            "mark" => &mut self.mark,
            "eligible" => &mut self.eligible,
            "error" => &mut self.error,
            "hints" => &mut self.hints,
            "revision" => &mut self.revision,
            "author" => &mut self.author,
            "changelist" => &mut self.changelist,
            "folder" => &mut self.folder,
            "locked" => &mut self.locked,
            _ => return None,
        })
    }

    /// The defaults with the `[theme]` table over them, and a warning for each entry
    /// that keeps its default: an unknown role or a colour that is no terminal colour
    /// name (`red`, `lightblue`, `darkgray`, …) or `#rrggbb`.
    pub fn from_table(table: &BTreeMap<String, String>) -> (Theme, Vec<String>) {
        let mut theme = Theme::default();
        let mut warnings = Vec::new();
        for (name, value) in table {
            let colour = parse_colour(value);
            match (theme.role(name), colour) {
                (None, _) => warnings.push(format!("theme.{name}: no such role")),
                (Some(_), None) => warnings.push(format!("theme.{name}: {value:?} is no colour")),
                (Some(role), Some(colour)) => *role = colour,
            }
        }
        (theme, warnings)
    }
}

/// A terminal colour name or `#rrggbb`. Colour numbers are not taken.
fn parse_colour(text: &str) -> Option<Color> {
    let text = text.trim();
    if text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if text.starts_with('#') && text.len() != 7 {
        return None;
    }
    Color::from_str(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_hex_colours_set_roles_and_bad_ones_keep_the_default() {
        let table: BTreeMap<String, String> = [
            ("active_border", "#ff8800"),
            ("diff_added", "lightgreen"),
            ("error", "12"),
            ("glow", "red"),
            ("hints", "#12"),
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        let (theme, warnings) = Theme::from_table(&table);
        assert_eq!(theme.active_border, Color::Rgb(0xff, 0x88, 0x00));
        assert_eq!(theme.diff_added, Color::LightGreen);
        assert_eq!(theme.error, Color::Red);
        assert_eq!(theme.hints, Color::Cyan);
        assert_eq!(
            warnings,
            [
                "theme.error: \"12\" is no colour",
                "theme.glow: no such role",
                "theme.hints: \"#12\" is no colour",
            ]
        );
    }
}
