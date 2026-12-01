# Security policy

DevDeck runs locally and is meant to watch tools that can edit code and run commands, so security reports are taken seriously.

## Reporting a vulnerability

Please **do not open a public issue**. Use GitHub's private vulnerability reporting (*Security → Report a vulnerability*) on this repository. Include steps to reproduce and the version or commit you tested.

You can expect an acknowledgement within a few days and a fix or mitigation plan once the report is confirmed.

## Sensitive areas

Changes to `src/source/git.rs` (untrusted repositories), `src/launch.rs` (starting programs) and `src/limits.rs` (sign-in tokens) get extra review.

## Supported versions

DevDeck is pre-1.0. Only the latest release and `main` receive fixes.
