<div align="center">

<img src="docs/assets/logo.svg" width="88" height="88" alt="DevDeck logo">

# DevDeck

**A quiet control room for your AI coding agents.**

One calm window that shows what Claude Code, Codex and OpenCode are doing,<br>
which of them needs you, and whether your local stack is still alive.

<p>
  <img alt="Rust 1.88+" src="https://img.shields.io/badge/rust-1.88%2B-ededed?style=flat-square&logo=rust&logoColor=ededed&labelColor=000000">
  <img alt="Built with iced" src="https://img.shields.io/badge/iced-0.14-ededed?style=flat-square&labelColor=000000">
  <img alt="Local only" src="https://img.shields.io/badge/100%25%20local-ededed?style=flat-square&labelColor=000000">
  <img alt="License" src="https://img.shields.io/badge/MIT%20%2F%20Apache--2.0-ededed?style=flat-square&labelColor=000000">
</p>

<br>

<img src="docs/screenshots/detail.png" alt="DevDeck: a list of agent tasks on the left and the selected task with its question on the right" width="100%">

<sub>Screenshots use the built-in demo data (<code>--demo</code>).</sub>

</div>

<br>

## Why

Working with several coding agents quietly turns into air-traffic control. One is fixing checkout, another is writing tests, a third asked you a question ten minutes ago and has been idle ever since — and the dev server died without anyone noticing.

DevDeck reads what your agents already write to disk and shows only what matters: **who needs you, who is working, and what is running.** There is nothing to set up for the agents themselves, no account and no cloud.

## Features

- **One inbox for every agent.** Sessions from the last 48 hours, grouped into *Needs you*, *Working* and *Recent*. A question or a failure moves a task to the top and flashes the taskbar.
- **Context at a glance.** Open a task to see the question or error, the latest steps, the branch and the uncommitted changes in that repository.
- **Open chat.** One button (or <kbd>Enter</kbd>) continues that exact session in a new terminal window, using the agent's own resume command. If the program cannot be found, the command is copied instead.
- **Copy brief.** Copies the task, branch, open question, recent steps and changed files as Markdown, ready to paste into another agent when you hit a limit.
- **Terminal and folder** shortcuts for the project.
- **Local services.** Run your dev servers with a switch instead of a terminal each. DevDeck suggests commands it finds in your recent projects (npm, pnpm, yarn, bun, Cargo and Docker Compose), shows their output, opens their page and tells you when a port is already taken. Their whole process trees are ended when you quit; on Windows this also covers a crash of DevDeck itself.
- **Codex limits.** The 5-hour and weekly windows, as Codex itself reports them in its session files.
- **Quiet by design.** A frameless window, one list, one status bar. Colour is reserved for state.

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/tasks.png" alt="Task list grouped by Needs you, Working and Recent"></td>
    <td width="50%"><img src="docs/screenshots/services.png" alt="Services with switches and a combined log"></td>
  </tr>
  <tr>
    <td align="center"><sub>Tasks</sub></td>
    <td align="center"><sub>Services</sub></td>
  </tr>
</table>

## Quick start

You need a stable [Rust toolchain](https://rustup.rs) (1.88 or newer) and `git` on your `PATH`.

```sh
git clone https://github.com/<you>/devdeck
cd devdeck
cargo run --release
```

That is all — agents are detected automatically. To look around with sample data instead:

```sh
cargo run --release -- --demo
```

<details>
<summary>Linux build dependencies</summary>
<br>

```sh
sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev libx11-dev
```

</details>

## Supported agents

| Agent | Read from | Needs you | Working / finished | Failed | Plan limits |
|---|---|:---:|:---:|:---:|:---:|
| **OpenCode** | `~/.local/share/opencode/opencode.db` | Questions | ✓ | ✓ | — |
| **Claude Code** | `~/.claude/projects` | Questions and plans | ✓ | API errors | — |
| **Codex** | `~/.codex/sessions` | Questions | ✓ | ✓ | ✓ |

`CLAUDE_CONFIG_DIR`, `CODEX_HOME` and `XDG_DATA_HOME` are respected. DevDeck is developed on Windows with these local formats. They are internal to each agent and can change between versions — if something reads wrong, please [open an issue](../../issues/new/choose).

### What DevDeck cannot see

- **Permission prompts** (“allow this command?”) are not written to disk by these agents, so they do not appear yet.
- DevDeck **watches, it does not drive**: you answer in the agent itself. *Open chat* starts a terminal client; it cannot bring forward a desktop app window on a specific chat. Opening a session that is still working elsewhere starts a second client.
- *Open chat* and *Terminal* are developed and tested on Windows. A chat window, and what the agent starts from it, does not run programs from the current folder by bare name; type `.\name` for those. The plain *Terminal* button is not affected.
- A session that has been silent for 10 minutes is shown as *No recent activity* rather than guessed to be working.
- *Uncommitted changes* belong to the repository, not to a single session.

## Services

The *Services* screen lists commands found in the folders of your recent sessions and one level below them. **Add** only saves a command; nothing runs until you flip its switch. To write your own, press **Edit config** or edit the file yourself:

| System | Path |
|---|---|
| Windows | `%APPDATA%\DevDeck\config.toml` |
| macOS and Linux | `~/.config/devdeck/config.toml` |

```toml
[[service]]
name = "web"
command = "npm run dev"
directory = "C:/code/my-site"
port = 5173

[[service]]
name = "api"
command = "cargo run"
directory = "C:/code/my-api"
port = 8080
```

Suggestions have no `port`; add it to get the *Open* button and port checks. `directory` must be an absolute path. Changes are picked up within a few seconds; editing or removing a running service stops it. `port` is optional; with it, DevDeck shows *Starting* until the port answers and *Port in use* when something else holds it.

## Privacy and safety

- **No network.** DevDeck sends nothing anywhere; its own connections go only to `localhost`, to check your service ports. Repositories whose `.git` data points at a network share, or that borrow objects through `alternates` (as `git clone --shared` does), are not inspected. A symbolic link inside a working tree is left to `git` and the operating system.
- **Read-only.** Agent files are never modified. The OpenCode database is opened read-only, and only session tables are queried — never accounts or credentials.
- **Only commands you accept.** Nothing from a project runs on its own. DevDeck suggests a few fixed command forms based on project files and saves one only when you press **Add**; script contents are never copied. Starting a service does run that project's code, and on Windows a `npm.cmd`, `docker.bat` or similar in the service folder takes priority over one on `PATH`.
- **Repository settings are never loaded.** To list changes, `git` runs against a private, throwaway git directory that borrows only the repository's objects and index, with all content filters disabled, a time limit and no network protocols. Repositories using Git LFS may therefore show those files as changed.
- DevDeck writes only its own files: which tasks you removed from *Needs you*, and `config.toml` when you press **Add**.

## Shortcuts

| | |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>K</kbd> | Search by title, project or agent |
| <kbd>↑</kbd> <kbd>↓</kbd> | Move through tasks |
| <kbd>Enter</kbd> | Open the selected chat |
| <kbd>Esc</kbd> | Close the task panel |
| Double-click the title bar | Maximise or restore |

Command-line options: `--demo`, `--view services`, `--select 0`.

## Roadmap

- [x] Native interface with animations
- [x] Read Claude Code, Codex and OpenCode sessions
- [x] Git branch and uncommitted changes
- [x] Local services with logs and port checks
- [ ] Permission prompts through agent hooks, with approve and deny
- [ ] Desktop notifications and a tray icon
- [ ] Diff viewer
- [ ] Hand a task over to another agent
- [ ] More agents

## How it is built

```text
src/
├── app.rs            state, messages, grouping, animations
├── model.rs          sessions, events, repositories, limits
├── source/
│   ├── opencode.rs   SQLite reader
│   ├── claude.rs     transcript reader
│   ├── codex.rs      transcript and limits reader
│   ├── transcript.rs bounded reading of large JSONL files
│   ├── git.rs        branch and changes
│   └── demo.rs       sample data
├── services.rs       process supervisor, logs, port checks
├── launch.rs         opening chats and terminals
├── suggest.rs        finding runnable commands in projects
├── config.rs         service config and seen tasks
├── platform.rs       the operating-system specific parts
├── theme.rs          colour tokens and widget styles
└── ui/               title bar, tasks, detail panel, services, status bar
```

Scanning runs on a background thread. Transcripts are re-read only when they change, and only their beginning and end are loaded, so large histories stay cheap. DevDeck is written with [iced](https://iced.rs); type is [Onest](https://fonts.google.com/specimen/Onest) and [JetBrains Mono](https://www.jetbrains.com/lp/mono/), icons are [Lucide](https://lucide.dev).

## Contributing

New agent readers are especially welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md), then:

```sh
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
```

Tests use synthetic session files only — never commit real transcripts. Visual changes need a before and after screenshot taken with `--demo`.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your option. Bundled fonts and icons keep their own licenses — see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

DevDeck is an independent project and is not affiliated with OpenAI, Anthropic or the OpenCode project.
