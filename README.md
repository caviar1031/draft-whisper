[简体中文](README.zh-CN.md) · English

<p align="center">
  <img src="./src-tauri/icons/icon.png" alt="DraftWhisper app icon" width="96" />
</p>

<h1 align="center">DraftWhisper</h1>

<p align="center">
  A sentence-level AI voiceover workspace for creators.
</p>

<p align="center">
  <strong>Edit one sentence → Regenerate → Listen → Drag into your editor</strong>
</p>

DraftWhisper is a desktop app for creators who use AI voiceover in their videos. It is designed around a simple fact: a script is rarely final when the edit is already underway.

With most TTS tools, changing one line means regenerating a long recording, finding the replacement, and manually moving it back into the editing timeline. DraftWhisper treats every sentence as an independent audio clip, so the smallest script change can stay a small change.

<p align="center">
  <img src="./assets/draftwhisper-workspace.png" alt="DraftWhisper English workspace with sentence-level audio cards" width="460" />
</p>

## Download

Download the latest published desktop build from [GitHub Releases](https://github.com/caviar1031/draft-whisper/releases/latest).

The current `v0.2.0` release includes macOS Apple Silicon and Intel DMGs, plus Windows x64 NSIS and MSI installers, with the bundled `draft-whisper-cli` sidecar.

1. Open the latest release and expand **Assets**.
2. Choose the package for your platform:
   - **macOS Apple Silicon:** download the `.dmg` asset whose name contains `aarch64`.
   - **macOS Intel:** download the `.dmg` asset whose name contains `x86_64`.
   - **Windows x64:** download the `-setup.exe` NSIS installer, or the `.msi` installer for managed deployment.
3. On macOS, open the `.dmg` and drag DraftWhisper into **Applications**. On Windows, run the downloaded installer.
4. Launch DraftWhisper. Release packages are currently unsigned and macOS builds are not notarized. On macOS, use **System Settings → Privacy & Security → Open Anyway** if the system blocks the app. On Windows, review the Microsoft Defender SmartScreen prompt before choosing **More info → Run anyway**.

## Platform support

| Capability          | macOS                                          | Windows                                                     |
| ------------------- | ---------------------------------------------- | ----------------------------------------------------------- |
| Window integration  | System title bar and macOS vibrancy            | Custom Windows title bar and platform-specific transparency |
| API key storage     | macOS Keychain                                 | Windows Credential Manager                                  |
| Native file handoff | Native drag, Finder reveal, and clipboard copy | Native OLE/Shell drag, File Explorer reveal, and clipboard copy |
| Automated release target | Apple Silicon and Intel DMG               | x64 NSIS setup executable and MSI installer                 |

## What problem does it solve?

AI voiceover is fast to create, but slow to revise. The painful moment usually happens after the first draft:

1. One sentence no longer matches the cut.
2. The creator edits the script.
3. The whole voiceover has to be regenerated or downloaded again.
4. The replacement clip has to be located, checked, and put back into the editor.

DraftWhisper shortens that loop to one sentence. It keeps the script, voice settings, current audio, and recent versions together in a local project, then hands each finished WAV clip directly to the editing app.

## The core workflow

| Step | What happens |
| --- | --- |
| 1. Import | Paste a script with one sentence per line. Blank lines are ignored. |
| 2. Choose a voice | Use a preset, describe a new voice, or select a local voice-clone sample. |
| 3. Generate | Create independent WAV clips with visible per-sentence progress and errors. |
| 4. Review | Play a single sentence, edit its text, retry it, or switch among its five latest versions. |
| 5. Hand off | Drag the clip into CapCut, Premiere, DaVinci Resolve, Final Cut Pro, or another editor. |

## Why sentence-level audio matters

| Traditional long-form TTS workflow | DraftWhisper workflow |
| --- | --- |
| Regenerate a long recording for a small text change | Regenerate only the changed sentence |
| Search through files for the replacement | The replacement stays on the sentence card |
| Review happens across pages, downloads, and the timeline | Play and compare versions in one workspace      |
| Old audio is easy to overwrite or lose | Keep the five most recent versions per sentence |
| Export, locate, and import manually | Drag the audio file directly into the editor |

## What you can do

- **Work sentence by sentence** — paste a script with one sentence per line; blank lines are ignored.
- **Generate in batches** — use configurable concurrency and see queued, generating, ready, and failed states.
- **Revise without starting over** — edit one sentence and regenerate only that sentence.
- **Keep useful history** — retain and switch between the five latest audio versions for each sentence.
- **Shape the voice** — use MiMo preset voices, Fish Audio voices, text-based voice design, or WAV/MP3 voice cloning.
- **Direct the performance** — use the session-only Director Mode to focus sentence editing on per-sentence direction, or keep the sentence text as the default target.
- **Preview voices separately** — test a voice without adding the preview to a sentence's history.
- **Move audio into the edit** — drag or copy files natively on macOS and Windows, and reveal them in Finder or File Explorer.
- **Keep work organized locally** — store scripts, voice settings, samples, and cached audio by project.

## Built for creators in the middle of an edit

DraftWhisper is intentionally a focused workspace, not a general-purpose writing assistant, a timeline editor, or a web TTS dashboard. Its job is to make the repeated “change one line and keep going” moment quick and predictable.

It fits especially well into workflows for:

- YouTube, Bilibili, and short-form video creators
- AI tutorial and knowledge-sharing videos
- Product demos, explainers, and social content
- Any edit where the script keeps changing after the first voiceover pass

## Local-first storage

- Project metadata and non-sensitive preferences are stored locally.
- API keys are stored per configuration in the platform credential store—macOS Keychain or Windows Credential Manager—not in `localStorage`.
- Generated audio and voice-clone samples are cached on the local machine.
- A clone sample is sent to MiMo only when a clone generation or preview request is made.

## Current provider and voice modes

The provider layer ships with editable presets for Xiaomi MiMo v2.5 and Fish Audio, plus a blank custom configuration for third-party OpenAI SDK-compatible speech APIs:

| Provider | Protocol | Default base URL | Modes |
| --- | --- | --- | --- |
| Xiaomi MiMo | Chat Completions-style TTS | `https://api.xiaomimimo.com/v1` | Basic voice, voice design, voice clone |
| Fish Audio | `/v1/tts` REST API | `https://api.fish.audio/v1/tts` | Basic voice |
| Custom configuration | OpenAI SDK-compatible speech request | Complete endpoint supplied by user | Basic voice |

Default model mappings for a new MiMo configuration:

| Capability | Default model |
| --- | --- |
| Basic voice | `mimo-v2.5-tts` |
| Voice design | `mimo-v2.5-tts-voicedesign` |
| Voice clone | `mimo-v2.5-tts-voiceclone` |

See the [MiMo v2.5 speech synthesis documentation](https://mimo.mi.com/docs/zh-CN/quick-start/usage-guide/audio/speech-synthesis-v2.5) for API access and account details.

Fish Audio configurations default to `s2.1-pro-free` and include editable example voice IDs. See the [Fish Audio quick start](https://docs.fish.audio/developer-guide/getting-started/quickstart). Provider presets populate the base URL, models, capabilities, and voices, while keeping every value editable.

Custom configurations do not assume an OpenAI account or endpoint. Enter the third-party service's complete speech endpoint, API key, model ID, and voice IDs; DraftWhisper uses the endpoint unchanged, sends the standard speech request with Bearer authentication, and stores the returned WAV bytes locally.

Voice-clone samples are checked locally before storage or upload: they must be valid WAV or MP3 files, shorter than 30 seconds, and under MiMo's 10 MB limit after conversion to a complete Base64 Data URI.

## Quick start

### Requirements

- Node.js 24.17+ (24.x) and npm 11+ (`nvm use` selects the supported major)
- Rust and Cargo compatible with the Tauri toolchain (Rust 1.99.1, pinned in `rust-toolchain.toml`)
- A MiMo, Fish Audio, or compatible third-party TTS API key

Platform-specific requirements:

- **macOS:** Xcode Command Line Tools (`xcode-select --install`).
- **Windows:** Microsoft C++ Build Tools with the **Desktop development with C++** workload, Microsoft Edge WebView2 Runtime, and the stable MSVC Rust toolchain. WebView2 is normally already installed on current Windows versions.

See the official [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for installation details.

### Run the desktop app

```bash
npm install
npm run tauri dev
```

After installing Rust on Windows, reopen PowerShell so Cargo is added to `PATH`. If the current terminal still cannot find `cargo`, add its default directory for this session and start the app again:

```powershell
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
npm run tauri dev
```

On first launch:

1. Open **Settings** and add a preset or custom API configuration.
2. Enter the API key and test the capabilities you want to use.
3. Import a script, choose a voice mode, and generate the sentence audio.

For front-end-only work, use `npm run dev`. Tauri commands and native macOS/Windows integrations require the desktop command.

## CLI & MCP (`draft-whisper`)

DraftWhisper `v0.2.0` ships a unified CLI (`crates/dw-cli`, bundled as `draft-whisper-cli` and installed as `draft-whisper`) for AI coding agents and terminal automation:

- **One-click setup**: Open **Settings → CLI & Agent** to install or uninstall `draft-whisper` at `~/.local/bin/draft-whisper` (macOS) or `%LOCALAPPDATA%\DraftWhisper\bin\draft-whisper.exe` (Windows) and copy the agent setup prompt (or run `draft-whisper skill install`).
- **CLI-first workflows**: Run `draft-whisper doctor --json` for readiness checks, import scripts with per-sentence instructions (`--json-stdin`), preview targets (`generate --dry-run`), synthesize with backend `duration` metadata, and export numbered files + `manifest.json` directly into your project workspace (`export --dir` / `generate --out-dir`).
- **Live GUI sync**: CLI changes update the shared `dw-core` store and notify the running desktop app in real time.
- **Built-in stdio MCP**: Run `draft-whisper mcp` when an MCP client needs a local stdio MCP server (`2025-03-26` / `2024-11-05`).

## Development commands

| Command | Purpose |
| --- | --- |
| `npm run dev` | Start Vite for front-end-only development |
| `npm run tauri dev` | Start the complete Tauri desktop app |
| `npm run build` | Type-check and build the front end |
| `npm run tauri build` | Build the production desktop bundle |
| `npm run lint` | Run Biome checks |
| `npm run lint:fix` | Apply Biome lint fixes |
| `npm run format` | Format the repository with Biome |
| `npm test` | Run front-end and Rust workspace tests |
| `cargo check --workspace` | Check the Rust workspace crates (`dw-core`, `dw-mcp`, `dw-cli`, `src-tauri`) |

## Architecture

```text
React + TypeScript + Zustand   draft-whisper CLI / mcp (stdio)
          │ Tauri IPC                        │
          └──────────────┬───────────────────┘
                         ▼
                  dw-core (Rust) ──────► MiMo, Fish Audio, or custom TTS API
                         │
                         ├─ projects, settings, voice resources: JSON store + file locks
                         ├─ live GUI updates: local runtime sync + file revision checks
                         ├─ API keys: platform credential store
                         └─ WAV / MP3 files and voice samples: local cache
```

`dw-core` owns TTS HTTP requests, catalog rules, JSON state persistence with file locking, audio caching, and credential storage, shared across the Tauri desktop app and the `draft-whisper` CLI. The front end synchronizes project/settings state with `dw-core` and handles playback and drag-and-drop UX.

## License

[GNU GPL v3.0 (GPL-3.0-only)](LICENSE)
