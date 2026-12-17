// A drawing whose parts move into place from where the drawing before it had
// them: a diagram is drawn anew with every line the model adds to it, and its
// boxes would jump about otherwise. Mermaid names the parts of a drawing
// (`data-id`), so a part can be followed from one drawing to the next. The
// motion is written into the SVG itself (SMIL), which plays it as a picture:
// nothing of it runs in the page.
import { createLogger } from "@/lib/log.ts";

const log = createLogger("diagram");

/** How long the parts of a drawing take to their new places, in seconds. */
export const MOTION_S = 0.35;
/** The way they go: fast at first, then coming to rest. */
export const EASE = [0.2, 0, 0, 1] as const;
/** How long the parts that are new take to be there: they come last. */
const APPEAR_S = MOTION_S * 1.2;
/** After this long a drawing has taken the place of the one before it, in
 *  ms — with a moment to spare, since a picture plays from when it is
 *  loaded. */
export const PLAYED_MS = APPEAR_S * 1000 + 80;

const SVG = "http://www.w3.org/2000/svg";

/** What says where a shape is, and how large. */
const PLACE: Record<string, string[] | undefined> = {
  rect: ["x", "y", "width", "height"],
  image: ["x", "y", "width", "height"],
  circle: ["cx", "cy", "r"],
  ellipse: ["cx", "cy", "rx", "ry"],
  line: ["x1", "y1", "x2", "y2"],
  text: ["x", "y"],
  tspan: ["x", "y"],
  polygon: ["points"],
  polyline: ["points"],
  path: ["d"],
};
const SHAPES = Object.keys(PLACE).join(",");

const TRANSLATE = /^translate\((-?[\d.]+),\s*(-?[\d.]+)\)$/u;

function parsed(svg: string): Element {
  return new DOMParser().parseFromString(svg, "image/svg+xml").documentElement;
}

/** Whether a named element is moved as one: a shape, or a group of shapes
 *  with no named group inside. */
function whole(element: Element): boolean {
  return !element.querySelector("g[data-id]");
}

/** The parts of a drawing that are moved as one, by their names. */
function parts(root: Element): Map<string, Element> {
  const found = new Map<string, Element>();
  const seen = new Map<string, number>();
  for (const element of root.querySelectorAll<SVGElement>("[data-id]")) {
    const around = element.parentElement?.closest("[data-id]");
    // Not a group of parts, and not a shape of a part.
    if (whole(element) && !(around && whole(around))) {
      const kind = element.getAttribute("class")?.split(" ")[0] ?? "";
      const name = `${element.tagName} ${kind} ${element.dataset["id"]}`;
      // Two messages between the same two, say: told apart by their order.
      const nth = seen.get(name) ?? 0;
      seen.set(name, nth + 1);
      found.set(`${name} ${nth}`, element);
    }
  }
  return found;
}

function shapesOf(part: Element): Element[] {
  return part.matches(SHAPES) ? [part] : [...part.querySelectorAll(SHAPES)];
}

/** A value without its numbers: the commands of a path, how many points. */
function form(value: string): string {
  return value.replaceAll(/-?[\d.]+(?:e-?\d+)?/gu, "0");
}

function animation(element: Element, name: string, attributes: Record<string, string>): void {
  const animate = element.ownerDocument.createElementNS(SVG, name);
  for (const [attribute, value] of Object.entries(attributes)) {
    animate.setAttribute(attribute, value);
  }
  element.append(animate);
}

const eased = {
  dur: `${MOTION_S}s`,
  calcMode: "spline",
  keyTimes: "0;1",
  keySplines: EASE.join(" "),
};

/** A part that was not there, or not in this form: it comes up once the
 *  others are nearly in place. */
function appear(part: Element): void {
  animation(part, "animate", {
    attributeName: "opacity",
    values: `0;0;${part.getAttribute("opacity") ?? "1"}`,
    keyTimes: "0;0.5;1",
    dur: `${APPEAR_S}s`,
  });
}

/** The changes that take a part from where it was to where it is — none of
 *  them where it cannot be said how. */
function moves(before: Element, after: Element): (() => void)[] | undefined {
  const [was, is] = [before.getAttribute("transform"), after.getAttribute("transform")];
  if ((was === null) !== (is === null)) {
    return undefined;
  }
  const changes: (() => void)[] = [];
  if (was !== null && is !== null && was !== is) {
    const [from, to] = [TRANSLATE.exec(was), TRANSLATE.exec(is)];
    if (!from || !to) {
      return undefined;
    }
    changes.push(() => {
      animation(after, "animateTransform", {
        ...eased,
        attributeName: "transform",
        type: "translate",
        values: `${from[1]} ${from[2]};${to[1]} ${to[2]}`,
      });
    });
  }
  const [old, now] = [shapesOf(before), shapesOf(after)];
  if (old.length !== now.length) {
    return undefined;
  }
  for (const [i, shape] of now.entries()) {
    const earlier = old[i];
    if (earlier?.tagName !== shape.tagName) {
      return undefined;
    }
    for (const attribute of PLACE[shape.tagName] ?? []) {
      const [from, to] = [earlier.getAttribute(attribute), shape.getAttribute(attribute)];
      if (from !== to) {
        // One turns into the other little by little only where they are of
        // one form.
        if (from === null || to === null || form(from) !== form(to)) {
          return undefined;
        }
        changes.push(() => {
          animation(shape, "animate", {
            ...eased,
            attributeName: attribute,
            values: `${from};${to}`,
          });
        });
      }
    }
  }
  return changes;
}

/** The drawing `to`, its parts moving into place from where `from` had them,
 *  and the whole growing from the size of that one — or `to` as it is, where
 *  that cannot be written into it: the motion is not worth the drawing. */
export function moving(from: string, to: string): string {
  try {
    return moved(from, to);
  } catch (error) {
    log.warn("a drawing is shown without its motion", error);
    return to;
  }
}

function moved(from: string, to: string): string {
  const [before, after] = [parsed(from), parsed(to)];
  const earlier = parts(before);
  for (const [name, part] of parts(after)) {
    const was = earlier.get(name);
    const changes = was && moves(was, part);
    if (changes) {
      for (const change of changes) {
        change();
      }
    } else {
      appear(part);
    }
  }
  const [was, is] = [before.getAttribute("viewBox"), after.getAttribute("viewBox")];
  if (was !== null && is !== null && was !== is) {
    animation(after, "animate", { ...eased, attributeName: "viewBox", values: `${was};${is}` });
  }
  return new XMLSerializer().serializeToString(after);
}
