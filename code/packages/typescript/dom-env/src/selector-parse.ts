/**
 * # Reading a selector
 *
 * BR05 §6.5 allows a small part of CSS. Anything outside it is a
 * `SyntaxError`, never "no match": a test that asked for something dom-env
 * cannot answer must not pass quietly.
 *
 * ```text
 *   list       = complex ("," complex)*
 *   complex    = compound (">" compound | SPACE compound)*
 *   compound   = (type | "*")? (#id | .class | [attr] | :not(simple))*   at least one
 *   simple     = type | "*" | #id | .class | [attr]
 *   [attr]     = [name]  [name=value]  [name~=value]     value: word or "string"
 * ```
 *
 * ```text
 *   "ul > li.done a[href]"
 *      ul ──child── li.done ──descendant── a[href]
 * ```
 *
 * Words and strings may use CSS escapes (`#\:r1\:`, `"a\"b"`): React writes
 * them, as does anything that quotes an id.
 *
 * The reader is a single pass over the characters with no regular expression
 * (CWE-1333) and no recursion (`:not` takes a simple selector, so nothing
 * nests; CWE-674). Its length is checked first, then each count as it grows
 * (CWE-400, CWE-770). Errors never quote the selector (CWE-117).
 */
import { DomBudgetError, DomSyntaxError } from "./errors.js";
import type { DomEnvBudget } from "./budget.js";
import { asciiLower, isAsciiSpace } from "./names.js";

/** One test an element must pass. */
export type Simple =
  | { readonly kind: "any" }
  | { readonly kind: "type"; readonly name: string; readonly lower: string }
  | { readonly kind: "id" | "class"; readonly name: string }
  | {
      readonly kind: "attribute";
      readonly name: string;
      /** `null` for `[name]`. */
      readonly value: string | null;
      /** `~=`: the value is one of the attribute's words. */
      readonly word: boolean;
    }
  | { readonly kind: "not"; readonly inner: Simple };

/**
 * A compound selector and how it joins the one before. A list is kept flat:
 * `first` and `last` mark where each complex selector starts and ends.
 */
export interface Compound {
  readonly tests: readonly Simple[];
  readonly first: boolean;
  /** Joined to the one before by `>`, not by a space. */
  readonly child: boolean;
  last: boolean;
}

/** Where the reader is. */
interface Cursor {
  readonly text: string;
  readonly operation: string;
  at: number;
}

function fail(cursor: Cursor): never {
  throw new DomSyntaxError(cursor.operation);
}

function skipSpace(cursor: Cursor): boolean {
  const from = cursor.at;
  while (isAsciiSpace(cursor.text.charCodeAt(cursor.at))) cursor.at++;
  return cursor.at > from;
}

/** Take `char` if it is next. */
function eat(cursor: Cursor, char: string): boolean {
  if (cursor.text[cursor.at] !== char) return false;
  cursor.at++;
  return true;
}

const isNewline = (char: string): boolean => char === "\n" || char === "\r" || char === "\f";

function hexDigit(unit: number): number {
  if (unit >= 0x30 && unit <= 0x39) return unit - 0x30;
  const letter = (unit | 0x20) - 0x61;
  return letter >= 0 && letter <= 5 ? letter + 10 : -1;
}

/** After a `\`: up to six hex digits and one space, or the character itself. */
function escaped(cursor: Cursor): string {
  const { text } = cursor;
  if (cursor.at >= text.length || isNewline(text[cursor.at])) return fail(cursor);
  let code = 0;
  let digits = 0;
  for (; digits < 6 && hexDigit(text.charCodeAt(cursor.at)) >= 0; digits++, cursor.at++) {
    code = code * 16 + hexDigit(text.charCodeAt(cursor.at));
  }
  if (digits === 0) return text[cursor.at++];
  if (!eat(cursor, "\r")) {
    if (isAsciiSpace(text.charCodeAt(cursor.at))) cursor.at++;
  } else eat(cursor, "\n");
  const invalid = code === 0 || code > 0x10ffff || (code >= 0xd800 && code <= 0xdfff);
  return String.fromCodePoint(invalid ? 0xfffd : code);
}

/** May this code unit start a CSS name? (`NaN`, past the end, may not.) */
function startsName(unit: number): boolean {
  const letter = (unit | 0x20) >= 0x61 && (unit | 0x20) <= 0x7a;
  return letter || unit === 0x5f || unit >= 0x80;
}

/** A CSS identifier, or a `SyntaxError`. */
function name(cursor: Cursor): string {
  const { text } = cursor;
  let out = "";
  const dash = eat(cursor, "-");
  if (dash) out = "-";
  const next = text.charCodeAt(cursor.at);
  if (!startsName(next) && text[cursor.at] !== "\\" && !(dash && text[cursor.at] === "-")) return fail(cursor);
  for (;;) {
    const unit = text.charCodeAt(cursor.at);
    if (startsName(unit) || (unit >= 0x30 && unit <= 0x39) || unit === 0x2d) out += text[cursor.at++];
    else if (eat(cursor, "\\")) out += escaped(cursor);
    else return out;
  }
}

/** A quoted string, after its opening quote. */
function quoted(cursor: Cursor, quote: string): string {
  const { text } = cursor;
  let out = "";
  for (;;) {
    if (cursor.at >= text.length) return fail(cursor);
    const char = text[cursor.at++];
    if (char === quote) return out;
    if (isNewline(char)) return fail(cursor);
    if (char !== "\\") out += char;
    else if (!isNewline(text[cursor.at] ?? "")) out += escaped(cursor);
    // A backslash before a line break joins the lines.
    else if (text[cursor.at++] === "\r") eat(cursor, "\n");
  }
}

/** After `[`. */
function attribute(cursor: Cursor): Simple {
  skipSpace(cursor);
  const called = name(cursor);
  skipSpace(cursor);
  if (eat(cursor, "]")) return { kind: "attribute", name: called, value: null, word: false };
  const word = eat(cursor, "~");
  if (!eat(cursor, "=")) return fail(cursor);
  skipSpace(cursor);
  const quote = cursor.text[cursor.at];
  const value = quote === '"' || quote === "'" ? (cursor.at++, quoted(cursor, quote)) : name(cursor);
  skipSpace(cursor);
  if (!eat(cursor, "]")) return fail(cursor);
  return { kind: "attribute", name: called, value, word };
}

/** One simple selector, or `null` if none starts here. */
function simple(cursor: Cursor): Simple | null {
  if (eat(cursor, "*")) return { kind: "any" };
  if (eat(cursor, "#")) return { kind: "id", name: name(cursor) };
  if (eat(cursor, ".")) return { kind: "class", name: name(cursor) };
  if (eat(cursor, "[")) return attribute(cursor);
  const { text, at } = cursor;
  if (!startsName(text.charCodeAt(at)) && text[at] !== "-" && text[at] !== "\\") return null;
  const tag = name(cursor);
  return { kind: "type", name: tag, lower: asciiLower(tag) };
}

/** After `:`. Only `not(simple)`. */
function negation(cursor: Cursor): Simple {
  if (asciiLower(cursor.text.slice(cursor.at, cursor.at + 4)) !== "not(") return fail(cursor);
  cursor.at += 4;
  skipSpace(cursor);
  const inner = simple(cursor) ?? fail(cursor);
  skipSpace(cursor);
  if (!eat(cursor, ")")) return fail(cursor);
  return { kind: "not", inner };
}

function compound(cursor: Cursor, max: number): Simple[] {
  const tests: Simple[] = [];
  for (;;) {
    let found: Simple | null = null;
    if (eat(cursor, ":")) found = negation(cursor);
    else {
      const next = cursor.text[cursor.at];
      // A type, or `*`, may only come first.
      if (tests.length === 0 || next === "#" || next === "." || next === "[") found = simple(cursor);
    }
    if (found === null) break;
    if (tests.length >= max) throw new DomBudgetError("maxSimplePerCompound", max);
    tests.push(found);
  }
  if (tests.length === 0) return fail(cursor);
  return tests;
}

/** Parse a selector list, or throw. `operation` names the caller in errors. */
export function parseSelector(text: string, budget: DomEnvBudget, operation: string): Compound[] {
  const { maxSelectorLength, maxSelectorsPerList, maxCompoundsPerSelector, maxSimplePerCompound } = budget;
  if (text.length > maxSelectorLength) throw new DomBudgetError("maxSelectorLength", maxSelectorLength);
  const cursor: Cursor = { text: text.split("\0").join("\ufffd"), operation, at: 0 };
  const found: Compound[] = [];
  let selectors = 0;
  do {
    if (++selectors > maxSelectorsPerList) throw new DomBudgetError("maxSelectorsPerList", maxSelectorsPerList);
    skipSpace(cursor);
    let compounds = 0;
    let child = false;
    for (;;) {
      if (++compounds > maxCompoundsPerSelector) {
        throw new DomBudgetError("maxCompoundsPerSelector", maxCompoundsPerSelector);
      }
      found.push({ tests: compound(cursor, maxSimplePerCompound), first: compounds === 1, child, last: false });
      const spaced = skipSpace(cursor);
      child = eat(cursor, ">");
      if (child) skipSpace(cursor);
      else if (!spaced || cursor.at >= cursor.text.length || cursor.text[cursor.at] === ",") break;
    }
    found[found.length - 1].last = true;
  } while (eat(cursor, ","));
  if (cursor.at < cursor.text.length) return fail(cursor);
  return found;
}

for (const helper of [fail, skipSpace, eat, isNewline, hexDigit, escaped, startsName, name, quoted]) {
  Object.freeze(helper);
}
for (const helper of [attribute, simple, negation, compound, parseSelector]) Object.freeze(helper);
