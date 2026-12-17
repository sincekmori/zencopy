// The Mermaid diagrams in a reply, put right in its text once the reply is
// whole (mermaid-repair).
import { repairMarkdown } from "mermaid-repair";
import { createLogger } from "@/lib/log.ts";

const log = createLogger("diagram");

/** A whole reply with the slips in its diagrams repaired, so that what is
 *  copied, and what a follow-up shows the model of it, is what is drawn.
 *  Nothing else of it changes, and a diagram only where Mermaid can draw it
 *  then. */
export async function mendDiagrams(reply: string): Promise<string> {
  try {
    const { markdown } = await repairMarkdown(reply, {
      // Mermaid comes with it, and only for a reply that has a diagram.
      repair: async (source) => {
        const { repaired } = await import("@/lib/diagram.ts");
        return await repaired(source);
      },
    });
    return markdown;
  } catch (error) {
    log.error("repairing the diagrams of a reply failed", error);
    return reply;
  }
}
