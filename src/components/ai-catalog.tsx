import {
  ar,
  CatalogSettings,
  de,
  en,
  es,
  fa,
  fr,
  he,
  id,
  it,
  ja,
  ko,
  type Labels,
  pl,
  ptBR,
  ru,
  th,
  tr,
  useCatalogSettings,
  vi,
  zhHans,
  zhHant,
} from "ai-sdk-catalog-settings";
import { CATALOG_APP } from "@/lib/catalog-host.ts";
import { useLocale } from "@/lib/i18n.tsx";
import type { Locale } from "@/lib/messages/index.ts";

// The screen's own look. It reads the theme's colours (--background, --muted,
// --input, --primary, …), so it follows the app, light or dark.
import "ai-sdk-catalog-settings/styles.css";

/** The screen's words in each of the app's languages. The compiler holds this
 *  to one entry per locale: a language the library has no words for is met
 *  when it is added to the app, not on the screen, in English. */
const LABELS: Record<Locale, Labels> = {
  ar,
  de,
  en,
  es,
  fa,
  fr,
  he,
  id,
  it,
  ja,
  ko,
  pl,
  "pt-BR": ptBR,
  ru,
  th,
  tr,
  vi,
  "zh-Hans": zhHans,
  "zh-Hant": zhHant,
};

/** The providers, and the model each role uses: the settings screen of
 *  ai-sdk-catalog, on ZenCopy's config, in the app's language. It reads the
 *  config when it appears and whenever the window is looked at again, and
 *  writes each change straight to it; the API keys go to the system
 *  keychain. A module of its own because it brings the provider SDKs along:
 *  the settings window loads it once it is opened (ai-settings.tsx). */
export function AiCatalog(): React.JSX.Element {
  const locale = useLocale();
  const settings = useCatalogSettings(CATALOG_APP);
  return <CatalogSettings settings={settings} labels={LABELS[locale]} />;
}
