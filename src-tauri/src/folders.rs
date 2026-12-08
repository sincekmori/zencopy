//! Prompt folders: where prompts and rules are read from. Yours is the
//! `prompts/` folder of the config dir, the one the app writes to. The
//! others are folders you added in the settings window — one somebody shares
//! with you, which their file sync keeps current — and the app only ever
//! reads those. Every folder has the same shape: Markdown files, each a
//! prompt, in subfolders or not, and a `rules.json` of the rules that run
//! them. So what works in your folder works in one you hand to somebody.

use crate::config::{config_base, store_set, store_value};
use crate::prompts::PromptError;
use crate::shell::{open_dir, open_own_dir};
use crate::warn_once;
use std::path::{Path, PathBuf};

/// A place prompts and rules are read from.
pub(crate) struct Folder {
    /// The name an added folder goes by; `None` is your own folder.
    name: Option<String>,
    pub(crate) root: PathBuf,
}

/// Whether a character cannot go into a file name on some system we run on:
/// path separators, control characters, and the rest of what Windows refuses.
fn hostile_in_file_names(c: char) -> bool {
    c.is_control() || r#"/\:*?"<>|"#.contains(c)
}

/// Whether `part` can be one part of a prompt id. A part is the name of a
/// folder or of a file, and a prompt is shared across systems, so it must be
/// a name on all of them: Windows takes none of `< > : " | ? *` — a `:`
/// there does not even fail, it writes into another file's alternate data
/// stream — and `.` and `..` name no file anywhere.
fn is_id_part(part: &str) -> bool {
    !part.is_empty() && part != "." && part != ".." && !part.contains(hostile_in_file_names)
}

/// `name` as a file can be called on every system: trimmed, with each
/// character a file name cannot hold somewhere replaced by a dash.
pub(crate) fn as_file_name(name: &str) -> String {
    name.trim()
        .chars()
        .map(|c| if hostile_in_file_names(c) { '-' } else { c })
        .collect()
}

/// The most files and folders looked at in one prompt folder. A prompt
/// folder holds a few dozen; one with thousands is somebody's documents,
/// added by mistake, and walking all of it at every copy would stall the
/// popup.
const MAX_FOLDER_ENTRIES: usize = 5000;

impl Folder {
    /// Your own folder, at `root`.
    pub(crate) fn yours(root: PathBuf) -> Self {
        Self { name: None, root }
    }

    /// The folder at `root` that was added under `name`.
    pub(crate) fn added(name: &str, root: PathBuf) -> Self {
        Self {
            name: Some(name.to_string()),
            root,
        }
    }

    /// The name an added folder goes by; `None` for your own.
    pub(crate) fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Where the folder's rules are.
    pub(crate) fn rules_path(&self) -> PathBuf {
        self.root.join("rules.json")
    }

    /// The id of the prompt this folder knows as `path` — its file's path in
    /// here, without `.md`: the same in your own folder, and behind the
    /// folder's name in an added one (`Team/mail/reply`). A folder's rules
    /// name its prompts the way the folder knows them, so the folder reads
    /// the same wherever it is added and under whatever name.
    pub(crate) fn id_of(&self, path: &str) -> String {
        match &self.name {
            Some(name) => format!("{name}/{path}"),
            None => path.to_string(),
        }
    }

    /// The folder's Markdown files, each with the path the folder knows its
    /// prompt by (see `id_of`), in a fixed order (name by name, folder by
    /// folder). Subfolders are read too. A name starting with a dot is passed
    /// over (`.git`, `.DS_Store`), and so is a link, which could lead
    /// anywhere. A folder that is not there has no prompts: yours before the
    /// first prompt is written, an added one while its drive is away.
    pub(crate) fn prompt_files(&self) -> Vec<(String, PathBuf)> {
        let mut files = Vec::new();
        let mut left = MAX_FOLDER_ENTRIES;
        if !collect_prompt_files(&self.root, "", &mut left, &mut files) {
            warn_once(format!(
                "prompt folder {}: more than {MAX_FOLDER_ENTRIES} files and folders, the rest is not read",
                self.root.display()
            ));
        }
        files
    }
}

/// Add the Markdown files under `dir` to `files`, their paths in the folder
/// starting with `prefix`. `left` is how many more entries the walk may look
/// at; `false` once it has run out.
fn collect_prompt_files(
    dir: &Path,
    prefix: &str,
    left: &mut usize,
    files: &mut Vec<(String, PathBuf)>,
) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return true;
    };
    // One more than the walk may look at is enough to know there is more,
    // and all that is listed of a folder too large to be one of prompts.
    let mut entries: Vec<(String, std::fs::FileType)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            (!name.starts_with('.')).then_some((name, entry.file_type().ok()?))
        })
        .take(*left + 1)
        .collect();
    entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    for (name, kind) in entries {
        if *left == 0 {
            return false;
        }
        *left -= 1;
        let part = if kind.is_dir() {
            Some(name.as_str())
        } else if kind.is_file() {
            name.strip_suffix(".md")
        } else {
            None
        };
        let Some(part) = part else {
            continue;
        };
        let path = dir.join(&name);
        if !is_id_part(part) {
            warn_once(format!(
                "prompt folder: {} cannot be part of a prompt's id, passed over",
                path.display()
            ));
        } else if !kind.is_dir() {
            files.push((format!("{prefix}{part}"), path));
        } else if !collect_prompt_files(&path, &format!("{prefix}{part}/"), left, files) {
            return false;
        }
    }
    true
}

/// Your own folder: `prompts/` in the config dir.
pub(crate) fn own_folder(handle: &tauri::AppHandle) -> Result<Folder, String> {
    let base = config_base(handle).ok_or_else(|| "config dir unavailable".to_string())?;
    Ok(Folder::yours(base.join("prompts")))
}

/// The settings key of the folders you added: a list of each one's name and
/// path, in the order the settings window shows them.
const FOLDERS_KEY: &str = "promptFolders";

/// The folders you added — each one's name and where it is — in the order of
/// the list in the settings window, which is yours to arrange.
type Added = Vec<(String, PathBuf)>;

/// The folders the settings store lists. An entry that is not a name of its
/// own and a path is passed over, with a trace.
fn added_from(stored: Option<serde_json::Value>) -> Added {
    let Some(serde_json::Value::Array(entries)) = stored else {
        return Added::new();
    };
    let mut added = Added::new();
    for entry in entries {
        match (entry["name"].as_str(), entry["path"].as_str()) {
            (Some(name), Some(path)) if is_id_part(name) && position(&added, name).is_none() => {
                added.push((name.to_string(), PathBuf::from(path)));
            }
            _ => warn_once(format!(
                "settings: prompt folder {entry} is not a name of its own and a path, ignored"
            )),
        }
    }
    added
}

/// The folders as the settings store lists them (see `added_from`).
fn stored(added: &[(String, PathBuf)]) -> serde_json::Value {
    added
        .iter()
        .map(|(name, path)| serde_json::json!({ "name": name, "path": path.to_string_lossy() }))
        .collect()
}

/// Where in the list the folder called `name` is.
fn position(added: &[(String, PathBuf)], name: &str) -> Option<usize> {
    added.iter().position(|(known, _)| known == name)
}

/// The folders you added. Read from the settings store at every call, so a
/// folder added in the settings window counts from the next copy.
fn added_paths(handle: &tauri::AppHandle) -> Added {
    added_from(store_value(handle, FOLDERS_KEY))
}

/// Write the folders you added back to the settings store.
fn store_added(handle: &tauri::AppHandle, added: &[(String, PathBuf)]) -> Result<(), String> {
    store_set(handle, FOLDERS_KEY, stored(added))
}

/// Every folder prompts are read from: yours first, then the ones you added,
/// in the order of their list in the settings window. The order is the order
/// of precedence — where two folders define the same id, and where the rules
/// of two match a copy.
pub(crate) fn folders(handle: &tauri::AppHandle) -> Vec<Folder> {
    let added = added_paths(handle)
        .into_iter()
        .map(|(name, root)| Folder::added(&name, root));
    own_folder(handle).into_iter().chain(added).collect()
}

/// The name a folder added from `path` goes by: the folder's own name, made
/// one a file can have anywhere, and a number behind it when another added
/// folder has the name already.
fn name_for(path: &Path, taken: &[(String, PathBuf)]) -> String {
    let own = as_file_name(&path.file_name().unwrap_or_default().to_string_lossy());
    // A drive's root has no name of its own, and `.` and `..` are not names.
    let base = if is_id_part(&own) {
        own
    } else {
        "folder".to_string()
    };
    let mut name = base.clone();
    let mut n = 2;
    while position(taken, &name).is_some() {
        name = format!("{base} {n}");
        n += 1;
    }
    name
}

/// A path as the file system resolves it, or as it is written where it
/// cannot be resolved (a folder that is not there right now) — so that a
/// second spelling of one place is recognized.
fn resolved(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The name to list a folder picked at `path` under — or why not to list it,
/// for the settings window to say in the user's language: it is your own
/// folder (or holds it, or lies in it — its prompts are yours already), or it
/// is listed already, under the name given.
fn admit(
    path: &Path,
    own: Option<&Path>,
    added: &[(String, PathBuf)],
) -> Result<String, PromptError> {
    let picked = resolved(path);
    if own
        .map(resolved)
        .is_some_and(|own| picked.starts_with(&own) || own.starts_with(&picked))
    {
        return Err(PromptError::code("own"));
    }
    if let Some((name, _)) = added.iter().find(|(_, known)| resolved(known) == picked) {
        return Err(PromptError::with("exists", name));
    }
    Ok(name_for(path, added))
}

/// An added folder as the settings window lists it. `available` is whether
/// the folder is there to be read right now: one on a drive that is not
/// connected stays listed, and its prompts come back with the drive.
#[derive(serde::Serialize)]
pub(crate) struct FolderInfo {
    name: String,
    path: String,
    available: bool,
}

/// The folders you added, in the order of the list. `(async)`, like every
/// command that looks at a folder: one on a drive slow to answer must not
/// hold up the main thread, which every window — and on macOS the key
/// listener — runs on.
#[tauri::command(async)]
pub(crate) fn list_prompt_folders(app: tauri::AppHandle) -> Vec<FolderInfo> {
    added_paths(&app)
        .into_iter()
        .map(|(name, path)| FolderInfo {
            name,
            available: path.is_dir(),
            path: path.to_string_lossy().into_owned(),
        })
        .collect()
}

/// Pick a folder and add it, last in the list: its prompts and rules are read
/// from the next copy on, and re-read at every copy, so what its owner changes
/// arrives with their file sync. Returns the name it goes by, or `None` when
/// the picker is cancelled. The dialog stays on the Rust side, so the webview
/// needs no dialog permission. `(async)`: the blocking picker must stay off
/// the main thread.
#[tauri::command(async)]
pub(crate) fn add_prompt_folder(app: tauri::AppHandle) -> Result<Option<String>, PromptError> {
    use tauri_plugin_dialog::DialogExt;

    let Some(picked) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(PromptError::failed)?;
    let mut added = added_paths(&app);
    let own = own_folder(&app).ok().map(|folder| folder.root);
    let name = admit(&path, own.as_deref(), &added)?;
    log::info!("prompt folder '{name}' added: {}", path.display());
    added.push((name.clone(), path));
    store_added(&app, &added).map_err(PromptError::failed)?;
    Ok(Some(name))
}

/// Stop reading an added folder. The folder itself is not touched: it is
/// somebody's files, and this app only ever read them.
#[tauri::command]
pub(crate) fn remove_prompt_folder(app: tauri::AppHandle, name: String) -> Result<(), String> {
    let mut added = added_paths(&app);
    if let Some(at) = position(&added, &name) {
        added.remove(at);
        store_added(&app, &added)?;
        log::info!("prompt folder '{name}' removed from the list");
    }
    Ok(())
}

/// Move the folder called `name` one place up or down the list, if there is
/// a place to move to; whether it moved.
fn move_one(added: &mut [(String, PathBuf)], name: &str, up: bool) -> bool {
    let Some(at) = position(added, name) else {
        return false;
    };
    let to = if up { at.checked_sub(1) } else { Some(at + 1) };
    match to.filter(|to| *to < added.len()) {
        Some(to) => {
            added.swap(at, to);
            true
        }
        None => false,
    }
}

/// Move an added folder one place up or down the list. The list's order is
/// the order the folders' rules are looked at, so this is how you say whose
/// rule runs where two folders' rules match the same copy.
#[tauri::command]
pub(crate) fn move_prompt_folder(
    app: tauri::AppHandle,
    name: String,
    up: bool,
) -> Result<(), String> {
    let mut added = added_paths(&app);
    if move_one(&mut added, &name, up) {
        store_added(&app, &added)?;
    }
    Ok(())
}

/// Show a prompt folder in the system's file browser: the added one of that
/// name, or your own when no name is given — the folder to copy from when
/// you set one up for somebody, which is made first if no prompt has been
/// written to it yet.
#[tauri::command]
pub(crate) fn open_prompt_folder(
    app: tauri::AppHandle,
    name: Option<String>,
) -> Result<(), String> {
    match name {
        Some(name) => {
            let added = added_paths(&app);
            let at = position(&added, &name).ok_or_else(|| format!("no prompt folder {name:?}"))?;
            open_dir(&app, &added[at].1)
        }
        None => open_own_dir(&app, &own_folder(&app)?.root),
    }
}

/// What the tests of this module and of its two users build folders with.
#[cfg(test)]
pub(crate) mod fixtures {
    use std::path::Path;

    /// Write a prompt file labelled `label` at `path`, with the folders that
    /// lead to it.
    pub(crate) fn write_prompt(path: &Path, label: &str) {
        std::fs::create_dir_all(path.parent().expect("a file has a parent")).expect("mkdir");
        std::fs::write(path, format!("---\nlabel: {label}\n---\n\nBody\n")).expect("write");
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::write_prompt;
    use super::*;

    /// The paths a folder knows its prompts by.
    fn paths(folder: &Folder) -> Vec<String> {
        folder
            .prompt_files()
            .into_iter()
            .map(|(path, _)| path)
            .collect()
    }

    /// A prompt's id is its file's path in the folder, behind the name an
    /// added folder goes by.
    #[test]
    fn an_id_is_the_path_in_the_folder() {
        let dir = crate::config::scratch_dir("folders-ids");
        for file in ["top.md", "mail/reply.md", "mail/v1.2.md", "mail/deep/er.md"] {
            write_prompt(&dir.join(file), "X");
        }
        let own = Folder::yours(dir.clone());
        let added = Folder::added("Team", dir.clone());
        assert_eq!(
            paths(&own),
            ["mail/deep/er", "mail/reply", "mail/v1.2", "top"]
        );
        assert_eq!(
            paths(&added),
            paths(&own),
            "the folder reads the same under any name"
        );
        assert_eq!(own.id_of("mail/reply"), "mail/reply");
        assert_eq!(added.id_of("mail/reply"), "Team/mail/reply");
        assert_eq!((own.name(), added.name()), (None, Some("Team")));

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// What is not a prompt file is passed over: hidden names, other
    /// extensions, links, and names that could not be an id elsewhere.
    #[test]
    fn only_markdown_files_under_plain_names_are_read() {
        let dir = crate::config::scratch_dir("folders-walk");
        for file in [
            "a.md",
            ".hidden.md",
            ".git/b.md",
            "notes.txt",
            "README.MD",
            "sub/c.md",
        ] {
            write_prompt(&dir.join(file), "X");
        }
        let outside = crate::config::scratch_dir("folders-walk-outside");
        write_prompt(&outside.join("d.md"), "X");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, dir.join("linked")).expect("symlink a folder");
            std::os::unix::fs::symlink(outside.join("d.md"), dir.join("linked.md"))
                .expect("symlink a file");
            // A name macOS and Linux take and Windows does not.
            write_prompt(&dir.join("what?.md"), "X");
        }
        assert_eq!(paths(&Folder::yours(dir.clone())), ["a", "sub/c"]);
        assert!(paths(&Folder::yours(dir.join("missing"))).is_empty());

        std::fs::remove_dir_all(&dir).expect("cleanup");
        std::fs::remove_dir_all(&outside).expect("cleanup");
    }

    /// A folder is walked up to its limit and no further — whatever the
    /// walk meets counts, a prompt or not.
    #[test]
    fn a_folder_is_walked_up_to_its_limit() {
        let dir = crate::config::scratch_dir("folders-limit");
        for file in ["a.txt", "b/1.md", "b/2.md", "c.md"] {
            write_prompt(&dir.join(file), "X");
        }
        let walk = |mut left: usize| {
            let mut files = Vec::new();
            let whole = collect_prompt_files(&dir, "", &mut left, &mut files);
            let found: Vec<String> = files.into_iter().map(|(path, _)| path).collect();
            (whole, found)
        };
        // Five looks take in everything: a.txt, b, its two files, c.md.
        let all = ["b/1", "b/2", "c"].map(str::to_string).to_vec();
        assert_eq!(walk(5), (true, all));
        // Three reach b's first file and stop there.
        assert_eq!(walk(3), (false, vec!["b/1".to_string()]));

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// An added folder goes by its own name, made into an id part and made
    /// unique; your own folder and one added already are refused.
    #[test]
    fn a_folder_is_added_under_its_own_name_once() {
        let dir = crate::config::scratch_dir("folders-admit");
        let own = dir.join("config/prompts");
        let team = dir.join("drive/Team prompts");
        let other = dir.join("elsewhere/Team prompts");
        for path in [&own.join("inside"), &team, &other] {
            std::fs::create_dir_all(path).expect("mkdir");
        }

        let mut added = Added::new();
        assert_eq!(
            admit(&team, Some(&own), &added).as_deref(),
            Ok("Team prompts")
        );
        added.push(("Team prompts".to_string(), team.clone()));
        assert_eq!(
            admit(&other, Some(&own), &added).as_deref(),
            Ok("Team prompts 2")
        );
        assert_eq!(
            admit(&team, Some(&own), &added),
            Err(PromptError::with("exists", "Team prompts"))
        );
        for yours in [own.clone(), dir.join("config"), own.join("inside")] {
            assert_eq!(
                admit(&yours, Some(&own), &added),
                Err(PromptError::code("own")),
                "{}",
                yours.display()
            );
        }

        let none = Added::new();
        assert_eq!(name_for(Path::new("/"), &none), "folder");
        assert_eq!(name_for(Path::new("/drive/a:b"), &none), "a-b");

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// The names of a list of folders, in its order.
    fn names(added: &[(String, PathBuf)]) -> Vec<&str> {
        added.iter().map(|(name, _)| name.as_str()).collect()
    }

    /// The list of added folders keeps the order it is given — whatever the
    /// names — through the settings store and back, and a folder moves one
    /// place at a time, never past either end.
    #[test]
    fn the_list_of_added_folders_keeps_its_order() {
        let mut added: Added = ["Zeta", "alpha", "Mid"]
            .map(|name| (name.to_string(), PathBuf::from(format!("/drive/{name}"))))
            .to_vec();
        assert_eq!(added_from(Some(stored(&added))), added);

        assert!(move_one(&mut added, "Mid", true));
        assert_eq!(names(&added), ["Zeta", "Mid", "alpha"]);
        assert!(move_one(&mut added, "Zeta", false));
        assert_eq!(names(&added), ["Mid", "Zeta", "alpha"]);
        for (name, up) in [("Mid", true), ("alpha", false), ("gone", true)] {
            assert!(!move_one(&mut added, name, up), "{name}");
        }
        assert_eq!(names(&added), ["Mid", "Zeta", "alpha"]);
    }

    /// What the settings store holds is read for what it is: an entry that
    /// is no name and path, or whose name is taken, is passed over alone.
    #[test]
    fn a_stored_entry_that_is_no_folder_is_passed_over() {
        let listed = serde_json::json!([
            { "name": "Team", "path": "/drive/Team" },
            { "name": "Team", "path": "/elsewhere/Team" },
            { "name": "a/b", "path": "/drive/ab" },
            { "name": "No path" },
            "a string",
            { "name": "Other", "path": "/drive/Other" },
        ]);
        assert_eq!(names(&added_from(Some(listed))), ["Team", "Other"]);
        for nothing in [None, Some(serde_json::json!({ "Team": "/drive/Team" }))] {
            assert!(added_from(nothing).is_empty());
        }
    }
}
