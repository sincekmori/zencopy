import { LoaderCircle } from "lucide-react";
import { Dialog as DialogPrimitive } from "radix-ui";
import { Button } from "@/components/ui/button.tsx";
import { DIALOG_CARD, DIALOG_OVERLAY, DIALOG_TITLE } from "@/components/ui/dialog-shell.ts";
import { isImeKey } from "@/lib/ime.ts";
import { cn } from "@/lib/utils.ts";

/** A modal overlay for forms and viewers (the prompt editor, the import box,
 *  the rule editor): Radix Dialog underneath (portal, focus trap, scroll
 *  lock, Escape). Clicking outside does NOT dismiss — typed content must
 *  never vanish under a stray click; closing is Escape or the form's own
 *  buttons. The Escape that cancels an IME conversion is the input method's,
 *  not the dialog's: Radix looks at the key alone, and on macOS that Escape
 *  would close the form over everything typed into it. Content scrolls
 *  within the card when it outgrows the window. */
export function FormDialog({
  open,
  title,
  onClose,
  children,
}: {
  open: boolean;
  title: string;
  onClose: () => void;
  children: React.ReactNode;
}): React.JSX.Element {
  return (
    <DialogPrimitive.Root
      open={open}
      onOpenChange={(next) => {
        if (!next) {
          onClose();
        }
      }}
    >
      <DialogPrimitive.Portal>
        <DialogPrimitive.Overlay className={DIALOG_OVERLAY} />
        <DialogPrimitive.Content
          aria-describedby={undefined}
          onInteractOutside={(event) => {
            event.preventDefault();
          }}
          onEscapeKeyDown={(event) => {
            // The Esc that cancels a conversion closes nothing.
            if (isImeKey(event)) {
              event.preventDefault();
            }
          }}
          className={cn(DIALOG_CARD, "max-h-[calc(100vh-2rem)] w-[30rem] overflow-y-auto")}
        >
          <DialogPrimitive.Title className={DIALOG_TITLE}>{title}</DialogPrimitive.Title>
          {children}
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}

/** A form's last rows: the button that does what the form is for — it turns
 *  while that is under way, and nothing is pressed meanwhile — any other
 *  button the form has, Cancel, and under them how the last attempt failed,
 *  if it did. */
export function FormActions({
  submit,
  cancel,
  disabled,
  busy,
  error,
  onSubmit,
  onCancel,
  children,
}: {
  submit: string;
  cancel: string;
  disabled: boolean;
  busy: boolean;
  error: string | undefined;
  onSubmit: () => void;
  onCancel: () => void;
  children?: React.ReactNode;
}): React.JSX.Element {
  return (
    <>
      <div className="flex items-center gap-3">
        <Button size="sm" disabled={busy || disabled} onClick={onSubmit}>
          {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : undefined}
          {submit}
        </Button>
        {children}
        <Button size="sm" variant="ghost" disabled={busy} onClick={onCancel}>
          {cancel}
        </Button>
      </div>
      {error ? <p className="text-xs text-destructive">{error}</p> : undefined}
    </>
  );
}
