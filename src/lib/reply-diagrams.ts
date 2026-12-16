// The Mermaid diagrams in a reply, as text: found in its Markdown, and put
// right there once the reply is whole.
import { fromMarkdown } from "mdast-util-from-markdown";
import { createLogger } from "@/lib/log.ts";

const log = createLogger("diagram");

/** A text that is a diagram's source and nothing else, without the fence that
 *  would say so: models leave it out at times, when a diagram is all that was
 *  asked for. Every line below the first is indented — prose would not be. */
const BARE_DIAGRAM =
  /^(?:(?:graph|flowchart) +(?:TB|TD|BT|RL|LR)\b.*|(?:sequence|class|state|er)Diagram(?:-v2)?|quadrantChart|gantt|mindmap|timeline|journey|gitGraph:?|pie(?: showData)?(?: title .*)?|xychart(?:-beta)?(?: horizontal)?) *\n(?:[ \t].*(?:\n|$)|\n)*$/u;

/** The text with the fence it may lack. One that is never closed reaches to
 *  the end of the text. */
export function withFence(text: string): string {
  const bare = BARE_DIAGRAM.test(text) && !text.includes("```");
  return bare ? `\`\`\`mermaid\n${text}` : text;
}

type Block = ReturnType<typeof fromMarkdown>["children"][number];

/** The blocks of Mermaid code among these and inside of them. */
function diagramsIn(blocks: Block[]): Extract<Block, { type: "code" }>[] {
  return blocks.flatMap((block) => {
    if (block.type === "code") {
      return block.lang === "mermaid" ? [block] : [];
    }
    return "children" in block ? diagramsIn(block.children) : [];
  });
}

/** A source as it stands in a text, every line on the margin that a list or a
 *  quote around it has. */
function onMargin(source: string, margin: string): string {
  return source
    .split("\n")
    .map((line) => (line ? margin + line : margin.trimEnd()))
    .join("\n");
}

/** A whole reply with the slips in its diagrams mended (mend-diagram.ts), so
 *  that what is copied, and what a follow-up shows the model of it, is what is
 *  drawn. Nothing else of it changes, and a diagram only where Mermaid can
 *  draw it then. */
export async function mendDiagrams(reply: string): Promise<string> {
  const markdown = withFence(reply);
  if (!markdown.includes("mermaid")) {
    return reply;
  }
  try {
    const diagrams = diagramsIn(fromMarkdown(markdown).children);
    if (diagrams.length === 0) {
      return reply;
    }
    // Mermaid comes with it, and is here already for what is on the screen.
    const { draw } = await import("@/lib/diagram.ts");
    const drawings = await Promise.all(diagrams.map(({ value }) => draw(value)));
    // From the last one to the first, so that the places of the others hold.
    const mended = diagrams.reduceRight((text, { value, position }, i) => {
      const source = drawings[i]?.source;
      const [start, end] = [position?.start.offset, position?.end.offset];
      if (source === undefined || start === undefined || end === undefined) {
        return text;
      }
      const margin = text
        .slice(text.lastIndexOf("\n", start - 1) + 1, start)
        .replaceAll(/[^\s>]/gu, " ");
      const block = text
        .slice(start, end)
        .replace(onMargin(value, margin), () => onMargin(source, margin));
      return text.slice(0, start) + block + text.slice(end);
    }, markdown);
    if (markdown === reply) {
      return mended;
    }
    return drawings[0] ? `${mended}\n\`\`\`` : reply;
  } catch (error) {
    log.error("mending the diagrams of a reply failed", error);
    return reply;
  }
}
