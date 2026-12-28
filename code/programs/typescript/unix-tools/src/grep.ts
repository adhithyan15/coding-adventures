/**
 * grep -- print lines that match patterns.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `grep` utility in TypeScript.
 * It searches for lines matching a regular expression pattern in one
 * or more files, and prints matching lines to standard output.
 *
 * === How grep Works ===
 *
 *     grep "hello" file.txt         =>  lines containing "hello"
 *     grep -i "hello" file.txt      =>  case-insensitive match
 *     grep -v "hello" file.txt      =>  lines NOT containing "hello"
 *     grep -n "hello" file.txt      =>  with line numbers
 *     grep -c "hello" file.txt      =>  count of matching lines
 *
 * === Regular Expression Modes ===
 *
 * grep supports several regex interpretation modes:
 *
 *     -G (default): Basic Regular Expressions (BRE)
 *     -E:           Extended Regular Expressions (ERE)
 *     -F:           Fixed strings (literal match, no regex)
 *     -P:           Perl-compatible regex (PCRE)
 *
 * In our TypeScript implementation, we use JavaScript's built-in
 * RegExp engine, which is closest to ERE/PCRE. For -F (fixed strings),
 * we escape all regex metacharacters.
 *
 * === Matching Modifiers ===
 *
 *     -i   Ignore case
 *     -v   Invert match (select non-matching lines)
 *     -w   Whole word match (surround pattern with word boundaries)
 *     -x   Whole line match (anchor pattern with ^ and $)
 *
 * === Output Control ===
 *
 *     -n   Print line numbers
 *     -c   Print only a count of matching lines
 *     -l   Print only filenames with matches
 *     -L   Print only filenames without matches
 *     -o   Print only the matched part of each line
 *     -q   Quiet: no output, just set exit code
 *     -m N Stop after N matches
 *
 * @module grep
 */

import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, flagValues, givenFlags, operands } from "./unix-parser.js";
import { runAsTool } from "./node-io.js";
import { selfFeeding, type ToolHost } from "./tool-io.js";
import { printable, quotef, reason, onTerminal } from "./quote.js";
import { eachChunk, openInput, MAX_INPUT, TooLarge, type InputStream } from "./input.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename_grep = fileURLToPath(import.meta.url);
const __dirname_grep = path.dirname(__filename_grep);
const SPEC_FILE = path.resolve(__dirname_grep, "..", "grep.json");

// ---------------------------------------------------------------------------
// Types: Options that control grep's behavior.
// ---------------------------------------------------------------------------

/**
 * Configuration options for grep operations.
 */
export interface GrepOptions {
  /** Treat pattern as a fixed string, not regex (-F). */
  fixedStrings: boolean;
  /** Ignore case when matching (-i). */
  ignoreCase: boolean;
  /** Select non-matching lines (-v). */
  invertMatch: boolean;
  /** Match whole words only (-w). */
  wordRegexp: boolean;
  /** Match whole lines only (-x). */
  lineRegexp: boolean;
  /** Print line numbers (-n). */
  lineNumber: boolean;
  /** Print only a count of matches (-c). */
  count: boolean;
  /** Print only names of files with matches (-l). */
  filesWithMatches: boolean;
  /** Print only names of files without matches (-L). */
  filesWithoutMatch: boolean;
  /** Print only the matched parts (-o). */
  onlyMatching: boolean;
  /** Maximum number of matches per file (-m). */
  maxCount: number | null;
}

// ---------------------------------------------------------------------------
// Types: A single grep match result.
// ---------------------------------------------------------------------------

/**
 * Represents a single matching line from grep.
 */
export interface GrepMatch {
  /** The line number (1-based). */
  lineNumber: number;
  /** The full text of the matching line. */
  line: string;
  /** The matched portions of the line (for -o mode). */
  matches: string[];
}

// ---------------------------------------------------------------------------
// Business Logic: Build regex from pattern.
// ---------------------------------------------------------------------------

/**
 * Build a RegExp from a pattern string and grep options.
 *
 * This function handles:
 * - Fixed strings (-F): escape all regex metacharacters.
 * - Word match (-w): wrap pattern in word boundary anchors.
 * - Line match (-x): wrap pattern in ^ and $ anchors.
 * - Case insensitive (-i): add the 'i' flag.
 *
 * JavaScript's RegExp is used, which behaves like ERE/PCRE for most
 * practical purposes.
 *
 * @param pattern  The search pattern.
 * @param opts     Grep options.
 * @returns        A compiled RegExp.
 *
 * @example
 * ```ts
 * buildRegex("hello", { fixedStrings: false, ignoreCase: true, wordRegexp: false, lineRegexp: false, ... });
 * // => /hello/i
 * ```
 */
export function buildRegex(pattern: string, opts: GrepOptions): RegExp {
  let regexStr = pattern;

  // Fixed strings: escape all regex metacharacters so the pattern
  // is matched literally.
  if (opts.fixedStrings) {
    regexStr = regexStr.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  }

  // Word match: surround with word boundary anchors.
  // \b matches the boundary between a word character and a non-word character.
  if (opts.wordRegexp) {
    regexStr = `\\b${regexStr}\\b`;
  }

  // Line match: anchor to start and end of line.
  if (opts.lineRegexp) {
    regexStr = `^${regexStr}$`;
  }

  // We do NOT add the 'g' flag here. The global flag causes stateful
  // behavior in RegExp.test() and RegExp.exec() (lastIndex advances),
  // which leads to bugs when the same regex is reused across lines.
  // The 'g' flag is added only in extractMatches(), which needs to
  // find all occurrences within a single line.
  const flags = opts.ignoreCase ? "i" : "";

  return new RegExp(regexStr, flags);
}

// ---------------------------------------------------------------------------
// Business Logic: Test a single line against the pattern.
// ---------------------------------------------------------------------------

/**
 * Test whether a single line matches the grep pattern.
 *
 * This is the core matching function. It applies the regex to the
 * line and handles invert-match mode.
 *
 * @param line     The line of text to test.
 * @param pattern  The compiled regex pattern.
 * @param opts     Grep options (for invertMatch).
 * @returns        True if the line should be included in output.
 *
 * @example
 * ```ts
 * const re = /hello/i;
 * grepLine("Hello World", re, { invertMatch: false, ... });  // => true
 * grepLine("Goodbye", re, { invertMatch: false, ... });       // => false
 * ```
 */
export function grepLine(
  line: string,
  pattern: RegExp,
  opts: GrepOptions
): boolean {
  const matches = pattern.test(line);

  // Invert match: return true for NON-matching lines.
  return opts.invertMatch ? !matches : matches;
}

// ---------------------------------------------------------------------------
// Business Logic: Get all matches from a line (for -o mode).
// ---------------------------------------------------------------------------

/**
 * Extract all matches from a line.
 *
 * Used for the -o (--only-matching) flag, which prints only the
 * matched portions of each line, one per output line.
 *
 * @param line     The line to search.
 * @param pattern  The compiled regex pattern.
 * @returns        Array of matched strings.
 */
export function extractMatches(line: string, pattern: RegExp): string[] {
  // Create a global version of the pattern so exec() finds all matches.
  const globalPattern = new RegExp(pattern.source, pattern.flags + "g");
  const results: string[] = [];
  let match: RegExpExecArray | null;

  while ((match = globalPattern.exec(line)) !== null) {
    results.push(match[0]);
    // Prevent infinite loop on zero-length matches.
    if (match[0].length === 0) {
      globalPattern.lastIndex++;
    }
  }

  return results;
}

// ---------------------------------------------------------------------------
// Business Logic: Search within a file's content (lines).
// ---------------------------------------------------------------------------

/**
 * Search for pattern matches across an array of lines.
 *
 * This function processes all lines and returns the matches, respecting
 * maxCount limits. It works on pre-split lines (not files) so it can
 * be tested without filesystem access.
 *
 * @param lines    Array of text lines to search.
 * @param pattern  The compiled regex pattern.
 * @param opts     Grep options.
 * @returns        Array of GrepMatch objects for matching lines.
 */
export function grepLines(
  lines: string[],
  pattern: RegExp,
  opts: GrepOptions
): GrepMatch[] {
  const results: GrepMatch[] = [];

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];

    if (grepLine(line, pattern, opts)) {
      const matchObj: GrepMatch = {
        lineNumber: i + 1,
        line,
        matches: opts.onlyMatching ? extractMatches(line, pattern) : [],
      };
      results.push(matchObj);

      // Respect max count.
      if (opts.maxCount !== null && results.length >= opts.maxCount) {
        break;
      }
    }
  }

  return results;
}

// ---------------------------------------------------------------------------
// Business Logic: Search a file.
// ---------------------------------------------------------------------------

/**
 * Search a file a line at a time, telling `found` of each match as it comes.
 *
 * Only the line in hand is held, so a file of any length can be searched, and a
 * pipe that never ends gives its matches as they arrive. One line is still held
 * whole, and `/dev/zero` is one line for ever: a line past `max` bytes, or a
 * character device past it, is refused.
 *
 *     chunks:   "ab\ncd" | "ef\n" | "g"
 *     lines:     ab        cdef      g      (the last needs no newline)
 *
 * A line is decoded by itself, which loses nothing: in UTF-8 the newline byte
 * is never part of a longer character.
 *
 * @param found   Told each match; false stops the search.
 * @param opened  Told the input before it is read; it may throw to refuse it.
 * @throws        If the file can't be read, or is past the cap.
 */
export function searchFile(
  filePath: string,
  pattern: RegExp,
  opts: GrepOptions,
  found: (match: GrepMatch) => boolean | void,
  max: number = MAX_INPUT,
  opened: (input: InputStream) => void = () => {},
): void {
  let pieces: Buffer[] = [];
  let held = 0;
  let lineNumber = 0;
  let count = 0;

  const hold = (piece: Buffer): void => {
    held += piece.length;
    if (held > max) throw new TooLarge(filePath);
    pieces.push(piece);
  };
  /** The held pieces are a whole line; is there more to look for? */
  const take = (): boolean => {
    const line = Buffer.concat(pieces).toString("utf-8");
    pieces = [];
    held = 0;
    lineNumber++;
    if (!grepLine(line, pattern, opts)) return true;
    const matches = opts.onlyMatching ? extractMatches(line, pattern) : [];
    if (found({ lineNumber, line, matches }) === false) return false;
    return opts.maxCount === null || ++count < opts.maxCount;
  };

  let done = false;
  try {
    const input = openInput(filePath, { max });
    try {
      opened(input);
    } catch (err) {
      input.close();
      throw err;
    }
    eachChunk(input, (chunk) => {
      let start = 0;
      for (let end = chunk.indexOf(10); end >= 0; end = chunk.indexOf(10, start)) {
        hold(chunk.subarray(start, end));
        start = end + 1;
        if (!take()) {
          done = true;
          return false;
        }
      }
      hold(chunk.subarray(start));
    });
    if (!done && held > 0) take();
  } catch (err: unknown) {
    // The real cause: a directory and a file we may not read are not missing.
    throw new Error(`grep: ${quotef(filePath)}: ${reason(err)}`, { cause: err });
  }
}

/**
 * All the matches in a file.
 *
 * @param filePath  Path to the file to search.
 * @param pattern   The compiled regex pattern.
 * @param opts      Grep options.
 * @returns         Array of GrepMatch objects.
 * @throws          If the file can't be read.
 */
export function grepFile(
  filePath: string,
  pattern: RegExp,
  opts: GrepOptions
): GrepMatch[] {
  const matches: GrepMatch[] = [];
  searchFile(filePath, pattern, opts, (match) => void matches.push(match));
  return matches;
}

// ---------------------------------------------------------------------------
// Business Logic: Format grep output.
// ---------------------------------------------------------------------------

/**
 * Format grep matches for display.
 *
 * Handles all output modes: normal, line-numbered, only-matching,
 * count, and files-with-matches.
 *
 * @param matches   Array of GrepMatch objects.
 * @param filePath  The file's name as it is to be shown (for multi-file output).
 * @param opts      Grep options.
 * @param showFile  Whether to prefix output with the filename.
 * @returns         Array of formatted output lines.
 */
export function formatMatches(
  matches: GrepMatch[],
  filePath: string,
  opts: GrepOptions,
  showFile: boolean
): string[] {
  const output: string[] = [];
  const prefix = showFile ? `${filePath}:` : "";

  if (opts.count) {
    output.push(`${prefix}${matches.length}`);
    return output;
  }

  for (const m of matches) {
    if (opts.onlyMatching) {
      for (const match of m.matches) {
        const linePrefix = opts.lineNumber ? `${m.lineNumber}:` : "";
        output.push(`${prefix}${linePrefix}${match}`);
      }
    } else {
      const linePrefix = opts.lineNumber ? `${m.lineNumber}:` : "";
      output.push(`${prefix}${linePrefix}${m.line}`);
    }
  }

  return output;
}

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then search files.
// ---------------------------------------------------------------------------

export function run(host: ToolHost): void {
  let result;

  try {
    const parser = new Parser(SPEC_FILE, host.argv);
    result = parser.parse();
  } catch (err: unknown) {
    if (err && typeof err === "object" && "errors" in err) {
      const errors = (err as { errors: Array<{ message: string }> }).errors;
      for (const error of errors) {
        host.stderr.write(`grep: ${error.message}\n`);
      }
      host.exit(2);
    }
    throw err;
  }

  if ("text" in result) {
    host.stdout.write(result.text + "\n");
    host.exit(0);
  }

  if ("version" in result && !("flags" in result)) {
    host.stdout.write(result.version + "\n");
    host.exit(0);
  }

  // -e and -f are in the spec but not implemented. Ignoring them would take
  // the first file name for the pattern and search for the wrong thing.
  const given = givenFlags(result);
  for (const [id, name] of [["regexp", "-e (--regexp)"], ["file", "-f (--file)"]]) {
    if (given.has(id)) {
      host.stderr.write(`grep: ${name} is not supported\n`);
      host.exitCode = 2;
      return;
    }
  }

  const flags = flagValues(result);
  const args = operands(result);
  const patternArg = (args.pattern as string | null) || "";
  const files = args.files as string[];

  const opts: GrepOptions = {
    fixedStrings: flags.fixed_strings || false,
    ignoreCase: flags.ignore_case || false,
    invertMatch: flags.invert_match || false,
    wordRegexp: flags.word_regexp || false,
    lineRegexp: flags.line_regexp || false,
    lineNumber: flags.line_number || false,
    count: flags.count || false,
    filesWithMatches: flags.files_with_matches || false,
    filesWithoutMatch: flags.files_without_match || false,
    onlyMatching: flags.only_matching || false,
    maxCount: flags.max_count ?? null,
  };

  try {
    const pattern = buildRegex(patternArg, opts);
    const showFile = files.length > 1;
    let anyMatch = false;

    const terminal = host.stdout.isTTY;
    // A file that cannot be searched is reported, and the rest still are.
    let trouble = false;
    // False once standard output takes no more, which ends the search.
    let open = true;
    const emit = (text: string): void => {
      open = host.stdout.write(text + "\n") !== false;
    };

    for (const filePath of files) {
      if (!open) break;
      // A name by itself, and a name in front of the colon of a match.
      const listed = onTerminal(filePath, terminal);
      const prefixed = onTerminal(filePath, terminal, quotef);
      const nameOnly = opts.filesWithMatches || opts.filesWithoutMatch;
      let count = 0;
      // As in GNU: matches written to the file being searched would be found
      // there, and written again, for ever. Where nothing is written until the
      // search is over (-c, -l, -L) or only once (-m 1), that cannot happen.
      const feeds = !nameOnly && !opts.count && (opts.maxCount === null || opts.maxCount > 1);

      try {
        searchFile(
          filePath,
          pattern,
          opts,
          (match) => {
            count++;
            // One match settles -l and -L.
            if (nameOnly) return false;
            if (opts.count) return true;
            for (const line of formatMatches([match], prefixed, opts, showFile)) emit(line);
            return open;
          },
          host.limits?.maxInput,
          (input) => {
            if (feeds && selfFeeding(host, input.fd) !== null) {
              throw new Error("input file is also the output");
            }
          },
        );
      } catch (err: unknown) {
        host.stderr.write(printable((err as Error).message) + "\n");
        trouble = true;
        continue;
      }

      if (opts.filesWithMatches) {
        if (count > 0) emit(listed);
      } else if (opts.filesWithoutMatch) {
        if (count === 0) emit(listed);
      } else if (opts.count) {
        emit(showFile ? `${prefixed}:${count}` : `${count}`);
      }
      // As before, -L alone does not make a match of anything.
      if (count > 0 && !opts.filesWithoutMatch) anyMatch = true;
    }

    if (trouble) {
      host.exitCode = 2;
      return;
    }
    // grep exits with 0 if matches found, 1 if not.
    host.exit(anyMatch ? 0 : 1);
  } catch (err: unknown) {
    if (err instanceof Error) {
      host.stderr.write(printable(err.message) + "\n");
    }
    host.exit(2);
  }
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
