/**
 * unix-parser.ts -- The CLI Builder parser every tool here uses.
 *
 * === Why the tools need their own limits ===
 *
 * CLI Builder refuses a command line of more than 4096 arguments unless told
 * otherwise. That is a sensible default for most programs, and far too small
 * for a Unix tool: the shell expands a glob before the program starts, so
 *
 *     rm build/*.o
 *
 * in a large directory arrives as tens of thousands of arguments, and that is
 * ordinary use of `rm`, `ls`, `cat` and their like.
 *
 * The limits below follow what an operating system will pass to a new process
 * at all (`ARG_MAX`, 2 MiB on a typical Linux). They stay limits: the parser
 * still does bounded work. The other limits keep their defaults, among them
 * 32768 bytes for one argument, well above `PATH_MAX` (4096).
 *
 * One class rather than 56 copies of the numbers: a tool imports `Parser` from
 * here instead of from the library, and `tests/unix-parser.test.ts` checks that
 * every tool does.
 */

import {
  Parser as CliBuilderParser,
  type HelpResult,
  type ParseResult,
  type VersionResult,
} from "@coding-adventures/cli-builder";

export type { ParseResult };

/** What a Unix tool accepts on its command line. */
export const UNIX_ARGV_LIMITS = Object.freeze({
  /** 128 Ki arguments after the program name. */
  maxArgs: 131072,
  /** 2 MiB for all of them together. */
  maxArgvBytes: 2097152,
});

/** CLI Builder's `Parser` with the limits above. */
export class Parser extends CliBuilderParser {
  constructor(specFilePath: string, argv: string[]) {
    super(specFilePath, argv, { limits: UNIX_ARGV_LIMITS });
  }
}

// ---------------------------------------------------------------------------
// Reading what was parsed.
// ---------------------------------------------------------------------------
//
// `parse()` returns one of three things: help text, a version string, or a
// real invocation with flags and positional operands. A tool deals with the
// first two and then reads the third through the functions below, never by naming the fields itself.
//
// That rule exists because twelve tools once read `result.args`. The field is
// called `arguments`, so each of them silently ignored every file it was given
// (issue #23043). With the name written in one place, there is one place to
// get it right.

/** Anything `parse()` can return. */
export type Parsed = ParseResult | HelpResult | VersionResult;

/** Narrow to a real invocation, or say plainly that this is not one. */
function invocation(result: Parsed): ParseResult {
  if (!("arguments" in result)) {
    throw new Error("help and version results carry no flags or operands");
  }
  return result;
}

/**
 * The positional operands, by the argument ids of the tool's JSON spec.
 *
 *     cp.json: { "id": "sources", "variadic": true }
 *     cp a b d/   =>   operands(result).sources  is  ["a", "b", "d/"]
 *
 * A variadic argument that was given nothing is an empty array, not missing,
 * so test its `length` before falling back to a default.
 */
export function operands(result: Parsed): Readonly<Record<string, unknown>> {
  return invocation(result).arguments;
}

/**
 * The flags, by the flag ids of the tool's JSON spec.
 *
 * Their types depend on that spec, which the compiler cannot see, so each
 * value is left `any` for the tool to use as its spec declares.
 */
export function flagValues(result: Parsed): Readonly<Record<string, any>> {
  return invocation(result).flags;
}

/**
 * The ids of the flags that were typed, as opposed to filled in by a default.
 *
 * `flagValues()` cannot tell the two apart: a flag with a default in the spec
 * has a value either way.
 */
export function givenFlags(result: Parsed): ReadonlySet<string> {
  return new Set(invocation(result).explicitFlags);
}

// ---------------------------------------------------------------------------
// Dashes after the first operand.
// ---------------------------------------------------------------------------
//
// In `posix` parsing mode the first operand ends option parsing, so everything
// after it arrives as a *file name*:
//
//     chmod 666 -- f     GNU: "options end here"; here, a file called "--"
//     chmod 666 -v f     GNU: an option;          here, a file called "-v"
//
// A symbolic link planted as ./-- or ./-v would then be changed along with f.
// So the first "--" is dropped, and any other dash word before it is refused.

export interface FileOperands {
  files: string[];
  /** A dash word typed where only file names belong, or null. */
  late: string | null;
}

/**
 * Sort out the file operands. If the parser already ate a "--" before the
 * first operand (`chmod -- 666 -v`), everything after it is a file name.
 */
export function fileOperands(result: Parsed, argv: string[], files: string[]): FileOperands {
  const count = (list: unknown[]): number => list.filter((word) => word === "--").length;
  if (count(argv) > count(Object.values(operands(result)).flat())) return { files, late: null };
  const end = files.indexOf("--");
  const before = end < 0 ? files : files.slice(0, end);
  return {
    files: end < 0 ? files : [...before, ...files.slice(end + 1)],
    late: before.find((word) => word.startsWith("-")) ?? null,
  };
}

// ---------------------------------------------------------------------------
// Options a tool does not implement.
// ---------------------------------------------------------------------------
//
// Accepting an option and ignoring it is how `cp -t DIR` once copied its
// sources over each other. A tool that changes files lists what it does not
// do, and says so before touching anything.

/**
 * The first of `unsupported` (flag id -> how the user typed it) that was
 * given, as a message; null if none was.
 */
export function unsupportedOption(
  given: ReadonlySet<string>,
  unsupported: Readonly<Record<string, string>>,
): string | null {
  const id = Object.keys(unsupported).find((key) => given.has(key));
  return id === undefined ? null : `option ${unsupported[id]} is not supported (see #23066)`;
}
