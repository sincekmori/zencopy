// The app's own update, as the windows see it. Rust does the work
// (src-tauri/src/updates.rs): it looks for a newer version when the app
// starts and once a day, downloads it in the background, and installs it when
// the app next starts. Here is what it says of that, and the two things a
// window may ask for: a look now, and the restart now.

import { invoke } from "@tauri-apps/api/core";
import * as z from "zod";
import { invokeChecked } from "@/lib/invoke.ts";
import { createLogger } from "@/lib/log.ts";
import { useLiveValue } from "@/lib/use-tauri-event.ts";

const log = createLogger("updater");

/** What Rust says of the update (`Status` in updates.rs): the newer version
 *  as far as the app has come with it — `available` while its download is
 *  under way or has failed, `ready` once an app restart installs it — and how
 *  the last look for one went, which answers "is there an update?" for as
 *  long as none is on offer. */
const NoUpdateSchema = z.object({ phase: z.literal("none") });
const OfferedUpdateSchema = z.object({
  phase: z.enum(["available", "ready", "installing"]),
  version: z.string(),
});
const UpdateStatusSchema = z.object({
  update: z.discriminatedUnion("phase", [NoUpdateSchema, OfferedUpdateSchema]),
  check: z.enum(["idle", "checking", "upToDate", "failed"]),
});
type UpdateStatus = z.infer<typeof UpdateStatusSchema>;

const NOTHING: UpdateStatus = { update: { phase: "none" }, check: "idle" };

async function status(): Promise<UpdateStatus> {
  try {
    return await invokeChecked("update_state", UpdateStatusSchema);
  } catch (error) {
    log.warn("update state unavailable", error);
    return NOTHING;
  }
}

/** What Rust holds when the window loads, then what it says from then on
 *  (`update-state`). */
function useUpdateStatus(): UpdateStatus {
  const [value] = useLiveValue(status, "update-state", NOTHING);
  return value;
}

function ask(command: string): void {
  void (async () => {
    try {
      await invoke(command);
    } catch (error) {
      log.warn(`${command} failed`, error);
    }
  })();
}

/** Look for an update now. A no-op while a look is under way. */
function check(): void {
  ask("check_update");
}

/** Install the update on offer now, and go on as the new version. */
function install(): void {
  ask("install_update");
}

/** The About window's view of the update, and its only control surface. */
export function useUpdateManager(): {
  update: UpdateStatus["update"];
  checkStatus: UpdateStatus["check"];
  install: () => void;
  check: () => void;
} {
  const { update, check: checkStatus } = useUpdateStatus();
  return { update, checkStatus, install, check };
}

/** The pending update's version, for the popup's footer hint. */
export function useUpdateVersion(): string | undefined {
  const { update } = useUpdateStatus();
  return update.phase === "none" ? undefined : update.version;
}
