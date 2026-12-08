import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  Check,
  ChevronDown,
  ChevronUp,
  Download,
  Eye,
  ExternalLink,
  FolderOpen,
  FolderPlus,
  LoaderCircle,
  Pencil,
  Plus,
  Sparkles,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import * as z from "zod";
import { PromptOptions } from "@/components/prompt-options.tsx";
import { QuickPromptsSettings } from "@/components/quick-prompts-settings.tsx";
import { Button } from "@/components/ui/button.tsx";
import { ConfirmDialog } from "@/components/ui/alert-dialog.tsx";
import { FormDialog } from "@/components/ui/dialog.tsx";
import { screenshotScenario } from "@/lib/screenshot.ts";
import {
  PROMPT_EDITOR_SCENARIO,
  PROMPT_IMPORT_SCENARIO,
  RULE_EDITOR_SCENARIO,
} from "@/lib/screenshot-scenarios.ts";
import { Select } from "@/components/ui/select.tsx";
import { TextLink } from "@/components/ui/text-link.tsx";
import { FIELD } from "@/components/ui/field.ts";
import {
  addPromptFolder,
  type PromptFolder,
  type PromptInfo,
  deletePrompt,
  EditableOverrideSchema,
  exportPromptFile,
  getRules,
  importPrompt,
  importPromptFromFile,
  listPromptFolders,
  movePromptFolder,
  listPrompts,
  openPromptFolder,
  promptsByFolder,
  removePromptFolder,
  ROUTABLE_KINDS,
  type RoutableKind,
  type RulesInfo,
  type RulesOverride,
  savePrompt,
  setKindPrompt,
  setOverrides,
  type WhenCondition,
} from "@/lib/prompts.ts";
import { usePromptLabel, useLocale, useT } from "@/lib/i18n.tsx";
import { draftInstruction, INVALID_CONFIG, NOT_CONFIGURED } from "@/lib/llm.ts";
import type { Messages } from "@/lib/messages/types.ts";
import { createLogger, errorMessage } from "@/lib/log.ts";
import { integerText } from "@/lib/number-text.ts";
import { TRIGGER_KEYS } from "@/lib/platform.ts";
import { cn } from "@/lib/utils.ts";
import { siteUrl } from "@/lib/site.ts";

const log = createLogger("prompts-settings");

// The structured failure import_prompt / save_prompt / add_prompt_folder
// (src-tauri) reject with.
const PromptErrorSchema = z.object({
  code: z.string(),
  detail: z.string().nullish(),
});

/** Localize a prompt failure; anything not shaped like a PromptError (a
 *  network error, a bug) falls back to the generic failed(reason). */
function promptErrorText(t: Messages, error: unknown): string {
  const parsed = PromptErrorSchema.safeParse(error);
  if (!parsed.success) {
    return t.prompts.failed(errorMessage(error).slice(0, 200));
  }
  const detail = parsed.data.detail ?? "";
  switch (parsed.data.code) {
    case "not-a-prompt": {
      return t.prompts.importNotAPrompt;
    }
    case "no-label": {
      return t.prompts.importNoLabel;
    }
    case "label-exists": {
      return t.prompts.labelExists(detail);
    }
    case "file-too-large": {
      return t.prompts.importTooLarge;
    }
    case "exists": {
      return t.prompts.folderExists(detail);
    }
    case "own": {
      return t.prompts.folderOwn;
    }
    default: {
      return t.prompts.failed((detail === "" ? parsed.data.code : detail).slice(0, 200));
    }
  }
}

/** Run something the tab asked for. A failure is logged and comes back as
 *  the sentence to show for it; success comes back as nothing to show. */
async function failure(
  t: Messages,
  what: string,
  run: () => Promise<unknown>,
): Promise<string | undefined> {
  try {
    await run();
    return undefined;
  } catch (error) {
    log.error(`${what} failed`, error);
    return promptErrorText(t, error);
  }
}

/** Everything the tab lists, read together — or nothing, with a log line,
 *  when a command fails. */
async function loadLists(): Promise<
  { prompts: PromptInfo[]; rules: RulesInfo; folders: PromptFolder[] } | undefined
> {
  try {
    const [prompts, rules, folders] = await Promise.all([
      listPrompts(),
      getRules(),
      listPromptFolders(),
    ]);
    return { prompts, rules, folders };
  } catch (error) {
    log.error("listing prompts failed", error);
    return undefined;
  }
}

/** A row's action: an icon alone, named for assistive technology and on
 *  hover. */
function IconAction({
  label,
  disabled,
  onClick,
  children,
}: {
  label: string;
  disabled?: boolean | undefined;
  onClick: () => void;
  children: React.ReactNode;
}): React.JSX.Element {
  return (
    <Button
      variant="ghost"
      size="icon-xs"
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={onClick}
    >
      {children}
    </Button>
  );
}

/** The two arrows that move a row one place up or down a list whose order
 *  is a priority: the user's rules, and the folders they added. */
function MoveArrows({
  first,
  last,
  onMove,
}: {
  first: boolean;
  last: boolean;
  onMove: (delta: -1 | 1) => void;
}): React.JSX.Element {
  const t = useT();
  const arrow = "text-muted-foreground/50 hover:text-foreground disabled:opacity-25";
  return (
    <span className="flex shrink-0 flex-col">
      <button
        type="button"
        aria-label={t.rules.moveUp}
        title={t.rules.moveUp}
        disabled={first}
        className={arrow}
        onClick={() => {
          onMove(-1);
        }}
      >
        <ChevronUp className="size-3.5" />
      </button>
      <button
        type="button"
        aria-label={t.rules.moveDown}
        title={t.rules.moveDown}
        disabled={last}
        className={arrow}
        onClick={() => {
          onMove(1);
        }}
      >
        <ChevronDown className="size-3.5" />
      </button>
    </span>
  );
}

/** One of the rule editor's wildcard fields: a pattern a text of the copy is
 *  matched against, with an example of one as its placeholder. */
function PatternField({
  label,
  placeholder,
  value,
  onChange,
}: {
  label: string;
  placeholder: string;
  value: string;
  onChange: (value: string) => void;
}): React.JSX.Element {
  return (
    <label className="flex flex-col gap-1.5">
      <span className="text-xs font-medium text-muted-foreground">{label}</span>
      <input
        className={FIELD}
        placeholder={placeholder}
        value={value}
        onChange={(event) => {
          onChange(event.target.value);
        }}
      />
    </label>
  );
}

/** What the form shows. `id` present = an existing prompt; `locked` = one
 *  opened read-only: a built-in (immutable, but worth reading — they double
 *  as examples) or a prompt of an added folder (its owner's to change). */
interface Draft {
  id?: string;
  label: string;
  instructions: string;
  prompt: string;
  role: string;
  locked?: boolean;
}

const NEW_DRAFT: Draft = { label: "", instructions: "", prompt: "{{ text }}", role: "" };

/** The rule editor's draft — all fields as text so typing is unconstrained;
 *  `index` present = editing an existing rule, absent = adding a new one. */
interface RuleDraft {
  index?: number;
  kind: string;
  appName: string;
  execName: string;
  windowTitle: string;
  url: string;
  fileName: string;
  minChars: string;
  maxChars: string;
  prompt: string;
}

const NEW_RULE: RuleDraft = {
  kind: "",
  appName: "",
  execName: "",
  windowTitle: "",
  url: "",
  fileName: "",
  minChars: "",
  maxChars: "",
  prompt: "",
};

export function PromptsSettings(): React.JSX.Element {
  const t = useT();
  const locale = useLocale();
  const promptLabel = usePromptLabel();
  const [prompts, setPrompts] = useState<PromptInfo[]>([]);
  // The folders the user added; their prompts are in `prompts`, each naming
  // its folder.
  const [folders, setFolders] = useState<PromptFolder[]>([]);
  // Screenshot scenarios (dev-only, see src/lib/screenshot.ts) start with the
  // matching dialog already open, so the harness shoots without clicking; the
  // DEV check is a build-time constant, so none of this ships.
  const [draft, setDraft] = useState<Draft | undefined>(() =>
    import.meta.env.DEV && screenshotScenario() === PROMPT_EDITOR_SCENARIO
      ? { ...NEW_DRAFT }
      : undefined,
  );
  const [formError, setFormError] = useState<string | undefined>(undefined);
  // The ✨ button: the configured model is rewriting the instruction field.
  const [drafting, setDrafting] = useState(false);
  // Counts the editor's openings and closings, so an answer that took a while
  // (the AI draft) can tell whether the editor it was asked from is still the
  // one on screen.
  const editorSession = useRef(0);
  const showDraft = (next: Draft | undefined): void => {
    editorSession.current += 1;
    setDraft(next);
  };
  // The effective kind → prompt assignments, kept in the same reload path as
  // the list so the selects and the prompt list never disagree.
  const [rules, setRules] = useState<RulesInfo>({ by_kind: {}, overrides: [], shared: [] });
  const [rulesError, setRulesError] = useState<string | undefined>(undefined);
  // The override rule being added or edited, if any.
  const [rule, setRule] = useState<RuleDraft | undefined>(() =>
    import.meta.env.DEV && screenshotScenario() === RULE_EDITOR_SCENARIO
      ? { ...NEW_RULE }
      : undefined,
  );
  const [ruleError, setRuleError] = useState<string | undefined>(undefined);
  // Which prompt was just exported (transient check mark), and the import
  // dialog's state.
  const [exportedId, setExportedId] = useState<string | undefined>(undefined);
  const [importOpen, setImportOpen] = useState(
    () => import.meta.env.DEV && screenshotScenario() === PROMPT_IMPORT_SCENARIO,
  );
  const [importText, setImportText] = useState("");
  const [importBusy, setImportBusy] = useState(false);
  const [importError, setImportError] = useState<string | undefined>(undefined);

  // Counts the reloads, so an answer a later reload has overtaken is dropped:
  // the commands read the folders off the main thread, and two of them may
  // come back in either order.
  const reloads = useRef(0);
  // useCallback deliberately: reload is a useEffect dependency below, and the
  // focus listener must not resubscribe every render if the compiler bails.
  const reload = useCallback((): void => {
    reloads.current += 1;
    const asked = reloads.current;
    void (async () => {
      const lists = await loadLists();
      if (lists !== undefined && reloads.current === asked) {
        setPrompts(lists.prompts);
        setRules(lists.rules);
        setFolders(lists.folders);
      }
    })();
  }, []);

  // Load on mount, and again when the window regains focus — so prompts the
  // user edits as files on disk, and what an added folder's owner changed,
  // show up without reopening the window.
  useEffect(() => {
    reload();
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    void (async () => {
      const un = await getCurrentWindow().onFocusChanged(({ payload: focused }) => {
        if (focused) {
          reload();
        }
      });
      if (cancelled) {
        un();
      } else {
        unlisten = un;
      }
    })();
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [reload]);

  const closeViewer = (): void => {
    showDraft(undefined);
  };

  const closeEditor = (): void => {
    showDraft(undefined);
    setFormError(undefined);
  };

  const closeRule = (): void => {
    setRule(undefined);
    setRuleError(undefined);
  };

  const edit = (prompt: PromptInfo): void => {
    setFormError(undefined);
    showDraft({
      id: prompt.id,
      label: prompt.label,
      instructions: prompt.instructions,
      prompt: prompt.prompt,
      role: prompt.role ?? "",
      locked: prompt.origin !== "custom",
    });
  };

  // What the lists' buttons do: run it, show how it failed if it did, and
  // list anew — the list is what says it worked. The old failure goes first:
  // a folder picker can stay open a long while.
  const listAction = (what: string, run: () => Promise<unknown>): void => {
    setFormError(undefined);
    void (async () => {
      setFormError(await failure(t, what, run));
      reload();
    })();
  };

  // The template guide on zencopy.app, in the user's language: the
  // prompt-file section of the config-files page (its anchor is the same in
  // every locale).
  const openTemplateDocs = (): void => {
    void invoke("open_url", { url: siteUrl(locale, "recipes/#promptsmd") });
  };

  // Turn whatever is in the instruction field (a rough "what I want", any
  // language) into a proper instruction, written by the user's own model —
  // no external chatbot, no copy-paste round trip. The result is editable,
  // and clicking again refines it further.
  const draftWithAi = (): void => {
    if (!draft || draft.instructions.trim() === "" || drafting) {
      return;
    }
    setFormError(undefined);
    setDrafting(true);
    // The answer takes seconds, and belongs to the editor that asked for it:
    // one closed in the meantime — or closed and opened on another prompt —
    // is not the place to write it.
    const asked = editorSession.current;
    void (async () => {
      try {
        const instructions = await draftInstruction(draft.instructions);
        if (editorSession.current === asked) {
          setDraft((prev) => (prev ? { ...prev, instructions } : prev));
        }
      } catch (error) {
        log.error("drafting an instruction failed", error);
        // The error is that editor's too.
        if (editorSession.current === asked) {
          const reason = errorMessage(error);
          if (reason === NOT_CONFIGURED) {
            setFormError(t.ai.notConfigured);
          } else if (reason === INVALID_CONFIG) {
            setFormError(t.ai.invalidConfig);
          } else {
            setFormError(t.prompts.draftFailed);
          }
        }
      }
      setDrafting(false);
    })();
  };

  const save = (): void => {
    if (!draft) {
      return;
    }
    setFormError(undefined);
    // Among the prompts listed without a folder's name — the pre-installed
    // ones and the user's own — the label is the only identity users ever
    // see, so it must be unique there. Rust enforces this against the stored
    // (English) labels; this extra pass also catches collisions with a
    // built-in's *localized* display name ("翻訳"), which only the frontend
    // can resolve. A shared prompt's label is no obstacle: it is listed under
    // its folder's name.
    const wanted = draft.label.trim().toLowerCase();
    const duplicate = prompts.some(
      (prompt) =>
        prompt.folder === null &&
        prompt.id !== draft.id &&
        promptLabel(prompt.id, prompt.label).trim().toLowerCase() === wanted,
    );
    if (wanted !== "" && duplicate) {
      setFormError(t.prompts.labelExists(draft.label.trim()));
      return;
    }
    const edited = {
      id: draft.id,
      label: draft.label,
      instructions: draft.instructions,
      prompt: draft.prompt.trim() === "" ? "{{ text }}" : draft.prompt,
      role: draft.role.trim() === "" ? undefined : draft.role.trim(),
    };
    void (async () => {
      const failed = await failure(t, "saving prompt", () => savePrompt(edited));
      setFormError(failed);
      if (failed === undefined) {
        showDraft(undefined);
        reload();
      }
    })();
  };

  // Deleting a prompt destroys an authored .md with no undo — ask first.
  const [deleting, setDeleting] = useState<PromptInfo | undefined>(undefined);

  // Export = save the prompt's .md into Downloads, browser-download style
  // (Rust reveals the file — that reveal is the real feedback; the transient
  // check here covers the case where the reveal is disabled or slow).
  const exportFile = (id: string): void => {
    void (async () => {
      const failed = await failure(t, "exporting prompt", () => exportPromptFile(id));
      setFormError(failed);
      if (failed === undefined) {
        setExportedId(id);
        globalThis.setTimeout(() => {
          setExportedId((prev) => (prev === id ? undefined : prev));
        }, 1500);
      }
    })();
  };

  const closeImport = (): void => {
    setImportOpen(false);
    setImportError(undefined);
  };

  // The import dialog's two ways in: the text pasted into it, and a file from
  // the native picker (Rust owns that dialog and the read). Either answers
  // with the new prompt's id — the picker with null when it was cancelled,
  // which is no error and leaves the dialog open.
  const importWith = (what: string, run: () => Promise<string | null>): void => {
    setImportError(undefined);
    setImportBusy(true);
    void (async () => {
      try {
        const id = await run();
        if (id !== null) {
          setImportOpen(false);
          setImportText("");
          reload();
        }
      } catch (error) {
        log.error(`${what} failed`, error);
        setImportError(promptErrorText(t, error));
      }
      setImportBusy(false);
    })();
  };

  const changeRules = (kind: RoutableKind, id: string): void => {
    setRulesError(undefined);
    // Optimistic: the select reflects the choice instantly; reload confirms.
    setRules((prev) => {
      const byKind = { ...prev.by_kind };
      if (id === "") {
        delete byKind[kind];
      } else {
        byKind[kind] = id;
      }
      return { ...prev, by_kind: byKind };
    });
    const assigned = id === "" ? undefined : id;
    void (async () => {
      setRulesError(await failure(t, "updating rules", () => setKindPrompt(kind, assigned)));
      reload();
    })();
  };

  // The overrides reference on zencopy.app, in the user's language.
  const openRulesDocs = (): void => {
    void invoke("open_url", { url: siteUrl(locale, "configuration/#rulesjson") });
  };

  // Every rule mutation (add, edit, delete, reorder) writes the whole ordered
  // list — the order IS the priority, so partial updates would be a lie.
  const commitOverrides = (next: RulesOverride[]): void => {
    setRulesError(undefined);
    setRules((prev) => ({ ...prev, overrides: next })); // optimistic
    void (async () => {
      setRulesError(await failure(t, "saving override rules", () => setOverrides(next)));
      reload();
    })();
  };

  const moveOverride = (index: number, delta: -1 | 1): void => {
    const next = [...rules.overrides];
    const target = index + delta;
    const moved = next[index];
    if (!moved || target < 0 || target >= next.length) {
      return;
    }
    next.splice(index, 1);
    next.splice(target, 0, moved);
    commitOverrides(next);
  };

  const editOverride = (index: number): void => {
    const existing = rules.overrides[index];
    if (!existing) {
      return;
    }
    setRuleError(undefined);
    setRule({
      index,
      kind: existing.when.kind ?? "",
      appName: existing.when.app_name ?? "",
      execName: existing.when.exec_name ?? "",
      windowTitle: existing.when.window_title ?? "",
      url: existing.when.url ?? "",
      fileName: existing.when.file_name ?? "",
      minChars: existing.when.min_chars?.toString() ?? "",
      maxChars: existing.when.max_chars?.toString() ?? "",
      prompt: existing.prompt,
    });
  };

  const saveRule = (): void => {
    if (!rule) {
      return;
    }
    const when: WhenCondition = {};
    if (rule.kind) {
      when.kind = rule.kind;
    }
    if (rule.appName.trim()) {
      when.app_name = rule.appName.trim();
    }
    if (rule.execName.trim()) {
      when.exec_name = rule.execName.trim();
    }
    if (rule.windowTitle.trim()) {
      when.window_title = rule.windowTitle.trim();
    }
    if (rule.url.trim()) {
      when.url = rule.url.trim();
    }
    if (rule.fileName.trim()) {
      when.file_name = rule.fileName.trim();
    }
    if (rule.minChars.trim() !== "") {
      when.min_chars = Number(rule.minChars);
    }
    if (rule.maxChars.trim() !== "") {
      when.max_chars = Number(rule.maxChars);
    }
    // The schema owns validity (a target prompt, at least one condition,
    // coherent bounds); its sentinel messages map to i18n sentences here.
    const checked = EditableOverrideSchema.safeParse({ when, prompt: rule.prompt });
    if (!checked.success) {
      const sentinel = checked.error.issues[0]?.message;
      setRuleError(sentinel === "bounds-order" ? t.rules.needsValidBounds : t.rules.needsCondition);
      return;
    }
    const entry: RulesOverride = checked.data;
    const next = [...rules.overrides];
    if (rule.index === undefined) {
      next.push(entry);
    } else {
      next[rule.index] = entry;
    }
    setRule(undefined);
    setRuleError(undefined);
    commitOverrides(next);
  };

  const promptById = new Map(prompts.map((prompt) => [prompt.id, prompt]));
  const byFolder = promptsByFolder(prompts);

  const kindLabels: Record<RoutableKind, string> = {
    text: t.rules.kindText,
    image: t.rules.kindImage,
    files: t.rules.kindFiles,
  };

  // One row of the routing table.
  const routeRow = (key: RoutableKind): React.JSX.Element => {
    const label = kindLabels[key];
    const assigned = rules.by_kind[key] ?? "";
    return (
      <label key={key} className="flex items-center justify-between gap-4">
        <span className="text-sm">{label}</span>
        <Select
          className="w-56"
          value={assigned}
          onChange={(event) => {
            changeRules(key, event.target.value);
          }}
        >
          <option value="">{t.rules.none}</option>
          <PromptOptions prompts={prompts} value={assigned} />
        </Select>
      </label>
    );
  };

  // A rule's conditions as compact chips; the numeric bounds read as ≥ / ≤,
  // which needs no translation.
  const ruleChips = (when: WhenCondition): { label?: string; value: string }[] => {
    const chips: { label?: string; value: string }[] = [];
    if (when.kind) {
      chips.push({
        value: (ROUTABLE_KINDS as readonly string[]).includes(when.kind)
          ? kindLabels[when.kind as RoutableKind]
          : when.kind,
      });
    }
    if (when.app_name) {
      chips.push({ label: t.rules.fieldApp, value: when.app_name });
    }
    if (when.exec_name) {
      chips.push({ label: t.rules.fieldExec, value: when.exec_name });
    }
    if (when.window_title) {
      chips.push({ label: t.rules.fieldTitle, value: when.window_title });
    }
    if (when.url) {
      chips.push({ label: t.rules.fieldUrl, value: when.url });
    }
    if (when.file_name) {
      chips.push({ label: t.rules.fieldFile, value: when.file_name });
    }
    if (when.min_chars !== undefined) {
      chips.push({ value: `≥ ${when.min_chars}` });
    }
    if (when.max_chars !== undefined) {
      chips.push({ value: `≤ ${when.max_chars}` });
    }
    return chips;
  };

  // One prompt of a list: its name, and what can be done with it here.
  const promptRow = (prompt: PromptInfo): React.JSX.Element => (
    <li key={prompt.id} className="flex items-center gap-2 px-3 py-2">
      <span className="min-w-0 truncate text-sm">{promptLabel(prompt.id, prompt.label)}</span>
      <span className="ms-auto flex shrink-0 items-center gap-0.5 text-muted-foreground">
        <IconAction
          label={t.prompts.export}
          onClick={() => {
            exportFile(prompt.id);
          }}
        >
          {exportedId === prompt.id ? (
            <Check className="size-3.5" />
          ) : (
            <Download className="size-3.5" />
          )}
        </IconAction>
        {/* What is not the user's to change is still worth reading: the
            built-ins double as examples, and a shared prompt is somebody's
            work to look into. */}
        {prompt.origin === "custom" ? (
          <>
            <IconAction
              label={t.prompts.edit}
              onClick={() => {
                edit(prompt);
              }}
            >
              <Pencil className="size-3.5" />
            </IconAction>
            <IconAction
              label={t.prompts.remove}
              onClick={() => {
                setDeleting(prompt);
              }}
            >
              <Trash2 className="size-3.5" />
            </IconAction>
          </>
        ) : (
          <IconAction
            label={t.prompts.view}
            onClick={() => {
              edit(prompt);
            }}
          >
            <Eye className="size-3.5" />
          </IconAction>
        )}
      </span>
    </li>
  );

  // A rule as one line: its conditions as chips, and the prompt it runs — by
  // its label, or by its raw id when it is not there. A shared prompt comes
  // with its folder's name (two folders may each hold a "Summary"), except in
  // the list of `within`, that very folder's rules, where it goes without
  // saying.
  const ruleSummary = (entry: RulesOverride, within?: string): React.JSX.Element => {
    const target = promptById.get(entry.prompt);
    const from = target?.folder === within ? undefined : target?.folder;
    return (
      <span className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5 text-xs">
        {ruleChips(entry.when).map((chip) => (
          <span
            key={`${chip.label ?? ""}:${chip.value}`}
            className="rounded-md border bg-muted/40 px-1.5 py-0.5"
          >
            {chip.label ? (
              <span className="text-muted-foreground/70">{chip.label} </span>
            ) : undefined}
            {chip.value}
          </span>
        ))}
        <span className="text-muted-foreground/60">→</span>
        <span className="truncate font-medium">
          {promptLabel(entry.prompt, target?.label ?? entry.prompt)}
        </span>
        {typeof from === "string" ? (
          <span className="truncate text-muted-foreground">{from}</span>
        ) : undefined}
      </span>
    );
  };

  return (
    <>
      <section className="flex flex-col gap-4 rounded-xl border bg-card p-6">
        <div className="flex items-center justify-between gap-4">
          <div>
            <h2 className="text-sm font-medium">{t.prompts.title}</h2>
            <p className="mbs-1 text-xs text-muted-foreground">{t.prompts.hint(TRIGGER_KEYS)}</p>
          </div>
          <div className="flex shrink-0 items-center gap-2">
            <Button
              size="sm"
              variant="outline"
              onClick={() => {
                setImportError(undefined);
                setImportOpen(true);
              }}
            >
              <Upload className="size-3.5" />
              {t.prompts.import}
            </Button>
            <Button
              size="sm"
              variant="outline"
              onClick={() => {
                setFormError(undefined);
                showDraft({ ...NEW_DRAFT });
              }}
            >
              <Plus className="size-3.5" />
              {t.prompts.add}
            </Button>
          </div>
        </div>

        <FormDialog open={importOpen} title={t.prompts.import} onClose={closeImport}>
          <p className="text-xs text-muted-foreground">{t.prompts.importHint}</p>
          <textarea
            className={cn(FIELD, "h-72 resize-none font-mono text-xs leading-relaxed")}
            spellCheck={false}
            placeholder="---"
            value={importText}
            onChange={(event) => {
              setImportError(undefined);
              setImportText(event.target.value);
            }}
          />
          <div className="flex items-center gap-3">
            <Button
              size="sm"
              disabled={importBusy || importText.trim() === ""}
              onClick={() => {
                importWith("importing prompt", () => importPrompt(importText));
              }}
            >
              {importBusy ? <LoaderCircle className="size-3.5 animate-spin" /> : undefined}
              {t.prompts.import}
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={importBusy}
              onClick={() => {
                importWith("importing prompt from a file", importPromptFromFile);
              }}
            >
              {t.prompts.importFromFile}
            </Button>
            <Button size="sm" variant="ghost" disabled={importBusy} onClick={closeImport}>
              {t.common.cancel}
            </Button>
          </div>
          {importError ? <p className="text-xs text-destructive">{importError}</p> : undefined}
        </FormDialog>

        <ul className="flex flex-col divide-y rounded-lg border">
          {byFolder.plain.map((prompt) => promptRow(prompt))}
        </ul>

        {/* The folders the user added, under their own prompts: what each
            brings, to read — its files are its owner's to change. Their order
            is the user's to arrange: it is the order their rules are looked
            at, so the arrows show once there are two. */}
        <div className="mbs-1 flex items-center justify-between gap-4 border-bs pbs-4">
          <div>
            <h3 className="text-sm font-medium">{t.prompts.foldersTitle}</h3>
            <p className="mbs-1 text-xs text-muted-foreground">
              {t.prompts.foldersHint}{" "}
              <TextLink
                onClick={() => {
                  listAction("opening the user's prompt folder", () => openPromptFolder());
                }}
              >
                {t.prompts.openOwnFolder}
                <FolderOpen className="size-3" />
              </TextLink>
            </p>
          </div>
          <Button
            size="sm"
            variant="outline"
            className="shrink-0"
            onClick={() => {
              // Rust owns the picker; cancelling it is no failure.
              listAction("adding a prompt folder", addPromptFolder);
            }}
          >
            <FolderPlus className="size-3.5" />
            {t.prompts.addFolder}
          </Button>
        </div>
        {folders.map((folder, index) => {
          const shared = byFolder.shared.get(folder.name) ?? [];
          return (
            <div key={folder.name} className="rounded-lg border">
              <div className="flex items-center gap-2 border-be bg-muted/30 px-3 py-2">
                {folders.length > 1 ? (
                  <MoveArrows
                    first={index === 0}
                    last={index === folders.length - 1}
                    onMove={(delta) => {
                      listAction("moving a prompt folder", () =>
                        movePromptFolder(folder.name, delta < 0),
                      );
                    }}
                  />
                ) : undefined}
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate text-sm font-medium">{folder.name}</span>
                  {/* A path reads left to right in every language. */}
                  <span
                    dir="ltr"
                    title={folder.path}
                    className="truncate text-start text-[11px] text-muted-foreground"
                  >
                    {folder.path}
                  </span>
                </span>
                <span className="flex shrink-0 items-center gap-0.5 text-muted-foreground">
                  <IconAction
                    label={t.prompts.openFolder}
                    disabled={!folder.available}
                    onClick={() => {
                      listAction("opening a prompt folder", () => openPromptFolder(folder.name));
                    }}
                  >
                    <FolderOpen className="size-3.5" />
                  </IconAction>
                  {/* No question asked first: the folder itself stays as it
                      is, and adding it again brings everything back. */}
                  <IconAction
                    label={t.prompts.removeFolder}
                    onClick={() => {
                      listAction("removing a prompt folder", () => removePromptFolder(folder.name));
                    }}
                  >
                    <X className="size-3.5" />
                  </IconAction>
                </span>
              </div>
              {shared.length > 0 ? (
                <ul className="flex flex-col divide-y">
                  {shared.map((prompt) => promptRow(prompt))}
                </ul>
              ) : (
                <p className="px-3 py-2 text-xs text-muted-foreground">
                  {folder.available ? t.prompts.folderEmpty : t.prompts.folderMissing}
                </p>
              )}
            </div>
          );
        })}

        {/* Read-only prompts get a viewer, not a disabled editor — nothing on
          this surface should look like it accepts input. Its title is the
          prompt's own name. */}
        {draft?.locked ? (
          <FormDialog open title={promptLabel(draft.id ?? "", draft.label)} onClose={closeViewer}>
            <div className="flex flex-col gap-1.5">
              <span className="text-xs font-medium text-muted-foreground">
                {t.prompts.instruction}
              </span>
              <pre className="overflow-x-auto rounded-md bg-muted/50 p-3 font-mono text-xs leading-relaxed whitespace-pre-wrap">
                {draft.instructions}
              </pre>
            </div>
            <div className="flex flex-col gap-1.5">
              <span className="text-xs font-medium text-muted-foreground">
                {t.prompts.template}
              </span>
              <pre className="overflow-x-auto rounded-md bg-muted/50 p-3 font-mono text-xs leading-relaxed whitespace-pre-wrap">
                {draft.prompt}
              </pre>
            </div>
            {draft.role ? (
              <div className="flex flex-col gap-1.5">
                <span className="text-xs font-medium text-muted-foreground">
                  {t.prompts.roleLabel}
                </span>
                <p className="text-sm">{draft.role}</p>
              </div>
            ) : undefined}
            <TextLink
              className="self-start text-[11px] text-muted-foreground"
              onClick={openTemplateDocs}
            >
              {t.prompts.templateDocs}
              <ExternalLink className="size-3" />
            </TextLink>
            <div>
              <Button size="sm" variant="ghost" onClick={closeViewer}>
                {t.popup.close}
              </Button>
            </div>
          </FormDialog>
        ) : undefined}

        {draft && !draft.locked ? (
          <FormDialog
            open
            title={draft.id === undefined ? t.prompts.add : t.prompts.edit}
            onClose={closeEditor}
          >
            <label className="flex flex-col gap-1.5">
              <span className="text-xs font-medium text-muted-foreground">{t.prompts.name}</span>
              <input
                className={FIELD}
                value={draft.label}
                onChange={(event) => {
                  setDraft({ ...draft, label: event.target.value });
                }}
              />
            </label>
            <label className="flex flex-col gap-1.5">
              <span className="text-xs font-medium text-muted-foreground">
                {t.prompts.instruction}
              </span>
              <textarea
                className={cn(FIELD, "h-40 resize-none leading-relaxed")}
                placeholder={t.prompts.instructionPlaceholder}
                value={draft.instructions}
                onChange={(event) => {
                  setDraft({ ...draft, instructions: event.target.value });
                }}
              />
              <div className="flex items-center gap-2">
                <Button
                  size="sm"
                  variant="outline"
                  disabled={draft.instructions.trim() === "" || drafting}
                  onClick={draftWithAi}
                >
                  {drafting ? (
                    <LoaderCircle className="size-3.5 animate-spin" />
                  ) : (
                    <Sparkles className="size-3.5" />
                  )}
                  {t.prompts.draft}
                </Button>
                <span className="text-[11px] text-muted-foreground/80">{t.prompts.draftHint}</span>
              </div>
            </label>
            <details>
              <summary className="cursor-pointer text-xs text-muted-foreground select-none">
                {t.prompts.advanced}
              </summary>
              <div className="mbs-3 flex flex-col gap-3">
                <label className="flex flex-col gap-1.5">
                  <span className="text-xs font-medium text-muted-foreground">
                    {t.prompts.template}
                  </span>
                  <textarea
                    className={cn(FIELD, "h-32 resize-none font-mono text-xs leading-relaxed")}
                    spellCheck={false}
                    value={draft.prompt}
                    onChange={(event) => {
                      setDraft({ ...draft, prompt: event.target.value });
                    }}
                  />
                  <span className="text-[11px] text-muted-foreground/80">
                    {t.prompts.templateHint}
                  </span>
                  <TextLink
                    className="self-start text-[11px] text-muted-foreground"
                    onClick={openTemplateDocs}
                  >
                    {t.prompts.templateDocs}
                    <ExternalLink className="size-3" />
                  </TextLink>
                </label>
                <label className="flex flex-col gap-1.5">
                  <span className="text-xs font-medium text-muted-foreground">
                    {t.prompts.roleLabel}
                  </span>
                  <input
                    className={FIELD}
                    placeholder="default"
                    value={draft.role}
                    onChange={(event) => {
                      setDraft({ ...draft, role: event.target.value });
                    }}
                  />
                </label>
              </div>
            </details>
            <div className="flex items-center gap-3">
              <Button size="sm" disabled={draft.label.trim() === ""} onClick={save}>
                {t.common.save}
              </Button>
              <Button size="sm" variant="ghost" onClick={closeEditor}>
                {t.common.cancel}
              </Button>
            </div>
            {formError ? <p className="text-xs text-destructive">{formError}</p> : undefined}
          </FormDialog>
        ) : undefined}

        {/* Errors from list actions (a failed delete) — form errors show
            inside their dialog. */}
        {formError && !draft ? <p className="text-xs text-destructive">{formError}</p> : undefined}
      </section>

      <QuickPromptsSettings prompts={prompts} />

      <section className="flex flex-col gap-4 rounded-xl border bg-card p-6">
        <div>
          <h2 className="text-sm font-medium">{t.rules.title}</h2>
          <p className="mbs-1 text-xs text-muted-foreground">{t.rules.hint}</p>
        </div>
        <div className="flex flex-col gap-2">{ROUTABLE_KINDS.map((kind) => routeRow(kind))}</div>
        <div className="mbs-1 flex items-center justify-between gap-4 border-bs pbs-4">
          <div>
            <h3 className="text-sm font-medium">{t.rules.overridesTitle}</h3>
            <p className="mbs-1 text-xs text-muted-foreground">
              {t.rules.overridesHint}{" "}
              <TextLink onClick={openRulesDocs}>
                {t.rules.overridesDocs}
                <ExternalLink className="size-3" />
              </TextLink>
            </p>
          </div>
          <Button
            size="sm"
            variant="outline"
            className="shrink-0"
            onClick={() => {
              setRuleError(undefined);
              setRule({ ...NEW_RULE });
            }}
          >
            <Plus className="size-3.5" />
            {t.rules.addOverride}
          </Button>
        </div>

        {rules.overrides.length > 0 ? (
          <ul className="flex flex-col divide-y rounded-lg border">
            {rules.overrides.map((entry, index) => (
              // Order is priority, so position is the only stable identity a
              // rule has — the index key is correct here, not a fallback.
              // eslint-disable-next-line react/no-array-index-key
              <li key={index} className="flex items-center gap-2 px-3 py-2">
                <MoveArrows
                  first={index === 0}
                  last={index === rules.overrides.length - 1}
                  onMove={(delta) => {
                    moveOverride(index, delta);
                  }}
                />
                {ruleSummary(entry)}
                <span className="ms-auto flex shrink-0 items-center gap-0.5 text-muted-foreground">
                  <IconAction
                    label={t.prompts.edit}
                    onClick={() => {
                      editOverride(index);
                    }}
                  >
                    <Pencil className="size-3.5" />
                  </IconAction>
                  <IconAction
                    label={t.prompts.remove}
                    onClick={() => {
                      commitOverrides(rules.overrides.filter((_, i) => i !== index));
                    }}
                  >
                    <Trash2 className="size-3.5" />
                  </IconAction>
                </span>
              </li>
            ))}
          </ul>
        ) : undefined}

        {/* The rules the added folders bring, to read: they are looked at
            after the user's own, folder by folder, and changed where they
            live — in the folder, by its owner. */}
        {rules.shared.map((group) => (
          <div key={group.folder} className="flex flex-col gap-2">
            <p className="text-xs text-muted-foreground">{t.rules.sharedTitle(group.folder)}</p>
            <ul className="flex flex-col divide-y rounded-lg border">
              {group.overrides.map((entry, index) => (
                // As in the user's list: order is priority, so position is
                // the only stable identity a rule has.
                // eslint-disable-next-line react/no-array-index-key
                <li key={index} className="flex items-center gap-2 px-3 py-2">
                  {ruleSummary(entry, group.folder)}
                </li>
              ))}
            </ul>
          </div>
        ))}

        {rule ? (
          <FormDialog
            open
            title={rule.index === undefined ? t.rules.addOverride : t.rules.edit}
            onClose={closeRule}
          >
            {/* One field per row — app names, window titles, and URLs get
                long. Only the two character bounds share a row. */}
            <div className="flex flex-col gap-3">
              <label className="flex flex-col gap-1.5">
                <span className="text-xs font-medium text-muted-foreground">
                  {t.rules.fieldKind}
                </span>
                <Select
                  value={rule.kind}
                  onChange={(event) => {
                    setRule({ ...rule, kind: event.target.value });
                  }}
                >
                  <option value="">{t.rules.anyKind}</option>
                  {/* A rule carrying a kind we no longer know stays listed by
                    its raw value, so the state is visible instead of silently
                    showing as blank (same convention as the assignment list). */}
                  {rule.kind && !(ROUTABLE_KINDS as readonly string[]).includes(rule.kind) ? (
                    <option value={rule.kind}>{rule.kind}</option>
                  ) : undefined}
                  {ROUTABLE_KINDS.map((kind) => (
                    <option key={kind} value={kind}>
                      {kindLabels[kind]}
                    </option>
                  ))}
                </Select>
              </label>
              <PatternField
                label={t.rules.fieldApp}
                placeholder="Slack"
                value={rule.appName}
                onChange={(appName) => {
                  setRule({ ...rule, appName });
                }}
              />
              <PatternField
                label={t.rules.fieldTitle}
                placeholder="*Pull Request*"
                value={rule.windowTitle}
                onChange={(windowTitle) => {
                  setRule({ ...rule, windowTitle });
                }}
              />
              <PatternField
                label={t.rules.fieldUrl}
                placeholder="*github.com*"
                value={rule.url}
                onChange={(url) => {
                  setRule({ ...rule, url });
                }}
              />
              <PatternField
                label={t.rules.fieldExec}
                placeholder="chrome.exe"
                value={rule.execName}
                onChange={(execName) => {
                  setRule({ ...rule, execName });
                }}
              />
              {/* File-copy rules: every copied file's name must match, so a
                  PDF prompt never fires on a mixed selection. Matching is
                  case-insensitive — `*.pdf` catches `Scan.PDF`. */}
              <PatternField
                label={t.rules.fieldFile}
                placeholder="*.pdf"
                value={rule.fileName}
                onChange={(fileName) => {
                  setRule({ ...rule, fileName });
                }}
              />
              {/* Text inputs, not type="number" (its spinner renders as a
                  squashed artifact in the webview) — non-digits are stripped
                  as you type, so the field can never hold an invalid value. */}
              <div className="grid grid-cols-2 gap-3">
                <label className="flex flex-col gap-1.5">
                  <span className="text-xs font-medium text-muted-foreground">
                    {t.rules.fieldMinChars}
                  </span>
                  <input
                    className={FIELD}
                    inputMode="numeric"
                    value={rule.minChars}
                    onChange={(event) => {
                      setRule({ ...rule, minChars: integerText(event.target.value) });
                    }}
                  />
                </label>
                <label className="flex flex-col gap-1.5">
                  <span className="text-xs font-medium text-muted-foreground">
                    {t.rules.fieldMaxChars}
                  </span>
                  <input
                    className={FIELD}
                    inputMode="numeric"
                    value={rule.maxChars}
                    onChange={(event) => {
                      setRule({ ...rule, maxChars: integerText(event.target.value) });
                    }}
                  />
                </label>
              </div>
              <label className="flex flex-col gap-1.5">
                <span className="text-xs font-medium text-muted-foreground">
                  {t.rules.rulePrompt}
                </span>
                <Select
                  value={rule.prompt}
                  onChange={(event) => {
                    setRule({ ...rule, prompt: event.target.value });
                  }}
                >
                  <option value="">—</option>
                  <PromptOptions prompts={prompts} value={rule.prompt} />
                </Select>
              </label>
            </div>
            <span className="text-[11px] text-muted-foreground/80">{t.rules.wildcardHint}</span>
            <div className="flex items-center gap-3">
              <Button size="sm" disabled={rule.prompt === ""} onClick={saveRule}>
                {t.common.save}
              </Button>
              <Button size="sm" variant="ghost" onClick={closeRule}>
                {t.common.cancel}
              </Button>
            </div>
            {ruleError ? <p className="text-xs text-destructive">{ruleError}</p> : undefined}
          </FormDialog>
        ) : undefined}

        {rulesError ? <p className="text-xs text-destructive">{rulesError}</p> : undefined}
      </section>

      {deleting ? (
        <ConfirmDialog
          open
          title={t.prompts.remove}
          description={t.prompts.removeConfirm(promptLabel(deleting.id, deleting.label))}
          confirmLabel={t.prompts.remove}
          cancelLabel={t.common.cancel}
          destructive
          onConfirm={() => {
            listAction("deleting prompt", () => deletePrompt(deleting.id));
            setDeleting(undefined);
          }}
          onCancel={() => {
            setDeleting(undefined);
          }}
        />
      ) : undefined}
    </>
  );
}
