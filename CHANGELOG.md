# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.7.0]

### Added
- A third tab, Browse, in the Branches panel [3] lists the repository folder by folder: Enter goes into a folder, Backspace or `h` goes up, and the main pane shows the selected file; `v` shows the tree at the revision selected in the Log (`@N` in the tab title), or at HEAD again ([lsvn-1045](https://github.com/paxel/lazy-svn/issues/48)).
- `o` on a folder in the browser checks it out into a new working copy, which lazysvn switches to and remembers, or exports only its files; the same popup opens with Tab from the switch popup of panel [1] to check out any URL ([lsvn-1046](https://github.com/paxel/lazy-svn/issues/49)).
- `I` in the browser imports a local folder into the selected server folder, or into the folder shown, as a new folder named like the local one, with a log message (`svn import`) ([lsvn-1047](https://github.com/paxel/lazy-svn/issues/50)).
- `p` on a file or folder of the Files panel (folders through the all-files list) shows its properties in a popup, where they can be added, edited in `$EDITOR` and deleted; the change goes in with the next commit. `p` in the browser shows the properties on the server, read-only ([lsvn-1048](https://github.com/paxel/lazy-svn/issues/51)).
- External folders get their own mark, `X`, in the Files panel, and the main pane shows where they come from; `svn:externals` is edited with `p` like any other property ([lsvn-1049](https://github.com/paxel/lazy-svn/issues/52)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
