import { TriggerNotice } from "@/components/trigger-notice.tsx";
import { Button } from "@/components/ui/button.tsx";
import { WelcomeHero } from "@/components/welcome-hero.tsx";
import { ZenCopyMark } from "@/components/zencopy-mark.tsx";
import { useT } from "@/lib/i18n.tsx";
import { TRIGGER_KEYS, TRIGGER_MODIFIER } from "@/lib/platform.ts";

/** First-run welcome: what ZenCopy does and where copied content goes. Its
 *  one button goes on to the settings, which open on the AI tab: setting up
 *  a provider is that screen's, not asked for here. */
export function Welcome({ onStart }: { onStart: () => void }): React.JSX.Element {
  const t = useT();
  return (
    <main className="flex min-h-svh items-center justify-center bg-background">
      <div className="flex w-full max-w-md flex-col items-center gap-6 px-8 text-center">
        <span className="flex size-14 items-center justify-center rounded-2xl bg-primary text-primary-foreground">
          <ZenCopyMark className="size-7" />
        </span>
        <div>
          <h1 className="text-2xl font-semibold tracking-tight">{t.welcome.title}</h1>
          <p className="mbs-2 text-sm text-muted-foreground">{t.settings.tagline(TRIGGER_KEYS)}</p>
        </div>

        {/* The whole app in one loop: select, copy twice, popup — wordless,
            so it needs no translation. */}
        <WelcomeHero modifier={TRIGGER_MODIFIER} />

        <TriggerNotice />

        <p className="text-xs leading-relaxed text-muted-foreground">{t.ai.disclosure}</p>
        <Button onClick={onStart}>{t.welcome.start}</Button>
      </div>
    </main>
  );
}
