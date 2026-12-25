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
 * The same goes for the ASCII table: a newline would forge a row and an escape
 * character would drive the terminal, so control characters are written as
 * \x and two hex digits per byte.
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

/** A name as a quoted DOT string. */
export function dotQuote(text: string): string {
  const escaped = text.replace(/[\\"\n\r]/g, (c) =>
    c === "\n" ? "\\n" : c === "\r" ? "\\r" : `\\${c}`,
  );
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

/** A name with its control characters made visible, for the ASCII table. */
export function escapeControls(text: string): string {
  return text.replace(/[\u0000-\u001f\u007f-\u009f]/g, (c) => {
    const code = c.charCodeAt(0);
    const hex = (byte: number) => `\\x${byte.toString(16).padStart(2, "0")}`;
    // U+0080 to U+009F are two bytes of UTF-8: C2, then the code itself.
    return code < 0x80 ? hex(code) : hex(0xc2) + hex(code);
  });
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
