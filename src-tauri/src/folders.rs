//! Prompt folders: where prompts and rules are read from.
//!
//! A prompt folder is a folder with a `zencopy.json` in it. That file says
//! the folder is one — a folder without it is not looked into at all — and
//! holds the folder's rules; the Markdown files beside it, in subfolders or
//! not, are its prompts. A folder inside a prompt folder that has a
//! `zencopy.json` of its own is a prompt folder of its own, so a prompt
//! belongs to the nearest folder above it that has the file, the way a
//! source file belongs to the nearest package.
//!
//! Prompt folders are looked for in your own folder — `prompts/` in the
//! config dir, which the app makes — and in the folders you added in the
//! settings window: one somebody shares with you, which their file sync
//! keeps current — or a repository's newest state, of which the app keeps a
//! copy itself (repositories.rs). Add the folder a share begins at, and every
//! prompt folder that ever appears in it is found.
//!
//! Here is which folders there are, how one is walked, and the disk they are
//! on; what a copy and the windows' lists know of them is read and kept in
//! library.rs.

use crate::config::{config_dir, store_edit, store_value};
use crate::prompts::PromptError;
use crate::repositories::{aside, bring, copies, copy_of, discard};
use crate::shell::{file_dialog, open_dir};
use crate::{OrLog, off_runtime, warn_once};
use std::path::{Path, PathBuf};

/// The file that makes a folder a prompt folder, and holds its rules.
pub(crate) const FOLDER_FILE: &str = "zencopy.json";

/// Where the folder at `dir` has that file, if it is a prompt folder.
pub(crate) fn folder_file(dir: &Path) -> PathBuf {
    dir.join(FOLDER_FILE)
}

/// What a prompt folder's file holds when it is made: no rules yet.
const NEW_FOLDER_FILE: &str = "{\n  \"rules\": []\n}\n";

/// A place prompt folders are looked for: your own folder, or one you added.
/// It is a prompt folder itself, and folders inside it may be.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Root {
    /// Whether it is one you added; your own is not.
    pub(crate) added: bool,
    pub(crate) path: PathBuf,
    /// The address of the repository it is the app's copy of, where it is
    /// one (repositories.rs). A copy is read like any folder, and is the
    /// repository's: nothing in it is changed from here (`COPY_IS_FIXED`).
    pub(crate) git: Option<String>,
}

/// Why nothing is written into a repository's copy, for whoever asked for
/// it: the next update would make the file the repository's again.
pub(crate) const COPY_IS_FIXED: &str = "a repository's copy is changed in the repository, not here";

/// `path` inside `folder`, both as they are written with `/` between their
/// parts. Either may be empty — the place itself — and leaves the other.
pub(crate) fn within(folder: &str, path: &str) -> String {
    match (folder.is_empty(), path.is_empty()) {
        (true, _) => path.to_string(),
        (_, true) => folder.to_string(),
        _ => format!("{folder}/{path}"),
    }
}

impl Root {
    /// Your own folder, at `path`.
    pub(crate) fn yours(path: PathBuf) -> Self {
        Self {
            added: false,
            path,
            git: None,
        }
    }

    /// The folder you added from `path`.
    pub(crate) fn added(path: PathBuf) -> Self {
        Self {
            added: true,
            path,
            git: None,
        }
    }

    /// The copy the app keeps, under `copies`, of the repository you added
    /// by `address` — if that names one (`copy_of`).
    pub(crate) fn copy(copies: &Path, address: &str) -> Option<Self> {
        Some(Self {
            added: true,
            path: copy_of(copies, address)?,
            git: Some(address.to_string()),
        })
    }

    /// What the app knows the prompt at `place` by — `place` being where its
    /// file is under this folder, without `.md`. Nothing but where the file
    /// is: in your own folder that place itself (`mail/reply`), in an added
    /// one the folder's path before it. Only the settings store and what
    /// passes between the app's own parts ever hold this: a rule names a
    /// prompt by its path in the rule's own prompt folder, so nothing that is
    /// shared says where anything is on somebody's disk.
    pub(crate) fn id_of(&self, place: &str) -> String {
        if self.added {
            format!("{}/{place}", self.path.display())
        } else {
            place.to_string()
        }
    }

    /// Walk this folder for its prompt folders (see `Walk`), listing it
    /// through `disk`. No file is read.
    pub(crate) fn walk(&self, disk: &dyn Disk) -> Walk {
        let mut folders = Vec::new();
        let mut left = MAX_FOLDER_ENTRIES;
        match walk_dir(disk, &self.path, "", None, &mut left, &mut folders) {
            Ok(None) => Walk::Plain,
            Ok(Some(whole)) => {
                if !whole {
                    warn_once(format!(
                        "prompt folder {}: more than {MAX_FOLDER_ENTRIES} files and folders, the rest is not read",
                        self.path.display()
                    ));
                }
                Walk::Folders(folders)
            }
            Err(error) => {
                // Simply not there is the usual: an added folder while its
                // drive is away.
                if error.kind() != std::io::ErrorKind::NotFound {
                    warn_once(format!(
                        "prompt folder {}: cannot be listed ({error})",
                        self.path.display()
                    ));
                }
                Walk::Away
            }
        }
    }
}

/// Whether a character cannot go into a file name on some system we run on:
/// path separators, control characters, and the rest of what Windows refuses.
fn hostile_in_file_names(c: char) -> bool {
    c.is_control() || r#"/\:*?"<>|"#.contains(c)
}

/// Whether `part` can be one part of a prompt's path. A part is the name of
/// a folder or of a file, and a prompt folder is shared across systems, so
/// it must be a name on all of them: Windows takes none of `< > : " | ? *`
/// — a `:` there does not even fail, it writes into another file's alternate
/// data stream — and `.` and `..` name no file anywhere.
pub(crate) fn is_path_part(part: &str) -> bool {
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

/// What tells one state of a file from another without reading it: how many
/// bytes it has and when it was last written.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Stamp {
    pub(crate) len: u64,
    /// `None` where the system does not say.
    pub(crate) modified: Option<std::time::SystemTime>,
}

impl From<std::fs::Metadata> for Stamp {
    fn from(metadata: std::fs::Metadata) -> Self {
        Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
        }
    }
}

/// What a folder's entry is, as far as a walk cares: a file it may read,
/// with its stamp; a folder; or neither — a link above all, which could lead
/// anywhere, and a file by a name the walk has no use for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Entry {
    File(Stamp),
    Folder,
    Other,
}

/// The most bytes a file of a prompt folder may have — a prompt, or a
/// folder's rules, is a few KB of text, so anything huge is a mistake, and
/// is not read.
pub(crate) const MAX_FILE_BYTES: u64 = 256 * 1024;

/// Why a file `len` bytes long is not read as one of a prompt folder's, if
/// it is not: it has more bytes than such a file has. Like every reason a
/// file is not what it set out to be, it reads on from the file's name
/// ("draft.md is too large…"): in the log, and behind the mark the settings
/// window puts on the folder.
pub(crate) fn too_large(len: u64) -> Option<String> {
    (len > MAX_FILE_BYTES).then(|| format!("is too large (more than {} KB)", MAX_FILE_BYTES / 1024))
}

/// The text of a prompt folder's file, from the bytes read of it
/// (`Disk::read`) — or why it has none to give.
pub(crate) fn text_in(bytes: Vec<u8>) -> Result<String, String> {
    match too_large(bytes.len() as u64) {
        Some(reason) => Err(reason),
        None => String::from_utf8(bytes).map_err(|error| format!("is not text ({error})")),
    }
}

/// The disk, as the prompt folders are read from it. Any of these calls
/// takes as long as the disk likes — a drive that does not answer, a file a
/// sync client fetches only when it is read — so none is made where a copy
/// or a window's list waits: the library's looks make them (library.rs). A
/// test puts a disk of its own here, to make a file slow or unreadable.
pub(crate) trait Disk: Send + Sync {
    /// The entries of the folder at `dir` whose names do not start with a
    /// dot, `most` of them at most, in no order — and the folder's own
    /// `zencopy.json` besides, where there are more than that: it is what
    /// says the folder is a prompt folder, whatever else is listed. A file is
    /// one — and comes with its stamp — where its name says a walk has a use
    /// for it (`walked`); any other is not worth the look at it that a stamp
    /// costs outside Windows, and is listed as `Other`.
    fn list(&self, dir: &Path, most: usize) -> std::io::Result<Vec<(String, Entry)>>;

    /// The bytes of the file at `file` — one past `MAX_FILE_BYTES` at most,
    /// which is how a file that has more is told (`text_in`).
    fn read(&self, file: &Path) -> std::io::Result<Vec<u8>>;
}

/// The disk itself.
pub(crate) struct OnDisk;

impl Disk for OnDisk {
    fn list(&self, dir: &Path, most: usize) -> std::io::Result<Vec<(String, Entry)>> {
        let mut entries: Vec<(String, Entry)> = std::fs::read_dir(dir)?
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                if name.starts_with('.') {
                    return None;
                }
                let kind = entry.file_type().ok()?;
                let entry = if kind.is_dir() {
                    Entry::Folder
                } else if kind.is_file() && walked(&name) {
                    // What the listing itself says on Windows, and one look
                    // at the file elsewhere — nowhere a read of it. A file
                    // whose stamp cannot be had gets one no read ever
                    // settles, so it is read at every look.
                    Entry::File(entry.metadata().map(Stamp::from).unwrap_or_default())
                } else {
                    Entry::Other
                };
                Some((name, entry))
            })
            .take(most)
            .collect();
        // The listing may have stopped short of the folder's own file, and
        // which entries come first is the system's to say: looked for by its
        // name, then — a file itself, as the listing would have it, not a
        // link to one.
        if entries.len() == most
            && !entries.iter().any(|(name, _)| name == FOLDER_FILE)
            && let Ok(own) = std::fs::symlink_metadata(folder_file(dir))
            && own.is_file()
        {
            entries.push((FOLDER_FILE.to_string(), Entry::File(Stamp::from(own))));
        }
        Ok(entries)
    }

    fn read(&self, file: &Path) -> std::io::Result<Vec<u8>> {
        use std::io::Read;

        let mut bytes = Vec::new();
        std::fs::File::open(file)?
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

/// A prompt file a walk found: the path its prompt folder knows its prompt
/// by — where the file is in that folder, without `.md` — where the file is
/// on the disk, and its stamp as the walk saw it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Found {
    pub(crate) path: String,
    pub(crate) file: PathBuf,
    pub(crate) stamp: Stamp,
}

/// A prompt folder a walk found.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FoundFolder {
    /// Where it is under the folder that was walked: empty for that folder
    /// itself.
    pub(crate) path: String,
    pub(crate) dir: PathBuf,
    /// The stamp of its `zencopy.json`.
    pub(crate) rules: Stamp,
    /// Its prompt files, in a fixed order (name by name, folder by folder).
    pub(crate) files: Vec<Found>,
}

/// What a walk of a folder comes back with.
#[derive(Debug, PartialEq)]
pub(crate) enum Walk {
    /// The folder cannot be listed: its drive is away, or it was moved.
    Away,
    /// The folder is there and is no prompt folder: it has no
    /// `zencopy.json`. Nothing in it was looked at.
    Plain,
    /// The folder's prompt folders — itself first, then the ones inside it,
    /// each before what is inside it and side by side by name.
    Folders(Vec<FoundFolder>),
}

/// The most files and folders looked at under one folder. Prompt folders
/// hold a few dozen; a folder with thousands is somebody's documents, and it
/// is listed anew at every copy.
const MAX_FOLDER_ENTRIES: usize = 5000;

/// Whether a walk has a use for the stamp of a file called `name`: it is a
/// prompt folder's own file, or may be a prompt.
fn walked(name: &str) -> bool {
    name == FOLDER_FILE || name.ends_with(".md")
}

/// Walk `dir`, which is `under` the folder that is being walked (empty for
/// that folder itself) and lies in the prompt folder at `owner` among
/// `folders`, at `owner.1` in it (empty for that prompt folder itself) — or
/// is the folder being walked, which has no owner yet. A `dir` with a
/// `zencopy.json` is a prompt folder of its own, and what is in it is its,
/// not the folder's around it; a link is passed over, which could lead
/// anywhere, and so is a name starting with a dot (`.git`, `.DS_Store`).
/// `left` is how many more entries the walk may look at. `None` for a folder
/// that is no prompt folder and lies in none; otherwise whether the walk got
/// through without running out. A folder inside that cannot be listed is
/// passed over, with a trace; `dir` itself failing to list is the caller's
/// to judge.
fn walk_dir(
    disk: &dyn Disk,
    dir: &Path,
    under: &str,
    owner: Option<(usize, &str)>,
    left: &mut usize,
    folders: &mut Vec<FoundFolder>,
) -> std::io::Result<Option<bool>> {
    // One more than the walk may look at is enough to know there is more,
    // and all that is listed of a folder too large to be one of prompts.
    let mut entries = disk.list(dir, *left + 1)?;
    entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let own = entries.iter().find_map(|(name, entry)| match entry {
        Entry::File(rules) if name == FOLDER_FILE => Some(*rules),
        _ => None,
    });
    let (owner, place) = match (own, owner) {
        (Some(rules), _) => {
            folders.push(FoundFolder {
                path: under.to_string(),
                dir: dir.to_path_buf(),
                rules,
                files: Vec::new(),
            });
            (folders.len() - 1, "")
        }
        (None, Some(owner)) => owner,
        (None, None) => return Ok(None),
    };
    for (name, entry) in entries {
        if *left == 0 {
            return Ok(Some(false));
        }
        *left -= 1;
        let part = match entry {
            Entry::Folder => name.as_str(),
            Entry::File(_) => match name.strip_suffix(".md") {
                Some(stem) => stem,
                // The folder's own file.
                None => continue,
            },
            Entry::Other => continue,
        };
        let path = dir.join(&name);
        if !is_path_part(part) {
            warn_once(format!(
                "prompt folder: {} cannot be part of a prompt's path, passed over",
                path.display()
            ));
            continue;
        }
        let inside = within(place, part);
        if let Entry::File(stamp) = entry {
            folders[owner].files.push(Found {
                path: inside,
                file: path,
                stamp,
            });
            continue;
        }
        let under = within(under, part);
        match walk_dir(disk, &path, &under, Some((owner, &inside)), left, folders) {
            Ok(Some(false)) => return Ok(Some(false)),
            Ok(_) => {}
            Err(error) => warn_once(format!(
                "prompt folder: {} cannot be listed ({error}), passed over",
                path.display()
            )),
        }
    }
    Ok(Some(true))
}

/// Your own folder: `prompts/` in the config dir.
pub(crate) fn own_root(handle: &tauri::AppHandle) -> Result<Root, String> {
    Ok(Root::yours(config_dir(handle)?.join("prompts")))
}

/// Make `dir` a prompt folder if it is not one: the folders that lead to it,
/// and its `zencopy.json`, with no rules. Whether it is one is what a walk
/// says (`is_prompt_folder`), and the file is only ever made anew: where
/// something else goes by its name — a link, a folder — nothing is written
/// through it or over it, and that is the failure.
fn make_prompt_folder(dir: &Path) -> Result<(), String> {
    use std::io::Write;

    if is_prompt_folder(dir) {
        return Ok(());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(folder_file(dir))
        .and_then(|mut file| file.write_all(NEW_FOLDER_FILE.as_bytes()))
        .map_err(|e| format!("{FOLDER_FILE}: {e}"))
}

/// See to it that your own folder is there, and a prompt folder: the app
/// makes it, so that it is one like any other from the first start on.
pub(crate) fn ensure_own_folder(handle: &tauri::AppHandle) {
    own_root(handle)
        .and_then(|own| make_prompt_folder(&own.path))
        .or_log("make your own prompt folder");
}

/// The settings key of the folders you added: a list of them, in the order
/// the settings window shows them. An entry is an object that says what the
/// folder is and where: `path` for a folder on the disk, `git` for a
/// repository, by its address — the app keeps a copy of that one, and where
/// the copy is follows from the address (`copy_of`), so the store says it
/// nowhere.
const FOLDERS_KEY: &str = "promptFolders";

/// The folders the settings store lists, in the order of the list —
/// `copies` being where the copies of repositories are kept. An entry that
/// is neither a folder nor a repository is passed over, with a trace, and so
/// is one listed a second time. The trace says where in the list the entry
/// is, not what it says: an address may carry a sign-in.
fn added_from(stored: Option<serde_json::Value>, copies: &Path) -> Vec<Root> {
    let Some(serde_json::Value::Array(entries)) = stored else {
        return Vec::new();
    };
    let mut added: Vec<Root> = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let read = match (entry["path"].as_str(), entry["git"].as_str()) {
            (Some(path), None) => Some(Root::added(PathBuf::from(path))),
            (None, Some(address)) => Root::copy(copies, address),
            _ => None,
        };
        match read {
            Some(read) if !added.iter().any(|known| known.path == read.path) => added.push(read),
            _ => warn_once(format!(
                "settings: entry {} of the prompt folders is no folder or repository of its own, ignored",
                at + 1
            )),
        }
    }
    added
}

/// The folders as the settings store lists them (see `added_from`).
fn stored(added: &[Root]) -> serde_json::Value {
    added
        .iter()
        .map(|root| match &root.git {
            Some(address) => serde_json::json!({ "git": address }),
            None => serde_json::json!({ "path": root.path.to_string_lossy() }),
        })
        .collect()
}

/// The folders you added. Read from the settings store at every call, so a
/// folder added in the settings window counts from the next copy. Where the
/// app has no place for its data there is no settings store either, and
/// nothing is listed.
fn added(handle: &tauri::AppHandle) -> Vec<Root> {
    let Some(copies) = copies(handle) else {
        return Vec::new();
    };
    added_from(store_value(handle, FOLDERS_KEY), &copies)
}

/// Change the list of the folders you added, in the settings store.
fn edit_added(
    handle: &tauri::AppHandle,
    change: impl FnOnce(&mut Vec<Root>),
) -> Result<(), String> {
    let copies = copies(handle).ok_or_else(|| "data dir unavailable".to_string())?;
    store_edit(
        handle,
        FOLDERS_KEY,
        |stored| added_from(stored, &copies),
        |added| Ok(stored(added)),
        change,
    )
}

/// Every place prompt folders are looked for: yours first, then the folders
/// you added, in the order of their list in the settings window. The order
/// is the order of precedence — the order their rules are looked at.
pub(crate) fn roots(handle: &tauri::AppHandle) -> Vec<Root> {
    own_root(handle).into_iter().chain(added(handle)).collect()
}

/// What each of `paths` is called on screen: its folder's name — with the
/// names of the folders it is in before it, as many as it takes, where two
/// of them have the same (`Team A/prompts`, `Team B/prompts`). Nothing is
/// known by this name: it is worked out anew whenever it is shown, so it may
/// change with the list.
fn titles(paths: &[&Path]) -> Vec<String> {
    let parts = |path: &Path| -> Vec<String> {
        path.components()
            .filter_map(|part| match part {
                std::path::Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect()
    };
    let named: Vec<Vec<String>> = paths.iter().map(|path| parts(path)).collect();
    let last =
        |parts: &[String], count: usize| parts[parts.len().saturating_sub(count)..].join("/");
    named
        .iter()
        .enumerate()
        .map(|(at, parts)| {
            let alone = |count: &usize| {
                named.iter().enumerate().all(|(other, others)| {
                    other == at || last(others, *count) != last(parts, *count)
                })
            };
            match (1..=parts.len()).find(alone) {
                Some(count) => last(parts, count),
                // Nothing tells it apart, or it has no name (a drive's
                // root): as it is written.
                None => paths[at].display().to_string(),
            }
        })
        .collect()
}

/// What each of `roots` is called on screen: an added one by its title
/// (`titles`), your own by nothing — its prompts are listed under no
/// folder's name.
pub(crate) fn root_titles(roots: &[Root]) -> Vec<String> {
    let added: Vec<&Path> = roots
        .iter()
        .filter(|root| root.added)
        .map(|root| root.path.as_path())
        .collect();
    let mut titles = titles(&added).into_iter();
    roots
        .iter()
        .map(|root| match root.added {
            true => titles.next().unwrap_or_default(),
            false => String::new(),
        })
        .collect()
}

/// A path as the file system resolves it, so that a second spelling of one
/// place is recognized. Of a path that is not there — an added folder while
/// its drive is away — the part that is there is resolved and the rest
/// follows as it is written: the system's spelling is not the written one (a
/// link on the way; on Windows the `\\?\` form, always), so a path left as
/// written would never be found to lie in one that resolved.
fn resolved(path: &Path) -> PathBuf {
    path.ancestors()
        .find_map(|there| {
            let real = std::fs::canonicalize(there).ok()?;
            let rest = path.strip_prefix(there).ok()?;
            Some(if rest.as_os_str().is_empty() {
                real
            } else {
                real.join(rest)
            })
        })
        // Nothing of it is there, down to its root: as it is written.
        .unwrap_or_else(|| path.to_path_buf())
}

/// What a picked folder is to the folders prompt folders are looked for in.
#[derive(Debug, PartialEq)]
enum Place {
    /// It is one of them — yours (`None`), or the added one at that place in
    /// the list.
    Is(Option<usize>),
    /// It lies in one of them, and is found from there if it is a prompt
    /// folder.
    In(Option<usize>),
    /// One of them lies in it: adding it would have that one's prompt
    /// folders found twice.
    Holds(Option<usize>),
    /// It has nothing to do with any of them.
    Apart,
}

/// Where the folder at `path` is among yours (`own`) and the ones you
/// added.
fn place(path: &Path, own: Option<&Path>, added: &[Root]) -> Place {
    let picked = resolved(path);
    let known = own.map(|own| (None, resolved(own))).into_iter().chain(
        added
            .iter()
            .enumerate()
            .map(|(at, root)| (Some(at), resolved(&root.path))),
    );
    for (which, known) in known {
        if picked == known {
            return Place::Is(which);
        } else if picked.starts_with(&known) {
            return Place::In(which);
        } else if known.starts_with(&picked) {
            return Place::Holds(which);
        }
    }
    Place::Apart
}

/// Whether the folder at `dir` is a prompt folder — as a walk tells: its
/// `zencopy.json` is a file itself, not a link to one.
fn is_prompt_folder(dir: &Path) -> bool {
    std::fs::symlink_metadata(folder_file(dir)).is_ok_and(|file| file.is_file())
}

/// Why a folder that stands so to the folders prompt folders are looked for
/// in is not listed, if it has to do with one of them — for the settings
/// window to say in the user's language: it is your own folder ("own"),
/// listed already ("exists"), or it and a listed folder are one inside the
/// other ("overlaps" — a prompt folder found from the listed one it lies in,
/// or a folder that holds a listed one, whose prompt folders would be found
/// twice) — the last two with what that folder is called.
fn refusal(standing: &Place, added: &[Root]) -> Option<PromptError> {
    // For a folder that has to do with a known one: yours (`None`), or the
    // added one at that place in the list.
    let refused = |which: &Option<usize>, code: &'static str| match which {
        Some(at) => PromptError::with(code, root_titles(added).swap_remove(*at)),
        None => PromptError::code("own"),
    };
    match standing {
        Place::Apart => None,
        Place::Is(which) => Some(refused(which, "exists")),
        Place::In(which) | Place::Holds(which) => Some(refused(which, "overlaps")),
    }
}

/// What to do with a folder picked at `path`: `Ok(true)` to list it,
/// `Ok(false)` where it needs no listing — it lies in a folder prompt
/// folders are looked for in already, and is not one yet: once it is, it is
/// found from there. Not so in a repository's copy, where no prompt folder
/// is made. Or why it is not taken (`refusal`).
fn admit(path: &Path, own: Option<&Path>, added: &[Root]) -> Result<bool, PromptError> {
    let copy = |which: Option<usize>| which.is_some_and(|at| added[at].git.is_some());
    match place(path, own, added) {
        Place::In(which) if !copy(which) && !is_prompt_folder(path) => Ok(false),
        standing => refusal(&standing, added).map_or(Ok(true), Err),
    }
}

/// Your own folder and the ones you added: what a folder that is to be
/// listed is held against.
fn known(app: &tauri::AppHandle) -> (Option<PathBuf>, Vec<Root>) {
    (own_root(app).ok().map(|own| own.path), added(app))
}

/// Put `root` on the list of the folders you added, last.
fn add_to_list(app: &tauri::AppHandle, root: Root) -> Result<(), PromptError> {
    log::info!("prompt folder added: {}", root.path.display());
    edit_added(app, |added| added.push(root)).map_err(PromptError::failed)
}

/// Take the folder at `path` into the list, last, after `admit` — making it
/// a prompt folder first where `make` says the user asked for that. Its
/// prompts and rules are read from then on, and every copy looks for what
/// has changed in them, so what its owner changes arrives with their file
/// sync. `Ok(false)` for a folder that is no prompt folder and is not to be
/// made one: nothing was done, and the settings window asks.
fn take(app: &tauri::AppHandle, path: &Path, make: bool) -> Result<bool, PromptError> {
    let (own, added) = known(app);
    let list = admit(path, own.as_deref(), &added)?;
    if !is_prompt_folder(path) {
        if !make {
            return Ok(false);
        }
        make_prompt_folder(path).map_err(PromptError::failed)?;
        log::info!("prompt folder made: {}", path.display());
    }
    if list {
        add_to_list(app, Root::added(path.to_path_buf()))?;
    }
    Ok(true)
}

/// Pick a folder and add it, last in the list. Only a prompt folder is
/// added: for one that is not, the answer is its path, for the settings
/// window to ask whether to make it one (`make_prompt_folder_at`) — and
/// nothing, where the folder was added or the picker cancelled. The dialog
/// stays on the Rust side, so the webview needs no dialog permission, and it
/// is `window`'s, the one that asked. It is waited for where it holds up no
/// other command (`off_runtime`).
#[tauri::command]
pub(crate) async fn add_prompt_folder(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<Option<String>, PromptError> {
    let pick = move || {
        let Some(picked) = file_dialog(&window).blocking_pick_folder() else {
            return Ok(None);
        };
        let path = picked.into_path().map_err(PromptError::failed)?;
        let taken = take(&app, &path, false)?;
        Ok((!taken).then(|| path.to_string_lossy().into_owned()))
    };
    off_runtime(pick).await.map_err(PromptError::failed)?
}

/// Make the folder at `path` a prompt folder — the user was asked, and said
/// so — and add it, unless it lies in a folder that is listed, where it is
/// found from now on.
#[tauri::command(async)]
pub(crate) fn make_prompt_folder_at(
    app: tauri::AppHandle,
    path: String,
) -> Result<(), PromptError> {
    take(&app, Path::new(&path), true).map(|_| ())
}

/// Make the copy of the repository at `address` and put it on the list,
/// last. Only a prompt folder is added, and a repository is its owner's to
/// make one: a copy with no `zencopy.json` at its top goes again
/// ("repository-plain"). And its copy has to lie apart from every folder on
/// the list, as the app's data does unless somebody listed that.
fn add_repository(app: &tauri::AppHandle, address: &str) -> Result<(), PromptError> {
    let copies = copies(app).ok_or_else(|| PromptError::failed("data dir unavailable"))?;
    let root = Root::copy(&copies, address)
        .ok_or_else(|| PromptError::failed("that is no address of a repository"))?;
    let (own, added) = known(app);
    if let Some(why) = refusal(&place(&root.path, own.as_deref(), &added), &added) {
        return Err(why);
    }
    // What is there and on no list is nobody's: an earlier attempt's.
    discard(&copies, &root.path).map_err(PromptError::failed)?;
    let copied = bring(address, &root.path)
        .map_err(PromptError::failed)
        .and_then(|()| match is_prompt_folder(&root.path) {
            true => Ok(()),
            false => Err(PromptError::code("repository-plain")),
        });
    if let Err(why) = copied {
        discard(&copies, &root.path).or_log("delete what was copied of a repository");
        return Err(why);
    }
    add_to_list(app, root)
}

/// Add the repository at `address`, last in the list: a copy of its newest
/// state is made, and is a folder prompt folders are looked for in from then
/// on, which the app keeps up to date (repositories.rs). The copying takes
/// as long as the network does, and is waited for where it holds up no other
/// command (`off_runtime`).
#[tauri::command]
pub(crate) async fn add_prompt_repository(
    app: tauri::AppHandle,
    address: String,
) -> Result<(), PromptError> {
    off_runtime(move || add_repository(&app, address.trim()))
        .await
        .map_err(PromptError::failed)?
}

/// Where in the list the folder at `path` is.
fn position(added: &[Root], path: &str) -> Option<usize> {
    added.iter().position(|root| root.path == Path::new(path))
}

/// Stop looking into an added folder. A folder is not touched; the copy of a
/// repository goes with its entry — it is the app's own, and adding the
/// repository again brings it back. It is deleted on a thread of its own,
/// with a trace where that fails: the deletion waits for a run of git that
/// is under way, and the list is what was asked to change.
#[tauri::command]
pub(crate) fn remove_prompt_folder(app: tauri::AppHandle, path: String) -> Result<(), String> {
    let mut removed = None;
    edit_added(&app, |added| {
        if let Some(at) = position(added, &path) {
            removed = Some(added.remove(at));
            log::info!("prompt folder removed from the list: {path}");
        }
    })?;
    match (removed.filter(|root| root.git.is_some()), copies(&app)) {
        (Some(copy), Some(copies)) => aside(move || {
            discard(&copies, &copy.path).or_log("delete a repository's copy");
        }),
        _ => Ok(()),
    }
}

/// Move the folder at `path` one place up or down the list, if there is a
/// place to move to.
fn move_one(added: &mut [Root], path: &str, up: bool) {
    let Some(at) = position(added, path) else {
        return;
    };
    let to = if up { at.checked_sub(1) } else { Some(at + 1) };
    if let Some(to) = to.filter(|to| *to < added.len()) {
        added.swap(at, to);
    }
}

/// Move an added folder one place up or down the list. The list's order is
/// the order the folders' rules are looked at, so this is how you say whose
/// rule runs where two folders' rules match the same copy.
#[tauri::command]
pub(crate) fn move_prompt_folder(
    app: tauri::AppHandle,
    path: String,
    up: bool,
) -> Result<(), String> {
    edit_added(&app, |added| move_one(added, &path, up))
}

/// Show a folder in the system's file browser: yours, or one you added — the
/// one at `path`, which is one of those prompt folders are looked for in and
/// no other, whatever a window says. `(async)`: a folder on a drive that
/// does not answer is the shell's to wait for, not every window's.
#[tauri::command(async)]
pub(crate) fn open_prompt_folder(app: tauri::AppHandle, path: String) -> Result<(), String> {
    let root = roots(&app)
        .into_iter()
        .find(|root| root.path == Path::new(&path))
        .ok_or_else(|| format!("no prompt folder {path:?}"))?;
    open_dir(&app, &root.path)
}

/// What the tests of this module and of its users build folders with.
#[cfg(test)]
pub(crate) mod fixtures {
    use std::path::Path;

    /// Write a prompt file labelled `label` at `path`, with the folders that
    /// lead to it.
    pub(crate) fn write_prompt(path: &Path, label: &str) {
        std::fs::create_dir_all(path.parent().expect("a file has a parent")).expect("mkdir");
        std::fs::write(path, format!("---\nlabel: {label}\n---\n\nBody\n")).expect("write");
    }

    /// Make `dir` a prompt folder whose rules are `rules` — the JSON of the
    /// `rules` list of its `zencopy.json`.
    pub(crate) fn write_folder(dir: &Path, rules: &str) {
        std::fs::create_dir_all(dir).expect("mkdir");
        std::fs::write(
            dir.join(super::FOLDER_FILE),
            format!("{{ \"rules\": {rules} }}"),
        )
        .expect("write");
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{write_folder, write_prompt};
    use super::*;

    /// What a walk found, as the paths of the prompt folders and of their
    /// prompts.
    fn found(walk: Walk) -> Vec<(String, Vec<String>)> {
        let Walk::Folders(folders) = walk else {
            panic!("{walk:?} is no walk of a prompt folder");
        };
        folders
            .into_iter()
            .map(|folder| {
                let files = folder.files.into_iter().map(|file| file.path).collect();
                (folder.path, files)
            })
            .collect()
    }

    fn folder(path: &str, files: &[&str]) -> (String, Vec<String>) {
        (
            path.to_string(),
            files.iter().map(|file| (*file).to_string()).collect(),
        )
    }

    /// A prompt is known in its prompt folder by where its file is there;
    /// what the app knows it by is that place under the folder that was
    /// walked — and, in an added one, the folder's path before it.
    #[test]
    fn a_prompt_is_known_by_where_its_file_is() {
        let dir = crate::config::scratch_dir("folders-paths");
        write_folder(&dir, "[]");
        for file in ["top.md", "mail/reply.md", "mail/v1.2.md", "mail/deep/er.md"] {
            write_prompt(&dir.join(file), "X");
        }
        let own = Root::yours(dir.clone());
        let added = Root::added(dir.clone());
        let files = ["mail/deep/er", "mail/reply", "mail/v1.2", "top"];
        assert_eq!(found(own.walk(&OnDisk)), [folder("", &files)]);
        assert_eq!(
            found(added.walk(&OnDisk)),
            found(own.walk(&OnDisk)),
            "a folder reads the same whoever's it is"
        );
        assert_eq!(own.id_of("mail/reply"), "mail/reply");
        assert_eq!(
            added.id_of("mail/reply"),
            format!("{}/mail/reply", dir.display())
        );
        assert_eq!(within("", "reply"), "reply");
        assert_eq!(within("Team", ""), "Team");
        assert_eq!(
            within("teams/sales", "mail/reply"),
            "teams/sales/mail/reply"
        );

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A folder with a zencopy.json is a prompt folder wherever it is under
    /// the folder that was added, and a prompt belongs to the nearest one
    /// above it. A folder without the file is not looked into at all.
    #[test]
    fn a_prompt_belongs_to_the_nearest_prompt_folder_above_it() {
        let dir = crate::config::scratch_dir("folders-nested");
        for folder in ["", "b", "a", "a/deep/er", "plain/c"] {
            write_folder(&dir.join("shared").join(folder), "[]");
        }
        for file in [
            "top.md",
            "notes/kept.md",
            "a/one.md",
            "a/deep/two.md",
            "a/deep/er/three.md",
            "b/four.md",
            "plain/five.md",
            "plain/c/six.md",
        ] {
            write_prompt(&dir.join("shared").join(file), "X");
        }
        let shared = Root::added(dir.join("shared"));
        let walk = shared.walk(&OnDisk);
        assert_eq!(
            found(walk),
            [
                folder("", &["notes/kept", "plain/five", "top"]),
                folder("a", &["deep/two", "one"]),
                folder("a/deep/er", &["three"]),
                folder("b", &["four"]),
                folder("plain/c", &["six"]),
            ]
        );
        assert_eq!(
            shared.walk(&OnDisk),
            Walk::Folders(match shared.walk(&OnDisk) {
                Walk::Folders(folders) => folders,
                other => panic!("{other:?}"),
            }),
            "a walk is the same every time"
        );

        write_prompt(&dir.join("loose/a.md"), "X");
        write_folder(&dir.join("loose/inside"), "[]");
        assert_eq!(
            Root::added(dir.join("loose")).walk(&OnDisk),
            Walk::Plain,
            "no zencopy.json at its root: not looked into, whatever is inside"
        );
        assert_eq!(Root::added(dir.join("missing")).walk(&OnDisk), Walk::Away);

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// What is not a prompt file is passed over: hidden names, other
    /// extensions, links, and names that could not be a file's elsewhere.
    #[test]
    fn only_markdown_files_under_plain_names_are_prompts() {
        let dir = crate::config::scratch_dir("folders-walk");
        write_folder(&dir, "[]");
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
        write_folder(&outside, "[]");
        write_prompt(&outside.join("d.md"), "X");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, dir.join("linked")).expect("symlink a folder");
            std::os::unix::fs::symlink(outside.join("d.md"), dir.join("linked.md"))
                .expect("symlink a file");
            // A name macOS and Linux take and Windows does not.
            write_prompt(&dir.join("what?.md"), "X");
        }
        assert_eq!(
            found(Root::yours(dir.clone()).walk(&OnDisk)),
            [folder("", &["a", "sub/c"])]
        );

        std::fs::remove_dir_all(&dir).expect("cleanup");
        std::fs::remove_dir_all(&outside).expect("cleanup");
    }

    /// A folder is walked up to its limit and no further — whatever the
    /// walk meets counts, a prompt or not.
    #[test]
    fn a_folder_is_walked_up_to_its_limit() {
        let dir = crate::config::scratch_dir("folders-limit");
        write_folder(&dir, "[]");
        for file in ["a.txt", "b/1.md", "b/2.md", "c.md"] {
            write_prompt(&dir.join(file), "X");
        }
        let walk = |mut left: usize| {
            let mut folders = Vec::new();
            let whole = walk_dir(&OnDisk, &dir, "", None, &mut left, &mut folders)
                .expect("the folder is there")
                .expect("and a prompt folder");
            let files: Vec<String> = folders
                .into_iter()
                .flat_map(|folder| folder.files)
                .map(|file| file.path)
                .collect();
            (whole, files)
        };
        // Six looks take in everything: a.txt, b, its two files, c.md and
        // the folder's own file.
        let all = ["b/1", "b/2", "c"].map(str::to_string).to_vec();
        assert_eq!(walk(6), (true, all));
        // Three reach b's first file and stop there.
        assert_eq!(walk(3), (false, vec!["b/1".to_string()]));

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A folder is listed once, and only where it has nothing to do with a
    /// folder prompt folders are looked for in already: your own and what is
    /// around it, a folder listed already, one that holds a listed folder,
    /// and a prompt folder inside a listed one are refused — and a folder
    /// inside one that is no prompt folder yet needs no listing.
    #[test]
    fn a_folder_is_listed_once() {
        let dir = crate::config::scratch_dir("folders-admit");
        let own = dir.join("config/prompts");
        let team = dir.join("drive/Team");
        let other = dir.join("elsewhere/Team");
        for path in [&own, &own.join("work"), &team, &team.join("sales"), &other] {
            write_folder(path, "[]");
        }
        std::fs::create_dir_all(team.join("new")).expect("mkdir");
        std::fs::create_dir_all(own.join("new")).expect("mkdir");

        let mut added = Vec::new();
        assert_eq!(admit(&team, Some(&own), &added), Ok(true));
        added.push(Root::added(team.clone()));
        assert_eq!(admit(&other, Some(&own), &added), Ok(true));
        for (path, why) in [
            (team.clone(), PromptError::with("exists", "Team")),
            (team.join("sales"), PromptError::with("overlaps", "Team")),
            (dir.join("drive"), PromptError::with("overlaps", "Team")),
            (own.clone(), PromptError::code("own")),
            (dir.join("config"), PromptError::code("own")),
            (own.join("work"), PromptError::code("own")),
        ] {
            assert_eq!(
                admit(&path, Some(&own), &added),
                Err(why),
                "{}",
                path.display()
            );
        }
        for inside in [team.join("new"), own.join("new")] {
            assert_eq!(
                admit(&inside, Some(&own), &added),
                Ok(false),
                "{}",
                inside.display()
            );
        }
        // No prompt folder is made in a repository's copy: a folder in one
        // is refused, whatever it is.
        let copies = dir.join("repositories");
        let copy = Root::copy(&copies, "example.com:team/handbook").expect("a copy");
        std::fs::create_dir_all(copy.path.join("new")).expect("mkdir");
        added.push(copy.clone());
        assert_eq!(
            admit(&copy.path.join("new"), Some(&own), &added),
            Err(PromptError::with("overlaps", "handbook"))
        );

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A folder that is not there yet is spelled the way the system spells
    /// the folder it will be in (the temp dir is behind a link on macOS;
    /// Windows puts `\\?\` in front), or it would never be found to lie in a
    /// folder that is there.
    #[test]
    fn a_folder_that_is_not_there_is_resolved_as_far_as_it_is() {
        let dir = crate::config::scratch_dir("folders-resolved");
        let config = dir.join("config");
        std::fs::create_dir_all(&config).expect("mkdir");
        let own = config.join("prompts");

        assert_eq!(
            resolved(&own),
            std::fs::canonicalize(&config)
                .expect("the folder is there")
                .join("prompts")
        );
        assert_eq!(place(&config, Some(&own), &[]), Place::Holds(None));
        assert_eq!(place(&own.join("work"), Some(&own), &[]), Place::In(None));
        assert_eq!(place(&dir.join("beside"), Some(&own), &[]), Place::Apart);

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A folder is called by its own name on screen, and by as much of where
    /// it is as tells it from another of that name.
    #[test]
    fn a_folder_is_called_by_its_name_and_no_more_than_tells_it_apart() {
        let paths = [
            "/drive/Team A/prompts",
            "/drive/Team B/prompts",
            "/drive/Sales",
            "/other/x/Team A/prompts",
            "/",
        ];
        let paths: Vec<&Path> = paths.iter().map(Path::new).collect();
        assert_eq!(
            titles(&paths),
            [
                "drive/Team A/prompts",
                "Team B/prompts",
                "Sales",
                "x/Team A/prompts",
                "/"
            ]
        );
        assert_eq!(titles(&[Path::new("/drive/Team")]), ["Team"]);
        assert!(titles(&[]).is_empty());
    }

    /// The folders at `paths`, as a list of added ones.
    fn folders(paths: [&str; 3]) -> Vec<Root> {
        paths.map(|path| Root::added(PathBuf::from(path))).to_vec()
    }

    /// Where each of `added` is.
    fn paths(added: &[Root]) -> Vec<&Path> {
        added.iter().map(|root| root.path.as_path()).collect()
    }

    /// The list of added folders keeps the order it is given through the
    /// settings store and back, and a folder moves one place at a time,
    /// never past either end.
    #[test]
    fn the_list_of_added_folders_keeps_its_order() {
        let copies = Path::new("/data/repositories");
        let mut added = folders(["/drive/Zeta", "/drive/alpha", "/drive/Mid"]);
        assert_eq!(added_from(Some(stored(&added)), copies), added);

        move_one(&mut added, "/drive/Mid", true);
        assert_eq!(
            added,
            folders(["/drive/Zeta", "/drive/Mid", "/drive/alpha"])
        );
        move_one(&mut added, "/drive/Zeta", false);
        assert_eq!(
            added,
            folders(["/drive/Mid", "/drive/Zeta", "/drive/alpha"])
        );
        for (path, up) in [
            ("/drive/Mid", true),
            ("/drive/alpha", false),
            ("/gone", true),
        ] {
            move_one(&mut added, path, up);
            assert_eq!(
                added,
                folders(["/drive/Mid", "/drive/Zeta", "/drive/alpha"]),
                "{path}"
            );
        }
    }

    /// What the settings store holds is read for what it is: an entry that
    /// is no folder and no repository, or one listed already, is passed over
    /// alone.
    #[test]
    fn a_stored_entry_that_is_no_folder_is_passed_over() {
        let copies = Path::new("/data/repositories");
        let listed = serde_json::json!([
            { "path": "/drive/Team" },
            { "path": "/drive/Team" },
            { "name": "No path" },
            "/a/string",
            { "path": "/drive/Other", "more": true },
            { "path": "/drive/Both", "git": "example.com:team/both" },
            { "git": "" },
        ]);
        assert_eq!(
            paths(&added_from(Some(listed), copies)),
            ["/drive/Team", "/drive/Other"].map(Path::new)
        );
        for nothing in [None, Some(serde_json::json!({ "Team": "/drive/Team" }))] {
            assert!(added_from(nothing, copies).is_empty());
        }
    }

    /// A repository is listed by its address alone, and where its copy is
    /// follows from that: the same repository reached another way is the
    /// same entry.
    #[test]
    fn a_repository_is_listed_by_its_address() {
        let copies = Path::new("/data/repositories");
        let listed = serde_json::json!([
            { "git": "https://example.com/team/prompts.git" },
            { "path": "/drive/Team" },
            { "git": "git@example.com:team/prompts.git" },
        ]);
        let added = added_from(Some(listed), copies);
        assert_eq!(
            added,
            [
                Root {
                    added: true,
                    path: copies.join("example.com").join("team").join("prompts"),
                    git: Some("https://example.com/team/prompts.git".to_string()),
                },
                Root::added(PathBuf::from("/drive/Team")),
            ]
        );
        assert_eq!(
            stored(&added),
            serde_json::json!([
                { "git": "https://example.com/team/prompts.git" },
                { "path": "/drive/Team" },
            ])
        );
        assert_eq!(root_titles(&added), ["prompts", "Team"]);
    }

    /// Making a folder a prompt folder writes its file, and leaves alone one
    /// that is there. Where something else goes by the file's name — a
    /// folder, a link — the folder is no prompt folder, as a walk says, and
    /// making it one fails rather than write through or over what is there.
    #[test]
    fn a_prompt_folder_is_made_once() {
        let dir = crate::config::scratch_dir("folders-made");
        let new = dir.join("deep/new");
        assert!(!is_prompt_folder(&new));
        make_prompt_folder(&new).expect("made");
        assert!(is_prompt_folder(&new));
        assert_eq!(
            found(Root::added(new.clone()).walk(&OnDisk)),
            [folder("", &[])]
        );

        std::fs::write(folder_file(&new), r#"{ "rules": [{}] }"#).expect("write");
        make_prompt_folder(&new).expect("left alone");
        assert_eq!(
            std::fs::read_to_string(folder_file(&new)).expect("read"),
            r#"{ "rules": [{}] }"#
        );

        let taken = dir.join("taken");
        std::fs::create_dir_all(folder_file(&taken)).expect("mkdir");
        assert!(!is_prompt_folder(&taken));
        assert!(make_prompt_folder(&taken).is_err());
        assert_eq!(Root::added(taken).walk(&OnDisk), Walk::Plain);

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A folder with more in it than a walk looks at is a prompt folder all
    /// the same: its own file is found by its name, wherever the listing
    /// stops.
    #[test]
    fn a_folder_s_own_file_is_found_past_the_listing_s_end() {
        let dir = crate::config::scratch_dir("folders-crowded");
        write_folder(&dir, "[]");
        for name in ["a", "b", "c", "d"] {
            std::fs::write(dir.join(format!("{name}.txt")), "x").expect("write");
        }
        for most in 1..=6 {
            let listed = OnDisk.list(&dir, most).expect("listed");
            assert!(
                listed.iter().any(|(name, _)| name == FOLDER_FILE),
                "{most} of five entries"
            );
        }
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A file of a prompt folder is read as text up to the size such a file
    /// has, and not beyond it.
    #[test]
    fn a_file_larger_than_a_prompt_is_not_text() {
        let limit = usize::try_from(MAX_FILE_BYTES).expect("fits");
        assert_eq!(text_in(vec![b'a'; limit]).map(|text| text.len()), Ok(limit));
        assert!(text_in(vec![b'a'; limit + 1]).is_err());
        assert!(text_in(vec![0xff, 0xfe]).is_err());
        assert!(too_large(MAX_FILE_BYTES).is_none());
        assert!(too_large(MAX_FILE_BYTES + 1).is_some());
    }
}
