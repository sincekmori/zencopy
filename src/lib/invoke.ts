import { type InvokeArgs, invoke } from "@tauri-apps/api/core";
import type * as z from "zod";
import { createLogger } from "@/lib/log.ts";

const log = createLogger("invoke");

/** Invoke a Rust command and hold its answer to `schema`. An answer of
 *  another shape is version skew between Rust and the webview — a bug, and
 *  warned about as one — but no reason to blank the screen: it is used as it
 *  came. */
export async function invokeChecked<Schema extends z.ZodType>(
  command: string,
  schema: Schema,
  args?: InvokeArgs,
): Promise<z.infer<Schema>> {
  const raw = await invoke<z.infer<Schema>>(command, args);
  const parsed = schema.safeParse(raw);
  if (!parsed.success) {
    log.warn(`${command} returned an unexpected shape; using it as-is`, parsed.error);
    return raw;
  }
  return parsed.data;
}
