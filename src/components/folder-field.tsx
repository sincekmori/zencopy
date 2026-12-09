import { Labelled } from "@/components/ui/labelled.tsx";
import { Select } from "@/components/ui/select.tsx";
import { useT } from "@/lib/i18n.tsx";
import type { PromptFolder } from "@/lib/prompts.ts";

/** The field of a form that makes something new — a prompt, a rule — that
 *  says which prompt folder it goes into: the user's own, or one of the
 *  others by its name. There only where there is a choice to make. */
export function FolderField({
  folders,
  value,
  onChange,
}: {
  folders: PromptFolder[];
  value: string;
  onChange: (dir: string) => void;
}): React.JSX.Element | undefined {
  const t = useT();
  if (folders.length < 2) {
    return undefined;
  }
  return (
    <Labelled label={t.prompts.folder}>
      <Select
        value={value}
        onChange={(event) => {
          onChange(event.target.value);
        }}
      >
        {folders.map((folder) => (
          <option key={folder.dir} value={folder.dir}>
            {folder.name ?? t.prompts.ownFolder}
          </option>
        ))}
      </Select>
    </Labelled>
  );
}
