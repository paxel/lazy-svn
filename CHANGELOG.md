# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.3.0]

### Added
- A command log under the main pane lists every svn command lazysvn runs and the first line of each error, and starts with the lazysvn and svn versions; `4` focuses it, `@` hides and shows it ([lsvn-1023](https://github.com/paxel/lazy-svn/issues/26)).
- Enter on the working copy panel opens a list of recently opened working copies, newest first, and a line to type any path; lazysvn switches to the one chosen (the list is kept in the state folder, `~/.local/state/lazysvn` on Linux) ([lsvn-1022](https://github.com/paxel/lazy-svn/issues/25)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
