/* oxlint-disable unicorn/no-null, no-underscore-dangle -- the Tauri IPC wire
   format speaks `null` and names its global `__TAURI_INTERNALS__`; a mock
   must speak the same dialect. */
/** Dev-only screenshot harness: renders the app's windows in a plain browser
 *  by mocking the Tauri IPC layer, so per-locale screenshots can be taken
 *  headlessly (scripts/screenshot.ts) with no window automation and no OS
 *  screen-recording permission. Entry: /screenshot.html, served by the
 *  runners' own dev server (or `bun run dev`, to look at it in a browser) —
 *  this module is never imported by the app itself.
 *
 *  URL parameters:
 *  - `window`:  the window to render (`settings` | `popup` | `about`),
 *               default `settings`.
 *  - `locale`:  a concrete app locale (`ja`, `zh-Hans`, …), default `en`.
 *  - `welcome`: when present, first-run state (the welcome screen).
 *  - `store`:   JSON object merged into the mocked settings store, for
 *               anything beyond the shortcuts above.
 *  - `screenshot`: a scenario name read by the app itself
 *               (`screenshotScenario` in src/lib/screenshot.ts).
 *
 *  The driver global, `globalThis.__zencopyHarness`, is the channel for what
 *  cannot ride a URL. A driver seeds it before this module runs (Playwright's
 *  `addInitScript`) and this module completes it:
 *  - `catalog` (in): the app's AI settings as the settings plugin holds
 *               them: the ai-sdk-catalog config's text, and the keys it
 *               names — with a real API key among them, the popup runs real
 *               model calls (the demo recordings). Never a URL parameter: a
 *               key must not land in a URL or a log line.
 *  - `settings` (in): the app's state for the shot — settings.json's keys as
 *               src/lib/settings.ts names them, and `autostart` for the
 *               login-time start, which the autostart plugin holds rather
 *               than the store — laid over the store mock's defaults.
 *  - `emit` (out): `emit(event, payload)` delivers a Tauri event to the app's
 *               `listen` handlers, the way Rust's `emit` would — a `capture`
 *               event with a CapturePayload is a C+C without the trigger.
 *  - `exchanges` (out): every cross-origin `fetch` the app made — the model
 *               calls — with the response as it streamed in, chunk by chunk
 *               with timings. What a demo recording keeps.
 *  - `replay` (in): recorded exchanges to serve instead of the network, in
 *               order, each chunk at its recorded time — the same demo
 *               again, without a model call.
 *  - `unhandled` (out): the commands the app invoked that the mock has no
 *               handler for — a screen that depends on one is not the app's,
 *               so a driver fails on any.
 *  - `folders` (in): the prompt folders the user has added, each with the
 *               prompts and rules it brings — a screen with somebody's
 *               shared folder on it.
 *
 *  Mock data is the real thing where the dev server can reach it: the
 *  pre-installed prompts and each kind's default come from src-tauri/, not copies.
 */

import { memoryHost } from "ai-sdk-catalog-settings";
import kindsRaw from "../../src-tauri/prompts/kinds.json?raw";
import promptsRs from "../../src-tauri/src/prompts.rs?raw";
import { version } from "../../package.json";
import type { FolderRoot, PromptInfo, PromptsTab } from "../lib/prompts.ts";
import type { HarnessGlobal, Replay } from "./harness-global.ts";
import type { ModelCall } from "./model-call.ts";

// Playwright's WebKit driver crashes rendering console previews of object
// arguments — stringify everything the page logs.
for (const method of ["log", "warn", "error", "info", "debug"] as const) {
  const original = console[method].bind(console);
  console[method] = (...args: unknown[]): void => {
    original(
      ...args.map((arg) => {
        if (typeof arg !== "object" || arg === null) {
          return arg;
        }
        try {
          return JSON.stringify(arg);
        } catch {
          return String(arg);
        }
      }),
    );
  };
}

const params = new URLSearchParams(globalThis.location.search);

// ---- The mocked settings store ------------------------------------------

const storeData: Record<string, unknown> = {
  locale: params.get("locale") ?? "en",
  theme: "light",
  textSize: "standard",
};
if (!params.has("welcome")) {
  storeData["welcomeSeen"] = true;
}

// ---- Real data from src-tauri/, served by the dev server ----------------

/** The pre-installed prompts' ids, in the order the app lists them:
 *  DEFAULT_PROMPTS in src-tauri/src/prompts.rs, read off its
 *  `builtin!("zencopy-…")` entries. Each id is its file's name, as every
 *  prompt's is its file's place. */
const BUILTIN_IDS = [...promptsRs.matchAll(/builtin!\("(zencopy-[a-z]+)"\)/gu)].map(
  (match) => match[1] ?? "",
);

/** The pre-installed prompts, parsed from their real .md sources, in the
 *  app's order. The frontmatter dialect (plain `key: value` plus `|-`
 *  blocks) mirrors the parser in src-tauri/src/prompts.rs — that file owns
 *  the format; keep in step. */
function builtinPrompts(): PromptInfo[] {
  const sources = import.meta.glob("/src-tauri/prompts/*.md", {
    query: "?raw",
    import: "default",
    eager: true,
  }) as Record<string, string>;
  return BUILTIN_IDS.map((id) => parsePrompt(id, sources[`/src-tauri/prompts/${id}.md`] ?? ""));
}

function parsePrompt(id: string, raw: string): PromptInfo {
  const [, front = "", body = ""] = /^---\n([\s\S]*?)\n---\n([\s\S]*)$/u.exec(raw) ?? [];
  const fields: Record<string, string> = {};
  let block: string | undefined;
  for (const line of front.split("\n")) {
    const match = /^(\w+):\s*(.*)$/u.exec(line);
    if (match?.[1] !== undefined && match[2] !== undefined) {
      block = match[2] === "|-" ? match[1] : undefined;
      fields[match[1]] = block === undefined ? match[2] : "";
    } else if (block !== undefined) {
      fields[block] = `${fields[block]}${fields[block] === "" ? "" : "\n"}${line.slice(2)}`;
    }
  }
  return {
    id,
    label: fields["label"] ?? "",
    instructions: fields["instructions"] ?? "",
    prompt: body.trim(),
    // A pre-installed prompt's role is its id, and a run tries it before
    // `default` (Prompt::role and Prompt::roles in prompts.rs).
    role: id,
    roles: [id, "default"],
    folder: null,
    dir: null,
    path: id,
    fixed: true,
  };
}

// ---- The driver global ---------------------------------------------------

const harnessHost = globalThis as { __zencopyHarness?: HarnessGlobal };
const harness: HarnessGlobal = harnessHost.__zencopyHarness ?? {};
harnessHost.__zencopyHarness = harness;
const { autostart: autostartOn, ...seededSettings } = harness.settings ?? {};
Object.assign(storeData, seededSettings);

/** What the mock's user-context.md says (`read_user_context`). */
let userContext = "";

/** What the settings plugin (tauri-plugin-ai-sdk-catalog) keeps, in memory
 *  for the page's lifetime: the config file's text — none where nothing was
 *  seeded, which the app reads as "nothing configured" — and the keys the
 *  keychain would hold. */
const aiSettings = memoryHost(harness.catalog);

// ---- The model calls, recorded or replayed ------------------------------

const seconds = (since: number): number => Number(((performance.now() - since) / 1000).toFixed(3));

/** The response's body passed through as it arrives, each chunk also noted
 *  on the exchange with its arrival time. */
function recordedBody(response: Response, record: ModelCall, startedAt: number): Response {
  const source = response.body;
  if (source === null) {
    return response;
  }
  const reader = source.getReader();
  const decoder = new TextDecoder();
  const body = new ReadableStream<Uint8Array>({
    async pull(controller) {
      const { done, value } = await reader.read();
      if (done) {
        const tail = decoder.decode();
        if (tail !== "") {
          record.chunks.push([seconds(startedAt), tail]);
        }
        controller.close();
        return;
      }
      record.chunks.push([seconds(startedAt), decoder.decode(value, { stream: true })]);
      controller.enqueue(value);
    },
    cancel: (reason) => reader.cancel(reason),
  });
  return new Response(body, {
    status: response.status,
    statusText: response.statusText,
    headers: response.headers,
  });
}

/** A recorded response body, its chunks arriving at their recorded times. */
function replayedBody(take: Replay, signal: AbortSignal): ReadableStream<Uint8Array> {
  const encoder = new TextEncoder();
  return new ReadableStream<Uint8Array>({
    start(controller) {
      let open = true;
      const timers = take.chunks.map(([at, text]) =>
        setTimeout(() => {
          controller.enqueue(encoder.encode(text));
        }, at * 1000),
      );
      // Same delay as the last chunk: timers fire in scheduling order.
      timers.push(
        setTimeout(
          () => {
            open = false;
            controller.close();
          },
          (take.chunks.at(-1)?.[0] ?? 0) * 1000,
        ),
      );
      signal.addEventListener(
        "abort",
        () => {
          for (const timer of timers) {
            clearTimeout(timer);
          }
          if (open) {
            open = false;
            controller.error(signal.reason);
          }
        },
        { once: true },
      );
    },
  });
}

// Every cross-origin fetch — the model calls; the dev server's own are left
// alone — is noted on `harness.exchanges`, and answered from `harness.replay`
// when a driver seeded one. The SDK reads `globalThis.fetch` per call, so the
// wrapper only has to be in place before the app's first call: now.
const originalFetch = globalThis.fetch.bind(globalThis);
let served = 0;
globalThis.fetch = async (input: RequestInfo | URL, init?: RequestInit): Promise<Response> => {
  const request = new Request(input, init);
  const url = new URL(request.url);
  if (url.origin === globalThis.location.origin) {
    return originalFetch(request);
  }
  // A key travels as a header here, never in the URL — but a URL is what
  // gets written down, so make sure by construction.
  url.searchParams.delete("key");
  const record: ModelCall = {
    url: url.href,
    method: request.method,
    body: await request.clone().text(),
    status: 0,
    contentType: null,
    chunks: [],
  };
  (harness.exchanges ??= []).push(record);
  const startedAt = performance.now();
  if (harness.replay !== undefined) {
    const take = harness.replay[served];
    served += 1;
    if (take === undefined) {
      throw new Error(
        `harness replay: the app made a ${served}th model call, the recording has none`,
      );
    }
    record.status = take.status;
    record.contentType = take.contentType;
    record.chunks = take.chunks;
    return new Response(replayedBody(take, request.signal), {
      status: take.status,
      headers: take.contentType === null ? {} : { "content-type": take.contentType },
    });
  }
  const response = await originalFetch(request);
  record.status = response.status;
  record.contentType = response.headers.get("content-type");
  return recordedBody(response, record, startedAt);
};

// ---- The Tauri IPC mock -------------------------------------------------

let nextId = 0;

/** The callbacks `transformCallback` was handed, by the id it returned —
 *  what a real Tauri keeps as `window._<id>` so Rust can call back into the
 *  page. Kept here so events can reach the app's `listen` handlers. */
const callbacks = new Map<number, (payload: unknown) => void>();

/** The live `listen` subscriptions: listener id → event name and the
 *  callback id to hand the event to. `unlisten` removes by listener id, in
 *  both places the API does it (the plugin-internals map and the command). */
const listeners = new Map<number, { event: string; handler: number }>();

/** Deliver an event the way Rust's `emit` reaches the page: every listener of
 *  that name gets the `{ event, id, payload }` record `listen` handlers read
 *  (`id` is the listener's own, what `once` unlistens with). */
function emit(event: string, payload: unknown): number {
  let delivered = 0;
  for (const [id, listener] of listeners) {
    const receive = listener.event === event ? callbacks.get(listener.handler) : undefined;
    if (receive !== undefined) {
      receive({ event, id, payload });
      delivered += 1;
    }
  }
  return delivered;
}
harness.emit = emit;

/** Where the mock says the user's own prompt folder is. */
const OWN_FOLDER = "/config/prompts";

/** The prompt folders the driver seeded as added (see HarnessGlobal). */
function addedFolders(): NonNullable<HarnessGlobal["folders"]> {
  return harness.folders ?? [];
}

/** Every prompt the mock lists: the pre-installed ones, then those of the
 *  folders a driver seeded, each known by where its file is. */
function allPrompts(): PromptInfo[] {
  return [
    ...builtinPrompts(),
    ...addedFolders().flatMap((folder) =>
      folder.prompts.map((prompt) => ({
        ...prompt,
        id: `${folder.path}/${prompt.path}`,
        // What a rule of the folder calls it: its file there, `.md` and all
        // (`rule_name` in rules.rs).
        path: `${prompt.path}.md`,
        role: null,
        roles: ["default"],
        folder: folder.title,
        dir: folder.path,
        fixed: folder.repository !== undefined,
      })),
    ),
  ];
}

/** The folders prompt folders are looked for in, as the mock has them: the
 *  user's own, which holds nothing here, then the added ones, each a prompt
 *  folder — with its rules — unless it is not there to be one. A rule's
 *  prompt is one of its folder's, or a pre-installed one; any other name is
 *  a prompt that is not there. */
function folderRoots(): FolderRoot[] {
  return [
    {
      path: OWN_FOLDER,
      title: null,
      repository: null,
      stale: null,
      state: "ready",
      folders: [
        { dir: OWN_FOLDER, name: null, fixed: false, rules: [], problem: null, broken: [] },
      ],
    },
    ...addedFolders().map((folder) => {
      const idOf = (name: string): string | null => {
        if (BUILTIN_IDS.includes(name)) {
          return name;
        }
        const own = folder.prompts.find((prompt) => `${prompt.path}.md` === name);
        return own === undefined ? null : `${folder.path}/${own.path}`;
      };
      const listed = folder.state !== "away" && folder.state !== "plain";
      const itself = {
        dir: folder.path,
        name: folder.title,
        fixed: folder.repository !== undefined,
        rules: folder.rules.map((rule) => ({
          when: rule.when,
          prompt: rule.prompt,
          id: idOf(rule.prompt),
          on: rule.on ?? true,
        })),
        problem: folder.problem ?? null,
        broken: folder.broken ?? [],
      };
      return {
        path: folder.path,
        title: folder.title,
        repository: folder.repository ?? null,
        stale: folder.stale ?? null,
        state: folder.state,
        folders: listed ? [itself] : [],
      };
    }),
  ];
}

/** Handlers by command — only what the app actually invokes; an unhandled
 *  command warns below and is noted for the driver, which is the signal to
 *  extend this map. */
const handlers: Record<string, (args: Record<string, unknown>) => unknown> = {
  "plugin:store|load": () => 1,
  "plugin:store|get": (args) => {
    const value = storeData[args["key"] as string];
    return [value === undefined ? null : value, value !== undefined];
  },
  "plugin:store|set": (args) => {
    storeData[args["key"] as string] = args["value"];
    return null;
  },
  "plugin:event|listen": (args) => {
    nextId += 1;
    listeners.set(nextId, { event: args["event"] as string, handler: args["handler"] as number });
    return nextId;
  },
  "plugin:event|unlisten": (args) => {
    listeners.delete(args["eventId"] as number);
    return null;
  },
  // A frontend emit reaches this same page in Tauri too (the windows
  // broadcast settings changes to each other, themselves included).
  "plugin:event|emit": (args) => {
    emit(args["event"] as string, args["payload"]);
    return null;
  },
  "plugin:autostart|is_enabled": () => autostartOn === true,
  // Sinks, not data: the log plugin must swallow silently — an "unhandled"
  // warning for it would be forwarded to the log plugin again, and that
  // recursion has crashed the WebKit renderer — and the zoom call is a no-op
  // in a plain browser.
  "plugin:log|log": () => null,
  "plugin:webview|set_webview_zoom": () => null,
  // What a real prompt run touches besides the model: the usage ledger
  // append is kept for the driver's report, the copied-result clipboard
  // write has no one to see it here, and the popup's hide-on-dismiss has no
  // window to hide.
  record_usage: (args) => {
    (harness.usage ??= []).push(args);
    return null;
  },
  "plugin:clipboard-manager|write_text": () => null,
  "plugin:window|hide": () => null,
  // A diagram filling the screen fills this page, which stays as large as the
  // driver made it; there is no Downloads folder to save one to.
  expand_popup: () => null,
  save_diagram: () => null,
  // The page IS the window, on screen (what useWindowOpen asks).
  "plugin:window|is_visible": () => true,
  // What Rust says of the app's update, and the About window's look for
  // one: none, ever, here.
  update_state: () => ({ update: { phase: "none" }, check: "idle" }),
  check_update: () => null,
  // The trigger's last word on itself: nothing to report — it works.
  trigger_status: () => null,
  // What the popup lists, and what the settings window's prompts tab does:
  // the prompts, the prompt each kind of copy runs out of the box (from the
  // real kinds.json), and the folders.
  list_prompts_ui: allPrompts,
  prompts_tab: (): PromptsTab => ({
    prompts: allPrompts(),
    kinds: JSON.parse(kindsRaw) as PromptsTab["kinds"],
    roots: folderRoots(),
  }),
  // The quick slots, as the store mock has them — a scenario may seed them —
  // or out of the box: one for each pre-installed prompt.
  get_quick_prompts: () => storeData["quickPrompts"] ?? BUILTIN_IDS,
  // The buttons of the folder list: there is no picker to choose in and no
  // file browser to open here; taking a folder off the list and moving it one
  // place are just that.
  add_prompt_folder: () => null,
  // A repository is added without a network to copy it over: its copy is
  // there at once, empty, and called what was typed — how Rust names one is
  // Rust's to know.
  add_prompt_repository: (args) => {
    const repository = args["address"] as string;
    harness.folders = [
      ...addedFolders(),
      {
        path: `/repositories/${repository}`,
        title: repository,
        repository,
        state: "ready",
        prompts: [],
        rules: [],
      },
    ];
    return null;
  },
  update_prompt_repository: () => null,
  make_prompt_folder_at: () => null,
  open_prompt_folder: () => null,
  remove_prompt_folder: (args) => {
    harness.folders = addedFolders().filter((folder) => folder.path !== args["path"]);
    return null;
  },
  move_prompt_folder: (args) => {
    const folders = [...addedFolders()];
    const at = folders.findIndex((folder) => folder.path === args["path"]);
    const to = args["up"] === true ? at - 1 : at + 1;
    const moved = folders[at];
    const other = folders[to];
    if (moved !== undefined && other !== undefined) {
      folders[at] = other;
      folders[to] = moved;
      harness.folders = folders;
    }
    return null;
  },
  read_usage_stats: () => [],
  "plugin:ai-sdk-catalog|load": () => aiSettings.load(),
  "plugin:ai-sdk-catalog|save": (args) => aiSettings.save(args["text"] as string),
  "plugin:ai-sdk-catalog|lookup": (args) => aiSettings.lookup(args["names"] as string[]),
  "plugin:ai-sdk-catalog|set_key": (args) =>
    aiSettings.setKey(args["name"] as string, args["value"] as string | undefined),
  // What the user says of themselves is a file of theirs: nothing here until
  // the settings window writes it.
  read_user_context: () => userContext,
  write_user_context: (args) => {
    userContext = (args["text"] as string).trim();
    return null;
  },
  app_info: () => ({
    name: "ZenCopy",
    version,
    os: "macOS",
    copyright: `© ${new Date().getFullYear()} Shinsuke Mori`,
  }),
};

interface TauriInternals {
  metadata: {
    currentWindow: { label: string };
    currentWebview: { label: string; windowLabel: string };
  };
  transformCallback: (fn: (payload: unknown) => void, once?: boolean) => number;
  unregisterCallback: (id: number) => void;
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
}

const label = params.get("window") ?? "settings";
(globalThis as unknown as { __TAURI_INTERNALS__: TauriInternals }).__TAURI_INTERNALS__ = {
  metadata: {
    currentWindow: { label },
    currentWebview: { label, windowLabel: label },
  },
  transformCallback: (fn, once = false) => {
    nextId += 1;
    const id = nextId;
    callbacks.set(id, (payload) => {
      if (once) {
        callbacks.delete(id);
      }
      fn(payload);
    });
    return id;
  },
  unregisterCallback: (id) => {
    callbacks.delete(id);
  },
  invoke: (cmd, args = {}) => {
    const handler = handlers[cmd];
    if (handler === undefined) {
      console.warn(`tauri mock: unhandled command ${cmd}`, args);
      (harness.unhandled ??= []).push(cmd);
      return Promise.resolve(null);
    }
    return Promise.resolve(handler(args));
  },
};

// The event plugin's own global: `unlisten` calls this before the command
// (the API keeps its listener map page-side), and without it every unlisten
// — StrictMode's mount-unmount-mount included — rejects with a TypeError.
(
  globalThis as unknown as {
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: (event: string, id: number) => void };
  }
).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
  unregisterListener: (_event, id) => {
    listeners.delete(id);
  },
};

// The mock must exist before any app module evaluates — hence dynamic.
await import("@/main.tsx");
