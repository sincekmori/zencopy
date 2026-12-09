import { TriangleAlert } from "lucide-react";

/** What a row of the settings window says when it cannot do what it says —
 *  a rule, a kind of copy or a quick slot whose prompt is not there, a folder
 *  that does not read: a mark, and one line. `title` is the raw reason,
 *  where there is one worth hovering for. */
export function ProblemNote({
  title,
  children,
}: {
  title?: string | undefined;
  children: React.ReactNode;
}): React.JSX.Element {
  return (
    <p title={title} className="flex items-start gap-1.5 text-xs text-warning">
      <TriangleAlert aria-hidden className="mbs-0.5 size-3.5 shrink-0" />
      <span className="min-w-0">{children}</span>
    </p>
  );
}
