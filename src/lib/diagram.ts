// Drawing a reply's Mermaid diagrams. Mermaid comes in with this module, and
// this module with the first diagram (markdown.tsx loads it lazily), so a
// reply without one never waits for either.
import { createMermaid, MermaidError, type RenderResult } from "mermaid";
import { createLogger } from "@/lib/log.ts";
import { mend } from "@/lib/mend-diagram.ts";

const log = createLogger("diagram");

/** A diagram, drawn once for each of the app's themes: two SVGs that differ
 *  in their colours alone. The size is the one it asks for, in CSS px — its
 *  text is then as large as the reply's. `source` is what was drawn: what the
 *  model wrote, its slips mended. */
export interface Drawing {
  source: string;
  light: string;
  dark: string;
  width: number;
  height: number;
}

/** The app's greys (index.css) in Mermaid's words, where its own themes have
 *  indigo. What tells things apart — a pie's slices, a mindmap's branches —
 *  keeps the theme's colours. In hex: Mermaid works out further ones. */
function greys(grey: { page: string; ink: string; box: string; edge: string; line: string }) {
  return {
    background: grey.page,
    primaryTextColor: grey.ink,
    textColor: grey.ink,
    nodeTextColor: grey.ink,
    titleColor: grey.ink,
    mainBkg: grey.box,
    primaryBorderColor: grey.edge,
    nodeBorder: grey.edge,
    lineColor: grey.line,
  };
}

const LIGHT = {
  theme: "default",
  themeVariables: greys({
    page: "#ffffff",
    ink: "#0a0a0a",
    box: "#f5f5f5",
    edge: "#a1a1a1",
    line: "#737373",
  }),
} as const;
const DARK = {
  theme: "dark",
  themeVariables: greys({
    page: "#171717",
    ink: "#fafafa",
    box: "#262626",
    edge: "#737373",
    line: "#a1a1a1",
  }),
} as const;

const mermaid = createMermaid();
mermaid.initialize({
  // No address a diagram names is written into the drawing.
  securityLevel: "stricter",
  // A look of its own, made for a white page, would be lost on a dark popup.
  secure: ["theme", "themeVariables"],
  // Colours every program a saved diagram is opened in can read.
  output: { cssVariables: false },
});

/** The SVG as it is shown and saved: its size written out, by which pictures
 *  are laid out, and every line of a label a text of its own — WebKit orders
 *  the letters of an Arabic or a Hebrew label across its lines otherwise. */
function finished({ svg, width, height }: RenderResult): string {
  return svg.replace(
    /^<svg([^>]*) width="100%"([^>]*) style="[^"]*"([^>]*)>/u,
    `<svg$1 width="${width}" height="${height}"$2$3><style>tspan{unicode-bidi:isolate}</style>`,
  );
}

async function drawn(source: string): Promise<Drawing> {
  const [light, dark] = await Promise.all([
    mermaid.render("diagram", source, { config: LIGHT }),
    mermaid.render("diagram", source, { config: DARK }),
  ]);
  const { width, height } = light;
  return { source, light: finished(light), dark: finished(dark), width, height };
}

async function mendedAndDrawn(source: string): Promise<Drawing | undefined> {
  try {
    const kind = mermaid.detectType(source);
    const text = mend(source, kind);
    return await drawn(text).catch((error: unknown) =>
      drawn(mend(text, kind, error instanceof MermaidError ? error.diagnostics : [])),
    );
  } catch (error) {
    // The kind of error and no more: its message quotes the diagram, which is
    // made of what was copied.
    log.warn(`not drawn: ${error instanceof MermaidError ? error.code : "unknown error"}`);
    return undefined;
  }
}

/** The last drawings, by what was asked for. A diagram is asked for again when
 *  its reply is whole, and once more as it is mended then. */
const drawings = new Map<string, Promise<Drawing | undefined>>();
const KEPT = 10;

function keep(source: string, drawing: Promise<Drawing | undefined>): void {
  drawings.set(source, drawing);
  const [oldest] = drawings.keys();
  if (drawings.size > KEPT && oldest !== undefined) {
    drawings.delete(oldest);
  }
}

/** Draw a diagram, the way its source says it runs, a model's slips mended
 *  (mend-diagram.ts). `undefined` for a source Mermaid cannot read even so,
 *  which the reply then shows as the model wrote it. */
export async function draw(source: string): Promise<Drawing | undefined> {
  const kept = drawings.get(source);
  if (kept) {
    return await kept;
  }
  const drawing = mendedAndDrawn(source);
  keep(source, drawing);
  const made = await drawing;
  if (made) {
    keep(made.source, drawing);
  }
  return made;
}

/** An SVG as a picture's address. As a picture it loads nothing, its links
 *  are no links, and the page's styles do not reach into it. */
export function pictureUrl(svg: string): string {
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

/** The most a side of a saved PNG may measure: what a canvas holds in every
 *  webview, with room to spare. */
const LONGEST_SIDE = 8192;

/** A drawing as a PNG, in base64: the light one, on white, and three times as
 *  fine as on the screen — it goes into documents, and gets enlarged there. */
export async function png({ light, width, height }: Drawing): Promise<string> {
  const picture = new Image();
  picture.src = pictureUrl(light);
  await picture.decode();
  const scale = Math.min(3, LONGEST_SIDE / Math.max(width, height));
  const canvas = document.createElement("canvas");
  canvas.width = Math.round(width * scale);
  canvas.height = Math.round(height * scale);
  const context = canvas.getContext("2d");
  if (!context) {
    throw new Error("no canvas to draw on");
  }
  context.fillStyle = "white";
  context.fillRect(0, 0, canvas.width, canvas.height);
  context.drawImage(picture, 0, 0, canvas.width, canvas.height);
  return canvas.toDataURL("image/png").replace("data:image/png;base64,", "");
}
