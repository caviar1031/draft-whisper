---
name: draft-whisper
description: Use DraftWhisper MCP to create and manage AI voiceover projects, edit line-by-line scripts and per-sentence director instructions, select configured TTS providers/models/voices/clones, generate audio concurrently, and retrieve local audio file paths for video editing workflows. Use whenever the user asks to generate narration, dubbing, voiceovers, or TTS audio for a video, podcast, or script instead of writing ad-hoc Python TTS scripts or asking for raw API keys.
---

# DraftWhisper Voiceover Skill

DraftWhisper is a local AI voiceover workbench exposed via MCP. All API keys, TTS providers (MiMo, Fish Audio, custom OpenAI-compatible endpoints), voice-design presets, voice-clone samples, and 5-version audio histories are managed inside DraftWhisper.

## Golden Rules

1. **Never ask the user for raw TTS API keys** and never write one-off Python scripts to call TTS APIs when DraftWhisper MCP is available.
2. **Always inspect available configs and voices first** using `list_api_configs` and `list_voice_resources` before configuring a project.
3. **One line = one sentence/take**: DraftWhisper splits scripts strictly by non-empty lines (`\n`). Write concise, naturally paced spoken lines (typically 10–35 Chinese characters or 1–2 short English clauses per line) so the user can easily audition, tweak, or drag individual takes into video editors (Jianying / CapCut / Premiere / Final Cut).
4. **Preserve human-in-the-loop collaboration**: After generating audio, report the project name, sentence count, failed items (if any), and absolute local audio file paths. Remind the user they can open DraftWhisper to audition, tweak individual lines or director instructions, or switch among the last 5 audio versions.

## Recommended Workflow

### Step 1: Discover Configured Providers & Voices
Call `list_api_configs` (and `list_voice_resources` if voice design or voice cloning is needed):
- Check `hasApiKey: true` and `capabilities.{mode}.enabled: true`.
- Pick an appropriate `apiConfigId`, `mode` (`basic`, `voice-design`, or `voice-clone`), and `voice` ID (or preset/sample ID).

### Step 2: Create or Select a Project
- For a new video/episode, call `create_project` with a clean descriptive name (e.g., `EP01_AI_Voiceover`) and optional initial `apiConfigId`, `mode`, `voice`, `performancePrompt`.
- To continue an existing project, call `list_projects` and `get_project`.

### Step 3: Import & Refine Script
- Call `import_script` with a newline-separated script (one spoken take per line).
  - By default `import_script` diffs by line position and preserves audio for unchanged lines.
  - Pass `replaceAll: true` only when replacing the entire script from scratch.
- For fine-grained edits, use `add_sentence`, `update_sentence`, `delete_sentence`, and `reorder_sentences`.

### Step 4: Add Per-Sentence Director Instructions (MiMo Basic Mode)
When using MiMo in `basic` mode with a selected voice, you can elevate delivery by setting `styleInstruction` on key sentences via `update_sentence`:
- Good examples: `"开场热情轻快，语速略快"`, `"压低声音，带一点神秘感"`, `"放慢语速，重点强调最后三个字"`, `"温暖真诚地收尾"`.
- Keep instructions short and actionable (1 short phrase describing tone, pacing, or emotion).

### Step 5: Generate Audio & Handle Failures
- Call `generate_audio` (omit `sentenceIds` to generate all pending/failed sentences; pass `sentenceIds` to regenerate specific lines; pass `regenerateAll: true` to redo all lines).
- If any sentence fails, inspect `errorMessage` and call `retry_failed` (or fix the text/config first).
- Each regeneration keeps up to 5 recent versions. Use `get_audio_versions` and `switch_audio_version` if the user wants to roll back to an earlier take.

### Step 6: Hand Off to Downstream Video Tools
- Every completed sentence in `get_project` or `generate_audio` returns an absolute `audioPath` (`.wav` or `.mp3`).
- Pass those ordered absolute file paths directly to downstream video editing tools (e.g. Jianying/CapCut draft builders, FFmpeg concatenation, or timeline assembly).
