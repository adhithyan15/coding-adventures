/**
 * printenv -- print environment variables.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `printenv` utility in TypeScript.
 * It prints the values of the specified environment variables. If no
 * variables are specified, it prints all environment variables as
 * NAME=VALUE pairs.
 *
 * === How printenv Works ===
 *
 *     printenv              =>   all variables, one per line (NAME=VALUE)
 *     printenv HOME         =>   just the value of $HOME
 *     printenv HOME PATH    =>   values of $HOME and $PATH, one per line
 *
 * === Exit Status ===
 *
 * printenv exits with status 0 if all specified variables are found, or
 * with status 1 if any are not found. When printing all variables (no
 * arguments), it always exits 0.
 *
 * === printenv vs env ===
 *
 * Both `printenv` and `env` can display environment variables, but they
 * differ in purpose:
 *
 * - `printenv` is for *reading* variables. It can query specific ones.
 * - `env` is for *modifying* the environment before running a command.
 *
 * When called with no arguments, both produce similar output. But
 * `printenv HOME` prints just the value, while `env` has no such option.
 *
 * === NUL Termination (-0) ===
 *
 * With `-0`, output lines are terminated with NUL instead of newline.
 * This is useful when piping to `xargs -0` to handle values containing
 * newlines (though environment variable values rarely contain newlines).
 *
 * @module printenv
 */

import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, operands } from "./unix-parser.js";
import { runAsTool } from "./node-io.js";
import type { ToolHost } from "./tool-io.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const SPEC_FILE = path.resolve(__dirname, "..", "printenv.json");

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then print environment variables.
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
        host.stderr.write(`printenv: ${error.message}\n`);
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

  const nullTerminated = !!flags["null"];
  const terminator = nullTerminated ? "\0" : "\n";

  // Get the list of variable names to print.
  let variables = args["variables"] as string[] | string | undefined;
  if (typeof variables === "string") {
    variables = [variables];
  }

  // --- Step 4: Print environment variables ---------------------------------

  if (!variables || variables.length === 0) {
    // No specific variables requested: print all environment variables
    // as NAME=VALUE pairs, sorted alphabetically.
    const env = host.env;
    const keys = Object.keys(env).sort();

    for (const key of keys) {
      const value = env[key];
      if (value !== undefined) {
        host.stdout.write(`${key}=${value}${terminator}`);
      }
    }
  } else {
    // Specific variables requested: print just their values.
    // Exit with 1 if any variable is not found.
    let allFound = true;

    for (const varName of variables) {
      const value = host.env[varName];
      if (value !== undefined) {
        host.stdout.write(value + terminator);
      } else {
        // Variable not found. Don't print anything for it, but
        // set the exit code to 1.
        allFound = false;
      }
    }

    if (!allFound) {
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
