//! Prompts: the pre-installed set, the .md files of the prompt folders
//! (yours and the ones in the folders you added — see folders.rs — as the
//! library last read them, library.rs), the quick slots they are given, and
//! every command the settings editor and the popup switcher call.

use crate::config::{store_edit, store_value, write_file};
use crate::folders::{COPY_IS_FIXED, Disk, OnDisk, as_file_name, own_root, text_in, too_large};
use crate::library::{self, FolderRead, RootRead, Seen, prompt_folder, prompt_folders};
use crate::repositories::{name_of, stale};
use crate::rules::{
    FolderRules, by_kind, forget_prompt, kind_choices, rule_name, rules_in_folder, rules_off,
};
use crate::shell::{file_dialog, reveal};
use crate::{OrLog, off_runtime, warn_once};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::{Emitter, Manager};

/// Where a prompt's file is: the file itself, the prompt folder it belongs
/// to, the path that folder's rules know the prompt by, what the folder's
/// prompts are listed under on screen — nothing for your own folder itself,
/// the folder's name otherwise — and whether the file is a repository's
/// copy's, which nothing here changes.
#[derive(Clone)]
pub(crate) struct Home {
    pub(crate) file: PathBuf,
    pub(crate) folder: PathBuf,
    pub(crate) path: String,
    listed: Option<String>,
    fixed: bool,
}

/// A prompt, ready to run: what its file says, under the id it is known by.
#[derive(Clone)]
pub(crate) struct Prompt {
    /// What the app knows the prompt by — the kinds' choices, the quick
    /// slots, the usage statistics. A pre-installed prompt's is fixed
    /// (`zencopy-…`); a file's is where the file is (`Root::id_of`). No file
    /// states its id, so none can state a wrong one — and nothing that is
    /// shared holds one: a rule names a prompt by its path in the rule's own
    /// prompt folder.
    pub(crate) id: String,
    pub(crate) label: String,
    /// The frontmatter's `role`; what the prompt runs with is `roles()`.
    role: Option<String>,
    pub(crate) instructions: String,
    pub(crate) body: String,
    /// Where its file is, which is also what may be done with it. A
    /// pre-installed prompt has none: it ships with the app, immutable, its
    /// text embedded. Any other is a file of a prompt folder, yours or one
    /// of a folder you added: the app rewrites and removes it where you say
    /// so, and whether it may is the file system's to say — a folder shared
    /// to be read refuses. Not a file of a repository's copy, though
    /// (`Home::fixed`): that one is the repository's, and `in_a_file` gives
    /// it to nobody to change.
    pub(crate) home: Option<Home>,
}

/// The catalog role every config maps (REQUIRED_ROLES in src/lib/llm.ts,
/// pinned by a ts_mirror test in lib.rs).
pub(crate) const DEFAULT_ROLE: &str = "default";

impl Prompt {
    /// The prompt that `file` defines under `id`, at `home`. One with no
    /// label of its own is labelled with the last part of its id, its file's
    /// name.
    fn new(id: String, file: PromptFile, home: Option<Home>) -> Self {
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
            home,
        }
    }

    fn is_builtin(&self) -> bool {
        self.home.is_none()
    }

    /// The prompt's .md source: the embedded copy of a pre-installed one, the
    /// file of any other. The text IS the prompt — importing it into another
    /// ZenCopy reinstalls it, and so does putting the file in a prompt
    /// folder.
    fn source(&self) -> Result<String, String> {
        match &self.home {
            None => DEFAULT_PROMPTS
                .iter()
                .find(|(id, _)| *id == self.id)
                .map(|(_, raw)| (*raw).to_string())
                .ok_or_else(|| format!("no pre-installed prompt {:?}", self.id)),
            Some(home) => std::fs::read_to_string(&home.file).map_err(|e| e.to_string()),
        }
    }

    /// The catalog role the prompt names. A pre-installed prompt names one
    /// without declaring it: its own id (`zencopy-summarize`), the name a
    /// rule already knows it by. A prompt that joins DEFAULT_PROMPTS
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
#[derive(Clone, Debug, PartialEq)]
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
/// They are authored as files in `src-tauri/prompts/`, with the prompt each
/// kind of copy runs out of the box beside them (kept as real .md so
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

/// Every pre-installed prompt's name carries this prefix — it marks a prompt
/// as official, and reserving it keeps a user's prompts from colliding with
/// future built-ins.
const RESERVED_PREFIX: &str = "zencopy-";

/// Whether `name` — what a prompt folder knows a prompt by, its path in the
/// folder — is one only a pre-installed prompt may have, now or in a later
/// version: the prefix on a name of one part. In every folder alike, a file
/// of that name defines no prompt, so the defaults can never be broken or
/// impersonated, and a rule that says the name means the pre-installed
/// prompt. A name of several parts is a file in a subfolder, which no
/// built-in is.
pub(crate) fn is_reserved_name(name: &str) -> bool {
    name.starts_with(RESERVED_PREFIX) && !name.contains('/')
}

/// Whether `name` is a pre-installed prompt's, in this version.
pub(crate) fn is_builtin_name(name: &str) -> bool {
    DEFAULT_PROMPTS.iter().any(|(id, _)| *id == name)
}

/// Why the file a folder knows as `path` defines no prompt whatever it
/// says, if it does not: its name is a pre-installed prompt's to have. The
/// reason reads on from the file's name, like every reason a file is not
/// what it set out to be (`folders::too_large`).
pub(crate) fn reserved(path: &str) -> Option<String> {
    is_reserved_name(path).then(|| {
        format!("has a name that is for pre-installed prompts (the '{RESERVED_PREFIX}' prefix)")
    })
}

/// What a prompt file's text holds: a prompt; nothing — a file with no
/// frontmatter is a README, not a prompt gone wrong; or the reason it holds
/// none though it set out to.
pub(crate) fn prompt_in(text: &str) -> Result<Option<PromptFile>, String> {
    match parse_prompt(text) {
        Ok(file) => Ok(Some(file)),
        Err(NotAPrompt::Plain) => Ok(None),
        Err(NotAPrompt::Malformed) => Err("has malformed frontmatter".to_string()),
    }
}

/// The pre-installed prompts (immutable), then the prompts of each prompt
/// folder as it was read — yours first, then those of the folders you added,
/// in the order of their list. What a prompt is known by is where its file
/// is (`RootRead::id_of`), so no two can be mistaken for each other. A file
/// that set out to be a prompt and defines none leaves a trace saying why: a
/// prompt "not doing anything" is undebuggable without it.
pub(crate) fn read_prompts(roots: &[RootRead]) -> Vec<Prompt> {
    // The built-ins are compile-time constants — parse their YAML once, not
    // on every capture (cloning a few KB of Strings is far cheaper).
    static BUILTINS: std::sync::LazyLock<Vec<Prompt>> = std::sync::LazyLock::new(|| {
        DEFAULT_PROMPTS
            .iter()
            .filter_map(|(id, raw)| {
                let file = parse_prompt(raw).ok()?;
                Some(Prompt::new((*id).to_string(), file, None))
            })
            .collect()
    });
    let mut prompts = BUILTINS.clone();
    for (read, folder) in prompt_folders(roots) {
        let listed = read.listed(folder);
        for found in &folder.files {
            let content = match &found.held {
                Ok(Some(content)) => content.clone(),
                Ok(None) => continue,
                Err(reason) => {
                    warn_once(format!("{} {reason}, ignored", found.file.display()));
                    continue;
                }
            };
            let home = Home {
                file: found.file.clone(),
                folder: folder.dir.clone(),
                path: found.path.clone(),
                listed: listed.clone(),
                fixed: read.root.git.is_some(),
            };
            let id = read.id_of(folder, &found.path);
            prompts.push(Prompt::new(id, content, Some(home)));
        }
    }
    prompts
}

/// The prompt the app knows as `id`, if it is there.
pub(crate) fn known<'a>(prompts: &'a [Prompt], id: &str) -> Option<&'a Prompt> {
    prompts.iter().find(|prompt| prompt.id == id)
}

/// The prompt the app knows as `id`, with where its file is — for what is
/// done to a file: a pre-installed prompt has none to rewrite or remove, so
/// it cannot be targeted, and the file of a repository's copy is not the
/// app's to change (`COPY_IS_FIXED`).
fn in_a_file<'a>(prompts: &'a [Prompt], id: &str) -> Result<(&'a Prompt, &'a Home), String> {
    let (prompt, home) = known(prompts, id)
        .and_then(|prompt| Some((prompt, prompt.home.as_ref()?)))
        .ok_or_else(|| format!("{id:?} is not a prompt in a file"))?;
    match home.fixed {
        true => Err(COPY_IS_FIXED.to_string()),
        false => Ok((prompt, home)),
    }
}

/// A prompt as presented to the UI — the popup's switcher and the settings
/// list. `folder` is what the prompt is listed under (`Home::listed`), `dir`
/// the prompt folder it belongs to — which is what the windows tell folders
/// apart by, two of them being free to have one name — and `path` what a
/// rule of that folder names it by: its file there, `.md` and all
/// (`rules::rule_name`). A pre-installed prompt belongs to no folder, and
/// is named by its id in every folder. `fixed` says that the
/// prompt is not to be changed from the app — a pre-installed one, which
/// ships with it, and one of a repository's copy, which is changed in the
/// repository: the windows show such a prompt to read.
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
    folder: Option<String>,
    dir: Option<String>,
    path: String,
    fixed: bool,
}

impl From<Prompt> for PromptInfo {
    fn from(prompt: Prompt) -> Self {
        let (role, roles) = (prompt.role().map(str::to_string), prompt.roles());
        let fixed = prompt.home.as_ref().is_none_or(|home| home.fixed);
        let (dir, path, folder) = match prompt.home {
            Some(home) => (
                Some(home.folder.to_string_lossy().into_owned()),
                rule_name(&home.path),
                home.listed,
            ),
            None => (None, prompt.id.clone(), None),
        };
        Self {
            role,
            roles,
            id: prompt.id,
            label: prompt.label,
            instructions: prompt.instructions,
            prompt: prompt.body,
            folder,
            dir,
            path,
            fixed,
        }
    }
}

/// Every prompt there is, as far as the library knows the folders a moment
/// from now: an edit to a file, and a change its owner's file sync brings,
/// take effect at the next copy, without a restart — or at the one after,
/// for a file that is slow to read (library.rs).
fn load_prompts(handle: &tauri::AppHandle) -> Vec<Prompt> {
    read_prompts(&library::current(handle))
}

/// The prompts as the UI lists them: pre-installed first, in their
/// DEFAULT_PROMPTS order (Summarize leads by construction), then each prompt
/// folder's sorted by label — yours first, then the others in the order
/// their rules are looked at. The loader hands them over folder by folder in
/// that order already (`read_prompts`), so each folder's run is sorted where
/// it stands.
fn listed(prompts: Vec<Prompt>) -> Vec<PromptInfo> {
    let builtins = prompts.iter().take_while(|p| p.is_builtin()).count();
    let mut infos: Vec<PromptInfo> = prompts.into_iter().map(PromptInfo::from).collect();
    for run in infos[builtins..].chunk_by_mut(|a, b| a.dir == b.dir) {
        run.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.id.cmp(&b.id)));
    }
    infos
}

/// Every prompt, as the UI lists them (see `listed`). `(async)`, like every
/// command that asks about the folders: it waits a moment for the library's
/// looks at them, and the main thread — every window's, and on macOS the key
/// listener's — waits for nothing.
#[tauri::command(async)]
pub(crate) fn list_prompts_ui(app: tauri::AppHandle) -> Vec<PromptInfo> {
    listed(load_prompts(&app))
}

/// Whether a prompt other than `own_id` that is listed with the prompts of
/// the folder at `folder` — its own, and the pre-installed ones if it is
/// your own folder itself, listed under no name (`named` says it is not) —
/// already uses `label`, compared trimmed and case-folded. In a list the
/// label is the only identity users ever see, so no two of one list have
/// one. A prompt of another folder is no obstacle: it is listed under its
/// own folder's name.
fn label_taken(
    prompts: &[Prompt],
    label: &str,
    folder: &Path,
    named: bool,
    own_id: Option<&str>,
) -> bool {
    let wanted = label.trim().to_lowercase();
    prompts.iter().any(|prompt| {
        let listed_with = match &prompt.home {
            Some(home) => home.folder == folder,
            None => !named,
        };
        listed_with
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

/// What a new prompt's file is called, without `.md`, for a prompt labelled
/// `label`: the label, made a name a file can have on every system
/// (`as_file_name`) and one a walk does not pass over — it never starts with
/// a dot. The name is what the folder's rules will know the prompt by, and
/// what whoever opens the folder reads; it stays when the prompt is renamed,
/// since rules, a kind of copy and the quick slots may name it by then.
fn file_stem(label: &str) -> String {
    let name = as_file_name(label);
    match name.strip_prefix('.') {
        Some(rest) => format!("-{rest}"),
        None => name,
    }
}

/// Write `text` as the file of a new prompt labelled `label`, in the prompt
/// folder at `folder` among `roots`. A label that a prompt listed with the
/// folder's already has is refused, and so is one whose file is there
/// already. Returns what the app knows the prompt by.
fn create_prompt(
    roots: &[RootRead],
    folder: &Path,
    label: &str,
    text: &str,
) -> Result<String, PromptError> {
    let (read, folder) = prompt_folder(roots, folder).map_err(PromptError::failed)?;
    let taken = || PromptError::with("label-exists", label);
    let named = read.listed(folder).is_some();
    if label_taken(&read_prompts(roots), label, &folder.dir, named, None) {
        return Err(taken());
    }
    let stem = file_stem(label);
    if let Some(reason) = reserved(&stem) {
        return Err(PromptError::failed(format!("{stem}.md {reason}")));
    }
    let file = folder.dir.join(format!("{stem}.md"));
    // A file of that name may hold no prompt, or one under another label:
    // either way it is somebody's, and not written over.
    if file.exists() {
        return Err(taken());
    }
    write_file(&file, text).map_err(PromptError::failed)?;
    Ok(read.id_of(folder, &stem))
}

/// Your own folder, for a prompt that is made with no folder named for it.
fn own_folder(app: &tauri::AppHandle) -> Result<PathBuf, PromptError> {
    Ok(own_root(app).map_err(PromptError::failed)?.path)
}

/// Create a prompt, or update one that is there: with an id, the file of
/// the prompt it names is rewritten — a pre-installed prompt has none, so it
/// cannot be targeted; without, a new file is written in the prompt folder
/// at `folder` (your own folder where none is given), named after the
/// label. A folder that may only be read refuses the write, and that is the
/// answer.
#[tauri::command(async)]
pub(crate) fn save_prompt(
    app: tauri::AppHandle,
    id: Option<String>,
    folder: Option<String>,
    label: String,
    instructions: String,
    prompt: String,
    role: Option<String>,
) -> Result<(), PromptError> {
    let label = label.trim();
    if label.is_empty() {
        return Err(PromptError::code("no-label"));
    }
    let role = role.as_deref().map(str::trim).filter(|r| !r.is_empty());
    let content = serialize_prompt_md(label, role, instructions.trim(), prompt.trim())
        .map_err(PromptError::failed)?;
    let roots = library::current(&app);
    let Some(id) = id else {
        let folder = match folder {
            Some(folder) => PathBuf::from(folder),
            None => own_folder(&app)?,
        };
        return create_prompt(&roots, &folder, label, &content).map(|_| ());
    };
    let prompts = read_prompts(&roots);
    let (_, home) = in_a_file(&prompts, &id).map_err(PromptError::failed)?;
    if label_taken(
        &prompts,
        label,
        &home.folder,
        home.listed.is_some(),
        Some(&id),
    ) {
        return Err(PromptError::with("label-exists", label));
    }
    write_file(&home.file, &content).map_err(PromptError::failed)
}

/// Export a prompt as a .md file into the user's Downloads folder and reveal
/// it in the file manager — a download, browser-style: no dialog to dismiss,
/// and the revealed file is its own confirmation. The file is named after the
/// label, as a new prompt's is (`file_stem`); name collisions get a
/// browser-style " (n)" suffix rather than overwriting.
#[tauri::command(async)]
pub(crate) fn export_prompt_file(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let prompts = load_prompts(&app);
    let prompt = known(&prompts, &id).ok_or_else(|| format!("no prompt {id:?}"))?;
    let text = prompt.source()?;
    let stem = file_stem(&prompt.label);
    let dir = app.path().download_dir().map_err(|e| e.to_string())?;
    let mut path = dir.join(format!("{stem}.md"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem} ({n}).md"));
        n += 1;
    }
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    reveal(&path).or_log("reveal the exported prompt");
    log::info!("prompt '{id}' exported to {}", path.display());
    Ok(())
}

/// A structured failure of something the prompts tab asked for — a save, an
/// import, a folder to add — which the frontend maps to a localized message
/// (promptErrorText in src/lib/prompt-failure.ts). `detail` carries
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
/// a new file of your own folder, named after its label. A label that a
/// pre-installed prompt or one of your folder's already has is rejected (see
/// `label_taken`).
#[tauri::command(async)]
pub(crate) fn import_prompt(app: tauri::AppHandle, text: String) -> Result<(), PromptError> {
    let file = parse_prompt(&text).map_err(|_| PromptError::code("not-a-prompt"))?;
    let label = file
        .label
        .as_deref()
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .ok_or_else(|| PromptError::code("no-label"))?;
    // Verbatim: the shared text may carry more than save_prompt writes
    // (comments, future fields) — keep every byte the author shared.
    let id = create_prompt(&library::current(&app), &own_folder(&app)?, label, &text)?;
    log::info!("prompt '{id}' imported");
    Ok(())
}

/// Pick a local .md file and install it as a prompt — the file-dialog
/// sibling of import_prompt (pasted text). Whether a prompt was installed:
/// not when the user cancels the picker. Dialogs stay entirely on the Rust
/// side, so the webview never needs dialog permissions, and this one is
/// `window`'s, the one that asked. It is waited for where it holds up no
/// other command (`off_runtime`).
#[tauri::command]
pub(crate) async fn import_prompt_from_file(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<bool, PromptError> {
    let pick = move || {
        let Some(picked) = file_dialog(&window)
            .add_filter("Markdown", &["md"])
            .blocking_pick_file()
        else {
            return Ok(false);
        };
        let path = picked.into_path().map_err(PromptError::failed)?;
        let bytes = OnDisk.read(&path).map_err(PromptError::failed)?;
        if too_large(bytes.len() as u64).is_some() {
            return Err(PromptError::code("file-too-large"));
        }
        let text = text_in(bytes).map_err(PromptError::failed)?;
        import_prompt(app, text).map(|()| true)
    };
    off_runtime(pick).await.map_err(PromptError::failed)?
}

/// Remove a prompt — its file — and what was said about it: the rules of
/// its folder that ran it, the kind of copy and the quick slot that were to
/// (`forget_prompt`). A rule left naming a prompt that is gone would stop
/// every copy it matches (`resolve_prompt`), and deleting a prompt is
/// deleting what was said about it. A pre-installed prompt has no file to
/// remove. `(async)`, like every command that asks about the folders.
#[tauri::command(async)]
pub(crate) fn delete_prompt(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let prompts = load_prompts(&app);
    let (prompt, home) = in_a_file(&prompts, &id)?;
    std::fs::remove_file(&home.file).map_err(|e| e.to_string())?;
    // The prompt is already gone; a failed cleanup leaves the rows behind,
    // so log rather than fail the deletion.
    forget_prompt(&app, &prompt.id, home).or_log("tidy up after a prompt deletion");
    Ok(())
}

/// The settings key of the popup's quick slots: what the app knows the
/// prompt of each number key by, in the keys' order.
const QUICK_KEY: &str = "quickPrompts";

/// The event every window hears when the quick slots change, with the slots
/// (mirrored in src/lib/settings.ts; pinned by a ts_mirror test in lib.rs).
pub(crate) const QUICK_PROMPTS_CHANGED: &str = "quick-prompts-changed";

/// The quick slots the settings store holds: a prompt for each number key —
/// or, where it holds anything else, the slots out of the box: one for each
/// pre-installed prompt, in their order, so that one shipped prompt more or
/// fewer never leaves the number of slots behind.
fn slots_from(stored: Option<serde_json::Value>) -> Vec<String> {
    stored
        .and_then(|stored| serde_json::from_value::<Vec<String>>(stored).ok())
        .filter(|slots| slots.len() == DEFAULT_PROMPTS.len())
        .unwrap_or_else(|| {
            let builtins = DEFAULT_PROMPTS.iter();
            builtins.map(|(id, _)| (*id).to_string()).collect()
        })
}

/// The prompts of the popup's quick slots, in the slots' order. Positions
/// are stable so that muscle memory holds: the settings window is what
/// rearranges them.
pub(crate) fn quick_slots(handle: &tauri::AppHandle) -> Vec<String> {
    slots_from(store_value(handle, QUICK_KEY))
}

/// Change the quick slots, in the settings store, and tell the windows what
/// they are now if that is not what they were: the popup's row and the
/// settings window's list follow.
fn edit_slots(app: &tauri::AppHandle, change: impl FnOnce(&mut Vec<String>)) -> Result<(), String> {
    let was = quick_slots(app);
    let stored = |slots: &Vec<String>| Ok(serde_json::json!(slots));
    store_edit(app, QUICK_KEY, slots_from, stored, change)?;
    let now = quick_slots(app);
    if now == was {
        return Ok(());
    }
    app.emit(QUICK_PROMPTS_CHANGED, now)
        .map_err(|e| e.to_string())
}

/// Have each slot that holds the prompt known as `id` hold the first
/// pre-installed prompt that is in no slot instead: a slot is never empty,
/// and there is always one — there are as many of them as slots.
fn free_slots_of(slots: &mut [String], id: &str) {
    for at in 0..slots.len() {
        let unslotted = |builtin: &&str| !slots.iter().any(|slot| slot == builtin);
        let free = DEFAULT_PROMPTS.iter().map(|(id, _)| *id).find(unslotted);
        if let Some(free) = free.filter(|_| slots[at] == id) {
            slots[at] = free.to_string();
        }
    }
}

/// Take the prompt known as `id`, which is being deleted, out of the quick
/// slots (`free_slots_of`), so that no number key is left doing nothing.
pub(crate) fn unslot(app: &tauri::AppHandle, id: &str) -> Result<(), String> {
    edit_slots(app, |slots| free_slots_of(slots, id))
}

/// The quick slots, for the popup's row and the settings window's list.
#[tauri::command]
pub(crate) fn get_quick_prompts(app: tauri::AppHandle) -> Vec<String> {
    quick_slots(&app)
}

/// Give the quick slots these prompts, one for each — the settings window,
/// when a slot is given another prompt or the slots are rearranged.
#[tauri::command]
pub(crate) fn set_quick_prompts(app: tauri::AppHandle, ids: Vec<String>) -> Result<(), String> {
    if ids.len() != DEFAULT_PROMPTS.len() {
        return Err(format!("{} prompts for the quick slots", ids.len()));
    }
    edit_slots(&app, |slots| *slots = ids)
}

/// A file that set out to be a prompt and is none, as the settings window
/// says it: where it is in its prompt folder, and why it defines no prompt.
#[derive(serde::Serialize)]
struct BrokenFile {
    file: String,
    reason: String,
}

/// A prompt folder as the settings window lists it: where it is — which is
/// what the window knows it by — the name its prompts are listed under
/// (none for your own folder itself), whether it is not to be changed from
/// the app (a repository's copy: no prompt or rule is made in it, and its
/// rules stay as they are), its rules in their order, or why its
/// `zencopy.json` gives none (`FolderRules`), and the files in it that do
/// not read as the prompts they set out to be.
#[derive(serde::Serialize)]
struct PromptFolderInfo {
    dir: String,
    name: Option<String>,
    fixed: bool,
    #[serde(flatten)]
    rules: FolderRules,
    broken: Vec<BrokenFile>,
}

/// A folder prompt folders are looked for in, as the settings window lists
/// it: where it is, what it is called there (your own is called nothing),
/// how far the app has come with it, and the prompt folders found in it,
/// itself first. Of a repository's copy besides: what the repository is
/// called (`name_of`), and why the copy is not its newest state as far as
/// the app knows, where the last update failed (`stale`).
#[derive(serde::Serialize)]
struct RootInfo {
    path: String,
    title: Option<String>,
    repository: Option<String>,
    stale: Option<String>,
    state: Seen,
    folders: Vec<PromptFolderInfo>,
}

/// Everything the settings window's prompts tab lists: every prompt (see
/// `listed`), the prompt each kind of copy runs when no rule matches (a
/// kind that is not there runs nothing), and the folders prompt folders are
/// looked for in — yours, then the ones you added in the order of the list.
#[derive(serde::Serialize)]
pub(crate) struct PromptsTab {
    prompts: Vec<PromptInfo>,
    kinds: HashMap<String, String>,
    roots: Vec<RootInfo>,
}

/// What the settings window's prompts tab lists, from one look at the
/// folders: the lists of prompts, of rules and of folders are of one moment,
/// so no row of one names what another does not have yet. `(async)`, like
/// every command that asks about the folders.
#[tauri::command(async)]
pub(crate) fn prompts_tab(app: tauri::AppHandle) -> PromptsTab {
    let read = library::current(&app);
    let off = rules_off(&app);
    let folder = |root: &RootRead, folder: &FolderRead| {
        // A file the disk did not give says nothing of itself: that is the
        // folder's state to tell (`Seen::Unread`), not a file gone wrong.
        let broken = folder.files.iter().filter(|file| !file.unread);
        PromptFolderInfo {
            dir: folder.dir.to_string_lossy().into_owned(),
            name: root.listed(folder),
            fixed: root.root.git.is_some(),
            rules: rules_in_folder(root, folder, &off),
            broken: broken
                .filter_map(|file| {
                    Some(BrokenFile {
                        file: format!("{}.md", file.path),
                        reason: file.held.as_ref().err()?.clone(),
                    })
                })
                .collect(),
        }
    };
    let roots = read.iter().map(|root| RootInfo {
        path: root.root.path.to_string_lossy().into_owned(),
        title: root.root.added.then(|| root.title.clone()),
        repository: root.root.git.as_deref().and_then(name_of),
        stale: root.root.git.as_ref().and_then(|_| stale(&root.root.path)),
        state: root.state,
        folders: root
            .folders
            .iter()
            .map(|found| folder(root, found))
            .collect(),
    });
    PromptsTab {
        roots: roots.collect(),
        kinds: by_kind(&kind_choices(&app)),
        prompts: listed(read_prompts(&read)),
    }
}

#[cfg(test)]
impl Prompt {
    /// A prompt of yours known as `id`, for a test that only asks which one
    /// runs.
    pub(crate) fn of_yours(id: &str) -> Self {
        let file = parse_prompt("---\nlabel: X\n---\n\nBody\n").expect("parses");
        let home = Home {
            file: PathBuf::new(),
            folder: PathBuf::new(),
            path: id.to_string(),
            listed: None,
            fixed: false,
        };
        Self::new(id.to_string(), file, Some(home))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::Root;
    use crate::folders::fixtures::{write_folder, write_prompt};
    use crate::library::read_through;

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
                is_reserved_name(id) && is_builtin_name(id),
                "'{id}' must carry the '{RESERVED_PREFIX}' prefix that marks pre-installed prompts"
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
            Prompt {
                role: file.role,
                ..Prompt::of_yours("mine")
            }
        };
        assert_eq!(users(Some("smart")).roles(), ["smart"]);
        assert_eq!(
            users(Some("zencopy-summarize")).roles(),
            ["zencopy-summarize"]
        );
        assert_eq!(users(None).roles(), [DEFAULT_ROLE]);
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

    /// The prompts of the prompt folders, in the order of precedence, each
    /// known by where its file is and never by what the file says: a name
    /// under the reserved prefix defines nothing in any folder, a file with
    /// no label is labelled with its own name, a prompt belongs to the
    /// nearest prompt folder above it, and it is listed under that folder's
    /// name — unless the folder is your own.
    #[test]
    fn folders_are_read_in_the_order_of_precedence() {
        let dir = crate::config::scratch_dir("prompts-folders");
        for folder in ["own", "own/work", "team", "team/sales"] {
            write_folder(&dir.join(folder), "[]");
        }
        write_prompt(&dir.join("own/mine.md"), "Mine");
        write_prompt(&dir.join("own/zencopy-summarize.md"), "Impostor");
        write_prompt(&dir.join("own/work/reply.md"), "My reply");
        write_prompt(&dir.join("team/reply.md"), "Their reply");
        write_prompt(&dir.join("team/zencopy-future.md"), "Squatter");
        write_prompt(&dir.join("team/mail/zencopy-digest.md"), "Digest");
        write_prompt(&dir.join("team/sales/pitch.md"), "Pitch");
        std::fs::write(dir.join("team/README.md"), "# Read me\n").expect("write");
        std::fs::write(dir.join("team/broken.md"), "---\nlabel: X\n").expect("write");
        std::fs::write(dir.join("team/stated.md"), "---\nid: other\n---\n\nBody\n").expect("write");

        let team = dir.join("team");
        let roots = [Root::yours(dir.join("own")), Root::added(team.clone())];
        let all = read_prompts(&read_through(&roots));
        let read: Vec<(String, String, String, Option<String>)> = all
            .iter()
            .skip(DEFAULT_PROMPTS.len())
            .cloned()
            .map(PromptInfo::from)
            .map(|info| (info.id, info.label, info.path, info.folder))
            .collect();
        let listed = |id: String, label: &str, path: &str, folder: Option<&str>| {
            (
                id,
                label.to_string(),
                path.to_string(),
                folder.map(str::to_string),
            )
        };
        let theirs = |place: &str| roots[1].id_of(place);
        assert_eq!(
            read,
            [
                listed("mine".to_string(), "Mine", "mine.md", None),
                listed(
                    "work/reply".to_string(),
                    "My reply",
                    "reply.md",
                    Some("work")
                ),
                listed(
                    theirs("mail/zencopy-digest"),
                    "Digest",
                    "mail/zencopy-digest.md",
                    Some("team")
                ),
                listed(theirs("reply"), "Their reply", "reply.md", Some("team")),
                listed(theirs("stated"), "stated", "stated.md", Some("team")),
                listed(
                    theirs("sales/pitch"),
                    "Pitch",
                    "pitch.md",
                    Some("team/sales")
                ),
            ]
        );
        let builtin = PromptInfo::from(all[0].clone());
        assert_eq!(
            (builtin.dir, builtin.path, builtin.folder),
            (None, all[0].id.clone(), None),
            "a pre-installed prompt is of no folder, and named by its id in every one"
        );
        assert!(
            all.iter().all(|prompt| prompt.label != "Impostor"),
            "a file cannot stand in for a pre-installed prompt"
        );
        let home = |id: &str| {
            let home = known(&all, id)?.home.as_ref()?;
            Some((home.file.clone(), home.folder.clone(), home.path.clone()))
        };
        assert_eq!(
            home("mine"),
            Some((dir.join("own/mine.md"), dir.join("own"), "mine".to_string()))
        );
        assert_eq!(
            home("work/reply"),
            Some((
                dir.join("own/work/reply.md"),
                dir.join("own/work"),
                "reply".to_string()
            )),
            "a prompt's rules are those of the prompt folder it belongs to"
        );
        assert_eq!(
            home(&theirs("sales/pitch")),
            Some((
                team.join("sales/pitch.md"),
                team.join("sales"),
                "pitch".to_string()
            )),
            "a shared prompt is a file like any other"
        );
        assert_eq!(home("zencopy-summarize"), None);

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// The UI lists the folders in the order they are given — the order of
    /// the list in the settings window, whatever the names — and each one's
    /// prompts by label.
    #[test]
    fn prompts_are_listed_folder_by_folder_in_the_order_given() {
        let dir = crate::config::scratch_dir("prompts-listed");
        for folder in ["own", "zeta", "alpha"] {
            write_folder(&dir.join(folder), "[]");
        }
        for (file, label) in [
            ("own/1.md", "b"),
            ("own/2.md", "a"),
            ("zeta/1.md", "m"),
            ("zeta/2.md", "c"),
            ("alpha/1.md", "x"),
        ] {
            write_prompt(&dir.join(file), label);
        }
        let roots = [
            Root::yours(dir.join("own")),
            Root::added(dir.join("zeta")),
            Root::added(dir.join("alpha")),
        ];
        let infos = listed(read_prompts(&read_through(&roots)));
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
                (Some("zeta"), "c"),
                (Some("zeta"), "m"),
                (Some("alpha"), "x"),
            ]
        );
        let leading: Vec<&str> = infos.iter().map(|info| info.id.as_str()).collect();
        let builtin: Vec<&str> = DEFAULT_PROMPTS.iter().map(|(id, _)| *id).collect();
        assert_eq!(leading[..builtin.len()], builtin);

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A label may not repeat another's of the list it is in: a prompt
    /// folder's own, with the pre-installed ones for your own folder itself.
    /// What is listed under another folder's name is not held against it.
    #[test]
    fn a_label_is_unique_in_its_prompt_folder() {
        let dir = crate::config::scratch_dir("prompts-labels");
        for folder in ["own", "own/work", "team"] {
            write_folder(&dir.join(folder), "[]");
        }
        write_prompt(&dir.join("own/mine.md"), "Mine");
        write_prompt(&dir.join("own/work/other.md"), "Work");
        write_prompt(&dir.join("team/theirs.md"), "Theirs");
        let prompts = read_prompts(&read_through(&[
            Root::yours(dir.join("own")),
            Root::added(dir.join("team")),
        ]));
        let (own, team) = (dir.join("own"), dir.join("team"));
        let builtin = builtins()[0].label.clone();
        assert!(label_taken(&prompts, " mine ", &own, false, None));
        assert!(
            !label_taken(&prompts, "Mine", &own, false, Some("mine")),
            "its own label"
        );
        assert!(label_taken(&prompts, &builtin, &own, false, None));
        assert!(!label_taken(&prompts, "Theirs", &own, false, None));
        assert!(!label_taken(&prompts, "Work", &own, false, None));
        assert!(label_taken(&prompts, "theirs", &team, true, None));
        assert!(!label_taken(&prompts, "Mine", &team, true, None));
        assert!(
            !label_taken(&prompts, &builtin, &team, true, None),
            "a pre-installed prompt is not listed with a named folder's"
        );
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A repository's copy is read like any folder you added, and nothing
    /// in it is the app's to change: no prompt is made there, none of its
    /// prompts is given out to rewrite or to remove, and the windows are told
    /// so with each prompt — as they are of a pre-installed one.
    #[test]
    fn nothing_in_a_repository_s_copy_is_changed() {
        let dir = crate::config::scratch_dir("prompts-copy");
        let copy = Root::copy(&dir.join("copies"), "example.com:team/handbook").expect("a copy");
        let team = Root::added(dir.join("team"));
        for root in [&copy, &team] {
            write_folder(&root.path, "[]");
            write_prompt(&root.path.join("reply.md"), "Reply");
        }
        let roots = read_through(&[copy.clone(), team.clone()]);
        let prompts = read_prompts(&roots);
        let fixed = |id: &str| PromptInfo::from(known(&prompts, id).expect("listed").clone()).fixed;

        assert!(fixed(&copy.id_of("reply")));
        assert!(fixed(DEFAULT_PROMPTS[0].0));
        assert!(!fixed(&team.id_of("reply")));
        assert_eq!(
            in_a_file(&prompts, &copy.id_of("reply")).err().as_deref(),
            Some(COPY_IS_FIXED)
        );
        assert!(in_a_file(&prompts, &team.id_of("reply")).is_ok());
        assert_eq!(
            create_prompt(&roots, &copy.path, "New", "---\nlabel: New\n---\n\nBody\n"),
            Err(PromptError::failed(COPY_IS_FIXED))
        );
        assert!(!copy.path.join("New.md").exists());

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A prompt made in the app is a file named after its label, in the
    /// prompt folder it was made for; it is known by where that file is, and
    /// neither a label nor a file that is there is taken a second time.
    #[test]
    fn a_new_prompt_is_a_file_named_after_its_label() {
        let dir = crate::config::scratch_dir("prompts-new");
        for folder in ["own", "own/work", "team"] {
            write_folder(&dir.join(folder), "[]");
        }
        std::fs::write(dir.join("own/Notes.md"), "# Notes\n").expect("write");
        let (own, work, team) = (dir.join("own"), dir.join("own/work"), dir.join("team"));
        let roots = [Root::yours(own.clone()), Root::added(team.clone())];
        let text = |label: &str| serialize_prompt_md(label, None, "", "{{ text }}").expect("text");
        let create = |folder: &Path, label: &str| {
            create_prompt(&read_through(&roots), folder, label, &text(label))
        };

        assert_eq!(create(&own, "Reply: short"), Ok("Reply- short".to_string()));
        assert!(own.join("Reply- short.md").is_file());
        assert_eq!(create(&work, "Reply"), Ok("work/Reply".to_string()));
        assert_eq!(create(&team, "Reply"), Ok(roots[1].id_of("Reply")));
        assert_eq!(create(&own, ".hidden"), Ok("-hidden".to_string()));

        let taken = |label: &str| Err(PromptError::with("label-exists", label));
        assert_eq!(create(&own, "reply: SHORT"), taken("reply: SHORT"));
        assert_eq!(
            create(&own, &builtins()[0].label),
            taken(&builtins()[0].label)
        );
        assert_eq!(
            create(&own, "Notes"),
            taken("Notes"),
            "a file that is there is not written over, prompt or not"
        );
        assert!(
            create(&own, "zencopy-mine").is_err(),
            "a name that is a pre-installed prompt's to have"
        );
        assert!(
            create(&dir.join("elsewhere"), "Reply").is_err(),
            "nothing is written where no prompt folder was read"
        );
        assert_eq!(
            std::fs::read_to_string(own.join("Notes.md")).expect("read"),
            "# Notes\n"
        );

        let labels: Vec<String> = read_prompts(&read_through(&roots))
            .into_iter()
            .skip(DEFAULT_PROMPTS.len())
            .map(|prompt| format!("{}={}", prompt.id, prompt.label))
            .collect();
        assert_eq!(
            labels,
            [
                "-hidden=.hidden".to_string(),
                "Reply- short=Reply: short".to_string(),
                "work/Reply=Reply".to_string(),
                format!("{}=Reply", roots[1].id_of("Reply")),
            ]
        );
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// The quick slots are one prompt for each pre-installed one — anything
    /// else in the settings store is the slots out of the box — and a
    /// prompt that is deleted gives its slot to the first pre-installed
    /// prompt that has none, so no number key is left doing nothing.
    #[test]
    fn a_deleted_prompt_gives_its_quick_slot_to_a_pre_installed_one() {
        let builtins: Vec<String> = DEFAULT_PROMPTS
            .iter()
            .map(|(id, _)| (*id).to_string())
            .collect();
        for stored in [
            None,
            Some(serde_json::json!("junk")),
            Some(serde_json::json!(["one", "two"])),
            Some(serde_json::json!([1, 2, 3, 4, 5])),
        ] {
            assert_eq!(slots_from(stored.clone()), builtins, "{stored:?}");
        }
        let mut slots = builtins.clone();
        slots[1] = "mine".to_string();
        slots[3] = "work/reply".to_string();
        assert_eq!(slots_from(Some(serde_json::json!(slots))), slots);

        free_slots_of(&mut slots, "work/reply");
        assert_eq!(slots[3], builtins[1], "the first one that has no slot");
        assert_eq!(slots[1], "mine");
        free_slots_of(&mut slots, "mine");
        assert_eq!(slots[1], builtins[3]);
        let all_there = slots.clone();
        free_slots_of(&mut slots, "gone");
        assert_eq!(slots, all_there);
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
