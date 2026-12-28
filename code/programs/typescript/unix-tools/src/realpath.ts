/**
 * realpath -- print the resolved absolute file name.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `realpath` utility in TypeScript.
 * For each FILE, it prints the resolved absolute pathname. All symbolic
 * links, `.` and `..` components are resolved.
 *
 * === How realpath Works ===
 *
 * realpath resolves a path to its canonical form:
 *
 *     realpath .                    =>   /home/user/projects
 *     realpath ../foo               =>   /home/user/foo
 *     realpath /usr/bin/../lib      =>   /usr/lib
 *     realpath symlink              =>   /actual/target/path
 *
 * === Canonicalization Modes ===
 *
 * By default (no flags), all path components must exist and symlinks are
 * resolved. The flags modify this behavior:
 *
 * - `-e` (canonicalize-existing): All components must exist (strict).
 * - `-m` (canonicalize-missing): No component needs to exist (lenient).
 * - `-s` (no-symlinks): Don't resolve symlinks, just normalize the path.
 *
 * === Relative Output ===
 *
 * `--relative-to=DIR` prints the result relative to DIR.
 * `--relative-base=DIR` prints relative if the path starts with DIR,
 * otherwise prints the absolute path.
 *
 * === Zero-Terminated Output (-z) ===
 *
 * With `-z`, each output line ends with NUL instead of newline. This is
 * useful for piping to `xargs -0`.
 *
 * @module realpath
 */

import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, operands, workingDirectory } from "./unix-parser.js";
import {
  faithfulName,
  joinPath,
  resolveAllButLast,
  resolveAllowingMissing,
} from "./physical-path.js";
import { runAsTool } from "./node-io.js";
import type { ToolHost } from "./tool-io.js";
import { quotef, reason, onTerminal } from "./quote.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const SPEC_FILE = path.resolve(__dirname, "..", "realpath.json");

// ---------------------------------------------------------------------------
// Business Logic: Resolve paths.
// ---------------------------------------------------------------------------

/**
 * Resolve a path to its canonical form.
 *
 * The behavior depends on the mode:
 * - `-e`: libc's realpath, which requires all components to exist and follows
 *   each link before it applies a later `..` (#24031).
 * - Default: the same, but the last component may be missing.
 * - `-m`: as GNU: the existing part is resolved the same way, and only the
 *   missing rest is normalized as text (see `resolveAllowingMissing`).
 * - `-s`: Don't resolve symlinks: `..` is removed from the text. That is the
 *   one mode where `l/..` means the directory holding `l`.
 */
function resolvePath(
  operand: string,
  cwd: () => string,
  canonicalizeExisting: boolean,
  canonicalizeMissing: boolean,
  noSymlinks: boolean
): string {
  // Joined to the working directory, "" would be the working directory.
  if (operand === "") {
    throw Object.assign(new Error("empty file name"), { code: "ENOENT" });
  }

  // Made absolute here, on a working directory that has been checked: with a
  // relative path libc would use it unchecked (#24007). The two are joined as
  // text and NOT normalised, so that libc sees every `..` the user typed.
  const filePath = path.isAbsolute(operand)
    ? operand
    : joinPath(workingDirectory(cwd), operand);

  // A link may still lead to a name that is not UTF-8. Links are followed by
  // libc (`realpathSync.native`), on the names' own bytes, and the answer is
  // decoded once. Plain `realpathSync` decodes each link target and walks on
  // from there, which can end elsewhere with no U+FFFD left to see.
  if (noSymlinks) {
    // Just normalize the path without resolving symlinks.
    return faithfulName(path.resolve(filePath));
  }

  if (canonicalizeMissing) {
    return resolveAllowingMissing(filePath, "lenient");
  }

  if (canonicalizeExisting) {
    return faithfulName(fs.realpathSync.native(filePath));
  }
  return resolveAllButLast(filePath);
}

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then resolve paths.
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
        host.stderr.write(`realpath: ${error.message}\n`);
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

  const canonicalizeExisting = !!flags["canonicalize_existing"];
  const canonicalizeMissing = !!flags["canonicalize_missing"];
  const noSymlinks = !!flags["no_symlinks"];
  const quiet = !!flags["quiet"];
  // `null` when not given; "" is a name, and a bad one.
  const relativeTo = flags["relative_to"] as string | null;
  const relativeBase = flags["relative_base"] as string | null;
  const zero = !!flags["zero"];

  const delimiter = zero ? "\0" : "\n";

  // Normalize file list.
  let files = args["files"] as string[] | string;
  if (typeof files === "string") {
    files = [files];
  }

  // --- Step 4: Resolve the directories to print relative to -----------------

  const resolve = (operand: string): string =>
    resolvePath(operand, host.cwd, canonicalizeExisting, canonicalizeMissing, noSymlinks);
  const report = (operand: string, err: unknown): void => {
    host.stderr.write(`realpath: ${quotef(operand)}: ${reason(err)}\n`);
  };

  // As in GNU, a DIR that cannot be resolved ends the run, -q or not.
  const resolveDirectory = (operand: string | null): string | null => {
    if (operand === null) return null;
    try {
      return resolve(operand);
    } catch (err: unknown) {
      report(operand, err);
      return host.exit(1);
    }
  };
  const resolvedRelTo = resolveDirectory(relativeTo);
  const resolvedBase = resolveDirectory(relativeBase);

  // --- Step 5: Resolve and print each path ---------------------------------

  for (const file of files) {
    try {
      let resolved = resolve(file);

      // Apply relative-to or relative-base if specified.
      if (resolvedRelTo !== null) {
        resolved = path.relative(resolvedRelTo, resolved);
      } else if (resolvedBase !== null && resolved.startsWith(resolvedBase)) {
        resolved = path.relative(resolvedBase, resolved);
        // Otherwise, keep the absolute path.
      }

      host.stdout.write(onTerminal(resolved, host.stdout.isTTY) + delimiter);
    } catch (err: unknown) {
      if (!quiet) report(file, err);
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
