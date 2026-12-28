import type { AppSpec, Host } from "ai-sdk-catalog-settings";
import { tauriHost } from "ai-sdk-catalog-settings/tauri";

/** Where the AI settings are kept, as the settings screen and every run reach
 *  them: ai-sdk-catalog.json in the app's config dir, and the API keys it
 *  names in the system keychain — both through the settings plugin
 *  (tauri-plugin-ai-sdk-catalog), which is IO only. What the file means is
 *  read on this side, by ai-sdk-catalog.
 *
 *  Requests to a provider leave from the webview's own `fetch`, as they
 *  always have, and it is looked up when a request is made: the screenshot
 *  harness swaps it. */
export const catalogHost: Host = tauriHost();

/** What ZenCopy tells the settings library, for its screen and for every run
 *  alike, so that the two judge a config the same: where it is, and no role
 *  besides the default one, which the library has in every app. A prompt's
 *  own role is the user's vocabulary, written into the config as JSON. One
 *  object for a window's lifetime: the screen reads again when it changes. */
export const CATALOG_APP: AppSpec = { host: catalogHost };
