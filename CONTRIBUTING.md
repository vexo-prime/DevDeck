# Contributing to DevDeck

Thanks for helping make working with coding agents calmer. This guide keeps contributions easy to review.

## Ground rules

- **Local-first stays local.** No telemetry, accounts or network calls that the user did not ask for.
- **Private by default.** Agent files are read-only input. Tests use synthetic data, screenshots use `--demo`, and real transcripts are never committed.
- **One look.** New UI composes the building blocks in `src/ui/mod.rs` and the styles in `src/theme.rs` instead of inventing new ones.
- **Readable over clever.** Clear names and small functions; the code base carries no explanatory comments, so let the names do the talking.

## Getting started

```sh
git clone <your fork>
cd devdeck
cargo run
```

## Before you open a pull request

```sh
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

- Keep pull requests focused on one change.
- For anything visual, attach before and after screenshots.
- For a new agent or service integration, describe how you tested it against the real tool.

## Reporting bugs and ideas

Use the issue templates. For bugs, include your OS, how you ran DevDeck and what you expected to see. For ideas, describe the moment in your workflow that hurts — that matters more than the proposed solution.

## License

By contributing, you agree that your contributions are dual licensed under MIT and Apache-2.0, as described in the README, without any additional terms or conditions.
