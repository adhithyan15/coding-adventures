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
import { selfFeeding, stdinStream, type ToolHost } from "./tool-io.js";
import { quotef, reason } from "./quote.js";
import { atMost, eachChunk, readStatus } from "./input.js";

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

  // --- Step 5: Copy stdin to stdout and the files --------------------------
  //
  // tee copies, so it takes bytes and never decodes them, a piece at a time:
  // `yes | tee log | head` has no end to hold.
  //
  // Each file is opened first: truncated, or with -a left as it was, even if
  // nothing can then be read. One that cannot be written is reported, and the
  // copying goes on to the rest, as in GNU.
  const failed = (file: string, err: unknown): void => {
    host.stderr.write(`tee: ${quotef(file)}: ${reason(err)}\n`);
    host.exitCode = 1;
  };
  const writeFlag = appendMode ? "a" : "w";
  const open = new Map<number, string>();
  for (const file of files) {
    try {
      open.set(fs.openSync(file, writeFlag), file);
    } catch (err: unknown) {
      failed(file, err);
    }
  }

  let toStdout = true;
  try {
    // If an output is the input itself (`tee -a s < s`), only what it holds
    // now is copied. GNU goes on until the disk is full.
    let input = stdinStream(host);
    for (const output of [1, ...open.keys()]) {
      const size = selfFeeding(host, input.fd, output);
      if (size !== null) input = atMost(input, size);
    }
    eachChunk(input, (chunk) => {
      // The files first: if the reader of stdout has gone, tee leaves there.
      for (const [fd, file] of open) {
        try {
          fs.writeFileSync(fd, chunk);
        } catch (err: unknown) {
          failed(file, err);
          open.delete(fd);
          fs.closeSync(fd);
        }
      }
      if (toStdout) toStdout = host.stdout.write(chunk) !== false;
      return toStdout || open.size > 0;
    });
  } catch (err: unknown) {
    host.stderr.write(`tee: -: ${reason(err)}\n`);
    host.exitCode = readStatus(err);
  } finally {
    for (const fd of open.keys()) fs.closeSync(fd);
  }
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
