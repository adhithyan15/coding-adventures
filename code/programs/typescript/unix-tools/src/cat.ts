/**
 * cat -- concatenate files and print on standard output.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `cat` utility in TypeScript. It
 * reads files sequentially and writes their contents to standard output.
 * When no files are given, or when a file is `-`, it reads from stdin.
 *
 * === How cat Works ===
 *
 * At its simplest, cat just copies bytes from input to output:
 *
 *     cat file1.txt file2.txt    =>   contents of file1 followed by file2
 *     cat                        =>   copies stdin to stdout (interactive)
 *     cat -                      =>   same as above
 *
 * The name "cat" comes from "concatenate" -- it joins files together
 * end-to-end.
 *
 * === Display Flags ===
 *
 * cat offers several flags that transform the output:
 *
 * - `-n` (--number):         Number ALL output lines starting from 1.
 * - `-b` (--number-nonblank): Number only non-blank lines (overrides -n).
 * - `-s` (--squeeze-blank):  Collapse consecutive blank lines into one.
 * - `-T` (--show-tabs):      Display TAB characters as `^I`.
 * - `-E` (--show-ends):      Display `$` at the end of each line.
 * - `-v` (--show-nonprinting): Use `^` and `M-` notation for control chars.
 * - `-A` (--show-all):       Equivalent to `-vET` (show everything).
 *
 * === Line Numbering Semantics ===
 *
 * When numbering lines (`-n` or `-b`), the line counter is global across
 * all files. This matches GNU cat behavior:
 *
 *     $ cat -n file1.txt file2.txt
 *          1  first file line 1
 *          2  first file line 2
 *          3  second file line 1
 *
 * The number is right-justified in a field of width 6, followed by a tab.
 *
 * @module cat
 */

import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, operands } from "./unix-parser.js";
import { runAsTool } from "./node-io.js";
import { asText, readStandardInput, selfFeeding, stdinStream, type ToolHost } from "./tool-io.js";
import { quotef, reason } from "./quote.js";
import { eachChunk, openInput, readStatus } from "./input.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const SPEC_FILE = path.resolve(__dirname, "..", "cat.json");

// ---------------------------------------------------------------------------
// Types: Options that control cat's output transformation.
// ---------------------------------------------------------------------------

/**
 * Configuration extracted from parsed flags.
 *
 * We collect all the boolean flags into a single options object so that
 * the processing functions have a clean interface. The `-A` flag is
 * expanded into its component flags at parse time.
 */
interface CatOptions {
  numberLines: boolean;
  numberNonblank: boolean;
  squeezeBlank: boolean;
  showTabs: boolean;
  showEnds: boolean;
  showNonprinting: boolean;
}

// ---------------------------------------------------------------------------
// Business Logic: Process and output file contents.
// ---------------------------------------------------------------------------

/**
 * Process a single file's content through cat's transformation pipeline.
 *
 * This function implements all of cat's display transformations:
 * 1. Split input into lines.
 * 2. Squeeze consecutive blank lines (if -s).
 * 3. Number lines (if -n or -b).
 * 4. Show tabs as ^I (if -T).
 * 5. Show $ at end of lines (if -E).
 * 6. Show non-printing characters (if -v).
 *
 * The line number counter is passed in and returned so it persists
 * across multiple files.
 *
 * @param content    The file content as a string.
 * @param options    The display options.
 * @param lineNum    The current line number (for numbering across files).
 * @param stdout     Where the lines go.
 * @returns          The new line number after processing this file.
 */
function processContent(
  content: string,
  options: CatOptions,
  lineNum: number,
  stdout: ToolHost["stdout"]
): number {
  // Split into lines. We use a regex that preserves the line endings
  // so we can handle the last line correctly (it may or may not have
  // a trailing newline).
  const lines = content.split("\n");

  // Track consecutive blank lines for squeeze mode.
  let consecutiveBlankCount = 0;

  for (let i = 0; i < lines.length; i++) {
    let line = lines[i];

    // The split creates an empty string after the final \n.
    // Don't print an extra empty line for it.
    if (i === lines.length - 1 && line === "") {
      break;
    }

    const isBlank = line.trim() === "";

    // --- Squeeze blank lines (-s) ----------------------------------------
    // If we've seen more than one consecutive blank line, skip this one.
    // This collapses runs of blank lines down to a single blank line.
    if (options.squeezeBlank) {
      if (isBlank) {
        consecutiveBlankCount++;
        if (consecutiveBlankCount > 1) {
          continue;
        }
      } else {
        consecutiveBlankCount = 0;
      }
    }

    // --- Show non-printing characters (-v) --------------------------------
    // Replace control characters with ^ notation and high-bit characters
    // with M- notation. Tabs and newlines are NOT replaced (they have
    // their own flags).
    if (options.showNonprinting) {
      line = showNonprinting(line);
    }

    // --- Show tabs (-T) ---------------------------------------------------
    // Replace each tab character with the two-character sequence ^I.
    if (options.showTabs) {
      line = line.replace(/\t/g, "^I");
    }

    // --- Show ends (-E) ---------------------------------------------------
    // Append $ at the end of the line (before the newline).
    if (options.showEnds) {
      line = line + "$";
    }

    // --- Number lines (-n or -b) ------------------------------------------
    // -b numbers only non-blank lines. -n numbers all lines.
    // -b overrides -n (if both are specified, only non-blank are numbered).
    if (options.numberNonblank) {
      if (!isBlank) {
        line = `${String(lineNum).padStart(6)} \t${line}`;
        lineNum++;
      }
    } else if (options.numberLines) {
      line = `${String(lineNum).padStart(6)}\t${line}`;
      lineNum++;
    }

    stdout.write(line + "\n");
  }

  return lineNum;
}

/**
 * Convert non-printing characters to visible notation.
 *
 * This implements the same notation as GNU cat -v:
 * - Control characters (0x00-0x1F) become ^@ through ^_ (except TAB and LF)
 * - DEL (0x7F) becomes ^?
 * - High-bit characters (0x80-0xFF) become M- prefixed
 *
 * === The ^ Notation ===
 *
 * Control characters are encoded by adding 64 to their ASCII value and
 * prefixing with ^. For example:
 *   0x01 (SOH) => ^A  (1 + 64 = 65 = 'A')
 *   0x1A (SUB) => ^Z  (26 + 64 = 90 = 'Z')
 *   0x00 (NUL) => ^@  (0 + 64 = 64 = '@')
 */
function showNonprinting(line: string): string {
  const output: string[] = [];

  for (let i = 0; i < line.length; i++) {
    const code = line.charCodeAt(i);

    if (code === 9) {
      // Tab -- leave as-is (handled by -T flag separately).
      output.push("\t");
    } else if (code === 10) {
      // Newline -- leave as-is.
      output.push("\n");
    } else if (code < 32) {
      // Control character: ^@ through ^_
      output.push("^" + String.fromCharCode(code + 64));
    } else if (code === 127) {
      // DEL character
      output.push("^?");
    } else if (code >= 128 && code < 160) {
      // High-bit control characters: M-^@ through M-^_
      output.push("M-^" + String.fromCharCode(code - 128 + 64));
    } else if (code >= 160 && code < 255) {
      // High-bit printable characters: M-  through M-~
      output.push("M-" + String.fromCharCode(code - 128));
    } else if (code === 255) {
      // M-^?
      output.push("M-^?");
    } else {
      // Regular printable character.
      output.push(line[i]);
    }
  }

  return output.join("");
}

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then concatenate files.
// ---------------------------------------------------------------------------

/**
 * Entry point.
 *
 * 1. Parse arguments with CLI Builder.
 * 2. Handle --help and --version.
 * 3. Extract flags into a CatOptions object.
 * 4. Process each file in order, maintaining a global line counter.
 */
export function run(host: ToolHost): void {
  // --- Step 1: Parse arguments ---------------------------------------------

  let result;

  try {
    const parser = new Parser(SPEC_FILE, host.argv);
    result = parser.parse();
  } catch (err: unknown) {
    if (err && typeof err === "object" && "errors" in err) {
      const errors = (err as { errors: Array<{ message: string }> }).errors;
      for (const error of errors) {
        host.stderr.write(`cat: ${error.message}\n`);
      }
      host.exit(1);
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

  // --- Step 3: Extract flags -----------------------------------------------
  // Expand -A (show-all) into its component flags: -v, -E, -T.

  const flags = (result as { flags: Record<string, unknown> }).flags;
  const showAll = !!flags["show_all"];

  const options: CatOptions = {
    numberLines: !!flags["number"],
    numberNonblank: !!flags["number_nonblank"],
    squeezeBlank: !!flags["squeeze_blank"],
    showTabs: showAll || !!flags["show_tabs"],
    showEnds: showAll || !!flags["show_ends"],
    showNonprinting: showAll || !!flags["show_nonprinting"],
  };

  // --- Step 4: Process files -----------------------------------------------

  const args = operands(result);
  let files = args["files"] as string[] | string | undefined;

  // Normalize to an array. If no files given, default to stdin.
  if (!files) {
    files = ["-"];
  } else if (typeof files === "string") {
    files = [files];
  }

  let lineNum = 1;
  // With no option the bytes go straight through, a piece at a time, so there
  // is no end to how much can be copied.
  const plain = !Object.values(options).some(Boolean);

  // As in GNU, an input that is also the output is left out: `cat s >> s`
  // would read what it had just written, until the disk was full. An empty
  // one has nothing to start that with (`cat s > s`).
  const refused = (file: string, fd: number | undefined): boolean => {
    if (!selfFeeding(host, fd)) return false;
    host.stderr.write(`cat: ${quotef(file)}: input file is output file\n`);
    host.exitCode ||= 1;
    return true;
  };

  for (const file of files) {
    if (file === "-" && !plain) {
      // Read from stdin, all of it. If that fails the reader has already said
      // so, and the remaining files are still copied.
      if (refused(file, 0)) continue;
      const content = readStandardInput("cat", host, asText);
      if (content !== null) {
        lineNum = processContent(content, options, lineNum, host.stdout);
      }
      continue;
    }

    try {
      // Opened once, and asked about what was opened: a pipe allows no more.
      const input =
        file === "-"
          ? stdinStream(host)
          : openInput(file, {
              max: host.limits?.maxInput,
              limit: plain ? "device" : "special",
            });
      if (refused(file, input.fd)) {
        input.close();
      } else if (plain) {
        eachChunk(input, (chunk) => host.stdout.write(chunk) !== false);
      } else {
        const chunks: Buffer[] = [];
        eachChunk(input, (chunk) => void chunks.push(chunk));
        const content = Buffer.concat(chunks).toString("utf-8");
        lineNum = processContent(content, options, lineNum, host.stdout);
      }
    } catch (err: unknown) {
      host.stderr.write(`cat: ${quotef(file)}: ${reason(err)}\n`);
      host.exitCode = readStatus(err);
    }
  }
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
