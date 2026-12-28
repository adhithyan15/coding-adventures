/**
 * xargs -- build and execute command lines from standard input.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `xargs` utility in TypeScript.
 * It reads items from standard input (or a file), constructs command
 * lines from those items, and executes them.
 *
 * === How xargs Works ===
 *
 * xargs solves a common problem: many commands accept arguments on
 * the command line, but you have a list of items coming from a pipe.
 * xargs bridges this gap:
 *
 *     $ find . -name "*.tmp" | xargs rm
 *
 * This is equivalent to:
 *
 *     $ rm ./a.tmp ./b.tmp ./c.tmp
 *
 * Without xargs, you'd need:
 *
 *     $ find . -name "*.tmp" -exec rm {} \;
 *
 * === Whose Options? ===
 *
 * Options for xargs come before the command. Its first operand is the command
 * name, and everything from there on belongs to that command, dashes and all:
 *
 *     xargs -n 2 grep -n x
 *           ^^^^      ^^^^
 *           xargs's   grep's
 *
 * That is the POSIX rule, and `"parsing_mode": "posix"` in xargs.json.
 *
 * === Input Parsing ===
 *
 * By default, xargs splits input on spaces, tabs and newlines, and nothing
 * else.
 * Items can be quoted with single or double quotes, inside which every
 * character, a backslash included, stands for itself. Outside quotes a
 * backslash takes the next character literally.
 *
 *     $ echo '"hello world" foo bar' | xargs echo
 *     hello world foo bar
 *
 * A quote must be closed on the line it opens on. `it's here` is an error,
 * "unmatched single quote", and nothing is run: reading on would drop the
 * apostrophe and take the following lines into the same name.
 *
 * The -0 flag changes the delimiter to NUL (\\0), which is useful
 * for filenames that contain spaces:
 *
 *     $ find . -name "*.txt" -print0 | xargs -0 rm
 *
 * === Batching ===
 *
 * The -n flag limits how many arguments per command invocation:
 *
 *     $ echo "a b c d" | xargs -n 2 echo
 *     a b
 *     c d
 *
 * This runs echo twice: once with "a b" and once with "c d".
 *
 * === Exit Status ===
 *
 * The status is GNU xargs's, so a script can tell what went wrong:
 *
 *     0     every command succeeded
 *     123   a command exited with a status from 1 to 254; the rest still run
 *     124   a command exited with status 255; no more are run
 *     125   a command was killed by a signal; no more are run
 *     126   a command could not be run; no more are tried
 *     127   a command was not found; no more are tried
 *     1     anything else, such as an unmatched quote
 *
 * === Names that are not UTF-8 ===
 *
 * Input is decoded as UTF-8. An item that comes out holding U+FFFD would name
 * a different file from the one listed, so nothing at all is run.
 *
 * === Replacement ===
 *
 * The -I flag enables replacement mode. Each input item replaces
 * the placeholder in the command template:
 *
 *     $ echo -e "foo\nbar" | xargs -I {} echo "item: {}"
 *     item: foo
 *     item: bar
 *
 * @module xargs
 */

import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import {
  Parser,
  flagValues,
  givenFlags,
  isLossy,
  lossyEnvironment,
  lossyNameMessage,
  operands,
} from "./unix-parser.js";
import { runAsTool } from "./node-io.js";
import type { ToolHost } from "./tool-io.js";
import { failure, quotef, shellName, reason } from "./quote.js";
import { readStatus } from "./input.js";
import { findOnPath } from "./path-lookup.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename_xargs = fileURLToPath(import.meta.url);
const __dirname_xargs = path.dirname(__filename_xargs);
const SPEC_FILE = path.resolve(__dirname_xargs, "..", "xargs.json");

// ---------------------------------------------------------------------------
// Types: Options that control xargs's behavior.
// ---------------------------------------------------------------------------

/**
 * Configuration options for xargs.
 *
 *     Flag   Option          Meaning
 *     ----   ------          -------
 *     -0     nullDelimiter   Split on NUL instead of whitespace
 *     -d     delimiter       Custom single-character delimiter
 *     -n     maxArgs         Max arguments per command invocation
 *     -I     replaceStr      Replacement string in command template
 *     -t     verbose         Print commands to stderr before execution
 *     -r     noRunIfEmpty    Don't run if input is empty
 */
export interface XargsOptions {
  /** Use NUL as the input delimiter (-0). */
  nullDelimiter: boolean;
  /** Custom input delimiter (-d). */
  delimiter: string | null;
  /** Maximum number of arguments per command invocation (-n). */
  maxArgs: number;
  /** Replacement string for -I mode. */
  replaceStr: string | null;
  /** Print each command to stderr before executing (-t). */
  verbose: boolean;
  /** Don't run the command if input is empty (-r). */
  noRunIfEmpty: boolean;
  /**
   * Let each command write straight to this process's standard output and
   * error, so there is no limit on how much it writes. The command line does
   * this. Left off, output is captured and returned, up to 1 MiB a command.
   */
  inheritOutput?: boolean;
  /**
   * The environment each command is started with. The command line passes its
   * own; with none, a command gets an empty one, never the caller's unasked.
   */
  environment?: Record<string, string | undefined>;
  /** Where diagnostics go; standard error unless a caller says otherwise. */
  warn: (message: string) => void;
  /** Where a bare program name is; `PATH` is searched if not given. */
  find?: (name: string) => string | undefined;
  /** As `process.platform` names it; decides how `PATH` is read. */
  platform?: string;
}

// ---------------------------------------------------------------------------
// Business Logic: Parse input into items.
// ---------------------------------------------------------------------------

/**
 * Parse input text into individual items.
 *
 * The parsing behavior depends on the delimiter mode:
 *
 * **Default mode** (splitting on space, tab and newline, with quotes):
 *
 *     "hello world 'foo bar' baz"
 *     => ["hello", "world", "foo bar", "baz"]
 *
 * Supports single quotes, double quotes, and backslash escaping outside them.
 *
 * **NUL mode** (-0):
 *
 *     "hello\0world\0"
 *     => ["hello", "world"]
 *
 * **Replacement mode** (-I): an item is a whole line, so `my file` stays one
 * name. Blanks at the start of a line are dropped; quotes and backslashes
 * work as above.
 *
 * **Custom delimiter** (-d):
 *
 *     "hello,world,foo"  with delimiter ","
 *     => ["hello", "world", "foo"]
 *
 * @param input      The raw input text.
 * @param opts       xargs options (delimiter mode).
 * @returns          Array of parsed items.
 * @throws           If a quote is not closed on its line.
 *
 * @example
 * ```ts
 * parseItems("hello world", { nullDelimiter: false, delimiter: null, ... });
 * // => ["hello", "world"]
 *
 * parseItems("hello\0world\0", { nullDelimiter: true, delimiter: null, ... });
 * // => ["hello", "world"]
 * ```
 */
export function parseItems(input: string, opts: XargsOptions): string[] {
  // --- NUL delimiter mode ----------------------------------------------
  if (opts.nullDelimiter) {
    return input.split("\0").filter(item => item.length > 0);
  }

  // --- Custom delimiter mode -------------------------------------------
  if (opts.delimiter !== null) {
    return input.split(opts.delimiter).filter(item => item.length > 0);
  }

  // --- Default mode: whitespace splitting with quote handling ----------
  // This is the most complex parsing mode. We need to handle:
  // - Whitespace as delimiters (space, tab, newline)
  // - Single-quoted strings ('foo bar')
  // - Double-quoted strings ("foo bar")
  // - Backslash escaping (foo\ bar)

  const items: string[] = [];
  let current = "";
  let inSingleQuote = false;
  let inDoubleQuote = false;
  let escaped = false;

  const byLine = opts.replaceStr !== null;

  for (let i = 0; i < input.length; i++) {
    const ch = input[i];

    if (escaped) {
      current += ch;
      escaped = false;
      continue;
    }

    // A quote ends with its line.
    if (ch === "\n" && (inSingleQuote || inDoubleQuote)) {
      break;
    }

    // Outside quotes only: inside them a backslash is an ordinary character.
    if (ch === "\\" && !inSingleQuote && !inDoubleQuote) {
      escaped = true;
      continue;
    }

    if (ch === "'" && !inDoubleQuote) {
      inSingleQuote = !inSingleQuote;
      continue;
    }

    if (ch === '"' && !inSingleQuote) {
      inDoubleQuote = !inDoubleQuote;
      continue;
    }

    const unquoted = !inSingleQuote && !inDoubleQuote;
    if (byLine && unquoted && current === "" && (ch === " " || ch === "\t")) {
      continue;
    }

    // Not /\s/, which also matches characters a file name may well contain,
    // such as the no-break space.
    const separates = byLine
      ? ch === "\n"
      : ch === " " || ch === "\t" || ch === "\n";
    if (unquoted && separates) {
      if (current.length > 0) {
        items.push(current);
        current = "";
      }
      continue;
    }

    current += ch;
  }

  // Nothing is run for input that cannot be read as it was meant.
  if (inSingleQuote || inDoubleQuote) {
    throw new Error(`unmatched ${inSingleQuote ? "single" : "double"} quote`);
  }

  // Don't forget the last item if input doesn't end with whitespace.
  if (current.length > 0) {
    items.push(current);
  }

  return items;
}

// ---------------------------------------------------------------------------
// Business Logic: Build command batches.
// ---------------------------------------------------------------------------

/**
 * Split items into batches for execution.
 *
 * Without -n (maxArgs), all items go into a single batch:
 *
 *     items: ["a", "b", "c", "d"], maxArgs: 0
 *     => [["a", "b", "c", "d"]]
 *
 * With -n, items are chunked:
 *
 *     items: ["a", "b", "c", "d"], maxArgs: 2
 *     => [["a", "b"], ["c", "d"]]
 *
 * @param items    The parsed input items.
 * @param maxArgs  Maximum items per batch (0 = all at once).
 * @returns        Array of batches.
 */
export function buildBatches(items: string[], maxArgs: number): string[][] {
  if (maxArgs <= 0 || items.length === 0) {
    return items.length > 0 ? [items] : [];
  }

  const batches: string[][] = [];
  for (let i = 0; i < items.length; i += maxArgs) {
    batches.push(items.slice(i, i + maxArgs));
  }

  return batches;
}

// ---------------------------------------------------------------------------
// Business Logic: Build command lines.
// ---------------------------------------------------------------------------

/**
 * Build the argument vectors for a batch of items.
 *
 * A command line here is a list, never a string: the program's name followed
 * by one element per argument. Nothing needs quoting, and an item cannot turn
 * into two arguments, or into a second command.
 *
 * In normal mode, items are appended to the base command:
 *
 *     command: ["echo"], items: ["hello world", "$(id)"]
 *     => [["echo", "hello world", "$(id)"]]
 *
 * In replacement mode (-I), each item replaces the placeholder:
 *
 *     command: ["echo", "item: {}"], replaceStr: "{}", items: ["foo"]
 *     => [["echo", "item: foo"]]
 *
 * @param baseCommand  The base command and its initial arguments.
 * @param items        The items to append or substitute.
 * @param replaceStr   The replacement string (null for normal mode).
 * @returns            One argument vector per command to execute.
 */
export function buildCommands(
  baseCommand: string[],
  items: string[],
  replaceStr: string | null
): string[][] {
  if (replaceStr !== null) {
    // Replacement mode: one command per item. split/join takes both the
    // placeholder and the item literally.
    return items.map(item =>
      baseCommand.map(arg => arg.split(replaceStr).join(item))
    );
  }

  // Normal mode: append all items to the command.
  return [[...baseCommand, ...items]];
}

// ---------------------------------------------------------------------------
// Business Logic: Execute a command.
// ---------------------------------------------------------------------------

/**
 * Execute one command and return the result.
 *
 * The program is started directly, as `execvp` does, with no shell in
 * between. Items come from standard input, often as file names somebody else
 * chose; a shell would run whatever `$(...)` or `;` they contained.
 *
 * The command reads nothing from standard input: xargs has used it up.
 *
 * @param command   The program's name followed by its arguments.
 * @param opts      Whether to announce the command, and where output goes.
 * @returns         Captured stdout (empty when inherited), the exit code xargs
 *                  should report for this command, and whether to stop there.
 */
export function executeCommand(
  command: readonly string[],
  opts: Pick<XargsOptions, "verbose" | "inheritOutput" | "environment" | "warn" | "find" | "platform">
): { stdout: string; exitCode: number; stop: boolean } {
  const warn = opts.warn;
  const environment = opts.environment ?? {};
  const refusal = lossyEnvironment(environment);
  if (refusal !== null) {
    warn(`xargs: ${refusal}\n`);
    return { stdout: "", exitCode: 126, stop: true };
  }
  if (opts.verbose) {
    warn(command.map(shellName).join(" ") + "\n");
  }

  const [program, ...args] = command;

  // `echo` is the default command, and on Windows it exists only inside the
  // shell, so stand in for it when there is no program of that name.
  const echoed = { stdout: args.join(" ") + "\n", exitCode: 0, stop: false };
  // Found here, not by Windows, which would try the current directory first.
  const find = opts.find ?? ((name: string) => findOnPath(name, environment, opts.platform ?? "linux"));
  const file = program === "echo" ? find(program) : program;
  if (file === undefined) return echoed;

  try {
    const output = execFileSync(file, args, {
      encoding: "utf-8",
      env: environment,
      stdio: opts.inheritOutput
        ? ["ignore", "inherit", "inherit"]
        : ["ignore", "pipe", "pipe"],
    });
    // Inherited output was never ours, and execFileSync returns null for it.
    return { stdout: output ?? "", exitCode: 0, stop: false };
  } catch (err: unknown) {
    const { code, status, signal, stdout } = err as {
      code?: string;
      status?: number | null;
      signal?: string | null;
      stdout?: string;
    };
    const failed = (exitCode: number, why?: string) => {
      if (why) warn(`xargs: ${quotef(program)}: ${why}\n`);
      // Only an ordinary failure lets the remaining commands run.
      return { stdout: stdout || "", exitCode, stop: exitCode !== 123 };
    };

    if (code === "ENOENT") {
      if (program === "echo") return echoed;
      return failed(127, "No such file or directory");
    }
    // Past about a hundred thousand arguments node itself gives up, with a
    // stack overflow and no code, before the system is ever asked.
    const tooMany = code === undefined && err instanceof RangeError;
    if (code === "E2BIG" || code === "ENAMETOOLONG" || tooMany) {
      return failed(126, "argument list too long; use -n to pass fewer items");
    }
    // Checked before the signal: node kills a command whose output overflows.
    if (code === "ENOBUFS") {
      return failed(126, "too much output to capture");
    }
    // A status means the command ran and failed, and has said why itself.
    if (typeof status === "number") {
      return status === 255
        ? failed(124, "exited with status 255; aborting")
        : failed(123);
    }
    if (signal) {
      return failed(125, `terminated by signal ${signal}`);
    }
    return failed(126, code ?? "could not be run");
  }
}

// ---------------------------------------------------------------------------
// Business Logic: Run the full xargs pipeline.
// ---------------------------------------------------------------------------

/**
 * Run the complete xargs pipeline: parse input, build commands, execute.
 *
 * This is the main orchestrator function that ties together all the
 * business logic:
 *
 * 1. Parse the input into items.
 * 2. If no items and -r is set, do nothing.
 * 3. Build batches based on -n.
 * 4. Build an argument vector for each command.
 * 5. Execute each command.
 *
 * @param input        The raw input text.
 * @param baseCommand  The base command (defaults to ["echo"]).
 * @param opts         xargs options.
 * @returns            Combined stdout from all commands and final exit code.
 */
export function runXargs(
  input: string,
  baseCommand: string[],
  opts: XargsOptions
): { output: string; exitCode: number } {
  // --- Step 1: Parse items from input ----------------------------------

  let items: string[];
  try {
    items = parseItems(input, opts);
  } catch (err: unknown) {
    const warn = opts.warn;
    warn(`xargs: ${failure(err)}\n`);
    return { output: "", exitCode: 1 };
  }

  // An item holding U+FFFD is not what the input held: decoding replaced
  // bytes, and it now names some other file. Every item is read before any
  // command is run, so one such item stops the whole run (#24028).
  const lossy = items.filter(isLossy);
  if (lossy.length > 0) {
    for (const item of lossy) opts.warn(`xargs: ${lossyNameMessage(item)}\n`);
    return { output: "", exitCode: 1 };
  }

  // --- Step 2: Check for empty input -----------------------------------

  if (items.length === 0) {
    if (opts.noRunIfEmpty) {
      return { output: "", exitCode: 0 };
    }
    // Default behavior: still run the command with no arguments.
    // But only in normal mode (not replacement mode).
    if (opts.replaceStr !== null) {
      return { output: "", exitCode: 0 };
    }
  }

  // --- Step 3: Work out every command to run ---------------------------

  // Replacement mode makes one command per item; otherwise one per batch, and
  // the bare command once when there is nothing to add to it.
  const commands =
    opts.replaceStr !== null
      ? buildCommands(baseCommand, items, opts.replaceStr)
      : items.length === 0
        ? [baseCommand]
        : buildBatches(items, opts.maxArgs).flatMap((batch) =>
            buildCommands(baseCommand, batch, null)
          );

  // --- Step 4: Execute them --------------------------------------------

  let output = "";
  let exitCode = 0;

  for (const command of commands) {
    const result = executeCommand(command, opts);
    output += result.stdout;
    if (result.exitCode !== 0) exitCode = result.exitCode;
    if (result.stop) break;
  }

  return { output, exitCode };
}

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then run xargs.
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
        host.stderr.write(`xargs: ${error.message}\n`);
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

  // These are in the spec but not implemented. Running without them would do
  // something other than what was asked: -p, for one, is a request to be
  // asked before anything happens.
  const given = givenFlags(result);
  for (const [id, name] of [
    ["interactive", "-p (--interactive)"],
    ["eof", "-E (--eof)"],
    ["max_lines", "-L (--max-lines)"],
    ["max_procs", "-P (--max-procs)"],
    ["max_chars", "-s (--max-chars)"],
    ["exit", "-x (--exit)"],
  ]) {
    if (given.has(id)) {
      host.stderr.write(`xargs: ${name} is not supported\n`);
      host.exitCode = 2;
      return;
    }
  }

  const flags = flagValues(result);
  // With no command named the list is empty, and xargs runs `echo`.
  const command = operands(result).command as string[];
  const baseCommand = command.length > 0 ? command : ["echo"];

  const opts: XargsOptions = {
    nullDelimiter: flags.null || false,
    delimiter: (flags.delimiter as string) || null,
    maxArgs: (flags.max_args as number) || 0,
    replaceStr: (flags.replace as string) || null,
    verbose: flags.verbose || false,
    noRunIfEmpty: flags.no_run_if_empty || false,
    inheritOutput: true,
    environment: host.env,
    platform: host.platform,
    warn: (message) => void host.stderr.write(message),
  };

  // Read from stdin or arg-file.
  let input: string;
  if (flags.arg_file) {
    const argFile = flags.arg_file as string;
    try {
      input = host.readFile(argFile).toString("utf-8");
    } catch (err) {
      host.stderr.write(`xargs: ${quotef(argFile)}: ${reason(err)}\n`);
      host.exit(readStatus(err));
    }
  } else {
    input = host.readDevStdin().toString("utf-8");
  }

  const { output, exitCode } = runXargs(input, baseCommand, opts);
  if (output) {
    host.stdout.write(output);
  }
  // Not process.exit(), which can drop output still on its way down a pipe.
  host.exitCode = exitCode;
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
