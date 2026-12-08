# ZenCopy Agent Guide

Notes for coding agents (Copilot, Claude Code, Cursor, …) working in this repo.
Humans are welcome to read it too.

## Overview

ZenCopy is a Tauri v2 desktop agent for Windows, macOS, and Linux.
React 19 + Vite 8 frontend, Rust backend.
The global trigger (Ctrl/Cmd + C + C) runs an AI prompt on whatever was copied and shows the result in a small popup.
See [README.md](README.md) for the product overview.

## Local checks (mirror CI)

Everything CI runs is scripted or is a one-liner:

- `bun install` — install JS deps (also `bun install --cwd site` for the knip site workspace)
- `bun run lint` — oxlint (`--deny-warnings`: a warning fails the run, locally and in CI), then the React Compiler check ([scripts/compiler-check.ts](scripts/compiler-check.ts): a component or hook the compiler gives up on fails the run — see React below), then the site workspace: eslint (eslint-plugin-astro `flat/all` + strict a11y, for the `.astro` files oxlint cannot parse) and `astro check`.
  Needs `bun install --cwd site` once.
- `bun run lint:dead` — knip: unused files, exports, and dependencies across root + site.
  Note its limit: a value that is _serialized on one side of the Rust ↔ TS IPC boundary and schema-declared on the other_ looks used to every per-language tool — when adding or removing a `CapturePayload`-style field, check both sides by hand.
- `bun run format:check` — oxfmt, then prettier (`prettier-plugin-astro`) for `site/**/*.astro` (write with `bun run format`).
  oxfmt also formats `site/**/*.mdx` (list markers, emphasis, tables — never the line breaks of prose), so the Semantic Line Breaks policy below applies to `.mdx` as well; run `bun run format` after editing.
- `bun run lint:toml` — Tombi with `--error-on-warnings`
- `bun run build` — `bun run icons`, then `tsc -b && vite build`: produces `src-tauri/icons/` and `dist/`, the two things the Rust build embeds, so it comes before the cargo commands (as in CI)
- `cargo fmt --manifest-path src-tauri/Cargo.toml --check`
- `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings`
- `cargo test --manifest-path src-tauri/Cargo.toml --locked`
- `cargo build --manifest-path src-tauri/Cargo.toml --locked`

`--locked` holds cargo to Cargo.lock as it stands: after editing `Cargo.toml`, update the lockfile deliberately (`cargo update -p <crate>`), or the commands fail rather than resolve versions nobody chose.
CI installs the Bun that package.json's `packageManager` names, and its workflows pin every action to a commit (the comment beside each names the version; Dependabot proposes the bumps).
The one pin Dependabot leaves alone is dtolnay/rust-toolchain's: it is a commit of that action's master branch, which has no releases for the one-day cooldown to count from, so it is moved by hand, to a commit a day old.

To reset the local app state to a clean first-run (config with API keys, settings store, logs, autostart entry, and on Linux the copycopy GNOME Shell extension): `bun run dev-reset` (asks for confirmation; `-y` skips it).
It is a TypeScript script ([scripts/dev-reset.ts](scripts/dev-reset.ts)) running on bun, covering macOS, Linux, and Windows.

To exercise the auto-update UI without publishing a release: `VITE_ZENCOPY_FAKE_UPDATE=9.9.9 bun tauri dev` fakes an available update (About button, tray item, popup hint; download/install are simulated delays).
Dev builds only — the flag is ignored in production ([src/lib/updater.ts](src/lib/updater.ts)).

To screenshot the app's screens per locale without launching the app: `bun run screenshot [scenario …] [--out <root>]` (scenarios default to all; each shot lands at `<root>/<locale>/screenshots/<scenario>.png`, default root `site/public`, so docs can reference `/{locale}/screenshots/<scenario>.png` — commit only what a doc actually uses).
Every scenario is rendered three times — for a visitor of unknown OS (the key chord spelled `Ctrl/⌘`, the neutral form the site's animation and OS wording fall back to), as Windows and as macOS (the app spells the chord off the user agent): a scenario flagged `os` in the registry lands as `<scenario>.png` (neutral), `<scenario>.ctrl.png` and `<scenario>.cmd.png`, and the docs embed it through [site/src/components/Screenshot.astro](site/src/components/Screenshot.astro), which the head script swaps to the Ctrl or ⌘ file for a visitor whose OS it knows; a scenario without the flag must render identically in every locale, or the runner fails naming the shot to flag (a flagged scenario's renders may coincide in a locale where a dialog covers the chord — it still lands three times, so the docs' references hold).
It renders the React app in headless Playwright WebKit (the webview's own engine; one-time `bunx playwright install webkit`) against a Tauri-IPC mock, served by a dev server the run starts for itself (in its own process, on a port of its own from 1430 up — never the one a `tauri dev` holds on :1420, and with nothing watched, so a file saved mid-run reloads no page).
A shot is saved only if it is the app's screen: the page answered, the app mounted, nothing threw, and every command the app invoked has a handler in the mock — a command without one fails the run naming it, which is the signal to add the handler to [src/screenshot/harness.ts](src/screenshot/harness.ts).
A scenario's `settings` puts the app in a chosen state for the shot — settings.json's keys as [src/lib/settings.ts](src/lib/settings.ts) names them, plus `autostart` for the login-time start — laid over the mock's defaults, so `settings-general` shows the app as installed and `settings-autostart` the same tab with the switch on, the state the guide's last section has the reader reach.
A shot is the window at its own size — the scenario's `viewport` in the registry, the settings window's 640×792 unless the scenario says otherwise, one PNG pixel per logical pixel — and the docs show it at that size ([site/src/components/Screenshot.astro](site/src/components/Screenshot.astro) writes the viewport as the image's `width` and `height`), so a picture is as big as the window on the screen, on the page and opened on its own alike, never stretched to the column.
A Retina display doubles such a file and softens its type; that is taken on purpose over files twice the window's size (the overview figure and the demo videos stay 2×, drawn and filmed rather than shot).
The parts: [screenshot.html](screenshot.html) (dev-server entry) → [src/screenshot/harness.ts](src/screenshot/harness.ts) (the mock, fed by the real `src-tauri/prompts/*.md` and `rules.json`) → [scripts/screenshot.ts](scripts/screenshot.ts) (the runner); scenarios are declared in [src/lib/screenshot.ts](src/lib/screenshot.ts) and ride the URL (`?screenshot=…`), which components react to via `screenshotScenario()`.
Dev-only throughout: production builds contain neither the harness nor a live scenario check.
Two files in every locale's `screenshots/` folder are not renders but hand-taken captures of Windows itself: `win-smartscreen-more-info.png` and `win-smartscreen-run-anyway.png`, the SmartScreen screens an unsigned installer meets, shot as 534×500 window captures under each of the 19 display languages (fa, id, vi included — their packs do translate this dialog).
Microsoft permits screenshots of its products in documentation on the condition that they are unaltered (resizing is the only edit allowed; no cropping, no annotation) and that the use is credited with "Used with permission from Microsoft." — the docs embed them through [site/src/components/MicrosoftScreenshot.astro](site/src/components/MicrosoftScreenshot.astro), a figure whose caption carries that sentence under each capture, so a translation keeps the component and the credit comes with it; put any "press here" into the prose.
The second capture shows the installer's file name with the version it was shot with (0.16.0); the text beside it says the number may be older, so the captures need no retake per release.
Screens that exist in one language only live in `site/public/screenshots/` (no locale segment) and every locale's page references them there: `win-installer-welcome.png`, `-location.png`, `-complete.png` and `-finish.png` are the NSIS installer's four pages (the installer ships in English alone), 499×388 window captures, the last one with the desktop-shortcut box cleared — the state the installer starts in since the hook under Constraints.
Two more captures are of Google AI Studio, where the reader makes their Gemini key: `aistudio-welcome.png` is the consent dialog a first visit to aistudio.google.com/api-keys opens (its first box ticked, the Continue button), and `aistudio-api-keys.png` the API keys page a moment later, with the key the visit made, its copy button and the Create API key button — 972×885 window captures, resized down from the Retina 2× they were taken at, in the nine languages AI Studio speaks (de, en, es, fr, it, ja, ko, pt-BR, zh-Hans).
A locale AI Studio does not speak has no file, and its page shows the English one: [site/src/components/Capture.astro](site/src/components/Capture.astro) resolves a capture at build to the locale's file where it exists and the default locale's otherwise (`captureOf` in [site/src/lib/capture.ts](site/src/lib/capture.ts)), sized to the file, and the Windows captures come through the same helper.
They are unaltered captures (resized only) and carry no caption; retake them, in every language AI Studio offers, when the screens change.
Gemini keys no longer share a fixed prefix, so nothing imitates one: the app's key fields carry no placeholder, and the settings-ai shot's key is a run of x's.

To generate the docs' demo videos without recording a screen at all: `bun run demo-video [--locale <code>] [--record] [--out <root>] [--keep-work]` (each locale is one session through the four demos declared in [scripts/demo-video/demos.ts](scripts/demo-video/demos.ts) — `summarize`, `explain`, `follow-up`, `custom`, each picking up where the previous left off — captured continuously and cut into `<root>/<locale>/demo/<demo>.mp4` plus a poster `.jpg`, default root `site/public`, what [site/src/components/DemoVideo.astro](site/src/components/DemoVideo.astro) serves).
It drives the popup through the same harness in headless WebKit, captures its window as 2× frames with a transparent background, and composites them with ffmpeg: the first demo over a page WebKit renders too — a plain, unbranded mail client ([scripts/demo-video/mail.html](scripts/demo-video/mail.html): folders, the inbox list with the mail open, the reading pane) showing the locale's sample mail, selected before the eye, the popup landing top right — and the rest over a plain backdrop, the popup alone.
The sample mail is one in a language the reader does not read — the English mail for every locale, the Japanese mail for English readers — declared in [scripts/demo-video/sample-mail.ts](scripts/demo-video/sample-mail.ts) over `source.en.txt` and `source.ja.txt`, and the same module is what the guide embeds as its sample ([site/src/components/SampleEmail.astro](site/src/components/SampleEmail.astro)), so the mail in the video and the mail on the page are one file; after editing a mail, re-record the locales that read it.
On the page the mail is a figure drawn like the video's reading pane — the subject, the sender, the body as ordinary paragraphs — never a code block: the reader is about to select that text and copy it twice, which a code block's copy button would skip, and monospace would make a mail look like code.
The model's answers are real once: `--record` runs the session against the app's default Gemini model (`GEMINI_DEFAULT_MODEL` in [src/lib/quickstart.ts](src/lib/quickstart.ts), Google's alias for the newest Flash-Lite; `GEMINI_API_KEY` in the environment, about a third of a cent per locale on 3.1 Flash Lite) and keeps everything in `scripts/demo-video/recordings/<locale>.json` — the model, the copied text, what was typed, each reply as text, and the responses as they streamed — and every later run replays that file on the model it names (the harness answers the app's model calls from it, chunk by chunk at the recorded times), so the videos regenerate with no model call and a recording keeps replaying after the default moves on.
A replay shows the product as it is now (the popup, its labels, the prompts) with the recording's content: the copied text, the typed messages, and the replies come from the file — edit them there and the next replay shows the edit (a reply is streamed at the recorded pace, in the recorded shape) — and only the clock is borrowed, so a request that no longer matches the recording's, or a session that made fewer model calls than the recording holds, is reported as drift; `--record` has the model answer afresh.
A replay refuses to run when the locale's mail file no longer matches the recording's copied text — the page behind the first demo is rendered from the file and the popup shows the recording, and a video must not show two mails — so after editing the file, re-record.
The drivers read the popup's state off the DOM (`data-run-state` on the headline, `data-turn-status` on a failed or setup reply — [src/components/popup.tsx](src/components/popup.tsx)), never off icon or utility class names.
A demo can carry captions, burned into the video: [scripts/demo-video/captions.ts](scripts/demo-video/captions.ts) holds one line per beat, per locale and demo (the first demo's four — the mail as it is, the selection, the chord, the summary complete), with `{lang}` / `{lang:in}` / `{lang:into}` for the viewer's language in the form the sentence needs (from [src/lib/language-forms.ts](src/lib/language-forms.ts)); WebKit sets each line in the site's font stack and ffmpeg lays it over the video from its beat's moment, which the generator takes off the page beats and the session's own clock, never off the footage.
The chord is shown, not spelled: its line, the third, writes `{keys}` where the keys go, with the locale's own words around them (`{keys} を押すと`) — the compiler holds every locale to the four beats and to the token — and the generator draws the hero animation's keycaps there, in the line — the modifier pressed and held, C tapped twice, both released as the popup lands — from the very stylesheet the landing page and the welcome screen animate with ([src/assets/hero-demo.css](src/assets/hero-demo.css)): WebKit holds the animation still and is stepped through it a video frame at a time, so the motion and its timing come from that one place and the keys themselves need no translating.
The modifier the keycap reads is the visitor's, so such a demo comes as three cuts, `<demo>.mp4` reading Ctrl/⌘ (for a visitor whose OS the page cannot tell, as with the site's OS wording), `<demo>.ctrl.mp4` reading Ctrl and `<demo>.cmd.mp4` reading ⌘ (one poster, the default's), and the docs head script swaps the source by OS; a locale without an entry gets uncaptioned videos, so captions are part of translating a locale, followed by regenerating it.
Locales default to the recorded ones; recording a locale needs every string the demos type (`instruction`, `concise`) in its `POPUP_RESULT_FIXTURES` entry first, and `--record` without `--locale` takes exactly those locales.
`--keep-work` leaves each run's frames and a `report.json` (step timings, usage, replay drift) under `scratch/demo-video/`; a failed locale keeps them regardless, its `report.json` naming what stopped it.
A `--record` run writes the recording as soon as the session ends, before any video is cut from it, so a failed encode costs no model call: replay the locale to make its videos.
Needs ffmpeg 9 on PATH besides the screenshot prerequisites.

A figure of the docs is drawn from data, not kept as a file — the overview (what goes in, ZenCopy, what comes out; named for what it shows, not for the section that happens to use it): [site/src/lib/overview-diagram.ts](site/src/lib/overview-diagram.ts) holds its labels per locale and builds the SVG (five boxes a side — a mail, a chat, a screen, a file, whatever you copy, and the five prompts, the last box of each side saying "anything" under its name; the prompt names come from the app's own messages, or the prompt files' labels where a locale names none, never a second translation; chips are sized to the labels' ink, measured on the build machine's fonts, so no language has to fit a box; a right-to-left locale gets the figure mirrored, inputs on the right; light theme only, like every picture and video of the docs), the endpoint under [site/src/pages/[lang]/diagrams/](site/src/pages/[lang]/diagrams/) rasterizes it to a 2× PNG at build the way og.png is, and the docs embed it through [site/src/components/Diagram.astro](site/src/components/Diagram.astro); a locale gets the figure the moment its labels exist, so translating the labels is part of translating a locale.

The brand mark is drawn once, in [src/lib/brand.ts](src/lib/brand.ts) — the two arcs on Lucide's 24-unit grid, with functions that render them for a use (color, stroke, placement, a `pathLength` for a draw animation) as SVG strings, plus the raw geometry for React — and no brand file is committed: everything that shows it is rendered from the module when it is built, so a change to the mark is a change to that one file.
The name beside it is always plain text in the surrounding font (never outlines): the app's `ZenCopyMark`, both site headers, and the landing hero inline the mark in `currentColor` and write "ZenCopy" next to it.
The site's `favicon.svg` (the app icon, which the README shows too), `apple-touch-icon.png`, and `og.png` (the mark and the name over the en hero tagline of `landing-copy.ts`) are endpoints under [site/src/pages/](site/src/pages/), built with the site.
[scripts/icons.ts](scripts/icons.ts) renders the app icon set and the tray glyph (macOS's menu-bar template image; the tray of Windows and Linux shows the app icon) into `src-tauri/icons/` (gitignored) through `tauri icon`; `bun run build` runs it first and `tauri dev` runs it before the dev server, so the Rust build always embeds the current brand — after a fresh clone, run `bun run build` (or `bun run icons`) once before a bare `cargo` command.
The dev server's tab icon is the same icon, inlined by a plugin in [vite.config.ts](vite.config.ts).

Run everything relevant to your change before opening a PR.
Windows- and Linux-side compilation is CI's job (the Rust code here is only ever compiled for macOS locally).
See [.github/workflows/ci.yml](.github/workflows/ci.yml) for the exact recipe.

## React

**React Compiler is enabled** (see [vite.config.ts](vite.config.ts)).
It auto-memoizes components and hooks at build time.

- **Do NOT reach for `useCallback`, `useMemo`, or `React.memo` in new code.**
  The compiler handles memoization automatically and more precisely than a human can.
- **Exception**: keep manual `useCallback` / `useMemo` when the memoized value MUST be passed as a `useEffect` dependency and you want a guaranteed-stable reference even if the compiler bails out on that component.
  Add a short comment saying why.
- Follow the [Rules of React](https://react.dev/reference/rules) strictly so the compiler can optimize freely.
  Rule violations cause silent bail-outs (the affected component is skipped, the rest of the app is still optimized).
- So does syntax the compiler cannot lower, and `bun run lint` fails on every bail-out: [scripts/compiler-check.ts](scripts/compiler-check.ts) runs each source under `src/` through the compiler and names the line and the reason.
  Inside a component or a hook it cannot take a `try … finally`, a `throw` inside a `try`, a conditional, logical or optional-chaining expression (`?:`, `&&`, `||`, `??`, `?.`) inside a `try` block, `??=`, or a dynamic `import()`.
  Write around it: compute the value before the `try`, or move the procedure into a module-level function that reports how it ended and let the component act on that (`runPrompt` in [src/components/popup.tsx](src/components/popup.tsx), `editCatalog` in [src/lib/catalog-file.ts](src/lib/catalog-file.ts)).
- **Babel stays on the 7 line** (`@babel/core` in package.json).
  The compiler is built against Babel 7's AST; under Babel 8 it skips every component whose destructured props carry a default (`{ size = "default" }`) — [react/react#36868](https://github.com/react/react/issues/36868).
  Lift the pin, and Dependabot's ignore for it, when a compiler release supports Babel 8; the check above says whether one does.

## TypeScript & frontend style

- Linter: [oxlint](https://oxc.rs/docs/guide/usage/linter.html).
  Do not disable rules inline unless you can justify it in a comment.
- Formatter: [oxfmt](https://oxc.rs/).
  Runs across `**/*.{ts,tsx,md}` unless ignored in [.oxfmtrc.json](.oxfmtrc.json).
- Path alias `@/` points at `src/` (see [tsconfig.json](tsconfig.json) and [vite.config.ts](vite.config.ts)).
- UI primitives live under [src/components/ui/](src/components/ui/); higher level views under [src/components/](src/components/).

## Logging

Both sides share the same sinks (tauri-plugin-log): stdout in dev, a rotating file in the platform log dir in release (macOS: `~/Library/Logs/app.zencopy/`).

- Frontend: log through the scoped logger from [src/lib/log.ts](src/lib/log.ts) — `const log = createLogger("scope")`, then `log.error("what failed", error)`.
  Never call `console.*` or `@tauri-apps/plugin-log` directly: the logger adds the window label, expands errors in full (own properties, stack, cause chain), and redacts secrets and copied content.
  Uncaught errors, unhandled rejections, and `console.warn`/`console.error` are forwarded automatically (`installGlobalErrorLogging` in [src/main.tsx](src/main.tsx)).
- Rust: never discard a `Result` with `let _ =` — use `.or_log("context")` (the `OrLog` trait in [src-tauri/src/lib.rs](src-tauri/src/lib.rs)) so degraded behavior leaves a trace.
  When code falls back silently by design (config parsing, defaults), `log::warn!` the reason first.
- **Privacy: dependency logs are a leak channel.**
  Everything above (redaction, scoping) applies only to _our_ log calls — dependency crates log through `log` directly, and one that processes a capture can write the user's copied content into the log verbatim (html5ever did exactly that, as ~90% of the file).
  This is why the plugin's level is `Info` with `Debug` granted only to our own targets (`zencopy_lib`, `webview`): keep it that way, and before adding or unmuting any dependency that touches captured content, check what it logs.

## i18n

- All user-visible strings live in [src/lib/messages/](src/lib/messages/) — one file per locale (19 languages), each annotated with the `Messages` interface from `types.ts`, so the compiler forces every locale to provide every key.
- Access via `useT()` from [src/lib/i18n.tsx](src/lib/i18n.tsx).
  Do not hard-code English (or Japanese) into components.
- Adding a language = one new locale file and its `LOCALES` and `LOADERS` entries in [src/lib/messages/index.ts](src/lib/messages/index.ts) (a window loads only the language it speaks; the site's build loads what it needs the same way, through `loadMessages`); on the Rust side a `Locale` variant in [src-tauri/src/tray.rs](src-tauri/src/tray.rs) with its tray labels — the compiler asks for them, and a test fails for a frontend locale the enum lacks — and the sentence macOS shows when it asks for the Automation permission, `src-tauri/infoplist/<code>.lproj/InfoPlist.strings` (a test asks for that too).
  The docs side of it: a `POPUP_RESULT_FIXTURES` entry in [src/lib/screenshot-scenarios.ts](src/lib/screenshot-scenarios.ts) (the strings the screenshots show and the demo session types), then `bun run screenshot --locale <code>` and `bun run demo-video --record --locale <code>` for its screenshots and videos, a `LANDING_LOCALES` entry and copy in [site/src/components/landing-copy.ts](site/src/components/landing-copy.ts), and the docs under `site/src/content/docs/<code>/`.
- RTL locales (ar, fa, he) flip the layout via `<html dir>` — use logical Tailwind utilities (`ms-*`, `me-*`, `text-start`, …), never physical ones (`ml-*`, `text-left`), except for screen-physical UI like the popup-corner picker.
  Their messages' arguments — a prompt id, a file name, a key chord, a provider's own error text — are set apart from the sentence by the loader (`isolating` in [src/lib/messages/index.ts](src/lib/messages/index.ts)), so a run keeps its order and the punctuation around it stays on the sentence's side; what a message spells out itself (`.md`, a version with its `v`) goes through `isolate()` ([src/lib/messages/isolate.ts](src/lib/messages/isolate.ts)) by hand.
- Changing a `Messages` key means updating all 19 locale files in the same commit — the build fails otherwise, by design.
- The ja docs are the reference the other locales are translated from, so their prose never hard-codes the reader's language: wherever it means _the language this page is in_, it renders [site/src/components/PageLanguage.astro](site/src/components/PageLanguage.astro), whose `form` attribute picks the shape the sentence needs (`name` 日本語, `in` 日本語で, `into` 日本語に) from [src/lib/language-forms.ts](src/lib/language-forms.ts) — a `Record<Locale, …>`, so every locale must define all three; a translation keeps the component and picks the form its own sentence needs.
  A literal 日本語 in the ja text means Japanese itself and is translated as such; `Intl.DisplayNames` is not used for this, since its one standalone form (Español, Русский, Português (Brasil)) does not fit mid-sentence in a third of the locales.
  外国語 means _a language the reader does not read_ — a translator may make it concrete for the locale.
  The one-line philosophy, where a page quotes it, renders through [site/src/components/Philosophy.astro](site/src/components/Philosophy.astro): the landing copy's line for the page's locale ([site/src/components/landing-copy.ts](site/src/components/landing-copy.ts)), set apart as the landing sets it, so the docs and the landing say it in the same words and a translation retypes nothing.
  The demo videos' sample mail is in a language the reader does not read — English, and Japanese for English readers ([scripts/demo-video/sample-mail.ts](scripts/demo-video/sample-mail.ts)) — so every locale's captions can say the mail is foreign and the summary comes back in the reader's language.
  Frontmatter reaches only text-only places — the meta tags, which search engines and link previews read without a script, and the llms.txt files — so a page's `description` writes `{mod}` where the modifier goes (the landing copy's token too) and the docs collection's schema ([site/src/content.config.ts](site/src/content.config.ts)) spells it the neutral `Ctrl/⌘` as the collection loads, before anything reads it — the one spelling in [src/lib/modifier.ts](src/lib/modifier.ts), which the landing page's meta, its prose before the script runs, its animation, and the neutral screenshot and demo cuts all take from there.
  OS-specific wording (keys, launchers, where the tray icon is) renders through [site/src/components/OsText.astro](site/src/components/OsText.astro) (and [CopyTwice.astro](site/src/components/CopyTwice.astro) for the signal), which the head script swaps to the visitor's OS; its no-JS fallback is English, the site's default language.
  In MDX a tag alone on its line is a block, and the sentence after it becomes a paragraph of its own — so never start a sentence with a tag; put a word before it (the Prose section says why the formatter is part of this).
- **A picture comes before the words for it.**
  A new screen may be announced by one sentence (what appears), then comes its picture, then the reader's action on it — pressing, typing, choosing, whatever that screen asks — so nobody is told to act on something they have not yet seen; a video or figure likewise shows first, and the sentence saying what it shows follows.
  Every locale keeps this order.
- **What the ja docs mark how.**
  A label read off the screen — a button, a tab, a field, a menu item — goes in 「」 (「続行」を押します), as Apple's Japanese documentation does; so does a line of dialogue, which stands on a line of its own.
  Bold is for a term's first appearance (**API キー**) and nothing else.
  Code font is for text the reader types and for literal values, never for a label: to a non-engineer a monospace box says "type this", and [Google's style guide](https://developers.google.com/style/ui-elements) keeps code font off UI elements for the same reason.
  A translation keeps the roles and picks its own marks (English sets labels in bold).
  An icon the reader is to find on the screen is drawn, not named: [site/src/components/Icon.astro](site/src/components/Icon.astro) sets the app's own glyph inline at the text's size — `右上にある <Icon name="settings" /> を押すと` — from Lucide's data in [src/lib/icons.ts](src/lib/icons.ts), the package the popup renders with, so the reader matches a picture rather than a word like 歯車; to a screen reader it is the control's own name from the app's messages, in the page's language, so the prose need not repeat it.
- Docs heading anchors are locale-invariant: every translated heading carries the English page's slug explicitly (`## 見出し {#english-slug}`), so section links are identical in all 19 locales and translators copy them verbatim.
  English itself keeps auto-generated slugs — renaming an English heading is SUPPOSED to ripple, and `starlight-links-validator` fails the site build at every stale anchor until the translations and links catch up.

## Rust & Tauri

- Formatter: `rustfmt` (default settings).
- Linter: `clippy` with `-D warnings` in CI.
  Fix, do not silence, unless suppression is deliberate and commented.
- The Rust side is split by domain: [src-tauri/src/lib.rs](src-tauri/src/lib.rs) holds the `run()` wiring (trigger, setup, invoke handler) plus cross-cutting state; the domains live in sibling modules — `prompts.rs`, `rules.rs`, `capture.rs`, `attachments.rs` (+ `office.rs`), `config.rs`, `shell.rs`, `windows.rs`, `tray.rs`.
  New code goes into the module owning its domain, not into lib.rs.

## TOML

TOML files are linted with [Tombi](https://tombi-toml.github.io/tombi/), the same engine the Tombi VS Code extension uses, so CI catches exactly the warnings authors see locally.
`--error-on-warnings` is on, so deprecations (e.g. `package.authors`) fail CI.

## Prose (Markdown)

All `.md` and `.mdx` prose in this repo uses **Semantic Line Breaks** ([sembr.org](https://sembr.org/)): one physical line per sentence.
Optionally break after independent clauses (`,`, `;`, `:`, `—`) for clarity.
oxfmt's `proseWrap` defaults to `preserve` for both, so hand-authored line breaks are kept as-is.
Do NOT reflow paragraphs to a fixed column width — it hides real prose changes in reflow noise and makes `git blame` sentence-level attribution useless.
The one line oxfmt does re-break is an `.mdx` line that carries a component (`<OsText />`, `<CopyTwice />`, `<PageLanguage />`): it goes through the JSX printer, which splits it at the spaces around the tag once it exceeds `printWidth` — and a tag left alone on a line is a block to MDX, which cuts the paragraph in two on the rendered page.
That is why [.oxfmtrc.json](.oxfmtrc.json) raises `printWidth` to 320 for `site/**/*.mdx` (the most oxfmt accepts) and turns embedded code formatting off there, so fenced samples in docs stay exactly as written.
Still, never start a sentence with a tag — put a word before it.

## Commits

Conventional Commits, English, imperative mood.
Existing history is a good reference:

- `feat: …` / `fix: …` / `refactor: …` / `chore: …` / `docs: …`
- `ci: …` / `build: …` / `style: …`

Keep the summary line short and factual; put the "why" and any surprising context in the body.

## Constraints

- **The `gh` CLI may be used** for GitHub operations (Actions, API queries, releases, PRs).
  Outward-facing or hard-to-reverse operations (merging, publishing a release, changing repo settings) still happen at the user's direction, not on the agent's own initiative.
- **Linux support has boundaries.**
  The global trigger (copycopy) covers GNOME on Wayland (via a bundled GNOME Shell extension, auto-installed on first run) and X11 (key listener).
  On other Wayland compositors (KDE, wlroots, …) the app runs but the trigger stays inert — copycopy logs a warning to stderr.
  Don't claim broader Linux coverage than that in docs or UI.
- **The popup resizes through its own handles on Linux and Windows** ([src/components/resize-handles.tsx](src/components/resize-handles.tsx)): the platforms' resize zone for an undecorated window is the window's outer edge, which the floating card's transparent margin puts out of reach, so the card's visible edge carries invisible strips that start a native resize drag (they begin just inside the runtime's zone, never over it). macOS resizes a borderless window natively and the resize drag API is unsupported there, so the handles do not render.
  The header is the drag handle through its own pointer handler, not `data-tauri-drag-region`: Tauri's script maximizes the window on a double-click, and the popup has to be maximizable — Windows snaps a dragged window to a screen edge only if it has a maximize box (Win+←/→ needs none) — without ever maximizing by accident.
- **On Linux the popup is not a skip-taskbar window** (`expose_popup_to_shell` in [src-tauri/src/windows.rs](src-tauri/src/windows.rs) clears the conf's `skipTaskbar` at startup): GNOME's Tiling Assistant, Ubuntu's default since 23.10 and the handler of Super+←/→ there, refuses to tile a skip-taskbar window, and on GNOME the flag only hides the panel from Alt+Tab, the overview, and the dock.
  The flag stays for Windows, where it removes nothing but the taskbar button.
- **The Windows installer's finish page starts with "Create desktop shortcut" cleared** ([src-tauri/nsis/hooks.nsh](src-tauri/nsis/hooks.nsh), wired in as `bundle.windows.nsis.installerHooks`): Tauri includes that file at the top of its installer.nsi, before the finish-page defines, so its `MUI_FINISHPAGE_SHOWREADME_NOTCHECKED` reaches the Modern UI readme slot the box is built on.
  ZenCopy lives in the tray and nothing opens it from the desktop, so installing is Next, Next, Next, Finish with nothing to un-tick, and the guide shows each of those four screens (a non-engineer checks the screen against the picture) while asking for nothing more.
- **macOS main-thread constraint.** `copycopy` installs `CGEventTap`, which must run on the main run loop; keep the Tauri `setup` hook path intact.
- **macOS reads the browser's address with the user's consent, asked once per browser.**
  copycopy asks the browser through an Apple event, which the hardened runtime refuses without a word unless the app holds `com.apple.security.automation.apple-events` ([src-tauri/Entitlements.plist](src-tauri/Entitlements.plist)) and says why (`NSAppleEventsUsageDescription` in [src-tauri/Info.plist](src-tauri/Info.plist), which Tauri merges into its own).
  The sentence is shown in the user's language: `src-tauri/infoplist/<locale>.lproj/InfoPlist.strings`, one per locale (a test fails for a locale without one), bundled on macOS only ([src-tauri/tauri.macos.conf.json](src-tauri/tauri.macos.conf.json) — as a directory, which keeps the folders; a glob would flatten them).
  The first copy in a browser waits for the answer; in `tauri dev` the request is made in the terminal's name, not the app's.
- **The version is package.json's, and nowhere else.**
  `tauri.conf.json` points at it (`"version": "../package.json"`), so the app, its installers, the update manifest and the site's download links are built from one number; `Cargo.toml` carries none (cargo calls the crate 0.0.0).
  A release is a tag `v<that version>`: the release workflow refuses a tag that says another number.
- **The Linux build's floor is glibc 2.35.**
  The release is built on Ubuntu 22.04 — the oldest base with the WebKitGTK 4.1 Tauri v2 needs — because a binary asks for the glibc it was linked against; the deb and rpm declare that floor and libXtst (`bundle.linux` in `tauri.conf.json`), and the release workflow fails a binary that asks for more.
  The workflow reads the floor from that declaration, so moving the build to a newer image fails the release until the declared floor moves with it — on purpose, never by accident.
- **The update manifest's links are release download addresses.**
  tauri-action writes REST API addresses into `latest.json`, which count against GitHub's hourly quota for unauthenticated requests per IP; the release workflow's `manifest` job rewrites them once every platform has uploaded, and fails when a platform's entry is missing.
  Publish a draft only after that job is green.
- **A pre-installed prompt's catalog role is its id, and listed nowhere.**
  `Prompt::role` in [src-tauri/src/prompts.rs](src-tauri/src/prompts.rs) answers with the id (`zencopy-summarize`, the name `rules.json` knows the prompt by) and `Prompt::roles` puts `default` after it: a config that maps the role gives that prompt a model of its own, one that leaves it out runs the prompt as `default`.
  The id carries the prefix no user's prompt can take, so a role a user makes up for prompts of their own (`summarize`) never moves a pre-installed one.
  Rust says which roles a run tries and in what order, and the frontend takes the first one the config maps (`roleFor` in [src/lib/llm-impl.ts](src/lib/llm-impl.ts)) without telling one prompt from another — so a prompt that joins or leaves `DEFAULT_PROMPTS` needs no change for its role, and its file declares none (a test fails one that does).
  A user's prompt is the opposite on purpose: the role its frontmatter names must be mapped, or the run is a config error, so a prompt sent to a local model never reaches another over a typo.
- **A prompt is known by where its file is, and a prompt folder is what gets shared.**
  Every prompt folder has one shape — Markdown files, in subfolders or not, each a prompt, and a `rules.json` beside them — and [src-tauri/src/folders.rs](src-tauri/src/folders.rs) is where folders are found and walked.
  The user's own is `prompts/` in the config dir, the only one the app writes to; the others are folders added in the settings window (the settings store's `promptFolders`, a list of each one's name and path, in the order the window shows them and its arrows arrange), which the app only reads and re-reads at every copy, so a folder somebody shares through their file sync stays current; the pre-installed prompts are one more folder of that shape, [src-tauri/prompts/](src-tauri/prompts/), embedded at build time with the default rules beside them.
  A prompt's id is its file's path in its folder without `.md`, behind the folder's name for an added one (`Team/mail/reply`): no frontmatter states an id, and a pre-installed prompt's file is named after its id (`zencopy-summarize.md`).
  A name of one part under the reserved `zencopy-` prefix belongs to the pre-installed prompts in every folder alike: a file of that name defines nothing, and a rule that says the name means the pre-installed prompt, this version's or a later one's.
  The loader ([src-tauri/src/prompts.rs](src-tauri/src/prompts.rs)) decides what each prompt is — pre-installed, the user's, or shared — and keeps the file it came from, so saving, deleting and exporting act on a prompt it listed, never on a path made up from an id.
  Precedence is pre-installed, then the user's, then the added folders in the order of their list, which is the user's to arrange; the same order holds for rules — the user's overrides, each added folder's, then the user's kind map — and every `rules.json` is read one way: a rule names a prompt by its path in the folder the file is in, so a folder reads the same wherever it is added and under whatever name.
  Only an added folder's word on the capture kinds is not read.
  A rule whose prompt is not there is passed over and a kind whose prompt is not there runs the pre-installed default: a shared prompt comes and goes with its folder.
  A label is unique among the prompts listed without a folder's name (the pre-installed and the user's); a shared prompt is listed under its folder's name, and what its owner calls it is no obstacle to the user's.
  The walk follows no links, passes over names starting with a dot, and stops after 5,000 files and folders, so a folder added by mistake costs a bounded look at every copy; a file with no frontmatter is a README and is not logged, one with broken frontmatter is.
  What the loaders find wrong is said once per run (`warn_once` in [src-tauri/src/lib.rs](src-tauri/src/lib.rs)), not at every copy: the files are re-read each time, and a shared folder's are not the log's reader's to mend.
  The commands that read the folders are `(async)`, off the main thread — every window runs on it, and on macOS the key listener — so the settings window numbers its reloads and drops an answer that a later one has overtaken.
  The app knows nothing of what keeps a folder current — a file sync service, a network drive, a checkout — so the UI and the docs name no service: a folder is whatever the system shows as one.
  Read from the source and not yet seen running: a file a sync client keeps online-only on Windows — a placeholder of the Cloud Files API — is a plain file to Rust's `file_type()` (a placeholder's reparse tag is no name surrogate), so the walk reads it.

## Where to look first

| You want to change…           | Start here                                                                                                                                                   |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| The popup (copy → AI result)  | [src/components/popup.tsx](src/components/popup.tsx)                                                                                                         |
| Settings window               | [src/components/settings.tsx](src/components/settings.tsx)                                                                                                   |
| About window                  | [src/components/about.tsx](src/components/about.tsx)                                                                                                         |
| AI provider / catalog         | [src/lib/llm.ts](src/lib/llm.ts); `ai-sdk-catalog.json` lives in the app config dir                                                                          |
| Global trigger, tray, windows | [src-tauri/src/lib.rs](src-tauri/src/lib.rs) (wiring), [src-tauri/src/tray.rs](src-tauri/src/tray.rs), [src-tauri/src/windows.rs](src-tauri/src/windows.rs)  |
| Prompt templates              | [src-tauri/prompts/](src-tauri/prompts/) (pre-installed, embedded at build time, immutable at runtime); the user's live in `prompts/` of the app config dir  |
| Prompt folders, shared ones   | [src-tauri/src/folders.rs](src-tauri/src/folders.rs) (where prompts and rules are read from), [src-tauri/src/rules.rs](src-tauri/src/rules.rs) (their order) |
| Homepage / docs (zencopy.app) | [site/](site/) — Astro + Starlight, deployed via Cloudflare Workers                                                                                          |
| The brand mark and icons      | [src/lib/brand.ts](src/lib/brand.ts) — nothing else: every icon is rendered from it when the app or the site is built; the name is text                      |
