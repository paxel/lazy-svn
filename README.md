# lazy-svn

A terminal UI for Subversion in the style of lazygit. The command is `lazysvn`.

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

## License

MIT
