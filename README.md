<div align="center">

<img src="https://zencopy.app/favicon.svg" alt="" width="96">

# ZenCopy

**Instant AI. Right on your screen.**

Talk to an AI anywhere, the moment you want to — the answer to whatever you copied appears on the spot, and the conversation continues right there.
A calm, resident desktop agent, summoned by **Ctrl/Cmd + C + C**.

[![Latest release](https://img.shields.io/github/v/release/sincekmori/zencopy)](https://github.com/sincekmori/zencopy/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/sincekmori/zencopy/total)](https://github.com/sincekmori/zencopy/releases)
[![License](https://img.shields.io/github/license/sincekmori/zencopy)](LICENSE)
[![CI](https://img.shields.io/github/actions/workflow/status/sincekmori/zencopy/ci.yml?branch=main&label=CI)](https://github.com/sincekmori/zencopy/actions/workflows/ci.yml)

[![i18n](https://img.shields.io/badge/i18n-19_languages-blue)](https://zencopy.app/)
[![Tauri](https://img.shields.io/badge/Tauri_2-24C8DB?logo=tauri&logoColor=fff)](https://tauri.app/)

</div>

---

## What it is

ZenCopy is a resident agent that summons an AI conversation on top of any app.
No chat site to open, no pasting — you ask about what you are looking at, right where you are.

The signal is **Ctrl/Cmd + C + C** — your ordinary copy, twice, quickly.
From there, in order:

1. what you had selected — text, image, or files — is captured,
2. a small popup opens in the corner of your screen,
3. the default prompt streams its answer immediately (out of the box that is **Summarize**, which distills the copy to its essence in one sentence; switching to Explain, Translate, Polish, or your own prompts takes one click or one number key),
4. and a message field waits under the answer — "more detail", "as a table", "in English?".
   The conversation continues in place, no window switch.

A single normal copy is never disturbed.

Use it for a while and a habit forms: **when you want to ask an AI, you just copy twice.**
Opening a chat site, finding the tab, pasting — all of it disappears.
The copy everyone already knows becomes the door to an AI.

## Why ZenCopy

Plenty of tools put an AI popup near your selection — most are macOS-only, text-only, and tied to one vendor's models or a subscription.
ZenCopy's combination is what's rare:

- **The conversation comes to you** — no hunting for a chat window; the first answer is automatic, the rest is yours to steer.
- **Windows, macOS, and Linux**, one behavior.
- **Your model, your rules** — any provider (OpenAI / Google / Anthropic / a gateway / local Ollama); keys never leave your machine, and a free Gemini API key is enough to start.
- **Everything you copy** — text, images, and files, not just selected text.
  You can even talk to a screenshot.
- **Rules you control** — which prompt runs is decided by declarative rules (capture kind, plus app / window / URL / length overrides), edited in the GUI or as a file.
- **Calm and honest** — no account, no subscription, no telemetry.
  Apache-2.0.

## Highlights

- **Conversation in place** — reply under any answer with questions, instructions, or tangents; every reply carries copy and retry (retry rewinds the thread to that reply), Enter sends, Shift+Enter breaks a line, and an IME's confirming Enter never sends by accident.
- **One global trigger** — Ctrl/Cmd + C + C, anywhere.
  Powered by the [`copycopy`](https://crates.io/crates/copycopy) crate.
- **Streaming, calm popup** — the copied content on top, the operation in the middle, the result below.
- **Provider-agnostic LLM** — built on the Vercel AI SDK + [`ai-sdk-catalog`](https://www.npmjs.com/package/ai-sdk-catalog).
  Roles map to models in a single config file; swap providers without touching prompts.
- **Not just text** — formatted copies arrive as Markdown; images and files attach as-is, with the type decided by contents, never by file extension.
- **Diagrams, drawn** — a Mermaid block in a result shows as the diagram itself; press it to fill the screen, zoom, and save it as PNG or SVG.
- **Resident & unobtrusive** — tray icon, frameless always-on-top popup you can drag and resize, launch-at-login (toggleable), recall the last result from the tray, dismiss with Esc or the close button.
- **Multi-display & multi-Space aware** — windows open where you are working.
- **Privacy-aware** — clipboard content marked sensitive (passwords/secrets) is ignored.
- **Theme & i18n** — light / dark / system; **19 languages** including RTL (Arabic, Persian, Hebrew), following the OS by default.

Platforms: **Windows, macOS, and Linux**.
macOS needs 13.3 (Ventura) or later.
On Linux, GNOME on Wayland is supported via a bundled GNOME Shell extension (installed automatically, no sudo) and X11 via a key listener;
other Wayland compositors (KDE, wlroots, …) are not supported yet.
The Linux packages are built on Ubuntu 22.04 and need glibc 2.35 or later.

The browser's address — the URL condition of a rule, `{{ url }}` in a prompt — is read on Windows and macOS.
macOS asks for it once per browser, the first time you copy there (Automation, in Privacy & Security); declined, everything else works and the address stays empty.
Linux offers no way to read it.

## Develop

Prerequisites: [Bun](https://bun.sh), the [Rust toolchain](https://rustup.rs), and the [Tauri v2 system dependencies](https://v2.tauri.app/start/prerequisites/).

```sh
bun install
bun run tauri dev      # run the app
bun run tauri build    # produce a release bundle
```

Frontend checks: `bun run lint`, `bun run build`, `bun run format`.
Backend: `cargo build` / `cargo clippy` / `cargo fmt` in `src-tauri/`.

## Configuration

Settings split into two layers:

- **GUI (Settings window)** — AI provider (a free Gemini key is the fastest start), the prompts editor, rules (per-kind assignments and override rules), popup position, theme, language, launch at login.
  Stored per-user.
- **Files (power users)** — read from the per-user app config dir (macOS: `~/Library/Application Support/app.zencopy/`; the exact path is logged at startup).
  Defaults for rules and prompts are embedded in the app, so these files only ever override:
  - `ai-sdk-catalog.json` — providers and **role → model** mapping.
    Only `default` is required.
    Each pre-installed prompt also answers to a role named by its id (`zencopy-summarize`, `zencopy-explain`, …): map one and that prompt runs on its own model, leave it out and the prompt runs as `default`.
    The file names each API key (`"apiKey": "{env:GOOGLE_API_KEY}"`) and does not hold it: the key is in the system keychain (Keychain on macOS, Credential Manager on Windows, the Secret Service on Linux), under the app's identifier, and never leaves your machine.
  - `prompts/` — your prompt folder.
    Every `.md` file in it that opens with frontmatter, in subfolders or not, is a prompt: YAML frontmatter (`label`, optional `role`, `instructions`) + a Liquid prompt body.
    A prompt is known by where its file is, so no file states an id.
    Template variables like `{{ text }}` embed the capture's context — the full table lives in the [configuration docs](https://zencopy.app/en/configuration/#promptsmd).
  - `prompts/zencopy.json` — the file that makes the folder a prompt folder, and holds its rules: `{ "rules": [{ "when": { … }, "prompt": "mail/reply.md" }] }`, the first one that matches a copy deciding which prompt runs.
    A rule names a file of its own folder, `.md` and all — or a pre-installed prompt by its id (`zencopy-translate`), the one name without `.md`.
    What runs when none matches is chosen per kind of copy in Settings → Prompts.
  - `user-context.md` — what you say of yourself ("About you" in Settings → AI): one Markdown file, all of whose text goes with every run's instructions.
    It lies beside the settings store (`settings.json`), in the app's data dir: the config dir on macOS and Windows, `~/.local/share/app.zencopy/` on Linux.

A prompt folder can be shared: put prompts and a `zencopy.json` in a folder the others can reach too — one a file sync service shares, one on a network drive, a git checkout — and whoever adds it in Settings → Prompts → Add folder gets them and follows your changes.
Whether they can change its prompts and rules from the settings window is for the share to say: a folder shared to be read refuses.
The app reads the folder as it is on the disk and knows nothing of what keeps it current, so any service that shows the folder as an ordinary one will do.
A folder inside it with a `zencopy.json` of its own is a prompt folder of its own, so one folder added once brings every prompt folder that ever appears in it.
A Git repository can be added in place of a folder, by its address (Add repository): ZenCopy keeps a copy of its newest state — nothing of its history — and brings it up to date when it starts, once a day, and when you press the button on its row.
It runs the `git` on your computer for that, so a repository your git can read is one ZenCopy can read; its prompts and rules are changed in the repository, not from the settings window, and a copy that could not be brought up to date says so on its row.
A rule names a prompt by its path in its own folder (or a pre-installed prompt by its name), so the folder reads the same on everybody's disk.
Its prompts appear under the folder's name, its rules run after their own — with several folders, in the order of the list, which is theirs to arrange — a rule they have no use for they turn off for themselves, and what runs when no rule matches stays theirs to choose.

The Settings window covers the common setups — Google, OpenAI and Anthropic, any number of them side by side, and any server that speaks OpenAI's API at its own address, such as Ollama — and its **Edit as JSON** switch shows `ai-sdk-catalog.json` itself, for the rest: a gateway's config, a model per prompt.

## Privacy

No telemetry, no accounts, no intermediary server — copied content goes only to the LLM provider you configure.
See [PRIVACY.md](PRIVACY.md).
