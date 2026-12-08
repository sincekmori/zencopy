//! Rules: which prompt handles a capture — the flat kind map, the
//! override rules (yours, then those of the folders you added), and the
//! commands the settings rules section calls.

use crate::capture::capture_text;
use crate::config::write_file;
use crate::folders::{Folder, folders, own_folder};
use crate::prompts::{Prompt, is_reserved_id};
use crate::warn_once;
use serde::Deserialize;
use std::collections::HashMap;

/// A rules override's `when` condition. Every present field must match (AND).
/// String fields support `*` wildcards and match case-sensitively — except
/// `file_name`, which matches case-insensitively (file systems mostly do, and
/// `*.pdf` should catch `Scan.PDF`). Field names mirror the template variables
/// (e.g. `app_name`). Serialized for the settings UI and back into
/// rules.json, so absent fields must stay absent.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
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

/// A higher-priority rules rule: if `when` matches the capture, use `prompt`.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Override {
    when: WhenCondition,
    prompt: String,
}

/// The rules a folder you added brings: its `overrides`, each one's prompt
/// by its full id.
#[derive(Clone, serde::Serialize)]
pub(crate) struct SharedRules {
    folder: String,
    overrides: Vec<Override>,
}

/// Rules: a flat `kind` → prompt map (the intuitive base) plus an optional,
/// higher-priority `overrides` list, evaluated first (first match wins) —
/// yours, then each added folder's, the folders in the order of their list in
/// the settings window. The kind map is yours alone: a folder
/// you add can say when its prompts run, never what runs otherwise.
/// Serialized as it stands for the settings UI (`get_rules_ui`): the kind map
/// and your overrides to edit, the added folders' to read.
#[derive(Clone, serde::Serialize)]
pub(crate) struct RulesConfig {
    by_kind: HashMap<String, String>,
    overrides: Vec<Override>,
    shared: Vec<SharedRules>,
}

/// A folder's rules.json as a JSON object: `Ok(None)` when there is no file
/// (or an empty one), `Err` with what is wrong with it when there is one
/// that cannot be read as an object — a hand-edited file with a stray comma,
/// say. A UTF-8 byte-order mark, which some editors put first, is not part
/// of the JSON.
fn read_rules_object(
    path: &std::path::Path,
) -> Result<Option<serde_json::Map<String, serde_json::Value>>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot be read ({error})")),
    };
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Ok(None);
    }
    parse_rules_object(text).map(Some)
}

fn parse_rules_object(text: &str) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    match serde_json::from_str(text) {
        Ok(serde_json::Value::Object(object)) => Ok(object),
        Ok(_) => Err("is not a JSON object".to_string()),
        Err(error) => Err(format!("is not valid JSON ({error})")),
    }
}

/// The rules a rules object holds — its kind map (top-level `kind: prompt`)
/// and its `overrides` — with each prompt under the id `full_id` makes of the
/// name the file gives it. An override that is not a valid rule is dropped
/// alone; the rest of the list stands. `file` is what a trace calls the file.
fn rules_of(
    object: &serde_json::Map<String, serde_json::Value>,
    file: &str,
    full_id: impl Fn(&str) -> String,
) -> (HashMap<String, String>, Vec<Override>) {
    // A rule naming a kind that doesn't exist (a typo, or a leftover from a
    // removed kind) can never fire — silent config decay deserves a trace.
    let known = |kind: &str| {
        if !RULE_KINDS.contains(&kind) {
            warn_once(format!(
                "{file}: \"{kind}\" is no kind of copy, never matched"
            ));
        }
    };
    let mut by_kind = HashMap::new();
    let mut overrides = Vec::new();
    for (key, value) in object {
        if key != "overrides" {
            if let Some(prompt) = value.as_str() {
                known(key);
                by_kind.insert(key.clone(), full_id(prompt));
            }
            continue;
        }
        let Some(entries) = value.as_array() else {
            warn_once(format!("{file}: \"overrides\" is not a list, ignored"));
            continue;
        };
        for (index, entry) in entries.iter().enumerate() {
            match Override::deserialize(entry) {
                Ok(rule) => {
                    if let Some(kind) = &rule.when.kind {
                        known(kind);
                    }
                    overrides.push(Override {
                        prompt: full_id(&rule.prompt),
                        ..rule
                    });
                }
                Err(error) => warn_once(format!(
                    "{file}: override {} is not a valid rule ({error}), ignored",
                    index + 1
                )),
            }
        }
    }
    (by_kind, overrides)
}

/// What a folder's rules.json says, or `None` when the folder has none — no
/// file, or one that does not read as rules, which leaves a trace. A rule
/// names a prompt the way its folder knows it (`Folder::id_of`), or a
/// pre-installed one by its reserved name, which means the same in every
/// folder; so a rules.json reads the same wherever its folder is added and
/// under whatever name, and here each name becomes the prompt's full id.
fn folder_rules(folder: &Folder) -> Option<(HashMap<String, String>, Vec<Override>)> {
    let path = folder.rules_path();
    let file = path.display().to_string();
    let object = read_rules_object(&path).unwrap_or_else(|reason| {
        warn_once(format!("{file} {reason}, not read"));
        None
    })?;
    Some(rules_of(&object, &file, |name| {
        if is_reserved_id(name) {
            name.to_string()
        } else {
            folder.id_of(name)
        }
    }))
}

/// The default rules: the rules.json beside the pre-installed prompts.
const DEFAULT_RULES: &str = include_str!("../prompts/rules.json");

/// The embedded default rules, parsed once — it is a compile-time constant.
pub(crate) static DEFAULT_ROUTING: std::sync::LazyLock<RulesConfig> =
    std::sync::LazyLock::new(|| {
        let object = parse_rules_object(DEFAULT_RULES).unwrap_or_default();
        let (by_kind, overrides) = rules_of(&object, "the default rules", str::to_string);
        RulesConfig {
            by_kind,
            overrides,
            shared: Vec::new(),
        }
    });

/// The rules, read now (see `read_rules`).
pub(crate) fn load_rules(handle: &tauri::AppHandle) -> RulesConfig {
    read_rules(&folders(handle))
}

/// The rules of the folders. Yours stand in for the embedded default, whole,
/// if your folder has a rules.json that reads as one — a missing or broken
/// file can't disable rules, the default stands. An added folder brings its
/// overrides and nothing else: what its file says of the capture kinds is not
/// read, since which prompt runs when no rule matches is each user's to
/// choose.
pub(crate) fn read_rules(folders: &[Folder]) -> RulesConfig {
    let mut rules = DEFAULT_ROUTING.clone();
    for folder in folders {
        let Some((by_kind, overrides)) = folder_rules(folder) else {
            continue;
        };
        match folder.name() {
            None => {
                rules.by_kind = by_kind;
                rules.overrides = overrides;
            }
            Some(name) if !overrides.is_empty() => rules.shared.push(SharedRules {
                folder: name.to_string(),
                overrides,
            }),
            Some(_) => {}
        }
    }
    rules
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

/// Whether an override's `when` matches the capture (all present fields, AND).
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

/// Resolve which prompt handles a capture of `kind`: a matching override
/// (first wins — yours, then each added folder's) takes priority over the 1:1
/// kind map. A rule whose prompt is not there is passed over, and a kind
/// whose prompt is not there runs the pre-installed default: a prompt of an
/// added folder comes and goes with the folder — its drive, its owner's
/// edits — and a copy must not dead-end on that.
pub(crate) fn resolve_prompt<'a>(
    rules: &RulesConfig,
    prompts: &'a [Prompt],
    event: &copycopy::CaptureEvent,
    kind: &str,
) -> Option<&'a Prompt> {
    let find = |id: &str| prompts.iter().find(|prompt| prompt.id == id);
    // Counted once at most, however many rules ask: a copy can be long.
    let length = std::cell::OnceCell::new();
    let chars = || *length.get_or_init(|| capture_text(event).chars().count());
    let shared = rules.shared.iter().flat_map(|folder| &folder.overrides);
    for rule in rules.overrides.iter().chain(shared) {
        if when_matches(&rule.when, event, kind, &chars)
            && let Some(prompt) = find(&rule.prompt)
        {
            return Some(prompt);
        }
    }
    let id = rules.by_kind.get(kind)?;
    find(id).or_else(|| {
        warn_once(format!(
            "rules: '{kind}' names the prompt '{id}', which is not there; running the default"
        ));
        find(DEFAULT_ROUTING.by_kind.get(kind)?)
    })
}

/// Remove every reference to `id` from a rules JSON object, for a prompt
/// deleted in the settings window: kind mappings that pointed at it return
/// to the embedded default, and override rules that ran it are dropped — so
/// the lists there are not left with rows for nothing. The defaults only
/// name built-ins — which cannot be deleted — so this never reintroduces a
/// dangling id.
pub(crate) fn purge_prompt_from_rules_object(
    object: &mut serde_json::Map<String, serde_json::Value>,
    id: &str,
) {
    let stale: Vec<String> = object
        .iter()
        .filter(|(key, value)| *key != "overrides" && value.as_str() == Some(id))
        .map(|(key, _)| key.clone())
        .collect();
    for kind in stale {
        match DEFAULT_ROUTING.by_kind.get(&kind) {
            Some(fallback) => {
                object.insert(kind, serde_json::json!(fallback));
            }
            None => {
                object.remove(&kind);
            }
        }
    }
    if let Some(rules) = object.get_mut("overrides").and_then(|v| v.as_array_mut()) {
        rules.retain(|rule| rule.get("prompt").and_then(|v| v.as_str()) != Some(id));
    }
}

/// The capture kinds there are (mirrors `SourcePreview::kind`).
pub(crate) const RULE_KINDS: [&str; 3] = ["text", "image", "files"];

/// Read-modify-write your rules.json — the one in your own prompt folder —
/// as a JSON object (seeded from the embedded default when none exists).
/// Everything the mutation doesn't touch is preserved verbatim — and a file
/// that cannot be read as an object is left alone, the edit refused: writing
/// over it would throw away what its author wrote.
pub(crate) fn edit_rules_json(
    app: &tauri::AppHandle,
    mutate: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>),
) -> Result<(), String> {
    let path = own_folder(app)?.rules_path();
    let read = read_rules_object(&path).map_err(|reason| format!("rules.json {reason}"))?;
    let mut object = match read {
        Some(object) => object,
        None => parse_rules_object(DEFAULT_RULES)?,
    };
    mutate(&mut object);
    let text = serde_json::to_string_pretty(&object).map_err(|e| e.to_string())?;
    write_file(&path, &text)
}

/// Route captures of `kind` to prompt `id` (`None` clears the mapping) — the
/// settings window's rules section.
#[tauri::command]
pub(crate) fn set_kind_prompt(
    app: tauri::AppHandle,
    kind: String,
    id: Option<String>,
) -> Result<(), String> {
    if !RULE_KINDS.contains(&kind.as_str()) {
        return Err(format!("unknown capture kind: {kind:?}"));
    }
    edit_rules_json(&app, |object| match &id {
        Some(id) => {
            object.insert(kind.clone(), serde_json::json!(id));
        }
        None => {
            object.remove(&kind);
        }
    })?;
    match id {
        Some(id) => log::info!("rules: '{kind}' now routes to prompt '{id}'"),
        None => log::info!("rules: '{kind}' now has no prompt"),
    }
    Ok(())
}

/// Replace the overrides list in your rules.json — the settings window's
/// rule editor. The flat kind → prompt map is preserved; the list order is
/// the priority (first match wins).
#[tauri::command]
pub(crate) fn set_overrides(app: tauri::AppHandle, overrides: Vec<Override>) -> Result<(), String> {
    let count = overrides.len();
    let value = serde_json::to_value(&overrides).map_err(|e| e.to_string())?;
    edit_rules_json(&app, |object| {
        object.insert("overrides".to_string(), value);
    })?;
    log::info!("rules: {count} override rule(s) saved");
    Ok(())
}

/// The effective rules as shown in the settings UI: the flat kind → prompt
/// map, your ordered overrides list, and — to read, not to edit — the
/// overrides each added folder brings, in the order they are looked at.
/// `(async)`, like every command that reads the folders: one on a drive slow
/// to answer must not hold up the main thread.
#[tauri::command(async)]
pub(crate) fn get_rules_ui(app: tauri::AppHandle) -> RulesConfig {
    load_rules(&app)
}

#[cfg(test)]
mod parse_tests {
    use super::{parse_rules_object, read_rules_object, rules_of};

    /// One bad override must not take the others — or the kind map — with it.
    #[test]
    fn a_bad_override_is_dropped_alone() {
        let object = parse_rules_object(
            r#"{
                "text": "zencopy-translate",
                "overrides": [
                    { "when": { "app_name": "Slack" }, "prompt": "a" },
                    { "when": { "min_chars": "200" }, "prompt": "b" },
                    { "when": { "file_name": "*.pdf" }, "prompt": "c" }
                ]
            }"#,
        )
        .expect("valid JSON");
        let (by_kind, overrides) = rules_of(&object, "a test", str::to_string);
        assert_eq!(
            by_kind.get("text").map(String::as_str),
            Some("zencopy-translate")
        );
        let kept: Vec<&str> = overrides.iter().map(|rule| rule.prompt.as_str()).collect();
        assert_eq!(kept, ["a", "c"]);
    }

    /// What `edit_rules_json` refuses to write over: a file that is there but
    /// is not a JSON object. A missing or empty one is simply no rules yet,
    /// and a byte-order mark is not a reason to refuse.
    #[test]
    fn a_file_that_cannot_be_read_as_an_object_is_an_error() {
        let dir = crate::config::scratch_dir("rules");
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("rules.json");

        assert_eq!(read_rules_object(&path), Ok(None));
        std::fs::write(&path, "  \n").expect("write");
        assert_eq!(read_rules_object(&path), Ok(None));

        std::fs::write(&path, r#"{ "text": "a", }"#).expect("write");
        assert!(read_rules_object(&path).is_err());
        std::fs::write(&path, r#"["text"]"#).expect("write");
        assert!(read_rules_object(&path).is_err());

        std::fs::write(&path, "\u{feff}{ \"text\": \"a\" }").expect("write");
        let object = read_rules_object(&path)
            .expect("readable")
            .expect("present");
        assert_eq!(object.get("text").and_then(|v| v.as_str()), Some("a"));

        std::fs::remove_dir_all(&dir).expect("cleanup");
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

    fn copied_in(app: &str) -> copycopy::CaptureEvent {
        copycopy::CaptureEvent {
            timestamp_ms: 0,
            app_name: app.to_string(),
            exec_name: String::new(),
            exec_path: String::new(),
            window_title: String::new(),
            url: None,
            process_id: 0,
            content: copycopy::Captured::Text {
                text: "copied".to_string(),
            },
        }
    }

    /// A copy is looked at by your rules first, then by each added folder's,
    /// then by your kind map. Every rules.json is read the same way: a rule
    /// names a prompt by its path in the folder the file is in, or a
    /// pre-installed one by its reserved name; only an added folder's word on
    /// the kinds is not read. And a prompt that is not there never leaves a
    /// copy with nothing to run.
    #[test]
    fn an_added_folders_rules_come_after_yours() {
        let dir = crate::config::scratch_dir("rules-folders");
        let folders = [
            Folder::yours(dir.join("own")),
            Folder::added("Team", dir.join("team")),
        ];
        for folder in &folders {
            std::fs::create_dir_all(&folder.root).expect("mkdir");
        }
        std::fs::write(
            folders[1].rules_path(),
            r#"{
                "text": "mail/reply",
                "overrides": [
                    { "when": { "app_name": "Mail" }, "prompt": "mail/reply" },
                    { "when": { "app_name": "Slack" }, "prompt": "mail/reply" },
                    { "when": { "app_name": "Notes" }, "prompt": "zencopy-translate" },
                    { "when": { "app_name": "Later" }, "prompt": "zencopy-future" },
                    { "when": { "app_name": "Ghost" }, "prompt": "gone" }
                ]
            }"#,
        )
        .expect("write");
        let prompts: Vec<Prompt> = [
            "zencopy-summarize",
            "zencopy-translate",
            "mine",
            "Team/mail/reply",
        ]
        .into_iter()
        .map(Prompt::of_yours)
        .collect();
        let run = |rules: &RulesConfig, app: &str| {
            resolve_prompt(rules, &prompts, &copied_in(app), "text").map(|prompt| prompt.id.clone())
        };

        // Without a rules.json of yours, the default kind map stands and the
        // folder's rules are read all the same.
        let rules = read_rules(&folders);
        let brought: Vec<&str> = rules.shared[0]
            .overrides
            .iter()
            .map(|rule| rule.prompt.as_str())
            .collect();
        assert_eq!(rules.shared[0].folder, "Team");
        assert_eq!(
            brought,
            [
                "Team/mail/reply",
                "Team/mail/reply",
                "zencopy-translate",
                "zencopy-future",
                "Team/gone"
            ],
            "a reserved name is a pre-installed prompt's in every folder, this version's or a later one's"
        );
        assert_eq!(run(&rules, "Mail").as_deref(), Some("Team/mail/reply"));
        assert_eq!(run(&rules, "Notes").as_deref(), Some("zencopy-translate"));
        for gone in ["Later", "Ghost"] {
            assert_eq!(
                run(&rules, gone).as_deref(),
                Some("zencopy-summarize"),
                "a rule whose prompt is not there is passed over, and the folder's own kind map is not read"
            );
        }

        std::fs::write(
            folders[0].rules_path(),
            r#"{
                "text": "Team/default",
                "overrides": [{ "when": { "app_name": "Mail" }, "prompt": "mine" }]
            }"#,
        )
        .expect("write");
        let rules = read_rules(&folders);
        assert_eq!(run(&rules, "Mail").as_deref(), Some("mine"), "yours first");
        assert_eq!(run(&rules, "Slack").as_deref(), Some("Team/mail/reply"));
        assert_eq!(
            run(&rules, "Elsewhere").as_deref(),
            Some("zencopy-summarize"),
            "a kind whose prompt is not there runs the pre-installed default"
        );

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// Where the rules of two added folders match the same copy, the folder
    /// that comes first in the list runs its prompt — whatever the names.
    #[test]
    fn added_folders_rules_go_by_the_order_of_the_list() {
        let dir = crate::config::scratch_dir("rules-order");
        let prompts: Vec<Prompt> = ["zencopy-summarize", "Zeta/reply", "Alpha/reply"]
            .into_iter()
            .map(Prompt::of_yours)
            .collect();
        for order in [["Zeta", "Alpha"], ["Alpha", "Zeta"]] {
            let folders = order.map(|name| Folder::added(name, dir.join(name)));
            for folder in &folders {
                std::fs::create_dir_all(&folder.root).expect("mkdir");
                std::fs::write(
                    folder.rules_path(),
                    r#"{ "overrides": [{ "when": { "app_name": "Mail" }, "prompt": "reply" }] }"#,
                )
                .expect("write");
            }
            let rules = read_rules(&folders);
            let read: Vec<&str> = rules
                .shared
                .iter()
                .map(|shared| shared.folder.as_str())
                .collect();
            assert_eq!(read, order);
            let run = resolve_prompt(&rules, &prompts, &copied_in("Mail"), "text");
            assert_eq!(
                run.map(|prompt| prompt.id.clone()),
                Some(format!("{}/reply", order[0]))
            );
        }

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// The copied text is counted for a rule that asks how long it is, and
    /// not for one that does not.
    #[test]
    fn the_copied_text_is_counted_only_for_a_rule_that_asks() {
        let rule = |when: serde_json::Value| {
            Override::deserialize(&serde_json::json!({ "when": when, "prompt": "mine" }))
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
