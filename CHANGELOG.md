# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.3.0]

### Added
- A command log under the main pane lists every svn command lazysvn runs and the first line of each error, and starts with the lazysvn and svn versions; `4` focuses it, `@` hides and shows it ([lsvn-1023](https://github.com/paxel/lazy-svn/issues/26)).
- Enter on the working copy panel opens a list of recently opened working copies, newest first, and a line to type any path; lazysvn switches to the one chosen (the list is kept in the state folder, `~/.local/state/lazysvn` on Linux) ([lsvn-1022](https://github.com/paxel/lazy-svn/issues/25)).
- `A` in the Files panel switches between the changes and every file of the working copy, read locally with `svn status -v`; unchanged files show their content ([lsvn-1024](https://github.com/paxel/lazy-svn/issues/27)).
- `m` in the Files panel renames or moves the selected file with `svn move`, from a popup with its path filled in ([lsvn-1025](https://github.com/paxel/lazy-svn/issues/28)).
- `i` in the Files panel adds the selected file to its folder's `svn:ignore`, from a popup with the name filled in that can be edited into a pattern such as `*.log` ([lsvn-1026](https://github.com/paxel/lazy-svn/issues/29)).
- `e` in the Files panel opens the selected file in `$EDITOR` and reloads when the editor exits ([lsvn-1027](https://github.com/paxel/lazy-svn/issues/30)).
- `C` runs `svn cleanup`, which removes stale working-copy locks and finishes interrupted operations ([lsvn-1028](https://github.com/paxel/lazy-svn/issues/31)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
