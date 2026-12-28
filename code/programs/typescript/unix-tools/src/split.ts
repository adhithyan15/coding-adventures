/**
 * split -- split a file into pieces.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `split` utility in TypeScript.
 * It reads an input file and writes it out in fixed-size chunks. Each
 * chunk gets a unique filename based on a prefix and a suffix.
 *
 * === How split Works ===
 *
 *     split bigfile.txt          =>  xaa, xab, xac, ... (1000 lines each)
 *     split -l 100 bigfile.txt   =>  xaa, xab, ... (100 lines each)
 *     split -b 1024 data.bin     =>  xaa, xab, ... (1024 bytes each)
 *     split -l 50 data out_      =>  out_aa, out_ab, ... (prefix "out_")
 *
 * === Suffix Generation ===
 *
 * By default, split generates two-character alphabetic suffixes:
 *
 *     aa, ab, ac, ..., az, ba, bb, ..., zz
 *
 * This gives 26^2 = 676 possible output files with the default
 * suffix length of 2.
 *
 * With -d (--numeric-suffixes), numeric suffixes are used instead:
 *
 *     00, 01, 02, ..., 99
 *
 * With -x (--hex-suffixes), hexadecimal suffixes are used:
 *
 *     00, 01, ..., 09, 0a, 0b, ..., ff
 *
 * The suffix length can be changed with -a N (default: 2).
 *
 * === Split Modes ===
 *
 *     -l N   Split by line count (default: 1000 lines per file)
 *     -b N   Split by byte count (e.g., -b 1024, -b 1M)
 *     -n N   Split into exactly N chunks
 *
 * These modes are mutually exclusive.
 *
 * === Safety ===
 *
 *     split xaa            refused: output "xaa" is the input
 *     split < xaa          refused the same way
 *     xab -> ~/.profile    refused: an output is never a link
 *
 * Every output is checked before the first is written, and checked again on
 * the open file before it is truncated. Files are reached through an injected
 * `SafeFs` (`safe-fs.ts`).
 *
 * @module split
 */

import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { flagValues, operands } from "./unix-parser.js";
import { runAsProgram } from "./node-io.js";
import { type Exit, type OpenFs, type ToolIo, openOrRefuse, parseCommandLine, quoting } from "./tool-io.js";
import { type File, type Info, type SafeFs, sameFile, splitOperand, using } from "./safe-fs.js";
import { failure, quoteaf } from "./quote.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename_split = fileURLToPath(import.meta.url);
const __dirname_split = path.dirname(__filename_split);
const SPEC_FILE = path.resolve(__dirname_split, "..", "split.json");

// ---------------------------------------------------------------------------
// Types: Options that control split's behavior.
// ---------------------------------------------------------------------------

/**
 * Configuration for suffix generation.
 */
export interface SuffixOptions {
  /** Length of the suffix (default 2). */
  suffixLength: number;
  /** Use numeric suffixes instead of alphabetic (-d). */
  numeric: boolean;
  /** Use hexadecimal suffixes (-x). */
  hex: boolean;
  /** Additional suffix appended to each filename. */
  additionalSuffix: string;
}

// ---------------------------------------------------------------------------
// Business Logic: Generate output filenames.
// ---------------------------------------------------------------------------

/**
 * Generate a suffix string for the given chunk index.
 *
 * The suffix encodes the chunk number in the chosen base:
 * - Alphabetic (default): aa, ab, ..., az, ba, ..., zz
 * - Numeric (-d): 00, 01, ..., 99
 * - Hex (-x): 00, 01, ..., 0f, 10, ..., ff
 *
 * The suffix is zero/a-padded to the specified length.
 *
 * @param index   The chunk index (0-based).
 * @param opts    Suffix options.
 * @returns       The suffix string.
 * @throws        If the index exceeds the suffix space.
 *
 * @example
 * ```ts
 * generateSuffix(0, { suffixLength: 2, numeric: false, hex: false, additionalSuffix: "" });
 * // => "aa"
 * generateSuffix(27, { suffixLength: 2, numeric: false, hex: false, additionalSuffix: "" });
 * // => "bb"
 * generateSuffix(5, { suffixLength: 2, numeric: true, hex: false, additionalSuffix: "" });
 * // => "05"
 * ```
 */
export function generateSuffix(index: number, opts: SuffixOptions): string {
  if (opts.numeric) {
    // Numeric: base-10 encoding.
    const maxValue = Math.pow(10, opts.suffixLength);
    if (index >= maxValue) {
      throw new Error(
        `split: output file suffixes exhausted (max ${maxValue} files with -a ${opts.suffixLength})`
      );
    }
    return String(index).padStart(opts.suffixLength, "0");
  }

  if (opts.hex) {
    // Hexadecimal: base-16 encoding.
    const maxValue = Math.pow(16, opts.suffixLength);
    if (index >= maxValue) {
      throw new Error(
        `split: output file suffixes exhausted (max ${maxValue} files with -a ${opts.suffixLength})`
      );
    }
    return index.toString(16).padStart(opts.suffixLength, "0");
  }

  // Alphabetic: base-26 encoding using a-z.
  const maxValue = Math.pow(26, opts.suffixLength);
  if (index >= maxValue) {
    throw new Error(
      `split: output file suffixes exhausted (max ${maxValue} files with -a ${opts.suffixLength})`
    );
  }

  let result = "";
  let remaining = index;

  for (let pos = 0; pos < opts.suffixLength; pos++) {
    const charIndex = remaining % 26;
    result = String.fromCharCode(97 + charIndex) + result;  // 'a' = 97
    remaining = Math.floor(remaining / 26);
  }

  return result;
}

// ---------------------------------------------------------------------------
// Business Logic: Generate full output filename.
// ---------------------------------------------------------------------------

/**
 * Generate the full output filename for a chunk.
 *
 * @param prefix  The filename prefix (default "x").
 * @param index   The chunk index (0-based).
 * @param opts    Suffix options.
 * @returns       The complete filename.
 *
 * @example
 * ```ts
 * generateFilename("x", 0, { suffixLength: 2, numeric: false, hex: false, additionalSuffix: "" });
 * // => "xaa"
 * generateFilename("out_", 3, { suffixLength: 2, numeric: true, hex: false, additionalSuffix: ".txt" });
 * // => "out_03.txt"
 * ```
 */
export function generateFilename(
  prefix: string,
  index: number,
  opts: SuffixOptions
): string {
  return prefix + generateSuffix(index, opts) + opts.additionalSuffix;
}

// ---------------------------------------------------------------------------
// Business Logic: Split content by line count.
// ---------------------------------------------------------------------------

/**
 * Split text content into chunks of N lines each.
 *
 * Returns an array of [filename, content] pairs. The last chunk may
 * have fewer than N lines.
 *
 * @param content    The full text content to split.
 * @param lineCount  Number of lines per output file.
 * @param prefix     Output filename prefix.
 * @param suffixOpts Suffix generation options.
 * @returns          Array of [filename, content] pairs.
 *
 * @example
 * ```ts
 * splitByLines("a\nb\nc\nd\ne\n", 2, "x", defaultSuffixOpts);
 * // => [["xaa", "a\nb\n"], ["xab", "c\nd\n"], ["xac", "e\n"]]
 * ```
 */
export function splitByLines(
  content: string,
  lineCount: number,
  prefix: string,
  suffixOpts: SuffixOptions
): Array<[string, string]> {
  const results: Array<[string, string]> = [];

  // Split into lines, preserving line endings by re-adding them.
  const lines = content.split("\n");

  // Remove trailing empty string from split if content ends with \n.
  if (lines.length > 0 && lines[lines.length - 1] === "") {
    lines.pop();
  }

  if (lines.length === 0) {
    return results;
  }

  let chunkIndex = 0;

  for (let i = 0; i < lines.length; i += lineCount) {
    const chunk = lines.slice(i, i + lineCount);
    const filename = generateFilename(prefix, chunkIndex, suffixOpts);
    const chunkContent = chunk.join("\n") + "\n";
    results.push([filename, chunkContent]);
    chunkIndex++;
  }

  return results;
}

// ---------------------------------------------------------------------------
// Business Logic: Split content by byte count.
// ---------------------------------------------------------------------------

/**
 * Parse a byte size string like "1024", "1K", "1M", "1G".
 *
 * Supported suffixes (case-insensitive):
 * - K or KB: kilobytes (1024)
 * - M or MB: megabytes (1024^2)
 * - G or GB: gigabytes (1024^3)
 *
 * @param sizeStr  The size string to parse.
 * @returns        The size in bytes.
 * @throws         If the string is not a valid size.
 */
export function parseByteSize(sizeStr: string): number {
  const match = sizeStr.match(/^(\d+)\s*([kmg]b?)?$/i);

  if (!match) {
    throw new Error(`split: invalid number of bytes: ${quoteaf(sizeStr)}`);
  }

  const value = parseInt(match[1], 10);
  const suffix = (match[2] || "").toUpperCase();

  switch (suffix) {
    case "K":
    case "KB":
      return value * 1024;
    case "M":
    case "MB":
      return value * 1024 * 1024;
    case "G":
    case "GB":
      return value * 1024 * 1024 * 1024;
    case "":
      return value;
    default:
      throw new Error(`split: invalid number of bytes: ${quoteaf(sizeStr)}`);
  }
}

/**
 * Split binary/text content into chunks of N bytes each.
 *
 * @param content    The content as a Buffer.
 * @param byteCount  Number of bytes per output file.
 * @param prefix     Output filename prefix.
 * @param suffixOpts Suffix generation options.
 * @returns          Array of [filename, content] pairs.
 */
export function splitByBytes(
  content: Buffer,
  byteCount: number,
  prefix: string,
  suffixOpts: SuffixOptions
): Array<[string, Buffer]> {
  const results: Array<[string, Buffer]> = [];

  if (content.length === 0) {
    return results;
  }

  let chunkIndex = 0;

  for (let i = 0; i < content.length; i += byteCount) {
    const chunk = content.subarray(i, i + byteCount);
    const filename = generateFilename(prefix, chunkIndex, suffixOpts);
    results.push([filename, chunk]);
    chunkIndex++;
  }

  return results;
}

// ---------------------------------------------------------------------------
// Business Logic: Split content into N equal chunks.
// ---------------------------------------------------------------------------

/**
 * Split content into exactly N chunks (by bytes).
 *
 * Each chunk gets approximately contentLength / N bytes. The last
 * chunk gets any remainder.
 *
 * @param content    The content as a Buffer.
 * @param numChunks  Number of output files.
 * @param prefix     Output filename prefix.
 * @param suffixOpts Suffix generation options.
 * @returns          Array of [filename, content] pairs.
 */
export function splitByChunks(
  content: Buffer,
  numChunks: number,
  prefix: string,
  suffixOpts: SuffixOptions
): Array<[string, Buffer]> {
  const results: Array<[string, Buffer]> = [];

  if (content.length === 0 || numChunks <= 0) {
    return results;
  }

  const chunkSize = Math.ceil(content.length / numChunks);

  for (let i = 0; i < numChunks; i++) {
    const start = i * chunkSize;
    if (start >= content.length) break;
    const end = Math.min(start + chunkSize, content.length);
    const chunk = content.subarray(start, end);
    const filename = generateFilename(prefix, i, suffixOpts);
    results.push([filename, chunk]);
  }

  return results;
}

// ---------------------------------------------------------------------------
// Business Logic: stream the input into the pieces.
// ---------------------------------------------------------------------------
//
// The input is read a buffer at a time and copied straight out, so a file
// larger than memory splits like any other:
//
//     read 64 KiB ──cut at line or byte limit──> current piece ──> next piece

/** The input: which file it is, how big if known, and its bytes in turn. */
export interface SplitInput {
  readonly info: Pick<Info, "dev" | "ino">;
  /** null for a pipe or terminal. */
  readonly size: number | null;
  read(buffer: Uint8Array): number;
  close(): void;
}

/** Split also reads standard input. */
export interface SplitIo extends ToolIo {
  stdin(): SplitInput;
}

/** Open a named input through the capability. */
export function openInput(fs: SafeFs, filePath: string): SplitInput {
  const { parent, name } = splitOperand(filePath);
  return using(fs.openDir(parent), (dir) => {
    const file = dir.openRead(name, true);
    const info = file.info();
    if (info.kind !== "file") {
      file.close();
      throw new Error(`${quoteaf(filePath)} is not a regular file`);
    }
    return {
      info,
      size: Number(info.size),
      read: (buffer: Uint8Array) => file.read(buffer),
      close: () => file.close(),
    };
  });
}

/** A count on the command line: a whole, positive number. */
export function parseCount(text: string, what: string): number {
  const value = /^[0-9]+$/.test(text) ? Number(text) : 0;
  if (!(value > 0 && Number.isSafeInteger(value))) {
    throw new Error(`invalid ${what}: ${quoteaf(text)}`);
  }
  return value;
}

/** A name can hold 255 bytes; a longer suffix is a mistake, not a wish. */
export const MAX_SUFFIX_LENGTH = 32;

export interface SplitMode {
  by: "lines" | "bytes" | "number";
  count: number;
}

/** Check the flags before anything is opened. */
export function planSplit(
  flags: Readonly<Record<string, any>>,
  suffixOpts: SuffixOptions
): SplitMode {
  if (suffixOpts.additionalSuffix.includes("/")) {
    throw new Error(`invalid suffix ${quoteaf(suffixOpts.additionalSuffix)}, contains directory separator`);
  }
  const length = parseCount(String(suffixOpts.suffixLength), "suffix length");
  if (length > MAX_SUFFIX_LENGTH) {
    throw new Error(`invalid suffix length: ${quoteaf(String(length))} (at most ${MAX_SUFFIX_LENGTH})`);
  }
  if (flags.bytes !== undefined && flags.bytes !== null) {
    const count = parseByteSize(flags.bytes);
    return { by: "bytes", count: parseCount(String(count), "number of bytes") };
  }
  if (flags.number !== undefined && flags.number !== null) {
    return { by: "number", count: parseCount(flags.number, "number of chunks") };
  }
  return { by: "lines", count: parseCount(String(flags.lines ?? 1000), "number of lines") };
}

/** A piece being written, and the mode it gets once complete. */
interface Piece {
  file: File;
  /** null for a file that already existed: it keeps its own. */
  mode: number | null;
}

/**
 * Open one piece for writing: never the input, never through a link. The last
 * word is had by the *open* file, before it is truncated.
 */
function openPiece(fs: SafeFs, input: SplitInput, filename: string, umask: number): Piece {
  const { parent, name, mustBeDir } = splitOperand(filename);
  if (mustBeDir || name === ".") throw new Error(`${quoteaf(filename)} is not a file name`);
  return using(fs.openDir(parent), (dir) => {
    const irregular = `${quoteaf(filename)} is not a regular file`;
    const existing = dir.lstat(name);
    if (existing !== null && existing.kind !== "file") throw new Error(irregular);
    const { file, created } = dir.openWrite(name);
    try {
      const info = file.info();
      if (sameFile(info, input.info as Info)) {
        throw new Error(`${quoteaf(filename)} would overwrite input; aborting`);
      }
      if (info.kind !== "file") throw new Error(irregular);
      file.truncate();
      // A new file stays 0600 until it is complete.
      return { file, mode: created ? 0o666 & ~umask : null };
    } catch (err) {
      file.close();
      throw err;
    }
  });
}

/**
 * Copy the input into pieces. Lines are cut as bytes, so data that is not
 * UTF-8 is not rewritten and no newline is invented.
 *
 * @param created  Told each name just before it is written.
 */
export function splitStream(
  fs: SafeFs,
  input: SplitInput,
  mode: SplitMode,
  prefix: string,
  suffixOpts: SuffixOptions,
  umask: number,
  created: (filename: string) => void = () => {}
): void {
  let limit = mode.count;
  if (mode.by === "number") {
    if (input.size === null) throw new Error("cannot determine the size of the input for -n");
    limit = Math.ceil(input.size / mode.count);
  }

  const buffer = Buffer.alloc(65536);
  // Files under /proc claim to be empty and are not.
  if (mode.by === "number" && input.size === 0) {
    if (input.read(buffer) > 0) throw new Error("cannot determine the size of the input for -n");
    return;
  }
  let piece: Piece | null = null;
  let pieces = 0;
  let filled = 0; // lines or bytes in the current piece
  const finish = (): void => {
    if (piece !== null && piece.mode !== null) piece.file.chmod(piece.mode);
    piece?.file.close();
    piece = null;
    filled = 0;
  };

  try {
    for (let n = input.read(buffer); n > 0; n = input.read(buffer)) {
      for (let start = 0; start < n; ) {
        if (piece === null) {
          const filename = generateFilename(prefix, pieces++, suffixOpts);
          created(filename);
          piece = openPiece(fs, input, filename, umask);
        }
        // The last of -n takes whatever is left, even if the file has grown.
        const last = mode.by === "number" && pieces === mode.count;
        let end = start;
        if (mode.by === "lines") {
          while (end < n && filled < limit) {
            const newline = buffer.indexOf(0x0a, end);
            if (newline < 0 || newline >= n) end = n;
            else {
              end = newline + 1;
              filled++;
            }
          }
        } else {
          end = last ? n : Math.min(n, start + limit - filled);
          filled += end - start;
        }
        piece.file.write(buffer.subarray(start, end));
        start = end;
        if (filled >= limit && !last) finish();
      }
    }
    finish();
  } finally {
    // After a failure the piece is closed as it is: unfinished, and private.
    (piece as Piece | null)?.file.close();
  }
}

// ---------------------------------------------------------------------------
// The command line: parse, refuse what must be refused, then act.
// ---------------------------------------------------------------------------

/** The whole program, given everything it may touch (see `tool-io.ts`). */
export function run(argv: string[], terminal: SplitIo, openFs: OpenFs, exit: Exit): void {
  const result = parseCommandLine("split", SPEC_FILE, argv, terminal, exit);
  if (result === null) return;
  const io = quoting(terminal);

  const flags = flagValues(result);
  // The spec supplies both defaults, "-" and "x".
  const args = operands(result);
  const filePath = args.file as string;
  const prefix = args.prefix as string;

  const suffixOpts: SuffixOptions = {
    suffixLength: flags.suffix_length ?? 2,
    numeric: flags.numeric_suffixes || false,
    hex: flags.hex_suffixes || false,
    additionalSuffix: flags.additional_suffix || "",
  };

  const fs = openOrRefuse("split", openFs, io, exit);
  if (fs === null) return;

  try {
    const mode = planSplit(flags, suffixOpts);
    const input = filePath === "-" ? io.stdin() : openInput(fs, filePath);
    using(input, () => {
      splitStream(fs, input, mode, prefix, suffixOpts, io.umask(), (filename) => {
        if (flags.verbose) io.stderr(`creating file ${quoteaf(filename)}\n`);
      });
    });
  } catch (err: unknown) {
    if (err instanceof Error) {
      io.stderr(`split: ${failure(err).replace(/^split: /, "")}\n`);
    }
    return exit(1);
  }
  exit(0);
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

runAsProgram(import.meta.url, run);
