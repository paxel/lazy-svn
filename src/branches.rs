//! The standard layout of a project: `<root>/trunk`, `<root>/branches/<name>` and
//! `<root>/tags/<name>`.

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
    let url = url.trim_end_matches('/');
    let (scheme, rest) = url.split_once("://")?;
    let segments: Vec<&str> = rest.split('/').collect();
    // The first segment is the host, which is never a layout folder.
    let at = segments.iter().enumerate().skip(1).find_map(|(i, s)| {
        let named = segments.get(i.saturating_add(1)).is_some();
        match *s {
            "trunk" => Some(i),
            "branches" | "tags" if named => Some(i),
            _ => None,
        }
    })?;
    let root = segments.get(..at)?.join("/");
    Some(format!("{scheme}://{root}"))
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
    fn listings_keep_only_folders() {
        assert_eq!(folders("fix/\nREADME\nnew-ui/\n"), ["fix", "new-ui"]);
        assert_eq!(
            url_of("file:///r", BranchTab::Tags, "1.0"),
            "file:///r/tags/1.0"
        );
        assert_eq!(BranchTab::Branches.other(), BranchTab::Tags);
    }
}
