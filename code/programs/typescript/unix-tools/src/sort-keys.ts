/**
 * sort-keys -- `-k KEYDEF` and `-t SEP`: which part of a line is compared.
 *
 *     KEYDEF = F[.C][OPTS][,F[.C][OPTS]]
 *
 * F is a field and C a character in it, both counted from 1. Without an end,
 * or with `.0` as its character, the key runs to the end of the line or field.
 *
 * Without `-t`, a field is a run of blanks followed by a run of non-blanks, so
 * the blanks in front of a word belong to it:
 *
 *     "one  two"   ->   "one" | "  two"
 *
 * With `-t :`, every `:` separates, and belongs to neither side:
 *
 *     "a::b"       ->   "a" | "" | "b"
 *
 * A line is a string with one character per byte, so positions count bytes.
 * The walk below follows `begfield` and `limfield` in GNU `sort`.
 *
 * @module sort-keys
 */

import { quoteaf } from "./quote.js";

/** One `-k`, as written. */
export interface KeyDef {
  /** Fields to skip to reach the first one, and characters within it. */
  startField: number;
  startChar: number;
  /** The last field, counted from 1, or null for the end of the line. */
  endField: number | null;
  /** The last character in that field; 0 means all of it. */
  endChar: number;
  /** The `b` on each position: count from the first non-blank. */
  skipStartBlanks: boolean;
  skipEndBlanks: boolean;
  /** The other option letters from both positions. */
  letters: string;
}

const KEYDEF = /^(\d+)(?:\.(\d+))?([bdfghiMnrV]*)(?:,(\d+)(?:\.(\d+))?([bdfghiMnrV]*))?$/;

/** Read a KEYDEF. Throws on one that cannot be honoured, never guesses. */
export function parseKeyDef(text: string): KeyDef {
  const match = KEYDEF.exec(text);
  const bad = (why: string): Error => new Error(`${why}: invalid field specification ${quoteaf(text)}`);
  if (!match) throw new Error(`invalid field specification ${quoteaf(text)}`);
  const [, field, char, opts, endField, endChar, endOpts = ""] = match;
  if (Number(field) === 0 || (endField !== undefined && Number(endField) === 0)) {
    throw bad("field number is zero");
  }
  if (char !== undefined && Number(char) === 0) throw bad("character offset is zero");
  return {
    startField: Number(field) - 1,
    startChar: char === undefined ? 0 : Number(char) - 1,
    endField: endField === undefined ? null : Number(endField),
    endChar: Number(endChar ?? 0),
    skipStartBlanks: opts.includes("b"),
    skipEndBlanks: endOpts.includes("b"),
    letters: (opts + endOpts).replace(/b/g, ""),
  };
}

/** The `-t` argument as one byte; `\0` spells NUL. */
export function parseSeparator(text: string | undefined): string | undefined {
  if (text === undefined) return undefined;
  if (text === "\\0") return "\0";
  // The command line cannot pass an empty one; a caller of the library can.
  if (text === "") throw new Error("empty tab");
  // A character outside ASCII is several bytes on the command line.
  if (Buffer.byteLength(text) !== 1) throw new Error(`multi-character tab ${quoteaf(text)}`);
  return text;
}

/** Space and tab, and the newline that `-z` can leave inside a line. */
const isBlank = (c: string | undefined): boolean => c === " " || c === "\t" || c === "\n";

function skipBlanks(line: string, at: number): number {
  while (isBlank(line[at])) at++;
  return at;
}

/** From the start of one field, the position just past its last character. */
function fieldEnd(line: string, at: number, separator: string | undefined): number {
  if (separator !== undefined) {
    const found = line.indexOf(separator, at);
    return found < 0 ? line.length : found;
  }
  at = skipBlanks(line, at);
  while (at < line.length && !isBlank(line[at])) at++;
  return at;
}

/** Where the field after `count` whole fields begins. */
function skipFields(line: string, count: number, separator: string | undefined): number {
  let at = 0;
  for (let i = 0; i < count && at < line.length; i++) {
    at = fieldEnd(line, at, separator);
    if (separator !== undefined && at < line.length) at++;
  }
  return at;
}

/** The part of `line` that `key` selects; empty if it ends before it starts. */
export function extractKey(line: string, key: KeyDef, separator: string | undefined): string {
  let start = skipFields(line, key.startField, separator);
  if (key.skipStartBlanks) start = skipBlanks(line, start);
  start = Math.min(line.length, start + key.startChar);

  let end = line.length;
  if (key.endField !== null) {
    // Find where the last field begins, then go into it.
    end = skipFields(line, key.endField - 1, separator);
    if (key.endChar === 0) end = fieldEnd(line, end, separator);
    else {
      if (key.skipEndBlanks) end = skipBlanks(line, end);
      end = Math.min(line.length, end + key.endChar);
    }
  }
  return line.slice(start, Math.max(start, end));
}
