/** The prose of a Markdown copy: fenced and inline code, a link's or an
 *  image's address (its text stays), bare addresses and leftover tags are
 *  set aside — none of them is written in the language of the text. */
export function prose(text: string): string {
  return text
    .replaceAll(/```[\s\S]*?(?:```|$)/gu, " ")
    .replaceAll(/`[^`\n]*`/gu, " ")
    .replaceAll(/\]\([^)]*\)/gu, "]")
    .replaceAll(/https?:\/\/\S+/gu, " ")
    .replaceAll(/<[^>\n]+>/gu, " ")
    .replaceAll(/\s+/gu, " ")
    .trim();
}
