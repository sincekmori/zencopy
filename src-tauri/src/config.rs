//! Config-dir plumbing: paths, where the AI catalog file is, and full reset.

use crate::OrLog;
use std::path::Path;
use tauri::Manager;

/// Where user config files (ai-sdk-catalog.json, and prompts/ — the user's
/// own prompt folder, with its zencopy.json) are read from: the per-user app
/// config dir, in dev and release alike — one predictable location (logged
/// at startup). The pre-installed prompts are embedded in the binary, so
/// this dir only ever adds to them.
pub(crate) fn config_base(handle: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    handle.path().app_config_dir().ok()
}

/// The config dir (`config_base`), for what cannot go on without it.
pub(crate) fn config_dir(handle: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    config_base(handle).ok_or_else(|| "config dir unavailable".to_string())
}

/// The tauri-plugin-store file; the frontend reads the same file via its own
/// STORE_FILE constant in src/lib/settings.ts (kept in sync by a test below).
pub(crate) const STORE_FILE: &str = "settings.json";

/// A setting from the settings store, if present.
pub(crate) fn store_value(handle: &tauri::AppHandle, key: &str) -> Option<serde_json::Value> {
    use tauri_plugin_store::StoreExt;

    handle.store(STORE_FILE).ok()?.get(key)
}

/// A string setting from the settings store, if present and a string.
pub(crate) fn store_str(handle: &tauri::AppHandle, key: &str) -> Option<String> {
    store_value(handle, key)?.as_str().map(str::to_owned)
}

/// Put a setting into the settings store, and the store on disk: saved now,
/// not left to the store's debounced auto-save, so that what Rust decided
/// holds if the app is quit the next moment.
pub(crate) fn store_set(
    handle: &tauri::AppHandle,
    key: &str,
    value: impl Into<serde_json::Value>,
) -> Result<(), String> {
    use tauri_plugin_store::StoreExt;

    let store = handle.store(STORE_FILE).map_err(|e| e.to_string())?;
    store.set(key, value);
    store.save().map_err(|e| e.to_string())
}

/// Change one setting in the settings store: what the store holds under
/// `key`, as `read` makes of it, is `change`d and — where it is other than
/// it was — put back as `write` says, and saved (`store_set`). One change at
/// a time: the next waits for this one, whichever threads the two come from,
/// so that neither is made from what the other is about to replace.
pub(crate) fn store_edit<T: Clone + PartialEq>(
    handle: &tauri::AppHandle,
    key: &str,
    read: impl FnOnce(Option<serde_json::Value>) -> T,
    write: impl FnOnce(&T) -> Result<serde_json::Value, String>,
    change: impl FnOnce(&mut T),
) -> Result<(), String> {
    static EDITING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _editing = crate::lock(&EDITING);
    let was = read(store_value(handle, key));
    let mut now = was.clone();
    change(&mut now);
    if now == was {
        return Ok(());
    }
    store_set(handle, key, write(&now)?)
}

/// Write a config file, making the folders that lead to it on the way: the
/// config dir and what is in it only come to be when something is written.
pub(crate) fn write_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, content).map_err(|e| e.to_string())
}

/// The version stamp: one line in `<config dir>/version` recording the app
/// version that last ran against this directory.
const VERSION_FILE: &str = "version";

/// Startup hook for config migrations. Today no migration exists — v0 breaks
/// compatibility freely — but the stamp is written from now on so a future
/// release can tell which layout it inherited (rename a config file, rewrite a
/// schema) before anything reads the directory. Runs before the first config
/// read; call it early in setup. Says whether the app starts for the first
/// time here: no version had left its stamp — on a computer it is new to, and
/// after a factory reset.
pub(crate) fn migrate_config(app: &tauri::AppHandle) -> bool {
    let Some(dir) = config_base(app) else {
        log::warn!("config dir unavailable; skipping the version stamp");
        return false;
    };
    migrate_config_dir(&dir, &app.package_info().version.to_string())
}

fn migrate_config_dir(dir: &std::path::Path, current: &str) -> bool {
    let file = dir.join(VERSION_FILE);
    let previous = std::fs::read_to_string(&file)
        .ok()
        .map(|s| s.trim().to_string());
    if previous.as_deref() == Some(current) {
        return false;
    }
    // Future migrations run HERE, keyed on `previous`, before the stamp below
    // records `current`. `None` means either a fresh install or a directory
    // written by a version from before stamping existed — tell them apart via
    // the directory's other contents if a migration ever needs to.
    match &previous {
        Some(prev) => log::info!("config dir last written by v{prev}, now v{current}"),
        None => log::info!("config dir has no version stamp; recording v{current}"),
    }
    if let Err(error) =
        std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&file, format!("{current}\n")))
    {
        log::warn!("recording the app version failed: {error}");
    }
    previous.is_none()
}

/// Path to the user's catalog config, named after the schema that defines it
/// (ai-sdk-catalog). Never bundled/seeded — created by the user via the
/// settings UI in the per-user app config dir. Reading and writing it is the
/// settings plugin's (tauri-plugin-ai-sdk-catalog), which is where the name
/// is from; the keys it names are in the system keychain, not in the file.
pub(crate) fn catalog_path(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    config_base(app).map(|dir| dir.join(tauri_plugin_ai_sdk_catalog::CONFIG_FILE))
}

/// Factory reset: delete the directories ZenCopy owns wholesale — the config
/// dir (catalog, rules, custom prompts) and the data dir (the settings store
/// and the usage statistics), which are the same directory on macOS — and
/// forget the API keys, which no directory holds: they are in the system
/// keychain. The just-installed state the Reset button promises. Whole
/// directories, not a file list, so the reset stays complete as future
/// versions add or rename files. The log dir is deliberately spared, also
/// where it sits inside the data dir (Linux): a reset should still be
/// diagnosable afterwards.
/// The copies of added repositories go too. They lie in the data dir, except
/// on Windows, where they are in the local one beside the logs and the
/// webview's own profile — which is in use, so there the copies are named.
/// Every window is then reloaded in place — NOT the
/// app relaunched: a relaunch detaches a dev app from its dev server (vite
/// dies with the original process, leaving every window white), and the live
/// settings store would flush its in-memory values right back over the
/// deleted file on exit. Reloading gets the same clean slate in dev and
/// release alike.
///
/// The window that asked reloads itself, once it has the answer: a page that
/// is reloaded under its own call never hears it, and Tauri's IPC then sends
/// the call again by its other channel — the reset would run twice.
///
/// The keys are forgotten off the runtime: a keychain that is locked asks the
/// user to unlock it, and waits for the answer. They go first, so that a
/// keychain that refuses leaves everything as it was rather than a reset that
/// kept the keys.
#[tauri::command]
pub(crate) async fn reset_all_settings(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let handle = app.clone();
    crate::off_runtime(move || tauri_plugin_ai_sdk_catalog::forget_keys(&handle))
        .await?
        .map_err(|error| error.to_string())?;
    // Empty the live store BEFORE deleting its file, and close the resource
    // so the next `load()` in a reloaded window rereads from disk (defaults)
    // instead of getting this cached instance back. The explicit save() after
    // clear() is load-bearing: clear() schedules a debounced auto-save, and
    // tauri-plugin-store 2.4.3's Drop self-deadlocks (apply_pending_auto_save
    // holds the debounce-sender mutex across save(), which re-locks it) when
    // an auto-save is still pending at drop time — save() settles it now, so
    // the Store drops with nothing pending.
    {
        use tauri_plugin_store::StoreExt;
        if let Ok(store) = app.store(STORE_FILE) {
            store.clear();
            store.save().or_log("flush the cleared settings store");
            store.close_resource();
        }
    }
    let logs = app.path().app_log_dir().ok();
    let config = config_dir(&app)?;
    remove_dir_sparing(&config, logs.as_deref())?;
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    if data != config {
        remove_dir_sparing(&data, logs.as_deref())?;
    }
    if let Some(copies) = crate::repositories::copies(&app) {
        remove_dir_sparing(&copies, None)?;
    }
    for (label, other) in app.webview_windows() {
        if label != window.label() {
            other
                .eval("window.location.reload()")
                .or_log("reload a window after reset");
        }
    }
    log::info!("factory reset: all local data deleted");
    Ok(())
}

/// Delete `dir` and all it holds — except `spared`, when that lies inside:
/// then everything around it goes, and the directories leading to it stay.
/// A `dir` that is not there is already deleted.
pub(crate) fn remove_dir_sparing(dir: &Path, spared: Option<&Path>) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("{}: {error}", dir.display());
    let Some(spared) = spared.filter(|spared| spared.starts_with(dir)) else {
        return match std::fs::remove_dir_all(dir) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(failed(error)),
            _ => Ok(()),
        };
    };
    if spared == dir {
        return Ok(());
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(failed(error)),
    };
    for entry in entries {
        let entry = entry.map_err(failed)?;
        let path = entry.path();
        if entry.file_type().map_err(failed)?.is_dir() {
            remove_dir_sparing(&path, Some(spared))?;
        } else {
            std::fs::remove_file(&path).map_err(failed)?;
        }
    }
    Ok(())
}

/// What the user says of themselves — "About you" in the settings window —
/// is one Markdown file beside the settings store: theirs to write in that
/// window or in any editor, and read anew for every run, whose instructions
/// it is sent with (`composeInstructions` in src/lib/protocol.ts). No setting
/// holds it.
pub(crate) const USER_CONTEXT_FILE: &str = "user-context.md";

fn user_context_file(handle: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let beside_the_store = handle.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(beside_the_store.join(USER_CONTEXT_FILE))
}

/// What the file at `file` says of the user: all of its text, without the
/// byte-order mark an editor may have put first and without the blank space
/// around it — and nothing, where there is no file.
fn user_context_at(file: &Path) -> Result<String, String> {
    match std::fs::read(file) {
        Ok(bytes) => {
            let text =
                String::from_utf8(bytes).map_err(|error| format!("is not text ({error})"))?;
            Ok(text.trim_start_matches('\u{feff}').trim().to_string())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("cannot be read ({error})")),
    }
}

/// Have the file at `file` say `text` of the user — with line feeds, and one
/// to end it — or be gone, where there is nothing to say.
fn write_user_context_at(file: &Path, text: &str) -> Result<(), String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.trim();
    if text.is_empty() {
        return match std::fs::remove_file(file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
            _ => Ok(()),
        };
    }
    write_file(file, &format!("{text}\n"))
}

/// What the user says of themselves, as their file has it right now. A file
/// that cannot be read, or is no text, says nothing, with a trace: a run
/// goes on without it rather than fail for it.
#[tauri::command]
pub(crate) fn read_user_context(app: tauri::AppHandle) -> String {
    let said = user_context_file(&app).and_then(|file| user_context_at(&file));
    said.unwrap_or_else(|reason| {
        crate::warn_once(format!(
            "{USER_CONTEXT_FILE} {reason}: nothing is said of the user"
        ));
        String::new()
    })
}

/// Have the user's file say `text` — the settings window's "About you".
/// What it says is the user's own and is never logged.
#[tauri::command]
pub(crate) fn write_user_context(app: tauri::AppHandle, text: String) -> Result<(), String> {
    write_user_context_at(&user_context_file(&app)?, &text)?;
    log::info!("{USER_CONTEXT_FILE} written");
    Ok(())
}

/// A directory of its own for a test to write in: under the system's temp
/// dir, named for the test and this process, and not there yet.
#[cfg(test)]
pub(crate) fn scratch_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("zencopy-{name}-test-{}", std::process::id()));
    remove_dir_sparing(&dir, None).expect("what an earlier run left there can be removed");
    dir
}

#[cfg(test)]
mod user_context_tests {
    use super::{USER_CONTEXT_FILE, scratch_dir, user_context_at, write_user_context_at};

    /// The file says what the user wrote in it, in the settings window or in
    /// an editor: no file says nothing, an editor's byte-order mark and the
    /// blank space around the text are not part of it, and what the window
    /// writes has line feeds and one to end it. Nothing to say is no file.
    #[test]
    fn the_file_says_what_the_user_wrote() {
        let dir = scratch_dir("user-context");
        let file = dir.join(USER_CONTEXT_FILE);
        assert_eq!(user_context_at(&file), Ok(String::new()), "no file");

        assert_eq!(
            write_user_context_at(&file, "  I write Rust.\r\nShort answers.\r\n\r\n"),
            Ok(())
        );
        let written = std::fs::read_to_string(&file).expect("written");
        assert_eq!(written, "I write Rust.\nShort answers.\n");
        assert_eq!(
            user_context_at(&file),
            Ok("I write Rust.\nShort answers.".to_string())
        );

        std::fs::write(&file, "\u{feff}\n\n  From an editor.  \r\n").expect("write");
        assert_eq!(user_context_at(&file), Ok("From an editor.".to_string()));
        std::fs::write(&file, [0xff, 0xfe, 0x00]).expect("write");
        assert!(user_context_at(&file).is_err(), "not text");

        assert_eq!(write_user_context_at(&file, " \n"), Ok(()));
        assert!(!file.exists(), "nothing to say is no file");
        assert_eq!(
            write_user_context_at(&file, ""),
            Ok(()),
            "and no file to remove is fine"
        );

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }
}

#[cfg(test)]
mod reset_tests {
    use super::{remove_dir_sparing, scratch_dir};

    /// Linux keeps the logs inside the data dir: the reset must take
    /// everything around them and leave them, with the path that leads there.
    #[test]
    fn a_reset_spares_the_logs_inside_the_data_dir() {
        let data = scratch_dir("reset");
        let logs = data.join("logs");
        for dir in [data.join("stats"), logs.clone(), data.join("webview/cache")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        for file in [
            "settings.json",
            "stats/usage.jsonl",
            "logs/ZenCopy.log",
            "webview/cache/x",
        ] {
            std::fs::write(data.join(file), "x").unwrap();
        }

        remove_dir_sparing(&data, Some(&logs)).unwrap();
        let left: Vec<_> = std::fs::read_dir(&data)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, ["logs"]);
        assert!(logs.join("ZenCopy.log").exists());

        // Logs elsewhere (macOS, Windows): the directory goes whole, and a
        // directory that is not there is no error.
        remove_dir_sparing(&data, Some(std::path::Path::new("/elsewhere/logs"))).unwrap();
        assert!(!data.exists());
        remove_dir_sparing(&data, None).unwrap();
    }
}

#[cfg(test)]
mod version_stamp_tests {
    use super::*;

    #[test]
    fn stamps_a_fresh_config_dir() {
        let dir = scratch_dir("stamp-fresh");
        migrate_config_dir(&dir, "0.14.0");
        let stamped = std::fs::read_to_string(dir.join(VERSION_FILE)).unwrap();
        assert_eq!(stamped, "0.14.0\n");
    }

    #[test]
    fn only_a_start_without_a_stamp_is_the_first() {
        let dir = scratch_dir("stamp-first");
        assert!(migrate_config_dir(&dir, "0.14.0"));
        assert!(!migrate_config_dir(&dir, "0.14.0"));
        assert!(!migrate_config_dir(&dir, "0.15.0"));
    }

    #[test]
    fn rewrites_the_stamp_on_a_version_change() {
        let dir = scratch_dir("stamp-upgrade");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(VERSION_FILE), "0.13.0\n").unwrap();
        migrate_config_dir(&dir, "0.14.0");
        let stamped = std::fs::read_to_string(dir.join(VERSION_FILE)).unwrap();
        assert_eq!(stamped, "0.14.0\n");
    }

    #[test]
    fn tolerates_a_stamp_without_a_trailing_newline() {
        let dir = scratch_dir("stamp-no-newline");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(VERSION_FILE), "0.14.0").unwrap();
        migrate_config_dir(&dir, "0.14.0");
        // Same version: the early return leaves the file exactly as it was.
        let stamped = std::fs::read_to_string(dir.join(VERSION_FILE)).unwrap();
        assert_eq!(stamped, "0.14.0");
    }
}
