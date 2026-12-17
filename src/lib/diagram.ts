// Drawing a reply's Mermaid diagrams. Mermaid comes in with this module, and
// this module with the first diagram (markdown.tsx loads it lazily), so a
// reply without one never waits for either.
import { createMermaid, MermaidError, type RenderResult } from "mermaid";
import { type DiagramRepair, repairDiagram } from "mermaid-repair";
import { createLogger } from "@/lib/log.ts";

const log = createLogger("diagram");

/** A diagram, drawn once for each of the app's themes: two SVGs that differ
 *  in their colours alone. The size is the one it asks for, in CSS px — its
 *  text is then as large as the reply's. */
export interface Drawing {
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
  return { light: finished(light), dark: finished(dark), width, height };
}

/** A diagram as it was drawn, a model's slips repaired — or refused. */
type Repair = DiagramRepair<Drawing>;

async function repairedAnew(source: string): Promise<Repair> {
  const repair = await repairDiagram(source, { mermaid, draw: drawn });
  if (!repair.ok) {
    // The kind of error and no more: its message quotes the diagram, which is
    // made of what was copied.
    const { error } = repair;
    log.warn(`not drawn: ${error instanceof MermaidError ? error.code : "unknown error"}`);
  }
  return repair;
}

/** The last repairs, by what was asked for. A diagram is asked for again when
 *  its reply is whole, and once more as it is repaired then. */
const repairs = new Map<string, Promise<Repair>>();
const KEPT = 10;

function keep(source: string, repair: Promise<Repair>): void {
  repairs.set(source, repair);
  const [oldest] = repairs.keys();
  if (repairs.size > KEPT && oldest !== undefined) {
    repairs.delete(oldest);
  }
}

/** Repair and draw a diagram, the way its source says it runs
 *  (mermaid-repair). One Mermaid cannot read even so comes back refused. */
export async function repaired(source: string): Promise<Repair> {
  const kept = repairs.get(source);
  if (kept) {
    return await kept;
  }
  const repair = repairedAnew(source);
  keep(source, repair);
  const made = await repair;
  if (made.ok) {
    keep(made.source, repair);
  }
  return made;
}

/** The drawing of a diagram, a model's slips repaired. `undefined` for a
 *  source Mermaid cannot read even so, which the reply then shows as the model
 *  wrote it. */
export async function draw(source: string): Promise<Drawing | undefined> {
  const repair = await repaired(source);
  return repair.ok ? repair.drawing : undefined;
}

/** A diagram the model is still writing, drawn as far as its lines go
 *  (mermaid-repair). `undefined` while there is too little of it to show: a
 *  drawing says something from its second part on, and Mermaid names each of
 *  them (`data-id`). */
async function drawUnfinished(source: string): Promise<Drawing | undefined> {
  const repair = await repairDiagram(source, { mermaid, draw: drawn, unfinished: true });
  return repair.ok && repair.drawing.light.split(" data-id=").length > 2
    ? repair.drawing
    : undefined;
}

/** The least time a drawing of a diagram that is being written is on show
 *  before the next takes its place, in ms: it is looked at meanwhile. */
const STEP_MS = 600;

/** Draws a diagram while the model writes it. `write` takes what there is of
 *  it, each time more, and `show` is given the drawings: one at a time and of
 *  the latest text only — a computer too slow for every line skips lines
 *  rather than falls behind — and each on show for a while before the next. */
export function sketching(show: (drawing: Drawing) => void): {
  write: (source: string) => void;
  stop: () => void;
} {
  let latest: string | undefined;
  let busy = false;
  let stopped = false;
  let shownAt = Number.NEGATIVE_INFINITY;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const step = async (source: string): Promise<void> => {
    busy = true;
    try {
      const drawing = await drawUnfinished(source);
      if (drawing && !stopped) {
        shownAt = performance.now();
        show(drawing);
      }
    } finally {
      busy = false;
      plan();
    }
  };
  // The next drawing, where there is more to draw and no drawing under way.
  function plan(): void {
    if (latest === undefined || busy || stopped || timer !== undefined) {
      return;
    }
    timer = setTimeout(
      () => {
        timer = undefined;
        const source = latest;
        latest = undefined;
        if (source !== undefined) {
          void step(source);
        }
      },
      Math.max(0, shownAt + STEP_MS - performance.now()),
    );
  }
  return {
    write(source) {
      latest = source;
      plan();
    },
    stop() {
      stopped = true;
      clearTimeout(timer);
    },
  };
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
