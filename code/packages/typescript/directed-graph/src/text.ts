/**
 * text.ts -- what a name is, how big it is, and how names are ordered
 * ===================================================================
 *
 * The contract treats every name, label and property key as UTF-8 BYTES
 * (section 3). A JavaScript string is UTF-16, so this module does the three
 * conversions the rest of the package needs, without ever encoding anything:
 *
 * 1. **Is this a valid name?** Between 1 and `max` bytes of well-formed
 *    UTF-8, with none of these characters:
 *
 *        U+0000..U+001F   C0 controls (NUL, tab, line feed, escape, ..)
 *        U+007F..U+009F   DEL and the C1 controls
 *        U+2028, U+2029   line and paragraph separators
 *
 *    "Well-formed" rules out a LONE SURROGATE: half of a UTF-16 pair with no
 *    partner. It has no UTF-8 spelling at all, so it cannot be a name in any
 *    other language's implementation either.
 *
 *    Everything else is data. `"__proto__"`, `"constructor"`, `"a b"`, a
 *    quote or a semicolon are ordinary names (CWE-1321, CWE-74): the package
 *    keeps names in `Map`s, never as object keys, so no name can reach a
 *    prototype.
 *
 * 2. **How many UTF-8 bytes is it?** Counted from the UTF-16 units:
 *
 *        unit            UTF-8 bytes
 *        < 0x80          1
 *        < 0x800         2
 *        a surrogate     2   (each half of a pair; the pair is 4)
 *        otherwise       3
 *
 * 3. **Which comes first?** The contract orders by unsigned UTF-8 bytes,
 *    which is the same as code point order. JavaScript's `<` compares UTF-16
 *    code units instead, and the two disagree above U+D7FF:
 *
 *        name          UTF-16 units    UTF-8 bytes
 *        "\uFFFD"      FFFD            EF BF BD
 *        "\u{1F600}"   D83D DE00       F0 9F 98 80
 *        `<` says      emoji first     contract: U+FFFD first
 *
 *    `compareText` walks code points, so every language agrees.
 */

import { InvalidNameError } from "./errors.js";

/** A character no name or label may hold (section 3). The `u` flag keeps a
 * surrogate PAIR from matching the lone-surrogate class below. */
// eslint-disable-next-line no-control-regex
const FORBIDDEN = /[\u0000-\u001f\u007f-\u009f\u2028\u2029]|[\ud800-\udfff]/u;

/** The number of bytes `text` takes in UTF-8. A surrogate pair is one
 * four-byte character; a LONE surrogate is written as U+FFFD, three bytes,
 * so it counts three (counting it two let a budget be passed by a third).
 * Not a string: InvalidNameError. */
export function utf8Length(text: string): number {
  if (typeof text !== "string") throw new InvalidNameError();
  let bytes = 0;
  for (let i = 0; i < text.length; i++) {
    const unit = text.charCodeAt(i);
    if (unit < 0x80) bytes += 1;
    else if (unit < 0x800) bytes += 2;
    else if (unit >= 0xd800 && unit <= 0xdbff && isLow(text.charCodeAt(i + 1))) {
      bytes += 4; // a pair
      i += 1;
    } else bytes += 3; // the rest of the BMP, and a lone surrogate
  }
  return bytes;
}

const isLow = (unit: number): boolean => unit >= 0xdc00 && unit <= 0xdfff;

/** True when `text` is a string of 1..`max` UTF-8 bytes with no forbidden
 * character and no lone surrogate. */
export function isValidName(text: unknown, max: number): text is string {
  if (typeof text !== "string" || text.length === 0) return false;
  // `max` is compared as a number only: a Symbol or an object with a
  // throwing `valueOf` must not reach `>`.
  if (typeof max !== "number") return false;
  // Every UTF-16 unit is at least one byte, so a string with more units than
  // `max` is too long before we look at it any further.
  if (text.length > max) return false;
  if (FORBIDDEN.test(text)) return false;
  return utf8Length(text) <= max;
}

/** True when `text` is well-formed (no lone surrogate). Property VALUES may
 * hold any character, control characters included, but must be text that
 * has a UTF-8 spelling. */
export function isWellFormed(text: string): boolean {
  return !/[\ud800-\udfff]/u.test(text);
}

/** Compares two strings by code point, which is UTF-8 byte order. For use
 * with `Array.prototype.sort`. */
export function compareText(a: string, b: string): number {
  if (typeof a !== "string" || typeof b !== "string") throw new InvalidNameError();
  const n = Math.min(a.length, b.length);
  for (let i = 0; i < n; i++) {
    const x = a.charCodeAt(i);
    const y = b.charCodeAt(i);
    if (x === y) continue;
    // Below the surrogates, and between two surrogates, UTF-16 order is code
    // point order. Only when exactly one side is a surrogate does a high code
    // point (a pair, U+10000 and up) sort below U+E000..U+FFFF in UTF-16 when
    // it should sort above.
    const xs = x >= 0xd800 && x <= 0xdfff;
    const ys = y >= 0xd800 && y <= 0xdfff;
    if (xs !== ys && Math.max(x, y) >= 0xe000) return xs ? 1 : -1;
    return x - y;
  }
  return a.length - b.length;
}

/** `xs` sorted in canonical order (a new array). */
export function sortedText(xs: Iterable<string>): string[] {
  return Array.from(xs).sort(compareText);
}
