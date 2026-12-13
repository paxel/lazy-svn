//! The standard layout of a project: `<root>/trunk`, `<root>/branches/<name>` and
//! `<root>/tags/<name>`.

/// The first row of the Branches tab, which stands for `<root>/trunk`.
pub const TRUNK: &str = "trunk";

/// Which list the Branches panel shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BranchTab {
    #[default]
    Branches,
    Tags,
}

impl BranchTab {
    /// The folder under the project root that holds the list.
    pub fn folder(self) -> &'static str {
        match self {
            BranchTab::Branches => "branches",
            BranchTab::Tags => "tags",
        }
    }

    /// The other tab: `[` and `]` switch between the two.
    pub fn other(self) -> BranchTab {
        match self {
            BranchTab::Branches => BranchTab::Tags,
            BranchTab::Tags => BranchTab::Branches,
        }
    }
}

/// The project root of `url`: the part before `/trunk`, `/branches/<name>` or
/// `/tags/<name>`. `None` when the URL has none of them.
pub fn project_root(url: &str) -> Option<String> {
    split(url).map(|parts| parts.root)
}

/// The URL of the line `url` is in, `<root>/trunk` or `<root>/branches/<name>`, and the
/// path of `url` inside it, empty at the top: `src/ui` for `<root>/trunk/src/ui`.
pub fn line_and_inner(url: &str) -> Option<(String, String)> {
    split(url).map(|parts| (parts.line, parts.inner))
}

struct Parts {
    root: String,
    line: String,
    inner: String,
}

fn split(url: &str) -> Option<Parts> {
    let url = url.trim_end_matches('/');
    let (scheme, rest) = url.split_once("://")?;
    let segments: Vec<&str> = rest.split('/').collect();
    // The first segment is the host, which is never a layout folder.
    let (at, length) = segments.iter().enumerate().skip(1).find_map(|(i, s)| {
        let named = segments.get(i.saturating_add(1)).is_some();
        match *s {
            "trunk" => Some((i, 1)),
            "branches" | "tags" if named => Some((i, 2)),
            _ => None,
        }
    })?;
    let end = at.saturating_add(length);
    let join = |part: Option<&[&str]>| part.map(|p| p.join("/")).unwrap_or_default();
    Some(Parts {
        root: format!("{scheme}://{}", join(segments.get(..at))),
        line: format!("{scheme}://{}", join(segments.get(..end))),
        inner: join(segments.get(end..)),
    })
}

/// The URL of branch or tag `name` under the project `root`.
pub fn url_of(root: &str, tab: BranchTab, name: &str) -> String {
    format!("{root}/{}/{name}", tab.folder())
}

/// The folders in the output of `svn list`, without their trailing `/`.
pub fn folders(listing: &str) -> Vec<String> {
    listing
        .lines()
        .filter_map(|l| l.strip_suffix('/'))
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_root_is_found_from_trunk_a_branch_or_a_tag() {
        let root = Some("https://host/svn/project".to_string());
        assert_eq!(project_root("https://host/svn/project/trunk"), root);
        assert_eq!(project_root("https://host/svn/project/trunk/src/"), root);
        assert_eq!(project_root("https://host/svn/project/branches/fix"), root);
        assert_eq!(project_root("https://host/svn/project/tags/1.0/docs"), root);
        assert_eq!(
            project_root("file:///tmp/repo/trunk"),
            Some("file:///tmp/repo".to_string())
        );
    }

    #[test]
    fn a_url_without_the_layout_has_no_root() {
        assert_eq!(project_root("https://host/svn/project"), None);
        assert_eq!(project_root("https://host/svn/project/branches"), None);
        assert_eq!(project_root("https://trunk/svn"), None);
        assert_eq!(project_root("https://host/svn/trunk-tools/x"), None);
        assert_eq!(project_root("not a url"), None);
    }

    #[test]
    fn a_url_splits_into_its_line_and_the_path_inside() {
        assert_eq!(
            line_and_inner("https://h/p/trunk/src/ui"),
            Some(("https://h/p/trunk".to_string(), "src/ui".to_string()))
        );
        assert_eq!(
            line_and_inner("https://h/p/branches/fix/"),
            Some(("https://h/p/branches/fix".to_string(), String::new()))
        );
    }

    #[test]
    fn listings_keep_only_folders() {
        assert_eq!(folders("fix/\nREADME\nnew-ui/\n"), ["fix", "new-ui"]);
        assert_eq!(
            url_of("file:///r", BranchTab::Tags, "1.0"),
            "file:///r/tags/1.0"
        );
        assert_eq!(BranchTab::Branches.other(), BranchTab::Tags);
    }
}
