/**
 * text-safety.ts — making text safe to show on a terminal.
 *
 * A terminal does not merely display what it is sent. It obeys it. ESC starts
 * a command that can move the cursor, rewrite earlier lines or set the window
 * title; a newline lets one message pose as two; U+202E makes the rest of a
 * line read right to left, so that "gpj.exe" shows as "exe.jpg"; a zero-width
 * character makes two different names look the same. None of these should
 * travel from a command line or a spec to someone's screen (CWE-150,
 * CWE-209).
 *
 * The characters treated as unsafe:
 *
 * | code points                   | what they are                          |
 * |-------------------------------|----------------------------------------|
 * | U+0000-U+001F                 | C0 controls (TAB, newline, ESC, ...)   |
 * | U+007F-U+009F                 | DEL and the C1 controls                |
 * | U+061C, U+200E, U+200F        | direction marks                        |
 * | U+202A-U+202E, U+2066-U+2069  | direction embeddings and isolates      |
 * | U+200B-U+200D, U+2060-U+2065  | zero-width characters and joiners      |
 * | U+206A-U+206F, U+FEFF         | other invisible format characters      |
 * | U+2028, U+2029                | line and paragraph separators          |
 * | U+E0000-U+E007F               | invisible "tag" characters             |
 *
 * @module text-safety
 */

/** One unsafe character. No `g` flag, so `test` keeps no state. */
const UNSAFE =
  /[\u0000-\u001f\u007f-\u009f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff\u{e0000}-\u{e007f}]/u;
const EVERY_UNSAFE = new RegExp(UNSAFE.source, "gu");

const SHORT_ESCAPES: Readonly<Record<string, string>> = Object.freeze({
  "\t": "\\t",
  "\n": "\\n",
  "\r": "\\r",
});

/** The first unsafe character of `text` as "U+001B", or undefined. */
export function findUnsafe(text: string): string | undefined {
  const found = UNSAFE.exec(text);
  if (found === null) return undefined;
  const hex = found[0].codePointAt(0)!.toString(16).toUpperCase();
  return `U+${hex.padStart(4, "0")}`;
}

/**
 * `text` with every unsafe character written out, as `\n` or `\u001b`.
 * Safe text comes back unchanged.
 */
export function escapeText(text: string): string {
  return text.replace(
    EVERY_UNSAFE,
    (char) =>
      SHORT_ESCAPES[char] ??
      `\\u${char.codePointAt(0)!.toString(16).padStart(4, "0")}`,
  );
}

/**
 * A typed name as a diagnostic may show it: quoted, escaped, and only if it
 * is short enough to be a mistyped name. Anything longer is not shown at all.
 *
 *     --mesage          '--mesage'
 *     --a<ESC>b         '--a\u001bb'
 *     --<1000 letters>  (too long to show)
 *
 * This is for the NAMES of unknown flags and commands. Values are never put
 * in a message; a `ParseError` carries them in its `value` field.
 */
export function quoteTyped(name: string, maxLength: number): string {
  if (name.length > maxLength) return "(too long to show)";
  return `'${escapeText(name)}'`;
}
