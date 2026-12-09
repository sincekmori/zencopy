// What the prompts tab's two forms hold while they are open: a prompt being
// made, edited or read, and a rule being made or edited.

import type { Messages } from "@/lib/messages/types.ts";
import type { PromptInfo, RoutableKind, Rule, WhenCondition } from "@/lib/prompts.ts";

/** What each kind of copy is called, in the user's language. */
export function kindLabels(t: Messages): Record<RoutableKind, string> {
  return {
    text: t.rules.kindText,
    image: t.rules.kindImage,
    files: t.rules.kindFiles,
  };
}

/** What the prompt form shows. `id` present = an existing prompt; absent =
 *  a new one, for the prompt folder at `folder` (the user's own where none
 *  is chosen). `locked` = one opened to read (`PromptInfo`'s `fixed`): a
 *  pre-installed prompt, immutable, but worth reading — they double as
 *  examples — or one of a repository's copy. */
export interface PromptDraft {
  id?: string;
  folder?: string;
  label: string;
  instructions: string;
  prompt: string;
  role: string;
  locked?: boolean;
}

export const NEW_PROMPT: PromptDraft = {
  label: "",
  instructions: "",
  prompt: "{{ text }}",
  role: "",
};

/** The form for `prompt`: to edit it, or — one that is fixed — to read. */
export function draftOfPrompt(prompt: PromptInfo): PromptDraft {
  return {
    id: prompt.id,
    label: prompt.label,
    instructions: prompt.instructions,
    prompt: prompt.prompt,
    role: prompt.role ?? "",
    locked: prompt.fixed,
  };
}

/** What the rule form shows — all fields as text, so typing is
 *  unconstrained. `folder` is the prompt folder the rule is of (the user's
 *  own where none is chosen); `was` present = the rule being edited, as it
 *  was listed, which is what its folder's file knows it by; absent = a new
 *  one. */
export interface RuleDraft {
  folder?: string;
  was?: Rule;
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

export const NEW_RULE: RuleDraft = {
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

/** The form that edits `rule`, a rule of the prompt folder at `folder`. */
export function draftOfRule(folder: string, rule: Rule): RuleDraft {
  const { when } = rule;
  return {
    folder,
    was: rule,
    kind: when.kind ?? "",
    appName: when.app_name ?? "",
    execName: when.exec_name ?? "",
    windowTitle: when.window_title ?? "",
    url: when.url ?? "",
    fileName: when.file_name ?? "",
    minChars: when.min_chars?.toString() ?? "",
    maxChars: when.max_chars?.toString() ?? "",
    prompt: rule.prompt,
  };
}

/** The condition the rule form holds: a field left empty is no condition. */
export function whenOfDraft(draft: RuleDraft): WhenCondition {
  const when: WhenCondition = {};
  if (draft.kind) {
    when.kind = draft.kind;
  }
  if (draft.appName.trim()) {
    when.app_name = draft.appName.trim();
  }
  if (draft.execName.trim()) {
    when.exec_name = draft.execName.trim();
  }
  if (draft.windowTitle.trim()) {
    when.window_title = draft.windowTitle.trim();
  }
  if (draft.url.trim()) {
    when.url = draft.url.trim();
  }
  if (draft.fileName.trim()) {
    when.file_name = draft.fileName.trim();
  }
  if (draft.minChars.trim() !== "") {
    when.min_chars = Number(draft.minChars);
  }
  if (draft.maxChars.trim() !== "") {
    when.max_chars = Number(draft.maxChars);
  }
  return when;
}
