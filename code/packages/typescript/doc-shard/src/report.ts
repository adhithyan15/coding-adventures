// ---------------------------------------------------------------------------
// report.ts — making repository-controlled text safe to print, and the shape
// check every document path passes first.
//
// Copied from `human-language-data` (`constants.ts` and `manifest-path.ts`)
// when doc-shard became its own package (REPO01 1a). The curriculum keeps its
// own copies, which its other CLIs use; this package must not depend on the
// curriculum, so it carries the two functions it needs. The comments below
// are the originals, because the reasoning is the same here.
// ---------------------------------------------------------------------------

import { isAbsolute } from "node:path";

/**
 * Strip control characters from a corpus-derived string before it reaches a
 * report line.
 *
 * WHY THIS EXISTS
 *
 * Every gate in this package interpolates author-written ids and messages into
 * lines written to stdout: lesson ids, node ids, root slugs, finding text. A
 * lesson id carrying an ANSI escape rewrites its own line in a terminal, so a
 * crafted id can erase the very defect line a reviewer is reading to decide
 * whether the corpus is sound. These reports exist to make problems visible; a
 * report that can be edited by its own subject does not.
 *
 * Removed rather than escaped. The reports are read by humans, not parsed, so a
 * visible \u001b adds noise without adding information, and the case that
 * matters is a string that should never have carried a control character at
 * all. Tab and newline are kept: they are ordinary layout, and the render
 * helpers control their own line breaks.
 */
export function stripControlCharacters(value: string): string {
  return value.replace(
    // C0, C1 -- and the INVISIBLE FORMATTING characters, which are neither.
    //
    // The C0/C1 ranges were enough while every caller passed a filename. They
    // stopped being enough when `assertAnswerKeyParse` began printing a line of
    // FILE CONTENT into a CI message, which is a far wider door: U+202E
    // (RIGHT-TO-LEFT OVERRIDE) reverses the rendering of everything after it in
    // most terminals and log viewers, so a crafted table row can make the tail
    // of the gate's own failure message read as something else --
    //
    //     first "| 1 | a | b | <U+202E>detcejer swor elbat 0"
    //
    // -- which renders as though the message said no rows were rejected. It
    // cannot break onto a second line, so this is presentation spoofing rather
    // than log forgery, and the same Trojan-Source class that CVE-2021-42574
    // named for source code. The isolates and embeddings (U+2066-U+2069,
    // U+202A-U+202E), the bidi marks (U+200E, U+200F, U+061C), and the
    // invisible spaces (U+200B, U+00AD, U+180E, U+FEFF) go with it.
    //
    // U+2028 and U+2029 are here too, and they are the reason a first draft of
    // this was incomplete. `JSON.stringify` does NOT escape them -- verified,
    // `JSON.stringify("\u2028").includes("\\u2028")` is false -- so the quoting
    // layer that this function's docstring leans on to stop a forged second log
    // line does not stop these two, which ARE line terminators. That is the
    // exact failure the docstring claims to close.
    //
    // U+200C and U+200D are deliberately NOT here. ZWNJ is ORTHOGRAPHICALLY
    // REQUIRED in Persian and Urdu -- `می‌رود` strips to `میرود`, a different
    // word -- and ZWJ likewise in Devanagari conjuncts. This repo has persian,
    // urdu, hindi, marathi, marwadi and sanskrit tracks. Every caller of this
    // function is display-only today, so stripping them would corrupt no data,
    // but it would print two distinct lexemes identically in
    // `mock-stem-coverage-cli` and `root-ledger` -- and a strip that makes
    // different words look the same is the same class of harm as a bidi
    // override, pointed the other way.
    /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u00ad\u061c\u180e\u200b\u200e\u200f\u2028\u2029\u202a-\u202e\u2066-\u2069\ufeff]/g,
    "",
  );
}

/**
 * A FILESYSTEM-derived name, made safe to print into a CI log.
 *
 * `stripControlCharacters` is the right tool for a corpus-derived *string*; this
 * is the right tool for a corpus-derived *filename*, and the difference is one
 * character. The strip deliberately KEEPS `\n` and `\t` — they are ordinary
 * layout, and the render helpers own their own line breaks — but a filename is
 * printed inside a one-line message, so a name containing a newline forges a
 * whole extra log line. That is the same attack one level up: instead of
 * rewriting its own line, the name adds a line that was never emitted.
 *
 * On Linux every byte except `/` and NUL is legal in a filename, and git tracks
 * such names as ordinary blobs, so a pull request can commit one. Anything that
 * reads a directory and reports what it found is therefore printing
 * branch-controlled bytes onto a maintainer's runner.
 *
 * THE ORDER IS STRIP THEN QUOTE, and it is not interchangeable even though both
 * orders happen to be safe on today's inputs. `JSON.stringify` escapes only
 * `< 0x20`, `"` and `\` — it does NOT cover DEL (0x7F) or the C1 range
 * (0x80–0x9F), which some terminals still act on. Quoting first would therefore
 * lean on the serializer as the security control, and be safe only because the
 * strip mopped up afterwards. Stripping first gives each layer exactly one job:
 * the strip removes what a terminal would execute, the quote removes what a log
 * reader would mis-parse. It also matches `stripControlCharacters`' own rule —
 * remove rather than escape, because a visible escape adds noise without adding
 * information.
 *
 * The quoting has a second, duller payoff that is how most people actually meet
 * this function: a name with leading or trailing spaces is otherwise invisible
 * in the message, which is how somebody hits this by accident rather than on
 * purpose.
 */
export function reportableFilename(name: string): string {
  return JSON.stringify(stripControlCharacters(name));
}

/** `D:\evil.tex`, `d:/evil.tex` — a drive-relative or drive-absolute path. */
const DRIVE_QUALIFIED = /^[A-Za-z]:/;

/** `\\server\share\evil.tex`, `//server/share/evil.tex` — a UNC path. */
const UNC = /^[\\/]{2}/;

/**
 * Throw unless `relative` is a plain relative path.
 *
 * `isAbsolute` alone is not enough: it is platform-dependent, so a POSIX CI box
 * would not recognise `D:\evil.tex` as absolute and would happily pass it to a
 * Windows developer's manifest check later. Both extra patterns are therefore
 * applied on every platform, so the rule a manifest must satisfy is the same
 * everywhere the manifest is read.
 *
 * @param relative the raw manifest value
 * @param message  what to say when it is rejected; the caller owns the wording
 *                 so the existing per-CLI error text is preserved
 */
export function assertRelativeManifestPath(relative: string, message: string): void {
  if (isAbsolute(relative) || DRIVE_QUALIFIED.test(relative) || UNC.test(relative)) {
    throw new Error(message);
  }
}
