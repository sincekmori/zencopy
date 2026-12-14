# Site notes (`site/`)

The homepage and the docs (zencopy.app): Astro + Starlight, deployed via Cloudflare Workers.
The repo's notes are in [AGENTS.md](../AGENTS.md); these are the rules of the docs' prose and pictures, which no code states.
No workflow builds the site, so check a change to it with `bun run --cwd site build`: the links validator runs only there.
What the Worker does — the redirect at `/`, a page as Markdown — is not in `astro dev`: check it on the built site with `bun run --cwd site/worker preview` (`curl -H 'Accept: text/markdown' localhost:4173/ja/getting-started/`).

## Writing and translating the docs

- **The ja docs are the reference** the other locales are translated from, so their prose never hard-codes the reader's language: wherever it means _the language this page is in_, it renders `<PageLanguage form="…" />` (`name` 日本語, `in` 日本語で, `into` 日本語に), and a translation keeps the component and picks the form its own sentence needs.
  A literal 日本語 in the ja text means Japanese itself and is translated as such.
  外国語 means _a language the reader does not read_ — a translator may make it concrete for the locale.
- **What differs from reader to reader is a component, never typed text**: OS-specific wording (keys, launchers, where the tray icon is) is `<OsText />`, the signal `<CopyTwice />`, the one-line philosophy `<Philosophy />`, and a page's `description` writes `{mod}` where the modifier key goes.
- **Never start a sentence with a tag — put a word before it.**
  In MDX a tag alone on its line is a block, and the sentence after it becomes a paragraph of its own.
  The formatter is part of this: oxfmt re-breaks an `.mdx` line that carries a component once it exceeds `printWidth`, which is why [.oxfmtrc.json](../.oxfmtrc.json) raises it to 320 for `site/**/*.mdx`.
- **A picture comes before the words for it.**
  A new screen may be announced by one sentence (what appears), then comes its picture, then the reader's action on it — pressing, typing, choosing, whatever that screen asks — so nobody is told to act on something they have not yet seen; a video or figure likewise shows first, and the sentence saying what it shows follows.
  Every locale keeps this order.
- **What the ja docs mark how.**
  A label read off the screen — a button, a tab, a field, a menu item — goes in 「」 (「続行」を押します), as Apple's Japanese documentation does; so does a line of dialogue, which stands on a line of its own.
  Bold is for a term's first appearance (**API キー**) and nothing else.
  Code font is for text the reader types and for literal values, never for a label: to a non-engineer a monospace box says "type this".
  A translation keeps the roles and picks its own marks (English sets labels in bold).
  An icon the reader is to find on the screen is drawn, not named — `右上にある <Icon name="settings" /> を押すと` — so the reader matches a picture rather than a word like 歯車.
- **Heading anchors are locale-invariant**: every translated heading carries the English page's slug explicitly (`## 見出し {#english-slug}`), so section links are identical in all 19 locales and translators copy them verbatim.
  English itself keeps auto-generated slugs — renaming an English heading is supposed to ripple, and `starlight-links-validator` fails the site build at every stale anchor until the translations and links catch up.
- **A capture of another company's screen is unaltered**: resizing is the only edit allowed — no cropping, no annotation — so any "press here" goes into the prose.
  Microsoft's are credited with its own sentence, which `<MicrosoftScreenshot />` carries under each capture.
  The captures need no retake per release (the text beside the installer's says the version shown may be older); retake the AI Studio ones, in every language AI Studio offers, when its screens change.
- Every picture and video of the docs is light theme only.

## Development

When starting the dev server, use background mode:

```
astro dev --background
```

Manage the background server with `astro dev stop`, `astro dev status`, and `astro dev logs`.
