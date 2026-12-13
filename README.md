# lazy-svn

[![CI](https://github.com/paxel/lazy-svn/actions/workflows/ci.yml/badge.svg?branch=summer)](https://github.com/paxel/lazy-svn/actions/workflows/ci.yml)
[![Security](https://github.com/paxel/lazy-svn/actions/workflows/security.yml/badge.svg?branch=summer)](https://github.com/paxel/lazy-svn/actions/workflows/security.yml)
[![CodeQL](https://github.com/paxel/lazy-svn/actions/workflows/codeql.yml/badge.svg?branch=summer)](https://github.com/paxel/lazy-svn/actions/workflows/codeql.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/paxel/lazy-svn/badge)](https://scorecard.dev/viewer/?uri=github.com/paxel/lazy-svn)
[![Quality Gate Status](https://sonarcloud.io/api/project_badges/measure?project=paxel_lazy-svn&metric=alert_status)](https://sonarcloud.io/summary/new_code?id=paxel_lazy-svn)
[![Coverage](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fpaxel%2Flazy-svn%2Fsummer%2F.github%2Fbadges%2Fcoverage-rust.json)](coverage-floors.toml)
[![Fuzz](https://github.com/paxel/lazy-svn/actions/workflows/fuzz.yml/badge.svg?branch=summer)](https://github.com/paxel/lazy-svn/actions/workflows/fuzz.yml)
[![Release](https://img.shields.io/github/v/release/paxel/lazy-svn)](https://github.com/paxel/lazy-svn/releases)
[![License](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
[![panic-free](https://img.shields.io/badge/panic--free-linted-success)](Cargo.toml)
[![unsafe](https://img.shields.io/badge/unsafe-forbidden-success)](Cargo.toml)

A terminal UI for Subversion in the style of lazygit. The command is `lazysvn`.

Inspired by Jesse Duffield's [lazygit](https://github.com/jesseduffield/lazygit).

## Requirements

- The `svn` command-line client on `PATH`. lazysvn runs it and reads its `--xml` output.

## Install

- Homebrew (macOS, Linux): `brew install paxel/tap/lazy-svn`
- Scoop (Windows): `scoop bucket add paxel https://github.com/paxel/scoop-bucket`, then `scoop install paxel/lazy-svn`
- Binaries: the [GitHub releases](https://github.com/paxel/lazy-svn/releases)
- From source: `cargo install --git https://github.com/paxel/lazy-svn`

## Usage

Run `lazysvn` inside a Subversion working copy, or pass the working copy's path:

```sh
lazysvn path/to/working-copy
```

## Options

| Option            | Meaning                                              |
|-------------------|------------------------------------------------------|
| `[PATH]`          | The working copy; the current directory if left out  |
| `--svn <PATH>`    | The svn binary to run; `svn` from `PATH` if left out |
| `--no-cache`      | Neither read nor write the log stored on disk        |
| `--no-mouse`      | Leave the mouse to the terminal, for copying text    |
| `-h`, `--help`    | Print the help                                       |
| `-V`, `--version` | Print the version                                    |

## License

MIT
