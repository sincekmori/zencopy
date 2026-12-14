import { cloudflare } from "@cloudflare/vite-plugin";
import { defineConfig } from "vite";

// The build of the Worker, which `cf` runs. The site as Astro built it,
// ../dist, is this build's public folder: Vite copies it into the output as
// it is, and that is what the Worker has for static assets
// (cloudflare.config.ts has no setting for a folder of them).
export default defineConfig({
  publicDir: "../dist",
  plugins: [cloudflare()],
});
