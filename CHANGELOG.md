# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.8.0]

### Added
- The Branches tab lists `trunk` first: Space switches the working copy back to it, Enter shows its log ([lsvn-1059](https://github.com/paxel/lazy-svn/issues/67)).
- `P` in the Files panel writes the changes of the marked files, or all local changes, to a patch file (`svn diff --git`); `F` shows what a patch file would change and applies it after a confirmation (`svn patch`) ([lsvn-1051](https://github.com/paxel/lazy-svn/issues/54)).
- A Stash panel [5] under the Log keeps local changes put aside with `s` in the Files panel (the marked files, or all changes), saved as patches in the state folder and reverted; Space puts the selected stash back and drops it, `d` drops it after a confirmation, and the main pane shows its patch. The command log is now [6] ([lsvn-1050](https://github.com/paxel/lazy-svn/issues/53)).
- The Files panel groups files under a header per changelist; `v` puts the marked files, or the selected one, into an existing changelist or a new one, and `c` on a changelist header commits only that changelist ([lsvn-1052](https://github.com/paxel/lazy-svn/issues/55)).
- `K` locks the marked files, or the selected one, with an optional comment, or gives back the locks this working copy holds; the Files panel marks locked files and files that need a lock (`svn:needs-lock`), and the main pane shows who holds a lock and why ([lsvn-1053](https://github.com/paxel/lazy-svn/issues/56)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
