// The Mermaid diagrams in a reply (mermaid-repair): given the fence that models
// leave out at times, and put right in its text once the reply is whole.
import { repairMarkdown } from "mermaid-repair";
import { createLogger } from "@/lib/log.ts";

const log = createLogger("diagram");

/** A reply that is still being written, with the fence that the diagram it
 *  ends in may lack, so that it is drawn while it grows. It is taken for one
 *  by its looks: whether Mermaid can draw it shows where it is drawn. */
export async function withFence(reply: string): Promise<string> {
  // With a fence in it, a reply says itself what is a diagram, and need not be
  // read for one at every repaint.
  if (reply.includes("```")) {
    return reply;
  }
  const { markdown } = await repairMarkdown(reply, {
    bare: true,
    unfinished: true,
    repair: (source) => ({ ok: true, source, changed: false, drawing: undefined }),
  });
  return markdown;
}

/** A whole reply with the slips in its diagrams repaired, so that what is
 *  copied, and what a follow-up shows the model of it, is what is drawn.
 *  Nothing else of it changes, and a diagram only where Mermaid can draw it
 *  then. */
export async function mendDiagrams(reply: string): Promise<string> {
  try {
    const { markdown } = await repairMarkdown(reply, {
      bare: true,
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
