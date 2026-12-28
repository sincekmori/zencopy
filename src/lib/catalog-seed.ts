// The app's AI settings as plain data, for what runs the app's screens
// without the app: the screenshot harness and the demo videos.

import type { Seed } from "ai-sdk-catalog-settings";

/** What the settings screen leaves behind for one Gemini key: a Google
 *  provider that names its key, and the default role on a Gemini model —
 *  Google's alias for the newest Flash-Lite, unless the caller names another
 *  (the demo generator replays a recording against the one it was made
 *  with). */
export function geminiSeed(apiKey: string, model = "gemini-flash-lite-latest"): Seed {
  const config = {
    providers: { google: { vendor: "google", apiKey: "{env:GOOGLE_API_KEY}" } },
    roles: { default: `google:${model}` },
  };
  return {
    text: `${JSON.stringify(config, undefined, 2)}\n`,
    keys: { GOOGLE_API_KEY: apiKey },
  };
}
