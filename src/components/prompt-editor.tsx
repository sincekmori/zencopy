import { ExternalLink, LoaderCircle, Sparkles } from "lucide-react";
import { useState } from "react";
import { FolderField } from "@/components/folder-field.tsx";
import { Button } from "@/components/ui/button.tsx";
import { FormActions, FormDialog } from "@/components/ui/dialog.tsx";
import { FIELD } from "@/components/ui/field.ts";
import { Labelled } from "@/components/ui/labelled.tsx";
import { TextLink } from "@/components/ui/text-link.tsx";
import { directionOf } from "@/lib/direction-of.ts";
import { useLocale, usePromptLabel, useT } from "@/lib/i18n.tsx";
import { draftInstruction, INVALID_CONFIG, NOT_CONFIGURED } from "@/lib/llm.ts";
import { createLogger, errorMessage } from "@/lib/log.ts";
import type { PromptDraft } from "@/lib/prompt-forms.ts";
import { type PromptFolder, type PromptInfo, savePrompt } from "@/lib/prompts.ts";
import { openSite } from "@/lib/site.ts";
import { useAttempt } from "@/lib/use-attempt.ts";
import { cn } from "@/lib/utils.ts";

const log = createLogger("prompt-editor");

/** The form a prompt is made or edited in — or, for one that cannot be
 *  changed, the sheet it is read on. It is there while it is open, and holds
 *  what is typed into it until then: closed, it is gone with all of it, and
 *  an answer that comes later (the AI draft takes seconds) has nowhere to
 *  go. `prompts` and `folders` are the tab's lists — a name is checked
 *  against the one, a new prompt's folder chosen from the other — and `own`
 *  is where the user's own folder is, which a new prompt goes into unless
 *  another is chosen. */
export function PromptEditor({
  initial,
  prompts,
  folders,
  own,
  onSaved,
  onClose,
}: {
  initial: PromptDraft;
  prompts: PromptInfo[];
  folders: PromptFolder[];
  own: string | undefined;
  onSaved: () => void;
  onClose: () => void;
}): React.JSX.Element {
  const t = useT();
  const locale = useLocale();
  const promptLabel = usePromptLabel();
  const [draft, setDraft] = useState(initial);
  const { busy, error: formError, setError: setFormError, attempt } = useAttempt();
  // The ✨ button: the configured model is rewriting the instruction field.
  const [drafting, setDrafting] = useState(false);

  // The template guide on zencopy.app, in the user's language: the
  // prompt-file section of the config-files page (its anchor is the same in
  // every locale).
  const openTemplateDocs = (): void => {
    openSite(locale, "recipes/#promptsmd");
  };

  // Turn whatever is in the instruction field (a rough "what I want", any
  // language) into a proper instruction, written by the user's own model —
  // no external chatbot, no copy-paste round trip. The result is editable,
  // and clicking again refines it further.
  const draftWithAi = (): void => {
    if (draft.instructions.trim() === "" || drafting) {
      return;
    }
    setFormError(undefined);
    setDrafting(true);
    void (async () => {
      try {
        const instructions = await draftInstruction(draft.instructions);
        setDraft((prev) => ({ ...prev, instructions }));
      } catch (error) {
        log.error("drafting an instruction failed", error);
        const reason = errorMessage(error);
        if (reason === NOT_CONFIGURED) {
          setFormError(t.ai.notConfigured);
        } else if (reason === INVALID_CONFIG) {
          setFormError(t.ai.invalidConfig);
        } else {
          setFormError(t.prompts.draftFailed);
        }
      }
      setDrafting(false);
    })();
  };

  const save = (): void => {
    setFormError(undefined);
    // In a list the label is the only identity users ever see, so it must be
    // unique among the prompts it is listed with: those of its own prompt
    // folder — and, for the user's own folder itself, the pre-installed ones,
    // which are listed with them. Rust enforces this against the stored
    // (English) labels; this extra pass also catches collisions with a
    // built-in's *localized* display name ("翻訳"), which only the frontend
    // can resolve. A prompt of another folder is no obstacle: it is listed
    // under its own folder's name.
    const existing = prompts.find((prompt) => prompt.id === draft.id);
    const dir = existing === undefined ? (draft.folder ?? own) : existing.dir;
    const named = folders.some((folder) => folder.dir === dir && folder.name !== null);
    const wanted = draft.label.trim().toLowerCase();
    const duplicate = prompts.some(
      (prompt) =>
        prompt.id !== draft.id &&
        (prompt.dir === null ? !named : prompt.dir === dir) &&
        promptLabel(prompt.id, prompt.label).trim().toLowerCase() === wanted,
    );
    if (wanted !== "" && duplicate) {
      setFormError(t.prompts.labelExists(draft.label.trim()));
      return;
    }
    const edited = {
      id: draft.id,
      folder: draft.id === undefined ? draft.folder : undefined,
      label: draft.label,
      instructions: draft.instructions,
      prompt: draft.prompt.trim() === "" ? "{{ text }}" : draft.prompt,
      role: draft.role.trim() === "" ? undefined : draft.role.trim(),
    };
    attempt("saving prompt", () => savePrompt(edited), onSaved);
  };

  // A prompt that cannot be changed gets a viewer, not a disabled editor —
  // nothing on this surface should look like it accepts input. Its title is
  // the prompt's own name.
  if (draft.locked) {
    return (
      <FormDialog open title={promptLabel(draft.id ?? "", draft.label)} onClose={onClose}>
        <Labelled as="div" label={t.prompts.instruction}>
          <pre
            dir={directionOf(draft.instructions)}
            className="overflow-x-auto rounded-md bg-muted/50 p-3 font-mono text-xs leading-relaxed whitespace-pre-wrap"
          >
            {draft.instructions}
          </pre>
        </Labelled>
        <Labelled as="div" label={t.prompts.template}>
          <pre
            dir={directionOf(draft.prompt)}
            className="overflow-x-auto rounded-md bg-muted/50 p-3 font-mono text-xs leading-relaxed whitespace-pre-wrap"
          >
            {draft.prompt}
          </pre>
        </Labelled>
        {draft.role ? (
          <Labelled as="div" label={t.prompts.roleLabel}>
            <p className="text-sm">{draft.role}</p>
          </Labelled>
        ) : undefined}
        <TextLink
          className="self-start text-[11px] text-muted-foreground"
          onClick={openTemplateDocs}
        >
          {t.prompts.templateDocs}
          <ExternalLink className="size-3" />
        </TextLink>
        <div>
          <Button size="sm" variant="ghost" onClick={onClose}>
            {t.popup.close}
          </Button>
        </div>
      </FormDialog>
    );
  }

  return (
    <FormDialog
      open
      title={draft.id === undefined ? t.prompts.add : t.prompts.edit}
      onClose={onClose}
    >
      {/* A new prompt goes into a prompt folder, which is the user's to say;
          one that is there stays where its file is. */}
      {draft.id === undefined ? (
        <FolderField
          folders={folders}
          value={draft.folder ?? own ?? ""}
          onChange={(folder) => {
            setDraft({ ...draft, folder });
          }}
        />
      ) : undefined}
      <Labelled label={t.prompts.name}>
        <input
          className={FIELD}
          dir={directionOf(draft.label)}
          value={draft.label}
          onChange={(event) => {
            setDraft({ ...draft, label: event.target.value });
          }}
        />
      </Labelled>
      <Labelled label={t.prompts.instruction}>
        <textarea
          dir={directionOf(draft.instructions)}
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
      </Labelled>
      <details>
        <summary className="cursor-pointer text-xs text-muted-foreground select-none">
          {t.prompts.advanced}
        </summary>
        <div className="mbs-3 flex flex-col gap-3">
          <Labelled label={t.prompts.template}>
            <textarea
              dir={directionOf(draft.prompt)}
              className={cn(FIELD, "h-32 resize-none font-mono text-xs leading-relaxed")}
              spellCheck={false}
              value={draft.prompt}
              onChange={(event) => {
                setDraft({ ...draft, prompt: event.target.value });
              }}
            />
            <span className="text-[11px] text-muted-foreground/80">{t.prompts.templateHint}</span>
            <TextLink
              className="self-start text-[11px] text-muted-foreground"
              onClick={openTemplateDocs}
            >
              {t.prompts.templateDocs}
              <ExternalLink className="size-3" />
            </TextLink>
          </Labelled>
          <Labelled label={t.prompts.roleLabel}>
            <input
              className={FIELD}
              placeholder="default"
              value={draft.role}
              onChange={(event) => {
                setDraft({ ...draft, role: event.target.value });
              }}
            />
          </Labelled>
        </div>
      </details>
      <FormActions
        submit={t.common.save}
        cancel={t.common.cancel}
        disabled={draft.label.trim() === ""}
        busy={busy}
        error={formError}
        onSubmit={save}
        onCancel={onClose}
      />
    </FormDialog>
  );
}
