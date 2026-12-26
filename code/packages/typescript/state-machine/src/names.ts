/**
 * What a name may be, how big it may be, and how names are ordered.
 *
 * States, symbols, stack symbols, modes, triggers and action names all come
 * from whoever built the machine, so all of them are checked the same way
 * (the Warrant contract, "Names"):
 *
 *     - a string, not empty, without NUL, and well-formed (no lone surrogate,
 *       which has no UTF-8 spelling);
 *     - at most MAX_NAME_BYTES bytes of UTF-8;
 *     - all the names of one definition together at most
 *       MAX_DEFINITION_BYTES, counting every occurrence.
 *
 * The second limit matters because a name is copied into keys, merged names
 * and drawings: without it a small machine with huge names is a huge machine.
 *
 * === Byte order, not UTF-16 order ===
 *
 * JavaScript's default sort compares UTF-16 code units. The contract sorts by
 * the unsigned bytes of UTF-8, so that every language gives the same answer.
 * The two disagree only above U+D7FF:
 *
 *     name          UTF-16 units     UTF-8 bytes
 *     "\uFFFD"      FFFD             EF BF BD
 *     "\u{1F600}"   D83D DE00        F0 9F 98 80
 *     sorted        emoji first      U+FFFD first   <- ours
 *
 * UTF-8 byte order is the same as code point order, so we compare code points
 * and never have to encode anything.
 *
 * @module names
 */

import { SmError, StateMachineError } from "./errors.js";

/** The most UTF-8 bytes one name may have (`max_name_bytes`). */
export const MAX_NAME_BYTES = 4096;

/** The most UTF-8 bytes all names of one definition may have together. */
export const MAX_DEFINITION_BYTES = 4_194_304;

/** A lone half of a surrogate pair. With the `u` flag, pairs do not match. */
const LONE_SURROGATE = /[\uD800-\uDFFF]/u;

/** The number of bytes `text` takes in UTF-8. */
export function utf8Length(text: string): number {
  let bytes = 0;
  for (let i = 0; i < text.length; i++) {
    const unit = text.charCodeAt(i);
    if (unit < 0x80) {
      bytes += 1;
    } else if (unit < 0x800) {
      bytes += 2;
    } else if (unit >= 0xd800 && unit <= 0xdfff) {
      bytes += 2; // half of a four-byte pair
    } else {
      bytes += 3;
    }
  }
  return bytes;
}

/** Compare two names by their UTF-8 bytes. For use with `Array.sort`. */
export function compareUtf8(a: string, b: string): number {
  for (let i = 0; i < a.length && i < b.length; ) {
    const left = a.codePointAt(i)!;
    const right = b.codePointAt(i)!;
    if (left !== right) {
      return left - right;
    }
    i += left > 0xffff ? 2 : 1;
  }
  return a.length - b.length;
}

/**
 * Counts the names of one definition and refuses it when they get too big.
 *
 * `declare` is for the place where a name is introduced (the list of states,
 * say) and checks everything about it. `count` is for a later *reference* to a
 * name already declared (the source of a rule): it only adds its size.
 */
export class NameBudget {
  private _bytes = 0;

  /** The bytes counted so far. */
  get bytes(): number {
    return this._bytes;
  }

  /** Add `bytes` to the total. */
  add(bytes: number): void {
    this._bytes += bytes;
    if (this._bytes > MAX_DEFINITION_BYTES) {
      throw new StateMachineError(
        SmError.DEFINITION_LIMIT_EXCEEDED,
        `The names of a definition must not exceed ${MAX_DEFINITION_BYTES} bytes together`,
      );
    }
  }

  /** Count one more occurrence of a declared name. */
  count(name: string): void {
    this.add(utf8Length(name));
  }

  /**
   * Check a new name and count it.
   *
   * @param kind - What the name is ("State", ...), for the fixed message.
   * @param name - The name itself; it never goes into a message.
   */
  declare(kind: string, name: string): void {
    const refuse = (code: SmError, what: string): never => {
      throw new StateMachineError(code, `${kind} names ${what}`, name);
    };
    if (typeof name !== "string") {
      refuse(SmError.INVALID_NAME, "must be strings");
    }
    // Every UTF-16 unit is at least one byte, so a very long string is refused
    // without walking it.
    const bytes =
      name.length > MAX_NAME_BYTES ? Infinity : utf8Length(name);
    if (bytes > MAX_NAME_BYTES) {
      refuse(
        SmError.NAME_LIMIT_EXCEEDED,
        `must not exceed ${MAX_NAME_BYTES} bytes`,
      );
    }
    this.add(bytes);
    if (name === "") {
      refuse(SmError.INVALID_NAME, "must not be empty");
    }
    if (name.includes("\0")) {
      refuse(SmError.INVALID_NAME, "must not contain NUL");
    }
    if (LONE_SURROGATE.test(name)) {
      refuse(SmError.INVALID_NAME, "must be well-formed Unicode");
    }
  }

  /** {@link declare} each of `names`. */
  declareAll(kind: string, names: Iterable<string>): void {
    for (const name of names) {
      this.declare(kind, name);
    }
  }
}
