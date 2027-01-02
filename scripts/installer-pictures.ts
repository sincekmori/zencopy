// The Windows installer's pages as SVGs, for the docs — drawn from the
// installer itself, with no Windows at hand: it is bundled as a release
// bundles it and opened under Wine, where every control on its pages is read
// off (installer-pictures/pages.c): where it is, what it says, whether it is
// ticked. Only how Windows 11 draws a window, a button and a tick is said
// here. The words are set in the reader's own font, which keeps a picture to a
// few KB and sharp at any size.
//
// Usage: bun run installer-pictures
// Writes site/public/<locale>/screenshots/win-installer-<page>.svg for the
// locales whose docs show the installer. Run it again when its pages change:
// its settings in tauri.conf.json, or the wording Tauri gives it.
//
// Prerequisites: `bun run icons` once, and Linux with the system libraries the
// app builds with (.github/workflows/ci.yml) and what Debian and Ubuntu call
// nsis, wine, wine32:i386, xvfb, xauth, gcc-mingw-w64-x86-64 and imagemagick.
import { execFile } from "node:child_process";
import {
  copyFile,
  mkdir,
  mkdtemp,
  readFile,
  readdir,
  rm,
  truncate,
  writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { promisify } from "node:util";
import { escapeAttr, ICON_GRID, iconSvg } from "../src/lib/brand.ts";

const ROOT = join(import.meta.dirname, "..");

/** The locales whose docs show the installer, each with NSIS's name for its
 *  language. (A right-to-left one would need the window's bar turned round.) */
const LANGUAGES = { ja: "Japanese" };
/** The pages, in the order "Next" goes through them. */
const PAGES = ["welcome", "location", "complete", "finish"];

const TARGET = "x86_64-pc-windows-gnu";
/** The installer states the size of the app it holds. Here that is a stand-in,
 *  brought to the size a release's installer states (7.4 MB). */
const APP_BYTES = 7_800_000;
/** The free space it states is the computer's own; every run says this. */
const FREE_SPACE = "32.0";

/** The inside of the window and the bar above it, as Windows sizes them for
 *  the installer in English. The size goes by the language's font, and Wine
 *  has others: what is read off is scaled to this one. */
const WIDTH = 497;
const HEIGHT = 361;
const BAR = 26;
const GROUND = "#f0f0f0";
const GRAY = "#a0a0a0";
const ACCENT = "#0078d4";

/** The low bits of a control's style say which kind of its class it is. */
const KIND = 31;
const BUTTON = { default: 1, checkbox: 3, group: 7 };
const STATIC = { icon: 3, bitmap: 14, rule: 16 };
/** The controls only their number tells apart. */
const FREE_SPACE_ID = 1024;
const TITLE_ID = 1037;
const HEADING_ID = 1201;
/** The line at the foot is there twice, as its own shadow. */
const FOOT_TWIN_ID = 1256;

interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

interface Control extends Box {
  type: string;
  id: number;
  kind: number;
  enabled: boolean;
  checked: boolean;
  text: string;
}

const run = promisify(execFile);

/** The picture NSIS has at the side of the first page and the last. */
const sidePicture = await run(
  "convert",
  ["/usr/share/nsis/Contrib/Graphics/Wizard/win.bmp", "-strip", "png:-"],
  { encoding: "buffer" },
);
const SIDE_PICTURE = `data:image/png;base64,${sidePicture.stdout.toString("base64")}`;

/** The controls as pages.c writes them, a list for each page, the window
 *  first. */
function pagesOf(written: string): Control[][] {
  const pages: Control[][] = [];
  for (const line of written.trimEnd().split("\n")) {
    const [type, id, style, x, y, width, height, enabled, checked, text] = line.split("\t");
    if (type === "window") {
      pages.push([]);
    }
    pages.at(-1)?.push({
      type,
      id: Number(id),
      kind: Number(style) & KIND,
      x: Number(x),
      y: Number(y),
      width: Number(width),
      height: Number(height),
      enabled: enabled === "1",
      checked: checked === "1",
      // An "&" marks the letter that presses a button, which Windows hides.
      text: text.replaceAll("&", "").replaceAll(String.raw`\n`, "\n"),
    });
  }
  return pages;
}

const rect = ({ x, y, width, height }: Box, attrs: string): string =>
  `<rect x="${x}" y="${y}" width="${width}" height="${height}" ${attrs}/>`;

/** A box whose outline is one pixel wide, inside its edge. */
const outlined = ({ x, y, width, height }: Box, attrs: string): string =>
  rect({ x: x + 0.5, y: y + 0.5, width: width - 1, height: height - 1 }, attrs);

/** Text in its box, which the browser breaks into lines as its font asks. */
const words = ({ x, y, width, height }: Box, text: string, style = ""): string =>
  `<foreignObject x="${x}" y="${y}" width="${width}" height="${height}"><p xmlns="http://www.w3.org/1999/xhtml" style="${style}">${escapeAttr(text)}</p></foreignObject>`;

/** Text on the one line its box is high. */
const label = (box: Box, text: string, style = ""): string =>
  words(box, text, `line-height:${box.height}px;white-space:nowrap;${style}`);

const icon = (x: number, y: number, size: number): string =>
  `<g transform="translate(${x} ${y}) scale(${size / ICON_GRID})">${iconSvg()}</g>`;

function drawButton(control: Control): string {
  const { x, y, width, height, kind, enabled, checked, text } = control;
  if (kind === BUTTON.group) {
    const frame = { x, y: y + 7, width, height: height - 7 };
    const name = { x: x + 9, y, width, height: 16 };
    return (
      outlined(frame, 'fill="none" stroke="#dcdcdc"') +
      label(name, text, `width:max-content;padding:0 3px;background:${GROUND}`)
    );
  }
  if (kind === BUTTON.checkbox) {
    const box = { x, y: y + Math.round((height - 13) / 2), width: 13, height: 13 };
    return (
      outlined(
        box,
        checked
          ? `rx="3" fill="${ACCENT}" stroke="${ACCENT}"`
          : 'rx="3" fill="#fff" stroke="#8a8a8a"',
      ) +
      (checked
        ? `<path d="M${box.x + 3.5} ${box.y + 6.5}l2.2 2.3 4.3-4.6" fill="none" stroke="#fff"/>`
        : "") +
      label({ ...control, x: x + 18, width: width - 18 }, text)
    );
  }
  const edge = enabled && kind === BUTTON.default ? ACCENT : "#d0d0d0";
  return (
    outlined(control, `rx="4" fill="#fdfdfd" stroke="${edge}"`) +
    label(control, text, `text-align:center;${enabled ? "" : `color:${GRAY}`}`)
  );
}

function drawStatic(control: Control): string {
  const { x, y, width, id, kind, enabled, text } = control;
  if (kind === STATIC.icon) {
    return icon(x, y, width);
  }
  if (kind === STATIC.bitmap) {
    return `<image x="${x}" y="${y}" width="${width}" href="${SIDE_PICTURE}"/>`;
  }
  if (kind === STATIC.rule) {
    return rect({ x, y, width, height: 1 }, `fill="${GRAY}"`);
  }
  // The one without a word is the ground of the page's head.
  if (text === "") {
    return rect(control, 'fill="#fff"');
  }
  if (!enabled) {
    return label(
      { ...control, height: 16 },
      text,
      `width:max-content;padding-right:4px;background:${GROUND};color:${GRAY}`,
    );
  }
  if (id === HEADING_ID) {
    return words(control, text, "font-size:16px;line-height:20px;font-weight:700");
  }
  return words(
    control,
    id === FREE_SPACE_ID ? text.replace(/[\d.,]+/u, FREE_SPACE) : text,
    id === TITLE_ID ? "font-weight:700" : "",
  );
}

function draw(control: Control): string {
  switch (control.type) {
    case "#32770": {
      // A page of its own ground covers the head it has no use for.
      return rect(control, `fill="${control.x === 0 ? "#fff" : GROUND}"`);
    }
    case "Button": {
      return drawButton(control);
    }
    case "Edit": {
      return (
        outlined(control, 'fill="#fff" stroke="#e5e5e5"') +
        rect({ ...control, y: control.y + control.height - 1, height: 1 }, `fill="${ACCENT}"`) +
        label(
          { ...control, x: control.x + 4, y: control.y + 3, height: control.height - 6 },
          control.text,
          `width:max-content;background:${ACCENT};color:#fff`,
        )
      );
    }
    case "msctls_progress32": {
      return outlined(control, 'fill="#06b025" stroke="#bcbcbc"');
    }
    case "Static": {
      return drawStatic(control);
    }
    default: {
      throw new Error(`the installer has a control this does not draw: ${control.type}`);
    }
  }
}

/** A page in its window. */
function pictureOf([shown, ...controls]: Control[], locale: string): string {
  const across = (value: number): number => Math.round((value * WIDTH) / shown.width);
  const down = (value: number): number => Math.round((value * HEIGHT) / shown.height);
  const body = controls
    .filter((control) => control.id !== FOOT_TWIN_ID)
    .map((control) =>
      draw({
        ...control,
        x: across(control.x),
        y: down(control.y),
        width: across(control.width),
        height: down(control.height),
      }),
    );
  const outer = { x: 0, y: 0, width: WIDTH + 2, height: BAR + HEIGHT + 1 };
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${outer.width}" height="${outer.height}" viewBox="0 0 ${outer.width} ${outer.height}" lang="${locale}">
<style>foreignObject{overflow:visible}p{margin:0;font:12px/16px system-ui,sans-serif;white-space:pre-wrap}</style>
<clipPath id="window">${rect(outer, 'rx="8"')}</clipPath>
<g clip-path="url(#window)">
${rect(outer, 'fill="#f3f3f3"')}
${icon(7, 6, 16)}
${label({ x: 27, y: 1, width: 300, height: BAR }, shown.text.trim())}
<path d="M379 13.5h10M471 8.5l10 10m0-10l-10 10" stroke="#000"/>
<path d="M425.5 9.5h9v9h-9z" fill="none" stroke="#bcbcbc"/>
<g transform="translate(1 ${BAR})">
${rect({ x: 0, y: 0, width: WIDTH, height: HEIGHT }, `fill="${GROUND}"`)}
${body.join("\n")}
</g>
</g>
${outlined(outer, 'rx="8" fill="none" stroke="#8a9a9f"')}
</svg>
`;
}

/** The pages of the installer a release would show in `language`. */
async function readPages(language: string, work: string): Promise<Control[][]> {
  const release = join(work, TARGET, "release");
  const reader = join(work, "pages.exe");
  const controls = join(work, "controls.tsv");
  await mkdir(release, { recursive: true });
  await run("x86_64-w64-mingw32-gcc", [
    "-municode",
    join(import.meta.dirname, "installer-pictures", "pages.c"),
    "-o",
    reader,
  ]);
  // No page shows the app: any program does for it.
  await copyFile(reader, join(release, "zencopy.exe"));
  await truncate(join(release, "zencopy.exe"), APP_BYTES);
  const config = {
    bundle: {
      createUpdaterArtifacts: false,
      windows: { webviewInstallMode: { type: "skip" }, nsis: { languages: [language] } },
    },
  };
  await run(
    process.execPath,
    [
      "tauri",
      "bundle",
      "--bundles",
      "nsis",
      "--target",
      TARGET,
      "--config",
      JSON.stringify(config),
    ],
    { cwd: ROOT, env: { ...process.env, CARGO_TARGET_DIR: work } },
  );
  const bundled = join(release, "bundle", "nsis");
  const [installer] = await readdir(bundled);
  // A Wine of its own, where the app was never installed, and nothing of this
  // environment, under which its server can abort.
  const env = {
    PATH: process.env["PATH"],
    HOME: work,
    LC_ALL: "C.UTF-8",
    WINEPREFIX: join(work, "wine"),
    WINEDEBUG: "-all",
    WINEDLLOVERRIDES: "mscoree,mshtml=",
  };
  try {
    await run("xvfb-run", ["-a", "wine", reader, join(bundled, installer), controls], { env });
    const pages = pagesOf(await readFile(controls, "utf8"));
    if (pages.length !== PAGES.length) {
      throw new Error(`the installer has ${pages.length} pages, not ${PAGES.length}`);
    }
    return pages;
  } finally {
    // It outlives the program, and its files are about to go.
    await run("wineserver", ["-w"], { env });
  }
}

async function drawInstaller(locale: string, language: string): Promise<void> {
  const work = await mkdtemp(join(tmpdir(), "zencopy-installer-"));
  try {
    const pages = await readPages(language, work);
    const out = join(ROOT, "site", "public", locale, "screenshots");
    await Promise.all(
      PAGES.map(async (name, index) => {
        const file = join(out, `win-installer-${name}.svg`);
        await writeFile(file, pictureOf(pages[index], locale));
        console.log(`wrote ${relative(ROOT, file)}`);
      }),
    );
  } finally {
    await rm(work, { recursive: true, force: true, maxRetries: 5 });
  }
}

await Promise.all(
  Object.entries(LANGUAGES).map(([locale, language]) => drawInstaller(locale, language)),
);
