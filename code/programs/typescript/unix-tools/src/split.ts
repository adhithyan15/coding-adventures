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

import { readFileSync, fstatSync } from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, flagValues, operands } from "./unix-parser.js";
import { createNodeFs } from "./node-safe-fs.js";
import { type File, type Info, type SafeFs, sameFile, splitOperand, using } from "./safe-fs.js";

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
    throw new Error(`split: invalid number of bytes: '${sizeStr}'`);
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
      throw new Error(`split: invalid number of bytes: '${sizeStr}'`);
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
// Business Logic: read the input, write the pieces.
// ---------------------------------------------------------------------------

/** The input: its bytes, and which file they came from. */
export interface SplitInput {
  readonly info: Pick<Info, "dev" | "ino">;
  readonly content: Buffer;
}

/** Read a named input through the capability. */
export function readInput(fs: SafeFs, filePath: string): SplitInput {
  const { parent, name } = splitOperand(filePath);
  return using(fs.openDir(parent), (dir) =>
    using(dir.openRead(name, true), (file: File) => {
      const info = file.info();
      if (info.kind !== "file") throw new Error(`'${filePath}' is not a regular file`);
      const parts: Buffer[] = [];
      const buffer = new Uint8Array(65536);
      for (let n = file.read(buffer); n > 0; n = file.read(buffer)) {
        parts.push(Buffer.from(buffer.slice(0, n)));
      }
      return { info, content: Buffer.concat(parts) };
    })
  );
}

/**
 * Write each chunk to its file, never over the input and never through a
 * link.
 *
 * @param created  Told each name just before it is written.
 */
export function writeChunks(
  fs: SafeFs,
  input: SplitInput,
  chunks: Array<[string, Uint8Array]>,
  umask: number,
  created: (filename: string) => void = () => {}
): void {
  const refuseInput = (info: Info | null, filename: string): void => {
    if (info !== null && sameFile(info, input.info as Info)) {
      throw new Error(`'${filename}' would overwrite input; aborting`);
    }
  };
  const inDirectory = (filename: string, body: (dir: ReturnType<SafeFs["openDir"]>, name: string) => void) => {
    const { parent, name, mustBeDir } = splitOperand(filename);
    if (mustBeDir || name === ".") throw new Error(`'${filename}' is not a file name`);
    using(fs.openDir(parent), (dir) => body(dir, name));
  };

  // First pass: look at every name, so a refusal leaves nothing half done.
  for (const [filename] of chunks) {
    inDirectory(filename, (dir, name) => {
      const existing = dir.lstat(name);
      if (existing === null) return;
      refuseInput(dir.stat(name), filename);
      if (existing.kind !== "file") throw new Error(`'${filename}' is not a regular file`);
    });
  }

  for (const [filename, content] of chunks) {
    created(filename);
    inDirectory(filename, (dir, name) => {
      const { file, created: isNew } = dir.openWrite(name);
      using(file, () => {
        const info = file.info();
        refuseInput(info, filename);
        if (info.kind !== "file") throw new Error(`'${filename}' is not a regular file`);
        file.truncate();
        file.write(content);
        if (isNew) file.chmod(0o666 & ~umask);
      });
    });
  }
}

/** A count on the command line: a whole, positive number. */
export function parseCount(text: string, what: string): number {
  const value = /^[0-9]+$/.test(text) ? Number(text) : 0;
  if (!(value > 0 && Number.isSafeInteger(value))) {
    throw new Error(`invalid ${what}: '${text}'`);
  }
  return value;
}

/**
 * The chunks the flags ask for.
 *
 * Lines are cut as bytes (latin1 maps each byte to one character and back),
 * so data that is not UTF-8 is not rewritten, and no newline is invented at
 * the end of a file that had none.
 */
export function planChunks(
  content: Buffer,
  flags: Readonly<Record<string, any>>,
  prefix: string,
  suffixOpts: SuffixOptions
): Array<[string, Buffer]> {
  if (suffixOpts.additionalSuffix.includes("/")) {
    throw new Error(`invalid suffix '${suffixOpts.additionalSuffix}', contains directory separator`);
  }
  parseCount(String(suffixOpts.suffixLength), "suffix length");
  if (flags.bytes !== undefined && flags.bytes !== null) {
    const byteCount = parseByteSize(flags.bytes);
    parseCount(String(byteCount), "number of bytes");
    return splitByBytes(content, byteCount, prefix, suffixOpts);
  }
  if (flags.number !== undefined && flags.number !== null) {
    const numChunks = parseCount(flags.number, "number of chunks");
    return splitByChunks(content, numChunks, prefix, suffixOpts);
  }
  const lineCount = parseCount(String(flags.lines ?? 1000), "number of lines");
  const lines = splitByLines(content.toString("latin1"), lineCount, prefix, suffixOpts);
  const unterminated = content.length > 0 && content[content.length - 1] !== 0x0a;
  return lines.map(([name, text], i) => [
    name,
    Buffer.from(unterminated && i === lines.length - 1 ? text.slice(0, -1) : text, "latin1"),
  ]);
}

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then split the file.
// ---------------------------------------------------------------------------

function main(): void {
  let result;

  try {
    const parser = new Parser(SPEC_FILE, process.argv);
    result = parser.parse();
  } catch (err: unknown) {
    if (err && typeof err === "object" && "errors" in err) {
      const errors = (err as { errors: Array<{ message: string }> }).errors;
      for (const error of errors) {
        process.stderr.write(`split: ${error.message}\n`);
      }
      process.exit(1);
    }
    throw err;
  }

  if ("text" in result) {
    process.stdout.write(result.text + "\n");
    process.exit(0);
  }

  if ("version" in result && !("flags" in result)) {
    process.stdout.write(result.version + "\n");
    process.exit(0);
  }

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

  try {
    const fs = createNodeFs(process.platform);
    // Standard input is described by its descriptor, so that
    // `split < xaa` still knows that xaa is its input.
    const input: SplitInput =
      filePath === "-"
        ? { info: fstatSync(0, { bigint: true }), content: readFileSync(0) }
        : readInput(fs, filePath);
    const chunks = planChunks(input.content, flags, prefix, suffixOpts);
    writeChunks(fs, input, chunks, process.umask(), (filename) => {
      if (flags.verbose) process.stderr.write(`creating file '${filename}'\n`);
    });
  } catch (err: unknown) {
    if (err instanceof Error) {
      process.stderr.write(`split: ${err.message.replace(/^split: /, "")}\n`);
    }
    process.exit(1);
  }
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

if (!process.env.VITEST) {
  main();
}
