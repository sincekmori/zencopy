import { invoke } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import {
  Check,
  Copy,
  ExternalLink,
  LayoutGrid,
  LoaderCircle,
  PenLine,
  RotateCcw,
  Settings,
  Square,
  TriangleAlert,
  X,
} from "lucide-react";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import { Markdown } from "@/components/markdown.tsx";
import { SourceView } from "@/components/source-view.tsx";
import { Button } from "@/components/ui/button.tsx";
import { FIELD } from "@/components/ui/field.ts";
import { ResizeHandles } from "@/components/resize-handles.tsx";
import { ZenCopyMark } from "@/components/zencopy-mark.tsx";
import { CUSTOM_PROMPT_ID, type PromptInfo, listPrompts, PROMPTS_CHANGED } from "@/lib/prompts.ts";
import {
  ATTACHMENT_TOO_LARGE,
  buildAttachments,
  type CapturePayload,
  CapturePayloadSchema,
  FILE_UNREADABLE_PREFIX,
  MAX_ATTACHMENT_MB,
  sourceSignature,
  UNSUPPORTED_FILE_PREFIX,
} from "@/lib/capture.ts";
import { formatUsd, monthCostUsd } from "@/lib/costs.ts";
import { directionOf } from "@/lib/direction-of.ts";
import { usePromptLabel, useLocale, useT } from "@/lib/i18n.tsx";
import { isImeKey } from "@/lib/ime.ts";
import { createLogger, errorMessage } from "@/lib/log.ts";
import type { Locale, Messages } from "@/lib/messages/index.ts";
import {
  type Exchange,
  EMPTY_RESULT,
  INVALID_CONFIG,
  NOT_CONFIGURED,
  streamPrompt,
  type StreamOutcome,
  TIMED_OUT,
  warmUp,
} from "@/lib/llm.ts";
import { TRIGGER_MODIFIER } from "@/lib/platform.ts";
import { mendDiagrams, withFence } from "@/lib/reply-diagrams.ts";
import {
  getCostLimit,
  getQuickPrompts,
  QUICK_PROMPTS_CHANGED,
  isConfirmAttachments,
  isDevMode,
  isPopupCostShown,
  isStatsEnabled,
  setConfirmAttachments,
} from "@/lib/settings.ts";
import type { SettingsTab } from "@/lib/settings-tabs.ts";
import { cn } from "@/lib/utils.ts";
import { openSite } from "@/lib/site.ts";
import { useUpdateVersion } from "@/lib/updater.ts";
import { useLiveValue, useTauriEvent } from "@/lib/use-tauri-event.ts";
import { screenshotScenario } from "@/lib/screenshot.ts";
import { POPUP_CUSTOM_SCENARIO, POPUP_RESULT_SCENARIO } from "@/lib/screenshot-scenarios.ts";
import type * as Scenarios from "@/lib/screenshot-scenarios.ts";

type Result =
  // The last turn streams; completed turns before it are settled.
  | { phase: "running"; turns: Exchange[] }
  // `setup` marks "no provider configured yet": guidance, not an error — the
  // popup stays calm and offers a way into settings instead of red text.
  // `stopped` marks a last turn the user cut short: what arrived is kept and
  // shown, but it is not the answer — it never passes for a finished one.
  | { phase: "done"; turns: Exchange[]; ok: boolean; setup?: boolean; stopped?: boolean };

/** How often a streaming reply repaints. Every chunk re-parses the whole
 *  reply as Markdown, so a provider that streams token by token would repaint
 *  — and re-parse — hundreds of times a second on a long answer. */
const STREAM_PAINT_MS = 50;

/** A single keycap, e.g. ⌘ or C. */
function Kbd({ children }: { children: React.ReactNode }): React.JSX.Element {
  return (
    <kbd className="inline-flex min-w-6 items-center justify-center rounded-md border bg-muted px-2 py-1 font-mono text-xs font-medium text-foreground shadow-sm">
      {children}
    </kbd>
  );
}

const log = createLogger("popup");

/** What a press on the header must not drag by — the controls in it, the
 *  same set Tauri's drag script exempts. */
const CLICKABLE = [
  "a",
  "button",
  "input",
  "select",
  "textarea",
  "label",
  "summary",
  "[contenteditable]:not([contenteditable='false'])",
  "[tabindex]:not([tabindex='-1'])",
  "[role='button']",
  "[role='link']",
  "[role='menuitem']",
  "[role='tab']",
  "[role='checkbox']",
  "[role='radio']",
  "[role='switch']",
  "[role='option']",
].join(", ");

/** Start the OS's move of the window from a primary-button press on the
 *  header, unless the press lands on a control. Every press counts, a
 *  double-click's second one too: nothing happens on a double-click, so
 *  there is nothing to tell apart. */
async function dragWindow(event: React.PointerEvent<HTMLDivElement>): Promise<void> {
  if (event.button !== 0 || !event.isPrimary) {
    return;
  }
  const control = event.target instanceof Element ? event.target.closest(CLICKABLE) : undefined;
  if (control && event.currentTarget.contains(control)) {
    return;
  }
  event.preventDefault();
  try {
    await getCurrentWindow().startDragging();
  } catch (error) {
    log.error("window drag", error);
  }
}

/** Open the settings window — as it was left, or on `tab`: the prompts tab
 *  is where the prompts, their folders and the rules are, and so the place
 *  that says which of them cannot do what it says. */
function openSettings(tab?: SettingsTab): void {
  void invoke("open_settings", { tab });
}

function hidePopup(): void {
  void (async () => {
    try {
      await getCurrentWindow().hide();
    } catch (error) {
      log.error("popup hide failed", error);
    }
  })();
}

// Hidden from the developer-mode JSON: the copy itself is on screen in the
// source view (opened, as the model reads it), and a formatted copy's markup
// runs to hundreds of KB.
const VISIBLE_ELSEWHERE = new Set(["text", "markup"]);

/** The quiet small-icon affordance (per-turn Copy/Retry, the composer's
 *  Stop): a size quieter than the text until the pointer or focus reaches it. */
const QUIET_ICON =
  "size-5 text-muted-foreground/70 transition-colors hover:text-foreground focus-visible:text-foreground";

/** Grow the composer textarea with its content (capped by its max-h class). */
function growComposer(element: HTMLTextAreaElement): void {
  element.style.height = "auto";
  element.style.height = `${element.scrollHeight}px`;
}

/** Follow what comes in, as far as the beginning of the last turn: its first
 *  lines are what is read first, and stay in view while the rest is written
 *  below them. A reader who has gone further down by themselves is followed to
 *  the bottom edge. The scroll is announced as our own: where the body was
 *  sent is left in `target`, for the scroll handler to recognize. */
function autoScroll(
  body: HTMLDivElement,
  thread: HTMLDivElement | undefined,
  target: { current: number | undefined },
): void {
  const bottom = body.scrollHeight - body.clientHeight;
  const turn = thread?.lastElementChild;
  const start = turn
    ? body.scrollTop + turn.getBoundingClientRect().top - body.getBoundingClientRect().top - 12
    : bottom;
  const to = body.scrollTop > start + 1 ? bottom : Math.min(bottom, start);
  // Only a real movement dispatches an event; recording a target without
  // one would mislabel the user's next scroll as ours.
  if (to - body.scrollTop >= 1) {
    target.current = to;
    body.scrollTop = to;
  }
}

/** Abort every in-flight run and forget them all. */
function abortRuns(runs: Map<string, AbortController>): void {
  for (const controller of runs.values()) {
    controller.abort();
  }
  runs.clear();
}

/** Fetch this month's estimate and hand it to `show` — or hand it nothing
 *  when the ledger cannot be read: a courtesy readout, not a feature gate,
 *  never surfaces an error. Fire-and-forget. */
function showMonthCost(show: (cost: number | undefined) => void): void {
  void (async () => {
    try {
      show(await monthCostUsd());
    } catch {
      show(undefined);
    }
  })();
}

/** List the prompts anew and hand them to `show`. A list that cannot be had
 *  is logged, and the one at hand stays. */
async function listPromptsInto(show: (prompts: PromptInfo[]) => void): Promise<void> {
  try {
    show(await listPrompts());
  } catch (error) {
    log.error("listing prompts failed", error);
  }
}

/** One turn of a thread. Its own component so the compiler's memoization
 *  works per turn: settled turns keep their rendered Markdown while the last
 *  one streams (inside a `.map`, the compiler cannot cache per item). */
function Turn({
  turn,
  writing,
  failed,
  setup,
  copyable,
  onRetry,
  source,
}: {
  turn: Exchange;
  /** Whether the model is still at this reply. */
  writing: boolean;
  failed: boolean;
  setup: boolean;
  /** Whether this reply is settled output worth a copy affordance. */
  copyable: boolean;
  /** Re-run this reply's request, rewinding the thread to this turn. */
  onRetry?: (() => void) | undefined;
  /** The copied content the reply is about — the capture's variables (see
   *  Markdown's isAllowedImage). */
  source: Record<string, string> | undefined;
}): React.JSX.Element {
  const t = useT();
  const [copied, setCopied] = useState(false);
  const copy = (): void => {
    void (async () => {
      try {
        await writeText(turn.text);
        setCopied(true);
        setTimeout(() => {
          setCopied(false);
        }, 1500);
      } catch (error) {
        log.error("clipboard write failed", error);
      }
    })();
  };
  return (
    <div className="flex flex-col gap-2">
      {turn.question === undefined ? undefined : (
        <p
          dir={directionOf(turn.question)}
          className="border-s-2 ps-2 text-xs wrap-break-word whitespace-pre-wrap text-muted-foreground"
        >
          {turn.question}
        </p>
      )}
      {turn.text &&
        (failed || setup ? (
          <p
            data-turn-status={failed ? "failed" : "setup"}
            className={cn(
              "text-sm wrap-break-word whitespace-pre-wrap",
              failed && "text-destructive",
              setup && "text-muted-foreground",
            )}
          >
            {turn.text}
          </p>
        ) : (
          <Markdown text={turn.text} source={source} writing={writing} />
        ))}
      {/* The reply's own prompt row, start-aligned — the convention every AI
          chat converged on. Always visible but a size quieter than the text;
          Retry rewinds the conversation to this reply and runs it again. */}
      {(copyable || onRetry !== undefined) && (
        <div className="flex items-center gap-1">
          {copyable && (
            <Button
              variant="ghost"
              size="icon-xs"
              onClick={copy}
              aria-label={copied ? t.popup.copied : t.popup.copy}
              title={t.popup.copy}
              className={QUIET_ICON}
            >
              {copied ? <Check /> : <Copy />}
            </Button>
          )}
          {onRetry !== undefined && (
            <Button
              variant="ghost"
              size="icon-xs"
              onClick={onRetry}
              aria-label={t.popup.retry}
              title={t.popup.retry}
              className={QUIET_ICON}
            >
              <RotateCcw />
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

/** The screenshot scenarios' fixture table, as a chunk of its own: a dynamic
 *  import, so it stays out of the production chunks — its one caller sits
 *  behind a build-time DEV check, and with that branch folded away this
 *  function (and the chunk) die. (Out of the component: the React Compiler
 *  cannot take an `import()` inside one.) */
async function screenshotFixtures(): Promise<typeof Scenarios> {
  return await import("@/lib/screenshot-scenarios.ts");
}

/** How a run of a prompt ended, before the popup has shown anything of it. */
type RunEnd =
  /** The capture carries images or files the user has not agreed to send. */
  | { kind: "unapproved" }
  /** The stream settled: finished, or stopped by the user with what had
   *  arrived by then. */
  | { kind: "settled"; outcome: StreamOutcome }
  /** Nothing to show but a sentence — and, when the config is what is wrong
   *  (`setup`), a way into the settings. */
  | { kind: "failed"; text: string; setup: boolean };

/** The sentence a failed run is told in, by what its error says. */
function failureText(t: Messages, reason: string): string {
  if (reason === TIMED_OUT) {
    return t.popup.timedOut;
  }
  if (reason === EMPTY_RESULT) {
    return t.popup.emptyResult;
  }
  if (reason === ATTACHMENT_TOO_LARGE) {
    return t.popup.attachmentTooLarge(MAX_ATTACHMENT_MB);
  }
  if (reason.startsWith(UNSUPPORTED_FILE_PREFIX)) {
    return t.popup.unsupportedFile(reason.slice(UNSUPPORTED_FILE_PREFIX.length));
  }
  if (reason.startsWith(FILE_UNREADABLE_PREFIX)) {
    return t.popup.fileUnreadable(reason.slice(FILE_UNREADABLE_PREFIX.length));
  }
  return t.popup.failed(reason);
}

/** Run a prompt on a capture — the cost cap, the attachments, the stream —
 *  and say how it ended. It touches nothing of the popup's: the caller shows
 *  the end, if the run is still its own by then. Never throws. (It is also
 *  kept out of the component for the React Compiler's sake, which cannot
 *  take a `try` block with conditions in it.) */
async function runPrompt(request: {
  payload: CapturePayload;
  /** The thread so far and the user turn extending it (see execute). */
  prior: Exchange[];
  question: string | undefined;
  locale: Locale;
  t: Messages;
  /** The monthly cap in USD; 0 for none. */
  costLimit: number;
  /** Whether sending images or files still needs the user's go-ahead —
   *  asked once the attachments are read, which is when it is known. */
  mustAsk: () => boolean;
  onChunk: (text: string) => void;
  signal: AbortSignal;
}): Promise<RunEnd> {
  const { payload, prior, question, locale, t, costLimit } = request;
  try {
    // The monthly cost cap: when this month's estimate has reached the
    // user's limit, refuse before anything is sent. Fail-open on purpose
    // — a cap that cannot be computed must not stop the user's work.
    if (costLimit > 0) {
      let spent: number | undefined;
      try {
        spent = await monthCostUsd();
      } catch {
        spent = undefined; // fail-open: an uncomputable cap must not stop work
      }
      if (spent !== undefined && spent >= costLimit) {
        const capped = t.popup.costLimitReached(formatUsd(locale, costLimit));
        return { kind: "failed", text: capped, setup: false };
      }
    }
    const attachments = await buildAttachments(payload.source);
    // Only binary attachments (image, PDF, audio) are the expensive path
    // worth a gate — text files ride like copied text and run right away.
    // Known only after reading the files, hence the gate sits here.
    const expensive = attachments?.some((file) => !file.media_type.startsWith("text/"));
    if (expensive && request.mustAsk()) {
      return { kind: "unapproved" };
    }
    const followUp = question === undefined ? undefined : { turns: prior, question };
    const outcome = await streamPrompt(
      // Expose the user's locale to prompt templates ({{ locale }}).
      {
        ...payload,
        vars: { ...payload.vars, locale },
        ...(attachments ? { attachments } : {}),
        ...(followUp ? { followUp } : {}),
      },
      request.onChunk,
      request.signal,
    );
    const text = await mendDiagrams(outcome.text);
    return { kind: "settled", outcome: { ...outcome, text } };
  } catch (error) {
    const reason = errorMessage(error);
    if (reason === NOT_CONFIGURED) {
      // No provider set up yet. The popup stays put and offers a way into
      // settings — auto-opening it would steal focus.
      return { kind: "failed", text: t.ai.notConfigured, setup: true };
    }
    if (reason === INVALID_CONFIG) {
      // The catalog file exists but fails the schema. Same treatment as
      // "not configured" — a human sentence plus a way into settings; the
      // zod detail is already in the log.
      log.error("prompt failed: invalid ai-sdk-catalog.json", error);
      return { kind: "failed", text: t.ai.invalidConfig, setup: true };
    }
    log.error("prompt failed", error);
    return { kind: "failed", text: failureText(t, reason), setup: false };
  }
}

/** The reuse gate's fingerprint of what a run would do. One definition site:
 *  the gate in run() compares exactly what execute() records. */
const definitionOf = (payload: CapturePayload): string =>
  `${payload.roles.join("\n")}\n${payload.instructions}\n${payload.prompt}`;

/** The usage trail: one line per invocation, uniform across fresh runs,
 *  retries, and kept results being shown — prose for the human reading the
 *  log (statistics live in their own store, not here). Ids and kinds only,
 *  never content. */
const logUsage = (promptId: string, kind: string): void => {
  log.info(`prompt run: ${promptId} (${kind})`);
};

export function Popup(): React.JSX.Element {
  const [payload, setPayload] = useState<CapturePayload | undefined>(undefined);
  // Every prompt's output for the current capture, keyed by prompt id —
  // running entries stream in place, finished ones stay until the next
  // capture. Prompts run in parallel: switching away never cancels a stream,
  // and switching back shows whatever it has produced so far.
  const [results, setResults] = useState<ReadonlyMap<string, Result>>(new Map());
  // The follow-up field's draft, reset when the view changes underneath it.
  const [followUpText, setFollowUpText] = useState("");
  // The composer element, so view changes can also collapse its grown height.
  const composerRef = useRef<HTMLTextAreaElement | null>(null);
  // The full-list prompt palette (the long tail beyond the quick slots).
  const [menuOpen, setMenuOpen] = useState(false);
  // Filter text inside the palette, for finding a prompt among many.
  const [menuFilter, setMenuFilter] = useState("");
  const [prompts, setPrompts] = useState<PromptInfo[]>([]);
  // The prompt ids bound to the number keys (settings), in slot order.
  const [quickIds] = useLiveValue<string[]>(getQuickPrompts, QUICK_PROMPTS_CHANGED, []);
  // The "Show template variables" toggle (stored as `devMode`).
  const [devMode] = useLiveValue(isDevMode, "dev-mode-changed", false);
  // Usage statistics (settings toggle, default on): append invocation events.
  const [statsEnabled] = useLiveValue(isStatsEnabled, "stats-enabled-changed", true);
  // The live month-cost readout (settings toggle, default off) and the
  // monthly cap — both estimates from the same local ledger.
  const [costShown] = useLiveValue(isPopupCostShown, "popup-cost-changed", false);
  const [costLimit] = useLiveValue<number>(getCostLimit, "cost-limit-changed", 0); // 0 = no cap
  // This month's estimate, fetched when the readout comes on and after every
  // recorded run — "live" at the moments the number can actually change.
  const [monthCost, setMonthCost] = useState<number | undefined>(undefined);
  // Ask before sending an image/files to the provider (settings toggle, or
  // this popup's own "don't ask again").
  const [confirmSend, setConfirmSend] = useLiveValue(
    isConfirmAttachments,
    "confirm-attachments-changed",
    true,
  );
  // Waiting for the user's go-ahead on the current capture's attachments.
  const [awaitingSend, setAwaitingSend] = useState(false);
  // The "don't ask again" checkbox inside the confirmation card.
  const [dontAsk, setDontAsk] = useState(false);
  const t = useT();
  const locale = useLocale();
  const promptLabel = usePromptLabel();
  const updateVersion = useUpdateVersion();

  // The in-flight run per prompt id (current capture only). A run's identity
  // is its controller: stale callbacks compare against this map before
  // touching state, so a Retry or a new capture cleanly orphans old streams.
  const runsRef = useRef(new Map<string, AbortController>());
  // Signature of the capture the runs and results belong to; a different
  // signature aborts everything and starts a clean slate.
  const captureSig = useRef<string | undefined>(undefined);
  // Signature of the capture whose attachments the user approved sending, so
  // Retry and prompt switches on the same content don't ask again.
  const approvedSig = useRef<string | undefined>(undefined);
  // The run the attachment gate interrupted, so approval resumes exactly it.
  const pendingSend = useRef<
    { payload: CapturePayload; prior: Exchange[]; question?: string | undefined } | undefined
  >(undefined);
  // What each kept result was produced WITH (roles + instructions + prompt at
  // run time): editing a prompt and re-copying the same test text must run
  // the new definition, not parrot the old result — that edit-and-retry loop
  // is exactly how prompts get written.
  const ranDefinition = useRef(new Map<string, string>());
  const bodyRef = useRef<HTMLDivElement>(null);
  // Whether the view follows the streaming output (autoScroll says how far): a
  // user scrolling up to read leaves it (auto-scroll stops), scrolling down to
  // the bottom edge re-engages it — the usual AI-chat pattern.
  const pinnedRef = useRef(true);
  // Where our own follow (autoScroll) last scrolled to. Its scroll
  // event dispatches asynchronously, and a burst of streamed content can
  // commit in between — the handler would then read the old scrollTop against
  // the grown scrollHeight, conclude "not at the bottom anymore", and unpin
  // by itself, killing the follow for the rest of the stream. So the handler
  // recognizes the follow's own event by its position (pinned by definition)
  // — and only by its position, so a user scroll coalesced into the same
  // event still reads as the user's and wins.
  const autoScrollTargetRef = useRef<number | undefined>(undefined);
  // The thread on screen, for autoScroll to find the beginning of its last turn.
  const threadRef = useRef<HTMLDivElement | undefined>(undefined);
  // The prompt whose reply on screen was seen coming in: what grows in that
  // reply is followed as well.
  const followedRef = useRef<string | undefined>(undefined);
  // The palette's filter field, focused when the palette opens.
  const filterRef = useRef<HTMLInputElement>(null);
  // The key (its `code`) that switched slots, until it is released: Custom
  // focuses the composer during that keydown, so the key's auto-repeats would
  // otherwise type into it — they are the same keystroke and are swallowed.
  const switchingKey = useRef<string | undefined>(undefined);

  // What the popup shows: the current prompt's entry (live or kept).
  const result = payload ? results.get(payload.prompt_id) : undefined;
  const running = result?.phase === "running";
  // Custom waiting for its instruction: no thread yet — the composer is the
  // whole interaction.
  const awaitingInstruction = payload?.prompt_id === CUSTOM_PROMPT_ID && result === undefined;

  const putResult = (promptId: string, entry: Result | undefined): void => {
    setResults((prev) => {
      const next = new Map(prev);
      if (entry) {
        next.set(promptId, entry);
      } else {
        next.delete(promptId);
      }
      return next;
    });
  };

  // The header's month estimate is live while its switch is on and there is
  // a ledger to read it from. Off, the header shows nothing, whatever was
  // fetched before: coming back on fetches afresh.
  const costReadout = costShown && statsEnabled;
  useEffect(() => {
    if (costReadout) {
      showMonthCost(setMonthCost);
    }
  }, [costReadout]);

  // The statistics append — a ledger of COMPLETED runs only: reuses, gates,
  // config errors, user stops, timeouts, and error responses all leave no
  // line. Fire-and-forget; a failed append is logged Rust-side and never
  // blocks anything.
  const recordUsage = (promptId: string, kind: string, outcome: StreamOutcome): void => {
    if (statsEnabled) {
      void invoke("record_usage", {
        prompt: promptId,
        kind,
        model: outcome.model,
        tokens: outcome.tokens,
      });
    }
  };

  // A different view (a new capture or a switched prompt) starts back at the
  // top with fresh content — follow its stream until the user says otherwise,
  // and drop any half-typed follow-up (and the height it grew) that belonged
  // to the previous view. Until it runs, it is no reply seen coming in: a
  // kept result that is shown again stays at its top.
  const startView = (): void => {
    pinnedRef.current = true;
    followedRef.current = undefined;
    setFollowUpText("");
    if (composerRef.current) {
      composerRef.current.style.height = "auto";
    }
  };

  const run = (next: CapturePayload, force = false): void => {
    const sig = sourceSignature(next.source);
    // A different capture orphans everything: streams are aborted, kept
    // results dropped. The same capture keeps both — prompts run in parallel
    // and every prompt's result stays valid for identical content.
    if (captureSig.current !== sig) {
      abortRuns(runsRef.current);
      captureSig.current = sig;
      ranDefinition.current.clear();
      pendingSend.current = undefined;
      setResults(new Map());
    }
    setPayload(next);
    // Whatever was waiting for a go-ahead, this is what is on screen now —
    // also when nothing runs for it: a card left up would keep the number
    // keys off.
    setAwaitingSend(false);

    if (!next.runnable) {
      return;
    }

    const promptId = next.prompt_id;
    // Custom runs nothing by itself: the view waits, composer focused, for the
    // user to type what they want — that first message is the run (see
    // submitFollowUp). A kept thread, whatever its outcome, just shows;
    // Retry is its explicit re-run.
    if (promptId === CUSTOM_PROMPT_ID) {
      // Already waiting when this capture arrived: nothing the focus effect
      // keys on changes, so the composer on screen takes the caret here.
      if (awaitingInstruction) {
        composerRef.current?.focus();
      }
      return;
    }
    // Same content, same prompt, same definition, and a finished result:
    // show it again instead of re-running — Esc-then-recopy means "let me see
    // that once more", not "spend tokens again". Retry stays the explicit
    // regenerate. Deliberately NOT reused: a failed FIRST run (a fresh C+C
    // retries it instead of parroting the error — but a thread whose only
    // blemish is its last follow-up IS kept: overwriting good turns over one
    // network blip would be data loss, and Retry re-asks that question),
    // runs of an edited prompt (the definition fingerprint differs), and
    // `files` captures (their signature is the paths, so the files' contents
    // may have changed), and a reply the user stopped (it is not the answer).
    const definition = definitionOf(next);
    const kept = results.get(promptId);
    if (
      !force &&
      kept?.phase === "done" &&
      // Worth showing again: a sound single result, or ANY thread longer
      // than one turn — whatever its last turn's fate (error or config
      // trouble), overwriting the good turns before it would be data loss.
      // Only a failed FIRST run re-runs (a fresh C+C means "retry it" there).
      (kept.turns.length > 1 || (kept.ok && !kept.setup && !kept.stopped)) &&
      next.kind !== "files" &&
      ranDefinition.current.get(promptId) === definition
    ) {
      logUsage(promptId, next.kind);
      return;
    }
    const existing = runsRef.current.get(promptId);
    if (existing && !force) {
      // Already streaming this prompt for this content — the view follows it.
      return;
    }
    existing?.abort();

    execute(next, []);
  };

  // The shared run body — a first run and a follow-up differ only in the
  // thread they extend (`prior`, empty at first) and the user turn extending
  // it (`question`, absent at first: the first turn's question is the
  // prompt's own prompt). One path for both means a follow-up is capped,
  // confirmed, logged, and recorded in the ledger exactly like a first run.
  const execute = (next: CapturePayload, prior: Exchange[], question?: string): void => {
    const sig = sourceSignature(next.source);
    // The precondition run() used to guarantee by construction: execute only
    // ever extends the CURRENT capture. A stale payload must not claim the
    // run slot — an unowned claim would never be released and would wedge
    // the prompt for the session.
    if (captureSig.current !== sig) {
      return;
    }
    const promptId = next.prompt_id;

    logUsage(promptId, next.kind);

    const controller = new AbortController();
    runsRef.current.set(promptId, controller);
    ranDefinition.current.set(promptId, definitionOf(next));
    // A callback owns its entry only while the capture is current AND its
    // controller is still the registered run — a Retry or a new capture takes
    // the slot over and orphans the old stream mid-flight.
    const owns = (): boolean =>
      captureSig.current === sig && runsRef.current.get(promptId) === controller;
    // The thread with the current turn's text-so-far as its last entry.
    const turnsWith = (text: string): Exchange[] => [...prior, { question, text }];
    // Nothing arrived: with no thread to return to (a first run, or Custom's
    // first message) back to the source-only view; a follow-up returns to
    // the thread it grew from.
    const revert = (): void => {
      putResult(
        promptId,
        prior.length === 0 ? undefined : { phase: "done", turns: prior, ok: true },
      );
    };
    putResult(promptId, { phase: "running", turns: turnsWith("") });
    // The reply so far, painted at most once per STREAM_PAINT_MS: chunks in
    // between only replace what the next paint will show. The settle below
    // writes the whole reply, so nothing is lost to the timer.
    let streamed = "";
    let paint: ReturnType<typeof setTimeout> | undefined;
    const paintSoon = (text: string): void => {
      streamed = text;
      if (paint !== undefined) {
        return;
      }
      paint = setTimeout(() => {
        paint = undefined;
        void (async () => {
          const shown = await withFence(streamed);
          if (owns()) {
            putResult(promptId, { phase: "running", turns: turnsWith(shown) });
          }
        })();
      }, STREAM_PAINT_MS);
    };

    void (async () => {
      const end = await runPrompt({
        payload: next,
        prior,
        question,
        locale,
        t,
        // The cap is an estimate from the usage ledger: no ledger, no cap.
        costLimit: statsEnabled ? costLimit : 0,
        mustAsk: () => confirmSend && approvedSig.current !== sig,
        onChunk: paintSoon,
        signal: controller.signal,
      });
      clearTimeout(paint);
      if (!owns()) {
        return;
      }
      runsRef.current.delete(promptId); // free the slot for a later re-run
      switch (end.kind) {
        case "unapproved": {
          // Suspend THIS run — approval must resume a follow-up or retry
          // as itself, not restart the capture from scratch via run().
          pendingSend.current = { payload: next, prior, question };
          revert();
          setDontAsk(false);
          setAwaitingSend(true);
          break;
        }
        case "failed": {
          putResult(promptId, {
            phase: "done",
            turns: turnsWith(end.text),
            ok: false,
            setup: end.setup,
          });
          break;
        }
        case "settled": {
          const { text } = end.outcome;
          const stopped = controller.signal.aborted;
          if (stopped && !text) {
            revert();
            // The stopped question returns to the composer (unless a new
            // draft is already there) — Stop must not cost the typed text.
            if (question !== undefined) {
              setFollowUpText((draft) => draft || question);
            }
          } else {
            putResult(promptId, { phase: "done", turns: turnsWith(text), ok: true, stopped });
          }
          // The ledger keeps completed runs only.
          if (!stopped) {
            recordUsage(promptId, next.kind, end.outcome);
            if (costReadout) {
              showMonthCost(setMonthCost); // the number just changed (fire-and-forget race is fine)
            }
          }
          break;
        }
        default: {
          end satisfies never;
        }
      }
    })();
  };

  // A folder that was slow to read has been read: the list at hand was
  // answered without it.
  useTauriEvent(PROMPTS_CHANGED, () => {
    void listPromptsInto(setPrompts);
  });

  // The capture stream. useTauriEvent always invokes the latest closure, so
  // `run` (which closes over `t` and `locale`) needs no ref mirroring here.
  useTauriEvent<CapturePayload>("capture", (raw) => {
    // Validate the Rust payload at the boundary; on version skew, warn
    // and render the raw data rather than dropping the capture.
    const checked = CapturePayloadSchema.safeParse(raw);
    if (!checked.success) {
      log.warn("capture payload has an unexpected shape; using it as-is", checked.error);
    }
    const incoming = checked.success ? checked.data : raw;
    // Files are known here by their paths only, and what is in them may have
    // changed since the last copy — so a copy of files always starts clean:
    // nothing kept for those paths is shown again, by any prompt, and sending
    // them is asked about again.
    if (incoming.kind === "files") {
      captureSig.current = undefined;
      approvedSig.current = undefined;
    }
    // run() drops kept results itself when the content actually changed; a
    // re-copy of identical content keeps every prompt's result valid.
    // Refresh the prompt list so edits on disk show up without the menu
    // ever being opened.
    void listPromptsInto(setPrompts);
    startView();
    run(incoming);
  });

  // Abort every in-flight run if the popup ever unmounts.
  useEffect(() => {
    const runs = runsRef.current; // the one map the popup ever holds
    return () => {
      abortRuns(runs);
    };
  }, []);

  // Warm the lazy LLM machinery off the first paint, so the first C+C never
  // pays the module load.
  useEffect(() => {
    warmUp();
  }, []);

  // Screenshot scenarios (dev-only, see src/lib/screenshot.ts): a settled
  // two-turn conversation, or Custom waiting for its instruction — injected
  // directly, no capture, no model call. Re-runs when the async locale load
  // lands, so the fixture speaks the page's language, not the boot default.
  useEffect(() => {
    // The literal DEV check (a build-time constant, unlike the function call
    // below) is what lets the bundler drop this whole branch — and with it
    // the dynamically imported fixture chunk — from production.
    if (!import.meta.env.DEV) {
      return;
    }
    const scenario = screenshotScenario();
    if (scenario !== POPUP_RESULT_SCENARIO && scenario !== POPUP_CUSTOM_SCENARIO) {
      return;
    }
    void (async () => {
      const { POPUP_RESULT_FIXTURES, POPUP_RESULT_SOURCE } = await screenshotFixtures();
      const fixture = POPUP_RESULT_FIXTURES[locale] ?? POPUP_RESULT_FIXTURES["en"];
      if (fixture === undefined) {
        return;
      }
      const custom = scenario === POPUP_CUSTOM_SCENARIO;
      const source = { kind: "text", text: POPUP_RESULT_SOURCE } as const;
      // Claim the capture like run() would, so the fixture's thread can be
      // continued (a typed follow-up, Custom's first message) in the harness.
      captureSig.current = sourceSignature(source);
      setPayload({
        kind: "text",
        source,
        prompt_id: custom ? CUSTOM_PROMPT_ID : "zencopy-summarize",
        label: custom ? "Custom" : "Summarize",
        roles: [],
        instructions: "",
        prompt: POPUP_RESULT_SOURCE,
        vars: {},
        runnable: true,
        problems: 0,
      });
      setResults(
        custom
          ? new Map()
          : new Map([
              [
                "zencopy-summarize",
                {
                  phase: "done",
                  ok: true,
                  turns: [
                    { text: fixture.answer },
                    { question: fixture.question, text: fixture.reply },
                  ],
                },
              ],
            ]),
      );
      // The quick-slot chips resolve against the prompt list, which normally
      // loads on capture — load it for the fixture too.
      await listPromptsInto(setPrompts);
    })();
  }, [locale]);

  // Track whether the user is at the bottom. A threshold absorbs sub-pixel
  // scroll positions and the last few pixels of a fling.
  useEffect(() => {
    const body = bodyRef.current;
    if (!body) {
      return;
    }
    const onScroll = (): void => {
      const target = autoScrollTargetRef.current;
      autoScrollTargetRef.current = undefined;
      // Our own follow, arriving where it was sent (within the sub-pixel
      // clamp residual): pinned by definition, whatever grew since.
      if (target !== undefined && Math.abs(body.scrollTop - target) < 2) {
        pinnedRef.current = true;
        return;
      }
      // A user scroll. Note the moving-target tradeoff: while a stream grows
      // fast, the bottom keeps fleeing, so scrolling back down may not
      // re-pin until the stream pauses or ends — known and accepted.
      pinnedRef.current = body.scrollTop + body.clientHeight >= body.scrollHeight - 40;
    };
    body.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      body.removeEventListener("scroll", onScroll);
    };
  }, []);

  // Follow the streaming output — unless the user scrolled up to read;
  // scrolling back to the bottom resumes following. The settle follows once
  // more, for the icons that appear under the finished answer. A finished
  // result that is switched to was not seen coming in, and stays at its top.
  useEffect(() => {
    const id = payload?.prompt_id;
    const followed =
      result?.phase === "running" || (result !== undefined && followedRef.current === id);
    followedRef.current = followed ? id : undefined;
    if (followed && pinnedRef.current && bodyRef.current) {
      autoScroll(bodyRef.current, threadRef.current, autoScrollTargetRef);
    }
  }, [payload?.prompt_id, result]);
  // A reply that was seen coming in is followed in what grows between two of
  // its paints as well, and after the last: a diagram is drawn a moment
  // later, and takes a moment more to its size.
  const followThread = (thread: HTMLDivElement): (() => void) => {
    threadRef.current = thread;
    const observer = new ResizeObserver(() => {
      if (followedRef.current !== undefined && pinnedRef.current && bodyRef.current) {
        autoScroll(bodyRef.current, threadRef.current, autoScrollTargetRef);
      }
    });
    observer.observe(thread);
    return () => {
      threadRef.current = undefined;
      observer.disconnect();
    };
  };

  // A palette that opens for typing should receive the caret immediately.
  useEffect(() => {
    if (menuOpen) {
      filterRef.current?.focus();
    }
  }, [menuOpen]);

  // Custom's composer takes the caret the moment it is the interaction: a C+C
  // routed to Custom (or a 5 pressed on a result) is typing-ready, no click.
  // (A capture that finds Custom already waiting is run()'s to hand over.)
  useEffect(() => {
    if (awaitingInstruction && !awaitingSend) {
      composerRef.current?.focus();
    }
  }, [awaitingInstruction, awaitingSend]);

  // Stop cancels only the prompt on screen; other prompts keep streaming.
  const stop = (): void => {
    if (payload) {
      runsRef.current.get(payload.prompt_id)?.abort();
    }
  };
  // Retry any turn: the conversation rewinds to that point and the turn's
  // request runs again (turn 0 has no question — its retry is a fresh first
  // run). Everything after the retried turn is deliberately discarded.
  const retryTurn = (index: number): void => {
    if (!payload) {
      return;
    }
    const kept = results.get(payload.prompt_id);
    if (kept?.phase !== "done") {
      return;
    }
    runsRef.current.get(payload.prompt_id)?.abort();
    execute(payload, kept.turns.slice(0, index), kept.turns[index]?.question);
  };

  // The quiet composer under a finished result: submit to continue the thread
  // — or, for Custom with no thread yet, to start it: the typed instruction is
  // Custom's first request, an execute() with nothing prior.
  const submitFollowUp = (element: HTMLTextAreaElement): void => {
    const question = followUpText.trim();
    if (!payload || !question) {
      return;
    }
    const kept = results.get(payload.prompt_id);
    if (!awaitingInstruction && kept?.phase !== "done") {
      return; // Enter while the reply still streams — the draft just stays
    }
    setFollowUpText("");
    // Inline, not growComposer: the element still holds the old text until
    // React commits, so measuring now would restore the old height.
    element.style.height = "auto";
    execute(payload, kept?.turns ?? [], question);
  };

  // The go-ahead on the confirmation card: remember it for this capture (so
  // Retry and prompt switches don't re-ask) and optionally stop asking at all.
  const approveSend = (): void => {
    if (!payload) {
      return;
    }
    approvedSig.current = sourceSignature(payload.source);
    if (dontAsk) {
      setConfirmSend(false);
      void setConfirmAttachments(false);
      void emit("confirm-attachments-changed", false); // live-update settings
    }
    setAwaitingSend(false);
    const pending = pendingSend.current;
    pendingSend.current = undefined;
    if (pending) {
      execute(pending.payload, pending.prior, pending.question);
    } else {
      run(payload);
    }
  };
  const dismiss = (): void => {
    // Not while the reply on screen still streams — Stop comes first, and the
    // close button says so by being disabled. A prompt streaming in the
    // background holds nothing up: hiding cancels no run, and its result is
    // there when the tray brings the popup back.
    if (running) {
      return;
    }
    hidePopup();
  };

  // The palette: the full prompt list, for the long tail beyond the quick
  // slots. It opens at once on the list at hand, and the list is asked for
  // anew on every open, so file edits show up a moment later.
  const toggleMenu = (): void => {
    if (menuOpen) {
      setMenuOpen(false);
      return;
    }
    setMenuFilter("");
    setMenuOpen(true);
    void listPromptsInto(setPrompts);
  };

  // What the palette's filter field asks for, as the list is searched.
  const needle = menuFilter.trim().toLowerCase();

  const switchPrompt = (prompt: PromptInfo): void => {
    setMenuOpen(false);
    if (!payload || prompt.id === payload.prompt_id) {
      return;
    }
    const next: CapturePayload = {
      ...payload,
      prompt_id: prompt.id,
      label: prompt.label,
      roles: prompt.roles,
      instructions: prompt.instructions,
      prompt: prompt.prompt,
      runnable: true,
      unresolved: undefined,
    };
    startView();
    // A prompt that already ran (or is still streaming) just becomes the
    // view: the derived result shows its kept text or its live stream — no
    // cancellation, no silent re-execution; Retry is the explicit re-run.
    if (results.has(prompt.id)) {
      logUsage(prompt.id, next.kind);
      setPayload(next);
      return;
    }
    run(next);
  };

  // Number keys 1–N: switch to the quick slot's prompt (abort + re-run, via
  // switchPrompt). A number binds to a slot, not to the nth visible chip, so a
  // missing/absent prompt just makes its number a no-op — positions stay put.
  const switchToSlot = (num: number): void => {
    if (!payload || awaitingSend) {
      return;
    }
    const id = quickIds[num - 1];
    if (id === undefined || id === "" || id === payload.prompt_id) {
      return;
    }
    const prompt = prompts.find((entry) => entry.id === id);
    if (prompt) {
      switchPrompt(prompt);
    }
  };

  // Effect Events, so the once-registered handlers below always see the
  // latest state (payload, prompts, menuOpen change constantly) without
  // re-subscribing.
  const onKeyDown = useEffectEvent((event: KeyboardEvent): void => {
    // Keys that belong to an IME composition (the Esc cancelling a
    // conversion, digits picking a candidate) are the IME's, not ours.
    if (isImeKey(event)) {
      return;
    }
    // Whatever is modal (ui/modal.tsx) has the keys to itself.
    if (document.querySelector("dialog:modal")) {
      return;
    }
    if (event.repeat && event.code === switchingKey.current) {
      event.preventDefault();
      return;
    }
    const target = event.target as HTMLElement | null;
    const inTextField = target?.tagName === "INPUT" || target?.tagName === "TEXTAREA";
    if (event.key === "Escape") {
      if (menuOpen) {
        setMenuOpen(false);
        return;
      }
      // Esc inside a text field (the follow-up input) steps out of the field
      // first; only a second Esc closes the popup — a half-typed question
      // must never cost the whole window.
      if (inTextField) {
        target?.blur();
        return;
      }
      dismiss();
      return;
    }
    // A bare digit switches quick slots — but not while the palette is open
    // (its filter field owns typing) or when a text field has focus.
    if (menuOpen || event.metaKey || event.ctrlKey || event.altKey || inTextField) {
      return;
    }
    // The digit typed — or, where the layout's digit row types something
    // else (Persian and Arabic digits, Thai letters, AZERTY's punctuation),
    // the digit printed on the key. The numpad is left to `key`: with NumLock
    // off its keys are arrows.
    const slot = /^[1-9]$/u.test(event.key) ? event.key : /^Digit([1-9])$/u.exec(event.code)?.[1];
    if (slot !== undefined) {
      // Consumed here, or the digit's default action lands in the composer
      // Custom focuses during this very keydown (React flushes the effect
      // before the browser inserts the character); see switchingKey for the
      // key's repeats.
      event.preventDefault();
      switchingKey.current = event.code;
      switchToSlot(Number(slot));
    }
  });
  // Dismiss on Escape only. Losing focus is deliberately NOT a dismissal: the
  // popup is a picture-in-picture panel whose content cost tokens and seconds
  // to produce, so a stray click elsewhere must never destroy it — Esc (while
  // focused) and the close button are the only ways out. While the prompt
  // menu is open, Escape closes the menu first.
  useEffect(() => {
    // The switching digit's release (a ref write only, so no Effect Event).
    const onKeyUp = (event: KeyboardEvent): void => {
      if (event.code === switchingKey.current) {
        switchingKey.current = undefined;
      }
    };
    globalThis.addEventListener("keydown", onKeyDown);
    globalThis.addEventListener("keyup", onKeyUp);
    return () => {
      globalThis.removeEventListener("keydown", onKeyDown);
      globalThis.removeEventListener("keyup", onKeyUp);
    };
  }, []);

  const done = result?.phase === "done";
  const setup = result?.phase === "done" && result.setup === true;
  const failed = result?.phase === "done" && !result.ok && !result.setup;
  const stopped = result?.phase === "done" && result.stopped === true;
  // What the composer asks for: Custom's opening request, else a follow-up.
  const composerLabel = awaitingInstruction ? t.popup.custom : t.popup.followUp;

  // Whether something in the settings cannot do what it says, as of this
  // capture (Rust counted while it looked at the folders for it).
  const troubled = payload !== undefined && payload.problems > 0;
  // The quick slots, resolved: each number's prompt, or undefined when its id
  // names a deleted prompt. Positions are preserved (the number IS the slot),
  // so a gone prompt leaves a gap rather than shifting the rest.
  const quickSlots = quickIds.map((id) => prompts.find((entry) => entry.id === id));
  // The run, as one word: what the headline's status glyph shows, and what
  // the screenshot harness's drivers read off the DOM (`data-run-state`)
  // rather than guessing from glyphs. The attachment gate holding the turn
  // (confirm — the card IS the state, so no glyph, not even the pen), Custom
  // waiting for your words (compose — the pen, the state twin of the trait
  // on its chip, see slotGlyph), running, stopped (a reply cut short: the
  // Stop square it was cut with, never the check of a finished one), done,
  // setup (nothing configured, or a config the app cannot read), failed,
  // else idle.
  const runState = (():
    | "confirm"
    | "compose"
    | "running"
    | "stopped"
    | "done"
    | "setup"
    | "failed"
    | "idle" => {
    if (awaitingSend) {
      return "confirm";
    }
    if (awaitingInstruction) {
      return "compose";
    }
    if (running) {
      return "running";
    }
    if (stopped) {
      return "stopped";
    }
    if (done && result.ok) {
      return "done";
    }
    if (setup) {
      return "setup";
    }
    if (failed) {
      return "failed";
    }
    return "idle";
  })();
  const statusIcon = {
    confirm: undefined,
    compose: <PenLine className="size-4 shrink-0" />,
    running: <LoaderCircle className="size-4 shrink-0 animate-spin" />,
    stopped: <Square className="size-4 shrink-0" />,
    done: <Check className="size-4 shrink-0" />,
    setup: <Settings className="size-4 shrink-0" />,
    failed: <TriangleAlert className="size-4 shrink-0" />,
    idle: undefined,
  }[runState];

  // A chip's trailing slot, one glyph at most: a background prompt still
  // streaming announces itself (so "switch away and come back later" is a
  // visible affordance); otherwise Custom carries its pen — the one chip that
  // asks YOU to write, marked as a trait, the way the same pen marks the
  // state in the headline. Both glyphs share the slot, so swapping never
  // moves the row.
  const slotGlyph = (prompt: PromptInfo): React.JSX.Element | undefined => {
    if (results.get(prompt.id)?.phase === "running") {
      return <LoaderCircle className="size-3 shrink-0 animate-spin" />;
    }
    if (prompt.id === CUSTOM_PROMPT_ID) {
      return <PenLine className="size-3 shrink-0" />;
    }
    return undefined;
  };

  // The prompt block: a prominent headline (the single source of truth for
  // "what is running") over a row of numbered quick slots. The current prompt
  // is the headline; the slots are the one-key switch. When the running prompt
  // is not among the slots, none is highlighted — the layout never shifts.
  const promptRow = payload ? (
    <div className="flex flex-col gap-2">
      {/* Headline: status glyph + the prompt label as the visual anchor. The
          label carries the "-ing" via the spinner + ellipsis, so no per-prompt
          verb form is needed (works for custom labels too). */}
      <div
        data-run-state={runState}
        className={cn(
          "flex items-center gap-2 text-sm font-semibold",
          failed ? "text-destructive" : "text-foreground",
        )}
      >
        {statusIcon}
        <span className="min-w-0 truncate">
          {promptLabel(payload.prompt_id, payload.label) || t.popup.choosePrompt}
          {running ? "…" : ""}
        </span>
      </div>

      {/* Quick slots: numbered chips (Summarize on 1). The active one is
          highlighted; a run outside the slots leaves none highlighted. A
          trailing button opens the full palette for custom prompts. One line
          always: the home width fits the longest built-in labels plus Custom's
          pen (windows.rs); a window dragged narrower shrinks the chips into
          their ellipses instead of wrapping. */}
      <div className="flex items-center gap-1">
        {quickSlots.map((prompt, index) => {
          if (!prompt) {
            return undefined;
          }
          const active = prompt.id === payload.prompt_id;
          // Custom looks like the blank it stands for: a dashed box where the
          // canned prompts are bare text, set a step apart. The dashes are the
          // trait and stay in every state; colour and fill remain the state,
          // shared with every chip, so a chosen Summarize (solid, filled) and
          // a resting Custom (dashed, faint) never read alike. Intrinsic to
          // the chip, so it survives any slot order.
          const custom = prompt.id === CUSTOM_PROMPT_ID;
          return (
            <button
              key={prompt.id}
              type="button"
              onClick={() => {
                switchPrompt(prompt);
              }}
              className={cn(
                "flex min-w-0 items-center gap-1 rounded-md border px-1.5 py-0.5 text-xs transition-colors",
                custom && "ms-1 border-dashed first:ms-0",
                active
                  ? "border-foreground/30 bg-accent text-foreground"
                  : "text-muted-foreground hover:bg-accent hover:text-foreground",
                !active && (custom ? "border-border" : "border-transparent"),
              )}
              title={custom ? t.popup.custom : undefined}
            >
              <kbd className="shrink-0 rounded bg-muted px-1 font-mono text-[10px] text-muted-foreground/80">
                {index + 1}
              </kbd>
              <span className="max-w-32 truncate">{promptLabel(prompt.id, prompt.label)}</span>
              {slotGlyph(prompt)}
            </button>
          );
        })}
        {/* The full-list palette only earns its place when some prompt is
            not reachable from the slot row — a custom prompt, or a built-in
            pushed out by one. Judged by coverage, not by count or origin, so
            it also survives built-ins coming and going. */}
        {prompts.some((prompt) => !quickIds.includes(prompt.id)) ? (
          <button
            type="button"
            onClick={toggleMenu}
            aria-haspopup="menu"
            aria-expanded={menuOpen}
            aria-label={t.popup.switchPrompt}
            title={t.popup.switchPrompt}
            className="flex shrink-0 items-center gap-1 rounded-md border border-transparent px-1.5 py-0.5 text-xs text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
          >
            <LayoutGrid className="size-3.5" />
          </button>
        ) : undefined}
      </div>

      {menuOpen ? (
        <>
          {/* Mouse-only backdrop; keyboard users close the palette with Escape. */}
          <div
            aria-hidden="true"
            className="fixed inset-0 z-10 bg-background/50"
            onClick={() => {
              setMenuOpen(false);
            }}
          />
          {/* Centered overlay with a filter field — the long-tail palette. */}
          <div
            role="menu"
            className="fixed inset-x-0 inset-bs-1/2 z-20 mx-auto flex w-64 max-w-[calc(100vw-2rem)] -translate-y-1/2 flex-col rounded-xl border bg-popover p-1 shadow-xl"
          >
            <input
              ref={filterRef}
              value={menuFilter}
              placeholder={t.popup.choosePrompt}
              onChange={(event) => {
                setMenuFilter(event.target.value);
              }}
              className="mbe-1 rounded-md border bg-background px-2 py-1.5 text-xs outline-none focus-visible:border-ring"
            />
            <div className="max-h-[45svh] overflow-auto">
              {prompts
                // Found by its name, or by the folder it comes from.
                .filter((prompt) =>
                  `${promptLabel(prompt.id, prompt.label)}\n${prompt.folder ?? ""}`
                    .toLowerCase()
                    .includes(needle),
                )
                .map((prompt) => (
                  <button
                    key={prompt.id}
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      switchPrompt(prompt);
                    }}
                    className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-start text-xs hover:bg-accent"
                  >
                    <Check
                      className={cn(
                        "size-3 shrink-0",
                        prompt.id === payload.prompt_id ? "opacity-100" : "opacity-0",
                      )}
                    />
                    <span className="truncate">{promptLabel(prompt.id, prompt.label)}</span>
                    {/* Whose it is, for a prompt of a folder that goes by a
                        name: two folders may each hold a "Summary". */}
                    {prompt.folder === null ? undefined : (
                      <span className="ms-auto max-w-[45%] shrink-0 truncate text-muted-foreground">
                        {prompt.folder}
                      </span>
                    )}
                    {prompt.id === CUSTOM_PROMPT_ID ? (
                      <PenLine className="ms-auto size-3 shrink-0 opacity-70" />
                    ) : undefined}
                  </button>
                ))}
            </div>
          </div>
        </>
      ) : undefined}
    </div>
  ) : undefined;

  // Template variables: exactly what the Liquid templates receive — locale
  // included (it is injected at run time), text/markup omitted: the copy is on
  // screen in the source view above. A collapsed one-line summary, so it
  // is discoverable without scrolling and never dominates the popup.
  const devVarsView =
    devMode && payload ? (
      <details className="rounded-lg bg-muted/40 px-2.5 py-1.5">
        <summary className="cursor-pointer font-mono text-[10px] text-muted-foreground select-none">
          {t.popup.devVars}
        </summary>
        <pre className="mbs-1.5 max-h-40 overflow-auto font-mono text-[10px] leading-relaxed whitespace-pre-wrap text-muted-foreground">
          {JSON.stringify(
            Object.fromEntries([
              ...Object.entries(payload.vars).filter(([key]) => !VISIBLE_ELSEWHERE.has(key)),
              ["locale", locale],
            ]),
            undefined,
            2,
          )}
        </pre>
      </details>
    ) : undefined;

  // Body reads top-to-bottom as a pipeline: copied content → operation → result.
  let body: React.JSX.Element;
  if (!payload) {
    body = (
      <div className="flex flex-1 flex-col items-center justify-center gap-3 py-6 text-center">
        <div className="flex items-center gap-1.5 text-muted-foreground">
          <Kbd>{TRIGGER_MODIFIER}</Kbd>
          <span className="text-xs">+</span>
          <Kbd>C</Kbd>
          <span className="text-xs">+</span>
          <Kbd>C</Kbd>
        </div>
        <p className="text-xs text-muted-foreground">{t.popup.placeholder}</p>
      </div>
    );
  } else if (payload.runnable) {
    // Errors and setup guidance are our own i18n sentences — plain text,
    // styled as status. Only model output gets the Markdown treatment.
    let resultView: React.JSX.Element | undefined;
    if (result && result.turns.some((turn) => turn.text || turn.question)) {
      // The thread reads as one growing document: each follow-up question is
      // a quiet quoted line, each reply flows below it. Only the LAST turn
      // can be an error or setup sentence — earlier turns are settled output.
      resultView = (
        <div ref={followThread} className="flex flex-col gap-3">
          {result.turns.map((turn, index) => {
            const lastTurn = index === result.turns.length - 1;
            return (
              <Turn
                // Turns only grow or truncate from the end, so an index is a
                // stable identity for every turn that survives.
                // oxlint-disable-next-line react/no-array-index-key
                key={index}
                turn={turn}
                writing={lastTurn && running}
                failed={lastTurn && failed}
                setup={lastTurn && setup}
                copyable={(!lastTurn || (done && !failed && !setup)) && turn.text !== ""}
                onRetry={
                  done
                    ? () => {
                        retryTurn(index);
                      }
                    : undefined
                }
                // The copied content as the model was given it: the only
                // remote images a reply may load are ones whose address
                // stands in it (see Markdown's isAllowedImage).
                source={payload?.vars}
              />
            );
          })}
        </div>
      );
    }
    // The attachment go-ahead: what will be sent is already on screen (the
    // source view above); this card only asks whether to send it.
    const confirmCard = (
      <div className="flex flex-col gap-2.5 rounded-lg bg-muted/40 px-3 py-2.5">
        <p className="text-sm">{t.popup.confirmSend}</p>
        <label className="flex cursor-pointer items-center gap-1.5 text-xs text-muted-foreground select-none">
          <input
            type="checkbox"
            checked={dontAsk}
            onChange={(event) => {
              setDontAsk(event.target.checked);
            }}
            className="accent-foreground"
          />
          {t.popup.dontAskAgain}
        </label>
        <Button size="sm" className="self-start" onClick={approveSend}>
          {t.popup.send}
        </Button>
      </div>
    );
    body = (
      <>
        <SourceView source={payload.source} text={payload.vars["text"]} />
        {devVarsView}
        {promptRow}
        {awaitingSend ? confirmCard : resultView}
        {setup ? (
          <Button
            variant="outline"
            size="sm"
            className="self-start"
            onClick={() => {
              openSettings();
            }}
          >
            <Settings className="size-3.5" />
            {t.popup.openSettings}
          </Button>
        ) : undefined}
      </>
    );
  } else {
    body = (
      <>
        <SourceView source={payload.source} text={payload.vars["text"]} />
        {devVarsView}
        {promptRow}
        <div className="flex flex-col gap-2">
          <p className="text-xs text-muted-foreground">
            {payload.unresolved === undefined
              ? t.popup.noPrompt
              : { missing: t.popup.promptMissing, unread: t.popup.rulesUnread }[payload.unresolved]}
          </p>
          {/* Nothing set to run is a thing to read about. What kept a
              capture from its prompt is in the settings, which say where: a
              prompt that is not there is a setting to mend, and a folder
              that has not been read says so on its row. */}
          {payload.unresolved === undefined ? (
            <Button
              variant="outline"
              size="sm"
              className="self-start"
              onClick={() => {
                openSite(locale, "configuration/#rulesjson");
              }}
            >
              {t.popup.rulesDocs}
              <ExternalLink className="size-3" />
            </Button>
          ) : (
            <Button
              variant="outline"
              size="sm"
              className="self-start"
              onClick={() => {
                openSettings("prompts");
              }}
            >
              <Settings className="size-3.5" />
              {t.popup.openSettings}
            </Button>
          )}
        </div>
      </>
    );
  }

  // The card always fills the window — a stable frame whose content scrolls,
  // never a shape that grows under the reader. Two looks, one stateless rule
  // (the `compact` breakpoint in index.css): at the home size it floats with
  // a breathing margin — the padding Rust counts on when it places the
  // window flush against the work area — and dragged bigger it snaps
  // edge-to-edge, a window instead of a sticker.
  return (
    // Out of sight behind a diagram that has the whole screen (diagram.tsx) —
    // all at once, by its opacity: `invisible` reaches each button for itself,
    // and their transitions would keep them on screen a moment longer.
    <div className="flex h-svh has-data-full-screen:opacity-0 max-compact:p-2">
      <ResizeHandles />
      <div className="flex size-full flex-col overflow-hidden rounded-xl border bg-popover text-popover-foreground shadow-xl">
        {/* The header doubles as the drag handle (PiP-style): a press
            anywhere on the bar starts the OS's own move of the window, while
            buttons keep being buttons. Not Tauri's data-tauri-drag-region:
            its script maximizes the window on a double-click, and this
            panel has to be maximizable — Windows snaps a dragged window to a
            screen edge only if it has a maximize box — without ever
            maximizing by accident. */}
        <div
          className="flex cursor-default items-center gap-2 border-be px-3 py-2 select-none"
          onPointerDown={(event) => {
            void dragWindow(event);
          }}
        >
          <ZenCopyMark className="size-4" />
          <span className="text-xs font-medium">ZenCopy</span>
          {costReadout && monthCost !== undefined ? (
            <span
              className="ms-2 text-[10px] text-muted-foreground tabular-nums"
              title={t.popup.monthCost}
            >
              {formatUsd(locale, monthCost)}
            </span>
          ) : undefined}
          <div className="ms-auto flex items-center gap-0.5 text-muted-foreground">
            {/* Marked while something in the settings cannot do what it
                says — a rule, a kind of copy or a quick slot whose prompt is
                not there, a folder that does not read — and then it opens
                the tab that says what. */}
            <Button
              variant="ghost"
              size="icon-xs"
              className="relative"
              onClick={() => {
                openSettings(troubled ? "prompts" : undefined);
              }}
              aria-label={troubled ? t.popup.problems : t.popup.openSettings}
              title={troubled ? t.popup.problems : undefined}
            >
              <Settings className="size-3.5" />
              {troubled ? (
                <span className="absolute inset-e-0.5 inset-bs-0.5 size-1.5 rounded-full bg-warning" />
              ) : undefined}
            </Button>
            <Button
              variant="ghost"
              size="icon-xs"
              onClick={dismiss}
              disabled={running}
              aria-label={t.popup.close}
            >
              <X className="size-3.5" />
            </Button>
          </div>
        </div>

        {/* Its scroll is moved by autoScroll alone: where the webview keeps
            the text in view in its place by itself (Chromium's does), the
            diagram that is drawn above it is pushed out of sight. */}
        <div
          ref={bodyRef}
          className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto p-3 [overflow-anchor:none]"
        >
          {body}
        </div>

        {/* The composer is fixed chrome, outside the scroll: the interaction
            point for "now" never moves. While a reply streams, its trailing
            corner holds Stop — the same spot ChatGPT taught the world. */}
        {payload?.runnable &&
          !awaitingSend &&
          (awaitingInstruction || running || (done && !failed && !setup)) && (
            <div className="relative border-bs px-3 py-2">
              <textarea
                ref={composerRef}
                rows={1}
                dir={directionOf(followUpText)}
                value={followUpText}
                onChange={(event) => {
                  setFollowUpText(event.target.value);
                  growComposer(event.target);
                }}
                onKeyDown={(event) => {
                  if (event.key !== "Enter") {
                    return;
                  }
                  // The Enter that commits an IME conversion must never send.
                  if (isImeKey(event.nativeEvent)) {
                    return;
                  }
                  if (event.shiftKey) {
                    return; // Shift+Enter = newline, the chat convention
                  }
                  event.preventDefault();
                  submitFollowUp(event.currentTarget);
                }}
                placeholder={composerLabel}
                aria-label={composerLabel}
                className={cn(
                  FIELD,
                  "max-h-32 resize-none overflow-y-auto placeholder:text-muted-foreground/60",
                  running && "pe-9",
                )}
              />
              {running && (
                <Button
                  variant="ghost"
                  size="icon-xs"
                  onClick={stop}
                  aria-label={t.popup.stop}
                  title={t.popup.stop}
                  className={cn(QUIET_ICON, "absolute inset-e-5 inset-bs-1/2 -translate-y-1/2")}
                >
                  <Square />
                </Button>
              )}
            </div>
          )}

        {updateVersion && (
          // Whisper-level, by design: rendered below everything, never louder
          // over time, gone the moment the update is installed. Clicking opens
          // About — the one place where updating actually happens — instead of
          // restarting mid-task under the user's result.
          <button
            type="button"
            onClick={() => {
              void invoke("open_about");
            }}
            className="cursor-pointer border-bs px-3 py-1.5 text-start text-[10px] text-muted-foreground/80 transition-colors hover:text-foreground"
          >
            {t.popup.updateHint(updateVersion)}
          </button>
        )}
      </div>
    </div>
  );
}
