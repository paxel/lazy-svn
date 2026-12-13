# Older changes

Versions before the current one, newest first.

## [0.8.0] - 2026-12-13

### Added
- The Branches tab lists `trunk` first: Space switches the working copy back to it, Enter shows its log ([lsvn-1059](https://github.com/paxel/lazy-svn/issues/67)).
- `P` in the Files panel writes the changes of the marked files, or all local changes, to a patch file (`svn diff --git`); `F` shows what a patch file would change and applies it after a confirmation (`svn patch`) ([lsvn-1051](https://github.com/paxel/lazy-svn/issues/54)).
- A Stash panel [5] under the Log keeps local changes put aside with `s` in the Files panel (the marked files, or all changes), saved as patches in the state folder and reverted; Space puts the selected stash back and drops it, `d` drops it after a confirmation, and the main pane shows its patch. The command log is now [6] ([lsvn-1050](https://github.com/paxel/lazy-svn/issues/53)).
- The Files panel groups files under a header per changelist; `v` puts the marked files, or the selected one, into an existing changelist or a new one, and `c` on a changelist header commits only that changelist ([lsvn-1052](https://github.com/paxel/lazy-svn/issues/55)).
- `K` locks the marked files, or the selected one, with an optional comment, or gives back the locks this working copy holds; the Files panel marks locked files and files that need a lock (`svn:needs-lock`), and the main pane shows who holds a lock and why ([lsvn-1053](https://github.com/paxel/lazy-svn/issues/56)).

## [0.7.0] - 2026-12-13

### Added
- A third tab, Browse, in the Branches panel [3] lists the repository folder by folder: Enter goes into a folder, Backspace or `h` goes up, and the main pane shows the selected file; `v` shows the tree at the revision selected in the Log (`@N` in the tab title), or at HEAD again ([lsvn-1045](https://github.com/paxel/lazy-svn/issues/48)).
- `o` on a folder in the browser checks it out into a new working copy, which lazysvn switches to and remembers, or exports only its files; the same popup opens with Tab from the switch popup of panel [1] to check out any URL ([lsvn-1046](https://github.com/paxel/lazy-svn/issues/49)).
- `I` in the browser imports a local folder into the selected server folder, or into the folder shown, as a new folder named like the local one, with a log message (`svn import`) ([lsvn-1047](https://github.com/paxel/lazy-svn/issues/50)).
- `p` on a file or folder of the Files panel (folders through the all-files list) shows its properties in a popup, where they can be added, edited in `$EDITOR` and deleted; the change goes in with the next commit. `p` in the browser shows the properties on the server, read-only ([lsvn-1048](https://github.com/paxel/lazy-svn/issues/51)).
- External folders get their own mark, `X`, in the Files panel, and the main pane shows where they come from; `svn:externals` is edited with `p` like any other property ([lsvn-1049](https://github.com/paxel/lazy-svn/issues/52)).

## [0.6.0] - 2026-12-13

### Added
- A branch's log marks the revisions not merged into the working copy yet with `+`; `M` merges the selected revision, or the ones marked with Space, and offers `svn update` first when the working copy has mixed revisions ([lsvn-1041](https://github.com/paxel/lazy-svn/issues/44)).
- `M` on a branch merges all of it that is not merged yet (svn's automatic merge), after a confirmation naming how many revisions come in ([lsvn-1042](https://github.com/paxel/lazy-svn/issues/45)).
- `l` in the resolve popup steps aside for svn's resolver, where `l` starts the merge tool svn is set up with (`SVN_MERGE` or `merge-tool-cmd`); without one, a message says how to set it up ([lsvn-1043](https://github.com/paxel/lazy-svn/issues/46)).
- The Files panel tells tree conflicts apart: the main pane shows the conflict's description from `svn info`, and `R` steps aside for svn's interactive resolver ([lsvn-1044](https://github.com/paxel/lazy-svn/issues/47)).

### Changed
- When lazysvn steps aside for svn on the terminal, it says "lazysvn steps aside" instead of "svn needs a login", since a resolver runs there too ([lsvn-1043](https://github.com/paxel/lazy-svn/issues/46)).

## [0.5.0] - 2026-12-13

### Added
- A Branches panel [3] lists the branches and tags beside `trunk`, in two tabs switched with `[` and `]`; Enter shows the log of the selected one in the Log panel ([lsvn-1036](https://github.com/paxel/lazy-svn/issues/39)).
- Space on a branch or tag switches the working copy to it after a confirmation that says how many local changes go along ([lsvn-1037](https://github.com/paxel/lazy-svn/issues/40)).
- `n` in the Branches panel creates a branch or tag on the server from HEAD or from the revision selected in the Log; the working copy switches to a new branch, never to a new tag ([lsvn-1038](https://github.com/paxel/lazy-svn/issues/41)).
- `d` on a branch deletes it on the server with the log message typed in; tags cannot be deleted from lazysvn ([lsvn-1039](https://github.com/paxel/lazy-svn/issues/42)).
- `R` on the working copy panel [1] relocates the working copy to a repository root URL typed over the current one ([lsvn-1040](https://github.com/paxel/lazy-svn/issues/43)).

### Changed
- The Log panel is now [4] and the command log [5] ([lsvn-1036](https://github.com/paxel/lazy-svn/issues/39)).

## [0.4.0] - 2026-12-13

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

## [0.3.0] - 2026-12-13

### Added
- A command log under the main pane lists every svn command lazysvn runs and the first line of each error, and starts with the lazysvn and svn versions; `4` focuses it, `@` hides and shows it ([lsvn-1023](https://github.com/paxel/lazy-svn/issues/26)).
- Enter on the working copy panel opens a list of recently opened working copies, newest first, and a line to type any path; lazysvn switches to the one chosen (the list is kept in the state folder, `~/.local/state/lazysvn` on Linux) ([lsvn-1022](https://github.com/paxel/lazy-svn/issues/25)).
- `A` in the Files panel switches between the changes and every file of the working copy, read locally with `svn status -v`; unchanged files show their content ([lsvn-1024](https://github.com/paxel/lazy-svn/issues/27)).
- `m` in the Files panel renames or moves the selected file with `svn move`, from a popup with its path filled in ([lsvn-1025](https://github.com/paxel/lazy-svn/issues/28)).
- `i` in the Files panel adds the selected file to its folder's `svn:ignore`, from a popup with the name filled in that can be edited into a pattern such as `*.log` ([lsvn-1026](https://github.com/paxel/lazy-svn/issues/29)).
- `e` in the Files panel opens the selected file in `$EDITOR` and reloads when the editor exits ([lsvn-1027](https://github.com/paxel/lazy-svn/issues/30)).
- `C` runs `svn cleanup`, which removes stale working-copy locks and finishes interrupted operations ([lsvn-1028](https://github.com/paxel/lazy-svn/issues/31)).

## [0.2.0] - 2026-12-12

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

## [0.1.0] - 2026-12-12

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
