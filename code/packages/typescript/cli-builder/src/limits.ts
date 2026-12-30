/**
 * limits.ts — how much input CLI Builder is willing to work on.
 *
 * === Why limits at all? ===
 *
 * Both of the things this library reads can come from someone else: the
 * arguments from whoever runs the program, and the spec from whoever wrote a
 * plug-in or a generated tool. With no limit, one 100 000-character unknown
 * flag held a parse for 14 seconds, and a deeply nested spec overflowed the
 * stack (CWE-400, CWE-674; issue #22609).
 *
 * The defaults are the numbers of section 4 of the contract
 * (`code/specs/contracts/cli-builder/`). They sit far above the largest spec
 * in this repository. A program with a real need can raise one:
 *
 *     new Parser(spec, argv, { limits: { maxArgs: 100000 } });
 *
 * | limit                 | default | what it counts                       |
 * |-----------------------|---------|--------------------------------------|
 * | maxSpecBytes          |  262144 | bytes of spec text (UTF-8)           |
 * | maxJsonDepth          |      32 | nested objects and lists             |
 * | maxStringBytes        |    1024 | any spec string, descriptions too    |
 * | maxNameBytes          |      64 | ids, flag names, command names       |
 * | maxCommandDepth       |       8 | commands inside commands             |
 * | maxCommands           |     512 | commands in the whole spec           |
 * | maxFlagsPerScope      |     256 | flags visible at one place           |
 * | maxFlags              |    2048 | flags in the whole spec              |
 * | maxArgumentsPerScope  |      32 | positional arguments of one command  |
 * | maxEnumValues         |      64 | entries of one `enum_values`         |
 * | maxAliases            |      16 | aliases of one command or long flag  |
 * | maxIdReferences       |      64 | entries of one `requires` and such   |
 * | maxExclusiveGroups    |      32 | groups of one scope                  |
 * | maxArgs               |    4096 | arguments after the program name     |
 * | maxArgBytes           |   32768 | bytes of one argument                |
 * | maxArgvBytes          | 1048576 | bytes of all arguments               |
 * | maxDiagnostics        |      16 | parse errors reported at once        |
 * | maxSuggestionBytes    |      66 | longest token offered a suggestion   |
 * | maxSuggestionCandidates |  1024 | names compared for one suggestion    |
 *
 * The last three bound the cost of "Did you mean?". Edit distance costs
 * token length times name length for each candidate, so the worst case of one
 * parse is maxDiagnostics x maxSuggestionCandidates x 67 x 67 table cells,
 * however long the command line is.
 *
 * @module limits
 */

import { CliBuilderError } from "./errors.js";

/** Every limit, with its meaning in the table above. */
export interface Limits {
  maxSpecBytes: number;
  maxJsonDepth: number;
  maxStringBytes: number;
  maxNameBytes: number;
  maxCommandDepth: number;
  maxCommands: number;
  maxFlagsPerScope: number;
  maxFlags: number;
  maxArgumentsPerScope: number;
  maxEnumValues: number;
  maxAliases: number;
  maxIdReferences: number;
  maxExclusiveGroups: number;
  maxArgs: number;
  maxArgBytes: number;
  maxArgvBytes: number;
  maxDiagnostics: number;
  maxSuggestionBytes: number;
  maxSuggestionCandidates: number;
}

/** The defaults. Frozen: they are shared by every parser in the process. */
export const DEFAULT_LIMITS: Readonly<Limits> = Object.freeze({
  maxSpecBytes: 262144,
  maxJsonDepth: 32,
  maxStringBytes: 1024,
  maxNameBytes: 64,
  maxCommandDepth: 8,
  maxCommands: 512,
  maxFlagsPerScope: 256,
  maxFlags: 2048,
  maxArgumentsPerScope: 32,
  maxEnumValues: 64,
  maxAliases: 16,
  maxIdReferences: 64,
  maxExclusiveGroups: 32,
  maxArgs: 4096,
  maxArgBytes: 32768,
  maxArgvBytes: 1048576,
  maxDiagnostics: 16,
  maxSuggestionBytes: 66,
  maxSuggestionCandidates: 1024,
});

/**
 * Two limits guard the call stack, so they cannot be raised without end: the
 * loader recurses once per command level, and help prints a `default` with a
 * function that recurses once per list level.
 */
const CEILINGS: Partial<Limits> = { maxCommandDepth: 64, maxJsonDepth: 256 };

/**
 * Merge a caller's overrides into the defaults. TypeScript's types are gone
 * at run time, so each value is checked: a typo, `NaN` or `-1` must not
 * quietly turn a limit off.
 */
export function resolveLimits(overrides: Partial<Limits> = {}): Readonly<Limits> {
  const limits: Limits = { ...DEFAULT_LIMITS };
  for (const [name, value] of Object.entries(overrides)) {
    if (!Object.hasOwn(DEFAULT_LIMITS, name)) {
      throw new CliBuilderError(`Unknown limit ${JSON.stringify(name)}`);
    }
    if (value === undefined) continue;
    const key = name as keyof Limits;
    const ceiling = CEILINGS[key] ?? Number.MAX_SAFE_INTEGER;
    // At least 1: with no diagnostics at all, an error would look like success.
    if (!Number.isSafeInteger(value) || value < 1 || value > ceiling) {
      throw new CliBuilderError(`Limit ${name} must be an integer from 1 to ${ceiling}`);
    }
    limits[key] = value;
  }
  return Object.freeze(limits);
}

/** Is there a high surrogate at `i` with its low half after it? */
function isPairAt(text: string, i: number): boolean {
  const high = text.charCodeAt(i);
  const low = text.charCodeAt(i + 1); // NaN at the end, which fails both tests
  return high >= 0xd800 && high <= 0xdbff && low >= 0xdc00 && low <= 0xdfff;
}

/** Keep at most `limit` UTF-16 code units without cutting a surrogate pair. */
export function utf16Prefix(text: string, limit: number): string {
  return text.slice(0, isPairAt(text, limit - 1) ? limit - 1 : limit);
}

/**
 * The number of bytes `text` takes in UTF-8, counted no further than needed:
 * the result is exact up to `stopAfter`, and otherwise just says "more".
 *
 *     U+0000..U+007F    1 byte        U+0800..U+FFFF     3 bytes
 *     U+0080..U+07FF    2 bytes       above U+FFFF       4 bytes (two units)
 *
 * A surrogate with no partner is written as U+FFFD, which takes 3 bytes.
 */
export function utf8Length(text: string, stopAfter: number): number {
  // Every code unit takes at least one byte, so a long string needs no walk.
  if (text.length > stopAfter) return text.length;
  let bytes = 0;
  for (let i = 0; i < text.length && bytes <= stopAfter; i++) {
    const unit = text.charCodeAt(i);
    if (unit < 0x80) bytes += 1;
    else if (unit < 0x800) bytes += 2;
    else if (isPairAt(text, i)) {
      bytes += 4;
      i++; // the low half is counted
    } else bytes += 3;
  }
  return bytes;
}
