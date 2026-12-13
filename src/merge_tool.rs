//! Whether svn has a merge tool for its interactive resolver to start.

use std::path::PathBuf;

/// What to do when no merge tool is set up.
pub const HOW_TO_SET_UP: &str = "No merge tool is set up for svn: set SVN_MERGE, or merge-tool-cmd in the [helpers] section of svn's config file.";

/// svn's own config file: `%APPDATA%\Subversion\config` on Windows,
/// `~/.subversion/config` elsewhere.
pub fn config_file(os: &str, env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    match os {
        "windows" => env("APPDATA").map(|dir| PathBuf::from(dir).join("Subversion").join("config")),
        _ => env("HOME").map(|home| PathBuf::from(home).join(".subversion").join("config")),
    }
}

/// Whether `SVN_MERGE` (`svn_merge`) or the `merge-tool-cmd` of the config file's
/// `[helpers]` section (`config`) names a merge tool.
pub fn has_merge_tool(svn_merge: Option<&str>, config: Option<&str>) -> bool {
    if svn_merge.is_some_and(|tool| !tool.trim().is_empty()) {
        return true;
    }
    let mut in_helpers = false;
    for line in config.unwrap_or_default().lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_helpers = line == "[helpers]";
        } else if in_helpers
            && let Some((key, value)) = line.split_once(['=', ':'])
            && key.trim() == "merge-tool-cmd"
            && !value.trim().is_empty()
        {
            return true;
        }
    }
    false
}

/// Whether this machine's svn has a merge tool set up, in `SVN_MERGE`, the user's
/// config file or the system's (`/etc/subversion/config`).
pub fn is_set_up() -> bool {
    let env = |name: &str| std::env::var(name).ok();
    let user = config_file(std::env::consts::OS, env);
    let system =
        (std::env::consts::OS != "windows").then(|| PathBuf::from("/etc/subversion/config"));
    let config: String = [user, system]
        .into_iter()
        .flatten()
        .filter_map(|file| std::fs::read_to_string(file).ok())
        .collect::<Vec<_>>()
        .join("\n");
    has_merge_tool(env("SVN_MERGE").as_deref(), Some(&config))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svn_merge_or_merge_tool_cmd_in_helpers_names_a_tool() {
        assert!(has_merge_tool(Some("meld"), None));
        assert!(!has_merge_tool(Some(" "), None));
        let config = "[auth]\nmerge-tool-cmd = no\n[helpers]\n# merge-tool-cmd = old\nmerge-tool-cmd = kdiff3-wrap\n";
        assert!(has_merge_tool(None, Some(config)));
        assert!(!has_merge_tool(None, Some("[auth]\nmerge-tool-cmd = no\n")));
        assert!(!has_merge_tool(
            None,
            Some("[helpers]\n# merge-tool-cmd = meld\n")
        ));
        assert!(!has_merge_tool(None, None));
        assert!(has_merge_tool(
            None,
            Some("[helpers]\nmerge-tool-cmd: meld\n")
        ));
    }

    #[test]
    fn the_config_file_is_in_the_home_or_appdata() {
        let env = |name: &str| match name {
            "HOME" => Some("/home/u".to_string()),
            "APPDATA" => Some("C:\\Users\\u\\AppData\\Roaming".to_string()),
            _ => None,
        };
        assert_eq!(
            config_file("linux", env),
            Some(PathBuf::from("/home/u/.subversion/config"))
        );
        assert!(config_file("windows", env).is_some_and(|f| f.ends_with("Subversion/config")));
    }
}
