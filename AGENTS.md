# ZenCopy Agent Guide

Notes for coding agents (Copilot, Claude Code, Cursor, …) working in this repo.

ZenCopy is a Tauri desktop agent for Windows, macOS, and Linux: a React frontend and a Rust backend.
The global trigger (Ctrl/Cmd + C + C) runs an AI prompt on whatever was copied and shows the result in a small popup.
See [README.md](README.md) for the product overview.

This file is for what reading the source does not tell: the commands, the decisions made outside the code, and what has tripped a change before.
How a part works is said in its source and the comments there, and is not repeated here — a note that only restates the code does not belong.
The docs site has notes of its own in [site/AGENTS.md](site/AGENTS.md).
An `AGENTS.md` has a `CLAUDE.md` beside it that says `@AGENTS.md` and nothing more, which is how Claude Code comes to read it.

## Checks (mirror CI)

Run everything relevant to your change before committing; [.github/workflows/ci.yml](.github/workflows/ci.yml) is the exact recipe.
CI runs it on macOS, Windows and Ubuntu 22.04, while locally the Rust code is compiled for the one system you are on: what stands behind another system's `cfg` is first compiled by CI.

- `bun install`, and `bun install --cwd site` once — the site is a workspace of its own, which `lint` and `lint:dead` need installed
- `bun run lint` — oxlint (a warning fails the run), the React Compiler check, then the site's eslint and `astro check`
- `bun run lint:dead` — knip.
  Its limit: a value that is _serialized on one side of the Rust ↔ TS IPC boundary and schema-declared on the other_ looks used to every per-language tool — when adding or removing a `CapturePayload`-style field, check both sides by hand.
- `bun run format:check` — write with `bun run format`, after editing an `.mdx` too
- `bun run lint:toml`
- `bun run build` — before the cargo commands: it produces `src-tauri/icons/` and `dist/`, which the Rust build embeds (after a fresh clone, a bare `cargo` command needs it run once)
- `cargo fmt --manifest-path src-tauri/Cargo.toml --check`
- `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings`
- `cargo test --manifest-path src-tauri/Cargo.toml --locked`
- `cargo build --manifest-path src-tauri/Cargo.toml --locked`

`--locked` holds cargo to Cargo.lock as it stands: after editing `Cargo.toml`, update the lockfile deliberately (`cargo update -p <crate>`), or the commands fail rather than resolve versions nobody chose.
A linter's finding is fixed, not silenced: a rule is disabled inline only with a comment that justifies it.

## Other commands

Each script's header says what it takes and what it does.

- `bun run dev-reset` (`-y` skips the confirmation) — the local app state back to a clean first run: config, the API keys in the system keychain, settings store, logs, autostart entry
- `ZENCOPY_FAKE_UPDATE=9.9.9 bun tauri dev` — fakes an available update, to exercise the update UI without publishing a release
- `bun run screenshot [scenario …] [--locale <code>]` — the app's screens per locale, for the docs, in headless WebKit (one-time `bunx playwright install webkit`); commit only the shots a doc actually uses
- `bun run demo-video [--locale <code>] [--record]` — the docs' demo videos: a plain run replays the recordings and calls no model, `--record` has the model answer afresh and needs `GEMINI_API_KEY`; needs ffmpeg 9 on PATH besides the screenshot prerequisites
- `bun run installer-pictures [--locale <code>]` — the Windows installer's pages as SVGs, for the docs, read off the installer under Wine; on Linux only
- The windows open without the app: on the dev server (`bun run dev`), `/screenshot.html` renders one over a mock of Tauri's IPC — `?window=popup&screenshot=popup-result`, `?tab=prompts`, `?window=about`, each with `&locale=<code>`; [src/lib/screenshot-scenarios.ts](src/lib/screenshot-scenarios.ts) lists the parameters.
  The frontend has no test runner: lint, `tsc` and this page are its checks.

Logs go to stdout in dev, and to a rotating file in the platform log dir in release (macOS: `~/Library/Logs/app.zencopy/`).

## What trips a change

In the frontend (`src/`):

- **React Compiler is enabled**: do not reach for `useCallback`, `useMemo`, or `React.memo` in new code.
  The exception is a value that must be passed as a `useEffect` dependency and needs a stable reference even if the compiler bails out on that component — with a short comment saying why.
- **`bun run lint` fails on every component or hook the compiler gives up on**, naming the line and the reason.
  Inside a component or a hook it cannot take a `try … finally`, a `throw` inside a `try`, a conditional, logical or optional-chaining expression (`?:`, `&&`, `||`, `??`, `?.`) inside a `try` block, `??=`, or a dynamic `import()`.
  Write around it: compute the value before the `try`, or move the procedure into a module-level function that reports how it ended and let the component act on that (`runPrompt` in [src/components/popup.tsx](src/components/popup.tsx)).
- **Babel stays on the 7 line** (`@babel/core` in package.json): the compiler is built against Babel 7's AST, and under Babel 8 it skips every component whose destructured props carry a default — [react/react#36868](https://github.com/react/react/issues/36868).
  Lift the pin, and Dependabot's ignore for it, when a compiler release supports Babel 8; the check above says whether one does.
- **Every user-visible string is a message** in [src/lib/messages/](src/lib/messages/), read through `useT()`: none is hard-coded into a component, and changing a `Messages` key means updating every locale file in the same commit — the build fails otherwise, by design.
  What a message spells out itself (`.md`, a version with its `v`) goes through `isolate()` by hand, so that it keeps its place in a right-to-left sentence; a message's arguments are set apart by the loader.
- **A field that shows text which is not the app's own** — a copy, a reply, what the user typed — takes `dir={directionOf(text)}` ([src/lib/direction-of.ts](src/lib/direction-of.ts)), and code, an address or a pattern takes `dir="ltr"`.
  Nothing checks this: only a look at a right-to-left interface (Arabic, Persian, Hebrew) shows the field that forgot.
- **Log through the scoped logger** — `createLogger("scope")` in [src/lib/log.ts](src/lib/log.ts) — never `console.*` or `@tauri-apps/plugin-log` directly: the logger is what redacts secrets and copied content.

In the backend (`src-tauri/`):

- **Never discard a `Result` with `let _ =`** — use `.or_log("context")`, so degraded behavior leaves a trace; when code falls back silently by design, `log::warn!` the reason first.
- **Dependency logs are a leak channel.**
  Redaction applies only to _our_ log calls: a dependency crate that processes a capture can write the user's copied content into the log verbatim (html5ever did exactly that, as ~90% of the file).
  The log plugin's level is `Info`, with `Debug` granted only to our own targets — keep it that way, and before adding or unmuting any dependency that touches captured content, check what it logs.
- **A command that is not `(async)` runs on the main thread**, which every window runs on and, on macOS, the key listener (`CGEventTap` must run on the main run loop: keep the Tauri `setup` hook path intact).
  What reads a disk goes into an `(async)` command, and what waits for a person or for the network — a file dialog, a run of git — into the pool for what blocks (`off_runtime`), since an `(async)` command holds one of the async runtime's threads.
- New code goes into the module owning its domain, not into lib.rs.
- On macOS, in `tauri dev`, the system asks for the Automation permission in the terminal's name, not the app's; and the sentences it shows (`src-tauri/infoplist/`) are bundled as a directory, since a glob would flatten the folders.
- Seen on macOS (2026-12-10): an app started from the Finder finds Apple's git, whose keychain helper asks in a system dialog, once, whether it may use a sign-in another git stored — a person's to answer, and the run of git waits for it.

## Decisions made outside the code

- **The `gh` CLI may be used** for GitHub operations (Actions, API queries, releases, PRs).
  Outward-facing or hard-to-reverse operations (merging, publishing a release, changing repo settings) still happen at the user's direction, not on the agent's own initiative.
- **Linux support has boundaries.**
  The global trigger (copycopy) covers GNOME on Wayland (via a bundled GNOME Shell extension, auto-installed on first run) and X11 (key listener).
  On other Wayland compositors (KDE, wlroots, …) the app runs but the trigger stays inert — copycopy logs a warning to stderr.
  Don't claim broader Linux coverage than that in docs or UI.
- **The UI and the docs name no file sync service and no Git host.**
  The app knows nothing of what keeps a folder current, and reads a repository with the computer's own `git`: a folder is whatever the system shows as one.
- **From v0.21.0 on, the app brings a configuration to its own shape by itself.**
  An update installs itself at a start of the app, so nobody is there to run a script after one: a change to what a configuration file holds comes with its migration, run at that start (`migrate_config` in [src-tauri/src/config.rs](src-tauri/src/config.rs)).
  The app does not read what a version below 0.21.0 left, nor the AI settings as they were written up to v0.22.0, with the API keys in the file: the users were few enough to be handed a script.
  That script is [scripts/migrate-config.cmd](scripts/migrate-config.cmd), which a user on Windows runs once, by a double click; the keys go to Credential Manager.
  It is a batch file around a script for Windows PowerShell 5.1, ASCII only and with CRLF line endings.
  It writes JSON as the app writes it everywhere: two spaces a level, line feeds, and one to end the file.
- **The version is package.json's, and nowhere else**: the app, its installers, the update manifest and the site's download links are built from that one number.
  A release is a tag `v<that version>`; the release workflow refuses a tag that says another number.
- **Publish a release's draft only after its `manifest` job is green**: until that job has rewritten them, the links in `latest.json` count against GitHub's hourly quota for unauthenticated requests.
- **A dependency's version is a day old before it goes in**, our own libraries excepted: [bunfig.toml](bunfig.toml) and [.github/dependabot.yml](.github/dependabot.yml) name them, in lists that match.
  Dependabot waits that day by its cooldown, and bun where the machine's own bunfig sets `minimumReleaseAge`; nothing makes cargo wait, so a crate's date is looked up on crates.io before a `cargo update`.
- **The AI settings screen is one library in two halves**, released together under one version: the npm package `ai-sdk-catalog-settings` and the crate `tauri-plugin-ai-sdk-catalog`.
  A test holds the two to the same minor version, and Dependabot proposes each half in a PR of its own: a new minor version goes in as one change that moves both.
- **The workflows pin every action to a commit** (the comment beside each names the version; Dependabot proposes the bumps), and CI installs the Bun that package.json's `packageManager` names.
  The one pin Dependabot leaves alone is dtolnay/rust-toolchain's: it is a commit of that action's master branch, which has no releases for the one-day cooldown to count from, so it is moved by hand, to a commit a day old.
- **The brand mark is drawn once, in [src/lib/brand.ts](src/lib/brand.ts)**, and no icon or logo file is committed: everything that shows the mark is rendered from that module when it is built.
  The name beside it is always plain text, never outlines.

## Adding a language

The compiler and the tests ask for part of it: the messages file with its `LOCALES` and `LOADERS` entries, the `Locale` variant with its tray labels ([src-tauri/src/tray.rs](src-tauri/src/tray.rs)), the Automation sentence (`src-tauri/infoplist/<code>.lproj/InfoPlist.strings`), the language's forms ([src/lib/language-forms.ts](src/lib/language-forms.ts)), and the words of the AI settings screen ([src/components/ai-catalog.tsx](src/components/ai-catalog.tsx)), which `ai-sdk-catalog-settings` has to have first.
Nothing asks for the rest:

- for a right-to-left language, its code in `RTL_LOCALES` ([src/lib/messages/index.ts](src/lib/messages/index.ts))
- a `POPUP_RESULT_FIXTURES` entry in [src/lib/screenshot-scenarios.ts](src/lib/screenshot-scenarios.ts) — the strings the screenshots show and the demo session types
- the demo videos' captions ([scripts/demo-video/captions.ts](scripts/demo-video/captions.ts)) and the overview figure's labels ([site/src/lib/overview-diagram.ts](site/src/lib/overview-diagram.ts))
- a `LANDING_LOCALES` entry and its copy in [site/src/components/landing-copy.ts](site/src/components/landing-copy.ts), and each sidebar label's `translations` in [site/astro.config.mjs](site/astro.config.mjs)
- the docs under `site/src/content/docs/<code>/`
- then `bun run screenshot --locale <code>`, `bun run installer-pictures --locale <code>` and `bun run demo-video --record --locale <code>` for its pictures and videos

## Prose (Markdown)

All `.md` and `.mdx` prose in this repo uses **Semantic Line Breaks** ([sembr.org](https://sembr.org/)): one physical line per sentence.
Optionally break after independent clauses (`,`, `;`, `:`, `—`) for clarity.
Do not reflow paragraphs to a fixed column width — it hides real prose changes in reflow noise and makes `git blame` sentence-level attribution useless.

## Commits

Conventional Commits, English, imperative mood (`feat:`, `fix:`, `refactor:`, `chore:`, `docs:`, `ci:`, `build:`, `style:`).
The message is one short, factual sentence on one line, with no body; a reason that matters is part of that sentence (`fix: drop X since Y`).
