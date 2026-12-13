# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.4.0]

### Added
- Enter on a revision in the Log lists the paths it changed, and the main pane shows the diff of the selected path in that revision; Esc goes back to the revisions ([lsvn-1029](https://github.com/paxel/lazy-svn/issues/32)).
- `L` on a file in the Files panel, or on a path of an open revision, shows that file's history in the Log panel; Esc goes back to the full log ([lsvn-1030](https://github.com/paxel/lazy-svn/issues/33)).
- `b` on a file, or on a path of an open revision, shows `svn blame` in the main pane: the revision, author and text of each line ([lsvn-1031](https://github.com/paxel/lazy-svn/issues/34)).
- `W` in the Log marks the selected revision as the base; every other revision then shows the diff from the base to it, until Esc ([lsvn-1032](https://github.com/paxel/lazy-svn/issues/35)).
- `U` on a revision in the Log updates what the Log shows to that revision, the whole working copy or the file whose history is open, after a confirmation ([lsvn-1033](https://github.com/paxel/lazy-svn/issues/36)).
- `t` in the Log takes back the changes of the selected revision, or of one path of an open revision, as local changes (a reverse merge), after a confirmation ([lsvn-1034](https://github.com/paxel/lazy-svn/issues/37)).
- `w` on a revision in the Log edits its log message on the server; when the repository has no `pre-revprop-change` hook, lazysvn says so ([lsvn-1035](https://github.com/paxel/lazy-svn/issues/38)).

### Changed
- In the Log, Enter opens the revision's changed paths instead of focusing the main pane; `l` still focuses it ([lsvn-1029](https://github.com/paxel/lazy-svn/issues/32)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
