# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.9.0]

### Added
- Settings are read from `config.toml` in the config folder (`$XDG_CONFIG_HOME/lazysvn` on Linux, `~/Library/Application Support/lazysvn` on macOS, `%APPDATA%\lazysvn` on Windows); the command log names the file and warns about anything in it that is not used ([lsvn-1054](https://github.com/paxel/lazy-svn/issues/57)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
