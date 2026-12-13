//! Parsers for the `--xml` output of `svn status`, `svn info` and `svn log`.

use roxmltree::{Document, Node};

use super::{Result, SvnError};

/// The state of one entry in `svn status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Modified,
    Added,
    Deleted,
    Replaced,
    Unversioned,
    Missing,
    Conflicted,
    /// A tree conflict: the path was changed in one place and moved, deleted or added in
    /// the other.
    TreeConflict,
    Obstructed,
    /// A folder brought in from elsewhere by the `svn:externals` of its parent.
    External,
    /// Unchanged; only listed when every file is asked for.
    Normal,
    Other(String),
}

impl Item {
    /// The letter `svn status` prints in its first column.
    pub fn letter(&self) -> char {
        match self {
            Item::Modified => 'M',
            Item::Added => 'A',
            Item::Deleted => 'D',
            Item::Replaced => 'R',
            Item::Unversioned => '?',
            Item::Missing => '!',
            Item::Conflicted | Item::TreeConflict => 'C',
            Item::Obstructed => '~',
            Item::External => 'X',
            Item::Normal | Item::Other(_) => ' ',
        }
    }
}

/// One changed or unversioned path of the working copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStatus {
    pub path: String,
    pub item: Item,
    /// The changelist the path is in.
    pub changelist: Option<String>,
    /// The lock this working copy holds on the path.
    pub lock: Option<Lock>,
    /// The file waits for a lock before it can be edited (`svn:needs-lock`): svn keeps
    /// it read-only until then.
    pub needs_lock: bool,
    /// Added with history: the target of a copy or a move.
    pub copied: bool,
}

/// A lock on a file in the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lock {
    pub owner: String,
    pub comment: String,
}

/// The `<lock>` child of `node`, if it has one.
fn read_lock(node: Node<'_, '_>) -> Option<Lock> {
    child(node, "lock").map(|lock| Lock {
        owner: child_text(lock, "owner"),
        comment: child_text(lock, "comment"),
    })
}

/// Reads the lock of `svn info --xml` on one path; `None` when it has none.
pub fn parse_lock(text: &str) -> Result<Option<Lock>> {
    let doc = document(text)?;
    Ok(doc
        .descendants()
        .find(|n| n.has_tag_name("entry"))
        .and_then(read_lock))
}

impl FileStatus {
    /// A path in no changelist.
    pub fn new(path: impl Into<String>, item: Item) -> Self {
        FileStatus {
            path: path.into(),
            item,
            changelist: None,
            lock: None,
            needs_lock: false,
            copied: false,
        }
    }
}

/// What `svn info` says about the working copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub url: String,
    pub relative_url: String,
    pub root: String,
    /// The repository's UUID, the same for every checkout of it.
    pub uuid: String,
    pub revision: u64,
}

/// One property of a file or folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    pub name: String,
    pub value: String,
}

/// One path a revision changed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChangedPath {
    pub action: String,
    pub path: String,
}

/// One revision of `svn log`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LogEntry {
    pub revision: u64,
    pub author: String,
    pub date: String,
    pub message: String,
    pub paths: Vec<ChangedPath>,
}

fn document(text: &str) -> Result<Document<'_>> {
    Document::parse(text).map_err(|e| SvnError::Parse(e.to_string()))
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|n| n.has_tag_name(name))
}

fn child_text(node: Node<'_, '_>, name: &str) -> String {
    child(node, name)
        .and_then(|n| n.text())
        .unwrap_or_default()
        .to_string()
}

fn revision(node: Node<'_, '_>) -> Result<u64> {
    node.attribute("revision")
        .and_then(|r| r.parse().ok())
        .ok_or_else(|| SvnError::Parse(format!("<{}> without revision", node.tag_name().name())))
}

/// Reads `svn status --xml`: the changed and unversioned paths.
pub fn parse_status(text: &str) -> Result<Vec<FileStatus>> {
    read_status(text, false)
}

/// Reads `svn status -v --xml`: every path of the working copy, unchanged ones as
/// [`Item::Normal`].
pub fn parse_status_all(text: &str) -> Result<Vec<FileStatus>> {
    read_status(text, true)
}

fn read_status(text: &str, all: bool) -> Result<Vec<FileStatus>> {
    let doc = document(text)?;
    let mut files = Vec::new();
    // An external's folder is listed again as the top of its own target.
    let mut externals = std::collections::HashSet::new();
    for entry in doc.descendants().filter(|n| n.has_tag_name("entry")) {
        let Some(status) = child(entry, "wc-status") else {
            continue;
        };
        let props_modified = matches!(status.attribute("props"), Some("modified" | "conflicted"));
        let lock = read_lock(status);
        let item = match status.attribute("item").unwrap_or_default() {
            _ if status.attribute("tree-conflicted") == Some("true") => Item::TreeConflict,
            "modified" => Item::Modified,
            "added" => Item::Added,
            "deleted" => Item::Deleted,
            "replaced" => Item::Replaced,
            "unversioned" => Item::Unversioned,
            "missing" => Item::Missing,
            "conflicted" => Item::Conflicted,
            "obstructed" => Item::Obstructed,
            "external" => Item::External,
            _ if status.attribute("props") == Some("conflicted") => Item::Conflicted,
            "normal" if props_modified => Item::Modified,
            // A locked file is listed, so its lock can be seen and given back.
            "normal" if all || lock.is_some() => Item::Normal,
            "normal" | "none" | "ignored" => continue,
            other => Item::Other(other.to_string()),
        };
        let path = entry.attribute("path").unwrap_or_default().to_string();
        if item == Item::External {
            externals.insert(path.clone());
        } else if externals.contains(&path) {
            continue;
        }
        // Paths in a changelist are listed under it instead of under a target.
        let changelist = entry
            .parent()
            .filter(|p| p.has_tag_name("changelist"))
            .and_then(|p| p.attribute("name"))
            .map(str::to_string);
        files.push(FileStatus {
            path,
            item,
            changelist,
            lock,
            needs_lock: false,
            copied: status.attribute("copied") == Some("true"),
        });
    }
    Ok(files)
}

/// Reads `svn info --xml`.
pub fn parse_info(text: &str) -> Result<Info> {
    let doc = document(text)?;
    let entry = doc
        .descendants()
        .find(|n| n.has_tag_name("entry"))
        .ok_or_else(|| SvnError::Parse("svn info without <entry>".to_string()))?;
    let repository = child(entry, "repository");
    let root = repository
        .map(|r| child_text(r, "root"))
        .unwrap_or_default();
    let uuid = repository
        .map(|r| child_text(r, "uuid"))
        .unwrap_or_default();
    Ok(Info {
        url: child_text(entry, "url"),
        relative_url: child_text(entry, "relative-url"),
        root,
        uuid,
        revision: revision(entry)?,
    })
}

/// Reads `svn log --xml -v`.
pub fn parse_log(text: &str) -> Result<Vec<LogEntry>> {
    let doc = document(text)?;
    doc.descendants()
        .filter(|n| n.has_tag_name("logentry"))
        .map(|entry| {
            let paths = child(entry, "paths")
                .map(|paths| {
                    paths
                        .children()
                        .filter(|n| n.has_tag_name("path"))
                        .map(|p| ChangedPath {
                            action: p.attribute("action").unwrap_or_default().to_string(),
                            path: p.text().unwrap_or_default().to_string(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            Ok(LogEntry {
                revision: revision(entry)?,
                author: child_text(entry, "author"),
                date: child_text(entry, "date"),
                message: child_text(entry, "msg"),
                paths,
            })
        })
        .collect()
}

/// Reads `svn proplist -v --xml` of one target.
pub fn parse_properties(text: &str) -> Result<Vec<Property>> {
    let doc = document(text)?;
    Ok(doc
        .descendants()
        .filter(|n| n.has_tag_name("property"))
        .map(|p| Property {
            name: p.attribute("name").unwrap_or_default().to_string(),
            value: p.text().unwrap_or_default().to_string(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_external_folder_is_listed_once_with_its_own_mark() {
        let entry = |path: &str, item: &str| {
            format!(r#"<entry path="{path}"><wc-status item="{item}" props="none"/></entry>"#)
        };
        let text = format!(
            "<status><target path=\".\">{}{}{}</target><target path=\"ext\">{}</target></status>",
            entry(".", "normal"),
            entry("ext", "external"),
            entry("ext/f", "unversioned"),
            entry("ext", "normal"),
        );
        let all = parse_status_all(&text).unwrap();
        let got: Vec<(&str, char)> = all
            .iter()
            .map(|f| (f.path.as_str(), f.item.letter()))
            .collect();
        assert_eq!(got, [(".", ' '), ("ext", 'X'), ("ext/f", '?')]);
        let changes = parse_status(&text).unwrap();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].item, Item::External);
    }

    #[test]
    fn properties_keep_their_names_and_values() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<properties>
<target path="src">
<property name="svn:ignore">*.o
build
</property>
<property name="owner">me &amp; you</property>
</target>
</properties>"#;
        assert_eq!(
            parse_properties(text).unwrap(),
            [
                Property {
                    name: "svn:ignore".into(),
                    value: "*.o\nbuild\n".into()
                },
                Property {
                    name: "owner".into(),
                    value: "me & you".into()
                },
            ]
        );
        assert_eq!(parse_properties("<properties/>").unwrap(), []);
    }

    #[test]
    fn status_lists_changed_and_unversioned_files() {
        let files = parse_status(include_str!("fixtures/status.xml")).unwrap();
        let got: Vec<(&str, Item)> = files
            .iter()
            .map(|f| (f.path.as_str(), f.item.clone()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("a.txt", Item::Modified),
                ("gone.txt", Item::Deleted),
                ("new.txt", Item::Added),
                ("untracked.txt", Item::Unversioned),
            ]
        );
    }

    #[test]
    fn status_tells_tree_conflicts_apart() {
        let text = r#"<?xml version="1.0"?><status><target path=".">
            <entry path="a.txt"><wc-status item="missing" tree-conflicted="true" props="none"/></entry>
            </target></status>"#;
        let files = parse_status(text).unwrap();
        assert_eq!(files[0].item, Item::TreeConflict);
        assert_eq!(files[0].item.letter(), 'C');
    }

    #[test]
    fn status_marks_conflicts() {
        let files = parse_status(include_str!("fixtures/status-conflict.xml")).unwrap();
        assert_eq!(files[0].path, "a.txt");
        assert_eq!(files[0].item, Item::Conflicted);
        assert_eq!(files[0].item.letter(), 'C');
        assert_eq!(files.len(), 4);
    }

    #[test]
    fn status_shows_property_changes_as_modified() {
        let xml = r#"<status><target path="."><entry path="p"><wc-status item="normal" props="modified" revision="1"/></entry></target></status>"#;
        let files = parse_status(xml).unwrap();
        assert_eq!(files, vec![FileStatus::new("p", Item::Modified)]);
    }

    #[test]
    fn status_names_the_changelist_of_a_path() {
        let xml = r#"<status><target path="."><entry path="b"><wc-status item="modified" props="none" revision="1"/></entry></target><changelist name="feat"><entry path="a"><wc-status item="modified" props="none" revision="1"/></entry></changelist></status>"#;
        let files = parse_status(xml).unwrap();
        assert_eq!(files[0], FileStatus::new("b", Item::Modified));
        assert_eq!(files[1].path, "a");
        assert_eq!(files[1].changelist.as_deref(), Some("feat"));
    }

    #[test]
    fn a_locked_file_is_listed_with_its_lock() {
        let xml = r#"<status><target path="."><entry path="a"><wc-status item="normal" props="normal" revision="1"><lock><token>t</token><owner>me</owner><comment>mine now</comment></lock></wc-status></entry></target></status>"#;
        let files = parse_status(xml).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].item, Item::Normal);
        assert_eq!(
            files[0].lock,
            Some(Lock {
                owner: "me".into(),
                comment: "mine now".into()
            })
        );
        let info = r#"<info><entry path="b" kind="file"><url>file:///r/b</url><lock><owner>bob</owner><comment>bob has b</comment></lock></entry></info>"#;
        assert_eq!(
            parse_lock(info).unwrap().map(|l| l.owner),
            Some("bob".into())
        );
        assert_eq!(
            parse_lock("<info><entry path=\"b\"/></info>").unwrap(),
            None
        );
    }

    #[test]
    fn status_skips_unchanged_entries() {
        let xml = r#"<status><target path="."><entry path="p"><wc-status item="normal" props="none" revision="1"/></entry></target></status>"#;
        assert!(parse_status(xml).unwrap().is_empty());
    }

    #[test]
    fn status_of_every_file_keeps_unchanged_ones() {
        let xml = r#"<status><target path="."><entry path="."><wc-status item="normal" props="none" revision="1"/></entry><entry path="a.txt"><wc-status item="modified" props="none" revision="1"/></entry><entry path="ext"><wc-status item="external" props="none"/></entry><entry path="i.log"><wc-status item="ignored" props="none"/></entry></target></status>"#;
        let files = parse_status_all(xml).unwrap();
        assert_eq!(
            files,
            vec![
                FileStatus::new(".", Item::Normal),
                FileStatus::new("a.txt", Item::Modified),
                FileStatus::new("ext", Item::External),
            ]
        );
        assert_eq!(Item::Normal.letter(), ' ');
        assert_eq!(parse_status(xml).unwrap().len(), 2);
    }

    #[test]
    fn info_reads_url_and_revision() {
        let info = parse_info(include_str!("fixtures/info.xml")).unwrap();
        assert_eq!(info.url, "file:///tmp/repo/trunk");
        assert_eq!(info.relative_url, "^/trunk");
        assert_eq!(info.root, "file:///tmp/repo");
        assert_eq!(info.uuid, "1280617a-0d77-4d1c-9834-544e47f3f0e5");
        assert_eq!(info.revision, 1);
    }

    #[test]
    fn log_reads_entries_with_paths() {
        let log = parse_log(include_str!("fixtures/log.xml")).unwrap();
        let revisions: Vec<u64> = log.iter().map(|e| e.revision).collect();
        assert_eq!(revisions, vec![3, 2, 1]);
        assert_eq!(log[1].author, "alice");
        assert_eq!(log[1].message, "Add a\n\nwith body");
        assert_eq!(
            log[1].paths,
            vec![ChangedPath {
                action: "A".into(),
                path: "/trunk/a.txt".into()
            }]
        );
    }

    #[test]
    fn broken_xml_is_a_parse_error() {
        assert!(matches!(parse_log("<log>"), Err(SvnError::Parse(_))));
    }
}
