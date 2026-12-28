/** The screenshot scenario registry — pure data, importable from both the
 *  browser side (components, via src/lib/screenshot.ts) and the node side
 *  (scripts/screenshot.ts), so a scenario name exists in exactly one place.
 *  `params` are the URL parameters a shot loads screenshot.html with, and
 *  `settings` the app's state it is taken in (see ScenarioSettings);
 *  `viewport` is the window the shot shows, in logical px — the settings
 *  window's unless a scenario says otherwise (viewportOf) — which the runner
 *  shoots one PNG pixel per logical pixel and the docs show at that size
 *  (Screenshot.astro), so a picture is as big as the window on the screen,
 *  on the page and opened on its own alike.
 *  Components react to the `screenshot` parameter via `screenshotScenario()`;
 *  the settings tab rides the generic `tab` parameter instead of one
 *  scenario per tab. */

import type { Seed } from "ai-sdk-catalog-settings";
import { geminiSeed } from "./catalog-seed.ts";

/** `?screenshot=` values components react to. */
export const RULE_EDITOR_SCENARIO = "rule-editor";
export const PROMPT_EDITOR_SCENARIO = "prompt-editor";
export const PROMPT_IMPORT_SCENARIO = "prompt-import";
export const POPUP_RESULT_SCENARIO = "popup-result";
/** The popup with Custom selected and nothing typed yet: the copied source, the
 *  slot row, and the composer waiting for the instruction. */
export const POPUP_CUSTOM_SCENARIO = "popup-custom";

/** The popup's home viewport — the width mirrors POPUP_HOME_VIEWPORT in
 *  src-tauri/src/windows.rs (pinned by a ts_mirror test there). */
const POPUP_VIEWPORT = { width: 615, height: 620 };

/** What the AI tab is shot with: the free Google key most people start with,
 *  so the picture shows the reader's own screen (a provider, and the model of
 *  the default role) rather than the empty one of an unconfigured app. The
 *  key is a placeholder of a key's length — Gemini keys share no fixed
 *  prefix any more, so none is imitated — and never reaches a network. */
const SETTINGS_AI_CATALOG = geminiSeed("x".repeat(39));

interface Viewport {
  width: number;
  height: number;
}

/** The settings window minus its title bar (tauri.conf.json's 640×820, less
 *  the 28 px of macOS's bar): what the welcome screen, the settings tabs and
 *  their dialogs are shot in. */
const SETTINGS_VIEWPORT: Viewport = { width: 640, height: 792 };

/** The app's state a shot is taken in: settings.json's keys as
 *  src/lib/settings.ts names them (popupCorner, theme, textSize, devMode,
 *  …), plus `autostart`, the login-time start, which the autostart plugin
 *  holds rather than the store. A key left out keeps the harness's default,
 *  so a scenario without `settings` shows the app as it is installed. */
interface ScenarioSettings extends Record<string, unknown> {
  autostart?: boolean;
}

export interface ScreenshotScenario {
  params: Record<string, string>;
  /** The app's state for the shot, where the installed defaults are not it. */
  settings?: ScenarioSettings;
  /** The window the shot shows, where it is not the settings window. */
  viewport?: Viewport;
  /** Seeded on the harness's driver global as the app's AI settings: the
   *  config file's text, and the keys it names. */
  catalog?: Seed;
  /** The screen carries the key chord (⌘ + C + C on macOS, Ctrl + C + C
   *  elsewhere — the welcome hero, and the settings window's tagline under
   *  every tab and dialog): the runner shoots it as both and the docs show
   *  the visitor's own. A scenario without the flag must render the same
   *  on both, in every locale — the runner fails otherwise, so a chord
   *  cannot slip into an unflagged screen unnoticed. */
  os?: true;
}

/** The window a scenario is shot in, in logical px. */
export function viewportOf(scenario: ScreenshotScenario): Viewport {
  return scenario.viewport ?? SETTINGS_VIEWPORT;
}

export const SCREENSHOT_SCENARIOS: Record<string, ScreenshotScenario> = {
  welcome: { params: { welcome: "1" }, os: true },
  "settings-ai": { params: {}, catalog: SETTINGS_AI_CATALOG, os: true },
  "settings-prompts": { params: { tab: "prompts" }, os: true },
  "settings-general": { params: { tab: "general" }, os: true },
  // The general tab with the login-time start on: the state the guide's last
  // section has the reader reach, shown rather than described.
  "settings-autostart": { params: { tab: "general" }, settings: { autostart: true }, os: true },
  "new-rule": { params: { tab: "prompts", screenshot: RULE_EDITOR_SCENARIO }, os: true },
  "prompt-editor": { params: { tab: "prompts", screenshot: PROMPT_EDITOR_SCENARIO }, os: true },
  "prompt-import": { params: { tab: "prompts", screenshot: PROMPT_IMPORT_SCENARIO }, os: true },
  // The other two windows; the about viewport mirrors tauri.conf.json minus
  // the title bar.
  about: { params: { window: "about" }, viewport: { width: 360, height: 412 } },
  popup: {
    params: { window: "popup", screenshot: POPUP_RESULT_SCENARIO },
    viewport: POPUP_VIEWPORT,
  },
  "popup-custom": {
    params: { window: "popup", screenshot: POPUP_CUSTOM_SCENARIO },
    viewport: POPUP_VIEWPORT,
  },
};

/** The popup scenario's conversation, per locale (the copied source stays
 *  English on purpose — summarizing a foreign text in your own language is
 *  the product story, and it matches the demo videos). `instruction` and
 *  `concise` are what the demo-video generator types (scripts/demo-video.ts):
 *  the request in the Custom slot, and the reply under an explanation asking
 *  for a shorter one — the two strings here that reach a model. Embedded
 *  strings; all of this tree-shakes out of production with the rest of the
 *  scenario machinery. */
export const POPUP_RESULT_SOURCE =
  "HTCPCP is an April Fools' protocol for controlling coffee pots over HTTP.";

export const POPUP_RESULT_FIXTURES: Record<
  string,
  { answer: string; question: string; reply: string; instruction: string; concise: string }
> = {
  en: {
    answer: "A tongue-in-cheek HTTP extension for controlling coffee pots.",
    question: "One more detail, please.",
    reply: 'It also defines the 418 "I\'m a teapot" status code.',
    instruction: "Make a table",
    concise: "A bit shorter, please",
  },
  ja: {
    answer: "コーヒーポットを制御するための、冗談仕立ての HTTP 拡張です。",
    question: "もう少し詳しく教えて。",
    reply: "418「I'm a teapot」というステータスコードも定義しています。",
    instruction: "表にして",
    concise: "もう少し簡潔に",
  },
  "zh-Hans": {
    answer: "一个用于控制咖啡壶的恶搞 HTTP 扩展协议。",
    question: "再讲一个细节。",
    reply: "它还定义了 418 “I'm a teapot” 状态码。",
    instruction: "做成表格",
    concise: "再简洁一点",
  },
  "zh-Hant": {
    answer: "一個用於控制咖啡壺的惡搞 HTTP 擴充協定。",
    question: "再講一個細節。",
    reply: "它還定義了 418「I'm a teapot」狀態碼。",
    instruction: "做成表格",
    concise: "再簡潔一點",
  },
  ko: {
    answer: "커피포트를 제어하기 위한 장난스러운 HTTP 확장입니다.",
    question: "조금 더 자세히 알려 줘.",
    reply: '418 "I\'m a teapot" 상태 코드도 정의하고 있습니다.',
    instruction: "표로 만들어 줘",
    concise: "조금 더 간결하게 해 줘",
  },
  es: {
    answer: "Una extensión humorística de HTTP para controlar cafeteras.",
    question: "Un detalle más, por favor.",
    reply: "También define el código de estado 418 «I'm a teapot».",
    instruction: "Haz una tabla",
    concise: "Un poco más breve, por favor",
  },
  "pt-BR": {
    answer: "Uma extensão humorística do HTTP para controlar cafeteiras.",
    question: "Mais um detalhe, por favor.",
    reply: 'Ela também define o código de status 418 "I\'m a teapot".',
    instruction: "Faça uma tabela",
    concise: "Um pouco mais curto, por favor",
  },
  fr: {
    answer: "Une extension humoristique de HTTP pour piloter des cafetières.",
    question: "Un détail de plus, s'il te plaît.",
    reply: "Elle définit aussi le code d'état 418 « I'm a teapot ».",
    instruction: "Sous forme de tableau",
    concise: "Un peu plus court, s'il te plaît",
  },
  de: {
    answer: "Eine augenzwinkernde HTTP-Erweiterung zum Steuern von Kaffeekannen.",
    question: "Noch ein Detail, bitte.",
    reply: "Sie definiert auch den Statuscode 418 „I'm a teapot“.",
    instruction: "Als Tabelle",
    concise: "Etwas kürzer, bitte",
  },
  it: {
    answer: "Un'estensione scherzosa di HTTP per controllare le caffettiere.",
    question: "Ancora un dettaglio, per favore.",
    reply: 'Definisce anche il codice di stato 418 "I\'m a teapot".',
    instruction: "Fai una tabella",
    concise: "Un po' più breve, per favore",
  },
  pl: {
    answer: "Żartobliwe rozszerzenie HTTP do sterowania ekspresami do kawy.",
    question: "Poproszę jeszcze jeden szczegół.",
    reply: "Definiuje też kod stanu 418 „I'm a teapot”.",
    instruction: "Zrób tabelę",
    concise: "Trochę krócej, proszę",
  },
  ru: {
    answer: "Шуточное расширение HTTP для управления кофейниками.",
    question: "Ещё одну деталь, пожалуйста.",
    reply: "Оно также определяет код состояния 418 «I'm a teapot».",
    instruction: "Сделай таблицу",
    concise: "Немного короче, пожалуйста",
  },
  id: {
    answer: "Ekstensi HTTP lelucon untuk mengendalikan teko kopi.",
    question: "Satu detail lagi, ya.",
    reply: 'Protokol ini juga mendefinisikan kode status 418 "I\'m a teapot".',
    instruction: "Jadikan tabel",
    concise: "Sedikit lebih ringkas, ya",
  },
  vi: {
    answer: "Một phần mở rộng HTTP mang tính đùa vui để điều khiển bình pha cà phê.",
    question: "Cho mình thêm một chi tiết nữa.",
    reply: 'Nó cũng định nghĩa mã trạng thái 418 "I\'m a teapot".',
    instruction: "Làm thành bảng",
    concise: "Ngắn gọn hơn một chút nhé",
  },
  th: {
    answer: "ส่วนขยาย HTTP เชิงล้อเล่นสำหรับควบคุมหม้อต้มกาแฟ",
    question: "ขอรายละเอียดอีกหนึ่งอย่าง",
    reply: 'ยังกำหนดรหัสสถานะ 418 "I\'m a teapot" ไว้ด้วย',
    instruction: "ทำเป็นตาราง",
    concise: "ขอสั้นกว่านี้อีกหน่อย",
  },
  tr: {
    answer: "Kahve demliklerini kontrol etmek için şaka amaçlı bir HTTP uzantısı.",
    question: "Bir ayrıntı daha lütfen.",
    reply: 'Ayrıca 418 "I\'m a teapot" durum kodunu da tanımlar.',
    instruction: "Tablo yap",
    concise: "Biraz daha kısa olsun lütfen",
  },
  ar: {
    answer: "امتداد HTTP ساخر للتحكم في أباريق القهوة.",
    question: "فضلًا، تفصيلة أخرى.",
    reply: "كما يعرّف رمز الحالة 418 «I'm a teapot».",
    instruction: "حول إلى جدول",
    concise: "باختصار أكثر، من فضلك",
  },
  fa: {
    answer: "یک افزونهٔ شوخی‌آمیز HTTP برای کنترل قهوه‌جوش‌ها.",
    question: "یک نکته دیگر، لطفاً.",
    reply: "همچنین کد وضعیت ۴۱۸ «I'm a teapot» را تعریف می‌کند.",
    instruction: "به صورت جدول",
    concise: "کمی خلاصه‌تر، لطفاً",
  },
  he: {
    answer: "הרחבת HTTP היתולית לשליטה בקנקני קפה.",
    question: "עוד פרט אחד, בבקשה.",
    reply: 'היא גם מגדירה את קוד הסטטוס 418 "I\'m a teapot".',
    instruction: "הפוך לטבלה",
    concise: "קצת יותר בקצרה, בבקשה",
  },
};
