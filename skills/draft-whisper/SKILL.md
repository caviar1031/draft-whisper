---
name: draft-whisper
description: Use the DraftWhisper CLI (`draft-whisper`) or its built-in stdio MCP (`draft-whisper mcp`) to create and manage AI voiceover projects, import line-by-line scripts with per-sentence director instructions, run dry-run checks, generate audio concurrently with automatic duration metadata, and export numbered audio files + manifest.json directly into the current project workspace. Use whenever the user asks to generate narration, dubbing, voiceovers, or TTS audio for a video, podcast, or script instead of writing ad-hoc Python TTS scripts or asking for raw API keys.
---

# DraftWhisper Voiceover Skill

DraftWhisper is a local AI voiceover workbench powered by the unified `draft-whisper` CLI (and `draft-whisper mcp` for MCP-only clients). All API keys, TTS providers (MiMo, Fish Audio, custom OpenAI-compatible endpoints), voice-design presets, voice-clone samples, and 5-version audio histories are managed inside DraftWhisper. When the desktop app is open, `draft-whisper` syncs changes and generation progress live into the UI; when closed, `draft-whisper` works offline against the shared store.

## Golden Rules

1. **Never ask the user for raw TTS API keys** and never write one-off Python scripts to call TTS APIs when `draft-whisper` is available.
2. **Keep generated audio accessible in the current workspace**: DraftWhisper's internal store/cache lives in OS app directories (`~/Library/Application Support/...` and `~/Library/Caches/...`). Always prefer passing `--out-dir ./voiceover` on `draft-whisper generate` (or running `draft-whisper export --project <name> --dir ./voiceover --json`) so ordered audio files (`001_...wav`) and `manifest.json` (with `duration`) are written directly inside the current project folder for downstream video editing / FFmpeg / Jianying tools.
3. **Remind the user if project audio lives outside an accessible folder**: If a user's existing audio or project files live outside the workspace directory you can freely read, repeated external file-tool checks trigger permission prompts and waste time and tokens. Proactively tell the user and recommend exporting the project into the workspace (`draft-whisper export --project <name> --dir ./voiceover --json`) or granting folder access.
4. **Prefer `draft-whisper` CLI with `--json`**: Automatically emits JSON when stdout is piped; passing `--json` explicitly keeps scripts unambiguous. On errors, check `code` and `hint` fields.
5. **Diagnose and inspect before generating**: Run `draft-whisper doctor --json`, `draft-whisper configs list --json`, and `draft-whisper voices list --json` first.
6. **One line = one coherent narration take.** DraftWhisper splits on non-empty lines. For continuous narration, group connected sentences that should share rhythm and intonation. Split at a change of speaker, topic, delivery or fixed timing window. Keep subtitle boundaries separate and preserve their mapping to takes in the editing project. The exported duration covers the whole take.
7. **Audition before scaling up.** When the voice or pace is undecided, use `generate --ids <id1,id2>` to try representative takes within the approved budget. Check the delivery and duration before generating the remaining pending takes. Avoid `--all` unless the entire script needs a new recording.

## Recommended CLI Workflow

### Step 1: Check Readiness, Providers & Voices
```bash
draft-whisper doctor --json
draft-whisper configs list --json
draft-whisper voices list --json
```
- `doctor --json` verifies storage writability, keychain keys, enabled capabilities, and active desktop app sync.
- Pick `apiConfigId`, `mode` (`basic`, `voice-design`, or `voice-clone`), and `voice` ID (or preset/sample ID).

### Step 2: Create or Select a Project
```bash
draft-whisper projects create EP01_AI_Voiceover --api-config <id> --mode basic --voice <voiceId> --json
```
- Or inspect/configure an existing project:
  ```bash
  draft-whisper projects list --json
  draft-whisper projects get --project EP01_AI_Voiceover --json
  draft-whisper projects configure --project EP01_AI_Voiceover --mode voice-design --voice-design <presetId> --json
  ```

### Step 3: Import Script (with Per-Sentence Director Instructions in One Call)
- Set a shared delivery with `projects configure --project <name> --performance-prompt "..."`. In MiMo basic mode a non-empty take instruction replaces this prompt, so include the shared direction in any override that needs it.
- When setting MiMo `basic` mode director instructions (`styleInstruction`), prefer **`--json-stdin`** so all lines and instructions are imported or diffed in a single command:
  ```bash
  draft-whisper script import --project EP01_AI_Voiceover --json-stdin --json <<'EOF'
  [
    { "text": "大家好，欢迎来到本期视频。", "styleInstruction": "开场热情轻快，语速略快" },
    { "text": "今天我们来看看怎样用一句一句的方式做配音。", "styleInstruction": "语气自然清晰，放慢重音" }
  ]
  EOF
  ```
- For plain lines without per-sentence instructions, use `--stdin`:
  ```bash
  draft-whisper script import --project EP01_AI_Voiceover --stdin --json <<'EOF'
  大家好，欢迎来到本期视频。
  今天我们来看看怎样用一句一句的方式做配音。
  EOF
  ```
  - By default `script import` diffs by position and preserves audio for unchanged lines (and matching `styleInstruction`). Pass `--replace` only to reset from scratch.
- Fine-grained edits:
  - `draft-whisper sentence add --project <name> --text "..." [--style "..."] [--index 0] --json`
  - `draft-whisper sentence update --project <name> --id <sentenceId> [--text "..."] [--style "..."] --json`
  - `draft-whisper sentence delete --project <name> --id <sentenceId> --json`
  - `draft-whisper sentence reorder --project <name> --ids id1,id2,id3 --json`

### Step 4: Dry-Run, Generate & Export Into the Workspace
- Preview targets and verify config readiness at zero cost with `--dry-run`:
  ```bash
  draft-whisper generate --project EP01_AI_Voiceover --dry-run --json
  ```
- Synthesize audio and export numbered files + `manifest.json` (including computed `duration` in seconds) directly into the current project folder:
  ```bash
  draft-whisper generate --project EP01_AI_Voiceover --out-dir ./voiceover --json
  ```
- For live progress, replace `--json` with `--jsonl` on `generate` or `retry`. Read each line as an event. Match takes by `sentenceId` because completion order varies. The final `batch_completed` includes the results, `requestErrors` when any attempt failed, and optional export. If `--out-dir` export fails after generation, `batch_completed` still includes those results and `requestErrors`, plus `exportError`. A command-level failure before or outside the batch emits `error`. Use `--json` for dry runs.
- Transient failures can trigger two additional requests per take. Repeated requests may be billed even when a response is lost. Use `--no-retry` for a strict single attempt. Inspect `requestErrors` before manually retrying.
- To check the last saved counts from another process, run `draft-whisper status --project EP01_AI_Voiceover --json`. Interrupted jobs may leave stale counts.
- Exit codes: `0` when all targets succeed; `2` when one or more sentences fail (JSON still written to stdout); `1` on config/CLI error (with structured `code` and `hint`).
- Retry failed lines and re-export:
  ```bash
  draft-whisper retry --project EP01_AI_Voiceover --out-dir ./voiceover --json
  ```
- Export existing completed audio at any time:
  ```bash
  draft-whisper export --project EP01_AI_Voiceover --dir ./voiceover --json
  ```
- Switch among the last 5 audio versions:
  ```bash
  draft-whisper versions list --project EP01_AI_Voiceover --id <sentenceId> --json
  draft-whisper versions switch --project EP01_AI_Voiceover --id <sentenceId> --index 0 --json
  ```

### Step 5: Hand Off to Downstream Video Tools
- Both `generate` and `export` populate `duration` (seconds) directly from the WAV/MP3 audio in Rust—no extra `ffprobe` call is required.
- Use the exported `./voiceover/manifest.json` and `./voiceover/001_*.wav` paths directly inside your workspace for Jianying/CapCut draft builders, FFmpeg concatenation, or timeline assembly.

## Self-Install Skill & MCP Fallback
- Print or install this Skill from CLI: `draft-whisper skill print` or `draft-whisper skill install [--target agents|claude|codex|all]`.
- For MCP-only clients, configure a stdio MCP server running `draft-whisper mcp` (supports the same `dw-core` engine, `items` structured import, `outputDir` on `generate_audio`, and `export_project_audio`).
