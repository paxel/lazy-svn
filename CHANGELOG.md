# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.2.0]

### Added
- Enter or `l` moves into the main pane, where `j`/`k` scroll the diff or the revision line by line; Esc or `h` goes back ([lsvn-1012](https://github.com/paxel/lazy-svn/issues/14)).
- `g`/Home and `G`/End jump to the first and last row, Ctrl-d/Ctrl-u move half a page, in the lists and in the main pane ([lsvn-1013](https://github.com/paxel/lazy-svn/issues/15)).
- `/` filters the Files list by path and the Log by message, author or revision, ignoring case; Esc clears the filter ([lsvn-1014](https://github.com/paxel/lazy-svn/issues/16)).
- Moving through the Files list runs `svn diff` only once per file until `r` or a change to the working copy ([lsvn-1018](https://github.com/paxel/lazy-svn/issues/20)).
- The log is kept on disk per repository in the cache folder (`~/.cache/lazysvn` on Linux), so a start shows it at once and asks the server only for newer revisions ([lsvn-1019](https://github.com/paxel/lazy-svn/issues/21)).
- `--no-cache` neither reads nor writes the stored log for that start ([lsvn-1021](https://github.com/paxel/lazy-svn/issues/23)).
- `R` in the Log panel drops the stored log and reads it again from the server, for log messages edited after the commit ([lsvn-1020](https://github.com/paxel/lazy-svn/issues/22)).
- Enter in the Log filter searches the whole history on the server (`svn log --search`), and Esc goes back to the log ([lsvn-1015](https://github.com/paxel/lazy-svn/issues/17)).
- Mouse support: a click focuses a panel and selects a row, a click on the main pane focuses it, and the wheel scrolls the list or the main pane under the pointer ([lsvn-1016](https://github.com/paxel/lazy-svn/issues/18)).
- `--no-mouse` leaves the mouse to the terminal, so text can be selected and copied by dragging ([lsvn-1017](https://github.com/paxel/lazy-svn/issues/19)).

### Fixed
- Scrolling to the end of a log whose length is a multiple of 100 no longer shows svn error E195012 ([lsvn-1019](https://github.com/paxel/lazy-svn/issues/21)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
