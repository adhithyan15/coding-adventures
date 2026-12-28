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

import {
  Parser,
  operands,
  isLossy,
  shownLossy,
  workingDirectory,
} from "./unix-parser.js";
import { runAsTool } from "./node-io.js";
import type { ToolHost } from "./tool-io.js";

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
 * - Default / `-e`: Use fs.realpathSync, which requires all components to
 *   exist and resolves symlinks.
 * - `-m`: Resolve what we can, normalize the rest. No component needs to exist.
 * - `-s`: Don't resolve symlinks, just normalize with path.resolve.
 */
function resolvePath(
  operand: string,
  cwd: () => string,
  canonicalizeExisting: boolean,
  canonicalizeMissing: boolean,
  noSymlinks: boolean
): string {
  // Made absolute here, on a working directory that has been checked: with a
  // relative path `resolve` and `realpathSync` would use it unchecked (#24007).
  // `..` is removed from the text first, as `fs.realpathSync` does.
  const filePath = path.isAbsolute(operand)
    ? path.resolve(operand)
    : path.resolve(workingDirectory(cwd), operand);
  // A link may still lead to a name that is not UTF-8. Links are followed by
  // libc (`realpathSync.native`), on the names' own bytes, and the answer is
  // decoded once. Plain `realpathSync` decodes each link target and walks on
  // from there, which can end elsewhere with no U+FFFD left to see.
  const faithful = (result: string): string => {
    if (isLossy(result)) {
      throw new Error(`unsupported file name (not UTF-8): '${shownLossy(result)}'`);
    }
    return result;
  };

  if (noSymlinks) {
    // Just normalize the path without resolving symlinks.
    return faithful(path.resolve(filePath));
  }

  if (canonicalizeMissing) {
    // Resolve as much as possible. For missing components, just normalize.
    // We try realpathSync first; if it fails, fall back to path.resolve.
    let found: string;
    try {
      found = fs.realpathSync.native(filePath);
    } catch {
      found = path.resolve(filePath);
    }
    return faithful(found);
  }

  // Default and -e: all components must exist.
  // fs.realpathSync throws if any component is missing.
  return faithful(fs.realpathSync.native(filePath));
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
  const relativeTo = flags["relative_to"] as string | undefined;
  const relativeBase = flags["relative_base"] as string | undefined;
  const zero = !!flags["zero"];

  const delimiter = zero ? "\0" : "\n";

  // Normalize file list.
  let files = args["files"] as string[] | string;
  if (typeof files === "string") {
    files = [files];
  }

  // --- Step 4: Resolve and print each path ---------------------------------

  for (const file of files) {
    try {
      let resolved = resolvePath(
        file,
        host.cwd,
        canonicalizeExisting,
        canonicalizeMissing,
        noSymlinks
      );

      // Apply relative-to or relative-base if specified.
      if (relativeTo) {
        const resolvedRelTo = resolvePath(
          relativeTo,
          host.cwd,
          canonicalizeExisting,
          canonicalizeMissing,
          noSymlinks
        );
        resolved = path.relative(resolvedRelTo, resolved);
      } else if (relativeBase) {
        const resolvedBase = resolvePath(
          relativeBase,
          host.cwd,
          canonicalizeExisting,
          canonicalizeMissing,
          noSymlinks
        );
        if (resolved.startsWith(resolvedBase)) {
          resolved = path.relative(resolvedBase, resolved);
        }
        // Otherwise, keep the absolute path.
      }

      host.stdout.write(resolved + delimiter);
    } catch (err: unknown) {
      if (!quiet) {
        const message = err instanceof Error ? err.message : String(err);
        host.stderr.write(`realpath: ${file}: ${message}\n`);
      }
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
