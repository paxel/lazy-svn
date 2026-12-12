# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.1.0]

### Added
- `lazysvn` command that opens a terminal UI for the Subversion working copy in the current directory; `q` quits ([lsvn-1000](https://github.com/paxel/lazy-svn/issues/1)).
- Reads the working copy through the `svn` command-line client, which must be installed ([lsvn-1001](https://github.com/paxel/lazy-svn/issues/2)).
- lazygit-style layout: working copy, Files and Log panels on the left, a main pane on the right, Tab or `1`–`3` to switch panels, `r` to reload ([lsvn-1002](https://github.com/paxel/lazy-svn/issues/3)).
- Files panel with the status of every changed or unversioned file; the main pane shows the coloured diff of the selected file, or the content of an unversioned one ([lsvn-1003](https://github.com/paxel/lazy-svn/issues/4)).
- Log panel with the history of the checked-out path, read 100 revisions at a time as you scroll; the main pane shows the selected revision's message and changed paths ([lsvn-1004](https://github.com/paxel/lazy-svn/issues/5)).
- Commit from the UI: Space marks files, `c` opens a popup for the message, and the commit takes the marked files (adding unversioned ones first) or every change when nothing is marked ([lsvn-1005](https://github.com/paxel/lazy-svn/issues/6)).
- Add (`a`), delete (`d`) and revert (`x`, after a confirmation) the marked files or the selected one, and update the working copy (`u`) ([lsvn-1006](https://github.com/paxel/lazy-svn/issues/7)).
- Resolve a conflicted file with `R`: keep mine, take theirs, or mark it resolved after editing it in `$EDITOR` ([lsvn-1007](https://github.com/paxel/lazy-svn/issues/8)).
- When the server asks for a login or certificate trust, lazysvn steps aside and runs the `svn` command interactively, then returns ([lsvn-1008](https://github.com/paxel/lazy-svn/issues/9)).
- Install with Homebrew on macOS and Linux, Scoop on Windows, or from the binaries of the GitHub release ([lsvn-1009](https://github.com/paxel/lazy-svn/issues/10)).
- `lazysvn --help` and `lazysvn --version` ([lsvn-1010](https://github.com/paxel/lazy-svn/issues/12)).
- `--svn <PATH>` runs a particular svn binary instead of `svn` from `PATH` ([lsvn-1011](https://github.com/paxel/lazy-svn/issues/13)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
