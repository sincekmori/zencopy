import { usePromptLabel } from "@/lib/i18n.tsx";
import { type PromptInfo, promptsByFolder } from "@/lib/prompts.ts";

/** The prompts as a select's options: the pre-installed ones and those of
 *  the user's own folder as they come, then every other prompt folder's
 *  under the folder's name — two folders may each hold a "Summary", and the
 *  group says whose it is.
 *  `value` is what the select holds: when it names a prompt that is not
 *  there — deleted, or its folder away — it is listed too, as it is, so the
 *  state is visible instead of the select silently showing another option.
 *  A prompt's value is what the app knows it by, unless `by` says "path":
 *  what a rule of its own prompt folder names it by. */
export function PromptOptions({
  prompts,
  value,
  by = "id",
}: {
  prompts: PromptInfo[];
  value: string;
  by?: "id" | "path";
}): React.JSX.Element {
  const promptLabel = usePromptLabel();
  const item = (prompt: PromptInfo): React.JSX.Element => (
    <option key={prompt.id} value={prompt[by]}>
      {promptLabel(prompt.id, prompt.label)}
    </option>
  );
  const missing = value !== "" && !prompts.some((prompt) => prompt[by] === value);
  const { plain, named } = promptsByFolder(prompts);
  return (
    <>
      {missing ? <option value={value}>{value}</option> : undefined}
      {plain.map((prompt) => item(prompt))}
      {[...named].map(([dir, group]) => (
        <optgroup key={dir} label={group.name}>
          {group.prompts.map((prompt) => item(prompt))}
        </optgroup>
      ))}
    </>
  );
}
