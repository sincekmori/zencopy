// The zencopy.app Worker: static assets, plus server-side language
// negotiation for the bare domain. "/" used to be a client-side redirect
// page carrying `noindex` — a contentless page in the index is noise, but a
// long-lived noindex root also degrades how search engines treat links to
// the bare domain. Since the site runs on a Worker, the server CAN read
// Accept-Language: "/" answers with a 302 to the best-matching locale
// (by the app's own rule for a language tag, src/lib/locale-tag.ts), and the
// noindex page is gone.
//
// A page is also to be had as Markdown, at the page's own address: a request
// that asks for it (`Accept: text/markdown`, which coding agents send) gets
// the twin the build wrote beside the page (../src/lib/markdown-twins.ts) in
// place of the HTML. Which of the two a page's address answers with depends
// on the request alone, and both say so (`Vary: Accept`).
//
// Every other path is served from the built assets as it is, including
// Starlight's 404 page (`notFoundHandling` in cloudflare.config.ts).
import { matchLocaleTag } from "../../src/lib/locale-tag.ts";
import { LANDING_LOCALES } from "../src/components/landing-copy.ts";

// Every locale INCLUDING en: the old client-side picker excluded en from the
// candidates, so a visitor preferring English with a supported second
// language was sent to the second language. Here English wins when it wins.
const CODES = LANDING_LOCALES.map((entry) => entry.code);

/** What a header that lists alternatives names, each with its weight
 *  (RFC 9110 q-values; none stated is 1). */
function weighted(header: string): { value: string; q: number }[] {
  return header
    .split(",")
    .map((part) => {
      const [value = "", ...params] = part.trim().split(";");
      const q = params
        .map((param) => param.trim())
        .find((param) => param.startsWith("q="))
        ?.slice(2);
      return { value: value.trim(), q: q === undefined ? 1 : Number(q) || 0 };
    })
    .filter((entry) => entry.value !== "");
}

/** Accept-Language tags in preference order. */
function preferredTags(header: string): string[] {
  return weighted(header)
    .filter((entry) => entry.q > 0)
    .toSorted((a, b) => b.q - a.q)
    .map((entry) => entry.value);
}

/** The redirect target for a request to "/": first matching locale, else the
 *  x-default (/en/, which carries a visible language selector). */
export function localePathFor(acceptLanguage: string): string {
  for (const tag of preferredTags(acceptLanguage)) {
    const code = matchLocaleTag(tag, CODES);
    if (code !== undefined) {
      return `/${code}/`;
    }
  }
  return "/en/";
}

/** Whether a request would rather have a page as Markdown than as HTML: its
 *  Accept header names text/markdown, and gives it no less weight than
 *  text/html — the agents that ask for Markdown mostly name both at the same
 *  weight, Markdown first. A wildcard names nothing: every browser sends one. */
function prefersMarkdown(accept: string): boolean {
  const weights = new Map(weighted(accept).map((entry) => [entry.value.toLowerCase(), entry.q]));
  const markdown = weights.get("text/markdown") ?? 0;
  return markdown > 0 && markdown >= (weights.get("text/html") ?? 0);
}

interface Env {
  ASSETS: { fetch: (request: Request) => Promise<Response> };
}

/** The file a page's Markdown twin is, in the page's folder. */
const TWIN = "index.md";

/** A response that is there to be used: the thing itself, or the word that
 *  the copy the client holds is still good. */
function found(response: Response): boolean {
  return response.ok || response.status === 304;
}

/** A response with these headers set, where it is there to be used; any
 *  other (a 404, a redirect) goes out as it came. */
function withHeaders(response: Response, added: Record<string, string>): Response {
  if (!found(response)) {
    return response;
  }
  const copy = new Response(response.body, response);
  for (const [name, value] of Object.entries(added)) {
    copy.headers.set(name, value);
  }
  return copy;
}

/** What a twin says of itself: that it is Markdown, and which page it is the
 *  other form of — so that a search engine lists the page and not its copy. */
function twinHeaders(pagePath: string): Record<string, string> {
  return {
    "content-type": "text/markdown; charset=utf-8",
    link: `<${pagePath}>; rel="canonical"`,
  };
}

/** A page, in the form the request prefers: its Markdown twin where the
 *  request asks for Markdown and the page has one, else the page itself,
 *  which then names the twin. Either form says that it depends on what the
 *  request accepts, so that no cache hands one reader's form to another. */
async function page(request: Request, url: URL, env: Env): Promise<Response> {
  const twin = `${url.pathname}${TWIN}`;
  if (prefersMarkdown(request.headers.get("accept") ?? "")) {
    const markdown = await env.ASSETS.fetch(new Request(new URL(twin, url), request));
    if (found(markdown)) {
      return withHeaders(markdown, {
        ...twinHeaders(url.pathname),
        "content-location": twin,
        vary: "accept",
      });
    }
  }
  return withHeaders(await env.ASSETS.fetch(request), {
    link: `<${twin}>; rel="alternate"; type="text/markdown"`,
    vary: "accept",
  });
}

/** A twin asked for at its own address. */
async function twinItself(request: Request, url: URL, env: Env): Promise<Response> {
  return withHeaders(
    await env.ASSETS.fetch(request),
    twinHeaders(url.pathname.slice(0, -TWIN.length)),
  );
}

const worker = {
  fetch(request: Request, env: Env): Promise<Response> | Response {
    const url = new URL(request.url);
    if (url.pathname === "/") {
      return new Response(undefined, {
        status: 302,
        headers: {
          location: localePathFor(request.headers.get("accept-language") ?? ""),
          // The answer depends on the header, and must never be pinned to one
          // visitor's language by a cache along the way.
          vary: "accept-language",
          "cache-control": "no-store",
        },
      });
    }
    const read = request.method === "GET" || request.method === "HEAD";
    // A page's address ends in a slash; anything else is a file.
    if (read && url.pathname.endsWith("/")) {
      return page(request, url, env);
    }
    if (read && url.pathname.endsWith(`/${TWIN}`)) {
      return twinItself(request, url, env);
    }
    return env.ASSETS.fetch(request);
  },
};

export default worker;
