import { bindings, defineConfig } from "cf/config";

export default defineConfig({
  worker: {
    name: "zencopy",
    compatibilityDate: "2026-07-21",
    entrypoint: "index.ts",
    assets: {
      // Serve Starlight's 404.html for unknown paths.
      notFoundHandling: "404-page",
      // The Worker sees a request before the assets do where it has something
      // to say: at "/", at a page (a path that ends in a slash) and at a
      // page's Markdown twin. For "/" that is required for the redirect to
      // work in real browsers: for NAVIGATION requests (Sec-Fetch-Mode:
      // navigate) that match no asset, the assets layer serves the 404 page
      // itself without ever invoking the Worker — curl gets the 302 while a
      // browser gets 404.
      runWorkerFirst: ["/", "/*/", "/*/index.md"],
    },
    // A custom domain: the zone lives in the same Cloudflare account as the
    // Worker, and attaches by being named here.
    domains: ["zencopy.app"],
    env: { ASSETS: bindings.assets() },
  },
});
