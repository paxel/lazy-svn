//! The settings file, `config.toml` in the platform's config folder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The tables `config.toml` may hold.
const TABLES: [&str; 2] = ["keys", "theme"];

/// The config folder: the platform's config folder plus `lazysvn`. `os` is
/// `std::env::consts::OS`; `env` reads a variable.
pub fn config_dir(os: &str, env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let absolute = |name: &str| {
        env(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let base = match os {
        "windows" => absolute("APPDATA"),
        "macos" => absolute("HOME").map(|home| home.join("Library").join("Application Support")),
        _ => absolute("XDG_CONFIG_HOME")
            .or_else(|| absolute("HOME").map(|home| home.join(".config"))),
    };
    base.map(|base| base.join("lazysvn"))
}

/// The settings, each table as names and the text given for them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    /// `[keys]`: action name to key.
    pub keys: BTreeMap<String, String>,
    /// `[theme]`: role to colour.
    pub theme: BTreeMap<String, String>,
}

/// The settings in `text`, and a warning for everything in it that is not used.
pub fn parse(text: &str) -> (Config, Vec<String>) {
    let mut warnings = Vec::new();
    let table = match text.parse::<toml::Table>() {
        Ok(table) => table,
        Err(e) => {
            let first = e.to_string();
            let first = first.lines().next().unwrap_or_default().to_string();
            warnings.push(format!(
                "config.toml cannot be read, the defaults are used: {first}"
            ));
            return (Config::default(), warnings);
        }
    };
    let mut config = Config::default();
    for (name, value) in table {
        let target = match name.as_str() {
            "keys" => &mut config.keys,
            "theme" => &mut config.theme,
            _ => {
                warnings.push(format!(
                    "config.toml: unknown setting {name} (known: {})",
                    TABLES.join(", ")
                ));
                continue;
            }
        };
        let Some(entries) = value.as_table() else {
            warnings.push(format!("config.toml: {name} must be a table, [{name}]"));
            continue;
        };
        for (key, value) in entries {
            match value.as_str() {
                Some(text) => {
                    target.insert(key.clone(), text.to_string());
                }
                None => warnings.push(format!("config.toml: {name}.{key} must be a string")),
            }
        }
    }
    (config, warnings)
}

/// Reads `config.toml` in `dir`. A missing file gives the defaults without a warning.
pub fn load(dir: &Path) -> (Config, Vec<String>) {
    let file = dir.join("config.toml");
    match std::fs::read_to_string(&file) {
        Ok(text) => parse(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Config::default(), Vec::new()),
        Err(e) => (
            Config::default(),
            vec![format!("{} cannot be read: {e}", file.display())],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_config_folder_follows_the_platform() {
        let env = |name: &str| match name {
            "XDG_CONFIG_HOME" => Some("/x/config".to_string()),
            "HOME" => Some("/home/me".to_string()),
            "APPDATA" => Some("C:\\Users\\me\\AppData\\Roaming".to_string()),
            _ => None,
        };
        assert_eq!(
            config_dir("linux", env),
            Some(PathBuf::from("/x/config/lazysvn"))
        );
        assert_eq!(
            config_dir("linux", |n| (n == "HOME").then(|| "/home/me".to_string())),
            Some(PathBuf::from("/home/me/.config/lazysvn"))
        );
        assert_eq!(
            config_dir("macos", env),
            Some(PathBuf::from(
                "/home/me/Library/Application Support/lazysvn"
            ))
        );
        assert_eq!(config_dir("linux", |_| None), None);
    }

    #[test]
    fn tables_are_read_and_the_rest_is_warned_about() {
        let (config, warnings) = parse(
            "[keys]\ncommit = \"C\"\nquit = 1\n[theme]\nborder = \"#ff0000\"\n[colors]\nx = \"y\"\n",
        );
        assert_eq!(config.keys.get("commit").map(String::as_str), Some("C"));
        assert_eq!(config.keys.len(), 1);
        assert_eq!(
            config.theme.get("border").map(String::as_str),
            Some("#ff0000")
        );
        assert_eq!(
            warnings,
            [
                "config.toml: unknown setting colors (known: keys, theme)",
                "config.toml: keys.quit must be a string",
            ]
        );
    }

    #[test]
    fn a_broken_file_keeps_the_defaults() {
        let (config, warnings) = parse("[keys\n");
        assert_eq!(config, Config::default());
        assert!(warnings[0].starts_with("config.toml cannot be read"));
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), (Config::default(), Vec::new()));
    }
}
