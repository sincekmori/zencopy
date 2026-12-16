import { invoke } from "@tauri-apps/api/core";
import { Download, Maximize2, Minimize2 } from "lucide-react";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { DIAGRAM_BOX, DIAGRAM_PLACE, DiagramComing } from "@/components/diagram-frame.tsx";
import { Button } from "@/components/ui/button.tsx";
import { Modal } from "@/components/ui/modal.tsx";
import { draw, type Drawing, pictureUrl, png } from "@/lib/diagram.ts";
import { useT } from "@/lib/i18n.tsx";
import { createLogger } from "@/lib/log.ts";
import { useTauriEvent, WINDOW_CLOSED } from "@/lib/use-tauri-event.ts";
import { cn } from "@/lib/utils.ts";

const log = createLogger("diagram");

/** The smallest a diagram is first shown on the whole screen: its text as
 *  large as the smallest the app sets (12 px, its own being 14). */
const LEGIBLE = 12 / 14;
/** The largest one is first shown: a few boxes are not blown up to posters. */
const LARGEST = 2;
/** How far one can zoom in. */
const CLOSEST = 4;

interface Size {
  width: number;
  height: number;
}

/** The room inside an element, as it changes; unknown until it is laid out. */
function useRoom(ref: React.RefObject<HTMLElement | null>): Size | undefined {
  const [room, setRoom] = useState<Size | undefined>(undefined);
  useEffect(() => {
    const element = ref.current;
    if (!element) {
      return;
    }
    const observer = new ResizeObserver(([entry]) => {
      if (entry) {
        setRoom({ width: entry.contentRect.width, height: entry.contentRect.height });
      }
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [ref]);
  return room;
}

/** A drawing at `scale` times its own size, in the colours of the theme that
 *  is on. */
function Picture({
  drawing,
  scale,
  className,
}: {
  drawing: Drawing;
  scale: number;
  className: string;
}): React.JSX.Element {
  const t = useT();
  const shared = {
    width: drawing.width * scale,
    height: drawing.height * scale,
    draggable: false,
  };
  return (
    <>
      <img
        {...shared}
        src={pictureUrl(drawing.light)}
        alt={t.markdown.diagram}
        className={cn("dark:hidden", className)}
      />
      <img
        {...shared}
        src={pictureUrl(drawing.dark)}
        alt={t.markdown.diagram}
        className={cn("hidden dark:block", className)}
      />
    </>
  );
}

/** Save a drawing to the Downloads folder; the file browser then shows it. */
async function save(drawing: Drawing, format: "png" | "svg"): Promise<void> {
  try {
    const data = format === "png" ? await png(drawing) : drawing.light;
    await invoke("save_diagram", { format, data });
  } catch (error) {
    log.error(`saving as ${format} failed`, error);
  }
}

/** A diagram on the whole screen: the window has grown to it, and this covers
 *  all of the window. It opens as large as it fits — or, where its text would
 *  be too small to read that way, at a size to read and scroll. A press goes
 *  from there to the whole of it and back, to the spot pressed; a pinch, or
 *  Ctrl/⌘ and the wheel, to any size between; dragging moves it. */
function Viewer({
  drawing,
  shown,
  onClose,
}: {
  drawing: Drawing;
  /** Whether the window has the size to show it at. */
  shown: boolean;
  onClose: () => void;
}): React.JSX.Element {
  const t = useT();
  const paneRef = useRef<HTMLDivElement>(null);
  const pictureRef = useRef<HTMLButtonElement>(null);
  const room = useRoom(paneRef);
  // The size the user chose, as a multiple of the drawing's own; until then
  // it follows the window.
  const [zoom, setZoom] = useState<number | undefined>(undefined);
  const drag = useRef({ x: 0, y: 0, held: false, moved: false });

  const whole = room
    ? Math.min(room.width / drawing.width, room.height / drawing.height, LARGEST)
    : 0;
  const scale = zoom ?? Math.max(whole, LEGIBLE);
  const zoomedIn = scale > whole * 1.01;

  // Zoom, the spot of the picture under the pointer staying under it.
  const zoomTo = (next: number, at: { clientX: number; clientY: number }): void => {
    const pane = paneRef.current;
    const picture = pictureRef.current;
    if (!pane || !picture) {
      return;
    }
    const before = picture.getBoundingClientRect();
    const across = (at.clientX - before.left) / before.width;
    const down = (at.clientY - before.top) / before.height;
    const farthest = Math.min(whole, 1);
    flushSync(() => {
      setZoom(Math.min(Math.max(next, farthest), CLOSEST));
    });
    const after = picture.getBoundingClientRect();
    pane.scrollBy(
      after.left + across * after.width - at.clientX,
      after.top + down * after.height - at.clientY,
    );
  };

  // Enter zooms, the arrows scroll — where the first of the buttons, which is
  // what a dialog gives the focus to, would save a file.
  useEffect(() => {
    pictureRef.current?.focus({ preventScroll: true });
  }, []);
  // The window was closed from outside, with this on it.
  useTauriEvent(WINDOW_CLOSED, onClose);

  // Not React's onWheel, which cannot keep the page from scrolling as well.
  const onWheel = useEffectEvent((event: WheelEvent): void => {
    // A pinch on a trackpad comes as this, too: the wheel, with Ctrl.
    if (!event.ctrlKey && !event.metaKey) {
      return;
    }
    event.preventDefault();
    // A notch of a mouse wheel says 100 or more, a pinch a few at a time.
    const step = Math.min(Math.max(event.deltaY, -25), 25);
    zoomTo(scale * Math.exp(-step / 100), event);
  });
  useEffect(() => {
    const pane = paneRef.current;
    pane?.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      pane?.removeEventListener("wheel", onWheel);
    };
  }, []);

  return (
    <Modal
      data-full-screen
      aria-label={t.markdown.diagram}
      onClose={onClose}
      onCancel={(event) => {
        event.preventDefault(); // Escape: the window has to shrink first
        onClose();
      }}
      className={cn(
        "fixed inset-0 size-full max-h-none max-w-none flex-col overflow-hidden rounded-xl border bg-popover text-popover-foreground open:flex",
        shown ? "animate-in fade-in" : "opacity-0",
      )}
    >
      <div className="flex shrink-0 justify-end gap-1 p-2 text-muted-foreground">
        {(["png", "svg"] as const).map((format) => (
          <Button
            key={format}
            variant="ghost"
            size="sm"
            title={t.markdown.saveAs(format.toUpperCase())}
            aria-label={t.markdown.saveAs(format.toUpperCase())}
            onClick={() => {
              void save(drawing, format);
            }}
          >
            <Download />
            {format.toUpperCase()}
          </Button>
        ))}
        <Button
          variant="ghost"
          size="sm"
          title={t.markdown.exitFullScreen}
          aria-label={t.markdown.exitFullScreen}
          onClick={onClose}
        >
          <Minimize2 />
        </Button>
      </div>
      <div
        ref={paneRef}
        className="flex min-h-0 flex-1 overflow-auto p-6 pbs-2"
        onPointerDown={(event) => {
          const held = event.button === 0 && event.pointerType === "mouse";
          drag.current = { x: event.clientX, y: event.clientY, held, moved: false };
        }}
        onPointerMove={(event) => {
          const from = drag.current;
          const across = from.x - event.clientX;
          const down = from.y - event.clientY;
          if (!from.held || (!from.moved && Math.hypot(across, down) < 4)) {
            return;
          }
          event.currentTarget.setPointerCapture(event.pointerId);
          event.currentTarget.scrollBy(across, down);
          drag.current = { x: event.clientX, y: event.clientY, held: true, moved: true };
        }}
        onPointerUp={() => {
          drag.current.held = false;
        }}
      >
        <button
          ref={pictureRef}
          type="button"
          className={cn(
            "m-auto shrink-0 rounded-lg outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 active:cursor-grabbing",
            zoomedIn ? "cursor-zoom-out" : "cursor-zoom-in",
          )}
          onClick={(event) => {
            // The release that ends a drag is no press.
            if (drag.current.moved) {
              return;
            }
            zoomTo(zoomedIn ? whole : Math.max(whole * 2, 1), event);
          }}
        >
          <Picture drawing={drawing} scale={scale} className="max-w-none select-none" />
        </button>
      </div>
    </Modal>
  );
}

/** A Mermaid diagram in a reply: as large as its text is the reply's, or as
 *  fits the reply's width. The whole of it is the button that shows the same
 *  drawing on the whole screen, as the glyph in its corner says. `children` is
 *  the block as the model wrote it, for one that is no diagram. */
export function Diagram({
  source,
  children,
}: {
  source: string;
  children: React.JSX.Element;
}): React.JSX.Element {
  const t = useT();
  const [drawing, setDrawing] = useState<Drawing | "unreadable" | undefined>(undefined);
  // Whether the drawing is on the whole screen — or the window on its way to
  // that size or back, with nothing to be seen on it: whatever was laid out
  // for one size would flash up at the other.
  const [viewer, setViewer] = useState<"growing" | "open" | "shrinking" | undefined>(undefined);

  useEffect(() => {
    let stale = false;
    void (async () => {
      const drawn = await draw(source);
      if (!stale) {
        setDrawing(drawn ?? "unreadable");
      }
    })();
    return () => {
      stale = true;
    };
  }, [source]);

  // The window grows for the viewer and goes back with it — also when the
  // reply goes away under it, for that of a new copy.
  const expanded = viewer === "growing" || viewer === "open";
  useEffect(() => {
    if (!expanded) {
      return;
    }
    void invoke("expand_popup", { expanded: true });
    return () => {
      void invoke("expand_popup", { expanded: false });
    };
  }, [expanded]);
  const resizing = viewer === "growing" || viewer === "shrinking";
  useEffect(() => {
    if (!resizing) {
      return;
    }
    const settle = (): void => {
      setViewer((now) => (now === "growing" ? "open" : undefined));
    };
    globalThis.addEventListener("resize", settle);
    // Not every window changes: one can be as large as the screen already, and
    // a window manager may have its own idea. What there is, is shown then.
    const patience = setTimeout(settle, 300);
    return () => {
      globalThis.removeEventListener("resize", settle);
      clearTimeout(patience);
    };
  }, [resizing]);

  if (!drawing) {
    return <DiagramComing />;
  }
  if (drawing === "unreadable") {
    return children;
  }
  return (
    <div className={DIAGRAM_PLACE}>
      <button
        type="button"
        aria-label={t.markdown.fullScreen}
        className={cn(
          DIAGRAM_BOX,
          "group relative cursor-zoom-in transition-colors outline-none hover:border-ring focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50",
        )}
        onClick={() => {
          setViewer("growing");
        }}
      >
        <Picture drawing={drawing} scale={1} className="h-auto max-w-full" />
        {/* Within the box's margin, so that it covers nothing of a diagram. */}
        <span
          title={t.markdown.fullScreen}
          className="absolute inset-e-1.5 inset-bs-1.5 text-muted-foreground/70 transition-colors group-hover:text-foreground group-focus-visible:text-foreground"
        >
          <Maximize2 className="size-3.5" />
        </span>
      </button>
      {viewer && (
        <Viewer
          drawing={drawing}
          shown={viewer === "open"}
          onClose={() => {
            setViewer("shrinking");
          }}
        />
      )}
    </div>
  );
}
