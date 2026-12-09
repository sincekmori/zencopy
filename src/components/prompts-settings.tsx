import {
  Check,
  Download,
  Eye,
  ExternalLink,
  FolderGit2,
  FolderOpen,
  FolderPlus,
  LoaderCircle,
  Pencil,
  Plus,
  RefreshCw,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { MoveArrows } from "@/components/move-arrows.tsx";
import { ProblemNote } from "@/components/problem-note.tsx";
import { PromptEditor } from "@/components/prompt-editor.tsx";
import { PromptImport } from "@/components/prompt-import.tsx";
import { PromptOptions } from "@/components/prompt-options.tsx";
import { QuickPromptsSettings } from "@/components/quick-prompts-settings.tsx";
import { RepositoryAdd } from "@/components/repository-add.tsx";
import { RuleEditor } from "@/components/rule-editor.tsx";
import { Button } from "@/components/ui/button.tsx";
import { ConfirmDialog } from "@/components/ui/alert-dialog.tsx";
import { screenshotScenario } from "@/lib/screenshot.ts";
import {
  PROMPT_EDITOR_SCENARIO,
  PROMPT_IMPORT_SCENARIO,
  RULE_EDITOR_SCENARIO,
} from "@/lib/screenshot-scenarios.ts";
import { Select } from "@/components/ui/select.tsx";
import { Switch } from "@/components/ui/switch.tsx";
import { TextLink } from "@/components/ui/text-link.tsx";
import {
  addPromptFolder,
  changeRule,
  deletePrompt,
  exportPromptFile,
  type FolderRoot,
  type ListedRule,
  loadPromptsTab,
  makePromptFolderAt,
  movePromptFolder,
  moveRule,
  openPromptFolder,
  type PromptFolder,
  type PromptInfo,
  promptMissing,
  PROMPTS_CHANGED,
  promptsByFolder,
  type PromptsTab,
  removePromptFolder,
  ROUTABLE_KINDS,
  type RoutableKind,
  setKindPrompt,
  setRuleOn,
  updatePromptRepository,
  type WhenCondition,
} from "@/lib/prompts.ts";
import { usePromptLabel, useLocale, useT } from "@/lib/i18n.tsx";
import { createLogger } from "@/lib/log.ts";
import { failure } from "@/lib/prompt-failure.ts";
import {
  draftOfPrompt,
  draftOfRule,
  kindLabels,
  NEW_PROMPT,
  NEW_RULE,
  type PromptDraft,
  type RuleDraft,
} from "@/lib/prompt-forms.ts";
import { TRIGGER_KEYS } from "@/lib/platform.ts";
import { cn } from "@/lib/utils.ts";
import { openSite } from "@/lib/site.ts";
import { useTauriEvent, useWindowFocus, useWindowOpen } from "@/lib/use-tauri-event.ts";

const log = createLogger("prompts-settings");

/** Everything the tab lists, of one moment — or nothing, with a log line,
 *  when the command fails. */
async function loadLists(): Promise<PromptsTab | undefined> {
  try {
    return await loadPromptsTab();
  } catch (error) {
    log.error("listing prompts failed", error);
    return undefined;
  }
}

/** `lists` with the rules of the prompt folder at `dir` as `rules`: what
 *  the list shows at once, before the folders have been read again. */
function withRules(lists: PromptsTab, dir: string, rules: ListedRule[]): PromptsTab {
  return {
    ...lists,
    roots: lists.roots.map((root) => ({
      ...root,
      folders: root.folders.map((folder) => (folder.dir === dir ? { ...folder, rules } : folder)),
    })),
  };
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

/** What a folder prompt folders are looked for in says of itself when there
 *  is something to say: that it is still being read (nothing can be said of
 *  it yet), that it is not there right now, that it is no prompt folder —
 *  which it was when it was added, so that is a thing gone wrong — that its
 *  files cannot be read right now, or that it holds no prompt. */
function FolderNote({ state }: { state: FolderRoot["state"] }): React.ReactNode {
  const t = useT();
  switch (state) {
    case "reading": {
      return <LoaderCircle className="size-3.5 animate-spin" />;
    }
    case "away": {
      return t.prompts.folderMissing;
    }
    case "plain": {
      return <ProblemNote>{t.prompts.folderPlain}</ProblemNote>;
    }
    case "unread": {
      return t.prompts.folderUnread;
    }
    case "ready": {
      return t.prompts.folderEmpty;
    }
    default: {
      state satisfies never;
      return undefined;
    }
  }
}

/** The files of a prompt folder that set out to be prompts and do not read
 *  as one, said under the folder's prompts; each file's reason is there to
 *  hover for, reading on from the file's name as Rust words it. */
function BrokenFiles({ folder }: { folder: PromptFolder }): React.JSX.Element | undefined {
  const t = useT();
  if (folder.broken.length === 0) {
    return undefined;
  }
  return (
    <ProblemNote title={folder.broken.map(({ file, reason }) => `${file} ${reason}`).join("\n")}>
      {t.prompts.brokenFiles(folder.broken.map(({ file }) => file).join(", "))}
    </ProblemNote>
  );
}

/** The prompts of one prompt folder, in a list — under the folder's name,
 *  unless the list is headed by it already — and, under them, the files of
 *  the folder that do not read as the prompts they set out to be. */
function PromptGroup({
  name,
  folder,
  children,
}: {
  name: string | undefined;
  folder: PromptFolder;
  children: React.ReactNode;
}): React.JSX.Element {
  return (
    <>
      {name === undefined ? undefined : (
        <p className="border-be bg-muted/30 px-3 py-1.5 text-[11px] font-medium text-muted-foreground">
          {name}
        </p>
      )}
      <ul className="flex flex-col divide-y">{children}</ul>
      {folder.broken.length > 0 ? (
        <div className="border-bs px-3 py-2">
          <BrokenFiles folder={folder} />
        </div>
      ) : undefined}
    </>
  );
}

export function PromptsSettings(): React.JSX.Element {
  const t = useT();
  const locale = useLocale();
  const promptLabel = usePromptLabel();
  // What the tab lists — the prompts, the prompt each kind of copy runs, and
  // the folders with their rules — as one answer of one moment; nothing
  // until the first has come.
  const [lists, setLists] = useState<PromptsTab | undefined>(undefined);
  // The prompt being made, edited or read, the rule being made or edited,
  // and whether the import box is open. Screenshot scenarios (dev-only, see
  // src/lib/screenshot.ts) start with the matching dialog already open, so
  // the harness shoots without clicking; the DEV check is a build-time
  // constant, so none of this ships.
  const [editing, setEditing] = useState<PromptDraft | undefined>(() =>
    import.meta.env.DEV && screenshotScenario() === PROMPT_EDITOR_SCENARIO
      ? { ...NEW_PROMPT }
      : undefined,
  );
  const [ruleEditing, setRuleEditing] = useState<RuleDraft | undefined>(() =>
    import.meta.env.DEV && screenshotScenario() === RULE_EDITOR_SCENARIO
      ? { ...NEW_RULE }
      : undefined,
  );
  const [importOpen, setImportOpen] = useState(
    () => import.meta.env.DEV && screenshotScenario() === PROMPT_IMPORT_SCENARIO,
  );
  // How what a list's button did failed, if it did: one for the prompts and
  // their folders, one for the rules, each said under its own lists.
  const [listError, setListError] = useState<string | undefined>(undefined);
  const [rulesError, setRulesError] = useState<string | undefined>(undefined);
  // Which prompt was just exported (transient check mark).
  const [exportedId, setExportedId] = useState<string | undefined>(undefined);
  // One folder picker at a time: where the system does not hold the window
  // still behind its dialog, the button is what keeps a second from opening.
  const [pickingFolder, setPickingFolder] = useState(false);
  // Whether the box a repository is added in is open, and which repository's
  // copy is being brought up to date: its row's button turns meanwhile.
  const [repositoryOpen, setRepositoryOpen] = useState(false);
  const [updating, setUpdating] = useState<string | undefined>(undefined);
  // A picked folder that is no prompt folder yet, while the user is asked
  // whether to make it one: its path.
  const [makingFolder, setMakingFolder] = useState<string | undefined>(undefined);
  // Deleting a prompt destroys an authored .md with no undo — ask first.
  const [deleting, setDeleting] = useState<PromptInfo | undefined>(undefined);

  // Counts the reloads, so an answer a later reload has overtaken is dropped:
  // the command reads the folders off the main thread, and two answers may
  // come back in either order.
  const reloads = useRef(0);
  // useCallback deliberately: reload is a useEffect dependency below, and
  // has to be one function even if the compiler bails on this component.
  const reload = useCallback((): void => {
    reloads.current += 1;
    const asked = reloads.current;
    void (async () => {
      const loaded = await loadLists();
      if (loaded !== undefined && reloads.current === asked) {
        setLists(loaded);
      }
    })();
  }, []);

  // Load when the window comes on screen, and again when it regains focus —
  // so prompts the user edits as files on disk, and what an added folder's
  // owner changed, show up without reopening the window. A window nobody is
  // looking at — it is there from startup, hidden — lists nothing.
  const open = useWindowOpen();
  useEffect(() => {
    if (open) {
      reload();
    }
  }, [open, reload]);
  useWindowFocus((focused) => {
    if (focused) {
      reload();
    }
  });
  // And when a folder that was slow to read has been read: the lists were
  // answered without it.
  useTauriEvent(PROMPTS_CHANGED, () => {
    if (open) {
      reload();
    }
  });

  // What the lists' buttons do: run it, show how it failed if it did —
  // `show` is where — and list anew: the list is what says it worked. The
  // old failure goes first: a folder picker can stay open a long while, and
  // `busy` hears while it does.
  const acting =
    (show: (failed: string | undefined) => void) =>
    (what: string, run: () => Promise<unknown>, busy?: (busy: boolean) => void): void => {
      show(undefined);
      busy?.(true);
      void (async () => {
        show(await failure(t, what, run));
        busy?.(false);
        reload();
      })();
    };
  // The buttons of the prompts and their folders, and those of the rules:
  // each says a failure under its own lists.
  const listAction = acting(setListError);
  const ruleAction = acting(setRulesError);

  // Export = save the prompt's .md into Downloads, browser-download style
  // (Rust reveals the file — that reveal is the real feedback; the transient
  // check here covers the case where the reveal is disabled or slow).
  const exportFile = (id: string): void => {
    void (async () => {
      const failed = await failure(t, "exporting prompt", () => exportPromptFile(id));
      setListError(failed);
      if (failed === undefined) {
        setExportedId(id);
        globalThis.setTimeout(() => {
          setExportedId((prev) => (prev === id ? undefined : prev));
        }, 1500);
      }
    })();
  };

  const changeKind = (kind: RoutableKind, id: string): void => {
    // Optimistic: the select reflects the choice instantly; reload confirms.
    setLists((prev) => {
      if (prev === undefined) {
        return prev;
      }
      const kinds = { ...prev.kinds };
      if (id === "") {
        delete kinds[kind];
      } else {
        kinds[kind] = id;
      }
      return { ...prev, kinds };
    });
    const assigned = id === "" ? undefined : id;
    ruleAction("updating rules", () => setKindPrompt(kind, assigned));
  };

  // A rule's switch is the user's own, kept in their settings: the folder's
  // file is not touched, so nobody else's copies change. Shown at once — the
  // switch is the one thing here whose outcome the window knows.
  const switchRule = (folder: PromptFolder, switched: ListedRule, on: boolean): void => {
    const rules = folder.rules.map((rule) => (rule === switched ? { ...rule, on } : rule));
    setLists((prev) => prev && withRules(prev, folder.dir, rules));
    ruleAction("switching a rule", () => setRuleOn(folder.dir, switched, on));
  };

  // The rules reference on zencopy.app, in the user's language.
  const openRulesDocs = (): void => {
    openSite(locale, "configuration/#rulesjson");
  };

  const prompts = lists?.prompts ?? [];
  const kinds = lists?.kinds ?? {};
  const roots = lists?.roots ?? [];
  const promptById = new Map(prompts.map((prompt) => [prompt.id, prompt]));
  const byFolder = promptsByFolder(prompts);
  // The user's own folder — which is a prompt folder itself, the one whose
  // prompts are listed with the pre-installed ones, under no name — and the
  // folders they added.
  const own = roots.find((root) => root.title === null);
  const added = roots.filter((root) => root.title !== null);
  // Every prompt folder, in the order their rules are looked at.
  const promptFolders = roots.flatMap((root) => root.folders);
  // The prompt folders a new prompt or rule can go into: all but those of a
  // repository's copy, which Rust says are not to be changed from here.
  const changeable = promptFolders.filter((folder) => !folder.fixed);
  // A folder's prompt folders that have something to list — prompts, or
  // files that do not read as one — each under its name, which the one a
  // list is headed by goes without: the folder itself.
  const groupsOf = (
    root: FolderRoot,
  ): { folder: PromptFolder; name: string | undefined; prompts: PromptInfo[] }[] =>
    root.folders
      .map((folder) => ({
        folder,
        name: folder.dir === root.path ? undefined : (folder.name ?? undefined),
        prompts: byFolder.named.get(folder.dir)?.prompts ?? [],
      }))
      .filter((group) => group.prompts.length > 0 || group.folder.broken.length > 0);

  const kindNames = kindLabels(t);

  // One row of the routing table. A kind whose prompt is not there — its
  // folder is away, or its file gone — runs nothing, and the row says so.
  const routeRow = (key: RoutableKind): React.JSX.Element => {
    const label = kindNames[key];
    const assigned = kinds[key] ?? "";
    return (
      <div key={key} className="flex flex-col gap-1.5">
        <label className="flex items-center justify-between gap-4">
          <span className="text-sm">{label}</span>
          <Select
            className="w-56"
            value={assigned}
            onChange={(event) => {
              changeKind(key, event.target.value);
            }}
          >
            <option value="">{t.rules.none}</option>
            <PromptOptions prompts={prompts} value={assigned} />
          </Select>
        </label>
        {promptMissing(prompts, assigned) ? (
          <ProblemNote>{t.prompts.missingPrompt}</ProblemNote>
        ) : undefined}
      </div>
    );
  };

  // A rule's conditions as compact chips; the numeric bounds read as ≥ / ≤,
  // which needs no translation.
  const ruleChips = (when: WhenCondition): { label?: string; value: string }[] => {
    const chips: { label?: string; value: string }[] = [];
    if (when.kind) {
      chips.push({
        value: (ROUTABLE_KINDS as readonly string[]).includes(when.kind)
          ? kindNames[when.kind as RoutableKind]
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
        {/* What is not to be changed from here is still worth reading:
            the built-ins double as examples, and a repository's prompts are
            changed in the repository. Any other prompt is a file, to edit
            and to delete — in a folder that may only be read, the attempt
            says so. */}
        {prompt.fixed ? (
          <IconAction
            label={t.prompts.view}
            onClick={() => {
              setEditing(draftOfPrompt(prompt));
            }}
          >
            <Eye className="size-3.5" />
          </IconAction>
        ) : (
          <>
            <IconAction
              label={t.prompts.edit}
              onClick={() => {
                setEditing(draftOfPrompt(prompt));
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
        )}
      </span>
    </li>
  );

  // A rule as one line: its conditions as chips, and the prompt it runs — by
  // its label, or as the rule names it when it is not there. Whose the
  // prompt is goes without saying: a rule runs a prompt of its own prompt
  // folder, or a pre-installed one. A rule that is off is there to read, and
  // looks it.
  const ruleSummary = (entry: ListedRule): React.JSX.Element => {
    const target = entry.id === null ? undefined : promptById.get(entry.id);
    return (
      <span
        className={cn(
          "flex min-w-0 flex-1 flex-wrap items-center gap-1.5 text-xs",
          !entry.on && "opacity-50",
        )}
      >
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
          {target ? promptLabel(target.id, target.label) : entry.prompt}
        </span>
      </span>
    );
  };

  // The rules of one prompt folder, in the order a copy is looked at by
  // them: each to move, to switch, to edit and to remove. What a button asks
  // for is one rule's worth of change to the folder's file as it is by then,
  // which Rust makes; the list shows it when the folders have been read
  // again. The rules of a repository's copy are the repository's: the
  // switch, which is the user's own, is all there is to them here.
  const ruleList = (folder: PromptFolder): React.JSX.Element => (
    <ul className="flex flex-col divide-y rounded-lg border">
      {folder.rules.map((entry, index) => (
        // Order is priority, so position is the only stable identity a rule
        // has on screen — the index key is correct here, not a fallback.
        // eslint-disable-next-line react/no-array-index-key
        <li key={index} className="flex flex-col gap-1.5 px-3 py-2">
          <div className="flex items-center gap-2">
            {folder.fixed ? undefined : (
              <MoveArrows
                first={index === 0}
                last={index === folder.rules.length - 1}
                onMove={(delta) => {
                  ruleAction("moving a rule", () => moveRule(folder.dir, entry, delta < 0));
                }}
              />
            )}
            {ruleSummary(entry)}
            <span className="ms-auto flex shrink-0 items-center gap-0.5 text-muted-foreground">
              <Switch
                className="me-1.5"
                checked={entry.on}
                onCheckedChange={(on) => {
                  switchRule(folder, entry, on);
                }}
                aria-label={t.rules.enabled}
                title={t.rules.enabled}
              />
              {folder.fixed ? undefined : (
                <>
                  <IconAction
                    label={t.prompts.edit}
                    onClick={() => {
                      setRuleEditing(draftOfRule(folder.dir, entry));
                    }}
                  >
                    <Pencil className="size-3.5" />
                  </IconAction>
                  <IconAction
                    label={t.prompts.remove}
                    onClick={() => {
                      ruleAction("removing a rule", () => changeRule(folder.dir, entry));
                    }}
                  >
                    <Trash2 className="size-3.5" />
                  </IconAction>
                </>
              )}
            </span>
          </div>
          {/* A rule that is off asks for nothing, so it has nothing to miss. */}
          {entry.on && entry.id === null ? (
            <ProblemNote>{t.prompts.missingPrompt}</ProblemNote>
          ) : undefined}
        </li>
      ))}
    </ul>
  );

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
                setListError(undefined);
                setEditing({ ...NEW_PROMPT });
              }}
            >
              <Plus className="size-3.5" />
              {t.prompts.add}
            </Button>
          </div>
        </div>

        <ul className="flex flex-col divide-y rounded-lg border">
          {byFolder.plain.map((prompt) => promptRow(prompt))}
        </ul>
        {/* What the user's own folder has to say of itself, besides its
            prompts above, and the prompt folders inside it, each under its
            name. It is a prompt folder like any other: where it does not
            read as one, it says so like any other. */}
        {own === undefined ? undefined : (
          <>
            {own.state === "ready" || own.state === "reading" ? undefined : (
              <div className="text-xs text-muted-foreground">
                <FolderNote state={own.state} />
              </div>
            )}
            {groupsOf(own).map((group) =>
              group.name === undefined ? (
                <BrokenFiles key={group.folder.dir} folder={group.folder} />
              ) : (
                <div key={group.folder.dir} className="overflow-hidden rounded-lg border">
                  <PromptGroup name={group.name} folder={group.folder}>
                    {group.prompts.map((prompt) => promptRow(prompt))}
                  </PromptGroup>
                </div>
              ),
            )}
          </>
        )}

        {/* The folders the user added, under their own prompts: what each
            brings, to use and — where its owner lets them — to change. Their
            order is the user's to arrange: it is the order their rules are
            looked at, so the arrows show once there are two. */}
        {/* Two buttons leave the hint a few words a line in a window as
            narrow as this one is made, so they go under it where it would
            come to that. */}
        <div className="mbs-1 flex flex-wrap items-center gap-x-4 gap-y-3 border-bs pbs-4">
          <div className="min-w-64 flex-1">
            <h3 className="text-sm font-medium">{t.prompts.foldersTitle}</h3>
            <p className="mbs-1 text-xs text-muted-foreground">
              {t.prompts.foldersHint}{" "}
              {own === undefined ? undefined : (
                <TextLink
                  onClick={() => {
                    listAction("opening the user's prompt folder", () =>
                      openPromptFolder(own.path),
                    );
                  }}
                >
                  {t.prompts.openOwnFolder}
                  <FolderOpen className="size-3" />
                </TextLink>
              )}
            </p>
          </div>
          <div className="ms-auto flex shrink-0 items-center gap-2">
            <Button
              size="sm"
              variant="outline"
              onClick={() => {
                setListError(undefined);
                setRepositoryOpen(true);
              }}
            >
              <FolderGit2 className="size-3.5" />
              {t.prompts.addRepository}
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={pickingFolder}
              onClick={() => {
                // Rust owns the picker; cancelling it is no failure, and a
                // folder that is no prompt folder yet comes back to be asked
                // about.
                listAction(
                  "adding a prompt folder",
                  async () => {
                    setMakingFolder((await addPromptFolder()) ?? undefined);
                  },
                  setPickingFolder,
                );
              }}
            >
              <FolderPlus className="size-3.5" />
              {t.prompts.addFolder}
            </Button>
          </div>
        </div>
        {added.map((root, index) => {
          const groups = groupsOf(root);
          // Where it is — a repository by its host and path, not by where
          // its copy lies.
          const where = root.repository ?? root.path;
          return (
            <div key={root.path} className="overflow-hidden rounded-lg border">
              <div className="flex items-center gap-2 border-be bg-muted/30 px-3 py-2">
                {added.length > 1 ? (
                  <MoveArrows
                    first={index === 0}
                    last={index === added.length - 1}
                    onMove={(delta) => {
                      listAction("moving a prompt folder", () =>
                        movePromptFolder(root.path, delta < 0),
                      );
                    }}
                  />
                ) : undefined}
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate text-sm font-medium">{root.title}</span>
                  {/* A path reads left to right in every language, and so
                      does an address. */}
                  <span
                    dir="ltr"
                    title={where}
                    className="truncate text-start text-[11px] text-muted-foreground"
                  >
                    {where}
                  </span>
                </span>
                <span className="flex shrink-0 items-center gap-0.5 text-muted-foreground">
                  {/* A folder is opened, to see and to change its files; a
                      repository's copy is brought up to date — now, besides
                      the once a day it is anyway. */}
                  {root.repository === null ? (
                    <IconAction
                      label={t.prompts.openFolder}
                      disabled={root.state === "away"}
                      onClick={() => {
                        listAction("opening a prompt folder", () => openPromptFolder(root.path));
                      }}
                    >
                      <FolderOpen className="size-3.5" />
                    </IconAction>
                  ) : (
                    <IconAction
                      label={t.prompts.updateRepository}
                      disabled={updating !== undefined}
                      onClick={() => {
                        listAction(
                          "updating a prompt repository",
                          () => updatePromptRepository(root.path),
                          (busy) => {
                            setUpdating(busy ? root.path : undefined);
                          },
                        );
                      }}
                    >
                      {updating === root.path ? (
                        <LoaderCircle className="size-3.5 animate-spin" />
                      ) : (
                        <RefreshCw className="size-3.5" />
                      )}
                    </IconAction>
                  )}
                  {/* No question asked first: a folder stays as it is, a
                      repository's copy is the app's to make again, and adding
                      either again brings everything back. */}
                  <IconAction
                    label={t.prompts.removeFolder}
                    onClick={() => {
                      listAction("removing a prompt folder", () => removePromptFolder(root.path));
                    }}
                  >
                    <X className="size-3.5" />
                  </IconAction>
                </span>
              </div>
              {/* A copy that could not be brought up to date says so — after
                  the daily update and after the button alike; git's reason
                  is there to hover for. */}
              {root.stale === null ? undefined : (
                <div className="border-be px-3 py-2">
                  <ProblemNote title={root.stale}>{t.prompts.repositoryStale}</ProblemNote>
                </div>
              )}
              {groups.length > 0 ? (
                groups.map((group) => (
                  <PromptGroup key={group.folder.dir} name={group.name} folder={group.folder}>
                    {group.prompts.map((prompt) => promptRow(prompt))}
                  </PromptGroup>
                ))
              ) : (
                <div className="px-3 py-2 text-xs text-muted-foreground">
                  <FolderNote state={root.state} />
                </div>
              )}
            </div>
          );
        })}

        {listError ? <p className="text-xs text-destructive">{listError}</p> : undefined}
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
            <h3 className="text-sm font-medium">{t.rules.rulesTitle}</h3>
            <p className="mbs-1 text-xs text-muted-foreground">
              {t.rules.rulesHint}{" "}
              <TextLink onClick={openRulesDocs}>
                {t.rules.rulesDocs}
                <ExternalLink className="size-3" />
              </TextLink>
            </p>
          </div>
          <Button
            size="sm"
            variant="outline"
            className="shrink-0"
            onClick={() => {
              setRulesError(undefined);
              setRuleEditing({ ...NEW_RULE });
            }}
          >
            <Plus className="size-3.5" />
            {t.rules.addRule}
          </Button>
        </div>

        {/* Every prompt folder's rules, in the order a copy is looked at by
            them: the user's own folder first, then each other one under its
            name. A folder whose zencopy.json does not read has none to look
            at, and says so — the reason is there to hover for, reading on
            from the file's name as Rust words it. */}
        {promptFolders
          .filter((folder) => folder.rules.length > 0 || folder.problem !== null)
          .map((folder) => (
            <div key={folder.dir} className="flex flex-col gap-2">
              {folder.name === null ? undefined : (
                <p className="text-xs text-muted-foreground">{t.rules.folderRules(folder.name)}</p>
              )}
              {folder.problem === null ? undefined : (
                <ProblemNote title={`zencopy.json ${folder.problem}`}>
                  {t.prompts.rulesUnread}
                </ProblemNote>
              )}
              {folder.rules.length > 0 ? ruleList(folder) : undefined}
            </div>
          ))}

        {rulesError ? <p className="text-xs text-destructive">{rulesError}</p> : undefined}
      </section>

      <RepositoryAdd
        open={repositoryOpen}
        onClose={() => {
          setRepositoryOpen(false);
        }}
        onAdded={() => {
          setRepositoryOpen(false);
          reload();
        }}
      />
      <PromptImport
        open={importOpen}
        onClose={() => {
          setImportOpen(false);
        }}
        onImported={() => {
          setImportOpen(false);
          reload();
        }}
      />
      {editing === undefined ? undefined : (
        <PromptEditor
          initial={editing}
          prompts={prompts}
          folders={changeable}
          own={own?.path}
          onSaved={() => {
            setEditing(undefined);
            reload();
          }}
          onClose={() => {
            setEditing(undefined);
          }}
        />
      )}
      {ruleEditing === undefined ? undefined : (
        <RuleEditor
          initial={ruleEditing}
          prompts={prompts}
          folders={changeable}
          own={own?.path}
          onSaved={() => {
            setRuleEditing(undefined);
            reload();
          }}
          onClose={() => {
            setRuleEditing(undefined);
          }}
        />
      )}
      {makingFolder === undefined ? undefined : (
        <ConfirmDialog
          open
          title={t.prompts.addFolder}
          description={t.prompts.makeFolderQuestion(makingFolder)}
          confirmLabel={t.prompts.makeFolder}
          cancelLabel={t.common.cancel}
          onConfirm={() => {
            listAction("making a prompt folder", () => makePromptFolderAt(makingFolder));
            setMakingFolder(undefined);
          }}
          onCancel={() => {
            setMakingFolder(undefined);
          }}
        />
      )}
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
