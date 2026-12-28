import { lazy, Suspense, useState } from "react";
import { useT } from "@/lib/i18n.tsx";
import { useWindowOpen } from "@/lib/use-tauri-event.ts";

// The settings screen itself is ai-sdk-catalog-settings', and with it come
// the provider SDKs: loaded when the window is first opened, never at
// startup, when the window is created hidden and nobody has asked for it.
const AiCatalog = lazy(async () => {
  const { AiCatalog: screen } = await import("@/components/ai-catalog.tsx");
  return { default: screen };
});

/** What stands where the screen will be while its code arrives. */
const LOADING = <div className="min-h-24" aria-busy="true" />;

export function AiSettings(): React.JSX.Element {
  const t = useT();
  // The settings window hides on close instead of being destroyed: once the
  // screen is there it stays, with whatever is being typed into it.
  const open = useWindowOpen();
  const [shown, setShown] = useState(false);
  if (open && !shown) {
    setShown(true);
  }

  return (
    // The screen brings its own two headings, "Providers" and "Model
    // assignments": the card has none of its own, and theirs are set to the
    // size and weight of the other cards' headings.
    <section className="flex flex-col gap-4 rounded-xl border bg-card p-6 [--acs-title-size:0.875rem] [--acs-title-weight:500]">
      {shown ? (
        <Suspense fallback={LOADING}>
          <AiCatalog />
        </Suspense>
      ) : undefined}

      <p className="text-[11px] leading-relaxed text-muted-foreground/80">{t.ai.disclosure}</p>
    </section>
  );
}
