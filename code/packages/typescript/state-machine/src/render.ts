/**
 * Writing names into drawings and tables safely, and not without end.
 *
 * === Names are data, not syntax ===
 *
 * A DOT file is a little program for Graphviz. A state called
 *
 *     x" [shape=box]; "y
 *
 * pasted between quotes would end the string early and add statements of its
 * own (CWE-74). Inside a quoted DOT string we therefore write
 *
 *     backslash  as  \\
 *     quote      as  \"
 *     newline    as  \n
 *     return     as  \r
 *
 * Other control characters are written as \x and two hex digits per byte.
 *
 * The same goes for the ASCII table: a newline would forge a row, an escape
 * character would drive the terminal and a bidi mark would reorder what is
 * read, so those are written as \x escapes too, and a backslash as two.
 *
 * === Size ===
 *
 * A table has states x symbols cells, each as wide as the widest name, so a
 * modest definition can ask for gigabytes. The contract's ceilings are
 * MAX_TABLE_CELLS cells and MAX_RENDER_BYTES bytes of output.
 *
 * @module render
 */

import { SmError, StateMachineError } from "./errors.js";
import { utf8Length } from "./names.js";

/** The most cells a table may have (`max_table_cells`). */
export const MAX_TABLE_CELLS = 65_536;

/** The most bytes of output a rendering may have (`max_render_bytes`). */
export const MAX_RENDER_BYTES = 4_194_304;

/** Refuse a table or drawing that is too large. */
export function tooLarge(): never {
  throw new StateMachineError(
    SmError.TABLE_LIMIT_EXCEEDED,
    `A rendering may have at most ${MAX_TABLE_CELLS} table cells and ${MAX_RENDER_BYTES} bytes`,
  );
}

/** One byte as the four characters \xNN. */
const hex = (byte: number): string => `\\x${byte.toString(16).padStart(2, "0")}`;

/** A character of the Basic Multilingual Plane, byte by UTF-8 byte. */
function escapeBytes(character: string): string {
  const code = character.charCodeAt(0);
  if (code < 0x80) {
    return hex(code);
  }
  if (code < 0x800) {
    return hex(0xc0 | (code >> 6)) + hex(0x80 | (code & 0x3f));
  }
  return (
    hex(0xe0 | (code >> 12)) +
    hex(0x80 | ((code >> 6) & 0x3f)) +
    hex(0x80 | (code & 0x3f))
  );
}

/**
 * A name as a quoted DOT string.
 *
 * A literal backslash is always doubled, so the single backslash of the \x
 * escape for another control character cannot be mistaken for text, and two
 * different names never print as one id.
 */
export function dotQuote(text: string): string {
  const escaped = text.replace(/[\\"\u0000-\u001f\u007f-\u009f]/g, (c) => {
    if (c === "\\" || c === '"') {
      return `\\${c}`;
    }
    return c === "\n" ? "\\n" : c === "\r" ? "\\r" : escapeBytes(c);
  });
  return `"${escaped}"`;
}

/**
 * An id for the invisible start node that no state is using. Quoted or not,
 * `__start` is one and the same node to Graphviz.
 */
export function startNodeId(states: ReadonlySet<string>): string {
  let id = "__start";
  while (states.has(id)) {
    id += "_";
  }
  return id;
}

/**
 * Characters that must not reach an ASCII table as they are: control
 * characters, the line and paragraph separators, the marks that reorder text
 * on screen (bidi controls), the table's own column bar, and the backslash
 * that starts an escape.
 */
const UNSAFE_IN_TABLE =
  /[\\\u0000-\u001f\u007f-\u009f\u061c\u200e\u200f\u2028\u2029\u202a-\u202e\u2066-\u2069\u2502]/g;

/** A name made safe to put in one cell of a text table, or one warning. */
export function escapeControls(text: string): string {
  return text.replace(UNSAFE_IN_TABLE, (c) =>
    c === "\\" ? "\\\\" : escapeBytes(c),
  );
}

/** Lines of output, refused as soon as they are too large together. */
export class Rendering {
  private readonly _lines: string[] = [];
  private _bytes = 0;

  /** Add a line. */
  push(line: string): void {
    // The newline that will join it to the next one counts too.
    this._bytes += utf8Length(line) + (this._lines.length > 0 ? 1 : 0);
    if (this._bytes > MAX_RENDER_BYTES) {
      tooLarge();
    }
    this._lines.push(line);
  }

  /** The whole output. */
  toString(): string {
    return this._lines.join("\n");
  }
}
