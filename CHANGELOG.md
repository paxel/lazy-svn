# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.5.0]

### Added
- A Branches panel [3] lists the branches and tags beside `trunk`, in two tabs switched with `[` and `]`; Enter shows the log of the selected one in the Log panel ([lsvn-1036](https://github.com/paxel/lazy-svn/issues/39)).
- Space on a branch or tag switches the working copy to it after a confirmation that says how many local changes go along ([lsvn-1037](https://github.com/paxel/lazy-svn/issues/40)).
- `n` in the Branches panel creates a branch or tag on the server from HEAD or from the revision selected in the Log; the working copy switches to a new branch, never to a new tag ([lsvn-1038](https://github.com/paxel/lazy-svn/issues/41)).
- `d` on a branch deletes it on the server with the log message typed in; tags cannot be deleted from lazysvn ([lsvn-1039](https://github.com/paxel/lazy-svn/issues/42)).
- `R` on the working copy panel [1] relocates the working copy to a repository root URL typed over the current one ([lsvn-1040](https://github.com/paxel/lazy-svn/issues/43)).

### Changed
- The Log panel is now [4] and the command log [5] ([lsvn-1036](https://github.com/paxel/lazy-svn/issues/39)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
