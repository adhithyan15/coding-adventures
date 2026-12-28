/**
 * env -- run a program in a modified environment.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the POSIX `env` utility in TypeScript.
 * It prints the current environment variables, or runs a command with
 * a modified environment.
 *
 * === How env Works ===
 *
 * env has two modes of operation:
 *
 * **Print mode** (no command given):
 *
 *     $ env
 *     HOME=/Users/alice
 *     PATH=/usr/bin:/bin
 *     SHELL=/bin/zsh
 *
 * **Run mode** (command given):
 *
 *     $ env FOO=bar myprogram arg1 arg2
 *
 * This runs `myprogram arg1 arg2` with the environment variable FOO
 * set to "bar" in addition to the inherited environment.
 *
 * === Environment Modification ===
 *
 * The arguments before the command name are parsed as either:
 * - `NAME=VALUE` pairs that set environment variables, or
 * - The first argument that doesn't match `NAME=VALUE` starts the command.
 *
 * The -i flag starts with a completely empty environment:
 *
 *     $ env -i HOME=/tmp sh -c 'echo $HOME'
 *     /tmp
 *
 * The -u flag removes specific variables:
 *
 *     $ env -u HOME printenv HOME
 *     (no output -- HOME was removed)
 *
 * === Output Separator ===
 *
 * By default, each variable is printed on its own line (separated by
 * newline). The -0 flag uses NUL (\\0) as the separator instead,
 * which is useful for piping to `xargs -0`.
 *
 * @module env
 */

import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";
import { accessSync, constants, statSync } from "node:fs";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, flagValues, lossyEnvironment, operands } from "./unix-parser.js";
import { runAsTool } from "./node-io.js";
import type { ToolHost } from "./tool-io.js";
import { quoteaf, reason } from "./quote.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename_env = fileURLToPath(import.meta.url);
const __dirname_env = path.dirname(__filename_env);
const SPEC_FILE = path.resolve(__dirname_env, "..", "env.json");

// ---------------------------------------------------------------------------
// Types: Options that control env's behavior.
// ---------------------------------------------------------------------------

/**
 * Configuration for the env command.
 *
 *     Flag   Option               Meaning
 *     ----   ------               -------
 *     -i     ignoreEnvironment    Start with empty environment
 *     -u     unsetVars            List of vars to remove
 *     -0     nullSeparator        Use NUL instead of newline
 *     -C     chdir                Change to directory before running
 */
export interface EnvOptions {
  /** Start with an empty environment (-i). */
  ignoreEnvironment: boolean;
  /** Variables to remove from the environment (-u). */
  unsetVars: string[];
  /** Use NUL instead of newline as output separator (-0). */
  nullSeparator: boolean;
  /** Change to this directory before running the command (-C). */
  chdir: string | null;
}

// ---------------------------------------------------------------------------
// Business Logic: Build a modified environment.
// ---------------------------------------------------------------------------

/**
 * Build a modified environment from a base, applying additions and removals.
 *
 * This function implements the core logic of env:
 * 1. Start with the base environment (or empty if -i was given).
 * 2. Remove any variables specified by -u.
 * 3. Add any NAME=VALUE pairs from the command line.
 *
 * The order matters: removals happen before additions, so you can
 * do `env -u FOO FOO=newvalue` to replace a variable.
 *
 * @param base          The starting environment (typically process.env).
 * @param opts          Options controlling env behavior.
 * @param assignments   Array of "NAME=VALUE" strings to add.
 * @returns             The modified environment as a Record.
 *
 * @example
 * ```ts
 * const env = buildEnvironment(
 *   { HOME: "/Users/alice", PATH: "/usr/bin" },
 *   { ignoreEnvironment: false, unsetVars: ["PATH"], nullSeparator: false, chdir: null },
 *   ["FOO=bar"]
 * );
 * // env === { HOME: "/Users/alice", FOO: "bar" }
 * ```
 */
export function buildEnvironment(
  base: Record<string, string | undefined>,
  opts: EnvOptions,
  assignments: string[]
): Record<string, string> {
  // --- Step 1: Start with base or empty environment --------------------

  let env: Record<string, string> = {};

  if (!opts.ignoreEnvironment) {
    // Copy the base environment (filtering out undefined values).
    for (const [key, value] of Object.entries(base)) {
      if (value !== undefined) {
        env[key] = value;
      }
    }
  }

  // --- Step 2: Remove variables specified by -u ------------------------

  for (const name of opts.unsetVars) {
    delete env[name];
  }

  // --- Step 3: Apply NAME=VALUE assignments ----------------------------
  // Each assignment is a string like "FOO=bar". The first '=' separates
  // the name from the value. Values can contain '=' characters.

  for (const assignment of assignments) {
    const eqIndex = assignment.indexOf("=");
    if (eqIndex > 0) {
      const name = assignment.substring(0, eqIndex);
      const value = assignment.substring(eqIndex + 1);
      env[name] = value;
    }
  }

  return env;
}

// ---------------------------------------------------------------------------
// Business Logic: Parse arguments into assignments and command.
// ---------------------------------------------------------------------------

/**
 * Parse the positional arguments into variable assignments and a command.
 *
 * env's argument parsing is unique: arguments that look like `NAME=VALUE`
 * are environment variable assignments. The first argument that does NOT
 * contain an `=` sign (or doesn't start with a valid variable name before
 * the `=`) begins the command to execute.
 *
 *     env FOO=bar BAZ=qux mycommand arg1 arg2
 *         ^^^^^^^ ^^^^^^^ ^^^^^^^^ ^^^^^^^^
 *         assignments       command  args
 *
 * @param args  The positional arguments from CLI parsing.
 * @returns     An object with `assignments` and `command` arrays.
 *
 * @example
 * ```ts
 * parseArgs(["FOO=bar", "echo", "hello"]);
 * // => { assignments: ["FOO=bar"], command: ["echo", "hello"] }
 * ```
 */
export function parseArgs(
  args: string[]
): { assignments: string[]; command: string[] } {
  const assignments: string[] = [];
  let commandStart = args.length; // Default: no command

  for (let i = 0; i < args.length; i++) {
    // A valid assignment looks like: NAME=VALUE
    // NAME must start with a letter or underscore, followed by
    // letters, digits, or underscores.
    // The value may hold anything, newlines included.
    const match = args[i].match(/^([A-Za-z_][A-Za-z0-9_]*)=([\s\S]*)$/);
    if (match) {
      assignments.push(args[i]);
    } else {
      commandStart = i;
      break;
    }
  }

  return {
    assignments,
    command: args.slice(commandStart),
  };
}

// ---------------------------------------------------------------------------
// Business Logic: Format environment for printing.
// ---------------------------------------------------------------------------

/**
 * Format environment variables for output.
 *
 * Each variable is displayed as `NAME=VALUE`, separated by either
 * newline (default) or NUL (-0).
 *
 *     HOME=/Users/alice
 *     PATH=/usr/bin
 *     SHELL=/bin/zsh
 *
 * @param env           The environment to format.
 * @param nullSeparator Use NUL instead of newline.
 * @returns             The formatted string.
 */
export function formatEnvironment(
  env: Record<string, string>,
  nullSeparator: boolean
): string {
  const separator = nullSeparator ? "\0" : "\n";
  const lines = Object.entries(env).map(([key, value]) => `${key}=${value}`);

  if (lines.length === 0) {
    return "";
  }

  return lines.join(separator) + separator;
}

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then run env.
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
        host.stderr.write(`env: ${error.message}\n`);
      }
      host.exit(125);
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
  const rawArgs = operands(result).assignments_and_command as string[];

  const opts: EnvOptions = {
    ignoreEnvironment: flags.ignore_environment || false,
    unsetVars: Array.isArray(flags.unset) ? flags.unset : (flags.unset ? [flags.unset] : []),
    nullSeparator: flags.null || false,
    chdir: (flags.chdir as string) || null,
  };

  const { assignments, command } = parseArgs(rawArgs);
  const env = buildEnvironment(host.env, opts, assignments);

  // GNU refuses: -C is a directory to run something in.
  if (opts.chdir !== null && command.length === 0) {
    host.stderr.write("env: must specify command with --chdir (-C)\n");
    host.exit(125);
  }

  if (command.length === 0) {
    // Print mode: just output the environment.
    host.stdout.write(formatEnvironment(env, opts.nullSeparator));
    host.exit(0);
  }

  // Run mode: execute the command with the modified environment.
  //
  // The operands are handed to the program as they are, one argument each, as
  // `execvp` does. Joining them into a string for a shell would let the shell
  // read them again: `env printf %s 'a; rm x'` would run `rm`.
  // Judged as the program would get it, after -i, -u and the assignments, so
  // any of those can remove or replace a variable that did not decode (#24028).
  const refusal = lossyEnvironment(env);
  if (refusal !== null) {
    host.stderr.write(`env: ${refusal}\n`);
    host.exit(126);
  }

  // Asked first: a failed `cwd` is otherwise reported as the program's own
  // "not found". GNU leaves with 125 and blames the directory.
  if (opts.chdir !== null) {
    try {
      if (!statSync(opts.chdir).isDirectory()) throw Object.assign(new Error(), { code: "ENOTDIR" });
      accessSync(opts.chdir, constants.X_OK);
    } catch (err: unknown) {
      host.stderr.write(`env: cannot change directory to ${quoteaf(opts.chdir)}: ${reason(err)}\n`);
      host.exit(125);
    }
  }

  try {
    execFileSync(command[0], command.slice(1), {
      env,
      // Only -C names a directory. Otherwise the program inherits the real
      // one: `cwd()` is decoded text, which may name some other (#24007).
      ...(opts.chdir ? { cwd: opts.chdir } : {}),
      stdio: "inherit",
    });
  } catch (err: unknown) {
    // POSIX: 127 if the command was not found, 126 if it could not be run.
    const { code, status } = err as { code?: string; status?: number | null };
    if (code === "ENOENT") {
      host.stderr.write(`env: ${quoteaf(command[0])}: No such file or directory\n`);
      host.exit(127);
    }
    // With no status the program never ran, and nothing else has said why.
    if (status === undefined || status === null) {
      host.stderr.write(`env: ${quoteaf(command[0])}: ${reason(err)}\n`);
    }
    host.exit(status ?? 126);
  }
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
