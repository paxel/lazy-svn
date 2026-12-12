# Security policy

## Supported versions

Only the latest release gets security fixes.

## Reporting a vulnerability

Report it privately through GitHub's
[private vulnerability reporting](https://github.com/paxel/lazy-svn/security/advisories/new)
(the repository's **Security** tab, **Report a vulnerability**). Do not open a public issue,
pull request or discussion for it.

Describe what an attacker gains: a working copy, repository or server answer that makes
lazysvn run a command it should not, a path outside the working copy that it writes to, or a
credential that leaks. lazysvn keeps no credentials of its own; it runs the user's `svn`, which
asks for and stores logins itself. The report and its fix are discussed in that advisory, which
stays private until a release with the fix is out.

## What is already checked

lazy-svn is held to the [paxel/gates](https://github.com/paxel/gates) standard: CodeQL,
OpenSSF Scorecard, SonarQube Cloud, OSV-Scanner with a licence allowlist, the alert gate, a
coverage floor, weekly fuzzing of every parser of outside input, and a lint set that forbids
`unsafe` and panics outside tests. Every release carries a build provenance attestation, its
Sigstore bundle and a source SBOM.
