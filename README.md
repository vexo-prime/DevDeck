<div align="center">
  <img src="docs/assets/logo.svg" width="72" height="72" alt="DevDeck logo">
  <h1>DevDeck</h1>
  <p>See which coding agents need a reply and which local services are running.</p>
  <p><a href="https://github.com/vexo-prime/DevDeck/releases/latest"><strong>Download for Windows</strong></a> · <a href="#run">Build</a> · <a href="#demo">Demo</a> · <a href="#shortcuts">Shortcuts</a></p>
</div>

![DevDeck showing an agent's question next to the task list](docs/screenshots/detail.png)

- **Tasks:** Follow Claude Code, Codex and OpenCode. See questions, errors and Git changes; reopen a session, copy its context or hide it until new activity.
- **Services:** Start and stop local dev servers, read their logs and check their ports.
- **Limits:** See recent Codex limits from local logs. Live Claude and Codex limits are opt-in.

## Run

On Windows x64, download the ZIP from [Releases](https://github.com/vexo-prime/DevDeck/releases/latest), extract it, and open `DevDeck.exe`.

To build from source with [Rust](https://rustup.rs) 1.88+ and Git:

```sh
git clone https://github.com/vexo-prime/DevDeck.git
cd DevDeck
cargo run --release --locked
```

DevDeck finds local sessions automatically. Built with [iced](https://iced.rs); developed on Windows.

<details>
<summary>Linux build dependencies</summary>

```sh
sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev libx11-dev
```

</details>

## Demo

```sh
cargo run --release --locked -- --demo
```

<details>
<summary>Browse the task list</summary>

![Tasks grouped by Needs you, Working and Recent](docs/screenshots/tasks.png)

</details>

<details>
<summary>Open the Services preview</summary>

![Services toggles and logs in DevDeck](docs/screenshots/services.png)

```sh
cargo run --release --locked -- --demo --view services
```

</details>

## Shortcuts

| Key | Action |
| --- | --- |
| <kbd>Ctrl</kbd> + <kbd>F</kbd> | Search tasks |
| <kbd>↑</kbd> / <kbd>↓</kbd> | Browse tasks |
| <kbd>Enter</kbd> | Open the selected chat in a terminal |
| <kbd>Delete</kbd> | Hide the selected task |
| <kbd>Esc</kbd> | Close the task panel |

<details>
<summary>Session sources and desktop support</summary>

| Agent | Local source |
| --- | --- |
| Claude Code | `~/.claude/projects` |
| Codex | `~/.codex/sessions` |
| OpenCode | `~/.local/share/opencode/opencode.db` |

DevDeck respects `CLAUDE_CONFIG_DIR`, `CODEX_HOME` and `XDG_DATA_HOME`. It reads sessions from disk, so permission prompts that aren't saved there won't show up. On Windows, Claude sessions can also open in the Claude app; this can mark the session folder as trusted. Codex and OpenCode sessions open in a terminal.

</details>

<details>
<summary>Configure a local service</summary>

Use **Services → Edit config**, or edit `%APPDATA%\DevDeck\config.toml` on Windows (`~/.config/devdeck/config.toml` on Linux and macOS).

```toml
[[service]]
name = "web"
command = "npm run dev"
directory = "C:/code/my-site"
port = 5173
```

Use an absolute directory. The port is optional; it enables port checks and an **Open** button. **Add** saves suggested commands; only the service switch runs them.

</details>

<details>
<summary>Privacy and live limits</summary>

DevDeck reads agent sessions locally and checks configured ports on localhost. It does not write to agent files. It lists Git changes without loading the watched repository's configuration or running its filters.

**Show live limits** is off by default. When enabled, it reads the existing sign-in access token from `~/.claude/.credentials.json` or `~/.codex/auth.json` (or the configured home) and sends it over HTTPS to the corresponding provider: `api.anthropic.com/api/oauth/usage` or `chatgpt.com/backend-api/wham/usage`. It does not follow redirects, save tokens, or refresh them. These endpoints are not public APIs and can refuse requests or change. Demo mode makes no usage requests.

</details>

[Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [MIT](LICENSE-MIT) / [Apache-2.0](LICENSE-APACHE) · [Third-party notices](THIRD_PARTY_NOTICES.md)
