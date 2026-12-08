// The prompts API, shared by the popup's switcher and the settings editor.
// Thin wrappers over the Rust commands; all file handling stays in Rust.
// Rules shapes follow the settings.ts convention: zod schemas are the
// single source of truth, the TS types are inferred from them.

import { invoke } from "@tauri-apps/api/core";
import * as z from "zod";
import { invokeChecked } from "@/lib/invoke.ts";

/** A prompt as listed by Rust (`list_prompts_ui`): the pre-installed ones,
 *  then the user's by label, then each added folder's by label.
 *  `instructions` is the system prompt and `prompt` the user prompt body
 *  (both Liquid templates); "builtin" ships with the app and is immutable,
 *  "custom" is a file of the user's own folder, and "shared" is a file of
 *  the added folder named in `folder`, which the app reads and never writes.
 *  `role` is the catalog role the prompt names — its frontmatter's, or a
 *  pre-installed prompt's own id — which the settings forms show and edit;
 *  `roles` is what a run of it tries, in order (see CapturePayload's field of
 *  the same name). */
const PromptInfoSchema = z.object({
  id: z.string(),
  label: z.string(),
  role: z.string().nullable(),
  roles: z.array(z.string()),
  instructions: z.string(),
  prompt: z.string(),
  origin: z.enum(["builtin", "custom", "shared"]),
  folder: z.string().nullable(),
});
export type PromptInfo = z.infer<typeof PromptInfoSchema>;

/** The pre-installed prompt that runs nothing by itself: the popup holds its
 *  first run until the user types what they want, and that message becomes
 *  the request (see the Custom handling in popup.tsx). Mirrors the id in Rust's
 *  DEFAULT_PROMPTS (pinned by a ts_mirror test there). */
export const CUSTOM_PROMPT_ID = "zencopy-custom";

const PromptInfosSchema = z.array(PromptInfoSchema);

/** The prompts by where they are listed: `plain` are the ones listed under
 *  no folder's name — the pre-installed and the user's own — and `shared`
 *  holds each added folder's under the folder's name. Every group keeps the
 *  order the prompts came in. */
export function promptsByFolder(prompts: PromptInfo[]): {
  plain: PromptInfo[];
  shared: Map<string, PromptInfo[]>;
} {
  const plain: PromptInfo[] = [];
  const shared = new Map<string, PromptInfo[]>();
  for (const prompt of prompts) {
    if (prompt.folder === null) {
      plain.push(prompt);
    } else {
      shared.set(prompt.folder, [...(shared.get(prompt.folder) ?? []), prompt]);
    }
  }
  return { plain, shared };
}

export function listPrompts(): Promise<PromptInfo[]> {
  return invokeChecked("list_prompts_ui", PromptInfosSchema);
}

/** Create a prompt in the user's folder, or update the one of theirs that
 *  `id` names; returns the id (a fresh one when omitted). A pre-installed
 *  prompt and a shared one cannot be targeted. */
export function savePrompt(input: {
  id?: string | undefined;
  label: string;
  instructions: string;
  prompt: string;
  role?: string | undefined;
}): Promise<string> {
  return invoke<string>("save_prompt", {
    id: input.id,
    label: input.label,
    instructions: input.instructions,
    prompt: input.prompt,
    role: input.role,
  });
}

/** Delete a custom prompt. */
export function deletePrompt(id: string): Promise<void> {
  return invoke("delete_prompt", { id });
}

/** Export the prompt as a .md file into Downloads (revealed in the file
 *  manager, browser-download style); resolves to the written path. */
export function exportPromptFile(id: string): Promise<string> {
  return invoke<string>("export_prompt_file", { id });
}

/** Install a shared prompt from its .md text; returns the id. */
export function importPrompt(text: string): Promise<string> {
  return invoke<string>("import_prompt", { text });
}

/** Pick a local .md file with the native dialog and install it as a prompt;
 *  resolves to the id, or null when the user cancels the picker. */
export function importPromptFromFile(): Promise<string | null> {
  return invoke<string | null>("import_prompt_from_file");
}

/** The capture kinds rules can assign (mirrors Rust's RULE_KINDS). */
export const ROUTABLE_KINDS = ["text", "image", "files"] as const;
export type RoutableKind = (typeof ROUTABLE_KINDS)[number];

/** An override's `when` condition: every present field must match (AND).
 *  String fields support `*` wildcards; names mirror the template variables.
 *  `file_name` matches every copied file's base name, case-insensitively
 *  (`*.pdf`), and only ever matches `files` captures. */
const WhenConditionSchema = z.object({
  kind: z.string().optional(),
  app_name: z.string().optional(),
  exec_name: z.string().optional(),
  window_title: z.string().optional(),
  url: z.string().optional(),
  file_name: z.string().optional(),
  min_chars: z.int().nonnegative().optional(),
  max_chars: z.int().nonnegative().optional(),
});
export type WhenCondition = z.infer<typeof WhenConditionSchema>;

/** A higher-priority rules rule: if `when` matches, `prompt` runs. */
const RulesOverrideSchema = z.object({
  when: WhenConditionSchema,
  prompt: z.string(),
});
export type RulesOverride = z.infer<typeof RulesOverrideSchema>;

/** What the rule editor may save, beyond a structurally valid override:
 *  a target prompt, at least one condition (an empty `when` would shadow all
 *  rules), and coherent character bounds. Rules already in rules.json are
 *  deliberately looser — hand-edited files are the power-user escape hatch.
 *  The refinement messages are sentinels the editor maps to i18n sentences. */
export const EditableOverrideSchema = RulesOverrideSchema.extend({
  prompt: z.string().min(1),
})
  .refine((rule) => Object.values(rule.when).some((value) => value !== undefined), {
    error: "needs-condition",
  })
  .refine(
    (rule) =>
      rule.when.min_chars === undefined ||
      rule.when.max_chars === undefined ||
      rule.when.min_chars <= rule.when.max_chars,
    { error: "bounds-order" },
  );

/** The rules an added folder brings: its overrides, each one's prompt by its
 *  full id. */
const SharedRulesSchema = z.object({
  folder: z.string(),
  overrides: z.array(RulesOverrideSchema),
});

/** Effective rules (`get_rules_ui`): which prompt each capture kind runs,
 *  plus the ordered overrides list (evaluated first — first match wins) and,
 *  to read and not to edit, the overrides each added folder brings, which
 *  are looked at after the user's own and before the kinds. */
const RulesInfoSchema = z.object({
  by_kind: z.record(z.string(), z.string()),
  overrides: z.array(RulesOverrideSchema),
  shared: z.array(SharedRulesSchema),
});
export type RulesInfo = z.infer<typeof RulesInfoSchema>;

export function getRules(): Promise<RulesInfo> {
  return invokeChecked("get_rules_ui", RulesInfoSchema);
}

/** Route captures of `kind` to a prompt (undefined clears the assignment —
 *  an omitted key reaches Rust as `None`). */
export function setKindPrompt(kind: RoutableKind, id: string | undefined): Promise<void> {
  return invoke("set_kind_prompt", { kind, id });
}

/** Replace the whole overrides list; array order is the priority. */
export function setOverrides(overrides: RulesOverride[]): Promise<void> {
  return invoke("set_overrides", { overrides });
}

/** A prompt folder the user added (`list_prompt_folders`, in the order of
 *  the list): the name it goes by — the first part of its prompts' ids — and
 *  where it is. `available` is
 *  whether it is there to be read right now: a folder on a drive that is
 *  away stays listed, and its prompts come back with the drive. */
const PromptFolderSchema = z.object({
  name: z.string(),
  path: z.string(),
  available: z.boolean(),
});
export type PromptFolder = z.infer<typeof PromptFolderSchema>;

const PromptFoldersSchema = z.array(PromptFolderSchema);

export function listPromptFolders(): Promise<PromptFolder[]> {
  return invokeChecked("list_prompt_folders", PromptFoldersSchema);
}

/** Pick a folder with the native dialog and add it: its prompts and rules
 *  are read from the next copy on. Resolves to the name it goes by, or null
 *  when the user cancels the picker. */
export function addPromptFolder(): Promise<string | null> {
  return invoke<string | null>("add_prompt_folder");
}

/** Stop reading an added folder; the folder itself is not touched. */
export function removePromptFolder(name: string): Promise<void> {
  return invoke("remove_prompt_folder", { name });
}

/** Move an added folder one place up or down the list. The list's order is
 *  the order the folders' rules are looked at, after the user's own. */
export function movePromptFolder(name: string, up: boolean): Promise<void> {
  return invoke("move_prompt_folder", { name, up });
}

/** Show a prompt folder in the system's file browser: the added one of that
 *  name, or the user's own when no name is given. */
export function openPromptFolder(name?: string): Promise<void> {
  return invoke("open_prompt_folder", { name });
}
