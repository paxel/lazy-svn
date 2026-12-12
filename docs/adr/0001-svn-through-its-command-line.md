# 1. Subversion through its command line

Date: 2026-12-12

## Status

Accepted.

## Context

lazysvn shows and changes working copies the user also works on with `svn` itself and other
clients. libsvn needs its C library and headers at build time, which makes packaging for
three systems harder, and a Rust implementation of the protocol would be a project of its own.

## Decision

lazysvn runs the user's own `svn` for everything, reading and writing, and parses its
`--xml` output (`src/svn`). Every call runs with `--non-interactive`; a call that fails on a
login is run again interactively (see CONTEXT.md, Interactive fallback).

## Consequences

What lazysvn does is what svn does, with the user's configuration and stored credentials,
and lazysvn keeps no credentials of its own. The XML parsers are the risky part; they are
unit tested against captured svn output and fuzzed.
