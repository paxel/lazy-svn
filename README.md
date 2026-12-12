# lazy-svn

A terminal UI for Subversion in the style of lazygit. The command is `lazysvn`.

## Requirements

- The `svn` command-line client on `PATH`. lazysvn runs it and reads its `--xml` output.

## Install

```sh
cargo install --git https://github.com/paxel/lazy-svn
```

## Usage

Run `lazysvn` inside a Subversion working copy, or pass the working copy's path:

```sh
lazysvn path/to/working-copy
```

## License

MIT
