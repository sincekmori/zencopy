import { createLogger, errorMessage } from "@/lib/log.ts";
import type { Messages } from "@/lib/messages/types.ts";
import { PromptErrorSchema } from "@/lib/prompts.ts";

const log = createLogger("prompts-settings");

/** Localize a prompt failure; anything not shaped like a PromptError (a
 *  network error, a bug, a folder that refuses a write) falls back to the
 *  one sentence there is for every other failure, with the reason as it
 *  came. */
function promptErrorText(t: Messages, error: unknown): string {
  const parsed = PromptErrorSchema.safeParse(error);
  if (!parsed.success) {
    return t.prompts.failed(errorMessage(error).slice(0, 200));
  }
  const detail = parsed.data.detail ?? "";
  switch (parsed.data.code) {
    case "not-a-prompt": {
      return t.prompts.importNotAPrompt;
    }
    case "no-label": {
      return t.prompts.importNoLabel;
    }
    case "label-exists": {
      return t.prompts.labelExists(detail);
    }
    case "file-too-large": {
      return t.prompts.importTooLarge;
    }
    case "exists": {
      return t.prompts.folderExists(detail);
    }
    case "own": {
      return t.prompts.folderOwn;
    }
    case "overlaps": {
      return t.prompts.folderOverlaps(detail);
    }
    case "repository-plain": {
      return t.prompts.repositoryPlain;
    }
    default: {
      return t.prompts.failed((detail === "" ? parsed.data.code : detail).slice(0, 200));
    }
  }
}

/** Run something the prompts tab asked for. A failure is logged and comes
 *  back as the sentence to show for it; success comes back as nothing to
 *  show. */
export async function failure(
  t: Messages,
  what: string,
  run: () => Promise<unknown>,
): Promise<string | undefined> {
  try {
    await run();
    return undefined;
  } catch (error) {
    log.error(`${what} failed`, error);
    return promptErrorText(t, error);
  }
}
