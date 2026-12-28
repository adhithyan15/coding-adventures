/**
 * sort -- sort lines of text files.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `sort` utility in TypeScript. It
 * reads lines from files (or stdin), sorts them according to various
 * criteria, and writes the result to stdout (or a file).
 *
 * === Bytes, not text ===
 *
 * Every input is read as latin1, which maps each byte to the one character of
 * the same number, and every output is written back the same way. So no byte
 * is ever lost or replaced, whatever the encoding, and comparing strings is
 * comparing unsigned bytes: the order of GNU sort in the C locale. Only ASCII
 * letters fold under `-f`, and only space and tab count as blanks.
 *
 * === Exit status ===
 *
 *     0   done; with -c or -C, the input is in order
 *     1   -c or -C found a line out of order
 *     2   trouble: a bad command line, an unreadable input, a failed output
 *
 * === All the input, or no output ===
 *
 * Nothing is written until every input has been read. A sort that is missing
 * some of its lines looks just like a whole one, and `-o` often names one of
 * the inputs (`sort -o data data`), so writing it would replace the only copy:
 *
 *     read every input --> all there? --yes--> sort --> replace output
 *                               |
 *                               +------no----> report each failure, exit 2
 *
 * === How sort Works ===
 *
 * By default, sort performs a lexicographic (dictionary) comparison of
 * entire lines:
 *
 *     $ echo -e "banana\napple\ncherry" | sort
 *     apple
 *     banana
 *     cherry
 *
 * === Sort Modes ===
 *
 * sort supports several comparison modes:
 *
 * - **Lexicographic** (default): Compare lines byte by byte.
 * - **Numeric** (`-n`): Compare according to string numerical value.
 *   Leading whitespace is ignored. Lines that don't start with a number
 *   are treated as 0.
 * - **General numeric** (`-g`): Like numeric but handles scientific
 *   notation (1.5e3).
 * - **Human numeric** (`-h`): Compare human-readable numbers with SI
 *   suffixes (1K, 2M, 3G).
 * - **Month** (`-M`): Compare three-letter month abbreviations
 *   (JAN < FEB < ... < DEC).
 * - **Version** (`-V`): Natural sort of version numbers within text
 *   (e.g., file1 < file2 < file10).
 *
 * === Modifiers ===
 *
 * - `-r` (reverse): Reverse the comparison result.
 * - `-f` (ignore-case): Fold lowercase to uppercase before comparing.
 * - `-d` (dictionary-order): Only consider blanks and alphanumeric chars.
 * - `-i` (ignore-nonprinting): Only consider printable characters.
 * - `-b` (ignore-leading-blanks): Ignore leading whitespace.
 * - `-u` (unique): Output only the first line of an equal run.
 * - `-s` (stable): Preserve original order of equal elements.
 * - `-k`, `-t`: Compare parts of each line (see `sort-keys.ts`).
 *
 * === Other than sorting ===
 *
 * - `-c`, `-C`: Only check the order; `-C` without saying where it fails.
 * - `-m`: Merge inputs that are each already in order.
 *
 * @module sort
 */

import { isUtf8 } from "node:buffer";
import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, operands } from "./unix-parser.js";
import { nodeSortFiles, runAsTool } from "./node-io.js";
import { printable, readStandardInput, type ToolHost } from "./tool-io.js";
import { extractKey, parseKeyDef, parseSeparator, type KeyDef } from "./sort-keys.js";
import { quoteaf, quotef, reason } from "./quote.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const SPEC_FILE = path.resolve(__dirname, "..", "sort.json");

// ---------------------------------------------------------------------------
// Types: Options for sorting.
// ---------------------------------------------------------------------------

/**
 * Configuration options for the sort operation.
 *
 * Each boolean corresponds to a command-line flag. The `key` array
 * allows sorting by specific fields within each line (the `-k` flag).
 */
export interface SortOptions {
  reverse: boolean;
  numeric: boolean;
  humanNumeric: boolean;
  monthSort: boolean;
  generalNumeric: boolean;
  versionSort: boolean;
  unique: boolean;
  ignoreCase: boolean;
  dictionaryOrder: boolean;
  ignoreNonprinting: boolean;
  ignoreLeadingBlanks: boolean;
  stable: boolean;
  fieldSeparator?: string;
  key?: string[];
}

// ---------------------------------------------------------------------------
// Types: the files sort may touch.
// ---------------------------------------------------------------------------

/**
 * The two things `sort` does to the filesystem, and nothing else: take in a
 * whole input, and create or replace the `-o` output. `runSort` must be handed
 * one of these, so a test can give it files that fail on demand. The real one
 * is `nodeSortFiles` in `node-io.ts`, and only `run` names it.
 *
 * Both throw when they cannot do what was asked.
 */
export interface SortFiles {
  /** All of the file at `path`, byte for byte. */
  read(path: string, max?: number): Buffer;
  /**
   * Make `path` hold exactly `data`. Where `path` is a new name, or a regular
   * file with no other links, it changes all at once, and if this throws it is
   * as it was. Anything else is written in place, as GNU `sort` does.
   */
  replaceAtomically(path: string, data: Uint8Array): void;
}

// ---------------------------------------------------------------------------
// The C locale.
// ---------------------------------------------------------------------------

// JavaScript's `trim`, `\s` and `toUpperCase` know Unicode. A line here holds
// bytes, so byte 0xA0 is not a space and byte 0xE9 has no capital.

const withoutLeadingBlanks = (s: string): string => s.replace(/^[ \t\n]+/, "");

/**
 * Blanks off both ends. The far end is walked by hand: `/[ \t\n]+$/` tries
 * again from every blank, which on a long run is quadratic.
 */
function withoutBlankEnds(s: string): string {
  const rest = withoutLeadingBlanks(s);
  let end = rest.length;
  while (end > 0 && " \t\n".includes(rest[end - 1])) end--;
  return rest.slice(0, end);
}

const foldCase = (s: string): string => s.replace(/[a-z]+/g, (run) => run.toUpperCase());

/** -1, 0 or 1, for strings and for numbers (even two infinities). */
const order = <T extends string | number>(a: T, b: T): number => (a < b ? -1 : a > b ? 1 : 0);

/** The number a line starts with for -n: no exponent sign games, or 0. */
function numberOf(s: string): number {
  const rest = withoutLeadingBlanks(s);
  return /^[+\-.0-9]/.test(rest) ? parseFloat(rest) || 0 : 0;
}

/** The same for -g, which also reads `Infinity`. */
function generalNumberOf(s: string): number {
  const rest = withoutLeadingBlanks(s);
  return /^[!-~]/.test(rest) ? parseFloat(rest) || 0 : 0;
}

// ---------------------------------------------------------------------------
// Month name mapping for -M (month sort).
// ---------------------------------------------------------------------------

/**
 * Month abbreviation to sort order.
 *
 * Unknown strings sort before JAN (get value 0). This matches GNU
 * sort behavior where unrecognized month names are treated as less
 * than any valid month.
 */
const MONTHS: Record<string, number> = {
  JAN: 1,
  FEB: 2,
  MAR: 3,
  APR: 4,
  MAY: 5,
  JUN: 6,
  JUL: 7,
  AUG: 8,
  SEP: 9,
  OCT: 10,
  NOV: 11,
  DEC: 12,
};

// ---------------------------------------------------------------------------
// Human-readable suffix multipliers for -h (human numeric sort).
// ---------------------------------------------------------------------------

/**
 * SI suffix multipliers for human-readable sort.
 *
 * When sorting "2K" vs "1M", we multiply by these factors to get
 * a comparable numeric value. The suffixes are case-insensitive.
 */
const HUMAN_SUFFIXES: Record<string, number> = {
  K: 1e3,
  M: 1e6,
  G: 1e9,
  T: 1e12,
  P: 1e15,
  E: 1e18,
};

// ---------------------------------------------------------------------------
// Business Logic: Parse human-readable number.
// ---------------------------------------------------------------------------

/**
 * Parse a human-readable number like "2.5K" or "1G" into a plain number.
 *
 * The format is: optional whitespace, optional sign, digits (with optional
 * decimal point), optional SI suffix (K, M, G, T, P, E).
 *
 * @param s - The string to parse.
 * @returns The numeric value, or 0 if unparseable.
 */
export function parseHumanNumber(s: string): number {
  const trimmed = withoutBlankEnds(s);
  // Each run of digits has one way to match, so a long one is read once.
  const match = trimmed.match(/^([+-]?(?:\d+(?:\.\d+)?|\.\d+))[ \t\n]*([KMGTPE])?$/i);
  if (!match) return 0;
  const num = parseFloat(match[1]);
  const suffix = match[2]?.toUpperCase();
  if (suffix && suffix in HUMAN_SUFFIXES) {
    return num * HUMAN_SUFFIXES[suffix];
  }
  return num;
}

// ---------------------------------------------------------------------------
// Business Logic: Get month sort value.
// ---------------------------------------------------------------------------

/**
 * Get the sort order for a month abbreviation.
 *
 * We extract the first three non-whitespace characters and look them up
 * in the MONTHS table. Unknown values return 0 (sort before JAN).
 *
 * @param s - The string to extract a month from.
 * @returns A number 0-12 for sorting.
 */
export function getMonthValue(s: string): number {
  const trimmed = foldCase(withoutLeadingBlanks(s).slice(0, 3));
  return MONTHS[trimmed] ?? 0;
}

// ---------------------------------------------------------------------------
// Business Logic: Version sort comparator.
// ---------------------------------------------------------------------------

/**
 * Compare two strings using "version sort" (natural sort).
 *
 * This splits each string into alternating text and numeric chunks,
 * then compares chunk by chunk. Numeric chunks are compared as numbers
 * (so "file2" < "file10"), while text chunks are compared lexicographically.
 *
 * === Algorithm ===
 *
 *     "file10.txt" => ["file", 10, ".txt"]
 *     "file2.txt"  => ["file", 2, ".txt"]
 *
 *     Compare "file" vs "file" => equal
 *     Compare 10 vs 2          => 10 > 2
 *     Result: "file10.txt" > "file2.txt"
 *
 * @param a - First string.
 * @param b - Second string.
 * @returns Negative if a < b, positive if a > b, 0 if equal.
 */
export function versionCompare(a: string, b: string): number {
  const splitVersion = (s: string): (string | number)[] => {
    const parts: (string | number)[] = [];
    let i = 0;
    while (i < s.length) {
      if (s[i] >= "0" && s[i] <= "9") {
        let num = "";
        while (i < s.length && s[i] >= "0" && s[i] <= "9") {
          num += s[i++];
        }
        parts.push(parseInt(num, 10));
      } else {
        let text = "";
        while (i < s.length && !(s[i] >= "0" && s[i] <= "9")) {
          text += s[i++];
        }
        parts.push(text);
      }
    }
    return parts;
  };

  const partsA = splitVersion(a);
  const partsB = splitVersion(b);
  const len = Math.max(partsA.length, partsB.length);

  for (let i = 0; i < len; i++) {
    const pa = partsA[i];
    const pb = partsB[i];

    // Missing parts sort before existing parts.
    if (pa === undefined) return -1;
    if (pb === undefined) return 1;

    // Both numbers: compare numerically.
    if (typeof pa === "number" && typeof pb === "number") {
      if (pa !== pb) return pa - pb;
      continue;
    }

    // Both strings: compare lexicographically.
    if (typeof pa === "string" && typeof pb === "string") {
      if (pa < pb) return -1;
      if (pa > pb) return 1;
      continue;
    }

    // Mixed: numbers sort before strings.
    if (typeof pa === "number") return -1;
    return 1;
  }

  return 0;
}

// ---------------------------------------------------------------------------
// Business Logic: Apply text transformations for comparison.
// ---------------------------------------------------------------------------

/**
 * Transform a line for comparison based on sort options.
 *
 * This applies modifiers like ignore-case, dictionary-order, etc.
 * The transformed string is used only for comparison -- the original
 * line is preserved in the output.
 *
 * @param line - The line to transform.
 * @param opts - Sort options controlling transformations.
 * @returns The transformed line for comparison.
 */
export function transformForComparison(
  line: string,
  opts: SortOptions
): string {
  let result = line;

  if (opts.ignoreLeadingBlanks) {
    result = withoutLeadingBlanks(result);
  }

  if (opts.dictionaryOrder) {
    // Keep only blanks and alphanumeric characters.
    result = result.replace(/[^a-zA-Z0-9 \t\n]/g, "");
  }

  if (opts.ignoreNonprinting) {
    // Keep only printable ASCII characters (0x20-0x7E).
    result = result.replace(/[^\x20-\x7e]/g, "");
  }

  if (opts.ignoreCase) {
    result = foldCase(result);
  }

  return result;
}

// ---------------------------------------------------------------------------
// Business Logic: Build comparator from options.
// ---------------------------------------------------------------------------

/** Compare two keys in the one mode, and direction, that `opts` asks for. */
function compareText(a: string, b: string, opts: SortOptions): number {
  const ta = transformForComparison(a, opts);
  const tb = transformForComparison(b, opts);

  let result: number;

  if (opts.numeric) {
    // Numeric sort: parse as float, non-numeric lines become 0.
    result = order(numberOf(ta), numberOf(tb));
  } else if (opts.generalNumeric) {
    // General numeric: like numeric but handles scientific notation.
    result = order(generalNumberOf(ta), generalNumberOf(tb));
  } else if (opts.humanNumeric) {
    // Human numeric: parse SI suffixes.
    result = order(parseHumanNumber(ta), parseHumanNumber(tb));
  } else if (opts.monthSort) {
    // Month sort: compare month abbreviations.
    result = order(getMonthValue(ta), getMonthValue(tb));
  } else if (opts.versionSort) {
    // Version sort: natural sort of numbers within text.
    result = versionCompare(ta, tb);
  } else {
    // Default: byte by byte.
    result = order(ta, tb);
  }

  // Apply reverse if requested; `|| 0` keeps a tie from becoming -0.
  return opts.reverse ? -result || 0 : result;
}

/**
 * The options one key is compared with. A key with no option letters of its
 * own takes all the global ones; a key with any takes none of them.
 *
 *     -r -k2     the key is reversed
 *     -r -k2n    the key is numeric, and not reversed
 *
 * `b` moves the key's positions (see `sort-keys.ts`), so once the key is cut
 * out there are no blanks left to drop.
 */
function keyOptions(key: KeyDef, opts: SortOptions): [KeyDef, SortOptions] {
  const own = key.letters !== "" || key.skipStartBlanks || key.skipEndBlanks;
  if (!own) {
    const skip = opts.ignoreLeadingBlanks;
    return [
      { ...key, skipStartBlanks: skip, skipEndBlanks: skip },
      { ...opts, ignoreLeadingBlanks: false },
    ];
  }
  const has = (letter: string): boolean => key.letters.includes(letter);
  return [
    key,
    {
      ...opts,
      reverse: has("r"),
      numeric: has("n"),
      generalNumeric: has("g"),
      humanNumeric: has("h"),
      monthSort: has("M"),
      versionSort: has("V"),
      ignoreCase: has("f"),
      dictionaryOrder: has("d"),
      ignoreNonprinting: has("i"),
      ignoreLeadingBlanks: false,
    },
  ];
}

/**
 * Build a comparison function from the given sort options. Sorting, `-u`,
 * `-c` and `-m` all use this one, so they cannot disagree about order.
 *
 * The keys are tried in turn (the whole line, if there is no `-k`). If they
 * all tie, the lines themselves decide, byte by byte, reversed under `-r`.
 * That "last resort" is turned off by `-s`, and by `-u`, for which a tie
 * means a duplicate.
 *
 * Throws on a KEYDEF or separator that cannot be honoured.
 *
 * @param opts - Sort options.
 * @returns A comparison function (a, b) => number.
 */
export function buildComparator(
  opts: SortOptions
): (a: string, b: string) => number {
  const separator = parseSeparator(opts.fieldSeparator);
  const keys = (opts.key ?? []).map((text) => keyOptions(parseKeyDef(text), opts));

  return (a: string, b: string): number => {
    let result = 0;
    if (keys.length === 0) result = compareText(a, b, opts);
    for (const [key, own] of keys) {
      result = compareText(extractKey(a, key, separator), extractKey(b, key, separator), own);
      if (result !== 0) break;
    }
    if (result !== 0 || opts.unique || opts.stable) return result;
    const last = order(a, b);
    return opts.reverse ? -last || 0 : last;
  };
}

// ---------------------------------------------------------------------------
// Business Logic: Sort lines.
// ---------------------------------------------------------------------------

/**
 * Sort an array of lines according to the given options.
 *
 * This is the main sorting function. It:
 * 1. Builds a comparator from the options.
 * 2. Sorts the lines (stable sort is the default in modern JS engines).
 * 3. Removes duplicates if `-u` is set.
 *
 * === Stability ===
 *
 * JavaScript's Array.sort() is guaranteed stable as of ES2019, so under `-s`
 * and `-u`, where the comparator stops at the keys, tied lines keep the order
 * they came in.
 *
 * @param lines - The lines to sort.
 * @param opts  - Sort options.
 * @returns The sorted (and possibly deduplicated) lines.
 */
export function sortLines(lines: string[], opts: SortOptions): string[] {
  const comparator = buildComparator(opts);
  const sorted = [...lines].sort(comparator);

  return opts.unique ? withoutDuplicates(sorted, comparator) : sorted;
}

type Comparator = (a: string, b: string) => number;

/** For -u: the first line of each run that compares equal. */
function withoutDuplicates(sorted: string[], comparator: Comparator): string[] {
  return sorted.filter((line, i) => i === 0 || comparator(sorted[i - 1], line) !== 0);
}

// ---------------------------------------------------------------------------
// Business Logic: Check and merge.
// ---------------------------------------------------------------------------

/**
 * For -c and -C: the index of the first line out of order, or -1. With -u a
 * line that equals the one before it is out of order too.
 */
export function firstDisorder(lines: string[], opts: SortOptions): number {
  const comparator = buildComparator(opts);
  const limit = opts.unique ? 0 : 1;
  return lines.findIndex((line, i) => i > 0 && comparator(lines[i - 1], line) >= limit);
}

/**
 * For -m: merge inputs that are each already in order, without sorting them.
 * An input that is not in order comes out as it went in, interleaved.
 *
 * The next line of every input waits in a binary heap, smallest on top:
 *
 *              [a]              take the top, put that input's next line
 *             /   \             there, and let it sink to its place
 *          [c]     [b]
 *
 * Between equal lines the earlier input goes first.
 */
export function mergeLines(inputs: string[][], opts: SortOptions): string[] {
  const comparator = buildComparator(opts);
  interface Head { lines: string[]; next: number; input: number }
  const before = (a: Head, b: Head): boolean =>
    (comparator(a.lines[a.next], b.lines[b.next]) || a.input - b.input) < 0;

  const heap: Head[] = inputs
    .map((lines, input) => ({ lines, next: 0, input }))
    .filter((head) => head.lines.length > 0);

  const sink = (at: number): void => {
    for (;;) {
      let least = at;
      for (const child of [2 * at + 1, 2 * at + 2]) {
        if (child < heap.length && before(heap[child], heap[least])) least = child;
      }
      if (least === at) return;
      [heap[at], heap[least]] = [heap[least], heap[at]];
      at = least;
    }
  };
  for (let at = (heap.length >> 1) - 1; at >= 0; at--) sink(at);

  const merged: string[] = [];
  while (heap.length > 0) {
    const top = heap[0];
    merged.push(top.lines[top.next++]);
    if (top.next === top.lines.length) {
      const last = heap.pop()!;
      if (heap.length === 0) break;
      heap[0] = last;
    }
    sink(0);
  }
  return opts.unique ? withoutDuplicates(merged, comparator) : merged;
}

// ---------------------------------------------------------------------------
// Errors.
// ---------------------------------------------------------------------------

/** The exit status for trouble, as opposed to 1 for "out of order". */
const TROUBLE = 2;

/** Refuse the command line, or one of its values. */
function refuse(host: ToolHost, message: string): void {
  host.stderr.write(`sort: ${printable(message)}\n`);
  host.exitCode = TROUBLE;
}

/**
 * A line as it goes into a message. Valid UTF-8 is shown as the text it is;
 * otherwise each byte outside ASCII is shown as \xNN. Control characters are
 * escaped either way, so the line cannot drive the terminal.
 */
function shown(line: string): string {
  const bytes = Buffer.from(line, "latin1");
  if (isUtf8(bytes)) return printable(bytes.toString("utf-8"));
  return printable(line).replace(/[\x80-\xff]/g, (c) => `\\x${c.charCodeAt(0).toString(16)}`);
}

/**
 * Say which file failed and why, and set the exit status to 2.
 *
 * Both the name and the system's message (which repeats the name) come from
 * outside, so control characters are escaped before they reach a terminal.
 */
function complain(host: ToolHost, file: string, err: unknown): void {
  refuse(host, `${quotef(file)}: ${reason(err)}`);
}

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then sort.
// ---------------------------------------------------------------------------

/**
 * The whole program, on the host and files it is given.
 *
 * 1. Parse arguments with CLI Builder.
 * 2. Handle --help and --version.
 * 3. Refuse options that do not go together, or cannot be honoured.
 * 4. Read input from files or stdin; stop here if any of it could not be had.
 * 5. Check the order (-c, -C), or merge (-m), or sort.
 * 6. Write the output.
 */
export function runSort(host: ToolHost, fileSystem: SortFiles): void {
  // --- Step 1: Parse arguments ---------------------------------------------

  let result;

  try {
    const parser = new Parser(SPEC_FILE, host.argv);
    result = parser.parse();
  } catch (err: unknown) {
    if (err && typeof err === "object" && "errors" in err) {
      const errors = (err as { errors: Array<{ message: string }> }).errors;
      for (const error of errors) {
        host.stderr.write(`sort: ${printable(error.message)}\n`);
      }
      host.exit(TROUBLE);
    }
    throw err;
  }

  // --- Step 2: Dispatch on result type -------------------------------------

  if ("text" in result) {
    host.stdout.write(result.text + "\n");
    host.exit(0);
  }

  if ("version" in result && !("flags" in result)) {
    host.stdout.write(result.version + "\n");
    host.exit(0);
  }

  // --- Step 3: Build options from flags ------------------------------------

  const flags = (result as { flags: Record<string, unknown> }).flags;
  const args = operands(result);

  const opts: SortOptions = {
    reverse: !!flags["reverse"],
    numeric: !!flags["numeric_sort"],
    humanNumeric: !!flags["human_numeric_sort"],
    monthSort: !!flags["month_sort"],
    generalNumeric: !!flags["general_numeric_sort"],
    versionSort: !!flags["version_sort"],
    unique: !!flags["unique"],
    ignoreCase: !!flags["ignore_case"],
    dictionaryOrder: !!flags["dictionary_order"],
    ignoreNonprinting: !!flags["ignore_nonprinting"],
    ignoreLeadingBlanks: !!flags["ignore_leading_blanks"],
    stable: !!flags["stable"],
    fieldSeparator: (flags["field_separator"] ?? undefined) as string | undefined,
    key: flags["key"] as string[] | undefined,
  };

  // Any name at all counts: the parser has already refused an empty one.
  const outputFile = typeof flags["output"] === "string" ? flags["output"] : undefined;
  const zeroTerminated = !!flags["zero_terminated"];
  const delimiter = zeroTerminated ? "\0" : "\n";

  const operand = args["files"] as string[] | string | undefined;
  const files = !operand || operand.length === 0 ? ["-"] : [operand].flat();

  // --- Step 4: Refuse what cannot be done ----------------------------------

  // -C is -c without the message, so either one means "check, do not sort".
  const check = flags["check_silent"] ? "C" : flags["check"] ? "c" : null;
  if (check) {
    if (flags["check"] && flags["check_silent"]) {
      return refuse(host, "options '-cC' are incompatible");
    }
    // A check writes nothing, so an -o beside it is a mistake that could cost
    // the file it names.
    if (outputFile !== undefined) return refuse(host, `options '-${check}o' are incompatible`);
    if (files.length > 1) {
      return refuse(host, `extra operand ${quoteaf(files[1])} not allowed with -${check}`);
    }
  }
  try {
    buildComparator(opts);
  } catch (err: unknown) {
    return refuse(host, (err as Error).message);
  }

  // --- Step 5: Read input --------------------------------------------------

  const inputs: string[][] = [];
  // A failed input does not stop the loop, so that every one gets named.
  let failed = false;

  for (const file of files) {
    let content: string;
    if (file === "-") {
      const input = readStandardInput(
        "sort",
        host,
        (bytes) => bytes.toString("latin1"),
        { limit: "all" },
      );
      if (input === null) {
        host.exitCode = TROUBLE;
        failed = true;
        continue;
      }
      content = input;
    } else {
      try {
        content = fileSystem.read(file, host.limits?.maxInput).toString("latin1");
      } catch (err: unknown) {
        complain(host, file, err);
        failed = true;
        continue;
      }
    }

    // Split into lines and remove trailing empty line from final newline.
    const lines = content.split(delimiter);
    if (lines[lines.length - 1] === "") {
      lines.pop();
    }
    inputs.push(lines);
  }

  // Some lines are missing, so there is no result to give. The output has not
  // been opened yet, and now it will not be: what FILE held, it still holds.
  if (failed) return;

  // --- Step 6: Check, merge or sort ----------------------------------------

  if (check) {
    const [lines] = inputs;
    const bad = firstDisorder(lines, opts);
    if (bad < 0) return;
    if (check === "c") {
      host.stderr.write(
        `sort: ${quotef(files[0])}:${bad + 1}: disorder: ${shown(lines[bad])}\n`
      );
    }
    host.exitCode = 1;
    return;
  }

  const sorted = flags["merge"] ? mergeLines(inputs, opts) : sortLines(inputs.flat(), opts);

  // --- Step 7: Output ------------------------------------------------------

  const text = sorted.join(delimiter) + (sorted.length > 0 ? delimiter : "");
  const output = Buffer.from(text, "latin1");

  // This is the first moment FILE is touched. An ordinary file changes all at
  // once, so a disk that fills part way through leaves it as it was.
  if (outputFile !== undefined) {
    try {
      fileSystem.replaceAtomically(outputFile, output);
    } catch (err: unknown) {
      complain(host, outputFile, err);
    }
  } else {
    host.stdout.write(output);
  }
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

/**
 * The application boundary: the one place where `sort` is joined to the real
 * filesystem. `runSort` has no default, so nothing gets at real files without
 * asking for them by name.
 */
export function run(host: ToolHost): void {
  runSort(host, nodeSortFiles);
}

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
