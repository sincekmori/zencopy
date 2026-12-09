import { useState } from "react";
import { useT } from "@/lib/i18n.tsx";
import { failure } from "@/lib/prompt-failure.ts";

/** What a form of the prompts tab does when its button is pressed: one
 *  attempt at what it is for, `busy` while that is under way, with how it
 *  failed in the user's language (`error`, from `failure`) for the form to
 *  say under its buttons, and `done` called when it went through. `run` may
 *  answer `false` for an attempt that did nothing and failed at nothing — a
 *  file picker that was cancelled — and the form stays as it is. `setError`
 *  is the form's own: for what it finds wrong before it asks, and to take a
 *  failure away once what was typed has changed. */
export function useAttempt(): {
  busy: boolean;
  error: string | undefined;
  setError: (error: string | undefined) => void;
  attempt: (what: string, run: () => Promise<unknown>, done: () => void) => void;
} {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | undefined>(undefined);

  const attempt = (what: string, run: () => Promise<unknown>, done: () => void): void => {
    setError(undefined);
    setBusy(true);
    void (async () => {
      let went: unknown;
      const failed = await failure(t, what, async () => {
        went = await run();
      });
      setError(failed);
      setBusy(false);
      if (failed === undefined && went !== false) {
        done();
      }
    })();
  };

  return { busy, error, setError, attempt };
}
