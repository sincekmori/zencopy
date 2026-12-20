import { Workflow } from "lucide-react";
import { cn } from "@/lib/utils.ts";

/** The place of a diagram in a reply, and the box it has there. They are kept
 *  apart from diagram.tsx, which brings Mermaid with it: the box is there
 *  before the diagram is. */
export const DIAGRAM_PLACE = "not-prose my-4 first:mt-0";
export const DIAGRAM_BOX = "flex w-full items-center justify-center rounded-lg border p-5";

/** The box of a diagram that has no drawing yet: Mermaid is still loading,
 *  too little of the diagram is written to show, or it is being drawn. The
 *  source is not shown meanwhile: most readers cannot read it, and it would
 *  be gone the next moment. */
export function DiagramComing(): React.JSX.Element {
  return (
    <div className={cn(DIAGRAM_PLACE, DIAGRAM_BOX, "h-32")}>
      <Workflow className="size-5 animate-pulse text-muted-foreground/60" />
    </div>
  );
}
