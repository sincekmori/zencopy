//! Rules: which prompt handles a capture. A prompt folder's rules are in its
//! `zencopy.json` and run its own prompts; which of them you have turned
//! off, and the prompt each kind of copy runs when no rule matches, are
//! yours to say, and kept in the settings. Here are all three, and the
//! commands the settings rules section calls.

use crate::capture::capture_text;
use crate::config::{store_edit, store_value, write_file};
use crate::folders::{Disk, FOLDER_FILE, OnDisk, folder_file, text_in};
use crate::library::{self, FolderRead, RootRead, Seen, prompt_folder};
use crate::prompts::{self, Home, Prompt, is_builtin_name, is_reserved_name};
use crate::warn_once;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A rule's `when` condition. Every present field must match (AND). String
/// fields support `*` wildcards and match case-sensitively — except
/// `file_name`, which matches case-insensitively (file systems mostly do, and
/// `*.pdf` should catch `Scan.PDF`). Field names mirror the template variables
/// (e.g. `app_name`). Serialized for the settings UI and back into a
/// `zencopy.json`, so absent fields must stay absent.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct WhenCondition {
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    app_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    exec_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    window_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    /// Matches a `files` capture by name: every copied file's base name must
    /// match the pattern (`*.pdf`, `IMG_*`, …). Other capture kinds never match.
    #[serde(skip_serializing_if = "Option::is_none")]
    file_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_chars: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_chars: Option<usize>,
}

/// A rule, as a `zencopy.json` has it and as the settings window edits it:
/// if `when` matches the capture, `prompt` runs. The prompt is named by its
/// path in the rule's own prompt folder (`mail/reply`), or, a pre-installed
/// one, by its name (`zencopy-translate`): a rule can run nothing that is
/// anywhere else, so a folder reads the same wherever it is. A rule has no
/// name and its place in the file is its owner's to change, so it is known
/// by what it says: two rules are one when they say the same.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Rule {
    when: WhenCondition,
    prompt: String,
}

/// A rule as it was read, and as the settings window lists it: what its
/// `zencopy.json` says; what the app knows the prompt it names by, if that
/// prompt is there — one of the rule's own prompt folder, or a pre-installed
/// one; and whether it is on — a rule you turned off is looked at by no
/// copy.
#[derive(Clone, serde::Serialize)]
pub(crate) struct ReadRule {
    #[serde(flatten)]
    rule: Rule,
    id: Option<String>,
    on: bool,
}

/// The rules of one prompt folder as they were read, in the file's order —
/// or why its `zencopy.json` gives none, where it is there and does not read
/// as one: then no copy is looked at by any rule of the folder.
#[derive(serde::Serialize)]
pub(crate) struct FolderRules {
    rules: Vec<ReadRule>,
    problem: Option<String>,
}

/// A prompt folder's turn at a copy: its rules as they were read, and —
/// where nothing is known of them, the folder not read yet or out of reach
/// right now — where the folder is: the looking for the copy's prompt ends
/// there (`resolve_prompt`).
struct Turn {
    rules: FolderRules,
    unread: Option<PathBuf>,
}

/// What decides which prompt a copy runs: the rules of the prompt folders,
/// looked at in order (the first one that is on and matches wins) — those
/// of your own folder, then every other prompt folder's, the folders in the
/// order of their list in the settings window — and then the prompt its
/// kind of copy runs (`by_kind`: a kind that is not there runs nothing).
pub(crate) struct RulesConfig {
    by_kind: HashMap<String, String>,
    /// Every prompt folder's turn, in the order of `prompt_folders` — and
    /// in its place one for a folder prompt folders are looked for in of
    /// which nothing is known, whatever it holds.
    folders: Vec<Turn>,
}

/// A `zencopy.json`, as the JSON object it is.
type RulesObject = serde_json::Map<String, serde_json::Value>;

/// The key of a `zencopy.json` that holds the folder's rules.
const RULES_KEY: &str = "rules";

/// A `zencopy.json`'s text as a JSON object: `Ok(None)` for an empty one,
/// `Err` with what is wrong with it for one that cannot be read as an object
/// — a hand-edited file with a stray comma, say. A UTF-8 byte-order mark,
/// which some editors put first, is not part of the JSON.
fn rules_object_in(text: &str) -> Result<Option<RulesObject>, String> {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Ok(None);
    }
    match serde_json::from_str(text) {
        Ok(serde_json::Value::Object(object)) => Ok(Some(object)),
        Ok(_) => Err("is not a JSON object".to_string()),
        Err(error) => Err(format!("is not valid JSON ({error})")),
    }
}

/// The rules the text of the `zencopy.json` at `file` holds, as they are
/// written — what the library keeps of the file: `Ok(None)` for an empty
/// file, `Err` with why for one that does not read as rules. An entry that
/// is not a valid rule is dropped alone, with a trace; the rest of the list
/// stands.
pub(crate) fn rules_in(text: &str, file: &Path) -> Result<Option<Vec<Rule>>, String> {
    let Some(object) = rules_object_in(text)? else {
        return Ok(None);
    };
    let Some(value) = object.get(RULES_KEY) else {
        return Ok(Some(Vec::new()));
    };
    let entries = value
        .as_array()
        .ok_or_else(|| format!("has \"{RULES_KEY}\" that is not a list"))?;
    let file = file.display();
    let mut rules = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        match Rule::deserialize(entry) {
            Ok(rule) => {
                // A rule naming a kind that doesn't exist (a typo, or a
                // leftover from a removed kind) can never fire — silent
                // config decay deserves a trace.
                if let Some(kind) = rule.when.kind.as_deref()
                    && !RULE_KINDS.contains(&kind)
                {
                    warn_once(format!(
                        "{file}: \"{kind}\" is no kind of copy, never matched"
                    ));
                }
                rules.push(rule);
            }
            Err(error) => warn_once(format!(
                "{file}: rule {} is not a valid rule ({error}), ignored",
                index + 1
            )),
        }
    }
    Ok(Some(rules))
}

/// The capture kinds there are (mirrors `SourcePreview::kind`).
pub(crate) const RULE_KINDS: [&str; 3] = ["text", "image", "files"];

/// The prompt each kind of copy runs out of the box: kinds.json, beside the
/// pre-installed prompts it names.
const DEFAULT_KINDS: &str = include_str!("../prompts/kinds.json");

/// The embedded defaults, parsed once — they are a compile-time constant.
pub(crate) static DEFAULT_BY_KIND: std::sync::LazyLock<HashMap<String, String>> =
    std::sync::LazyLock::new(|| serde_json::from_str(DEFAULT_KINDS).unwrap_or_default());

/// The settings key of the prompt you chose for each kind of copy: the kind,
/// and what the app knows the prompt by — or `null` for a kind that is to
/// run nothing. A kind that is not there runs its default. This is yours and
/// not a prompt folder's: a folder says when its prompts run, never what
/// runs otherwise.
const KINDS_KEY: &str = "kindPrompts";

/// What the settings store says of the kinds (see `KINDS_KEY`).
type KindChoices = HashMap<String, Option<String>>;

/// The choices the settings store holds. What is said of no kind of copy
/// there is, and a value that is neither a prompt nor `null`, says nothing,
/// with a trace.
fn choices_from(stored: Option<serde_json::Value>) -> KindChoices {
    let Some(serde_json::Value::Object(object)) = stored else {
        return KindChoices::new();
    };
    let mut choices = KindChoices::new();
    for (kind, choice) in object {
        let choice = match choice {
            _ if !RULE_KINDS.contains(&kind.as_str()) => {
                warn_once(format!("settings: \"{kind}\" is no kind of copy, ignored"));
                continue;
            }
            serde_json::Value::String(prompt) => Some(prompt),
            serde_json::Value::Null => None,
            other => {
                warn_once(format!(
                    "settings: \"{kind}\" runs {other}, which is no prompt, ignored"
                ));
                continue;
            }
        };
        choices.insert(kind, choice);
    }
    choices
}

/// The prompt you chose for each kind of copy.
pub(crate) fn kind_choices(handle: &tauri::AppHandle) -> KindChoices {
    choices_from(store_value(handle, KINDS_KEY))
}

/// Change the prompt you chose for each kind of copy, in the settings store.
fn edit_choices(
    handle: &tauri::AppHandle,
    change: impl FnOnce(&mut KindChoices),
) -> Result<(), String> {
    let stored = |choices: &KindChoices| serde_json::to_value(choices).map_err(|e| e.to_string());
    store_edit(handle, KINDS_KEY, choices_from, stored, change)
}

/// The prompt each kind of copy runs: the default, unless `choices` says
/// another, or none.
pub(crate) fn by_kind(choices: &KindChoices) -> HashMap<String, String> {
    let mut by_kind = DEFAULT_BY_KIND.clone();
    for (kind, choice) in choices {
        match choice {
            Some(prompt) => by_kind.insert(kind.clone(), prompt.clone()),
            None => by_kind.remove(kind),
        };
    }
    by_kind
}

/// The settings key of the rules you turned off: a list of them, each the
/// prompt folder it is of and the rule as that folder's `zencopy.json` has
/// it — which is what a rule is known by, so one that its owner rewrites is
/// another rule, and on. This is yours and not the folder's — you turn off
/// what you have no use for, and everybody else who added the folder goes
/// on as they were.
const OFF_KEY: &str = "rulesOff";

/// A rule you turned off (see `OFF_KEY`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct OffRule {
    folder: PathBuf,
    #[serde(flatten)]
    rule: Rule,
}

/// The rules the settings store says are off. An entry that is no rule of a
/// folder is passed over, with a trace.
fn off_from(stored: Option<serde_json::Value>) -> Vec<OffRule> {
    let Some(serde_json::Value::Array(entries)) = stored else {
        return Vec::new();
    };
    let mut off = Vec::new();
    for entry in entries {
        match OffRule::deserialize(&entry) {
            Ok(rule) => off.push(rule),
            Err(error) => warn_once(format!(
                "settings: {entry} is no rule to turn off ({error}), ignored"
            )),
        }
    }
    off
}

/// The rules you turned off.
pub(crate) fn rules_off(handle: &tauri::AppHandle) -> Vec<OffRule> {
    off_from(store_value(handle, OFF_KEY))
}

/// Change the list of the rules you turned off, in the settings store.
fn edit_off(
    handle: &tauri::AppHandle,
    change: impl FnOnce(&mut Vec<OffRule>),
) -> Result<(), String> {
    let stored = |off: &Vec<OffRule>| serde_json::to_value(off).map_err(|e| e.to_string());
    store_edit(handle, OFF_KEY, off_from, stored, change)
}

/// What a rule calls the prompt file at `path` of its own prompt folder:
/// the file as the folder shows it, `.md` and all (`mail/reply.md`). The
/// ending is what tells a file from a pre-installed prompt's name and from
/// a label, which a rule never says — whoever reads a `zencopy.json` need
/// not wonder which it is.
pub(crate) fn rule_name(path: &str) -> String {
    format!("{path}.md")
}

/// Where in its prompt folder the file is that a rule calls `name`
/// (`rule_name`): nothing for a name that is no file's.
fn rule_file(name: &str) -> Option<&str> {
    name.strip_suffix(".md")
}

/// The rules of `folder`, a prompt folder found in `read`, as they were
/// read — each with the prompt it runs, and off where `off` says so. A rule
/// runs a prompt of its own prompt folder — one of the folder's own files,
/// called by its name there (`rule_name`), and none of a prompt folder
/// inside it, which is another folder — or a pre-installed one, called by
/// its id; any other name runs nothing, and the rule says so
/// (`ReadRule::id`). A `zencopy.json` that does not read as rules brings
/// none, and the folder says why, with a trace.
pub(crate) fn rules_in_folder(
    read: &RootRead,
    folder: &FolderRead,
    off: &[OffRule],
) -> FolderRules {
    let rules = match &folder.rules {
        Ok(rules) => rules,
        Err(reason) => {
            let file = folder_file(&folder.dir);
            warn_once(format!("{} {reason}, not read", file.display()));
            return FolderRules {
                rules: Vec::new(),
                problem: Some(reason.clone()),
            };
        }
    };
    let own = |name: &str| {
        let holds =
            |file: &library::FileRead| file.path == name && matches!(file.held, Ok(Some(_)));
        folder.files.iter().any(holds)
    };
    let read_rule = |rule: &Rule| ReadRule {
        id: match is_reserved_name(&rule.prompt) {
            true => is_builtin_name(&rule.prompt).then(|| rule.prompt.clone()),
            false => rule_file(&rule.prompt)
                .filter(|path| own(path))
                .map(|path| read.id_of(folder, path)),
        },
        on: !off
            .iter()
            .any(|off| off.folder == folder.dir && off.rule == *rule),
        rule: rule.clone(),
    };
    FolderRules {
        rules: rules.iter().map(read_rule).collect(),
        problem: None,
    }
}

/// The rules of the prompt folders and the prompt each kind of copy runs
/// (see `rules_in_folder` and `by_kind`), each folder in its turn — one of
/// whose rules nothing is known saying so (`FolderRead::rules_unread`), and
/// a folder that has not been listed yet, or is not there, standing in for
/// whatever it holds (`RootRead::unread`).
pub(crate) fn read_rules(
    roots: &[RootRead],
    choices: &KindChoices,
    off: &[OffRule],
) -> RulesConfig {
    let mut folders = Vec::new();
    for read in roots {
        if read.unread() {
            folders.push(Turn {
                rules: FolderRules {
                    rules: Vec::new(),
                    problem: None,
                },
                unread: Some(read.root.path.clone()),
            });
        }
        folders.extend(read.folders.iter().map(|folder| Turn {
            rules: rules_in_folder(read, folder, off),
            unread: folder.rules_unread.then(|| folder.dir.clone()),
        }));
    }
    RulesConfig {
        by_kind: by_kind(choices),
        folders,
    }
}

/// How many things cannot do what they say, as far as the folders are known
/// right now: a rule that is on whose prompt is not there; a kind of copy or
/// a quick slot (`slots`) whose prompt is not there; a `zencopy.json` that
/// cannot be read, whose rules no copy is looked at by; and a folder prompt
/// folders are looked for in that is none. The popup marks its settings
/// button for these, and the settings window says which they are, row by
/// row. What nothing asks for — a prompt file that does not read as one —
/// is the settings window's alone to say.
fn count_problems(
    roots: &[RootRead],
    rules: &RulesConfig,
    prompts: &[Prompt],
    slots: &[String],
) -> usize {
    let ruled = rules.folders.iter().flat_map(|turn| &turn.rules.rules);
    let unruly = ruled.filter(|rule| rule.on && rule.id.is_none());
    let asked = rules.by_kind.values().chain(slots);
    let gone = asked.filter(|id| prompts::known(prompts, id).is_none());
    let unread = rules
        .folders
        .iter()
        .filter(|turn| turn.rules.problem.is_some());
    let plain = roots.iter().filter(|read| read.state == Seen::Plain);
    unruly.count() + gone.count() + unread.count() + plain.count()
}

/// `count_problems`, with the quick slots as the settings store has them.
pub(crate) fn problems(
    handle: &tauri::AppHandle,
    roots: &[RootRead],
    rules: &RulesConfig,
    prompts: &[Prompt],
) -> usize {
    count_problems(roots, rules, prompts, &prompts::quick_slots(handle))
}

/// Case-sensitive glob match where `*` matches any (possibly empty) run.
pub(crate) fn glob_match(pattern: &str, value: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    let count = parts.len();
    if count == 1 {
        return value == pattern;
    }
    let mut cursor = 0;
    for (index, part) in parts.into_iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if index == 0 {
            if !value[cursor..].starts_with(part) {
                return false;
            }
            cursor += part.len();
        } else if index == count - 1 {
            if !value[cursor..].ends_with(part) {
                return false;
            }
        } else if let Some(found) = value[cursor..].find(part) {
            cursor += found + part.len();
        } else {
            return false;
        }
    }
    true
}

/// Whether every copied file's base name matches the pattern, case-insensitively.
/// All-files semantics: a prompt written for PDFs should not fire on a mixed
/// selection just because one PDF is in it — an unmatched rule falls through
/// to the next rule or the kind map.
fn all_file_names_match(pattern: &str, paths: &[String]) -> bool {
    let pattern = pattern.to_lowercase();
    !paths.is_empty()
        && paths.iter().all(|path| {
            glob_match(
                &pattern,
                &crate::capture::file_basename(path).to_lowercase(),
            )
        })
}

/// Whether a rule's `when` matches the capture (all present fields, AND).
/// `chars` counts the copied text's characters, for a rule that asks.
fn when_matches(
    when: &WhenCondition,
    event: &copycopy::CaptureEvent,
    kind: &str,
    chars: &dyn Fn() -> usize,
) -> bool {
    if let Some(expected) = &when.kind
        && expected != kind
    {
        return false;
    }
    if let Some(pattern) = &when.app_name
        && !glob_match(pattern, &event.app_name)
    {
        return false;
    }
    if let Some(pattern) = &when.exec_name
        && !glob_match(pattern, &event.exec_name)
    {
        return false;
    }
    if let Some(pattern) = &when.window_title
        && !glob_match(pattern, &event.window_title)
    {
        return false;
    }
    if let Some(pattern) = &when.url
        && !glob_match(pattern, event.url.as_deref().unwrap_or(""))
    {
        return false;
    }
    if let Some(pattern) = &when.file_name {
        let copycopy::Captured::Files { paths } = &event.content else {
            return false;
        };
        if !all_file_names_match(pattern, paths) {
            return false;
        }
    }
    if let Some(min) = when.min_chars
        && chars() < min
    {
        return false;
    }
    if let Some(max) = when.max_chars
        && chars() > max
    {
        return false;
    }
    true
}

/// What a copy comes to.
pub(crate) enum Resolved<'a> {
    Run(&'a Prompt),
    /// Nothing is set to run for this kind of copy.
    Nothing,
    /// What was to run is not there — the prompt of the rule that matches,
    /// or the one this kind of copy runs: its folder is off the list, its
    /// file was moved, or it has not been read yet. Nothing runs in its
    /// place: the copy went to a prompt of your choosing, and another would
    /// be sent the copied content on instructions nobody chose for it.
    Missing,
    /// No rule matched before the copy came to a prompt folder of whose
    /// rules nothing is known — it has not been read yet, or is out of reach
    /// right now — and one of those might have been the copy's. Nothing
    /// runs, for the same reason: what would run instead is not what that
    /// folder says of this copy.
    Unread,
}

/// Resolve which prompt handles a capture of `kind`: the first rule that is
/// on and matches decides — your own folder's, then every other prompt
/// folder's — and where none does, the prompt this kind of copy runs. A
/// folder of whose rules nothing is known ends the looking where its turn
/// comes: a rule that matched before it stands, and nothing after it is
/// asked, not the copy's kind either.
pub(crate) fn resolve_prompt<'a>(
    rules: &RulesConfig,
    prompts: &'a [Prompt],
    event: &copycopy::CaptureEvent,
    kind: &str,
) -> Resolved<'a> {
    // Counted once at most, however many rules ask: a copy can be long.
    let length = std::cell::OnceCell::new();
    let chars = || *length.get_or_init(|| capture_text(event).chars().count());
    let matches = |rule: &&ReadRule| rule.on && when_matches(&rule.rule.when, event, kind, &chars);
    let mut matching = None;
    for turn in &rules.folders {
        if let Some(dir) = &turn.unread {
            warn_once(format!(
                "rules: a copy came to the prompt folder {}, whose rules are not read; nothing ran",
                dir.display()
            ));
            return Resolved::Unread;
        }
        matching = turn.rules.rules.iter().find(matches);
        if matching.is_some() {
            break;
        }
    }
    let (asked, id) = match matching {
        Some(rule) => (&rule.rule.prompt, rule.id.as_ref()),
        None => match rules.by_kind.get(kind) {
            Some(id) => (id, Some(id)),
            None => return Resolved::Nothing,
        },
    };
    match id.and_then(|id| prompts::known(prompts, id)) {
        Some(prompt) => Resolved::Run(prompt),
        None => {
            warn_once(format!(
                "rules: a copy was to run the prompt '{asked}', which is not there; nothing ran"
            ));
            Resolved::Missing
        }
    }
}

/// The `zencopy.json` at `path`, read now, for an edit of it: `Ok(None)`
/// when there is no file (or an empty one), `Err` for one that is no object.
fn read_rules_object(path: &Path) -> Result<Option<RulesObject>, String> {
    match OnDisk.read(path) {
        Ok(bytes) => rules_object_in(&text_in(bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot be read ({error})")),
    }
}

/// Read-modify-write the `zencopy.json` of the prompt folder at `folder`:
/// the file as it is on the disk right now, never as some window last saw
/// it, since it may be somebody's who shares it and has changed it since.
/// Everything the change doesn't touch is preserved verbatim — and a file
/// that cannot be read as an object is left alone, the edit refused: writing
/// over it would throw away what its author wrote. An edit that changes
/// nothing writes nothing, for the same reason.
fn edit_rules_json(
    folder: &Path,
    change: impl FnOnce(&mut RulesObject) -> Result<(), String>,
) -> Result<(), String> {
    let path = folder_file(folder);
    let read = read_rules_object(&path).map_err(|reason| format!("{FOLDER_FILE} {reason}"))?;
    let was = read.unwrap_or_default();
    let mut object = was.clone();
    change(&mut object)?;
    if object == was {
        return Ok(());
    }
    // As every JSON file the app writes: two spaces a level, line feeds, and
    // one to end the file — what `NEW_FOLDER_FILE` begins a folder's with.
    let text = serde_json::to_string_pretty(&object).map_err(|e| e.to_string())?;
    write_file(&path, &format!("{text}\n"))
}

/// The entries of a `zencopy.json`'s rules, to change in place — the list
/// is made where the file has none yet. One that is no list is not the
/// app's to replace.
fn entries_of(object: &mut RulesObject) -> Result<&mut Vec<serde_json::Value>, String> {
    object
        .entry(RULES_KEY)
        .or_insert_with(|| serde_json::Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or_else(|| format!("{FOLDER_FILE} has \"{RULES_KEY}\" that is not a list"))
}

/// Where among `entries` each rule is that the app reads — an entry that is
/// no valid rule is nobody's to move or to change from a window, and stays
/// where its author put it — with the rule.
fn rules_among(entries: &[serde_json::Value]) -> Vec<(usize, Rule)> {
    let read = |(at, entry)| Some((at, Rule::deserialize(entry).ok()?));
    entries.iter().enumerate().filter_map(read).collect()
}

/// Where the rule that says what `rule` says is among those the app reads
/// of a file (`rules_among`): which of them it is. One that is not there is
/// a rule its owner has changed or removed since the window listed it.
fn place_of(rules: &[(usize, Rule)], rule: &Rule) -> Result<usize, String> {
    rules
        .iter()
        .position(|(_, known)| known == rule)
        .ok_or_else(|| "the rule is no longer in the folder's file".to_string())
}

/// Make the entry that says what `was` says the entry `now` — or remove it,
/// where there is none to put in its place.
fn change_entry(
    entries: &mut Vec<serde_json::Value>,
    was: &Rule,
    now: Option<serde_json::Value>,
) -> Result<(), String> {
    let rules = rules_among(entries);
    let at = rules[place_of(&rules, was)?].0;
    match now {
        Some(now) => entries[at] = now,
        None => {
            entries.remove(at);
        }
    }
    Ok(())
}

/// Move the entry that says what `rule` says one place up or down among the
/// rules the app reads, if there is a place to move to: it trades places
/// with the rule next to it, and what lies between the two stays where it
/// is.
fn move_entry(entries: &mut [serde_json::Value], rule: &Rule, up: bool) -> Result<(), String> {
    let rules = rules_among(entries);
    let at = place_of(&rules, rule)?;
    let to = if up { at.checked_sub(1) } else { Some(at + 1) };
    if let Some((to, _)) = to.and_then(|to| rules.get(to)) {
        entries.swap(rules[at].0, *to);
    }
    Ok(())
}

/// Remove the rules that run the prompt its folder knows as `path` from a
/// `zencopy.json`.
fn drop_rules_of(object: &mut RulesObject, path: &str) {
    if let Some(rules) = object.get_mut(RULES_KEY).and_then(|v| v.as_array_mut()) {
        rules.retain(|rule| rule.get("prompt").and_then(|v| v.as_str()) != Some(path));
    }
}

/// Take back what was said about a prompt that is being deleted — the one
/// the app knows as `id`, at `home`: the rules of its prompt folder that ran
/// it go, with what was said of them; a kind of copy that was to run it runs
/// its default again; and a quick slot that held it holds another
/// (`prompts::unslot`). So the lists in the settings window are not left
/// with rows for nothing, and neither a copy nor a number key stops on a
/// prompt that was deleted on purpose.
pub(crate) fn forget_prompt(app: &tauri::AppHandle, id: &str, home: &Home) -> Result<(), String> {
    let named = rule_name(&home.path);
    edit_rules_json(&home.folder, |object| {
        drop_rules_of(object, &named);
        Ok(())
    })?;
    edit_off(app, |off| {
        off.retain(|off| off.folder != home.folder || off.rule.prompt != named);
    })?;
    edit_choices(app, |choices| {
        choices.retain(|_, choice| choice.as_deref() != Some(id));
    })?;
    prompts::unslot(app, id)
}

/// Have captures of `kind` run the prompt the app knows as `id` when no
/// rule matches (`None` for nothing) — the settings window's rules section.
#[tauri::command]
pub(crate) fn set_kind_prompt(
    app: tauri::AppHandle,
    kind: String,
    id: Option<String>,
) -> Result<(), String> {
    if !RULE_KINDS.contains(&kind.as_str()) {
        return Err(format!("unknown capture kind: {kind:?}"));
    }
    match &id {
        Some(id) => log::info!("rules: '{kind}' now runs the prompt '{id}'"),
        None => log::info!("rules: '{kind}' now runs no prompt"),
    }
    edit_choices(&app, |choices| {
        choices.insert(kind, id);
    })
}

/// Change the rules of the prompt folder at `folder`, which is one the app
/// has read — nothing is written anywhere else on a window's word, nor in a
/// repository's copy (`prompt_folder`). What a window asks for is one rule's
/// worth (see `edit_rules_json`): the list it shows may be minutes old.
fn edit_rules(
    app: &tauri::AppHandle,
    folder: &str,
    change: impl FnOnce(&mut Vec<serde_json::Value>) -> Result<(), String>,
) -> Result<PathBuf, String> {
    let roots = library::current(app);
    let (_, known) = prompt_folder(&roots, Path::new(folder))?;
    edit_rules_json(&known.dir, |object| change(entries_of(object)?))?;
    Ok(known.dir.clone())
}

/// Add a rule to the prompt folder at `folder`, last: a copy is looked at
/// by it after the folder's other rules. A folder that may only be read
/// refuses the write, and that is the answer. `(async)`, like every command
/// that asks about the folders.
#[tauri::command(async)]
pub(crate) fn add_rule(app: tauri::AppHandle, folder: String, rule: Rule) -> Result<(), String> {
    let entry = serde_json::to_value(&rule).map_err(|e| e.to_string())?;
    edit_rules(&app, &folder, |entries| {
        entries.push(entry);
        Ok(())
    })?;
    log::info!("rules: a rule added in {folder}");
    Ok(())
}

/// Make the rule `was` of the prompt folder at `folder` say `now` — or
/// remove it, where there is nothing for it to say. What you said of the
/// rule as it was goes with it: a rule that says something else is another
/// rule, and on.
#[tauri::command(async)]
pub(crate) fn change_rule(
    app: tauri::AppHandle,
    folder: String,
    was: Rule,
    now: Option<Rule>,
) -> Result<(), String> {
    let entry = now
        .as_ref()
        .map(|now| serde_json::to_value(now).map_err(|e| e.to_string()))
        .transpose()?;
    let dir = edit_rules(&app, &folder, |entries| change_entry(entries, &was, entry))?;
    log::info!("rules: a rule changed in {folder}");
    edit_off(&app, |off| {
        off.retain(|off| off.folder != dir || off.rule != was || now.as_ref() == Some(&was));
    })
}

/// Move the rule `rule` of the prompt folder at `folder` one place up or
/// down among the folder's rules, if there is a place to move to. The order
/// is the priority: the first rule that matches a copy decides.
#[tauri::command(async)]
pub(crate) fn move_rule(
    app: tauri::AppHandle,
    folder: String,
    rule: Rule,
    up: bool,
) -> Result<(), String> {
    edit_rules(&app, &folder, |entries| move_entry(entries, &rule, up))?;
    Ok(())
}

/// Turn a rule of the prompt folder at `folder` on or off, for you alone:
/// the folder's file is not touched (see `OFF_KEY`).
#[tauri::command]
pub(crate) fn set_rule_on(
    app: tauri::AppHandle,
    folder: String,
    rule: Rule,
    on: bool,
) -> Result<(), String> {
    let rule = OffRule {
        folder: PathBuf::from(folder),
        rule,
    };
    edit_off(&app, |off| {
        off.retain(|known| *known != rule);
        if !on {
            off.push(rule);
        }
    })
}

#[cfg(test)]
mod parse_tests {
    use super::*;

    fn rule(app: &str, prompt: &str) -> Rule {
        let rule = serde_json::json!({ "when": { "app_name": app }, "prompt": prompt });
        Rule::deserialize(&rule).expect("a rule")
    }

    /// One bad rule must not take the others with it, and what a file says
    /// besides its rules is not the rules' to mind. A file whose rules are
    /// no list has none to give, and says so.
    #[test]
    fn a_bad_rule_is_dropped_alone() {
        let file = Path::new("a test");
        let prompts = |text: &str| {
            let rules = rules_in(text, file)?;
            Ok::<_, String>(rules.map(|rules| {
                let prompts = rules.into_iter().map(|rule| rule.prompt);
                prompts.collect::<Vec<_>>()
            }))
        };
        let read = prompts(
            r#"{
                "text": "zencopy-translate",
                "rules": [
                    { "when": { "app_name": "Slack" }, "prompt": "a" },
                    { "when": { "min_chars": "200" }, "prompt": "b" },
                    { "when": { "file_name": "*.pdf" }, "prompt": "c" }
                ]
            }"#,
        );
        assert_eq!(read, Ok(Some(vec!["a".to_string(), "c".to_string()])));
        assert_eq!(prompts("{}"), Ok(Some(Vec::new())));
        assert_eq!(prompts(" \n"), Ok(None));
        assert!(prompts(r#"{ "rules": {} }"#).is_err());
        assert!(prompts("{ not json").is_err());
    }

    /// What an edit refuses to write over: a file that is there but is not
    /// a JSON object. A missing or empty one is simply no rules yet, and a
    /// byte-order mark is not a reason to refuse.
    #[test]
    fn a_file_that_cannot_be_read_as_an_object_is_an_error() {
        let dir = crate::config::scratch_dir("rules");
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = folder_file(&dir);

        assert_eq!(read_rules_object(&path), Ok(None));
        std::fs::write(&path, "  \n").expect("write");
        assert_eq!(read_rules_object(&path), Ok(None));

        std::fs::write(&path, r#"{ "rules": [], }"#).expect("write");
        assert!(read_rules_object(&path).is_err());
        std::fs::write(&path, r#"["rules"]"#).expect("write");
        assert!(read_rules_object(&path).is_err());

        std::fs::write(&path, "\u{feff}{ \"rules\": [] }").expect("write");
        let object = read_rules_object(&path)
            .expect("readable")
            .expect("present");
        assert!(object.contains_key("rules"));

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// An edit of a folder's file keeps what it does not touch, and one that
    /// changes nothing leaves the file as its author wrote it, byte for
    /// byte: the folder may be shared, and is not rewritten for no reason.
    /// An edit that fails writes nothing either.
    #[test]
    fn an_edit_that_changes_nothing_writes_nothing() {
        let dir = crate::config::scratch_dir("rules-edit");
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = folder_file(&dir);
        let written = "{\"rules\":[],   \"more\": true}";
        std::fs::write(&path, written).expect("write");

        let nothing = edit_rules_json(&dir, |object| {
            drop_rules_of(object, "gone");
            Ok(())
        });
        assert_eq!(nothing, Ok(()));
        let refused = edit_rules_json(&dir, |object| {
            object.clear();
            Err("no".to_string())
        });
        assert_eq!(refused, Err("no".to_string()));
        assert_eq!(std::fs::read_to_string(&path).expect("read"), written);

        let added = edit_rules_json(&dir, |object| {
            entries_of(object)?.push(serde_json::json!({ "prompt": "a" }));
            Ok(())
        });
        assert_eq!(added, Ok(()));
        let object = read_rules_object(&path)
            .expect("readable")
            .expect("present");
        assert_eq!(object["rules"][0]["prompt"], "a");
        // As every JSON file the app writes: two spaces a level, line feeds,
        // and one to end the file.
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(
            text.contains("\"rules\": [\n    {\n      \"prompt\": \"a\"\n    }\n  ]"),
            "{text:?}"
        );
        assert!(
            text.starts_with("{\n  \"") && text.ends_with("\n}\n") && !text.contains('\r'),
            "{text:?}"
        );
        assert_eq!(object["more"], true);

        std::fs::write(&path, r#"{ "rules": "none" }"#).expect("write");
        let not_a_list = edit_rules_json(&dir, |object| entries_of(object).map(|_| ()));
        assert!(
            not_a_list.is_err(),
            "rules that are no list are not replaced"
        );

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A window changes one rule at a time, known by what it says, in the
    /// file as it is: an entry the app does not read as a rule stays where
    /// its author put it, what a rule says besides is its author's until
    /// the rule itself is rewritten, and a rule that is no longer there is
    /// nobody's to change.
    #[test]
    fn a_rule_is_changed_where_it_is_in_the_file() {
        let mut entries = vec![
            serde_json::json!({ "when": { "app_name": "A" }, "prompt": "a", "note": "kept" }),
            serde_json::json!({ "when": "not a condition", "prompt": "odd" }),
            serde_json::json!({ "when": { "app_name": "B" }, "prompt": "b" }),
            serde_json::json!({ "when": { "app_name": "C" }, "prompt": "c" }),
        ];
        let said = |entries: &[serde_json::Value]| -> Vec<String> {
            let prompt = |entry: &serde_json::Value| entry["prompt"].as_str().map(str::to_string);
            entries.iter().filter_map(prompt).collect()
        };

        move_entry(&mut entries, &rule("B", "b"), true).expect("moved");
        assert_eq!(
            said(&entries),
            ["b", "odd", "a", "c"],
            "past what is no rule"
        );
        assert_eq!(entries[2]["note"], "kept");
        move_entry(&mut entries, &rule("B", "b"), true).expect("nowhere to go");
        move_entry(&mut entries, &rule("C", "c"), false).expect("nowhere to go");
        assert_eq!(said(&entries), ["b", "odd", "a", "c"]);

        let now = serde_json::to_value(rule("C", "z")).expect("a rule");
        change_entry(&mut entries, &rule("C", "c"), Some(now)).expect("changed");
        assert_eq!(said(&entries), ["b", "odd", "a", "z"]);
        change_entry(&mut entries, &rule("A", "a"), None).expect("removed");
        assert_eq!(said(&entries), ["b", "odd", "z"]);

        assert!(change_entry(&mut entries, &rule("C", "c"), None).is_err());
        assert!(move_entry(&mut entries, &rule("A", "a"), true).is_err());
        assert_eq!(
            said(&entries),
            ["b", "odd", "z"],
            "a failed change changes nothing"
        );
    }

    /// Deleting a prompt takes the rules that ran it along, and leaves
    /// everything else of the file as it is.
    #[test]
    fn the_rules_of_a_deleted_prompt_go_with_it() {
        let mut object = rules_object_in(
            r#"{
                "more": true,
                "rules": [
                    { "when": { "app_name": "Mail" }, "prompt": "mail/reply.md" },
                    { "when": { "app_name": "Code" }, "prompt": "zencopy-summarize" }
                ]
            }"#,
        )
        .expect("valid JSON")
        .expect("not empty");
        drop_rules_of(&mut object, &rule_name("mail/reply"));
        let rules = object["rules"].as_array().expect("rules stay a list");
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0]["prompt"], "zencopy-summarize");
        assert_eq!(object["more"], true);
    }
}

#[cfg(test)]
mod file_rule_tests {
    use super::all_file_names_match;

    /// `*.pdf` must catch every copied PDF regardless of case — file systems
    /// are mostly case-insensitive and users type lowercase patterns.
    #[test]
    fn extension_pattern_matches_case_insensitively() {
        let paths = vec!["/tmp/report.pdf".to_string(), "/tmp/Scan.PDF".to_string()];
        assert!(all_file_names_match("*.pdf", &paths));
    }

    /// A mixed selection must not match: the routed prompt was written for
    /// the pattern's kind of file, not for whatever rode along with it.
    #[test]
    fn mixed_selection_does_not_match() {
        let paths = vec!["/tmp/report.pdf".to_string(), "/tmp/notes.txt".to_string()];
        assert!(!all_file_names_match("*.pdf", &paths));
        assert!(!all_file_names_match("*.pdf", &[]));
    }

    /// The pattern matches base names, never the directory part of the path.
    #[test]
    fn matches_the_base_name_not_the_path() {
        let paths = vec!["/pdf/archive/notes.txt".to_string()];
        assert!(!all_file_names_match("*pdf*", &paths));
        assert!(all_file_names_match("notes.*", &paths));
    }
}

#[cfg(test)]
mod folder_tests {
    use super::*;
    use crate::folders::Root;
    use crate::folders::fixtures::{write_folder, write_prompt};
    use crate::library::{prompt_folders, read_through};
    use crate::prompts::read_prompts;

    /// The rules as they were read: each prompt folder, by where it is under
    /// `dir` — its parts with a `/` between them, whatever the system puts
    /// there — with what the app knows the prompts of its rules by.
    fn read<'a>(
        roots: &[RootRead],
        rules: &'a RulesConfig,
        dir: &Path,
    ) -> Vec<(String, Vec<Option<&'a str>>)> {
        prompt_folders(roots)
            .zip(&rules.folders)
            .map(|((_, folder), turn)| {
                let place = folder
                    .dir
                    .strip_prefix(dir)
                    .expect("under the test's folder");
                let parts: Vec<_> = place
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy())
                    .collect();
                let ids = turn.rules.rules.iter().map(|rule| rule.id.as_deref());
                (parts.join("/"), ids.collect())
            })
            .collect()
    }

    fn copied_in(app: &str) -> copycopy::CaptureEvent {
        copycopy::CaptureEvent {
            timestamp_ms: 0,
            app_name: app.to_string(),
            exec_name: String::new(),
            exec_path: String::new(),
            window_title: String::new(),
            url: None,
            window_placement: None,
            process_id: 0,
            content: copycopy::Captured::Text {
                text: "copied".to_string(),
            },
        }
    }

    /// What a copy made in `app` runs, by what the app knows the prompt by
    /// — or why it runs nothing where something was to.
    fn run(
        rules: &RulesConfig,
        prompts: &[Prompt],
        app: &str,
    ) -> Result<Option<String>, &'static str> {
        match resolve_prompt(rules, prompts, &copied_in(app), "text") {
            Resolved::Run(prompt) => Ok(Some(prompt.id.clone())),
            Resolved::Nothing => Ok(None),
            Resolved::Missing => Err("missing"),
            Resolved::Unread => Err("unread"),
        }
    }

    /// A copy is looked at by the rules of your own folder, then by those of
    /// every other prompt folder in their order, then goes to the prompt its
    /// kind runs. A rule names a prompt by its file in its own prompt
    /// folder, `.md` and all, or a pre-installed one by its id — nothing
    /// else, so a rule can run nothing outside its folder: not a prompt of
    /// a prompt folder inside it either, which is another folder. A file's
    /// name without its `.md` is no file's, and neither is a label, nor a
    /// pre-installed prompt's id with `.md` to it. And where the prompt
    /// that was to run is not there, nothing runs.
    #[test]
    fn rules_run_the_prompts_of_their_own_folder() {
        let dir = crate::config::scratch_dir("rules-folders");
        let (own, team) = (dir.join("own"), dir.join("team"));
        write_folder(
            &own,
            r#"[
                { "when": { "app_name": "Mail" }, "prompt": "mine.md" },
                { "when": { "app_name": "Elsewhere" }, "prompt": "mail/reply.md" },
                { "when": { "app_name": "Inside" }, "prompt": "work/reply.md" }
            ]"#,
        );
        write_prompt(&own.join("mine.md"), "Mine");
        write_folder(&own.join("work"), "[]");
        write_prompt(&own.join("work/reply.md"), "Work reply");
        write_folder(
            &team,
            r#"[
                { "when": { "app_name": "Mail" }, "prompt": "mail/reply.md" },
                { "when": { "app_name": "Slack" }, "prompt": "mail/reply.md" },
                { "when": { "app_name": "Notes" }, "prompt": "zencopy-translate" },
                { "when": { "app_name": "Later" }, "prompt": "zencopy-future" },
                { "when": { "app_name": "Ghost" }, "prompt": "gone.md" },
                { "when": { "app_name": "Bare" }, "prompt": "mail/reply" },
                { "when": { "app_name": "Label" }, "prompt": "Reply" },
                { "when": { "app_name": "Dotted" }, "prompt": "zencopy-translate.md" }
            ]"#,
        );
        write_prompt(&team.join("mail/reply.md"), "Reply");
        write_folder(
            &team.join("sales"),
            r#"[{ "when": { "app_name": "CRM" }, "prompt": "pitch.md" }]"#,
        );
        write_prompt(&team.join("sales/pitch.md"), "Pitch");
        let roots = [Root::yours(own), Root::added(team)];
        let reply = roots[1].id_of("mail/reply");
        let pitch = roots[1].id_of("sales/pitch");

        let folders = read_through(&roots);
        let prompts = read_prompts(&folders);
        let rules = read_rules(&folders, &KindChoices::new(), &[]);
        assert_eq!(
            read(&folders, &rules, &dir),
            [
                ("own".to_string(), vec![Some("mine"), None, None]),
                ("own/work".to_string(), vec![]),
                (
                    "team".to_string(),
                    vec![
                        Some(reply.as_str()),
                        Some(reply.as_str()),
                        Some("zencopy-translate"),
                        None,
                        None,
                        None,
                        None,
                        None
                    ]
                ),
                ("team/sales".to_string(), vec![Some(pitch.as_str())]),
            ],
            "a rule's prompt is in its own prompt folder, or pre-installed"
        );
        assert_eq!(
            run(&rules, &prompts, "Mail"),
            Ok(Some("mine".to_string())),
            "yours first"
        );
        assert_eq!(run(&rules, &prompts, "Slack"), Ok(Some(reply.clone())));
        assert_eq!(run(&rules, &prompts, "CRM"), Ok(Some(pitch.clone())));
        assert_eq!(
            run(&rules, &prompts, "Notes"),
            Ok(Some("zencopy-translate".to_string()))
        );
        assert_eq!(
            run(&rules, &prompts, "Anything"),
            Ok(Some("zencopy-summarize".to_string())),
            "no rule matches: the prompt this kind of copy runs"
        );
        for missing in [
            "Later",
            "Ghost",
            "Elsewhere",
            "Inside",
            "Bare",
            "Label",
            "Dotted",
        ] {
            assert_eq!(
                run(&rules, &prompts, missing),
                Err("missing"),
                "{missing}: the prompt that was to run is not there, and nothing runs in its place"
            );
        }

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// Where the rules of two folders match the same copy, the folder that
    /// comes first in the list runs its prompt — whatever the names.
    #[test]
    fn folders_rules_go_by_the_order_of_the_list() {
        let dir = crate::config::scratch_dir("rules-order");
        for order in [["Zeta", "Alpha"], ["Alpha", "Zeta"]] {
            let roots = order.map(|name| Root::added(dir.join(name)));
            for root in &roots {
                write_folder(
                    &root.path,
                    r#"[{ "when": { "app_name": "Mail" }, "prompt": "reply.md" }]"#,
                );
                write_prompt(&root.path.join("reply.md"), "Reply");
            }
            let folders = read_through(&roots);
            let rules = read_rules(&folders, &KindChoices::new(), &[]);
            let read: Vec<String> = read(&folders, &rules, &dir)
                .into_iter()
                .map(|read| read.0)
                .collect();
            assert_eq!(read, order);
            assert_eq!(
                run(&rules, &read_prompts(&folders), "Mail"),
                Ok(Some(roots[0].id_of("reply")))
            );
        }

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// A copy that comes to a prompt folder of whose rules nothing is known
    /// — a folder that is not there right now, a `zencopy.json` not read
    /// yet — runs nothing, since one of those rules might have been its: a
    /// rule that matched before stands, and nothing after is asked, not the
    /// prompt of the copy's kind either. A folder that is there and no
    /// prompt folder has no rules to wait for.
    #[test]
    fn a_copy_stops_at_a_folder_whose_rules_are_not_read() {
        let dir = crate::config::scratch_dir("rules-unread");
        let (own, team, late) = (dir.join("own"), dir.join("team"), dir.join("late"));
        write_folder(
            &own,
            r#"[{ "when": { "app_name": "Mail" }, "prompt": "mine.md" }]"#,
        );
        write_prompt(&own.join("mine.md"), "Mine");
        write_folder(
            &late,
            r#"[{ "when": { "app_name": "Slack" }, "prompt": "reply.md" }]"#,
        );
        write_prompt(&late.join("reply.md"), "Reply");
        std::fs::create_dir_all(dir.join("plain")).expect("mkdir");
        let roots = [
            Root::yours(own),
            Root::added(dir.join("plain")),
            Root::added(team.clone()),
            Root::added(late),
        ];
        let reply = roots[3].id_of("reply");
        let ran = |folders: &[RootRead]| {
            let prompts = read_prompts(folders);
            let rules = read_rules(folders, &KindChoices::new(), &[]);
            ["Mail", "Slack", "Anything"].map(|app| run(&rules, &prompts, app))
        };
        let all = [
            Ok(Some("mine".to_string())),
            Ok(Some(reply)),
            Ok(Some("zencopy-summarize".to_string())),
        ];
        let stopped = [all[0].clone(), Err("unread"), Err("unread")];

        assert_eq!(
            ran(&read_through(&roots)),
            stopped,
            "the folder is not there"
        );
        write_folder(&team, "[]");
        let mut folders = read_through(&roots);
        assert_eq!(ran(&folders), all, "it is there, and read");
        // The library's own tests say when nothing is known of a folder's
        // rules; here is what a copy makes of it.
        folders[2].folders[0].rules_unread = true;
        assert_eq!(ran(&folders), stopped, "its rules are not read yet");

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// The prompt a kind of copy runs is its default, unless the settings
    /// say another — or none, which is not the same as a prompt that is not
    /// there. What the settings say of no kind there is says nothing.
    #[test]
    fn a_kind_runs_what_you_chose_for_it() {
        let prompts = [
            Prompt::of_yours("zencopy-summarize"),
            Prompt::of_yours("mine"),
        ];
        let rules = |choices: serde_json::Value| read_rules(&[], &choices_from(Some(choices)), &[]);

        let default = rules(serde_json::json!({}));
        assert_eq!(default.by_kind, *DEFAULT_BY_KIND);
        assert_eq!(
            run(&default, &prompts, "Any"),
            Ok(Some("zencopy-summarize".to_string()))
        );
        let chosen = rules(serde_json::json!({ "text": "mine", "image": 7, "sound": "mine" }));
        assert_eq!(run(&chosen, &prompts, "Any"), Ok(Some("mine".to_string())));
        assert_eq!(chosen.by_kind.get("image"), DEFAULT_BY_KIND.get("image"));
        assert_eq!(chosen.by_kind.len(), DEFAULT_BY_KIND.len());
        let none = rules(serde_json::json!({ "text": null }));
        assert_eq!(run(&none, &prompts, "Any"), Ok(None));
        let gone = rules(serde_json::json!({ "text": "deleted" }));
        assert_eq!(run(&gone, &prompts, "Any"), Err("missing"));
    }

    /// A rule you turned off is looked at by no copy — that very rule, of
    /// that very folder, as its file has it: one that says anything else is
    /// another rule, and on. What the settings hold that is no rule is
    /// passed over.
    #[test]
    fn a_rule_that_is_off_is_looked_at_by_no_copy() {
        let dir = crate::config::scratch_dir("rules-off");
        let (own, team) = (dir.join("own"), dir.join("team"));
        let rule = r#"{ "when": { "app_name": "Mail" }, "prompt": "reply.md" }"#;
        for folder in [&own, &team] {
            write_folder(folder, &format!("[{rule}]"));
            write_prompt(&folder.join("reply.md"), "Reply");
        }
        let roots = [Root::yours(own.clone()), Root::added(team.clone())];
        let theirs = roots[1].id_of("reply");
        let folders = read_through(&roots);
        let prompts = read_prompts(&folders);
        let off = |folder: &Path, app: &str| {
            serde_json::json!({
                "folder": folder, "when": { "app_name": app }, "prompt": "reply.md"
            })
        };
        let run_with = |off: serde_json::Value| {
            let rules = read_rules(&folders, &KindChoices::new(), &off_from(Some(off)));
            let ruled = rules.folders.iter().flat_map(|turn| &turn.rules.rules);
            let on: Vec<bool> = ruled.map(|rule| rule.on).collect();
            (on, run(&rules, &prompts, "Mail"))
        };

        assert_eq!(
            run_with(serde_json::json!([])),
            (vec![true, true], Ok(Some("reply".to_string())))
        );
        assert_eq!(
            run_with(serde_json::json!([off(&own, "Mail")])),
            (vec![false, true], Ok(Some(theirs.clone()))),
            "the next rule that matches decides"
        );
        assert_eq!(
            run_with(serde_json::json!([off(&own, "Mail"), off(&team, "Mail")])),
            (
                vec![false, false],
                Ok(Some("zencopy-summarize".to_string()))
            ),
            "and where none is left, the kind's prompt"
        );
        assert_eq!(
            run_with(serde_json::json!([off(&own, "Slack"), "junk", { "folder": 7 }])),
            (vec![true, true], Ok(Some("reply".to_string()))),
            "a rule that says anything else is another rule"
        );

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// What cannot do what it says is counted: a rule that is on, a kind of
    /// copy and a quick slot whose prompt is not there, a zencopy.json that
    /// does not read, and an added folder that is no prompt folder. A rule
    /// that is off asks for nothing.
    #[test]
    fn what_cannot_do_what_it_says_is_counted() {
        let dir = crate::config::scratch_dir("rules-problems");
        let (own, team, plain) = (dir.join("own"), dir.join("team"), dir.join("plain"));
        write_folder(
            &own,
            r#"[
                { "when": { "app_name": "Mail" }, "prompt": "mine.md" },
                { "when": { "app_name": "Slack" }, "prompt": "gone.md" },
                { "when": { "app_name": "Notes" }, "prompt": "gone too.md" }
            ]"#,
        );
        write_prompt(&own.join("mine.md"), "Mine");
        std::fs::create_dir_all(&team).expect("mkdir");
        std::fs::write(folder_file(&team), "{ not json").expect("write");
        std::fs::create_dir_all(&plain).expect("mkdir");
        let roots = [
            Root::yours(own.clone()),
            Root::added(team),
            Root::added(plain),
        ];
        let folders = read_through(&roots);
        let prompts = read_prompts(&folders);
        let count = |choices: serde_json::Value, off: serde_json::Value, slots: &[&str]| {
            let rules = read_rules(&folders, &choices_from(Some(choices)), &off_from(Some(off)));
            let slots: Vec<String> = slots.iter().map(|slot| (*slot).to_string()).collect();
            count_problems(&folders, &rules, &prompts, &slots)
        };

        assert_eq!(
            count(serde_json::json!({}), serde_json::json!([]), &["mine"]),
            4,
            "two rules, the file that does not read, the folder that is none"
        );
        assert_eq!(
            count(
                serde_json::json!({ "text": "deleted", "image": null }),
                serde_json::json!([
                    { "folder": own, "when": { "app_name": "Slack" }, "prompt": "gone.md" }
                ]),
                &["mine", "elsewhere"],
            ),
            5,
            "a rule fewer, a kind and a slot more"
        );
        let nothing = read_rules(&[], &KindChoices::new(), &[]);
        assert_eq!(count_problems(&[], &nothing, &prompts, &[]), 0);

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// The copied text is counted for a rule that asks how long it is, and
    /// not for one that does not.
    #[test]
    fn the_copied_text_is_counted_only_for_a_rule_that_asks() {
        let rule = |when: serde_json::Value| {
            Rule::deserialize(&serde_json::json!({ "when": when, "prompt": "mine" }))
                .expect("a rule")
        };
        let counted = std::cell::Cell::new(0);
        let chars = || {
            counted.set(counted.get() + 1);
            6
        };
        let event = copied_in("Mail");
        assert!(when_matches(
            &rule(serde_json::json!({ "app_name": "Mail" })).when,
            &event,
            "text",
            &chars
        ));
        assert_eq!(counted.get(), 0);
        assert!(when_matches(
            &rule(serde_json::json!({ "min_chars": 6, "max_chars": 6 })).when,
            &event,
            "text",
            &chars
        ));
        assert!(!when_matches(
            &rule(serde_json::json!({ "min_chars": 7 })).when,
            &event,
            "text",
            &chars
        ));
        assert!(!when_matches(
            &rule(serde_json::json!({ "max_chars": 5 })).when,
            &event,
            "text",
            &chars
        ));
    }
}
