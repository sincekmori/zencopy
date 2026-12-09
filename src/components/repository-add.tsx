import { useState } from "react";
import { FormActions, FormDialog } from "@/components/ui/dialog.tsx";
import { FIELD } from "@/components/ui/field.ts";
import { Labelled } from "@/components/ui/labelled.tsx";
import { useT } from "@/lib/i18n.tsx";
import { addPromptRepository } from "@/lib/prompts.ts";
import { useAttempt } from "@/lib/use-attempt.ts";

/** The box a Git repository is added in, by its address: the app makes a
 *  copy of the repository's newest state, which takes as long as the network
 *  does — the button turns meanwhile — and reads it as a folder from then
 *  on. It stays where it is while the tab does, open or not, so that an
 *  address that failed is still there to mend; once the repository is added
 *  the address has done its work, and goes. */
export function RepositoryAdd({
  open,
  onClose,
  onAdded,
}: {
  open: boolean;
  onClose: () => void;
  onAdded: () => void;
}): React.JSX.Element {
  const t = useT();
  const [address, setAddress] = useState("");
  const { busy, error, setError, attempt } = useAttempt();

  const close = (): void => {
    setError(undefined);
    onClose();
  };

  return (
    <FormDialog open={open} title={t.prompts.addRepository} onClose={close}>
      <p className="text-xs text-muted-foreground">{t.prompts.repositoryHint}</p>
      <Labelled label={t.prompts.repositoryAddress}>
        {/* An address reads left to right in every language. */}
        <input
          className={FIELD}
          dir="ltr"
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          placeholder="https://example.com/team/prompts.git"
          value={address}
          onChange={(event) => {
            setError(undefined);
            setAddress(event.target.value);
          }}
        />
      </Labelled>
      <FormActions
        submit={t.prompts.addRepository}
        cancel={t.common.cancel}
        disabled={address.trim() === ""}
        busy={busy}
        error={error}
        onSubmit={() => {
          attempt(
            "adding a prompt repository",
            () => addPromptRepository(address),
            () => {
              setAddress("");
              onAdded();
            },
          );
        }}
        onCancel={close}
      />
    </FormDialog>
  );
}
