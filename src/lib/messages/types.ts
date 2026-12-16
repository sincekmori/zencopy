// The i18n contract. Every locale file is annotated `: Messages`, so the
// compiler forces each one to provide exactly these keys — a missing or extra
// key in any language is a build error, not a runtime surprise.

export interface Messages {
  /** Genuinely universal words, identical in every context they appear in.
   *  Everything context-specific stays in its own section — a word whose
   *  translation could depend on what it refers to must not live here. */
  common: {
    save: string;
    saved: string;
    cancel: string;
  };
  settings: {
    title: string;
    tagline: (keys: string) => string;
    tabGeneral: string;
    position: string;
    positionHint: string;
    cornerTopLeft: string;
    cornerTopRight: string;
    cornerBottomLeft: string;
    cornerBottomRight: string;
    theme: string;
    language: string;
    /** Whole-interface scale (applied as webview zoom). Own keys, not the
     *  shared option* pool: these adjectives inflect to agree with "size" in
     *  several locales, so they must not be reused for another control. */
    textSize: string;
    textSizeSmall: string;
    textSizeStandard: string;
    textSizeLarge: string;
    startup: string;
    startupHint: string;
    confirmSend: string;
    confirmSendHint: string;
    /** Visible label: "Show template variables" (the key name is frozen to
     *  the persisted `devMode` store key in settings.ts — translate the
     *  label's meaning, not the key). */
    devMode: string;
    devModeHint: string;
    /** Usage statistics: a local JSONL of prompt invocations (ids, kinds,
     *  timestamps — never content). Toggle default is ON. */
    stats: string;
    statsHint: string;
    /** Quiet small-print links under the toggle. */
    statsOpen: string;
    statsReset: string;
    /** The reset dialog's question (its title and action reuse statsReset). */
    statsResetConfirm: string;
    /** Transient confirmation after the file was deleted. */
    statsResetDone: string;
    /** Turning statistics OFF asks first: the record is local-only and purely
     *  the user's own, so the dialog's job is "you don't have to". */
    statsOffTitle: string;
    statsOffBody: string;
    statsOffConfirm: string;
    /** Quiet link that saves the cost summary (the raw ledger aggregated
     *  into all-time month × model USD totals) — named for the content, not
     *  the CSV format the save dialog reveals anyway. */
    costsExport: string;
    /** Shown when there are no recorded runs to export yet. */
    costsEmpty: string;
    /** Export refusal naming the provider:model addresses whose cost could
     *  not be computed; the clickable literal file name is appended by the
     *  component, so the sentence ends mid-air on a colon. */
    costsError: (models: string) => string;
    /** Toggle: show this month's estimated cost live in the popup header. */
    popupCost: string;
    popupCostHint: string;
    /** The monthly cap input (USD); empty means no cap. */
    costLimit: string;
    costLimitHint: string;
    /** The always-visible footnote under the cost controls: every number is
     *  an estimate — the provider's billing page has the exact figures. */
    costsApproxHint: string;
    /** "About you": one free-form multiline self-description, added to every
     *  prompt run so results fit the person asking. The placeholders are
     *  example personas the field rotates through; Tab inserts the one
     *  currently shown. */
    userContext: string;
    userContextHint: string;
    userContextPlaceholders: string[];
    userContextClear: string;
    /** Confirmation after the clear button wiped the stored value. */
    userContextCleared: string;
    quickTitle: string;
    quickHint: string;
    resetTitle: string;
    resetHint: string;
    resetButton: string;
    resetWarning: string;
    resetConfirm: string;
    optionSystem: string;
    optionLight: string;
    optionDark: string;
  };
  popup: {
    placeholder: string;
    devVars: string;
    noPrompt: string;
    /** In place of a result: the prompt that was to run on this capture is
     *  not there — its folder is off the list, or its file was moved — and
     *  nothing runs in its place; the user picks one by hand. */
    promptMissing: string;
    /** In place of a result: no rule matched before the capture came to a
     *  prompt folder whose rules have not been read — the folder is still
     *  being read, or is out of reach right now — and nothing runs, since
     *  one of those rules might have been the capture's; the user picks a
     *  prompt by hand. */
    rulesUnread: string;
    rulesDocs: string;
    confirmSend: string;
    send: string;
    dontAskAgain: string;
    attachmentTooLarge: (mb: number) => string;
    unsupportedFile: (name: string) => string;
    fileUnreadable: (name: string) => string;
    switchPrompt: string;
    choosePrompt: string;
    failed: (reason: string) => string;
    timedOut: string;
    emptyResult: string;
    stop: string;
    retry: string;
    /** Placeholder of the field that continues the thread under a result. */
    followUp: string;
    /** Placeholder of that same field when it is Custom's opening request —
     *  the prompt that runs nothing until the user types what they want,
     *  a question about the copy or a task to do with it. */
    custom: string;
    copy: string;
    copied: string;
    close: string;
    /** Refusal shown instead of a run when the monthly cap is reached;
     *  receives the formatted cap (e.g. "$5.00"). */
    costLimitReached: (limit: string) => string;
    /** Tooltip on the header's live month-cost readout. */
    monthCost: string;
    openSettings: string;
    /** The settings button's name while something in the settings cannot
     *  do what it says (a rule, a kind of copy or a quick slot whose prompt
     *  is not there, a folder that does not read): it opens the settings
     *  where the trouble is said. */
    problems: string;
    /** Whisper-level footer line while an update is pending ("update
     *  available" phrasing, not restart mechanics); clicking opens About. */
    updateHint: (version: string) => string;
  };
  source: {
    /** Eyebrow over the copied content, so it reads as the input, not output. */
    inputLabel: string;
    imageAlt: string;
    cannotPreview: string;
  };
  markdown: {
    /** Confirmation shown before a clicked link in model output goes to the
     *  browser; the real URL is displayed alongside, since the link text can
     *  lie about the destination. */
    openLink: string;
    open: string;
    /** A drawn Mermaid diagram, as a screen reader names the picture. */
    diagram: string;
    /** What a press on a diagram does — it then fills the screen — and the
     *  button that takes it back into the popup. */
    fullScreen: string;
    exitFullScreen: string;
    /** The buttons that save a diagram shown so; the argument is the format,
     *  "PNG" or "SVG". */
    saveAs: (format: string) => string;
  };
  about: {
    tagline: string;
    /** The update button before the download finished (rare: a failed or
     *  still-running background download) — clicking downloads and installs.
     *  Say "restart the app" explicitly: a bare "restart" reads as the OS. */
    update: (version: string) => string;
    /** The update button once the new version is already downloaded —
     *  restarting the app is all that is left to do. */
    updateRestart: (version: string) => string;
    updating: string;
    /** The manual check button (idle, and retry after a failed check). */
    checkUpdates: string;
    /** Status row while a check is in flight. */
    checkingUpdates: string;
    /** The answer when a check finds nothing newer. */
    upToDate: string;
    /** A check that errored (offline, no release yet) — shown above retry. */
    updateCheckFailed: string;
    /** Footer link to the site's support page. */
    support: string;
    privacy: string;
    terms: string;
    /** Footer link that opens the log folder — support asks users to click
     *  this and send the newest file when something unexpected happened. */
    logs: string;
  };
  welcome: {
    title: string;
    /** Primary CTA — starts with the entered key; disabled while empty. */
    start: string;
    keyLabel: string;
    keyHint: string;
    /** Secondary CTA — skips the key and opens the full provider settings. */
    otherSetup: string;
  };
  trigger: {
    /** Linux, GNOME Wayland: the trigger extension is installed but GNOME only
     *  loads extensions at login — one logout/login, then relaunch. */
    awaitingLogin: string;
    /** Linux: a Wayland compositor with no capture path (not GNOME). */
    unsupportedSession: string;
    /** The trigger listener failed to start; details are in the log. */
    failed: string;
    /** macOS: the listener could not start because Input Monitoring is not
     *  granted — promptable guidance, shown instead of `failed` (see
     *  TriggerNotice). */
    macosPermissions: string;
  };
  prompts: {
    /** Localized display labels for pre-installed prompts, keyed by prompt id.
     *  The ids live in Rust (DEFAULT_PROMPTS), so this is an open map rather
     *  than fixed keys; a missing id falls back to the prompt's own (English)
     *  label from its .md file. The widest label across all locales sets the
     *  popup's home width (POPUP_HOME_VIEWPORT in src-tauri/src/windows.rs,
     *  measured on German) — re-measure when these grow. User prompts are always shown verbatim. */
    builtinLabels: Record<string, string>;
    title: string;
    hint: (keys: string) => string;
    add: string;
    export: string;
    import: string;
    importHint: string;
    /** The native-file-picker import button. */
    importFromFile: string;
    name: string;
    instruction: string;
    instructionPlaceholder: string;
    draft: string;
    draftHint: string;
    draftFailed: string;
    advanced: string;
    template: string;
    templateHint: string;
    templateDocs: string;
    roleLabel: string;
    view: string;
    edit: string;
    remove: string;
    /** The delete dialog's question; the argument is the prompt's label. */
    removeConfirm: (label: string) => string;
    failed: (reason: string) => string;
    /** Import failures, mapped from the structured error codes import_prompt
     *  (src-tauri) rejects with. `label` names a literal field of the prompt
     *  file — keep it untranslated. */
    importNotAPrompt: string;
    importNoLabel: string;
    importTooLarge: string;
    /** Rejection for a save or import whose label duplicates an existing
     *  prompt's — labels are the only identity users see, so they must stay
     *  unique. Used for both the frontend pre-check and the Rust backstop. */
    labelExists: (label: string) => string;
    /** The folders the user added to read prompts and rules from — one
     *  somebody shares with them, kept current by its owner's file sync
     *  (src-tauri/src/folders.rs). The title and hint head the list, under
     *  the user's own prompts. */
    foldersTitle: string;
    foldersHint: string;
    addFolder: string;
    /** A Git repository as a folder prompts and rules are read from: the
     *  app keeps a copy of its newest state (src-tauri/src/repositories.rs).
     *  The button that opens the box it is added in — also the box's title
     *  and its own button — what the box says of it, the label of its one
     *  field, the refusal for a repository with no zencopy.json at its top,
     *  and, on such a folder's row, the button that brings the copy up to
     *  date now and what the row says while the last update — that button's
     *  or the daily one — has failed (git's reason is there to hover for). */
    addRepository: string;
    repositoryHint: string;
    repositoryAddress: string;
    repositoryPlain: string;
    updateRepository: string;
    repositoryStale: string;
    /** Opens the user's own prompt folder in the file browser: the files to
     *  copy when setting a folder up for somebody. On screen that folder is
     *  the default folder, here and in `ownFolder` and `folderOwn` — not
     *  "your own", since a folder or a repository the user added may be
     *  theirs just as well, nor ZenCopy's, since the app reads the added
     *  ones too. */
    openOwnFolder: string;
    /** On an added folder's row: show it in the file browser, and stop
     *  reading it (the folder itself is not touched). */
    openFolder: string;
    removeFolder: string;
    /** The field of a new prompt's and a new rule's form that says which
     *  prompt folder it goes into, and what the user's own folder is called
     *  among the choices. */
    folder: string;
    ownFolder: string;
    /** Beside a rule, a kind of copy or a quick slot whose prompt is not
     *  there: its folder is away, or its file was moved or deleted. */
    missingPrompt: string;
    /** Beside a prompt folder's rules: its zencopy.json does not read as
     *  one, so none of its rules is looked at. */
    rulesUnread: string;
    /** Under a prompt folder's prompts: the files in it that set out to be
     *  prompts and do not read as one — the argument is their names. */
    brokenFiles: (files: string) => string;
    /** In place of an added folder's prompts: the folder is not there right
     *  now (a drive that is away), it is no prompt folder (it has no
     *  zencopy.json), its files cannot be read right now (a sync client has
     *  yet to fetch them, and the connection is away), or it holds no
     *  prompt. Whether the sentence says "right now" is the language's to
     *  decide: Japanese reads better without it. */
    folderMissing: string;
    folderPlain: string;
    folderUnread: string;
    folderEmpty: string;
    /** Asked when a picked folder is no prompt folder: whether to make it
     *  one, which writes a zencopy.json into it — the argument is the
     *  folder's path — and the button that says yes. */
    makeFolderQuestion: (path: string) => string;
    makeFolder: string;
    /** Why a picked folder was not added: it and a folder on the list are
     *  one inside the other — the argument is what that one is called. */
    folderOverlaps: (name: string) => string;
    /** Why a picked folder was not added: it is listed already — the
     *  argument is what it is called there — or it is the user's own. */
    folderExists: (name: string) => string;
    folderOwn: string;
  };
  rules: {
    title: string;
    hint: string;
    kindText: string;
    kindImage: string;
    kindFiles: string;
    none: string;
    rulesTitle: string;
    rulesHint: string;
    rulesDocs: string;
    addRule: string;
    /** The rule editor dialog's title when editing (its own key, not a
     *  borrow of prompts.edit, so retranslating one never mislabels the
     *  other). */
    edit: string;
    anyKind: string;
    fieldKind: string;
    fieldApp: string;
    fieldExec: string;
    fieldTitle: string;
    fieldUrl: string;
    /** Rule field for `files` copies: a wildcard every copied file's name
     *  must match (case-insensitive), e.g. `*.pdf`. */
    fieldFile: string;
    fieldMinChars: string;
    fieldMaxChars: string;
    rulePrompt: string;
    wildcardHint: string;
    needsCondition: string;
    needsValidBounds: string;
    moveUp: string;
    moveDown: string;
    /** A rule's switch: on, a copy is looked at by the rule; off, by no
     *  copy of the user's — the folder's file is not touched. */
    enabled: string;
    /** Caption over the rules of a prompt folder other than the user's own
     *  folder itself; the argument is the name the folder's prompts are
     *  listed under. */
    folderRules: (folder: string) => string;
  };
  ai: {
    title: string;
    hint: string;
    disclosure: string;
    provider: string;
    providerCompatible: string;
    baseUrl: string;
    /** The form's one model: the `default` role's, which every prompt runs
     *  on unless the JSON gives it a role of its own. The label is the word
     *  for a model and no more — "default" would only make the form's reader
     *  ask what else there is, which the form has no answer to. */
    model: string;
    apiKey: string;
    apiKeyHint: string;
    /** The JSON editor's privacy veil (and its close toggle) — API keys stay
     *  masked behind it until the veil is clicked. */
    revealKeys: string;
    freeKeyLink: string;
    test: string;
    testOk: string;
    testUnreachable: string;
    advancedHint: string;
    examplesLink: string;
    invalidJson: string;
    invalidSchema: string;
    saveFailed: string;
    invalidConfig: string;
    notConfigured: string;
  };
}
