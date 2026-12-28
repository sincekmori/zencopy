import { generateText, type LanguageModel, type ModelMessage, streamText } from "ai";
import { type Catalog, type Config, createCatalog, type ModelCost } from "ai-sdk-catalog";
import { readSnapshot } from "ai-sdk-catalog-settings";
import { Liquid } from "liquidjs";
import { CATALOG_APP, catalogHost } from "@/lib/catalog-host.ts";
import { languageOf } from "@/lib/language-of.ts";
import { listPrompts } from "@/lib/prompts.ts";
import { getUserContext } from "@/lib/settings.ts";
// Meta-prompt for the prompts form: turns a rough "what I want" into a proper
// prompt instruction, written by the user's own configured model. A real .md
// file (like the pre-installed prompts) so the formatter keeps it honest.
import DRAFT_TEMPLATE from "@/lib/draft-instruction.md?raw";
// The heavy half of @/lib/llm (see the facade there for why it is split);
// the error sentinels and the PromptInput shape live on the facade.
import {
  type PromptInput,
  DEFAULT_ROLE,
  EMPTY_RESULT,
  INVALID_CONFIG,
  NOT_CONFIGURED,
  TIMED_OUT,
  type StreamOutcome,
  type TokenUsage,
} from "@/lib/llm.ts";
import { createLogger } from "@/lib/log.ts";
// The system-prompt assembly and the <result> streaming protocol (pure, no
// Tauri imports — see protocol.ts for the section layout and its rationale).
import {
  composeInstructions,
  composeUserText,
  extractResult,
  stripResultTags,
  wrapResult,
} from "@/lib/protocol.ts";

const log = createLogger("llm");

/** How long the stream may stay silent (before the first token, or between
 *  tokens) before the run fails with TIMED_OUT. Generous on purpose: a local
 *  model can spend a long time cold-loading and a reasoning model can think in
 *  silence before its first visible token. The ceiling only exists so a wedged
 *  connection can never spin the popup forever. */
const INACTIVITY_TIMEOUT_MS = 90_000;

/** What a run on a config that does not serve it ends with. What is wrong
 *  goes to the log only: the user always sees an i18n sentence, never the raw
 *  issues. */
function invalidConfig(problem: string): Error {
  const detail = new Error(problem);
  log.error("ai-sdk-catalog.json failed validation", detail);
  return new Error(INVALID_CONFIG, { cause: detail });
}

/** What serves a run: the role it runs as, the address that role resolves
 *  to, and the model itself. */
interface Served {
  role: string;
  key: string;
  model: LanguageModel;
}

/** What serves a run with these roles, by what ai-sdk-catalog.json says right
 *  now and the keys it names. Both are read on every call (two small IPC
 *  round trips: the file, and the keys from the keychain) and checked by the
 *  settings library, the way its screen checks them — so "valid in the
 *  settings" and "valid at run time" are one judgement, and an edit takes
 *  effect on the next run whoever made it: the settings window, a text
 *  editor, a sync tool. Nothing is kept: Retry reads everything again.
 *
 *  The run uses the first of its roles the config maps. Which roles a prompt
 *  runs with, and in what order, is Rust's to say (`Prompt::roles` in
 *  src-tauri/src/prompts.rs: a pre-installed prompt offers the one its id
 *  names and then `default`, a user's prompt names exactly one), so nothing
 *  here tells one prompt from another. Beyond the default role the names are
 *  the user's own vocabulary, looked up among the config's own keys: what
 *  every object inherits (`constructor`) is no role.
 *
 *  Whether the settings are finished is asked of that role and of no other:
 *  a run on a role whose provider has its key is not held up by a default
 *  role that lacks one, and a role whose key is not there ends as
 *  NOT_CONFIGURED, like the default role's. */
async function serve(roles: readonly string[]): Promise<Served> {
  const snapshot = await readSnapshot(CATALOG_APP);
  if (snapshot.problem !== undefined) {
    throw invalidConfig(snapshot.problem);
  }
  const { catalog } = snapshot;
  const mapped = new Set(catalog?.roles());
  const role = roles.find((name) => mapped.has(name));
  if (catalog === undefined || role === undefined) {
    // None of the run's roles is mapped. While the settings are not finished
    // (no provider, no model for the default role), that is what there is to
    // say, and the settings screen asks for what is missing. In finished
    // settings it is a config problem and deserves the config-problem
    // message, not a raw throw from deep inside the model lookup.
    if (!snapshot.ready) {
      throw new Error(NOT_CONFIGURED);
    }
    const names = roles.map((name) => `"${name}"`).join(", ");
    throw invalidConfig(`the config's roles map none of ${names}`);
  }
  // Asked for by its role, so that the settings a role may carry in the
  // config (`{ "model": …, "settings": … }`) apply to the run. The catalog
  // refuses a model whose key is not there, which is how the settings screen
  // tells a role that is ready from one that is not.
  let model: LanguageModel;
  try {
    model = catalog.languageModel(role);
  } catch (error) {
    log.warn(`the model of the role "${role}" cannot be called yet`, error);
    throw new Error(NOT_CONFIGURED, { cause: error });
  }
  return { role, key: catalog.describe(role).key, model };
}

/**
 * Price sheets for the models named, keyed by the same "provider:model"
 * address the usage ledger records, with the prices renamed into the ledger's
 * own snake_case buckets — so a run's cost is the dot product of an event's
 * `tokens` with this map's entry, no further translation anywhere. A model is
 * priced by the config's own `cost` for it, else by the price table that
 * comes with ai-sdk-catalog for its provider's vendor; models neither prices
 * (local endpoints, a provider the config no longer has) are simply absent.
 * An unreadable config yields an empty map, never an error — the cost viewer
 * degrades to "unknown" instead of failing.
 *
 * A price needs no key and no vendor's SDK: the config alone says which
 * vendor's model an address is. So the keychain is left alone here — this
 * runs around every prompt run.
 */
export async function modelCosts(models: readonly string[]): Promise<Record<string, TokenUsage>> {
  let described: Catalog;
  try {
    const { text } = await catalogHost.load();
    described = createCatalog(JSON.parse(text) as Config, { vendors: {} });
  } catch {
    return {};
  }
  const prices: Record<string, TokenUsage> = {};
  for (const model of new Set(models)) {
    let cost: ModelCost | undefined;
    try {
      ({ cost } = described.describe(model));
    } catch {
      cost = undefined; // a provider the config no longer has
    }
    if (cost) {
      const price: TokenUsage = {};
      if (cost.input !== undefined) {
        price.input = cost.input;
      }
      if (cost.output !== undefined) {
        price.output = cost.output;
      }
      if (cost.cacheRead !== undefined) {
        price.cache_read = cost.cacheRead;
      }
      if (cost.cacheWrite !== undefined) {
        price.cache_write = cost.cacheWrite;
      }
      prices[model] = price;
    }
  }
  return prices;
}

/** How long drafting an instruction may take overall. Shorter than the
 *  prompt watchdog — it is an interactive step of a form. */
const DRAFT_TIMEOUT_MS = 30_000;

// The meta-prompt is itself a Liquid template (the examples section), but its
// *content* documents the `{{ … }}` variables literally — so this instance
// uses square-bracket delimiters (`[% %]` tags, `[[ ]]` output) and leaves
// `{{ }}` untouched. Bracket pairs chosen to share no prefix with each other.
const metaLiquid = new Liquid({
  tagDelimiterLeft: "[%",
  tagDelimiterRight: "%]",
  outputDelimiterLeft: "[[",
  outputDelimiterRight: "]]",
});

/** The pre-installed prompts, as few-shot examples for drafting — the house
 *  style, straight from the running app (single source; no build-time copy).
 *  Drafting still works if the list can't be read; the examples just help. */
async function builtinExamples(): Promise<{ label: string; instructions: string }[]> {
  try {
    const prompts = await listPrompts();
    return prompts.filter((prompt) => prompt.dir === null);
  } catch (error) {
    log.warn("reading built-in prompts for draft examples failed", error);
    return [];
  }
}

/**
 * Draft a prompt instruction from the user's rough description, using the
 * default role. Same failure modes as a prompt run (NOT_CONFIGURED,
 * INVALID_CONFIG, EMPTY_RESULT); bounded, as a step of a form is.
 */
export async function draftInstruction(description: string): Promise<string> {
  const [{ model }, builtins] = await Promise.all([serve([DEFAULT_ROLE]), builtinExamples()]);
  const instructions = await metaLiquid.parseAndRender(DRAFT_TEMPLATE, { builtins });
  // No result-tag protocol here, on purpose: with it, the model weaves "wrap
  // the output in tags" into the drafted instruction itself. The tolerant
  // extraction still strips tags if a model adds them anyway.
  const { text } = await generateText({
    model,
    instructions,
    prompt: description,
    abortSignal: AbortSignal.timeout(DRAFT_TIMEOUT_MS),
  });
  const drafted = extractResult(text, true) ?? text.trim();
  if (!drafted) {
    throw new Error(EMPTY_RESULT);
  }
  return drafted;
}

const liquid = new Liquid();

// `{{ locale | language_name }}` → "Japanese": prompts read better with the
// English language name than a BCP 47 tag, and Intl.DisplayNames knows them
// all. Registered here so every prompt template gets it.
const languageNames = new Intl.DisplayNames(["en"], { type: "language" });
liquid.registerFilter("language_name", (code: unknown): string => {
  try {
    return languageNames.of(String(code)) ?? String(code);
  } catch {
    return String(code); // not a valid language tag — pass it through
  }
});

// `{{ text | language_of }}` → "Japanese": which language a text is written in
// (src/lib/language-of.ts — the script of its prose, then franc's trigram
// statistics; no network, no model). Lets a template *branch* on the input's
// language, so direction decisions happen in Liquid, deterministically,
// instead of being delegated to the model mid-prompt. Returns "" when
// detection is unsure — templates treat that as "no match". The name is the
// bare language's ("Chinese", "Portuguese"), the vocabulary
// `{{ locale | split: "-" | first | language_name }}` speaks: that is how a
// template asks "is this written in the reader's own language?".
liquid.registerFilter("language_of", (value: unknown): string => {
  const code = languageOf(String(value));
  if (code === "") {
    return "";
  }
  try {
    return languageNames.of(code) ?? "";
  } catch {
    return "";
  }
});

/**
 * Stream a prompt: render its Liquid templates, then stream the model's text,
 * revealing only the text between the result tags. `onChunk` receives the
 * text-so-far; the returned promise resolves with the final text (or what
 * streamed before `signal` aborted).
 */
export async function streamPrompt(
  input: PromptInput,
  onChunk: (text: string) => void,
  signal: AbortSignal,
): Promise<StreamOutcome> {
  const attachments = input.attachments ?? [];
  const binaries = attachments.filter((file) => !file.media_type.startsWith("text/"));
  const texts = attachments.filter((file) => file.media_type.startsWith("text/"));

  // Text files ARE text: their content becomes {{ text }}, exactly as if it
  // had been copied — one meaning for templates, language detection, and the
  // model alike. Several files in one capture join with separators; their
  // paths are listed separately below.
  const vars = { ...input.vars };
  if (texts.length > 0 && !vars["text"]) {
    vars["text"] = texts.map((file) => file.data).join("\n\n---\n\n");
  }

  const [instructions, prompt, userContext, served] = await Promise.all([
    liquid.parseAndRender(input.instructions, vars),
    liquid.parseAndRender(input.prompt, vars),
    // Read fresh per run, so what the user just wrote of themselves — in the
    // settings window or in the file itself — applies without any event
    // plumbing (a small file of the app's own, one IPC round trip).
    getUserContext(),
    serve(input.roles),
  ]);

  // One signal reaches the SDK, fed by two sources: the caller's Stop and the
  // inactivity watchdog. `timedOut` remembers which one fired — the caller's
  // `signal` keeps meaning "the user stopped this on purpose".
  const aborter = new AbortController();
  let timedOut = false;
  let watchdog: ReturnType<typeof setTimeout> | undefined;
  const feedWatchdog = (): void => {
    clearTimeout(watchdog);
    watchdog = setTimeout(() => {
      timedOut = true;
      aborter.abort();
    }, INACTIVITY_TIMEOUT_MS);
  };
  const forwardStop = (): void => {
    aborter.abort();
  };
  if (signal.aborted) {
    aborter.abort();
  } else {
    signal.addEventListener("abort", forwardStop, { once: true });
  }

  // A plain text capture is a bare prompt; binary attachments ride as AI SDK
  // file parts on a single user message (text files already travel inside the
  // prompt, via {{ text }}). Their path list joins the text part via
  // composeUserText's <attached_files> section.
  const attachedPaths = attachments
    .map((file) => file.path)
    .filter((path): path is string => typeof path === "string");
  // The thread as the model will see it: the settled exchanges plus, on a
  // follow-up, the pending question as an unfinished last turn — so one rule
  // covers every question. The first turn's rides inside the first user
  // message (a Custom run's typed instruction; a plain first run has none),
  // every later one is its own user message — never two user messages in a
  // row, which chat templates that insist on alternating roles reject.
  const turns: { question?: string | undefined; text?: string }[] = input.followUp
    ? [...input.followUp.turns, { question: input.followUp.question }]
    : [];
  const firstText = composeUserText(prompt, attachedPaths, turns[0]?.question);
  // The first user message — what the first run sends, and what every
  // follow-up replays verbatim at the head of its thread.
  const firstUser: ModelMessage = {
    role: "user",
    content:
      attachments.length > 0
        ? [
            { type: "text" as const, text: firstText },
            ...binaries.map((file) => ({
              type: "file" as const,
              data: file.data,
              mediaType: file.media_type,
              filename: file.name,
            })),
          ]
        : firstText,
  };
  const messages: ModelMessage[] = [firstUser];
  // Replay the thread. Stored replies are the extracted tag bodies, so
  // wrapResult puts the tags back: the transcript must demonstrate the
  // protocol the instructions demand, or the model learns by example to
  // skip the tags — and an untagged reply never streams.
  turns.forEach((turn, index) => {
    if (index > 0 && turn.question !== undefined) {
      messages.push({ role: "user", content: turn.question });
    }
    if (turn.text !== undefined) {
      messages.push({ role: "assistant", content: wrapResult(turn.text) });
    }
  });

  // AI SDK only throws stream-stopping errors (e.g. network) from the iterator;
  // others (API errors) go to `onError` and the stream just ends. Capture them
  // so we surface the real reason instead of silently rendering nothing.
  let streamError: unknown;
  const stream = streamText({
    model: served.model,
    instructions: composeInstructions(instructions, userContext),
    messages,
    abortSignal: aborter.signal,
    onError: ({ error }) => {
      streamError = error;
    },
  });
  const { textStream } = stream;
  // The catalog address that serves this run — the fact cost math needs
  // (roles are indirection; the statistics record what they resolved to).
  const modelRef = served.key;
  // The SDK settles `usage` when the stream ends; an aborted stream may
  // reject it or leave it hanging, so cap the wait and settle for "unknown".
  // The mapping to our own field names is the schema firewall: when the SDK
  // renames usage fields again, only these lines change.
  const harvestTokens = async (): Promise<TokenUsage | undefined> => {
    try {
      // oxlint-disable-next-line promise/avoid-new -- a timer has no promise form
      const deadline = new Promise<undefined>((resolve) => {
        setTimeout(() => {
          resolve(undefined);
        }, 2000);
      });
      const usage = await Promise.race([stream.usage, deadline]);
      if (!usage) {
        return undefined;
      }
      // Billing buckets: `input` is the non-cached input, so every token
      // lands in exactly one priced bucket. The SDK reports that directly
      // (noCacheTokens); the subtraction is the fallback for providers that
      // only report the inclusive total.
      const details = usage.inputTokenDetails;
      const cacheRead = details.cacheReadTokens ?? 0;
      const cacheWrite = details.cacheWriteTokens ?? 0;
      const tokens: TokenUsage = {};
      const nonCached =
        details.noCacheTokens ??
        (usage.inputTokens === undefined
          ? undefined
          : Math.max(0, usage.inputTokens - cacheRead - cacheWrite));
      if (nonCached !== undefined) {
        tokens.input = nonCached;
      }
      if (usage.outputTokens !== undefined) {
        tokens.output = usage.outputTokens;
      }
      if (cacheRead) {
        tokens.cache_read = cacheRead;
      }
      if (cacheWrite) {
        tokens.cache_write = cacheWrite;
      }
      return tokens.input === undefined && tokens.output === undefined ? undefined : tokens;
    } catch {
      return undefined; // aborted or failed stream — the cost stays unknown
    }
  };

  let raw = "";
  let iteratorError: unknown;
  let iteratorThrew = false;
  const startedAt = Date.now();
  try {
    feedWatchdog(); // arm for the first token (covers connect + model latency)
    for await (const delta of textStream) {
      feedWatchdog();
      raw += delta;
      const result = extractResult(raw, false);
      if (result !== undefined) {
        onChunk(result);
      }
    }
  } catch (error) {
    // Triaged below together with the quiet-failure cases (an aborted or
    // failed stream can also just end, depending on the provider).
    iteratorError = error;
    iteratorThrew = true;
  } finally {
    clearTimeout(watchdog);
    signal.removeEventListener("abort", forwardStop);
  }

  const elapsed = `${Date.now() - startedAt}ms`;
  if (signal.aborted) {
    log.debug(`run stopped by the user after ${elapsed} (role=${served.role})`);
    // Stopped — keep what we have (and whatever tokens the provider reported).
    return {
      text: stripResultTags(extractResult(raw, true) ?? raw),
      model: modelRef,
      tokens: await harvestTokens(),
    };
  }
  if (streamError) {
    throw streamError instanceof Error
      ? streamError
      : new Error(String(streamError), { cause: streamError });
  }
  if (timedOut) {
    log.warn(
      `run timed out after ${elapsed} of silence (role=${served.role}, ${raw.length} chars received)`,
    );
    throw new Error(TIMED_OUT);
  }
  if (iteratorThrew) {
    throw iteratorError instanceof Error
      ? iteratorError
      : new Error(String(iteratorError), { cause: iteratorError });
  }

  // If the model never opened a result tag, fall back to the whole output (and
  // reveal it now, since nothing streamed). A finished stream with nothing in
  // it is an error, never a silent "success".
  const tagged = extractResult(raw, true);
  if (tagged === undefined && raw.trim()) {
    log.warn(
      `model ignored the result-tag protocol; falling back to the full output (role=${served.role})`,
    );
  }
  const result = stripResultTags(tagged ?? raw);
  if (!result) {
    throw new Error(EMPTY_RESULT);
  }
  log.debug(`run finished in ${elapsed} (role=${served.role}, ${result.length} chars)`);
  onChunk(result);
  return { text: result, model: modelRef, tokens: await harvestTokens() };
}
