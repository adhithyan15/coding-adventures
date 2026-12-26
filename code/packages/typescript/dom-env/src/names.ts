/**
 * # Names and strings, checked one code unit at a time
 *
 * BR05 §3 forbids regular expressions on input (CWE-1333), so these are plain
 * loops: the cost is the length of the string, and nothing backtracks.
 *
 * ## What is a name?
 *
 * | | allowed |
 * |---|---|
 * | first unit of an element name | ASCII letter, `_`, or any non-ASCII |
 * | any later unit, and all of an attribute name | anything except the list below |
 * | never | controls and space (U+0000–U+0020), U+007F–U+009F, `"` `'` `/` `<` `=` `>` `` ` ``, lone surrogates |
 *
 * That is what keeps a name from ever looking like markup: a serializer that
 * writes `<name attr=…>` cannot be escaped from by the name itself (CWE-79,
 * CWE-20). It is a little stricter than the DOM standard.
 */
import { DomBudgetError, DomError } from "./errors.js";
import type { DomEnvBudget } from "./budget.js";

const FORBIDDEN = Object.freeze(new Set([0x22, 0x27, 0x2f, 0x3c, 0x3d, 0x3e, 0x60]));

/**
 * The UTF-8 length of `text`, counted without allocating a copy, and no
 * further than just past `limit`. A surrogate pair is 4 bytes; a lone
 * surrogate is encoded as U+FFFD, 3 bytes.
 */
export function utf8LengthUpTo(text: string, limit: number): number {
  let bytes = 0;
  for (let i = 0; i < text.length && bytes <= limit; i++) {
    const unit = text.charCodeAt(i);
    if (unit < 0x80) bytes += 1;
    else if (unit < 0x800) bytes += 2;
    else if (unit >= 0xd800 && unit <= 0xdbff && (text.charCodeAt(i + 1) & 0xfc00) === 0xdc00) {
      bytes += 4;
      i++;
    } else bytes += 3;
  }
  return bytes;
}

/** Throw unless `text` fits in the named byte limit; return it. */
export function withinBytes(
  text: string,
  budget: DomEnvBudget,
  limit: "maxNameBytes" | "maxValueBytes" | "maxTextBytes",
): string {
  const max = budget[limit];
  if (utf8LengthUpTo(text, max) > max) throw new DomBudgetError(limit, max);
  return text;
}

function checkUnits(name: string, operation: string): void {
  if (name.length === 0) throw new DomError("InvalidCharacterError", operation);
  for (let i = 0; i < name.length; i++) {
    const unit = name.charCodeAt(i);
    if (unit <= 0x20 || (unit >= 0x7f && unit <= 0x9f) || FORBIDDEN.has(unit)) {
      throw new DomError("InvalidCharacterError", operation);
    }
    if (unit >= 0xd800 && unit <= 0xdfff) {
      // A high surrogate must be followed by a low one; a low one alone is bad.
      if (unit > 0xdbff || (name.charCodeAt(i + 1) & 0xfc00) !== 0xdc00) {
        throw new DomError("InvalidCharacterError", operation);
      }
      i++;
    }
  }
}

/** A checked attribute name. */
export function attributeName(name: string, budget: DomEnvBudget): string {
  withinBytes(name, budget, "maxNameBytes");
  checkUnits(name, "attribute name");
  return name;
}

/** A checked element name: an attribute name with a stricter first unit. */
export function elementName(name: string, budget: DomEnvBudget): string {
  withinBytes(name, budget, "maxNameBytes");
  checkUnits(name, "element name");
  const first = name.charCodeAt(0);
  const letter = (first | 0x20) >= 0x61 && (first | 0x20) <= 0x7a;
  if (!letter && first !== 0x5f && first < 0x80) {
    throw new DomError("InvalidCharacterError", "element name");
  }
  return name;
}

/**
 * ASCII-only case folding. `toLowerCase` also folds non-ASCII letters, so the
 * Kelvin sign would become `k` and two different names would compare equal
 * (CWE-178).
 */
function foldAscii(text: string, from: number, to: number, shift: number): string {
  let out = "";
  for (let i = 0; i < text.length; i++) {
    const unit = text.charCodeAt(i);
    out += String.fromCharCode(unit >= from && unit <= to ? unit + shift : unit);
  }
  return out;
}

export const asciiLower = (text: string): string => foldAscii(text, 0x41, 0x5a, 32);
export const asciiUpper = (text: string): string => foldAscii(text, 0x61, 0x7a, -32);

/** The DOM standard's ASCII whitespace: tab, LF, FF, CR, space. */
export function isAsciiSpace(unit: number): boolean {
  return unit === 0x20 || unit === 0x09 || unit === 0x0a || unit === 0x0c || unit === 0x0d;
}

/** The distinct whitespace-separated words of `text`, in first-seen order. */
export function words(text: string): string[] {
  const found = new Set<string>();
  let start = 0;
  for (let i = 0; i <= text.length; i++) {
    if (i === text.length || isAsciiSpace(text.charCodeAt(i))) {
      if (i > start) found.add(text.slice(start, i));
      start = i + 1;
    }
  }
  return [...found];
}

for (const exported of [utf8LengthUpTo, withinBytes, attributeName, elementName, asciiLower, asciiUpper, isAsciiSpace, words]) {
  Object.freeze(exported);
}

/** WebIDL: an argument that is left out, unlike `undefined`, is a `TypeError`. */
export function requireArgument(given: number, operation: string): void {
  if (given === 0) throw new TypeError(`dom-env ${operation}: an argument is required`);
}
Object.freeze(requireArgument);

/**
 * The HTML rules for parsing an integer: ASCII whitespace, a sign, digits, and
 * whatever follows is ignored. `null` if there are no digits or the result is
 * outside 32 bits. A plain loop, no regular expression (CWE-1333).
 */
export function parseInteger(value: string): number | null {
  let i = 0;
  while (i < value.length && " \t\n\f\r".includes(value[i])) i++;
  const sign = value[i] === "-" ? -1 : 1;
  if (value[i] === "-" || value[i] === "+") i++;
  let digits = 0;
  let result = 0;
  for (; value[i] >= "0" && value[i] <= "9" && result <= 0x80000000; i++, digits++) {
    result = result * 10 + (value.charCodeAt(i) - 48);
  }
  const signed = sign * result;
  return digits > 0 && signed >= -0x80000000 && signed <= 0x7fffffff ? signed + 0 : null;
}
Object.freeze(parseInteger);
