//! Prompts: the pre-installed set, the .md files of the prompt folders
//! (yours and the ones you added — see folders.rs), and every command the
//! settings editor and the popup switcher call.

use crate::OrLog;
use crate::config::write_file;
use crate::folders::{Folder, as_file_name, folders, own_folder};
use crate::rules::{edit_rules_json, purge_prompt_from_rules_object};
use crate::warn_once;
use std::path::{Path, PathBuf};
use tauri::Manager;

/// Where a prompt comes from, which is also what may be done with it.
#[derive(Clone)]
pub(crate) enum Origin {
    /// Ships with the app: immutable, its text embedded.
    Builtin,
    /// The file of your own folder that defines it — these are the only
    /// prompts the app writes and removes.
    Yours(PathBuf),
    /// The file that defines it, in the folder you added under the name
    /// `folder`: its owner's to change, yours to read.
    Shared { folder: String, file: PathBuf },
}

/// A prompt, ready to run: what its file says, under the id it is known by.
#[derive(Clone)]
pub(crate) struct Prompt {
    /// What the prompt is known by everywhere — rules, the quick slots, the
    /// usage statistics. A pre-installed prompt's is fixed (`zencopy-…`); a
    /// file's is its place in its folder: the path there without `.md`,
    /// behind the folder's name when the folder is one you added
    /// (`Team/mail/reply`). No file states its id, so none can state a wrong
    /// one.
    pub(crate) id: String,
    pub(crate) label: String,
    /// The frontmatter's `role`; what the prompt runs with is `roles()`.
    role: Option<String>,
    pub(crate) instructions: String,
    pub(crate) body: String,
    origin: Origin,
}

/// The catalog role every config maps (REQUIRED_ROLES in src/lib/llm.ts,
/// pinned by a ts_mirror test in lib.rs).
pub(crate) const DEFAULT_ROLE: &str = "default";

impl Prompt {
    /// The prompt that `file` defines under `id`. One with no label of its
    /// own is labelled with the last part of its id, its file's name.
    fn new(id: String, file: PromptFile, origin: Origin) -> Self {
        let label = file
            .label
            .filter(|label| !label.trim().is_empty())
            .unwrap_or_else(|| {
                id.rsplit_once('/')
                    .map_or(&*id, |(_, name)| name)
                    .to_string()
            });
        Self {
            id,
            label,
            role: file.role,
            instructions: file.instructions,
            body: file.body,
            origin,
        }
    }

    fn is_builtin(&self) -> bool {
        matches!(self.origin, Origin::Builtin)
    }

    /// The file to rewrite or remove for this prompt: one of your own folder.
    /// A pre-installed prompt has no file, and a shared one's is not yours.
    fn own_file(&self) -> Option<&Path> {
        match &self.origin {
            Origin::Yours(file) => Some(file),
            Origin::Builtin | Origin::Shared { .. } => None,
        }
    }

    /// The prompt's .md source: the embedded copy of a pre-installed one, the
    /// file of any other. The text IS the prompt — importing it into another
    /// ZenCopy reinstalls it, and so does putting the file in a prompt
    /// folder.
    fn source(&self) -> Result<String, String> {
        match &self.origin {
            Origin::Builtin => DEFAULT_PROMPTS
                .iter()
                .find(|(id, _)| *id == self.id)
                .map(|(_, raw)| (*raw).to_string())
                .ok_or_else(|| format!("no pre-installed prompt {:?}", self.id)),
            Origin::Yours(file) | Origin::Shared { file, .. } => {
                std::fs::read_to_string(file).map_err(|e| e.to_string())
            }
        }
    }

    /// The catalog role the prompt names. A pre-installed prompt names one
    /// without declaring it: its own id (`zencopy-summarize`), the name
    /// rules.json already knows it by. A prompt that joins DEFAULT_PROMPTS
    /// has its role and one that leaves takes it along — no list of these
    /// roles exists anywhere. And the id carries the prefix no user's prompt
    /// can take, so a role a user makes up for prompts of their own
    /// (`summarize`) never moves a pre-installed one. A user's prompt names
    /// what its frontmatter says, or nothing.
    pub(crate) fn role(&self) -> Option<&str> {
        if self.is_builtin() {
            Some(&self.id)
        } else {
            self.role.as_deref()
        }
    }

    /// The catalog roles a run of the prompt tries, in order: it runs with
    /// the first one the config maps (`roleFor` in src/lib/llm-impl.ts).
    /// The role the prompt names comes first. `default` follows it for a
    /// pre-installed prompt, whose role is an offer: mapping it
    /// (`"zencopy-summarize": "provider:model"`) gives that prompt a model
    /// of its own, and a config that says nothing of it — every config the
    /// settings window writes — runs the prompt as `default`. Nothing
    /// follows the role a user's prompt names, which is a choice: left
    /// unmapped it is a config problem and stays one, so a prompt sent to a
    /// local model on purpose never reaches another over a typo. A prompt
    /// naming none runs as `default`.
    pub(crate) fn roles(&self) -> Vec<String> {
        let named = self.role();
        let fallback = (named.is_none() || self.is_builtin()).then_some(DEFAULT_ROLE);
        named
            .into_iter()
            .chain(fallback)
            .map(str::to_string)
            .collect()
    }
}

/// A prompt file's frontmatter, as it is read and as `save_prompt` writes it
/// (a hand-written file can carry more).
///
/// Compatibility contract for the prompt format (shared files live for years
/// in folders, gists and chats): evolve additively only — never remove or
/// repurpose a field, new fields are optional with a default, and unknown
/// fields are ignored (serde's default; never add `deny_unknown_fields`). No
/// version field on purpose: its absence IS version 1, and a breaking change
/// — if one ever becomes unavoidable — introduces an explicit `schema: 2`
/// marker then. One field went before the format had travelled: `id`, from
/// when a file named its prompt; a file that still has the line is read as
/// if it had not.
#[derive(serde::Deserialize, serde::Serialize)]
struct Frontmatter {
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    instructions: Option<String>,
}

/// What a prompt file says — and nothing of what the file cannot know: the
/// id it is known by and where it comes from are for whoever read it to add
/// (`Prompt::new`).
pub(crate) struct PromptFile {
    /// `None` for a file that states none.
    label: Option<String>,
    role: Option<String>,
    instructions: String,
    body: String,
}

/// What a text is when it is not a prompt.
#[derive(Debug, PartialEq)]
pub(crate) enum NotAPrompt {
    /// No frontmatter at all: a README, somebody's notes — a file that never
    /// set out to be a prompt, and a folder may well hold some.
    Plain,
    /// Frontmatter that does not close, or is not what a prompt's is.
    Malformed,
}

/// Parse one prompt file: YAML frontmatter (between `---` lines) + Markdown
/// body. The closing `---` starts its line: a multi-line value in the
/// frontmatter is indented, so a `---` its author wrote there (a rule between
/// two parts of the instructions) is content, not the end.
pub(crate) fn parse_prompt(raw: &str) -> Result<PromptFile, NotAPrompt> {
    let mut lines = raw
        .trim_start_matches(['\u{feff}', '\n', '\r', ' '])
        .lines();
    if lines.next().map(str::trim) != Some("---") {
        return Err(NotAPrompt::Plain);
    }
    let mut frontmatter = String::new();
    let mut closed = false;
    for line in lines.by_ref() {
        if line.trim_end() == "---" {
            closed = true;
            break;
        }
        frontmatter.push_str(line);
        frontmatter.push('\n');
    }
    if !closed {
        return Err(NotAPrompt::Malformed);
    }
    let body = lines.collect::<Vec<_>>().join("\n");
    let meta: Frontmatter =
        serde_yaml_ng::from_str(&frontmatter).map_err(|_| NotAPrompt::Malformed)?;
    Ok(PromptFile {
        label: meta.label,
        role: meta.role,
        instructions: meta.instructions.unwrap_or_default(),
        body: body.trim().to_string(),
    })
}

/// A pre-installed prompt: its id, and the file of that name it is embedded
/// from — a prompt is known by where its file is, and these are no
/// exception.
macro_rules! builtin {
    ($id:literal) => {
        ($id, include_str!(concat!("../prompts/", $id, ".md")))
    };
}

/// The pre-installed prompts, in the order the popup's quick slots and the
/// settings list show them: Summarize leads (it is the routing default for
/// text), Custom closes the row — the one prompt that runs nothing on its own
/// and instead takes the user's typed instruction as its first message (the
/// popup treats its id specially; the template itself is an ordinary one).
///
/// They are authored as files in `src-tauri/prompts/`, a prompt folder like
/// any other with the default rules beside them (kept as real .md so
/// formatters and reviews see them), embedded into the binary at build time,
/// and immutable at runtime — never shipped or seeded as files, a file that
/// would take the name of one defines nothing, and the UI shows them
/// read-only. Customization means adding *new* prompts.
pub(crate) const DEFAULT_PROMPTS: &[(&str, &str)] = &[
    builtin!("zencopy-summarize"),
    builtin!("zencopy-explain"),
    builtin!("zencopy-translate"),
    builtin!("zencopy-polish"),
    builtin!("zencopy-custom"),
];

/// Every pre-installed prompt id carries this prefix — it marks a prompt as
/// official, and reserving it keeps a user's prompts from colliding with
/// future built-ins.
pub(crate) const RESERVED_ID_PREFIX: &str = "zencopy-";

/// Whether `path` — a prompt as a folder knows it (`Folder::id_of`) — is a
/// name only a pre-installed prompt may have, now or in a later version: the
/// prefix on a name of one part. In every folder alike, a file of that name
/// defines no prompt, so the defaults can never be broken or impersonated,
/// and a rule that says the name means the pre-installed prompt. A name of
/// several parts is a file in a subfolder, which no built-in is.
pub(crate) fn is_reserved_id(path: &str) -> bool {
    path.starts_with(RESERVED_ID_PREFIX) && !path.contains('/')
}

/// The most bytes a prompt file may have — a prompt is a few KB of Markdown,
/// so anything huge is a mistake, not a prompt.
const MAX_PROMPT_TEXT_BYTES: u64 = 256 * 1024;

/// The text of the prompt file at `path` — `None` when the file has more
/// bytes than a prompt has, found out by reading one past that many and no
/// further.
fn read_prompt_text(path: &Path) -> std::io::Result<Option<String>> {
    use std::io::Read;

    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_PROMPT_TEXT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PROMPT_TEXT_BYTES {
        return Ok(None);
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

/// What the file at `path` holds for a folder's loader: a prompt; nothing —
/// a file with no frontmatter is a README, not a prompt gone wrong; or the
/// reason it holds none though it set out to.
fn read_prompt_file(path: &Path) -> Result<Option<PromptFile>, String> {
    let text = read_prompt_text(path)
        .map_err(|error| format!("unreadable ({error})"))?
        .ok_or("more bytes than a prompt has")?;
    match parse_prompt(&text) {
        Ok(file) => Ok(Some(file)),
        Err(NotAPrompt::Plain) => Ok(None),
        Err(NotAPrompt::Malformed) => Err("malformed frontmatter".to_string()),
    }
}

/// Every prompt there is, read now: an edit to a file, and a change its
/// owner's file sync brings, take effect at the next copy, without a restart.
pub(crate) fn load_prompts(handle: &tauri::AppHandle) -> Vec<Prompt> {
    read_prompts(&folders(handle))
}

/// The pre-installed prompts (immutable), then the files of each folder,
/// yours first. That is the order of precedence too — where a subfolder of
/// yours and an added folder's name make the same id, yours stands. A file
/// that set out to be a prompt and defines none leaves a trace saying why: a
/// prompt "not doing anything" is undebuggable without it.
pub(crate) fn read_prompts(folders: &[Folder]) -> Vec<Prompt> {
    // The built-ins are compile-time constants — parse their YAML once, not
    // on every capture (cloning a few KB of Strings is far cheaper).
    static BUILTINS: std::sync::LazyLock<Vec<Prompt>> = std::sync::LazyLock::new(|| {
        DEFAULT_PROMPTS
            .iter()
            .filter_map(|(id, raw)| {
                let file = parse_prompt(raw).ok()?;
                Some(Prompt::new((*id).to_string(), file, Origin::Builtin))
            })
            .collect()
    });
    let mut prompts = BUILTINS.clone();
    let mut ids = std::collections::HashSet::new();
    for folder in folders {
        for (path, file) in folder.prompt_files() {
            let id = folder.id_of(&path);
            let read = if is_reserved_id(&path) {
                Err(format!(
                    "the '{RESERVED_ID_PREFIX}' prefix is reserved for pre-installed prompts"
                ))
            } else if ids.contains(&id) {
                Err(format!("its id '{id}' is a prompt of yours already"))
            } else {
                read_prompt_file(&file)
            };
            match read {
                Ok(Some(content)) => {
                    let origin = match folder.name() {
                        None => Origin::Yours(file),
                        Some(name) => Origin::Shared {
                            folder: name.to_string(),
                            file,
                        },
                    };
                    ids.insert(id.clone());
                    prompts.push(Prompt::new(id, content, origin));
                }
                Ok(None) => {}
                Err(reason) => {
                    warn_once(format!("prompt {}: {reason}, file ignored", file.display()))
                }
            }
        }
    }
    prompts
}

/// A prompt as presented to the UI — the popup's switcher and the settings
/// list. `origin` tells the settings UI what is editable: "builtin" ships with
/// the app and is immutable, "custom" is a file of your own folder, and
/// "shared" is a file of the folder named in `folder`, which the app reads
/// and never writes.
#[derive(serde::Serialize)]
pub(crate) struct PromptInfo {
    id: String,
    label: String,
    /// The role the prompt names (`Prompt::role`): what the settings forms
    /// show and edit.
    role: Option<String>,
    /// The roles a run tries (`Prompt::roles`): what the popup's switcher
    /// runs the prompt with.
    roles: Vec<String>,
    instructions: String,
    prompt: String,
    origin: &'static str,
    folder: Option<String>,
}

impl From<Prompt> for PromptInfo {
    fn from(prompt: Prompt) -> Self {
        let (origin, folder) = match &prompt.origin {
            Origin::Builtin => ("builtin", None),
            Origin::Yours(_) => ("custom", None),
            Origin::Shared { folder, .. } => ("shared", Some(folder.clone())),
        };
        Self {
            origin,
            folder,
            role: prompt.role().map(str::to_string),
            roles: prompt.roles(),
            id: prompt.id,
            label: prompt.label,
            instructions: prompt.instructions,
            prompt: prompt.body,
        }
    }
}

/// The prompts as the UI lists them: pre-installed first, in their
/// DEFAULT_PROMPTS order (Summarize leads by construction), then yours sorted
/// by label, then each added folder's sorted by label, the folders in the
/// order of their list. The loader hands them over folder by folder in that
/// order already (`read_prompts`), so each folder's run is sorted where it
/// stands.
fn listed(prompts: Vec<Prompt>) -> Vec<PromptInfo> {
    let builtins = prompts.iter().take_while(|p| p.is_builtin()).count();
    let mut infos: Vec<PromptInfo> = prompts.into_iter().map(PromptInfo::from).collect();
    for run in infos[builtins..].chunk_by_mut(|a, b| a.folder == b.folder) {
        run.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.id.cmp(&b.id)));
    }
    infos
}

/// Every prompt, as the UI lists them (see `listed`). `(async)`, like every
/// command that reads the folders: one on a drive slow to answer must not
/// hold up the main thread, which every window — and on macOS the key
/// listener — runs on.
#[tauri::command(async)]
pub(crate) fn list_prompts_ui(app: tauri::AppHandle) -> Vec<PromptInfo> {
    listed(load_prompts(&app))
}

/// The id of a prompt created in the app, which names its file. The id is
/// internal plumbing whose only contract is being a unique name, so it is
/// random — never derived from the label, which users rename freely and which
/// has its own uniqueness rule (see `label_taken`).
fn new_prompt_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Whether another prompt listed without a folder's name — a pre-installed
/// one, or one of yours other than `own_id` — already uses `label`, compared
/// trimmed and case-folded. In those lists the label is the only identity
/// users ever see, so one of yours may not repeat another's. A shared
/// prompt's label is not held against yours: it is listed under its folder's
/// name, and what a folder's owner calls a prompt is not yours to prevent.
fn label_taken(prompts: &[Prompt], label: &str, own_id: Option<&str>) -> bool {
    let wanted = label.trim().to_lowercase();
    prompts.iter().any(|prompt| {
        !matches!(prompt.origin, Origin::Shared { .. })
            && Some(prompt.id.as_str()) != own_id
            && prompt.label.trim().to_lowercase() == wanted
    })
}

/// Serialize a prompt's fields into the .md file format (frontmatter + body)
/// — the shape `save_prompt` writes.
fn serialize_prompt_md(
    label: &str,
    role: Option<&str>,
    instructions: &str,
    body: &str,
) -> Result<String, String> {
    let meta = Frontmatter {
        label: Some(label.to_string()),
        role: role.map(str::to_string),
        instructions: (!instructions.is_empty()).then(|| instructions.to_string()),
    };
    let yaml = serde_yaml_ng::to_string(&meta).map_err(|e| e.to_string())?;
    Ok(format!("---\n{yaml}---\n\n{body}\n"))
}

/// The file a prompt created in the app under `id` is written to: one of
/// that name, in your own folder.
fn new_prompt_file(app: &tauri::AppHandle, id: &str) -> Result<PathBuf, String> {
    Ok(own_folder(app)?.root.join(format!("{id}.md")))
}

/// Create a prompt in your folder, or update one that is there: with an id,
/// the file of the prompt of yours it names is rewritten — a pre-installed
/// prompt and a shared one have none to rewrite, so neither can be targeted;
/// without, a new file is written under a fresh id. Returns the id.
#[tauri::command(async)]
pub(crate) fn save_prompt(
    app: tauri::AppHandle,
    id: Option<String>,
    label: String,
    instructions: String,
    prompt: String,
    role: Option<String>,
) -> Result<String, PromptError> {
    let label = label.trim();
    if label.is_empty() {
        return Err(PromptError::code("no-label"));
    }
    let prompts = load_prompts(&app);
    let (id, file) = match id {
        Some(id) => {
            let file = prompts
                .iter()
                .find(|known| known.id == id)
                .and_then(Prompt::own_file)
                .ok_or_else(|| PromptError::failed(format!("{id:?} is not a prompt of yours")))?
                .to_path_buf();
            (id, file)
        }
        None => {
            let id = new_prompt_id();
            let file = new_prompt_file(&app, &id).map_err(PromptError::failed)?;
            (id, file)
        }
    };
    if label_taken(&prompts, label, Some(&id)) {
        return Err(PromptError::with("label-exists", label));
    }
    let role = role.as_deref().map(str::trim).filter(|r| !r.is_empty());
    let content = serialize_prompt_md(label, role, instructions.trim(), prompt.trim())
        .map_err(PromptError::failed)?;
    write_file(&file, &content).map_err(PromptError::failed)?;
    Ok(id)
}

/// Export a prompt as a .md file into the user's Downloads folder and reveal
/// it in the file manager — a download, browser-style: no dialog to dismiss,
/// and the revealed file is its own confirmation. The file is named after the
/// label (an id made in the app is an opaque uuid), made a name a file can
/// have anywhere; name collisions get a browser-style " (n)" suffix rather
/// than overwriting. Returns the path.
#[tauri::command(async)]
pub(crate) fn export_prompt_file(app: tauri::AppHandle, id: String) -> Result<String, String> {
    let prompts = load_prompts(&app);
    let prompt = prompts
        .iter()
        .find(|known| known.id == id)
        .ok_or_else(|| format!("no prompt {id:?}"))?;
    let text = prompt.source()?;
    let stem = Some(as_file_name(&prompt.label))
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| as_file_name(&id));
    let dir = app.path().download_dir().map_err(|e| e.to_string())?;
    let mut path = dir.join(format!("{stem}.md"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem} ({n}).md"));
        n += 1;
    }
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    tauri_plugin_opener::reveal_item_in_dir(&path).or_log("reveal the exported prompt");
    log::info!("prompt '{id}' exported to {}", path.display());
    Ok(path.display().to_string())
}

/// A structured failure of something the prompts tab asked for — a save, an
/// import, a folder to add — which the frontend maps to a localized message
/// (promptErrorText in src/components/prompts-settings.tsx). `detail` carries
/// the name in question (a label, a folder's) — or, for "failed", the raw
/// reason.
#[derive(Debug, PartialEq, serde::Serialize)]
pub(crate) struct PromptError {
    code: &'static str,
    detail: Option<String>,
}

impl PromptError {
    pub(crate) fn code(code: &'static str) -> Self {
        Self { code, detail: None }
    }
    pub(crate) fn with(code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: Some(detail.into()),
        }
    }
    /// "failed": nothing the user did wrong, with the raw reason.
    pub(crate) fn failed(reason: impl ToString) -> Self {
        Self::with("failed", reason.to_string())
    }
}

/// Install a shared prompt from its raw .md text (the exact file format), as
/// a new file of your folder under a fresh id. A label that a pre-installed
/// prompt or one of yours already has is rejected (see `label_taken`).
/// Returns the id.
#[tauri::command(async)]
pub(crate) fn import_prompt(app: tauri::AppHandle, text: String) -> Result<String, PromptError> {
    let file = parse_prompt(&text).map_err(|_| PromptError::code("not-a-prompt"))?;
    let label = file
        .label
        .as_deref()
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .ok_or_else(|| PromptError::code("no-label"))?;
    if label_taken(&load_prompts(&app), label, None) {
        return Err(PromptError::with("label-exists", label));
    }
    let id = new_prompt_id();
    // Verbatim: the shared text may carry more than save_prompt writes
    // (comments, future fields) — keep every byte the author shared.
    let path = new_prompt_file(&app, &id).map_err(PromptError::failed)?;
    write_file(&path, &text).map_err(PromptError::failed)?;
    log::info!("prompt '{id}' imported");
    Ok(id)
}

/// Pick a local .md file and install it as a prompt — the file-dialog
/// sibling of import_prompt (pasted text). Returns the new prompt's id, or
/// None when the user cancels the picker. Dialogs stay entirely on the Rust
/// side, so the webview never needs dialog permissions. `(async)`: the
/// blocking picker must stay off the main thread.
#[tauri::command(async)]
pub(crate) fn import_prompt_from_file(
    app: tauri::AppHandle,
) -> Result<Option<String>, PromptError> {
    use tauri_plugin_dialog::DialogExt;

    let Some(picked) = app
        .dialog()
        .file()
        .add_filter("Markdown", &["md"])
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(PromptError::failed)?;
    let text = read_prompt_text(&path)
        .map_err(PromptError::failed)?
        .ok_or_else(|| PromptError::code("file-too-large"))?;
    import_prompt(app, text).map(Some)
}

/// Remove a prompt of yours — its file — and the rules of yours that ran it.
/// A rule left naming a prompt that is gone would do no harm, since a copy
/// passes it over (`resolve_prompt`); it would only stay in the settings
/// window's lists as a row for nothing, and deleting a prompt there is
/// deleting what was said about it. A shared prompt has no file here to
/// remove: it is its owner's.
#[tauri::command]
pub(crate) fn delete_prompt(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let file = load_prompts(&app)
        .iter()
        .find(|known| known.id == id)
        .and_then(Prompt::own_file)
        .ok_or_else(|| format!("{id:?} is not a prompt of yours"))?
        .to_path_buf();
    std::fs::remove_file(file).map_err(|e| e.to_string())?;
    // No rules.json of yours means only the embedded defaults and the added
    // folders' rules are in play, and neither names a prompt of yours —
    // nothing to tidy (and nothing to seed).
    if own_folder(&app).is_ok_and(|own| own.rules_path().exists()) {
        // The prompt is already gone; a failed cleanup leaves the rows
        // behind, so log rather than fail the deletion.
        edit_rules_json(&app, |object| purge_prompt_from_rules_object(object, &id))
            .or_log("tidy the rules after a prompt deletion");
    }
    Ok(())
}

#[cfg(test)]
impl Prompt {
    /// A prompt of yours known as `id`, for a test that only asks which one
    /// runs.
    pub(crate) fn of_yours(id: &str) -> Self {
        let file = parse_prompt("---\nlabel: X\n---\n\nBody\n").expect("parses");
        Self::new(id.to_string(), file, Origin::Yours(PathBuf::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::fixtures::write_prompt;

    /// The built-ins as the loader makes them.
    fn builtins() -> Vec<Prompt> {
        read_prompts(&[])
    }

    /// A pre-installed prompt that fails to parse would silently vanish from
    /// the app (the loader passes it over) — catch that at test time instead.
    #[test]
    fn builtin_prompts_parse() {
        let loaded = builtins();
        assert_eq!(loaded.len(), DEFAULT_PROMPTS.len());
        for ((id, raw), prompt) in DEFAULT_PROMPTS.iter().zip(&loaded) {
            assert_eq!(&prompt.id, id, "the loader keeps the table's order");
            assert_eq!(prompt.source().as_deref(), Ok(*raw));
            assert!(
                is_reserved_id(id),
                "'{id}' must carry the '{RESERVED_ID_PREFIX}' prefix that marks pre-installed prompts"
            );
            assert!(!prompt.label.is_empty(), "'{id}' must have a label");
            assert!(!prompt.body.is_empty(), "'{id}' must have a prompt body");
            assert!(
                prompt.role.is_none(),
                "'{id}' declares a role, which nothing reads: a pre-installed prompt's role is its id"
            );
        }
    }

    /// Every pre-installed prompt offers the role named by its id and runs
    /// as `default` where the config maps none; a user's prompt runs with
    /// the one role it names — a pre-installed prompt's included — or as
    /// `default` when it names none.
    #[test]
    fn a_prompt_runs_with_the_role_it_names_first() {
        for prompt in builtins() {
            assert_eq!(prompt.role(), Some(prompt.id.as_str()));
            assert_eq!(prompt.roles(), [prompt.id.as_str(), DEFAULT_ROLE]);
        }
        let users = |role: Option<&str>| {
            let text = serialize_prompt_md("Mine", role, "", "{{ text }}").expect("serializes");
            let file = parse_prompt(&text).expect("parses");
            Prompt::new("mine".to_string(), file, Origin::Yours(PathBuf::new()))
        };
        assert_eq!(users(Some("smart")).roles(), ["smart"]);
        assert_eq!(
            users(Some("zencopy-summarize")).roles(),
            ["zencopy-summarize"]
        );
        assert_eq!(users(None).roles(), [DEFAULT_ROLE]);
    }

    /// Deleting a prompt takes the rules that ran it along, not leaving rows
    /// for nothing: kind mappings return to the embedded default, rules
    /// running the prompt disappear, everything else stays verbatim.
    #[test]
    fn deleting_a_routed_prompt_tidies_the_rules() {
        let mut object = serde_json::json!({
            "text": "my-custom",
            "image": "zencopy-explain",
            "future_kind": "my-custom",
            "overrides": [
                { "when": { "app_name": "Mail" }, "prompt": "my-custom" },
                { "when": { "app_name": "Code" }, "prompt": "zencopy-summarize" }
            ]
        })
        .as_object()
        .expect("test fixture is an object")
        .clone();
        purge_prompt_from_rules_object(&mut object, "my-custom");
        assert_eq!(
            object["text"], "zencopy-summarize",
            "kind returns to the embedded default"
        );
        assert_eq!(
            object["image"], "zencopy-explain",
            "other assignments stay verbatim"
        );
        assert!(
            !object.contains_key("future_kind"),
            "a kind with no embedded default is removed"
        );
        let rules = object["overrides"]
            .as_array()
            .expect("overrides stay a list");
        assert_eq!(
            rules.len(),
            1,
            "rules running the deleted prompt are dropped"
        );
        assert_eq!(rules[0]["prompt"], "zencopy-summarize");
    }

    /// What the editor saves must read back as it was written — including
    /// instructions with a rule (`---`) between their parts, which the
    /// frontmatter holds as an indented block.
    #[test]
    fn a_saved_prompt_reads_back_as_written() {
        for instructions in [
            "Rules:\n---\nDo X",
            "---\nRules\n  ---\nDo X",
            "Rules:\n\n---\n\nDo X\n---",
            "One line",
            "",
        ] {
            let text = serialize_prompt_md("Test", Some("smart"), instructions, "{{ text }}")
                .expect("serializes");
            let file = parse_prompt(&text).expect("parses");
            assert_eq!(file.label.as_deref(), Some("Test"), "in:\n{text}");
            assert_eq!(file.instructions, instructions, "in:\n{text}");
            assert_eq!(file.body, "{{ text }}", "in:\n{text}");
            assert_eq!(file.role.as_deref(), Some("smart"));
        }
        // A hand-written terminator may carry trailing spaces or a CR.
        let file = parse_prompt("---\r\nlabel: Hand\r\n---  \r\n\r\nBody\r\n").expect("parses");
        assert_eq!(
            (file.label.as_deref(), file.body.as_str()),
            (Some("Hand"), "Body")
        );
    }

    /// A text with no frontmatter never set out to be a prompt; one whose
    /// frontmatter does not hold is a prompt gone wrong. The loader says
    /// nothing of the first and logs the second.
    #[test]
    fn a_readme_is_not_a_broken_prompt() {
        for plain in [
            "",
            "# Team prompts\n\nHow to use this folder.\n",
            "label: X\n",
        ] {
            assert_eq!(
                parse_prompt(plain).err(),
                Some(NotAPrompt::Plain),
                "{plain:?}"
            );
        }
        for broken in [
            "---\nlabel: X\n\nBody\n",
            "---\nlabel: [unclosed\n---\n\nBody\n",
        ] {
            assert_eq!(
                parse_prompt(broken).err(),
                Some(NotAPrompt::Malformed),
                "{broken:?}"
            );
        }
    }

    /// The prompts of the folders, in the order of precedence, each known by
    /// where its file is and never by what the file says: a name under the
    /// reserved prefix defines nothing in any folder, a file with no label
    /// is labelled with its own name, and where a subfolder of yours and an
    /// added folder make the same id, yours stands.
    #[test]
    fn folders_are_read_in_the_order_of_precedence() {
        let dir = crate::config::scratch_dir("prompts-folders");
        write_prompt(&dir.join("own/mine.md"), "Mine");
        write_prompt(&dir.join("own/zencopy-summarize.md"), "Impostor");
        write_prompt(&dir.join("own/Team/reply.md"), "My reply");
        write_prompt(&dir.join("team/reply.md"), "Their reply");
        write_prompt(&dir.join("team/zencopy-future.md"), "Squatter");
        write_prompt(&dir.join("team/mail/zencopy-digest.md"), "Digest");
        std::fs::write(dir.join("team/README.md"), "# Read me\n").expect("write");
        std::fs::write(dir.join("team/broken.md"), "---\nlabel: X\n").expect("write");
        std::fs::write(dir.join("team/stated.md"), "---\nid: other\n---\n\nBody\n").expect("write");

        let folders = [
            Folder::yours(dir.join("own")),
            Folder::added("Team", dir.join("team")),
        ];
        let all = read_prompts(&folders);
        let read: Vec<(String, String, &str, Option<String>)> = all
            .iter()
            .skip(DEFAULT_PROMPTS.len())
            .cloned()
            .map(PromptInfo::from)
            .map(|info| (info.id, info.label, info.origin, info.folder))
            .collect();
        let listed = |id: &str, label: &str, origin: &'static str, folder: Option<&str>| {
            (
                id.to_string(),
                label.to_string(),
                origin,
                folder.map(str::to_string),
            )
        };
        assert_eq!(
            read,
            [
                listed("Team/reply", "My reply", "custom", None),
                listed("mine", "Mine", "custom", None),
                listed("Team/mail/zencopy-digest", "Digest", "shared", Some("Team")),
                listed("Team/stated", "stated", "shared", Some("Team")),
            ]
        );
        assert!(
            all.iter().all(|prompt| prompt.label != "Impostor"),
            "a file cannot stand in for a pre-installed prompt"
        );
        let own_file = |id: &str| {
            all.iter()
                .find(|prompt| prompt.id == id)
                .and_then(Prompt::own_file)
                .map(Path::to_path_buf)
        };
        assert_eq!(own_file("mine"), Some(dir.join("own/mine.md")));
        assert_eq!(own_file("Team/reply"), Some(dir.join("own/Team/reply.md")));
        assert_eq!(
            own_file("Team/stated"),
            None,
            "a shared prompt's file is not yours"
        );
        assert_eq!(own_file("zencopy-summarize"), None);

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// The UI lists the folders in the order they are given — the order of
    /// the list in the settings window, whatever the names — and each one's
    /// prompts by label.
    #[test]
    fn prompts_are_listed_folder_by_folder_in_the_order_given() {
        let dir = crate::config::scratch_dir("prompts-listed");
        for (file, label) in [
            ("own/1.md", "b"),
            ("own/2.md", "a"),
            ("zeta/1.md", "m"),
            ("zeta/2.md", "c"),
            ("alpha/1.md", "x"),
        ] {
            write_prompt(&dir.join(file), label);
        }
        let folders = [
            Folder::yours(dir.join("own")),
            Folder::added("Zeta", dir.join("zeta")),
            Folder::added("Alpha", dir.join("alpha")),
        ];
        let infos = listed(read_prompts(&folders));
        let shown: Vec<(Option<&str>, &str)> = infos
            .iter()
            .skip(DEFAULT_PROMPTS.len())
            .map(|info| (info.folder.as_deref(), info.label.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                (None, "a"),
                (None, "b"),
                (Some("Zeta"), "c"),
                (Some("Zeta"), "m"),
                (Some("Alpha"), "x"),
            ]
        );
        let leading: Vec<&str> = infos.iter().map(|info| info.id.as_str()).collect();
        let builtin: Vec<&str> = DEFAULT_PROMPTS.iter().map(|(id, _)| *id).collect();
        assert_eq!(leading[..builtin.len()], builtin);

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A label of yours may not repeat a pre-installed prompt's or another of
    /// yours; what a shared folder calls its prompts is not held against it.
    #[test]
    fn a_label_is_unique_among_the_prompts_listed_without_a_folder() {
        let dir = crate::config::scratch_dir("prompts-labels");
        write_prompt(&dir.join("own/mine.md"), "Mine");
        write_prompt(&dir.join("team/theirs.md"), "Theirs");
        let prompts = read_prompts(&[
            Folder::yours(dir.join("own")),
            Folder::added("Team", dir.join("team")),
        ]);
        assert!(label_taken(&prompts, " mine ", None));
        assert!(
            !label_taken(&prompts, "Mine", Some("mine")),
            "its own label"
        );
        assert!(label_taken(&prompts, &builtins()[0].label, None));
        assert!(!label_taken(&prompts, "Theirs", None));
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A prompt file is read up to the size a prompt has, and not as one
    /// beyond it.
    #[test]
    fn a_file_larger_than_a_prompt_is_not_read_as_one() {
        let dir = crate::config::scratch_dir("prompts-size");
        std::fs::create_dir_all(&dir).expect("mkdir");
        let limit = usize::try_from(MAX_PROMPT_TEXT_BYTES).expect("fits");
        std::fs::write(dir.join("fits.md"), "a".repeat(limit)).expect("write");
        std::fs::write(dir.join("large.md"), "a".repeat(limit + 1)).expect("write");
        assert_eq!(
            read_prompt_text(&dir.join("fits.md"))
                .expect("readable")
                .map(|text| text.len()),
            Some(limit)
        );
        assert_eq!(
            read_prompt_text(&dir.join("large.md")).expect("readable"),
            None
        );
        assert!(read_prompt_text(&dir.join("missing.md")).is_err());
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// The prompt format's compatibility contract (see Frontmatter): shared
    /// files written by FUTURE versions — extra fields, even a `schema`
    /// marker — must still parse in this version. If this test fails,
    /// something made the frontmatter parsing strict, and every shared
    /// prompt that uses a newer field just broke for existing users.
    #[test]
    fn prompt_parsing_tolerates_future_fields() {
        let raw = "---\nlabel: Future\nschema: 2\nbrand_new_list: [a, b]\nbrand_new_map:\n  nested: true\n---\n\nBody\n";
        let file = parse_prompt(raw)
            .expect("unknown frontmatter fields must be ignored, never a parse failure");
        assert_eq!(file.label.as_deref(), Some("Future"));
        assert_eq!(file.body, "Body");
    }
}
