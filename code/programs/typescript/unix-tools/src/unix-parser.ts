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

import { basename } from "node:path";

import {
  Parser as CliBuilderParser,
  ParseErrors,
  type HelpResult,
  type ParseResult,
  type VersionResult,
} from "@coding-adventures/cli-builder";
import { printable, quoteaf } from "./quote.js";


export type { ParseResult };

/** What a Unix tool accepts on its command line. */
export const UNIX_ARGV_LIMITS = Object.freeze({
  /** 128 Ki arguments after the program name. */
  maxArgs: 131072,
  /** 2 MiB for all of them together. */
  maxArgvBytes: 2097152,
});

// ---------------------------------------------------------------------------
// Names that Node could not decode (#24007).
// ---------------------------------------------------------------------------
//
// A Unix file name is a string of *bytes*. Node hands a program its arguments
// as text, decoded as UTF-8, and puts U+FFFD wherever the bytes are not:
//
//     typed:     rm $'caf\xe9'       the bytes  63 61 66 e9
//     received:  "caf\uFFFD"
//     reopened:  63 61 66 ef bf bd   some OTHER file, perhaps a real one
//
// The original bytes are gone, so the only safe answer is to refuse. A name
// that really does hold U+FFFD is refused as well: nothing here can tell the
// two apart, and that name is rare.
//
// The check lives in `parse()`, which every tool calls before it does
// anything, so a refused command line opens, creates and changes nothing. It
// is reported like any other usage error, with the tool's own exit status.
//
// Every operand and string option is taken to be a name unless it is listed
// below as text, so a new tool or option is covered without being remembered.
// Words that `env` and `xargs` hand on to another program count as names, and
// so does `xargs -d`: standard input is decoded the same lossy way, so a raw
// delimiter byte would split at every byte that was not UTF-8, naming files
// nobody listed.
//
// A possible later enhancement is to recover the raw bytes and use them end to
// end. Node offers no portable way to do that for arguments today.

/** By tool: the ids, in its JSON spec, whose values are never file names. */
export const TEXT_OPERANDS: Readonly<Record<string, readonly string[]>> = Object.freeze({
  cut: Object.freeze(["delimiter", "output_delimiter"]),
  comm: Object.freeze(["output_delimiter"]),
  echo: Object.freeze(["strings"]),
  grep: Object.freeze(["pattern", "regexp"]),
  join: Object.freeze(["empty", "separator"]),
  nl: Object.freeze(["number_separator", "section_delimiter"]),
  paste: Object.freeze(["delimiters"]),
  seq: Object.freeze(["separator", "format"]),
  sort: Object.freeze(["field_separator"]),
  tr: Object.freeze(["set1", "set2"]),
  xargs: Object.freeze(["eof", "replace"]),
  yes: Object.freeze(["string"]),
});

/** Did decoding put U+FFFD in this name, so that it names something else? */
export function isLossy(name: string): boolean {
  return name.includes("\uFFFD");
}

/** A lossy name as a message shows it: controls and U+FFFD escaped. */
export function shownLossy(name: string): string {
  return quoteaf(name).replaceAll("\uFFFD", "\\u{FFFD}");
}

/** The one wording for a refused name, wherever it came from. */
export function lossyNameMessage(name: string): string {
  return `unsupported file name (not UTF-8): ${shownLossy(name)}`;
}

// Names also arrive as data: from standard input, a directory, an archive.
// Those are checked where they are read (#24028). The environment is one more
// list of them. A program that is started receives it re-encoded, and reads
// much of it as names: PATH, LD_*, BASH_ENV, ENV, PYTHONPATH and so on. No
// list of those could be kept complete, so with any variable lossy, in its
// name or its value, nothing is started.

/**
 * Why nothing may be started with this environment, or null if it may. The
 * variable is named; its value, which may be a secret, is not shown.
 */
export function lossyEnvironment(
  environment: Readonly<Record<string, string | undefined>>,
): string | null {
  const found = Object.entries(environment).find(
    ([name, value]) => isLossy(name) || (value !== undefined && isLossy(value)),
  );
  return found === undefined
    ? null
    : `unsupported environment variable (not UTF-8): ${shownLossy(found[0])}`;
}

/**
 * Deal with one refused name met part way through a walk: tell `refuse`, or,
 * with nobody to tell, throw. It is never passed over in silence.
 */
export function refuseName(refuse: ((message: string) => void) | undefined, name: string): void {
  const message = lossyNameMessage(name);
  if (refuse === undefined) throw new Error(message);
  refuse(message);
}

// The working directory is decoded the same way. A relative path handed to the
// kernel is still resolved in the right directory, but a path *built* from
// `cwd()` (which `path.resolve`, `path.relative` and `fs.realpathSync` all do
// with a relative one) leads to the look-alike. So a tool that needs the
// working directory as text asks for it here.

/** The working directory from `cwd`, or an error if its name was not decoded. */
export function workingDirectory(cwd: () => string): string {
  const here = cwd();
  if (isLossy(here)) {
    throw new Error(`unsupported working directory (not UTF-8): ${shownLossy(here)}`);
  }
  return here;
}

/** One message for each name among `result`'s values that holds U+FFFD. */
function lossyNames(tool: string, result: ParseResult): string[] {
  const text = new Set(TEXT_OPERANDS[tool] ?? []);
  // `grep -e x FILE`: there is no pattern operand, so the first one is a file.
  if (tool === "grep" && result.explicitFlags.some((id) => id === "regexp" || id === "file")) {
    text.delete("pattern");
  }
  return Object.entries({ ...result.flags, ...result.arguments })
    .filter(([id]) => !text.has(id))
    .flatMap(([, value]) => [value].flat())
    .filter((word): word is string => typeof word === "string" && isLossy(word))
    .map(lossyNameMessage);
}

// CLI Builder refuses an empty word wherever a string is wanted. GNU `du` and
// `realpath` answer for one in their own words, and `realpath` goes on to the
// other operands, so for them it has to get through. It is stood in for by a
// NUL, which no real argument can hold, and the NUL is taken out again.

const EMPTY_NAMES: ReadonlySet<string> = new Set(["du", "realpath"]);

/** `""`, and the value of `--relative-to=` or `--relative-base=`, marked. */
const markEmpty = (word: string): string =>
  word === "" || /^--relative-[a-z]*=$/.test(word) ? `${word}\0` : word;

const unmarkEmpty = (value: unknown): unknown => {
  if (Array.isArray(value)) return value.map(unmarkEmpty);
  return typeof value === "string" ? value.replaceAll("\0", "") : value;
};

const unmarkAll = <T extends object>(values: T): T =>
  Object.fromEntries(Object.entries(values).map(([id, value]) => [id, unmarkEmpty(value)])) as T;

/** CLI Builder's `Parser` with the limits above, refusing lossy names. */
export class Parser extends CliBuilderParser {
  private readonly tool: string;

  constructor(specFilePath: string, argv: string[]) {
    const tool = basename(specFilePath, ".json");
    super(specFilePath, EMPTY_NAMES.has(tool) ? argv.map(markEmpty) : argv, { limits: UNIX_ARGV_LIMITS });
    this.tool = tool;
  }

  override parse(): Parsed {
    let result: Parsed;
    try {
      result = super.parse();
    } catch (err: unknown) {
      if (!(err instanceof ParseErrors)) throw err;
      // These echo the words they are about, so no tool has to remember to.
      throw new ParseErrors(err.errors.map((e) => ({ ...e, message: printable(e.message) })));
    }
    // Help and version act on no file.
    if (!("arguments" in result)) return result;
    const refused = lossyNames(this.tool, result);
    if (refused.length === 0) {
      if (!EMPTY_NAMES.has(this.tool)) return result;
      return { ...result, flags: unmarkAll(result.flags), arguments: unmarkAll(result.arguments) };
    }
    throw new ParseErrors(
      refused.map((message) => ({ errorType: "invalid_value", message, context: [] })),
    );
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
