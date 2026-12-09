import { type PromptInfo, promptMissing } from "@/lib/prompts.ts";
import { useT } from "@/lib/i18n.tsx";
import { createLogger } from "@/lib/log.ts";
import { getQuickPrompts, QUICK_PROMPTS_CHANGED, setQuickPrompts } from "@/lib/settings.ts";
import { useLiveValue } from "@/lib/use-tauri-event.ts";
import { MoveArrows } from "@/components/move-arrows.tsx";
import { ProblemNote } from "@/components/problem-note.tsx";
import { PromptOptions } from "@/components/prompt-options.tsx";
import { Select } from "@/components/ui/select.tsx";

const log = createLogger("quick-prompts-settings");

/** The slots as they are kept, for when what the list shows was not saved. */
async function keptSlots(show: (slots: string[]) => void): Promise<void> {
  try {
    show(await getQuickPrompts());
  } catch (error) {
    log.error("loading quick prompts failed", error);
  }
}

/** The popup quick slots (number keys 1–N, one for each pre-installed
 *  prompt): move a prompt up or down with the arrows the tab's other lists
 *  have, pick the prompt per slot. Positions are stable
 *  so the numbers a user memorizes never move on their own; assignments stay
 *  duplicate-free (choosing a prompt already in another slot swaps the two).
 *  What runs by default is the routing section's business, not this one's.
 *  `prompts` is the list the section above it shows and keeps current — one
 *  list, so a prompt added or renamed there is offered here at once; one
 *  that is deleted there gives its slot to a pre-installed prompt, which
 *  Rust sees to and says (the slots are its to keep), and the list follows.
 *  A slot whose prompt is not there — its folder is away, or its file gone —
 *  does nothing in the popup, and says so here. */
export function QuickPromptsSettings({ prompts }: { prompts: PromptInfo[] }): React.JSX.Element {
  const t = useT();
  const [slots, setSlots] = useLiveValue<string[]>(getQuickPrompts, QUICK_PROMPTS_CHANGED, []);

  // Shown at once; Rust keeps it, and tells every window — the popup's row
  // follows live.
  const commit = (next: string[]): void => {
    setSlots(next);
    void (async () => {
      try {
        await setQuickPrompts(next);
      } catch (error) {
        log.error("saving quick prompts failed", error);
        await keptSlots(setSlots);
      }
    })();
  };

  // Assign a prompt to a slot. If it already occupies another slot, swap them
  // so the slots stay distinct without ever leaving one empty.
  const assign = (slotIndex: number, id: string): void => {
    const next = [...slots];
    const existing = next.indexOf(id);
    if (existing !== -1 && existing !== slotIndex) {
      next[existing] = next[slotIndex] ?? id;
    }
    next[slotIndex] = id;
    commit(next);
  };

  // Have the prompts of two slots change places: the numbers stay where
  // they are, which is what a slot is.
  const swap = (one: number, other: number): void => {
    const [first, second] = [slots[one], slots[other]];
    if (first === undefined || second === undefined) {
      return;
    }
    const next = [...slots];
    next[one] = second;
    next[other] = first;
    commit(next);
  };

  return (
    <section className="flex flex-col gap-4 rounded-xl border bg-card p-6">
      <div>
        <h2 className="text-sm font-medium">{t.settings.quickTitle}</h2>
        <p className="mbs-1 text-xs text-muted-foreground">{t.settings.quickHint}</p>
      </div>
      <ul className="flex flex-col gap-2">
        {slots.map((id, index) => (
          // Slot order IS the identity here (the number is the slot), so the
          // index key is correct, not a fallback.
          // eslint-disable-next-line react/no-array-index-key
          <li key={index} className="flex flex-col gap-1.5">
            <div className="flex items-center gap-2 rounded-lg border bg-background/40 p-2">
              <MoveArrows
                first={index === 0}
                last={index === slots.length - 1}
                onMove={(delta) => {
                  swap(index, index + delta);
                }}
              />
              <kbd className="flex size-6 shrink-0 items-center justify-center rounded border bg-muted font-mono text-xs text-muted-foreground">
                {index + 1}
              </kbd>
              <Select
                className="flex-1"
                value={id}
                onChange={(event) => {
                  assign(index, event.target.value);
                }}
              >
                <PromptOptions prompts={prompts} value={id} />
              </Select>
            </div>
            {promptMissing(prompts, id) ? (
              <ProblemNote>{t.prompts.missingPrompt}</ProblemNote>
            ) : undefined}
          </li>
        ))}
        {slots.length === 0 ? <li className="text-xs text-muted-foreground">…</li> : undefined}
      </ul>
    </section>
  );
}
