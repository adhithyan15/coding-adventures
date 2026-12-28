/**
 * md5sum -- compute and check MD5 message digest.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `md5sum` utility in TypeScript.
 * It computes MD5 checksums for files and can verify previously computed
 * checksums.
 *
 * === How MD5 Works (Simplified) ===
 *
 * MD5 (Message Digest Algorithm 5) produces a 128-bit (16-byte) hash
 * value, conventionally displayed as a 32-character hexadecimal string.
 *
 * While MD5 is cryptographically broken (collisions can be crafted),
 * it's still widely used for:
 * - Verifying file integrity after transfer
 * - Detecting accidental corruption
 * - Checksumming in non-security contexts
 *
 * === Output Format ===
 *
 * For each file, md5sum prints:
 *
 *     d41d8cd98f00b204e9800998ecf8427e  filename
 *
 * The format is: 32-char hex hash, two spaces, filename.
 * In binary mode, the two spaces become a space and asterisk: " *".
 *
 * === Check Mode (-c) ===
 *
 * With `-c`, md5sum reads a file containing previously computed checksums
 * and verifies each one:
 *
 *     $ md5sum -c checksums.md5
 *     file1.txt: OK
 *     file2.txt: FAILED
 *
 * @module md5sum
 */

import * as crypto from "node:crypto";
import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, operands } from "./unix-parser.js";
import { runAsTool } from "./node-io.js";
import { listName as nameInList, readName } from "./checksum-names.js";
import {
  checkList,
  inputEntry,
  listFromInput,
  type CheckIo,
  type Checksum,
  type EntrySource,
} from "./checksum-check.js";
import { asByteString, asBytes, readStandardInput, stdinStream, type StdinAnswer, type ToolHost } from "./tool-io.js";
import { quotef, reason, onTerminal } from "./quote.js";
import { eachChunk, openInput, readStatus } from "./input.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const SPEC_FILE = path.resolve(__dirname, "..", "md5sum.json");

// ---------------------------------------------------------------------------
// Business Logic: Compute MD5 hash.
// ---------------------------------------------------------------------------

/**
 * Compute the MD5 hash of a Buffer.
 *
 * We use Node.js's built-in `crypto` module, which delegates to
 * OpenSSL's MD5 implementation. The result is a 32-character
 * hexadecimal string.
 *
 * === Why Buffer Instead of String? ===
 *
 * We accept a Buffer because checksums operate on raw bytes, not
 * text. A string would need to be encoded first, and the encoding
 * choice affects the hash. By taking a Buffer, the caller controls
 * the encoding explicitly.
 *
 * @param data - The raw bytes to hash.
 * @returns A 32-character lowercase hexadecimal string.
 */
export function computeMd5(data: Buffer): string {
  return crypto.createHash("md5").update(data).digest("hex");
}

// ---------------------------------------------------------------------------
// Business Logic: Format a checksum line.
// ---------------------------------------------------------------------------

/**
 * Format a checksum result as a single output line.
 *
 * The format follows GNU md5sum conventions:
 * - Text mode:   "hash  filename"  (two spaces)
 * - Binary mode:  "hash *filename"  (space + asterisk)
 *
 * A name with a newline, carriage return or backslash is escaped, and the
 * line starts with `\` to say so (see `checksum-names.ts`). Under `-z` the
 * line ends with NUL, nothing in a name can break it, and GNU escapes nothing.
 *
 * @param hash     - The hex digest string.
 * @param filename - The file path.
 * @param binary   - Whether binary mode is active.
 * @param zero     - Whether the line will end with NUL (`-z`).
 * @param terminal - Whether the line is for a terminal to show. The name is
 *                   then quoted, `-z` or not, and needs no `\\` mark.
 * @returns The formatted checksum line (without newline).
 */
export function formatChecksum(
  hash: string,
  filename: string,
  binary: boolean,
  zero: boolean = false,
  terminal?: boolean
): string {
  const separator = binary ? " *" : "  ";
  const { prefix, name } =
    terminal === true || zero
      ? { prefix: "", name: onTerminal(filename, terminal) }
      : nameInList(filename);
  return prefix + hash + separator + name;
}

// ---------------------------------------------------------------------------
// Business Logic: Parse a checksum line for verification.
// ---------------------------------------------------------------------------

/**
 * Parse a checksum line into its components.
 *
 * Expected format: "hash  filename" or "hash *filename". A leading `\` means
 * the filename is escaped; an escape that means nothing makes the line bad.
 *
 * @param line - The checksum line to parse.
 * @returns An object with hash and filename, or null if malformed.
 */
export function parseChecksumLine(
  line: string
): { hash: string; filename: string; binary: boolean } | null {
  // Match: an optional "\", 32 hex chars, "  " or " *", then filename.
  // `[^]` is any character at all: `.` would refuse a name holding U+2028.
  const match = line.match(/^(\\?)([a-fA-F0-9]{32})(  | \*)([^]+)$/);
  if (!match) return null;

  const [, escaped, hash, mode, field] = match;
  const filename = escaped ? readName(field) : field;
  if (filename === null) return null;

  return { hash: hash.toLowerCase(), filename, binary: mode === " *" };
}

// ---------------------------------------------------------------------------
// Business Logic: Verify checksums from a file.
// ---------------------------------------------------------------------------

/** What the shared `-c` loop needs to know about MD5. */
const MD5_LIST: Checksum = {
  tool: "md5sum",
  label: "MD5",
  parse: parseChecksumLine,
  digest: computeMd5,
};

/**
 * Verify checksums listed in a check file. The work, and what it prints, is
 * `checkList` in `checksum-check.ts`.
 *
 * The list and the names in it may be someone else's, so nothing from them is
 * printed with its control characters intact (CWE-150), and only the very
 * bytes of a name are ever opened.
 *
 * @param checkContent - The list, as a byte string (read with "latin1").
 * @param quiet        - Don't print OK for successful verifications.
 * @param statusOnly   - Don't report results; just return success/failure.
 * @param strict       - Fail on improperly formatted lines.
 * @param warn         - Warn about improperly formatted lines.
 * @param listName     - What to call the list if it has no checksum in it.
 * @param source       - How listed files are read, where an entry named `-`
 *                       reads from, and whether paths are bytes.
 * @returns True if every listed file was read and matched.
 */
export function verifyChecksums(
  checkContent: string,
  quiet: boolean,
  statusOnly: boolean,
  strict: boolean,
  warn: boolean,
  io: CheckIo,
  listName: string = "standard input",
  source: EntrySource
): boolean {
  const options = { quiet, statusOnly, strict, warn };
  return checkList(MD5_LIST, checkContent, options, io, listName, source);
}

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then compute/check MD5.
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
        host.stderr.write(`md5sum: ${error.message}\n`);
      }
      host.exit(1);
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

  const flags = (result as { flags: Record<string, unknown> }).flags;
  const args = operands(result);

  const checkMode = !!flags["check"];
  const binary = !!flags["binary"];
  const quiet = !!flags["quiet"];
  const statusOnly = !!flags["status"];
  const strict = !!flags["strict"];
  const warn = !!flags["warn"];
  const zeroTerminated = !!flags["zero"];
  const lineEnd = zeroTerminated ? "\0" : "\n";

  let files = args["files"] as string[] | string | undefined;
  if (!files) {
    files = ["-"];
  } else if (typeof files === "string") {
    files = [files];
  }

  if (checkMode) {
    // Verification mode.
    let allOk = true;
    // Once a list has come from standard input, there is nothing left of it
    // for an entry named `-`, in that list or a later one. Where that cannot
    // be told, such an entry is unreadable (`inputEntry`).
    let inputWasList: StdinAnswer = "no";
    for (const file of files) {
      inputWasList = listFromInput(inputWasList, file, host);
      let content: string;
      if (file === "-") {
        const input = readStandardInput("md5sum", host, asByteString);
        if (input === null) continue;
        content = input;
      } else {
        try {
          content = asByteString(host.readFile(file));
        } catch (err: unknown) {
          host.stderr.write(`md5sum: ${quotef(file)}: ${reason(err)}\n`);
          host.exitCode = readStatus(err);
          continue;
        }
      }

      const name = file === "-" ? undefined : file;
      // An entry named `-` reads standard input, unless a list did.
      const source: EntrySource = {
        readFile: (entry) => host.readFile(entry),
        readInput: inputEntry("md5sum", inputWasList, host, () =>
          readStandardInput("md5sum", host, asBytes),
        ),
        bytePaths: host.platform !== "win32",
      };
      if (!verifyChecksums(content, quiet, statusOnly, strict, warn, host, name, source)) {
        allOk = false;
      }
    }

    if (!allOk) {
      host.exit(1);
    }
  } else {
    // Computation mode.
    for (const file of files) {
      let hash: string;
      const displayName = file;

      // Hashed a piece at a time, so a file or a pipe of any length will do.
      try {
        const digest = crypto.createHash("md5");
        const input =
          file === "-" ? stdinStream(host) : openInput(file, { max: host.limits?.maxInput });
        eachChunk(input, (chunk) => void digest.update(chunk));
        hash = digest.digest("hex");
      } catch (err: unknown) {
        host.stderr.write(`md5sum: ${quotef(file)}: ${reason(err)}\n`);
        host.exitCode = readStatus(err);
        continue;
      }

      const terminal = host.stdout.isTTY;
      host.stdout.write(formatChecksum(hash, displayName, binary, zeroTerminated, terminal) + lineEnd);
    }
  }
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
