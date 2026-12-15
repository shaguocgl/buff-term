<p align="center">
  <img src="src/assets/buffterm-logo.png" width="128" alt="buffTerm logo" />
</p>

# buffTerm

**English** | [简体中文](README.zh-CN.md)

> An AI-first SSH tool and MCP server
>
> Manage servers through natural language, locally — powered by a self-built agent orchestration layer.

![License](https://img.shields.io/badge/license-MIT-blue.svg)
![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey.svg)
![Rust](https://img.shields.io/badge/Rust-1.97-orange.svg)
![React](https://img.shields.io/badge/React-19-blue.svg)
![Agent](https://img.shields.io/badge/Agent-self--built%20orchestration%20%7C%20no%20framework-8b5cf6.svg)
[![Website](https://img.shields.io/badge/website-buffterm.com-22d3ee.svg)](https://buffterm.com/)
[![buffTerm MCP server – score on Glama](https://glama.ai/mcp/servers/shaguocgl/buff-term/badges/score.svg)](https://glama.ai/mcp/servers/shaguocgl/buff-term)

buffTerm is an **AI-first SSH tool and MCP server**. It ships a **self-built AI agent orchestration layer** that works with any OpenAI-compatible model (DeepSeek, Qwen, Kimi, …), so you can inspect state, troubleshoot issues, install software and run operations in natural language.

It also exposes multiple hosts as an MCP server for other AI tools to call, with security levels under your control. Dangerous-command blocking, AI operation approval and auditing cover you end to end; **config, credentials and audit data stay on your machine**, while AI conversations, inspection and guard content are sent to the model platform you configure.

The interface ships in **11 languages** — English, 简体中文, 繁體中文, 日本語, 한국어, Deutsch, Français, Italiano, Português, Русский and العربية (right-to-left). On first launch a picker lets you choose your language (the UI starts in English until you confirm), and you can switch anytime from the sidebar; AI replies, inspection reports and remediation summaries follow the interface language.

> 🤖 **The agent orchestration layer is entirely self-built**: the core tool-calling loop (SSE streaming parse → tool execution → result backfill) is hand-written in this project and **does not depend on LangChain / OpenAI Agents SDK / Vercel AI SDK or similar frameworks** — approval interception, security policy and audit trails are all under our own control.

<p align="center">
  <img src="images/ai-agent.webp" alt="AI Agent chat and terminal" width="100%" />
</p>
<p align="center">
  <a href="https://buffterm.com">
    <img src="images/desc.webp" alt="buffTerm feature overview (click to visit the website)" width="100%" />
  </a>
</p>


## 📥 Download

Grab the latest installer from [GitHub Releases](https://github.com/shaguocgl/buff-term/releases):

- macOS: download the `.dmg` (Universal — Apple Silicon and Intel)
- Windows: download the `.exe`

### First launch notes

Installers are not code-signed or Apple-notarized yet, so the system warning on first launch is expected and does not mean the file has been tampered with:

- **Windows**: in the SmartScreen dialog choose "More info" → "Run anyway".
- **macOS**: right-click the app → "Open" → "Open"; if it reports the app is damaged, run `xattr -d com.apple.quarantine /Applications/buffTerm.app` and reopen it.

Credentials are encrypted with AES-256-GCM and stored in a local SQLite database, while the master key lives in the system keychain. An unsigned development build may trigger a single keychain authorization prompt on first access — this is normal macOS behavior. See [code signing and first launch notes](docs/安装包签名与首次安装说明.md) for the signing setup.

## ✨ Features

### AI Agent

- **Self-built agent orchestration layer**: SSE streaming parse, tool-calling loop, approval and auditing are all hand-written with no framework dependency
- **Protocol-level execution via russh**: AI tool calls share the unified SSH connection pool (connection reuse, channel concurrency, known_hosts verification)
- Multi-platform configuration: DeepSeek / OpenAI / Qwen / Kimi / Ollama, with multiple models per provider
- Tools: `exec_command`, `read_file`, `list_dir`, `resource_usage`, `query_history` (historical metric trends with minute / hour / day aggregation, chosen by the AI for the analysis at hand), `update_task_plan` (local task plan, no approval needed)
- Outgoing context is budgeted against the model window: older rounds are compressed into summaries while the task plan is always kept
- Independent conversation history per host, interruptible and clearable at any time
- **Output follows the interface language**: chat replies, inspection reports and remediation summaries default to the current UI language; if you explicitly ask for another language, the AI follows your request

### MCP service

- **buffTerm as an MCP server**: Streamable HTTP + JSON-RPC + token authentication, exposing the servers you select to external AI tools such as Codex and Claude Desktop
- **File transfer**: `upload_file(local_path, remote_path, overwrite?)` uploads a local file and `download_file(remote_path, local_path, overwrite?)` downloads a remote file, both with atomic SFTP replacement. Existing files are protected unless `overwrite=true`, each file is limited to 2 GiB, and MCP cancellation is supported. Read-only mode rejects transfers, guarded mode confirms each one, and sensitive local paths/directories and remote sensitive symlinks are rejected
- Three permission modes: read-only (only proven safe read-only commands; other commands and sensitive paths are rejected) / guarded (non-safe commands, sensitive paths or custom rules need confirmation) / allow all
- Generates the external AI's MCP configuration JSON on start, with token rotation and revocation

### SSH and SFTP

- **Protocol-level SSH**: the interactive terminal, AI, MCP, monitoring, inspection and SFTP all run on `russh` / `russh-sftp` — the system `ssh` / `sftp` commands are never invoked
- **Multiple authentication methods**: password, keyboard-interactive fallback, plain and encrypted private keys, Unix ssh-agent; RSA negotiates SHA-2 signatures automatically
- **Strict host key verification**: the first connection shows the SHA-256 fingerprint and waits for confirmation; a changed fingerprint is rejected outright and both the old and new fingerprints are shown
- **Connection reuse**: AI, MCP, monitoring, inspection and SFTP reuse one SSH connection per host with channel-level concurrency; idle connections are reclaimed automatically
- **Structured SFTP**: directory browsing, upload, download, rename, delete, mkdir, overwrite confirmation, progress and cancel; symlinks and file names with spaces are supported
- **Batch upload**: multi-select files, up to 3 concurrent transfers (each with its own progress and cancel, plus cancel-all); conflicting files are summarized into a single overwrite confirmation where you can choose "Overwrite all" or "Skip conflicting files" and upload only the rest
- **Folder upload**: pick a local directory, recreate its tree on the remote and upload every file behind one directory-level confirmation (merge/overwrite, sensitive paths, skipped unsupported or sensitive entries); the whole folder shares one progress bar and cancel action, and a single file failure does not abort the batch; symlinks inside the uploaded tree that resolve to sensitive paths are always rejected
- **Built-in file editor**: open a file as a tab in the center area via the inline hover button (or by double-clicking the row) — CodeMirror 6 with extension-based highlighting, editing and Ctrl/Cmd+S saving; saves use "temp file in the same directory + rename" for atomic replacement while preserving permissions, and validate mtime first so nobody else's changes are silently overwritten; symlink writes land on the real target without replacing the link; single files are capped at 2 MiB and binary / non-UTF-8 files are rejected; sensitive paths such as `~/.ssh`, `/etc/sudoers`, `/etc/shadow`, cron, systemd and login shell startup scripts require a second confirmation, and every save is written to the audit log

### Terminal guard

- **Blocks dangerous commands before Enter**: decisions are based on the terminal's real command line (covering Tab completion / arrow-key history / editing keys), and matching commands only run after a confirmation dialog
- **Built-in and custom rules**: covers `rm -rf`, `mkfs`, `dd if=`, `systemctl stop`, `drop table`, `curl | sh` and more; rules can be removed, added and restored in one click
- Full-screen apps (vim / htop, …) pass through untouched so edits are never misjudged; every block is written to the audit log

### Security model

- Three security levels: approve all / smart approval (only proven safe simple read-only commands run automatically; other commands, interpreters, scripts, pipes and sensitive paths need approval) / allow all
- Credential encryption: SSH passwords and key passphrases, AI API keys, MCP tokens and SMTP passwords are all encrypted with AES-256-GCM locally, with the master key in the system keychain; key passphrases are only used to decrypt the private key locally
- Audit log: records time, host, source, command, approval method and result summary for AI Agent, terminal guard, MCP service, remediation and file editing
- Output sanitization: AK/SK, keys, passwords and other secrets are filtered out of command output before it reaches the model; sensitive-path approval plus output redaction reduce the chance of private keys and API keys entering the model context
- **Security boundary**: the terminal guard is a line-level, opt-in UX safeguard (off by default); it does not parse scripts, aliases or functions and is not a substitute for a least-privilege account. AI read-only/smart approval uses a default-deny allowlist: only simple read-only commands run automatically
- **Data flows**: AI conversations and inspection results go to the model platform you configure; update checks contact GitHub; the monitor's public-IP/geolocation lookup contacts public geo services; configuration, credentials and audit data stay local (credentials encrypted)
- **Logs**: runtime logs are written to the app log directory (`buffterm.log`) for troubleshooting; review or clean them if they contain sensitive environment details

### Monitoring, inspection, smart guard and notifications

- Monitoring panel: CPU / memory / disk gauges plus load and TOP processes, refreshed automatically; background collection starts as soon as a terminal session connects (reusing the session connection — 5s while the panel is open, 30s silently in the background, keeping the last 30 minutes), so opening the panel shows the trend since you connected and switching hosts never loses data
- AI inspection: user-triggered; collects read-only baseline data and produces a Markdown report in your interface language, including malware / cryptomining risk detection
- **Smart guard (real-time)**: designed for sudden server incidents, with two per-host modes —
  - **Client guard**: while buffTerm is running it samples read-only metrics every 5 seconds and evaluates thresholds locally (CPU / memory / disk / inode / load per core / connections / SSH brute force / OOM / failed systemd units / process and port liveness). On a breach it captures a snapshot, runs one AI quick assessment and pushes the result. Closing the window hides to tray and blocks system sleep so guarding continues.
  - **Server guard**: installs a resident systemd service on the server, so it keeps working while your desktop is offline. Events are pushed straight to the configured channels and appended to an event log; once buffTerm is back online it pulls the events and completes the AI review automatically (or via "Sync now"). The model API key is never stored on the server.
- One-click remediation: the AI turns the inspection report into remediation steps that run automatically once confirmed, with step editing and failure retry
- Notifications: email (SMTP) plus group bots (DingTalk / WeCom / Feishu / Slack / Discord / Google Chat / Microsoft Teams / generic JSON), configured on separate tabs; DingTalk and Feishu signing supported, and built-in channels require HTTPS
- **TODO · proactive AI protection**: the smart guard currently completes "detect → AI assessment → graded notification". The next step is letting the AI act within authorized boundaries (isolate processes, restart services, rate-limit, etc.), still gated by approval and auditing — solving what to do when nobody is around.

## 🧱 Tech stack

| Layer | Technology |
| --- | --- |
| Desktop framework | Tauri 2 (Rust backend) |
| Frontend | React 19 + TypeScript + xterm.js + CodeMirror 6 + Vite |
| Interactive terminal / SFTP / AI / MCP / monitoring | russh + russh-sftp (protocol-level SSH — every capability shares one connection implementation) |
| Storage | SQLite (rusqlite) for config / audit / encrypted credentials + system keychain (keyring) for the master key |
| AI integration | OpenAI-compatible protocol, SSE streaming parse, self-built tool-calling loop |
| MCP service | Self-built Streamable HTTP + JSON-RPC server (tiny_http) |

## 🏗 Architecture

```mermaid
flowchart LR
  UI["React + xterm.js<br/>terminal + chat panel"] -->|Commands / Channel / Events| BE["Rust backend (Tauri)"]
  BE --> SM["Session Manager"]
  BE --> AG["AI Agent Runtime"]
  BE --> MCP["MCP service<br/>Streamable HTTP + token"]
  MCP --> MCPTOOL["Tool layer<br/>list_hosts / exec / read_file / list_dir / resource_usage"]
  SM --> SSH["Interactive session<br/>russh shell channel + binary Channel output"]
  AG --> TOOL["Tool layer<br/>exec / read_file / list_dir / resource_usage / query_history"]
  TOOL --> RSH["russh connection pool<br/>protocol-level exec / reuse / channel concurrency"]
  BE --> SFTP["SFTP<br/>structured directory + chunked transfer"]
  SFTP --> RSH
  BE --> INSP["AI inspection<br/>read-only commands + report archive"]
  INSP --> RSH
  INSP --> PROV
  AG --> PROV["Model adapter<br/>OpenAI-compatible protocol"]
  PROV --> DS["DeepSeek"]
  PROV --> QW["Qwen / Kimi / OpenAI"]
  PROV --> OLL["Local Ollama"]
  BE --> DB[("SQLite<br/>config / rules / audit / encrypted credentials / metrics")]
  BE --> KC[("System keychain<br/>master key")]
  BE --> MON["Monitoring collection<br/>russh connection pool"]
```

## 🚀 Getting started

### Requirements

- Node.js 20+
- Rust stable (1.97+)
- macOS needs Xcode Command Line Tools; Windows needs WebView2 (usually preinstalled)

### Development

```bash
npm install
npm run tauri dev
```

### Verification

```bash
npm run build
cd src-tauri
cargo check
cargo test
```

### Packaging

```bash
npm run tauri build
```

Handy shortcuts for common bundles:

```bash
# macOS DMG
npm run build:mac

# Windows NSIS EXE
npm run build:win
```

Where the artifacts land:

```text
src-tauri/target/release/bundle/dmg/
src-tauri/target/release/bundle/nsis/
```

> The DMG must be built on macOS and the EXE is best built on Windows; packaging runs the frontend build and the Rust compile first. Packaging works without code signing, but the OS may show a security warning.

## 📚 Documentation

> Design docs are currently written in Chinese.

- [Credential storage encryption](docs/密码存储加密设计.md): AES-256-GCM credential encryption and master key management
- [Self-built AI Agent and permissions](docs/自研AI-Agent与权限设计.md): agent runtime, approval and security levels, AI configuration
- [MCP service design](docs/对外MCP服务设计.md): Streamable HTTP service, permission modes and integration
- [AI inspection and remediation design](docs/AI巡检整改功能设计.md): inspection, one-click remediation and notifications (email)
- [Terminal dangerous-command blocking design](docs/终端危险命令拦截设计.md): frontend-authoritative command line plus backend decision
- [Installer signing and first launch](docs/安装包签名与首次安装说明.md): signing routes and eligibility, CI integration points, first-launch steps

## 📁 Project structure

```text
src/                   Frontend (React + xterm.js)
  i18n/                UI localization (11 language dictionaries, language picker, provider, useT hook)
  components/          Chat panel / terminal / file editor / dialogs / selects
  assets/              buffTerm UI and documentation logo
src-tauri/src/         Rust backend
  i18n.rs              Backend localization (language state, Tauri commands, t() with translated catalog)
  i18n_catalog.rs      Generated backend translations for the nine additional languages
  agent.rs             AI Agent runtime (streaming parse, tool loop, approval, audit)
  agent/tools.rs       Agent tool definitions and execution (system prompt, tool schema, exec/read_file/list_dir/resource_usage/query_history/update_task_plan)
  agent/trend.rs       Historical metric trend analysis (linear regression, minute/hour/day aggregation, trend text formatting)
  safety.rs            Safety decisions and sanitization (dangerous command / read-only detection / output redaction)
  guard.rs             Terminal dangerous-command blocking (line-buffer state machine + rule matching + approval)
  util.rs              Shared utilities (timestamps / truncation / shell escaping / tokens)
  session.rs           SSH interactive session (binary Channel output, exit/disconnect status)
  russh.rs             Unified connection pool (auth, known_hosts, concurrent channels, exec)
  hosts.rs             Host configuration
  ai.rs                AI platform / model / approval rule configuration
  credentials.rs       Credential encryption (AES-256-GCM): host passwords / key passphrases / API keys / MCP tokens / SMTP passwords
  audit.rs             Audit log queries
  monitor.rs           Resource snapshot collection (CPU / memory / disk / load / TOP processes) written to the metrics table for query_history
  alert.rs             Notification settings and delivery (SMTP email + 8 group-bot webhooks, signing and response checks)
  inspection.rs        AI read-only inspection (including malware / cryptomining collection), report generation and notification delivery
  watch.rs             Smart guard: client-side sampling and rule evaluation, server-side systemd guard with event relay, AI assessment and review
  remediation.rs       One-click remediation (step generation, execution, retry, audit and email notification)
  mcp.rs               MCP service (HTTP + token + permission modes)
  sftp.rs              SFTP operations: structured directory, chunked transfer and built-in editor I/O (atomic write / sensitive paths / audit)
  update.rs            GitHub Release version check
  db.rs                SQLite (hosts, AI config, rules, audit, inspection / guard reports and events, metrics)
src-tauri/icons/       Desktop app icons (PNG / ICNS / ICO)
.github/workflows/     GitHub Actions build and release
docs/                  Design documents (credential encryption / AI agent permissions / MCP service / inspection & remediation / terminal blocking / installer signing)
```

## 📄 License

[MIT](LICENSE)
