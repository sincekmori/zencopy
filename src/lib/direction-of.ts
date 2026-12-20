import { prose } from "@/lib/prose.ts";

type Direction = "ltr" | "rtl";

/** How many characters of a text are looked at. */
const SAMPLE = 4096;

/** How many letters tell the direction of a text that goes on: with fewer, a
 *  foreign name or an abbreviation at its beginning could be taken for all of
 *  it. */
const FIRST = 40;

function lettersOf(text: string): string[] {
  return prose(text.slice(0, SAMPLE)).match(/\p{L}/gu) ?? [];
}

/** From the right, where more than a quarter of the letters are Arabic or
 *  Hebrew ones. Not the browser's own `dir="auto"`, which goes by the first
 *  letter alone: a text in such a language often begins with a foreign one. */
function toldBy(letters: string[]): Direction | undefined {
  if (letters.length === 0) {
    return undefined;
  }
  const own = letters.filter((letter) => /[\p{Script=Arabic}\p{Script=Hebrew}]/u.test(letter));
  return own.length * 4 > letters.length ? "rtl" : "ltr";
}

/** Which way a text is read, or undefined where it has no letters. Its
 *  language need not be the app's own. */
export function directionOf(text: string): Direction | undefined {
  return toldBy(lettersOf(text));
}

/** The same for a text that may go on, or a part of one: told by its first
 *  letters, and unknown until they are there, so that a reply does not turn
 *  over while it is written. */
export function directionSoFar(text: string): Direction | undefined {
  const first = lettersOf(text).slice(0, FIRST);
  return first.length < FIRST ? undefined : toldBy(first);
}
