/**
 * cmp -- compare two files byte by byte.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the POSIX `cmp` utility in TypeScript.
 * It reads two files and compares them byte by byte, reporting the
 * first position where they differ.
 *
 * === How cmp Works ===
 *
 * The simplest comparison tool: read both files simultaneously, one
 * byte at a time, and stop at the first difference:
 *
 *     $ cmp file1.txt file2.txt
 *     file1.txt file2.txt differ: byte 42, line 3
 *
 * If the files are identical, cmp produces no output and exits with
 * status 0. If they differ, it exits with status 1. If an error
 * occurs (e.g., file not found), it exits with status 2.
 *
 * === Modes of Operation ===
 *
 *     Default:  Report first difference (byte number, line number)
 *     -l:       List ALL differences (byte number, byte1, byte2)
 *     -s:       Silent -- no output, just exit status
 *     -b:       Print differing bytes as characters
 *
 * === Byte Position Counting ===
 *
 * cmp counts bytes starting from 1 (not 0). Line numbers also start
 * from 1. Every newline (0x0A) increments the line counter.
 *
 *     Byte:    H  e  l  l  o  \n  W  o  r  l  d
 *     Position: 1  2  3  4  5   6  7  8  9 10 11
 *     Line:    1  1  1  1  1   1  2  2  2  2  2
 *
 * Note that the newline byte itself is on the line it terminates,
 * and the line counter increments AFTER it.
 *
 * @module cmp
 */

import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, flagValues, operands } from "./unix-parser.js";
import { runAsTool } from "./node-io.js";
import { selfFeeding, stdinStream, type ToolHost } from "./tool-io.js";
import { failure, quotef } from "./quote.js";
import { atMost, CHUNK, openInput, type InputStream } from "./input.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename_cmp = fileURLToPath(import.meta.url);
const __dirname_cmp = path.dirname(__filename_cmp);
const SPEC_FILE = path.resolve(__dirname_cmp, "..", "cmp.json");

// ---------------------------------------------------------------------------
// Types: Options that control cmp's behavior.
// ---------------------------------------------------------------------------

/**
 * Configuration options for byte-level file comparison.
 *
 * These map directly to the cmp command-line flags:
 *
 *     Flag   Option        Meaning
 *     ----   ------        -------
 *     -l     list          List all differences (not just first)
 *     -s     silent        No output, exit status only
 *     -b     printBytes    Print differing bytes as characters
 *     -i     skipBytes     Skip the first N bytes of each file
 *     -n     maxBytes      Compare at most N bytes
 */
export interface CmpOptions {
  /** List all differences, not just the first (-l). */
  list: boolean;
  /** Silent mode -- produce no output (-s). */
  silent: boolean;
  /** Print differing bytes as printable characters (-b). */
  printBytes: boolean;
  /** Number of bytes to skip at the start of each file (-i). */
  skipBytes: number;
  /** Maximum number of bytes to compare (-n). Zero means no limit. */
  maxBytes: number;
}

// ---------------------------------------------------------------------------
// Result Types: Structured output from comparison.
// ---------------------------------------------------------------------------

/**
 * A single byte difference between two files.
 *
 * Used when running in list mode (-l) to record every position
 * where the files disagree.
 */
export interface ByteDifference {
  /** 1-based byte position where the difference occurs. */
  byteNumber: number;
  /** Line number (1-based) at this position in file 1. */
  lineNumber: number;
  /** The byte value from file 1 (0-255). */
  byte1: number;
  /** The byte value from file 2 (0-255). */
  byte2: number;
}

/**
 * The result of comparing two files byte by byte.
 *
 * This structure captures everything needed to produce cmp's output
 * in any mode (default, list, silent, print-bytes).
 */
export interface CmpResult {
  /** Are the compared regions identical? */
  identical: boolean;
  /** The first difference found (undefined if identical). */
  firstDiff?: ByteDifference;
  /** All differences found (populated only in list mode). */
  allDiffs: ByteDifference[];
  /** True if one file is a prefix of the other (EOF reached early). */
  eofReached: boolean;
  /** Which file hit EOF first: 1 or 2 (0 if neither). */
  eofFile: 0 | 1 | 2;
}

// ---------------------------------------------------------------------------
// Business Logic: Compare two buffers byte by byte.
// ---------------------------------------------------------------------------

/**
 * Compare two byte buffers and report differences.
 *
 * This is the core comparison engine. It works on Buffers rather
 * than files so that it can be easily tested without touching the
 * filesystem.
 *
 * The algorithm is simple: walk both buffers in lockstep, comparing
 * each byte. Track the current line number by counting newlines.
 *
 *     buf1:  [72, 101, 108, 108, 111]   "Hello"
 *     buf2:  [72, 101, 76,  108, 111]   "HeLlo"
 *                        ^
 *                   byte 3, line 1 -- first difference
 *
 * @param buf1      First buffer to compare.
 * @param buf2      Second buffer to compare.
 * @param opts      Comparison options (skip, max, list mode).
 * @returns         A CmpResult describing the comparison outcome.
 *
 * @example
 * ```ts
 * const a = Buffer.from("hello\nworld");
 * const b = Buffer.from("hello\nWORLD");
 * const result = compareBuffers(a, b, { list: false, silent: false, printBytes: false, skipBytes: 0, maxBytes: 0 });
 * // result.identical === false
 * // result.firstDiff.byteNumber === 7 (the 'w' vs 'W')
 * // result.firstDiff.lineNumber === 2
 * ```
 */
export function compareBuffers(
  buf1: Buffer,
  buf2: Buffer,
  opts: CmpOptions
): CmpResult {
  // --- Step 1: Apply the skip offset -----------------------------------
  // The -i flag tells cmp to skip the first N bytes of BOTH files.
  // This is useful for ignoring headers in binary files.

  const start = opts.skipBytes;
  const effective1 = buf1.subarray(start);
  const effective2 = buf2.subarray(start);

  // --- Step 2: Determine comparison length -----------------------------
  // We compare the shorter of the two buffers, then check if one
  // is longer (indicating an EOF difference).

  const len1 = effective1.length;
  const len2 = effective2.length;
  let compareLen = Math.min(len1, len2);

  // If -n was given, cap the comparison length.
  if (opts.maxBytes > 0) {
    compareLen = Math.min(compareLen, opts.maxBytes);
  }

  // --- Step 3: Walk both buffers in lockstep ---------------------------

  const allDiffs: ByteDifference[] = [];
  let firstDiff: ByteDifference | undefined;
  let lineNumber = 1;

  for (let i = 0; i < compareLen; i++) {
    const b1 = effective1[i];
    const b2 = effective2[i];

    // Check for a difference at this position.
    if (b1 !== b2) {
      const diff: ByteDifference = {
        byteNumber: start + i + 1, // 1-based
        lineNumber,
        byte1: b1,
        byte2: b2,
      };

      if (!firstDiff) {
        firstDiff = diff;
      }

      if (opts.list) {
        allDiffs.push(diff);
      } else if (!opts.silent) {
        // In default mode, we only need the first difference.
        // We can stop early.
        return {
          identical: false,
          firstDiff,
          allDiffs,
          eofReached: false,
          eofFile: 0,
        };
      } else {
        // Silent mode: we know they differ, exit immediately.
        return {
          identical: false,
          firstDiff,
          allDiffs,
          eofReached: false,
          eofFile: 0,
        };
      }
    }

    // Track line numbers: newline (0x0A) increments the counter.
    if (b1 === 0x0a) {
      lineNumber++;
    }
  }

  // --- Step 4: Check for EOF differences -------------------------------
  // If we've compared all bytes in the overlap region but one file
  // is longer, cmp reports "EOF on file X".

  // Only check EOF if maxBytes wasn't limiting us, or if we compared
  // fewer bytes than maxBytes requested.
  const maxEffective = opts.maxBytes > 0 ? opts.maxBytes : Infinity;
  if (len1 !== len2 && compareLen < maxEffective) {
    const eofFile: 1 | 2 = len1 < len2 ? 1 : 2;
    return {
      identical: false,
      firstDiff,
      allDiffs,
      eofReached: true,
      eofFile,
    };
  }

  // --- Step 5: Return the result ---------------------------------------

  if (firstDiff) {
    // We found differences (list mode collected them all).
    return {
      identical: false,
      firstDiff,
      allDiffs,
      eofReached: false,
      eofFile: 0,
    };
  }

  // Files are identical in the compared region.
  return {
    identical: true,
    allDiffs: [],
    eofReached: false,
    eofFile: 0,
  };
}

// ---------------------------------------------------------------------------
// Business Logic: Compare two inputs a piece at a time.
// ---------------------------------------------------------------------------

/** What `compareStreams` found. */
export interface StreamCmpResult {
  identical: boolean;
  firstDiff?: ByteDifference;
  /** Which input ended first: 1 or 2, or 0 if neither did. */
  eofFile: 0 | 1 | 2;
  /** The length of the one that ended, and its count of lines. */
  bytes: number;
  lines: number;
}

/** One input, its pieces filled, its bytes and newlines counted. */
function side(input: InputStream) {
  const buffer = Buffer.alloc(CHUNK);
  const newlines = (from: Buffer): number => {
    let found = 0;
    for (let at = from.indexOf(10); at >= 0; at = from.indexOf(10, at + 1)) found++;
    return found;
  };
  const state = {
    bytes: 0,
    lines: 1,
    /** The next `want` bytes, fewer only at the end of the input. */
    fill(want: number = CHUNK): Buffer {
      let have = 0;
      while (have < want) {
        const count = input.read(buffer.subarray(have, want));
        if (count === 0) break;
        have += count;
      }
      const piece = buffer.subarray(0, have);
      state.bytes += have;
      state.lines += newlines(piece);
      return piece;
    },
    skip(count: number): void {
      let left = count;
      while (left > 0) {
        const got = state.fill(Math.min(left, CHUNK)).length;
        if (got === 0) return;
        left -= got;
      }
    },
  };
  return state;
}

/**
 * `compareBuffers` for inputs too long to hold, with the same answers. It reads
 * the two in step and stops at the first difference, or, listing, hands each to
 * `each` as it is found; `each` answers false to stop.
 */
export function compareStreams(
  input1: InputStream,
  input2: InputStream,
  opts: CmpOptions,
  each: (diff: ByteDifference) => boolean | void = () => {},
): StreamCmpResult {
  const one = side(input1);
  const two = side(input2);
  one.skip(opts.skipBytes);
  two.skip(opts.skipBytes);

  let firstDiff: ByteDifference | undefined;
  let lineNumber = 1;
  let compared = 0;
  const limit = opts.maxBytes > 0 ? opts.maxBytes : Infinity;
  const result = (eofFile: 0 | 1 | 2): StreamCmpResult => {
    const ended = eofFile === 2 ? two : one;
    return {
      identical: !firstDiff && eofFile === 0,
      firstDiff,
      eofFile,
      bytes: ended.bytes,
      lines: ended.lines,
    };
  };

  while (compared < limit) {
    const piece1 = one.fill();
    const piece2 = two.fill();
    const both = Math.min(piece1.length, piece2.length, limit - compared);
    for (let i = 0; i < both; i++) {
      const byte1 = piece1[i];
      const byte2 = piece2[i];
      if (byte1 !== byte2) {
        const byteNumber = opts.skipBytes + compared + i + 1;
        const diff = { byteNumber, lineNumber, byte1, byte2 };
        firstDiff ??= diff;
        if (!opts.list || each(diff) === false) return result(0);
      }
      if (byte1 === 0x0a) lineNumber++;
    }
    compared += both;
    if (compared >= limit) break;
    if (piece1.length !== piece2.length) return result(piece1.length < piece2.length ? 1 : 2);
    if (piece1.length === 0) break;
  }
  return result(0);
}

// ---------------------------------------------------------------------------
// Business Logic: Format output for display.
// ---------------------------------------------------------------------------

/**
 * Format a byte value for display with -b (print-bytes) flag.
 *
 * Printable ASCII characters (0x20-0x7E) are shown as themselves.
 * Non-printable bytes are shown in octal notation.
 *
 *     formatByte(65)  => "A"      (printable)
 *     formatByte(10)  => "\\n"    (newline -- special case)
 *     formatByte(0)   => "\\0"    (null -- special case)
 *     formatByte(128) => "200"    (octal)
 *
 * @param byte  A byte value (0-255).
 * @returns     A human-readable string representation.
 */
export function formatByte(byte: number): string {
  // Special named characters that cmp traditionally shows by name.
  const specialNames: Record<number, string> = {
    0x00: "\\0",   // null
    0x07: "\\a",   // bell
    0x08: "\\b",   // backspace
    0x09: "\\t",   // tab
    0x0a: "\\n",   // newline
    0x0b: "\\v",   // vertical tab
    0x0c: "\\f",   // form feed
    0x0d: "\\r",   // carriage return
  };

  if (byte in specialNames) {
    return specialNames[byte];
  }

  // Printable ASCII range: space (0x20) through tilde (0x7E).
  if (byte >= 0x20 && byte <= 0x7e) {
    return String.fromCharCode(byte);
  }

  // Everything else: show in octal.
  return "\\" + byte.toString(8).padStart(3, "0");
}

/**
 * Format the default-mode output line.
 *
 * The standard format for cmp's first-difference report:
 *
 *     file1 file2 differ: byte NN, line NN
 *
 * With -b, each byte value is appended in parentheses:
 *
 *     file1 file2 differ: byte NN, line NN is OOO CHAR1 OOO CHAR2
 *
 * @param file1Name  Name of the first file.
 * @param file2Name  Name of the second file.
 * @param diff       The byte difference to report.
 * @param printBytes Whether to include byte representations.
 * @returns          The formatted output line.
 */
export function formatDefaultDiff(
  file1Name: string,
  file2Name: string,
  diff: ByteDifference,
  printBytes: boolean
): string {
  let line = `${file1Name} ${file2Name} differ: byte ${diff.byteNumber}, line ${diff.lineNumber}`;
  if (printBytes) {
    const oct1 = diff.byte1.toString(8);
    const oct2 = diff.byte2.toString(8);
    line += ` is ${oct1} ${formatByte(diff.byte1)} ${oct2} ${formatByte(diff.byte2)}`;
  }
  return line;
}

/**
 * Format a list-mode (-l) output line.
 *
 * In list mode, each difference is reported as:
 *
 *     BYTE_NUMBER OCTAL1 OCTAL2
 *
 * With -b, character representations are added:
 *
 *     BYTE_NUMBER OCTAL1 CHAR1 OCTAL2 CHAR2
 *
 * @param diff       The byte difference.
 * @param printBytes Whether to include character representations.
 * @returns          The formatted line.
 */
export function formatListDiff(
  diff: ByteDifference,
  printBytes: boolean
): string {
  const oct1 = diff.byte1.toString(8).padStart(3, " ");
  const oct2 = diff.byte2.toString(8).padStart(3, " ");

  if (printBytes) {
    return `${diff.byteNumber.toString().padStart(6, " ")} ${oct1} ${formatByte(diff.byte1)}  ${oct2} ${formatByte(diff.byte2)}`;
  }

  return `${diff.byteNumber.toString().padStart(6, " ")} ${oct1} ${oct2}`;
}

/**
 * Format an EOF message.
 *
 * When one file is shorter than the other, cmp reports:
 *
 *     cmp: EOF on fileName after byte NN, line NN
 *
 * @param fileName   The file that ended early.
 * @param byteCount  Total bytes compared before EOF.
 * @param lineCount  Line number at EOF.
 * @returns          The formatted EOF message.
 */
export function formatEof(
  fileName: string,
  byteCount: number,
  lineCount: number
): string {
  return `cmp: EOF on ${fileName} after byte ${byteCount}, line ${lineCount}`;
}

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then compare files.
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
        host.stderr.write(`cmp: ${error.message}\n`);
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

  const flags = flagValues(result);
  const args = operands(result);

  const file1Path = args.file1 as string;
  const file2Path = args.file2 as string || "-";

  const opts: CmpOptions = {
    list: flags.list || false,
    silent: flags.silent || false,
    printBytes: flags.print_bytes || false,
    skipBytes: flags.ignore_initial ? parseInt(flags.ignore_initial as string, 10) : 0,
    maxBytes: (flags.max_bytes as number) || 0,
  };

  const max = host.limits?.maxInput;
  const inputs: InputStream[] = [];
  /** Open, compare and report: the answer is the status to leave with. */
  const compare = (): number => {
    // `cmp -l s t >> s` writes to what it reads; s is then read only as far
    // as it went to begin with.
    const open = (input: InputStream): InputStream => {
      inputs.push(input);
      const size = selfFeeding(host, input.fd);
      return size === null ? input : atMost(input, size);
    };
    const input1 = open(openInput(file1Path, { max }));
    const input2 = open(
      file2Path === "-" ? stdinStream(host, "/dev/stdin") : openInput(file2Path, { max }),
    );

    // -l can find a difference in every byte, so each is written as found.
    const listed = (diff: ByteDifference) =>
      host.stdout.write(formatListDiff(diff, opts.printBytes) + "\n") !== false;
    const found = compareStreams(input1, input2, opts, opts.silent ? () => false : listed);

    if (found.identical) return 0;
    if (opts.silent) return 1;

    if (found.eofFile !== 0) {
      const eofName = found.eofFile === 1 ? file1Path : file2Path;
      host.stderr.write(formatEof(quotef(eofName), found.bytes, found.lines) + "\n");
    } else if (!opts.list) {
      host.stdout.write(
        formatDefaultDiff(file1Path, file2Path, found.firstDiff!, opts.printBytes) + "\n"
      );
    }
    return 1;
  };

  let status = 2;
  try {
    status = compare();
  } catch (err: unknown) {
    if (err instanceof Error) {
      host.stderr.write(`cmp: ${failure(err)}\n`);
    }
  } finally {
    for (const input of inputs) input.close();
  }
  host.exit(status);
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
