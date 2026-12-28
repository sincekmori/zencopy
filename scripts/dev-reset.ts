#!/usr/bin/env bun
// Reset the local ZenCopy environment to a clean first-run state.
// Cross-platform: macOS, Linux, and Windows (run with `bun scripts/dev-reset.ts`,
// or `bun run dev-reset`; node-compat APIs only, so @types/node covers it).
//
// Removes, wholesale (directories, not file lists, so the reset stays complete
// as future versions add files):
//   - the config dir (ai-sdk-catalog.json, prompts/ with zencopy.json)
//   - the API keys of the AI settings, which no directory holds: they are in the
//     system keychain, under the app's identifier
//   - the data dir (settings.json store), the copies of added repositories, webview storage, and caches
//   - the log dir
//   - the autostart artifact (LaunchAgent plist / autostart .desktop / registry Run values)
//   - Linux: the copycopy GNOME Shell extension (disabled first, then deleted)
//
// The app re-creates all of it on the next launch — including the Welcome flow.
// Pass -y / --yes to skip the confirmation prompt.

import { spawnSync } from "node:child_process";
import { existsSync, rmSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline/promises";
import { xdgDir } from "./xdg.ts";

const IDENTIFIER = "app.zencopy";
const PRODUCT = "ZenCopy";
const GNOME_EXT_UUID = "copycopy@sincekmori.github.io";
// auto-launch (tauri-plugin-autostart) writes the app name as a value under
// both of these; StartupApproved carries the Task Manager enable/disable bit.
const WINDOWS_RUN_KEYS = [
  String.raw`HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run`,
  String.raw`HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run`,
];

const home = homedir();
const assumeYes = process.argv.includes("-y") || process.argv.includes("--yes");

function run(command: string, args: string[]): { ok: boolean; stdout: string } {
  const result = spawnSync(command, args, { encoding: "utf8" });
  return { ok: result.status === 0, stdout: result.stdout ?? "" };
}

/** One thing the reset deletes: a path, a Windows registry value, or the
 *  keys in the system keychain. */
interface Target {
  label: string;
  exists: () => boolean;
  remove: () => void;
}

function pathTarget(path: string): Target {
  return {
    label: path,
    exists: () => existsSync(path),
    remove: () => {
      rmSync(path, { recursive: true, force: true });
    },
  };
}

function registryValueTarget(key: string, value: string): Target {
  return {
    label: `registry: ${key} → ${value}`,
    exists: () => run("reg", ["query", key, "/v", value]).ok,
    remove: () => {
      if (!run("reg", ["delete", key, "/v", value, "/f"]).ok) {
        console.error(`warning: could not delete registry value ${value} under ${key}`);
      }
    },
  };
}

/** The names Credential Manager knows this app's keys by: each is
 *  `<name>.<identifier>`, shown in `cmdkey /list` after `target=`. (A name
 *  another app made that only ends the same way would be taken for ours:
 *  no app has such an identifier.) */
function windowsKeyTargets(): string[] {
  return run("cmdkey", ["/list"])
    .stdout.split(/\r?\n/u)
    .flatMap((line) => {
      const at = line.indexOf("target=");
      const target = at === -1 ? "" : line.slice(at + "target=".length).trim();
      return target.endsWith(`.${IDENTIFIER}`) ? [target] : [];
    });
}

/** The API keys of the AI settings: entries of the system keychain under the
 *  app's identifier (tauri-plugin-ai-sdk-catalog puts them there), found and
 *  removed with the system's own tool for it. */
function keychainTarget(exists: () => boolean, remove: () => void): Target {
  return { label: `keychain: the API keys kept under ${IDENTIFIER}`, exists, remove };
}

function targetsFor(platform: NodeJS.Platform): Target[] {
  switch (platform) {
    case "darwin": {
      const library = join(home, "Library");
      return [
        keychainTarget(
          () => run("security", ["find-generic-password", "-s", IDENTIFIER]).ok,
          () => {
            // One entry goes with each call, which fails once none is left.
            let left = 1000;
            while (left > 0 && run("security", ["delete-generic-password", "-s", IDENTIFIER]).ok) {
              left -= 1;
            }
          },
        ),
        pathTarget(join(library, "Application Support", IDENTIFIER)), // config + data + settings store + stats
        pathTarget(join(library, "Logs", IDENTIFIER)),
        pathTarget(join(library, "Caches", IDENTIFIER)),
        pathTarget(join(library, "WebKit", IDENTIFIER)), // WKWebView storage (localStorage, …)
        pathTarget(join(library, "Saved Application State", `${IDENTIFIER}.savedState`)),
        pathTarget(join(library, "LaunchAgents", `${PRODUCT}.plist`)), // autostart
      ];
    }
    case "linux": {
      const config = xdgDir("XDG_CONFIG_HOME", ".config");
      const data = xdgDir("XDG_DATA_HOME", ".local", "share");
      const cache = xdgDir("XDG_CACHE_HOME", ".cache");
      return [
        // No secret-tool, or no Secret Service running: nothing is found, and
        // the keys are then in keys.json, which goes with the config dir.
        keychainTarget(
          () => run("secret-tool", ["search", "--all", "service", IDENTIFIER]).stdout.trim() !== "",
          () => {
            run("secret-tool", ["clear", "service", IDENTIFIER]);
          },
        ),
        pathTarget(join(config, IDENTIFIER)), // config (catalog, rules, prompts/)
        pathTarget(join(data, IDENTIFIER)), // data dir (settings store, stats/, logs/, webview data)
        pathTarget(join(cache, IDENTIFIER)),
        // autostart: auto-launch writes under ~/.config whatever XDG_CONFIG_HOME says
        pathTarget(join(home, ".config", "autostart", `${PRODUCT}.desktop`)),
        pathTarget(join(data, "gnome-shell", "extensions", GNOME_EXT_UUID)), // copycopy extension
      ];
    }
    case "win32": {
      // Tauri resolves the config and data dirs to Roaming, and local data
      // (logs/, the WebView2 profile, caches) to Local — both per identifier.
      const roaming = process.env["APPDATA"] ?? join(home, "AppData", "Roaming");
      const local = process.env["LOCALAPPDATA"] ?? join(home, "AppData", "Local");
      return [
        keychainTarget(
          () => windowsKeyTargets().length > 0,
          () => {
            for (const target of windowsKeyTargets()) {
              run("cmdkey", [`/delete:${target}`]);
            }
          },
        ),
        pathTarget(join(roaming, IDENTIFIER)),
        pathTarget(join(local, IDENTIFIER)),
        ...WINDOWS_RUN_KEYS.map((key) => registryValueTarget(key, PRODUCT)),
      ];
    }
    default: {
      console.error(`unsupported OS: ${platform} (this script covers macOS, Linux, and Windows)`);
      process.exit(1);
    }
  }
}

function appIsRunning(): boolean {
  // A running instance would flush its in-memory settings right back over the
  // deleted store on exit — refuse to reset around it.
  if (process.platform === "win32") {
    return [`${PRODUCT}.exe`, "zencopy.exe"].some((image) => {
      const { ok, stdout } = run("tasklist", ["/FI", `IMAGENAME eq ${image}`, "/NH"]);
      return ok && stdout.toLowerCase().includes(image.toLowerCase());
    });
  }
  return ["zencopy", PRODUCT].some((name) => run("pgrep", ["-x", name]).ok);
}

async function confirmDeletion(labels: string[]): Promise<boolean> {
  console.log("This will permanently delete:");
  for (const label of labels) {
    console.log(`  ${label}`);
  }
  if (assumeYes) {
    return true;
  }
  const readline = createInterface({ input: process.stdin, output: process.stdout });
  const answer = await readline.question("Proceed? [y/N] ");
  readline.close();
  return ["y", "yes"].includes(answer.trim().toLowerCase());
}

/** Linux/GNOME: disable the extension before deleting its files, so the
 *  running shell drops it cleanly instead of tripping over a vanished dir. */
function disableGnomeExtension(): void {
  if (!run("gnome-extensions", ["info", GNOME_EXT_UUID]).ok) {
    return; // not installed, or not a GNOME session — nothing to disable
  }
  if (!run("gnome-extensions", ["disable", GNOME_EXT_UUID]).ok) {
    console.error("note: could not disable the GNOME extension; deleting its files anyway.");
  }
}

if (appIsRunning()) {
  console.error("ZenCopy is running — quit it first (tray menu → Quit), then re-run this script.");
  process.exit(1);
}

const targets = targetsFor(process.platform).filter((target) => target.exists());
if (targets.length === 0) {
  console.log("Nothing to reset — no ZenCopy state found.");
  process.exit(0);
}

if (!(await confirmDeletion(targets.map((target) => target.label)))) {
  console.log("Aborted — nothing deleted.");
  process.exit(1);
}

if (process.platform === "linux") {
  disableGnomeExtension();
}
for (const target of targets) {
  target.remove();
  console.log(`deleted: ${target.label}`);
}
console.log("Done. The next launch starts from a clean first-run state (Welcome flow included).");
