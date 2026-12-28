import type { Seed } from "ai-sdk-catalog-settings";
import type { ModelCall } from "./model-call.ts";

/** The harness's driver global, `globalThis.__zencopyHarness` — the channel
 *  between a driver (scripts/screenshot.ts, scripts/demo-video.ts) and the
 *  page for what cannot ride a URL. A driver seeds the `In` fields before the
 *  page's scripts run and reads the `Out` ones off the page; harness.ts is
 *  the other end of each. One shape, so neither side can misname a field. */
export interface HarnessGlobal {
  /** In: the app's AI settings, as the settings plugin holds them — the
   *  config file's text, and the keys it names (in the app: the system
   *  keychain). Left out, nothing is set up. */
  catalog?: Seed;
  /** In: the app's state for the shot — settings.json's keys (popupCorner,
   *  theme, textSize, devMode, …) and `autostart`; a key left out keeps the
   *  store mock's default, so a plain shot shows the app as installed. */
  settings?: Record<string, unknown>;
  /** Out: deliver a Tauri event to the app's listeners; returns how many
   *  received it, so a driver can tell "nobody listens yet" from "handled". */
  emit?: (event: string, payload: unknown) => number;
  /** Out: every `record_usage` call's arguments (prompt, kind, model,
   *  tokens), so a driver can report what its real model calls cost. */
  usage?: unknown[];
  /** Out: the model calls, as they went over `fetch` (see {@link ModelCall}). */
  exchanges?: ModelCall[];
  /** In: recorded responses to answer the app's model calls with, in order. */
  replay?: Replay[];
  /** Out: the commands invoked that no handler answers. */
  unhandled?: string[];
  /** In: the prompt folders the user has added — what the app lists besides
   *  the pre-installed prompts. */
  folders?: HarnessFolder[];
}

/** An added folder as the harness serves it — a prompt folder with none
 *  inside it: what Rust would read off the folder's files (`prompts_tab`,
 *  `list_prompts_ui`). A prompt's `path` is where its file is in the folder,
 *  without `.md`; a rule of the folder names it with it (`mail/reply.md`),
 *  and a pre-installed prompt by its id. The shapes are spelled
 *  out here, not taken from src/lib/prompts.ts: the drivers read this file
 *  too, and they are built without the app's `@/` paths; harness.ts holds
 *  what it makes of a folder to the app's own types. */
interface HarnessFolder {
  path: string;
  /** What it is called on screen. */
  title: string;
  /** What the repository it is the app's copy of is called, where it is
   *  one — which is also what makes its prompts and rules ones to read — and
   *  why the copy could not be brought up to date, where it could not. */
  repository?: string;
  stale?: string;
  /** How far the app has come with it (FolderRoot's `state`). */
  state: "reading" | "away" | "plain" | "unread" | "ready";
  prompts: { path: string; label: string; instructions: string; prompt: string }[];
  /** Its rules; one is on unless it says otherwise. */
  rules: { when: Record<string, string | number>; prompt: string; on?: boolean }[];
  /** Why its zencopy.json gives no rules, for a folder whose file does not
   *  read. */
  problem?: string;
  /** The files in it that do not read as the prompts they set out to be. */
  broken?: { file: string; reason: string }[];
}

/** What a replayed call needs of a {@link ModelCall}: the response. */
export type Replay = Pick<ModelCall, "status" | "contentType" | "chunks">;
