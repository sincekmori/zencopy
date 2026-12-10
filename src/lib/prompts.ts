// The prompts API, shared by the popup's switcher and the settings editor.
// Thin wrappers over the Rust commands; all file handling stays in Rust.
// Rules shapes follow the settings.ts convention: zod schemas are the
// single source of truth, the TS types are inferred from them.

import { invoke } from "@tauri-apps/api/core";
import * as z from "zod";
import { invokeChecked } from "@/lib/invoke.ts";

/** A prompt as listed by Rust (`list_prompts_ui`): the pre-installed ones,
 *  then each prompt folder's by label, the user's own first. `id` is what
 *  the app knows the prompt by — where its file is — and is nothing to show
 *  or to write by hand. `instructions` is the system prompt and `prompt`
 *  the user prompt body (both Liquid templates). `dir` is the prompt folder
 *  the prompt belongs to — where that folder is, which is what tells two
 *  folders of one name apart — and null for a pre-installed prompt, which
 *  ships with the app; any other is a file. `fixed` says that the prompt is
 *  not to be changed from the app, and is shown to read: a pre-installed
 *  one, and one of a repository's copy, which is changed in the repository.
 *  Any other the app rewrites and removes where the user says so.
 *  `folder` is the name the prompt is listed under: null for the
 *  pre-installed and for the user's own folder itself, the prompt folder's
 *  name otherwise. `path` is what a rule of its folder names the prompt by:
 *  its file in the folder, `.md` and all (a pre-installed prompt's is its
 *  id, in every folder).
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
  folder: z.string().nullable(),
  dir: z.string().nullable(),
  path: z.string(),
  fixed: z.boolean(),
});
export type PromptInfo = z.infer<typeof PromptInfoSchema>;

/** The pre-installed prompt that runs nothing by itself: the popup holds its
 *  first run until the user types what they want, and that message becomes
 *  the request (see the Custom handling in popup.tsx). Mirrors the id in Rust's
 *  DEFAULT_PROMPTS (pinned by a ts_mirror test there). */
export const CUSTOM_PROMPT_ID = "zencopy-custom";

const PromptInfosSchema = z.array(PromptInfoSchema);

/** The prompts by where they are listed: `plain` are the ones listed under
 *  no folder's name — the pre-installed and those of the user's own folder
 *  itself — and `named` holds every other prompt folder's, by where the
 *  folder is (a prompt's `dir`), each with the name they are listed under.
 *  Every group keeps the order the prompts came in. */
export function promptsByFolder(prompts: PromptInfo[]): {
  plain: PromptInfo[];
  named: Map<string, { name: string; prompts: PromptInfo[] }>;
} {
  const plain: PromptInfo[] = [];
  const named = new Map<string, { name: string; prompts: PromptInfo[] }>();
  for (const prompt of prompts) {
    if (prompt.folder === null || prompt.dir === null) {
      plain.push(prompt);
    } else {
      const group = named.get(prompt.dir) ?? { name: prompt.folder, prompts: [] };
      group.prompts.push(prompt);
      named.set(prompt.dir, group);
    }
  }
  return { plain, named };
}

/** Whether the prompt the app knows as `id` is not among `prompts`: its
 *  folder is away, or its file was moved or deleted. Never before the
 *  prompts have been listed — the pre-installed ones are always there, so a
 *  list with none in it is one that has not come yet — and never for no
 *  prompt at all. */
export function promptMissing(prompts: PromptInfo[], id: string): boolean {
  return id !== "" && prompts.length > 0 && !prompts.some((prompt) => prompt.id === id);
}

export function listPrompts(): Promise<PromptInfo[]> {
  return invokeChecked("list_prompts_ui", PromptInfosSchema);
}

/** The event every window hears when the prompt folders turn out to hold
 *  something new after a list was answered without it: a list waits only a
 *  moment for a folder that is slow to read, and the reading goes on — or a
 *  repository's copy was brought up to date. Whoever shows a list asks for
 *  it anew (mirrors PROMPTS_CHANGED in
 *  src-tauri/src/library.rs; pinned by a ts_mirror test in lib.rs). */
export const PROMPTS_CHANGED = "prompts-changed";

/** Update the prompt that `id` names, or — without one — create a prompt
 *  in the prompt folder at `folder` (the user's own where none is given), as
 *  a file named after its label. A pre-installed prompt cannot be targeted,
 *  and a folder that may only be read refuses. */
export function savePrompt(input: {
  id?: string | undefined;
  folder?: string | undefined;
  label: string;
  instructions: string;
  prompt: string;
  role?: string | undefined;
}): Promise<void> {
  return invoke("save_prompt", {
    id: input.id,
    folder: input.folder,
    label: input.label,
    instructions: input.instructions,
    prompt: input.prompt,
    role: input.role,
  });
}

/** Delete a prompt that is a file — any but a pre-installed one — with what
 *  was said about it: the rules that ran it, the kind of copy and the quick
 *  slot that were to. */
export function deletePrompt(id: string): Promise<void> {
  return invoke("delete_prompt", { id });
}

/** Export the prompt as a .md file into Downloads (revealed in the file
 *  manager, browser-download style). */
export function exportPromptFile(id: string): Promise<void> {
  return invoke("export_prompt_file", { id });
}

/** Install a shared prompt from its .md text, in the user's own folder. */
export function importPrompt(text: string): Promise<void> {
  return invoke("import_prompt", { text });
}

/** Pick a local .md file with the native dialog and install it as a prompt;
 *  resolves to whether one was installed — not when the user cancels the
 *  picker. */
export function importPromptFromFile(): Promise<boolean> {
  return invoke<boolean>("import_prompt_from_file");
}

/** The capture kinds rules can assign (mirrors Rust's RULE_KINDS). */
export const ROUTABLE_KINDS = ["text", "image", "files"] as const;
export type RoutableKind = (typeof ROUTABLE_KINDS)[number];

/** A rule's `when` condition: every present field must match (AND).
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

/** A rule, as its prompt folder's zencopy.json has it: if `when` matches,
 *  `prompt` runs — named by its file in that folder, `.md` and all (a
 *  prompt's `path`), or, a pre-installed one, by its id: a name without
 *  `.md` is no file's. A rule has no name, and its place in the
 *  file is its owner's to change, so it is known by what it says. */
const RuleSchema = z.object({
  when: WhenConditionSchema,
  prompt: z.string(),
});
export type Rule = z.infer<typeof RuleSchema>;

/** A rule as the settings window lists it: what the app knows the prompt it
 *  names by, where that prompt is there — one of the rule's own prompt
 *  folder, or a pre-installed one — and null where it is not; and whether
 *  the user has the rule on: one that is off is looked at by no copy of
 *  theirs. */
const ListedRuleSchema = RuleSchema.extend({
  id: z.string().nullable(),
  on: z.boolean(),
});
export type ListedRule = z.infer<typeof ListedRuleSchema>;

/** What the rule editor may save, beyond a structurally valid rule: a
 *  target prompt, at least one condition (an empty `when` would shadow all
 *  rules), and coherent character bounds. Rules already in a zencopy.json
 *  are deliberately looser — hand-edited files are the power-user escape hatch.
 *  The refinement messages are sentinels the editor maps to i18n sentences. */
export const EditableRuleSchema = RuleSchema.extend({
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

/** What a rule says, without what a list says of it: the rule as its file
 *  has it, which is what Rust knows it by. */
function said({ when, prompt }: Rule): Rule {
  return { when, prompt };
}

/** Route captures of `kind` to a prompt (undefined clears the assignment —
 *  an omitted key reaches Rust as `None`). */
export function setKindPrompt(kind: RoutableKind, id: string | undefined): Promise<void> {
  return invoke("set_kind_prompt", { kind, id });
}

/** Add a rule to the prompt folder at `folder`, last. A folder that may
 *  only be read refuses — as it refuses every change below. */
export function addRule(folder: string, rule: Rule): Promise<void> {
  return invoke("add_rule", { folder, rule: said(rule) });
}

/** Make the rule `was` of the prompt folder at `folder` say `now` — or
 *  remove it, without one. The change is made to the folder's file as it is
 *  right now, which its owner may have changed since it was listed: a rule
 *  that is no longer there is refused. */
export function changeRule(folder: string, was: Rule, now?: Rule): Promise<void> {
  return invoke("change_rule", { folder, was: said(was), now: now && said(now) });
}

/** Move a rule of the prompt folder at `folder` one place up or down; the
 *  order is the priority. */
export function moveRule(folder: string, rule: Rule, up: boolean): Promise<void> {
  return invoke("move_rule", { folder, rule: said(rule), up });
}

/** Turn a rule of the prompt folder at `folder` on or off, for this user
 *  alone: the choice is kept in their settings, and the folder's file is not
 *  touched. A rule that its owner rewrites is another rule, and on. */
export function setRuleOn(folder: string, rule: Rule, on: boolean): Promise<void> {
  return invoke("set_rule_on", { folder, rule: said(rule), on });
}

const BrokenFileSchema = z.object({ file: z.string(), reason: z.string() });

/** A prompt folder — a folder with a zencopy.json: where it is, which is
 *  what it is known by (a prompt's `dir`); the name its prompts are listed
 *  under (a prompt's `folder`), null for the user's own folder itself;
 *  whether it is not to be changed from the app (`fixed`: a repository's
 *  copy — no prompt or rule is made in it, and its rules stay as they are);
 *  its rules in their order; why its zencopy.json gives none, where it does
 *  not read as one; and the files in it that set out to be prompts and do
 *  not read as one, each with the reason. */
const PromptFolderSchema = z.object({
  dir: z.string(),
  name: z.string().nullable(),
  fixed: z.boolean(),
  rules: z.array(ListedRuleSchema),
  problem: z.string().nullable(),
  broken: z.array(BrokenFileSchema),
});
export type PromptFolder = z.infer<typeof PromptFolderSchema>;

/** A folder prompt folders are looked for in: the user's own, or one they
 *  added. Where it is — which is what it is known by — what it is called on
 *  screen (null for the user's own), how far the app has come with it
 *  (Rust's `Seen`), and the prompt folders found in it, itself first. Of a
 *  repository's copy besides: what the repository is called, its host and
 *  path (`repository`, null for a folder that is none), and why the copy is
 *  not the repository's newest state as far as the app knows (`stale`: the
 *  reason the last update failed with, null once one has gone through).
 *  "reading" until it has been read through, "away" while it is not there to
 *  be listed — a folder on a drive that is away stays listed, and its
 *  prompts come back with the drive — "plain" when it is there and is no
 *  prompt folder (it has no zencopy.json), "unread" when it is there and its
 *  files cannot all be read right now, and "ready" once it has been read. */
const FolderRootSchema = z.object({
  path: z.string(),
  title: z.string().nullable(),
  repository: z.string().nullable(),
  stale: z.string().nullable(),
  state: z.enum(["reading", "away", "plain", "unread", "ready"]),
  folders: z.array(PromptFolderSchema),
});
export type FolderRoot = z.infer<typeof FolderRootSchema>;

/** Everything the settings window's prompts tab lists (`prompts_tab`), from
 *  one look at the folders, so that no list names what another does not have
 *  yet: every prompt; the prompt each capture kind runs when no rule
 *  matches, by what the app knows it by (the user's choice, kept in the
 *  settings; a kind that is not there runs nothing); and the folders prompt
 *  folders are looked for in — the user's own, then the ones they added in
 *  the order of the list. */
const PromptsTabSchema = z.object({
  prompts: PromptInfosSchema,
  kinds: z.record(z.string(), z.string()),
  roots: z.array(FolderRootSchema),
});
export type PromptsTab = z.infer<typeof PromptsTabSchema>;

export function loadPromptsTab(): Promise<PromptsTab> {
  return invokeChecked("prompts_tab", PromptsTabSchema);
}

/** The structured failure the prompt commands reject with (Rust's
 *  `PromptError`): a code the settings window puts into words, and the name
 *  in question — or, for "failed", the raw reason. */
export const PromptErrorSchema = z.object({
  code: z.string(),
  detail: z.string().nullish(),
});

/** Pick a folder with the native dialog and add it: its prompts and rules
 *  are read from the next copy on. Only a prompt folder is added — one with
 *  a zencopy.json. For a folder that is none, this resolves to its path,
 *  for the user to be asked whether to make it one (`makePromptFolderAt`);
 *  otherwise to null, also when the picker is cancelled. */
export function addPromptFolder(): Promise<string | null> {
  return invoke<string | null>("add_prompt_folder");
}

/** Make the folder at `path` a prompt folder — the user said so — and add
 *  it, unless it lies in a folder that is listed, where it is found anyway. */
export function makePromptFolderAt(path: string): Promise<void> {
  return invoke("make_prompt_folder_at", { path });
}

/** Add the Git repository at `address`: the app makes a copy of its newest
 *  state — with the computer's own git, which is what signs in — and reads
 *  it as a folder from then on, bringing it up to date once a day. Only a
 *  prompt folder is added: a repository with no zencopy.json at its top is
 *  refused. Resolves when the copy is there. */
export function addPromptRepository(address: string): Promise<void> {
  return invoke("add_prompt_repository", { address });
}

/** Bring the copy of a repository — the added folder at `path` — up to date
 *  now. How it went is its row's to say (`stale`), as after the daily
 *  update: git failing is no failure of this. */
export function updatePromptRepository(path: string): Promise<void> {
  return invoke("update_prompt_repository", { path });
}

/** Stop looking into an added folder. A folder is not touched; the copy of
 *  a repository is the app's own, and goes. */
export function removePromptFolder(path: string): Promise<void> {
  return invoke("remove_prompt_folder", { path });
}

/** Move an added folder one place up or down the list. The list's order is
 *  the order the folders' rules are looked at, after the user's own. */
export function movePromptFolder(path: string, up: boolean): Promise<void> {
  return invoke("move_prompt_folder", { path, up });
}

/** Show a folder prompt folders are looked for in — the user's own, or one
 *  they added — in the system's file browser. */
export function openPromptFolder(path: string): Promise<void> {
  return invoke("open_prompt_folder", { path });
}
