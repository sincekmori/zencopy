import { usePromptLabel } from "@/lib/i18n.tsx";
import { type PromptInfo, promptsByFolder } from "@/lib/prompts.ts";

/** The prompts as a select's options: the pre-installed ones and the user's
 *  own as they come, then each added folder's under the folder's name — two
 *  folders may each hold a "Summary", and the group says whose it is.
 *  `value` is what the select holds: when it names a prompt that is not
 *  there — deleted, or its folder away — it is listed too, by its raw id, so
 *  the state is visible instead of the select silently showing another
 *  option. */
export function PromptOptions({
  prompts,
  value,
}: {
  prompts: PromptInfo[];
  value: string;
}): React.JSX.Element {
  const promptLabel = usePromptLabel();
  const item = (prompt: PromptInfo): React.JSX.Element => (
    <option key={prompt.id} value={prompt.id}>
      {promptLabel(prompt.id, prompt.label)}
    </option>
  );
  const missing = value !== "" && !prompts.some((prompt) => prompt.id === value);
  const { plain, shared } = promptsByFolder(prompts);
  return (
    <>
      {missing ? <option value={value}>{value}</option> : undefined}
      {plain.map((prompt) => item(prompt))}
      {[...shared].map(([folder, group]) => (
        <optgroup key={folder} label={folder}>
          {group.map((prompt) => item(prompt))}
        </optgroup>
      ))}
    </>
  );
}
