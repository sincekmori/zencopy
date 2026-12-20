import { useState } from "react";
import { FolderField } from "@/components/folder-field.tsx";
import { PromptOptions } from "@/components/prompt-options.tsx";
import { FormActions, FormDialog } from "@/components/ui/dialog.tsx";
import { FIELD } from "@/components/ui/field.ts";
import { Labelled } from "@/components/ui/labelled.tsx";
import { Select } from "@/components/ui/select.tsx";
import { useT } from "@/lib/i18n.tsx";
import { integerText } from "@/lib/number-text.ts";
import { kindLabels, type RuleDraft, whenOfDraft } from "@/lib/prompt-forms.ts";
import {
  addRule,
  changeRule,
  EditableRuleSchema,
  type PromptFolder,
  type PromptInfo,
  ROUTABLE_KINDS,
} from "@/lib/prompts.ts";
import { useAttempt } from "@/lib/use-attempt.ts";

/** One of the form's wildcard fields: a pattern a text of the copy is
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
    <Labelled label={label}>
      <input
        className={FIELD}
        dir="ltr"
        placeholder={placeholder}
        value={value}
        onChange={(event) => {
          onChange(event.target.value);
        }}
      />
    </Labelled>
  );
}

/** The form a rule is made or edited in. It is there while it is open, and
 *  holds what is typed into it until then. What it saves is one rule's worth
 *  of change to the folder's file as that is right now — the folder may be
 *  somebody's who shares it — so a failure (a folder that may only be read,
 *  a rule its owner has changed since) is said here, over everything typed,
 *  and nothing is lost. `own` is where the user's own folder is, which a new
 *  rule goes into unless another is chosen. */
export function RuleEditor({
  initial,
  prompts,
  folders,
  own,
  onSaved,
  onClose,
}: {
  initial: RuleDraft;
  prompts: PromptInfo[];
  folders: PromptFolder[];
  own: string | undefined;
  onSaved: () => void;
  onClose: () => void;
}): React.JSX.Element {
  const t = useT();
  const kinds = kindLabels(t);
  const [rule, setRule] = useState(initial);
  const { busy, error, setError, attempt } = useAttempt();
  // The prompt folder the rule is of.
  const dir = rule.folder ?? own;

  const save = (): void => {
    if (dir === undefined) {
      return;
    }
    // The schema owns validity (a target prompt, at least one condition,
    // coherent bounds); its sentinel messages map to i18n sentences here.
    const checked = EditableRuleSchema.safeParse({ when: whenOfDraft(rule), prompt: rule.prompt });
    if (!checked.success) {
      const sentinel = checked.error.issues[0]?.message;
      setError(sentinel === "bounds-order" ? t.rules.needsValidBounds : t.rules.needsCondition);
      return;
    }
    const { was } = rule;
    const now = checked.data;
    attempt(
      "saving a rule",
      () => (was === undefined ? addRule(dir, now) : changeRule(dir, was, now)),
      onSaved,
    );
  };

  return (
    <FormDialog
      open
      title={rule.was === undefined ? t.rules.addRule : t.rules.edit}
      onClose={onClose}
    >
      {/* One field per row — app names, window titles, and URLs get long.
          Only the two character bounds share a row. */}
      <div className="flex flex-col gap-3">
        {/* A new rule goes into a prompt folder, and runs a prompt of that
            folder: another folder, another choice of prompts. */}
        {rule.was === undefined ? (
          <FolderField
            folders={folders}
            value={dir ?? ""}
            onChange={(folder) => {
              setRule({ ...rule, folder, prompt: "" });
            }}
          />
        ) : undefined}
        <Labelled label={t.rules.fieldKind}>
          <Select
            value={rule.kind}
            onChange={(event) => {
              setRule({ ...rule, kind: event.target.value });
            }}
          >
            <option value="">{t.rules.anyKind}</option>
            {/* A rule carrying a kind we no longer know stays listed by its
                raw value, so the state is visible instead of silently showing
                as blank (same convention as the assignment list). */}
            {rule.kind && !(ROUTABLE_KINDS as readonly string[]).includes(rule.kind) ? (
              <option value={rule.kind}>{rule.kind}</option>
            ) : undefined}
            {ROUTABLE_KINDS.map((kind) => (
              <option key={kind} value={kind}>
                {kinds[kind]}
              </option>
            ))}
          </Select>
        </Labelled>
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
        {/* File-copy rules: every copied file's name must match, so a PDF
            prompt never fires on a mixed selection. Matching is
            case-insensitive — `*.pdf` catches `Scan.PDF`. */}
        <PatternField
          label={t.rules.fieldFile}
          placeholder="*.pdf"
          value={rule.fileName}
          onChange={(fileName) => {
            setRule({ ...rule, fileName });
          }}
        />
        {/* Text inputs, not type="number" (its spinner renders as a squashed
            artifact in the webview) — non-digits are stripped as you type, so
            the field can never hold an invalid value. */}
        <div className="grid grid-cols-2 gap-3">
          <Labelled label={t.rules.fieldMinChars}>
            <input
              className={FIELD}
              inputMode="numeric"
              value={rule.minChars}
              onChange={(event) => {
                setRule({ ...rule, minChars: integerText(event.target.value) });
              }}
            />
          </Labelled>
          <Labelled label={t.rules.fieldMaxChars}>
            <input
              className={FIELD}
              inputMode="numeric"
              value={rule.maxChars}
              onChange={(event) => {
                setRule({ ...rule, maxChars: integerText(event.target.value) });
              }}
            />
          </Labelled>
        </div>
        <Labelled label={t.rules.rulePrompt}>
          <Select
            value={rule.prompt}
            onChange={(event) => {
              setRule({ ...rule, prompt: event.target.value });
            }}
          >
            <option value="">—</option>
            {/* A rule runs a prompt of its own prompt folder, or a
                pre-installed one, and names it as its file does. */}
            <PromptOptions
              prompts={prompts.filter((prompt) => prompt.dir === null || prompt.dir === dir)}
              value={rule.prompt}
              by="path"
            />
          </Select>
        </Labelled>
      </div>
      <span className="text-[11px] text-muted-foreground/80">{t.rules.wildcardHint}</span>
      <FormActions
        submit={t.common.save}
        cancel={t.common.cancel}
        disabled={rule.prompt === ""}
        busy={busy}
        error={error}
        onSubmit={save}
        onCancel={onClose}
      />
    </FormDialog>
  );
}
