//! Handing things to the OS shell: URLs to the default browser, folders to
//! the system file browser, files to the Downloads folder, and the system's
//! file dialogs.

use crate::OrLog;
use std::path::{Path, PathBuf};
use tauri::Manager;

/// Open an https URL in the default browser. Called with literal URLs from our
/// own frontend (repository, docs) and with links the model emitted in Markdown
/// results; anything not https is refused — the frontend offers no other link
/// (SystemBrowserLink in src/components/markdown.tsx), so a refusal here is a
/// bug there.
#[tauri::command]
pub(crate) fn open_url(app: tauri::AppHandle, url: String) {
    use tauri_plugin_opener::OpenerExt;
    if url.starts_with("https://") {
        app.opener()
            .open_url(url, None::<&str>)
            .or_log("open url in the default browser");
    } else {
        // The scheme only: the rest may quote what the user copied.
        let scheme = url.split(':').next().unwrap_or_default();
        log::warn!("open url: refused a link that is not https ({scheme}:)");
    }
}

/// A file dialog that is `window`'s: the system keeps it in front of that
/// window and holds the window still until the dialog is answered. One that
/// is nobody's leaves the window to be clicked on behind it on Windows — the
/// button that opened it too, which opens a second one. On macOS the dialog
/// then comes as a sheet of the window (rfd's `beginSheetModalForWindow`).
pub(crate) fn file_dialog(
    window: &tauri::WebviewWindow,
) -> tauri_plugin_dialog::FileDialogBuilder<tauri::Wry> {
    use tauri_plugin_dialog::DialogExt;

    window.dialog().file().set_parent(window)
}

/// Show a folder in the system file browser.
pub(crate) fn open_dir(app: &tauri::AppHandle, dir: &Path) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

/// Show a file in the system file browser, in its folder: a download's own
/// confirmation, and a pointer at a file that is not to be opened with
/// whatever claims its extension.
pub(crate) fn reveal(file: &Path) -> Result<(), String> {
    tauri_plugin_opener::reveal_item_in_dir(file).map_err(|e| e.to_string())
}

/// Write a file into the user's Downloads folder and show it there — a
/// download, browser-style: no dialog to dismiss, and the revealed file is
/// its own confirmation. A name that is taken gets a browser-style " (n)"
/// rather than being written over.
pub(crate) fn download(
    app: &tauri::AppHandle,
    stem: &str,
    extension: &str,
    contents: &[u8],
) -> Result<PathBuf, String> {
    let dir = app.path().download_dir().map_err(|e| e.to_string())?;
    let mut path = dir.join(format!("{stem}.{extension}"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem} ({n}).{extension}"));
        n += 1;
    }
    std::fs::write(&path, contents).map_err(|e| e.to_string())?;
    reveal(&path).or_log("reveal the download");
    Ok(path)
}

/// What a diagram is saved as, in the frontend's words (src/components/diagram.tsx).
#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DiagramFormat {
    Png,
    Svg,
}

/// Download a diagram of a reply as the popup drew it: an SVG comes as its
/// text, a PNG in base64. The name says where the file is from and when it was
/// saved.
#[tauri::command(async)]
pub(crate) fn save_diagram(
    app: tauri::AppHandle,
    format: DiagramFormat,
    data: String,
) -> Result<(), String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let (extension, contents) = match format {
        DiagramFormat::Svg => ("svg", data.into_bytes()),
        DiagramFormat::Png => {
            let bytes = STANDARD.decode(data);
            ("png", bytes.map_err(|e| e.to_string())?)
        }
    };
    let name = format!(
        "zencopy-diagram-{}",
        chrono::Local::now().format("%Y%m%d%H%M%S")
    );
    download(&app, &name, extension, &contents)?;
    Ok(())
}

/// Show a folder of the app's own in the system file browser. It is created
/// first: a fresh install may not have written there yet, and some file
/// browsers silently do nothing on a missing path.
pub(crate) fn open_own_dir(app: &tauri::AppHandle, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).or_log("create a folder to open");
    open_dir(app, dir)
}

/// Open the log directory in the system file browser — About's "Logs" link.
/// Exists so a support conversation can be "click Logs, send me the file"
/// instead of walking someone through hidden platform paths.
#[tauri::command]
pub(crate) fn open_log_dir(app: tauri::AppHandle) {
    match app.path().app_log_dir() {
        Ok(dir) => open_own_dir(&app, &dir).or_log("open the log directory"),
        Err(error) => log::warn!("log directory unavailable: {error}"),
    }
}
