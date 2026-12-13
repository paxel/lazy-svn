# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.8.0]

### Added
- The Branches tab lists `trunk` first: Space switches the working copy back to it, Enter shows its log ([lsvn-1059](https://github.com/paxel/lazy-svn/issues/67)).
- `P` in the Files panel writes the changes of the marked files, or all local changes, to a patch file (`svn diff --git`); `F` shows what a patch file would change and applies it after a confirmation (`svn patch`) ([lsvn-1051](https://github.com/paxel/lazy-svn/issues/54)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
