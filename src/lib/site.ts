import { invoke } from "@tauri-apps/api/core";
import type { Locale } from "@/lib/messages/index.ts";

/** Absolute URL of a page on zencopy.app in the given UI language.
 *
 *  The site carries every app locale under /<code>/, the code in lower case
 *  (`pt-br`, `zh-hans`); the bare root only auto-redirects by browser
 *  language. */
function siteUrl(locale: Locale, path = ""): string {
  return `https://zencopy.app/${locale.toLowerCase()}/${path}`;
}

/** Open a page of zencopy.app in the given UI language — `path` under that
 *  language's part of the site, with whatever follows it — in the system
 *  browser. */
export function openSite(locale: Locale, path = ""): void {
  void invoke("open_url", { url: siteUrl(locale, path) });
}
