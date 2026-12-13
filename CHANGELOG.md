# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.9.0]

### Added
- Settings are read from `config.toml` in the config folder (`$XDG_CONFIG_HOME/lazysvn` on Linux, `~/Library/Application Support/lazysvn` on macOS, `%APPDATA%\lazysvn` on Windows); the command log names the file and warns about anything in it that is not used ([lsvn-1054](https://github.com/paxel/lazy-svn/issues/57)).
- Every key of the panels can be rebound in the `[keys]` table of `config.toml` (action name = key, like `commit = "ctrl-k"`); an unknown action, an unknown key or a key used twice gives a warning in the command log and keeps the default. `?` shows every action with its key, and the status line shows the keys in effect ([lsvn-1055](https://github.com/paxel/lazy-svn/issues/58)).
- The `[theme]` table of `config.toml` sets the colour of each role (`active_border`, `selected_row`, `diff_added`, `diff_removed`, `status_modified`, …) as a terminal colour name or `#rrggbb`; a bad value gives a warning in the command log and keeps the default ([lsvn-1056](https://github.com/paxel/lazy-svn/issues/59)).
- The checkout popup has a depth line (empty, files, immediates, infinity); `D` on a folder of the all-files list changes how much of it the working copy holds (`svn update --set-depth`), after a confirmation when the depth goes down ([lsvn-1057](https://github.com/paxel/lazy-svn/issues/60)).
- Started outside a working copy, lazysvn opens with the switch popup of panel [1] instead of stopping: pick a recent working copy, type a path, or check one out (URL, target folder, depth) into the folder it was started in ([lsvn-1058](https://github.com/paxel/lazy-svn/issues/61)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
