# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.6.0]

### Added
- A branch's log marks the revisions not merged into the working copy yet with `+`; `M` merges the selected revision, or the ones marked with Space, and offers `svn update` first when the working copy has mixed revisions ([lsvn-1041](https://github.com/paxel/lazy-svn/issues/44)).
- `M` on a branch merges all of it that is not merged yet (svn's automatic merge), after a confirmation naming how many revisions come in ([lsvn-1042](https://github.com/paxel/lazy-svn/issues/45)).
- `l` in the resolve popup steps aside for svn's resolver, where `l` starts the merge tool svn is set up with (`SVN_MERGE` or `merge-tool-cmd`); without one, a message says how to set it up ([lsvn-1043](https://github.com/paxel/lazy-svn/issues/46)).
- The Files panel tells tree conflicts apart: the main pane shows the conflict's description from `svn info`, and `R` steps aside for svn's interactive resolver ([lsvn-1044](https://github.com/paxel/lazy-svn/issues/47)).

### Changed
- When lazysvn steps aside for svn on the terminal, it says "lazysvn steps aside" instead of "svn needs a login", since a resolver runs there too ([lsvn-1043](https://github.com/paxel/lazy-svn/issues/46)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
