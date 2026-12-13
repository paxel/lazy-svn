//! The repository browser: the server's tree, read folder by folder with `svn list`.

/// One file or folder of a listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
}

/// Where the browser is and what it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Browse {
    /// The folder shown, relative to the repository root: empty at the root, `trunk/src`
    /// below it.
    pub path: String,
    /// The revision the tree is shown at; `None` shows HEAD.
    pub revision: Option<u64>,
    /// The entries of the folder, or why they could not be read.
    pub entries: Result<Vec<Entry>, String>,
    pub selected: usize,
    /// The folder has been read since the browser opened it or the working copy changed.
    pub read: bool,
}

impl Default for Browse {
    fn default() -> Self {
        Browse {
            path: String::new(),
            revision: None,
            entries: Ok(Vec::new()),
            selected: 0,
            read: false,
        }
    }
}

impl Browse {
    /// The entries shown; none while they could not be read.
    pub fn shown(&self) -> &[Entry] {
        match &self.entries {
            Ok(entries) => entries,
            Err(_) => &[],
        }
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        self.shown().get(self.selected)
    }

    /// The path of `name` in the folder shown, relative to the repository root.
    pub fn child(&self, name: &str) -> String {
        if self.path.is_empty() {
            name.to_string()
        } else {
            format!("{}/{name}", self.path)
        }
    }
}

/// The entries of `svn list` output; folders end with `/` there.
pub fn entries(listing: &str) -> Vec<Entry> {
    listing
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| match l.strip_suffix('/') {
            Some(name) => Entry {
                name: name.to_string(),
                folder: true,
            },
            None => Entry {
                name: l.to_string(),
                folder: false,
            },
        })
        .collect()
}

/// The URL of `path`, relative to the repository `root`.
pub fn url(root: &str, path: &str) -> String {
    let root = root.trim_end_matches('/');
    if path.is_empty() {
        root.to_string()
    } else {
        format!("{root}/{path}")
    }
}

/// `url` pinned to `revision`, or `url` itself at HEAD.
pub fn pinned(url: &str, revision: Option<u64>) -> String {
    match revision {
        Some(revision) => format!("{url}@{revision}"),
        None => url.to_string(),
    }
}

/// The folder above `path` and the name of `path` in it: `("trunk", "src")` for
/// `trunk/src`, `("", "trunk")` for `trunk`.
pub fn parent(path: &str) -> (String, String) {
    match path.rsplit_once('/') {
        Some((parent, name)) => (parent.to_string(), name.to_string()),
        None => (String::new(), path.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listing_tells_folders_from_files() {
        assert_eq!(
            entries("branches/\nREADME\ntrunk/\n\n"),
            [
                Entry {
                    name: "branches".into(),
                    folder: true
                },
                Entry {
                    name: "README".into(),
                    folder: false
                },
                Entry {
                    name: "trunk".into(),
                    folder: true
                },
            ]
        );
    }

    #[test]
    fn paths_join_and_split_below_the_root() {
        assert_eq!(url("file:///r/", ""), "file:///r");
        assert_eq!(url("file:///r", "trunk/src"), "file:///r/trunk/src");
        assert_eq!(pinned("file:///r/trunk", Some(4)), "file:///r/trunk@4");
        assert_eq!(pinned("file:///r/trunk", None), "file:///r/trunk");
        assert_eq!(parent("trunk/src"), ("trunk".into(), "src".into()));
        assert_eq!(parent("trunk"), (String::new(), "trunk".into()));
        let mut browse = Browse::default();
        assert_eq!(browse.child("trunk"), "trunk");
        browse.path = "trunk".into();
        assert_eq!(browse.child("src"), "trunk/src");
    }

    #[test]
    fn an_unreadable_folder_shows_nothing() {
        let browse = Browse {
            entries: Err("svn: E170000: no such path".into()),
            ..Browse::default()
        };
        assert!(browse.shown().is_empty());
        assert_eq!(browse.selected_entry(), None);
    }
}
