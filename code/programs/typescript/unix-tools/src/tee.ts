/**
 * tee -- read from standard input and write to standard output and files.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `tee` utility in TypeScript. It
 * copies standard input to each specified FILE, and also to standard
 * output. It is named after the T-splitter used in plumbing.
 *
 * === How tee Works ===
 *
 * tee is like a pipe fitting that splits the data stream:
 *
 *     command | tee file.txt        =>   output goes to both stdout AND file.txt
 *     command | tee a.txt b.txt     =>   output goes to stdout, a.txt, AND b.txt
 *     command | tee -a file.txt     =>   appends to file.txt instead of overwriting
 *
 * === Why tee Exists ===
 *
 * In a Unix pipeline, data flows in one direction. Without tee, you
 * cannot both see the output AND save it to a file:
 *
 *     ls | grep ".ts"              =>   see output but don't save it
 *     ls | grep ".ts" > out.txt    =>   save it but don't see it
 *     ls | grep ".ts" | tee out.txt   =>   see it AND save it
 *
 * === Signal Handling (-i) ===
 *
 * With `-i`, tee ignores the SIGINT signal (Ctrl+C). This is useful in
 * long-running pipelines where you don't want tee to die when you
 * interrupt the upstream command.
 *
 * @module tee
 */

import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, operands } from "./unix-parser.js";
import { runAsTool } from "./node-io.js";
import { asBytes, readStandardInput, type ToolHost } from "./tool-io.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const SPEC_FILE = path.resolve(__dirname, "..", "tee.json");

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then tee stdin to files and stdout.
// ---------------------------------------------------------------------------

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
        host.stderr.write(`tee: ${error.message}\n`);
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

  // --- Step 3: Extract flags and arguments ---------------------------------

  const flags = (result as { flags: Record<string, unknown> }).flags;
  const args = operands(result);

  const appendMode = !!flags["append"];
  const ignoreInterrupts = !!flags["ignore_interrupts"];

  // Normalize file list.
  let files = args["files"] as string[] | string | undefined;
  if (!files) {
    files = [];
  } else if (typeof files === "string") {
    files = [files];
  }

  // --- Step 4: Set up signal handling --------------------------------------
  // If -i is specified, ignore SIGINT so tee survives Ctrl+C.

  if (ignoreInterrupts) {
    host.on("SIGINT", () => {
      // Intentionally do nothing -- ignore the interrupt.
    });
  }

  // --- Step 5: Read stdin and tee to stdout and files ----------------------
  // We read all of stdin at once (synchronous), then write to all targets.

  //
  // tee copies, so it takes bytes and never decodes them: binary data passes
  // through unchanged, and there is no string length to overflow.
  //
  // If reading fails, the error is reported and the status is 1, but we carry
  // on with what was read, which is nothing. As with GNU tee, each file is
  // still opened: truncated, or with -a left as it was. A file that cannot be
  // written is reported as well.
  const input = readStandardInput("tee", host, asBytes) ?? Buffer.alloc(0);

  // Write to stdout.
  host.stdout.write(input);

  // Write to each file.
  const writeFlag = appendMode ? "a" : "w";

  for (const file of files) {
    try {
      fs.writeFileSync(file, input, { flag: writeFlag });
    } catch (err: unknown) {
      const message = err instanceof Error ? err.message : String(err);
      host.stderr.write(`tee: ${file}: ${message}\n`);
      host.exitCode = 1;
    }
  }
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
