import { ChevronDown, ChevronUp } from "lucide-react";
import { useT } from "@/lib/i18n.tsx";

/** The two arrows that move a row one place up or down a list whose order
 *  means something: the rules of a prompt folder and the folders the user
 *  added, where it is the priority, and the popup's quick slots, where it is
 *  the number key. One way to reorder for every such list: one step is one
 *  change, which is how a folder's file is changed as well. */
export function MoveArrows({
  first,
  last,
  onMove,
}: {
  first: boolean;
  last: boolean;
  onMove: (delta: -1 | 1) => void;
}): React.JSX.Element {
  const t = useT();
  const arrow = "text-muted-foreground/50 hover:text-foreground disabled:opacity-25";
  return (
    <span className="flex shrink-0 flex-col">
      <button
        type="button"
        aria-label={t.rules.moveUp}
        title={t.rules.moveUp}
        disabled={first}
        className={arrow}
        onClick={() => {
          onMove(-1);
        }}
      >
        <ChevronUp className="size-3.5" />
      </button>
      <button
        type="button"
        aria-label={t.rules.moveDown}
        title={t.rules.moveDown}
        disabled={last}
        className={arrow}
        onClick={() => {
          onMove(1);
        }}
      >
        <ChevronDown className="size-3.5" />
      </button>
    </span>
  );
}
