import { existsSync } from "node:fs";
import { readFile, writeFile } from "node:fs/promises";
import type { AstroIntegration } from "astro";
import type { Element, ElementContent, Root } from "hast";
import { matches, select, selectAll } from "hast-util-select";
import { toString } from "hast-util-to-string";
import { h } from "hastscript";
import rehypeParse from "rehype-parse";
import rehypeRemark from "rehype-remark";
import remarkGfm from "remark-gfm";
import remarkStringify from "remark-stringify";
import { unified } from "unified";

/** A Markdown twin beside every built page — `…/index.md` next to
 *  `…/index.html` — for the readers that are coding agents: they ask for
 *  Markdown, and a page's HTML is mostly what they have no use for.
 *
 *  The twin is made from the page as it was built, not from its source: the
 *  page's own `<main>`, converted once the build is done, so it says what the
 *  page shows — every component rendered, in the page's language — and no
 *  component needs a second, Markdown rendering kept beside its first.
 *
 *  Two things lead to a twin. A request that asks for Markdown
 *  (`Accept: text/markdown`) is answered with it by the Worker (worker/index.ts);
 *  and each page names its twin in a `<link rel="alternate">`, written into
 *  its head here, which is how an agent that sends no such header finds it. */
export function markdownTwins(): AstroIntegration {
  let site: string | undefined;
  return {
    name: "markdown-twins",
    hooks: {
      "astro:config:done": ({ config }) => {
        ({ site } = config);
      },
      "astro:build:done": async ({ dir, pages, logger }) => {
        if (site === undefined) {
          throw new Error("markdown-twins: `site` is not set, and a twin's links are absolute");
        }
        const written = await Promise.all(
          pages.map(async ({ pathname }) => {
            // A page is a folder with an index.html in it; what is not (the
            // 404 page, an endpoint) has no address to be asked for at.
            const html = new URL(`${pathname}index.html`, dir);
            if (!existsSync(html)) {
              return false;
            }
            const url = new URL(pathname, site);
            const source = await readFile(html, "utf8");
            await writeFile(new URL(TWIN, html), await pageToMarkdown(source, url));
            const link = `<link rel="alternate" type="text/markdown" href="${new URL(TWIN, url).href}"/>`;
            await writeFile(html, source.replace("</head>", `${link}</head>`));
            return true;
          }),
        );
        logger.info(`${written.filter(Boolean).length} pages have a Markdown twin`);
      },
    },
  };
}

/** The file a page's twin is, beside the page's index.html (the Worker
 *  knows it by the same name). */
const TWIN = "index.md";

const htmlParser = unified().use(rehypeParse);
const markdownWriter = unified()
  .use(rehypeRemark)
  .use(remarkGfm)
  .use(remarkStringify, { bullet: "-", emphasis: "_", rule: "-" });

/** A built page as Markdown: its title, description and address up front,
 *  then what its `<main>` says. */
async function pageToMarkdown(html: string, url: URL): Promise<string> {
  const page = htmlParser.parse(html);
  const main = select("main", page);
  if (main === undefined) {
    throw new Error(`markdown-twins: ${url.href} has no <main>`);
  }
  const content: Root = { type: "root", children: rewritten(contentOf(main), url) };
  const body = withoutReferences(markdownWriter.stringify(await markdownWriter.run(content)));
  const title = textOf(select("title", page));
  const description = select('meta[name="description"]', page)?.properties["content"];
  const frontmatter = [
    `title: ${JSON.stringify(title)}`,
    ...(typeof description === "string" ? [`description: ${JSON.stringify(description)}`] : []),
    `url: ${JSON.stringify(url.href)}`,
  ];
  return `---\n${frontmatter.join("\n")}\n---\n\n${body}`;
}

/** Markdown with its character references to letters written as the letters.
 *  remark writes one where emphasis ends on punctuation and a letter follows
 *  (`**… on Mac)**&#x306E;`), since a strict parser would not close the
 *  emphasis otherwise; the twin is read as text, where the reference is only
 *  in the way. No letter is a sign of Markdown's own, so none needs its
 *  escape to mean what it says. */
function withoutReferences(markdown: string): string {
  return markdown.replaceAll(/&#x(?<code>[\dA-F]+);/gu, (reference, code: string) => {
    const character = String.fromCodePoint(Number.parseInt(code, 16));
    return /\p{L}/u.test(character) ? character : reference;
  });
}

/** What of a page's `<main>` is the page's own: on a docs page the title and
 *  the prose (around them Starlight puts what leads elsewhere), on any other
 *  page all of it. */
function contentOf(main: Element): ElementContent[] {
  const prose = select(".sl-markdown-content", main);
  if (prose === undefined) {
    return main.children;
  }
  const title = select("h1", main);
  return title === undefined ? prose.children : [title, ...prose.children];
}

/** Nodes as Markdown can say them: what is only for the eye or the hand is
 *  dropped, what a component drew is put in a plain element's words, and
 *  every address is whole, since a twin is read away from its page. */
function rewritten(nodes: ElementContent[], url: URL): ElementContent[] {
  return nodes.flatMap((node) => {
    if (node.type !== "element") {
      return node.type === "comment" ? [] : [node];
    }
    const replaced = replacement(node);
    if (replaced !== undefined) {
      return rewritten(replaced, url);
    }
    return [{ ...node, properties: absolute(node, url), children: rewritten(node.children, url) }];
  });
}

/** What says nothing in a text: code and style, the controls and links
 *  around a page's content, Starlight's link beside a heading to the heading
 *  itself, and what is hidden from the eye or from a screen reader — but for
 *  a drawing, which may be an icon with a name. */
const SILENT =
  'script, style, template, link, noscript, footer, nav, button, .sl-anchor-link, [hidden], [aria-hidden="true"]:not(svg)';

/** What stands in for an element, or `undefined` for one that stays. */
function replacement(node: Element): ElementContent[] | undefined {
  if (matches(SILENT, node)) {
    return [];
  }
  // An aside's title is its label: the paragraph that shows it is hidden
  // from a screen reader.
  if (matches(".starlight-aside", node)) {
    const label = node.properties["ariaLabel"];
    const said = select(".starlight-aside__content", node)?.children ?? [];
    const title = typeof label === "string" ? [h("p", h("strong", label))] : [];
    return [h("blockquote", [...title, ...said])];
  }
  if (node.tagName === "starlight-tabs") {
    return [tabsAsList(node)];
  }
  if (matches(".expressive-code", node)) {
    return codeBlock(node);
  }
  // An icon the reader is to find on the screen carries its name as a title;
  // any other drawing is decoration.
  if (node.tagName === "svg") {
    const name = textOf(select("title", node));
    return name === "" ? [] : [h("strong", name)];
  }
  // A video is its file's address, under the words the page offers a
  // browser that cannot play it.
  if (node.tagName === "video" && typeof node.properties["src"] === "string") {
    const words = textOf(node).trim();
    const { src } = node.properties;
    return [h("p", h("a", { href: src }, words === "" ? src : words))];
  }
  return undefined;
}

/** Tabs as a list: each tab's label, then what its panel holds. */
function tabsAsList(tabs: Element): Element {
  const labels = selectAll('[role="tab"]', tabs);
  const panels = selectAll('[role="tabpanel"]', tabs);
  return h(
    "ul",
    panels.map((panel, index) =>
      h("li", [h("p", textOf(labels[index]).trim()), ...panel.children]),
    ),
  );
}

/** A code frame as a plain block of code in its language, under its file's
 *  name where the frame shows one. */
function codeBlock(frame: Element): ElementContent[] {
  const pre = select("pre", frame);
  if (pre === undefined) {
    return [];
  }
  const language = pre.properties["dataLanguage"];
  const code = selectAll(".ec-line", pre)
    .map((line) => textOf(line))
    .join("\n");
  const name = textOf(select("figcaption .title", frame)).trim();
  const className = typeof language === "string" ? [`language-${language}`] : [];
  return [
    ...(name === "" ? [] : [h("p", h("code", name))]),
    h("pre", h("code", { className }, code)),
  ];
}

/** An element's properties with its address made whole. */
function absolute(node: Element, url: URL): Element["properties"] {
  if (node.tagName !== "a" && node.tagName !== "img") {
    return node.properties;
  }
  const key = node.tagName === "a" ? "href" : "src";
  const address = node.properties[key];
  return typeof address === "string"
    ? { ...node.properties, [key]: new URL(address, url).href }
    : node.properties;
}

/** All the text under an element, as it stands; none where there is no
 *  element. */
function textOf(node: Element | undefined): string {
  return node === undefined ? "" : toString(node);
}
