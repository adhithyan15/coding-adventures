/**
 * sha256sum -- compute and check SHA256 message digest.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `sha256sum` utility in TypeScript.
 * It computes SHA-256 checksums for files and can verify previously
 * computed checksums.
 *
 * === How SHA-256 Works (Simplified) ===
 *
 * SHA-256 (Secure Hash Algorithm 256-bit) is part of the SHA-2 family
 * designed by the NSA. It produces a 256-bit (32-byte) hash value,
 * displayed as a 64-character hexadecimal string.
 *
 * Unlike MD5, SHA-256 is still considered cryptographically secure for
 * most purposes. It's used in:
 * - TLS certificates
 * - Bitcoin mining
 * - Digital signatures
 * - File integrity verification
 *
 * === SHA-256 vs MD5 ===
 *
 *     Property        MD5             SHA-256
 *     Output size     128 bits        256 bits
 *     Hex length      32 chars        64 chars
 *     Security        Broken          Secure
 *     Speed           Faster          Slower
 *
 * === Output Format ===
 *
 * Identical to md5sum but with a 64-character hash:
 *
 *     e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  filename
 *
 * @module sha256sum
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
const SPEC_FILE = path.resolve(__dirname, "..", "sha256sum.json");

// ---------------------------------------------------------------------------
// Business Logic: Compute SHA-256 hash.
// ---------------------------------------------------------------------------

/**
 * Compute the SHA-256 hash of a Buffer.
 *
 * We use Node.js's built-in `crypto` module, which delegates to
 * OpenSSL's SHA-256 implementation. The result is a 64-character
 * hexadecimal string.
 *
 * @param data - The raw bytes to hash.
 * @returns A 64-character lowercase hexadecimal string.
 */
export function computeSha256(data: Buffer): string {
  return crypto.createHash("sha256").update(data).digest("hex");
}

// ---------------------------------------------------------------------------
// Business Logic: Format a checksum line.
// ---------------------------------------------------------------------------

/**
 * Format a checksum result as a single output line.
 *
 * The format follows GNU sha256sum conventions:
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
 * SHA-256 hashes are 64 hex characters long.
 *
 * @param line - The checksum line to parse.
 * @returns An object with hash and filename, or null if malformed.
 */
export function parseChecksumLine(
  line: string
): { hash: string; filename: string; binary: boolean } | null {
  // Match: an optional "\", 64 hex chars, "  " or " *", then filename.
  // `[^]` is any character at all: `.` would refuse a name holding U+2028.
  const match = line.match(/^(\\?)([a-fA-F0-9]{64})(  | \*)([^]+)$/);
  if (!match) return null;

  const [, escaped, hash, mode, field] = match;
  const filename = escaped ? readName(field) : field;
  if (filename === null) return null;

  return { hash: hash.toLowerCase(), filename, binary: mode === " *" };
}

// ---------------------------------------------------------------------------
// Business Logic: Verify checksums from a file.
// ---------------------------------------------------------------------------

/** What the shared `-c` loop needs to know about SHA256. */
const SHA256_LIST: Checksum = {
  tool: "sha256sum",
  label: "SHA256",
  parse: parseChecksumLine,
  digest: computeSha256,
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
  return checkList(SHA256_LIST, checkContent, options, io, listName, source);
}

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then compute/check SHA-256.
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
        host.stderr.write(`sha256sum: ${error.message}\n`);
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
    let allOk = true;
    // Once a list has come from standard input, there is nothing left of it
    // for an entry named `-`, in that list or a later one. Where that cannot
    // be told, such an entry is unreadable (`inputEntry`).
    let inputWasList: StdinAnswer = "no";
    for (const file of files) {
      inputWasList = listFromInput(inputWasList, file, host);
      let content: string;
      if (file === "-") {
        const input = readStandardInput("sha256sum", host, asByteString);
        if (input === null) continue;
        content = input;
      } else {
        try {
          content = asByteString(host.readFile(file));
        } catch (err: unknown) {
          host.stderr.write(`sha256sum: ${quotef(file)}: ${reason(err)}\n`);
          host.exitCode = readStatus(err);
          continue;
        }
      }

      const name = file === "-" ? undefined : file;
      // An entry named `-` reads standard input, unless a list did.
      const source: EntrySource = {
        readFile: (entry) => host.readFile(entry),
        readInput: inputEntry("sha256sum", inputWasList, host, () =>
          readStandardInput("sha256sum", host, asBytes),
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
        const digest = crypto.createHash("sha256");
        const input =
          file === "-" ? stdinStream(host) : openInput(file, { max: host.limits?.maxInput });
        eachChunk(input, (chunk) => void digest.update(chunk));
        hash = digest.digest("hex");
      } catch (err: unknown) {
        host.stderr.write(`sha256sum: ${quotef(file)}: ${reason(err)}\n`);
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
