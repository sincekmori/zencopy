import { invoke } from "@tauri-apps/api/core";
import { createContext, lazy, Suspense, useContext, useState } from "react";
import ReactMarkdown, { type ExtraProps } from "react-markdown";
import remarkBreaks from "remark-breaks";
import remarkGfm from "remark-gfm";
import { DiagramComing } from "@/components/diagram-frame.tsx";
import { Button } from "@/components/ui/button.tsx";
import { Modal } from "@/components/ui/modal.tsx";
import { directionOf, directionSoFar } from "@/lib/direction-of.ts";
import { useT } from "@/lib/i18n.tsx";
import { withFence } from "mermaid-repair";

// Mermaid comes with it: a reply without a diagram loads neither.
const Diagram = lazy(async () => {
  const view = await import("@/components/diagram.tsx");
  return { default: view.Diagram };
});

// remark-breaks keeps single newlines as line breaks (chat-style, like GitHub
// comments) — without it a translated poem or list would collapse into one
// paragraph.
const remarkPlugins = [remarkGfm, remarkBreaks];

type Block = NonNullable<ExtraProps["node"]>;

/** Lays a block of a text out in the direction of its own language: that of a
 *  quoted sentence may be another one. A list is one block, its markers
 *  standing on one side, and so is a table. */
function blockDirections() {
  return (tree: { children: (Block | { type: "text" })[] }, file: { value: unknown }): void => {
    const text = String(file.value);
    for (const block of tree.children) {
      if (block.type === "element") {
        const { start, end } = block.position ?? {};
        block.properties["dir"] = directionSoFar(text.slice(start?.offset, end?.offset));
      }
    }
  };
}
const rehypePlugins = [blockDirections];

// Context, not a prop drilled through react-markdown's `components` — that
// map must stay a stable module-level object (see SourceContext below).
const LinkConfirmContext = createContext<(href: string) => void>(() => undefined);

function suppress(event: React.SyntheticEvent): void {
  event.preventDefault();
}

/** Anchors in model output: never navigate the popup webview. A click asks
 *  first, showing the real URL — link text in model output can lie, and a
 *  clicked URL's query string is an exfiltration channel for the captured
 *  content. Confirmed links go to the system browser via `open_url`, which
 *  opens https and nothing else — so a link of another kind (`http://`, the
 *  `mailto:` remark-gfm makes of a bare address) is left as its text rather
 *  than offered as a button that does nothing. The webview's own ways of
 *  following a link, which bypass the click (the context menu's Open Link, a
 *  middle click), are switched off; the navigation guard in windows.rs is
 *  the backstop. */
function SystemBrowserLink({ href, children }: React.ComponentProps<"a">): React.JSX.Element {
  const requestOpen = useContext(LinkConfirmContext);
  if (!href?.startsWith("https://")) {
    return <span>{children}</span>;
  }
  return (
    <a
      href={href}
      onClick={(event) => {
        event.preventDefault();
        requestOpen(href);
      }}
      onAuxClick={suppress}
      onContextMenu={suppress}
    >
      {children}
    </a>
  );
}

/** Asked before a link opens, with the address it really has. */
function LinkQuestion({ href, onClose }: { href: string; onClose: () => void }): React.JSX.Element {
  const t = useT();
  return (
    <Modal
      role="alertdialog"
      onClose={onClose}
      onClick={(event) => {
        if (event.target === event.currentTarget) {
          onClose(); // a press beside the card, which is all there is of the dialog
        }
      }}
      className="m-auto w-64 max-w-[calc(100vw-2rem)] overflow-visible bg-transparent backdrop:bg-background/50"
    >
      <div className="flex flex-col gap-2 rounded-xl border bg-popover p-3 text-popover-foreground shadow-xl">
        <p className="text-xs">{t.markdown.openLink}</p>
        {/* The URL stays LTR even in RTL locales — it is code, not prose. */}
        <p
          dir="ltr"
          className="max-h-24 overflow-y-auto font-mono text-[11px] break-all text-muted-foreground"
        >
          {href}
        </p>
        <div className="flex justify-end gap-1">
          <Button variant="ghost" size="sm" onClick={onClose}>
            {t.common.cancel}
          </Button>
          <Button
            size="sm"
            onClick={() => {
              void invoke("open_url", { url: href });
              onClose();
            }}
          >
            {t.markdown.open}
          </Button>
        </div>
      </div>
    </Modal>
  );
}

/** Tables scroll inside their own strip instead of overflowing the popup —
 *  the typography plugin does this for code blocks but not for tables. */
function ScrollableTable({ children, dir }: React.ComponentProps<"table">): React.JSX.Element {
  return (
    <div dir={dir} className="overflow-x-auto">
      <table>{children}</table>
    </div>
  );
}

/** Code is read from the left in every language, also where it stands in a
 *  sentence that is not. */
function Code({ className, children }: React.ComponentProps<"code">): React.JSX.Element {
  return (
    <code dir="ltr" className={className}>
      {children}
    </code>
  );
}

/** The copied content as the model was given it: the capture's template
 *  variables, of which `text` and `markup` (a formatted copy's HTML) are what
 *  was copied. Passed as the capture holds them — no second copy of a large
 *  selection is made to look through. */
type Source = Readonly<Record<string, string>>;

/** Markdown without the backslash it lets a writer put before any ASCII
 *  punctuation mark to say "this is the character itself". */
function withoutEscapes(markdown: string | undefined): string | undefined {
  return markdown?.replaceAll(/\\([!-/:-@[-`{-~])/gu, "$1");
}

/** Whether an image URL may load. Remote images in model output are an
 *  exfiltration channel — a page can tell the model to put what it knows
 *  into an image URL, and rendering that ships it off without a click. And
 *  the model knows more than the copy: the user's self-introduction, a typed
 *  instruction, the window title, file paths. So an image loads only over
 *  https and only when its URL stands, character for character, in the copied
 *  content — an address the model was handed, to which it has added nothing.
 *  A formatted copy's text is Markdown, so the text is read as Markdown:
 *  without the backslash Rust's converter writes before an `&`
 *  (`…?w=800\&h=600`), which is no part of the address — and which the
 *  page's own markup spells `&amp;`.
 *  Everything else is dropped (`data:` never gets here: react-markdown
 *  blanks it). */
function isAllowedImage(src: string, source: Source): boolean {
  return (
    src.startsWith("https://") &&
    [withoutEscapes(source["text"]), source["markup"]].some(
      (copied) => copied?.includes(src) === true,
    )
  );
}

// Context, not a prop drilled through react-markdown's `components` — that
// map must stay a stable module-level object so images don't remount (and
// refetch) on every streaming re-render.
const NO_SOURCE: Source = {};
const SourceContext = createContext(NO_SOURCE);

/** Images in model output, gated by isAllowedImage — a blocked image
 *  degrades to its alt text, silently. */
function GuardedImage({ src, alt }: React.ComponentProps<"img">): React.JSX.Element {
  const source = useContext(SourceContext);
  return typeof src === "string" && isAllowedImage(src, source) ? (
    <img src={src} alt={alt} />
  ) : (
    <span className="text-muted-foreground">{alt}</span>
  );
}

// The text while the model still writes it; nothing once it is whole.
const WritingContext = createContext<string | undefined>(undefined);

const diagramComing = <DiagramComing />;

/** A block of code — or, where it says `mermaid`, the diagram it describes,
 *  drawn as the model writes it. */
function CodeBlock({
  node,
  children,
}: React.ComponentProps<"pre"> & ExtraProps): React.JSX.Element | undefined {
  const { start, end } = node?.position ?? {};
  const written = useContext(WritingContext);
  if (written !== undefined && !written.slice(start?.offset, end?.offset).includes("\n")) {
    return undefined; // the first line, which says what it is, is still to come
  }
  const asWritten = <pre dir="ltr">{children}</pre>;
  const code = node?.children[0];
  if (code?.type !== "element" || String(code.properties["className"]) !== "language-mermaid") {
    return asWritten;
  }
  const [line] = code.children;
  // The diagram as the model wrote it: the block's text has a line end more,
  // which the renderer adds whether the last line has one or not.
  const source = line?.type === "text" ? line.value.replace(/\n$/u, "") : "";
  // A fence that is not closed yet runs to the end of what there is. Until
  // something follows the block, the diagram counts as still being written,
  // and is drawn as far as its lines are whole.
  const writing =
    written !== undefined && end?.offset !== undefined && !written.slice(end.offset).trim();
  return (
    <Suspense fallback={diagramComing}>
      <Diagram source={source} writing={writing}>
        {asWritten}
      </Diagram>
    </Suspense>
  );
}

const components = {
  a: SystemBrowserLink,
  table: ScrollableTable,
  img: GuardedImage,
  code: Code,
  pre: CodeBlock,
};

/** Model output, rendered as Markdown (GFM: tables, task lists, strikethrough),
 *  Mermaid diagrams drawn, and laid out the way its language is read, which
 *  need not be the app's own. Raw HTML in the output is never rendered —
 *  react-markdown ignores it by default. `source` is the copied content the
 *  output answers: the only remote images that load are ones whose address
 *  appears in it — and with `undefined`, none at all, which the source view
 *  relies on to show the copy itself. `writing` says that there is more of
 *  the text to come. */
export function Markdown({
  text,
  source,
  writing,
}: {
  text: string;
  source: Source | undefined;
  writing: boolean;
}): React.JSX.Element {
  const [pendingHref, setPendingHref] = useState<string | undefined>(undefined);
  const markdown = withFence(text);
  const direction = directionSoFar(markdown) ?? (writing ? undefined : directionOf(markdown));
  return (
    <>
      <div dir={direction} className="prose prose-sm max-w-none wrap-break-word">
        <SourceContext value={source ?? NO_SOURCE}>
          <LinkConfirmContext value={setPendingHref}>
            <WritingContext value={writing ? markdown : undefined}>
              <ReactMarkdown
                remarkPlugins={remarkPlugins}
                rehypePlugins={rehypePlugins}
                components={components}
              >
                {markdown}
              </ReactMarkdown>
            </WritingContext>
          </LinkConfirmContext>
        </SourceContext>
      </div>
      {pendingHref !== undefined && (
        <LinkQuestion
          href={pendingHref}
          onClose={() => {
            setPendingHref(undefined);
          }}
        />
      )}
    </>
  );
}
