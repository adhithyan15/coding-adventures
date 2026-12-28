/**
 * checksum-names -- how file names are written in, and read from, the lists
 * that `md5sum` and `sha256sum` make and check.
 *
 * A list holds one file per line:
 *
 *     <hash>  <name>
 *
 * A name may hold a newline, which would split its line in two. GNU coreutils
 * solves this with a flag at the very start of the line: a `\` there says "the
 * name on this line is escaped".
 *
 * | In the name     | In an escaped line |
 * |-----------------|--------------------|
 * | backslash       | `\\`               |
 * | newline         | `\n`               |
 * | carriage return | `\r`               |
 *
 * So the file `a<newline>b` is listed as `\<hash>  a\nb`. A line without the
 * leading `\` is literal: its backslashes are only backslashes.
 *
 * There are two readers of a name, and they need different things:
 *
 *   - `-c`, reading a list back. It needs the exact name, so only the three
 *     escapes above are used (`listName`, `readName`).
 *   - A person, reading the `OK` / `FAILED` report. Any control character
 *     could drive their terminal, so the rest are shown as `\xNN` too
 *     (`reportName`).
 *
 * @module checksum-names
 */

import { printable } from "./tool-io.js";

/** The three characters that would be lost or misread in a list. */
const ESCAPES: Record<string, string> = { "\\": "\\\\", "\n": "\\n", "\r": "\\r" };

const escape = (name: string): string => name.replace(/[\\\n\r]/g, (c) => ESCAPES[c]);

/**
 * A name as a list line carries it: the line's prefix and the name field.
 *
 * Other control characters stay as they are, as in GNU: the line is data to
 * be read back, and there is no escape for them that `-c` would undo.
 */
export function listName(name: string): { prefix: string; name: string } {
  const written = escape(name);
  return { prefix: written === name ? "" : "\\", name: written };
}

/**
 * The name field of an escaped line, back as it was. Null if it holds a `\`
 * that begins none of the three escapes: such a line is badly formatted, and
 * guessing at it could check the wrong file.
 *
 * The pattern takes a `\` with whatever follows it (or nothing, at the end),
 * so `\\n` reads as a backslash and an `n`, not as a `\` and a newline.
 */
export function readName(field: string): string | null {
  let ok = true;
  const name = field.replace(/\\([^]?)/g, (_, c: string) => {
    if (c === "\\") return "\\";
    if (c === "n") return "\n";
    if (c === "r") return "\r";
    ok = false;
    return "";
  });
  return ok ? name : null;
}

/**
 * A name as the `-c` report shows it.
 *
 * GNU's convention, a leading `\` for an escaped name, is extended to every
 * control character: ESC is shown as `\x1b` behind the flag. A name that
 * really is spelt `\x1b` has its backslash doubled, so the two stay apart.
 */
export function reportName(name: string): string {
  const shown = printable(escape(name));
  return shown === name ? name : `\\${shown}`;
}
