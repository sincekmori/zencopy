import { useState } from "react";
import { Button } from "@/components/ui/button.tsx";
import { FormActions, FormDialog } from "@/components/ui/dialog.tsx";
import { FIELD } from "@/components/ui/field.ts";
import { useT } from "@/lib/i18n.tsx";
import { importPrompt, importPromptFromFile } from "@/lib/prompts.ts";
import { useAttempt } from "@/lib/use-attempt.ts";
import { cn } from "@/lib/utils.ts";

/** The box a prompt somebody shared is installed from, into the user's own
 *  folder: its .md text, pasted, or its file, picked. It stays where it is
 *  while the tab does, open or not, so that a text pasted into it is still
 *  there when it is opened again; once the prompt is installed the text has
 *  done its work, and goes. */
export function PromptImport({
  open,
  onClose,
  onImported,
}: {
  open: boolean;
  onClose: () => void;
  onImported: () => void;
}): React.JSX.Element {
  const t = useT();
  const [text, setText] = useState("");
  const { busy, error, setError, attempt } = useAttempt();

  const close = (): void => {
    setError(undefined);
    onClose();
  };

  const imported = (): void => {
    setText("");
    onImported();
  };

  return (
    <FormDialog open={open} title={t.prompts.import} onClose={close}>
      <p className="text-xs text-muted-foreground">{t.prompts.importHint}</p>
      <textarea
        dir="ltr"
        className={cn(FIELD, "h-72 resize-none font-mono text-xs leading-relaxed")}
        spellCheck={false}
        placeholder="---"
        value={text}
        onChange={(event) => {
          setError(undefined);
          setText(event.target.value);
        }}
      />
      {/* The box's two ways in: the text pasted into it, and a file from the
          native picker (Rust owns that dialog and the read). The picker
          answers whether a prompt was installed — not when it was cancelled,
          which is no failure and leaves the box open. */}
      <FormActions
        submit={t.prompts.import}
        cancel={t.common.cancel}
        disabled={text.trim() === ""}
        busy={busy}
        error={error}
        onSubmit={() => {
          attempt("importing prompt", () => importPrompt(text), imported);
        }}
        onCancel={close}
      >
        <Button
          size="sm"
          variant="outline"
          disabled={busy}
          onClick={() => {
            attempt("importing prompt from a file", importPromptFromFile, imported);
          }}
        >
          {t.prompts.importFromFile}
        </Button>
      </FormActions>
    </FormDialog>
  );
}
