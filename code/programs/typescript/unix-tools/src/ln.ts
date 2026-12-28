/**
 * ln -- make links between files.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `ln` utility in TypeScript. It
 * creates links between files -- either hard links (default) or symbolic
 * links (with -s).
 *
 * === Hard Links vs Symbolic Links ===
 *
 * A **hard link** is another directory entry pointing to the same inode
 * (the same data on disk). Both names are equal -- deleting one doesn't
 * affect the other. Hard links cannot span filesystems and cannot link
 * to directories.
 *
 * A **symbolic link** (symlink) is a special file that contains a path
 * to another file. It's like a shortcut. The symlink can point anywhere,
 * even to files on other filesystems or to files that don't exist yet.
 *
 *     ln target link           =>   hard link: link -> same inode as target
 *     ln -s target link        =>   symlink: link -> "target" (a path string)
 *
 * === Usage Patterns ===
 *
 * Two-argument form:
 *     ln TARGET LINK_NAME      =>   create LINK_NAME pointing to TARGET
 *
 * One-argument form:
 *     ln TARGET                =>   create link in current dir with same name
 *
 * Multiple targets with directory:
 *     ln TARGET... DIRECTORY   =>   create links in DIRECTORY for each TARGET
 *
 * @module ln
 */

import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, operands } from "./unix-parser.js";
import { runAsTool } from "./node-io.js";
import { joinPath } from "./physical-path.js";
import type { ToolHost } from "./tool-io.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const SPEC_FILE = path.resolve(__dirname, "..", "ln.json");

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then create links.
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
        host.stderr.write(`ln: ${error.message}\n`);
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

  const symbolic = !!flags["symbolic"];
  const force = !!flags["force"];
  const verbose = !!flags["verbose"];
  const noDereference = !!flags["no_dereference"];

  // Normalize targets list.
  let targets = args["targets"] as string[] | string;
  if (typeof targets === "string") {
    targets = [targets];
  }

  // --- Step 4: Determine link creation mode --------------------------------
  //
  // ln has three usage patterns:
  //   1. ln TARGET                    => link basename(TARGET) in current dir
  //   2. ln TARGET LINK_NAME          => create LINK_NAME -> TARGET
  //   3. ln TARGET... DIRECTORY       => create links in DIRECTORY
  //
  // We detect the mode by checking if the last argument is a directory.

  if (targets.length === 1) {
    // One-argument form: create a link with the same basename in cwd.
    const target = targets[0];
    const linkName = path.basename(target);
    createLink(host, target, linkName, symbolic, force, verbose, noDereference);
  } else if (targets.length === 2) {
    // Check if the last argument is an existing directory.
    const last = targets[targets.length - 1];
    let isDir = false;
    try {
      isDir = fs.statSync(last).isDirectory();
    } catch {
      // Not a directory or doesn't exist.
    }

    if (isDir) {
      // Create link inside the directory.
      const target = targets[0];
      // Joined as text: `path.join` would rewrite `l/..` (#24031).
      const linkName = joinPath(last, path.basename(target));
      createLink(host, target, linkName, symbolic, force, verbose, noDereference);
    } else {
      // Two-argument form: target and link name.
      createLink(host, targets[0], targets[1], symbolic, force, verbose, noDereference);
    }
  } else {
    // Multiple targets: last must be a directory.
    const dir = targets[targets.length - 1];
    let isDir = false;
    try {
      isDir = fs.statSync(dir).isDirectory();
    } catch {
      // Not a directory.
    }

    if (!isDir) {
      host.stderr.write(`ln: target '${dir}' is not a directory\n`);
      host.exit(1);
    }

    for (let i = 0; i < targets.length - 1; i++) {
      const target = targets[i];
      const linkName = joinPath(dir, path.basename(target));
      createLink(host, target, linkName, symbolic, force, verbose, noDereference);
    }
  }
}

// ---------------------------------------------------------------------------
// Business Logic: When `-f` must not remove the destination.
// ---------------------------------------------------------------------------

/** What is at `file`, or null if it cannot be looked at. */
function look(file: string, follow: boolean): fs.BigIntStats | null {
  try {
    return (follow ? fs.statSync : fs.lstatSync)(file, { bigint: true });
  } catch {
    return null;
  }
}

/**
 * `-f` removes the destination and then makes the link. If the destination is
 * what the link is made *from*, the removal destroys it:
 *
 *     ln -f  d/g d       unlink d/g, then link d/g: nothing left to link
 *     ln -sf d/g d/.     d/g becomes a link to a name that leads nowhere
 *     ln -sf g d/g       d/g becomes a link to itself
 *
 * "The same file" is decided by device and inode, never by comparing text,
 * because `d/g`, `d/./g` and `l/../g` are all one entry.
 *
 * Where can the source be?
 *
 *     link   the text of the source is read from    why
 *     -----  -------------------------------------  --------------------------
 *     hard   the working directory                  that is what link(2) does
 *     -s     the destination's directory            that is where the new link
 *                                                   will be read from
 *     -s     the working directory, too             what the user most likely
 *                                                   meant by it (GNU's check)
 *
 * At each place both the entry itself and, if it is a symbolic link, what it
 * leads to are protected. Another hard link to the source is refused as well:
 * that is more careful than GNU.
 *
 * @returns the message to print, or null if the destination may be removed.
 */
function whyNotReplace(target: string, linkName: string, symbolic: boolean): string | null {
  const destination = look(linkName, false);
  if (destination === null) return null; // Nothing there to lose.

  const sources = [target];
  if (symbolic) sources.push(joinPath(path.dirname(linkName), target));
  const same = sources.some((source) =>
    [look(source, false), look(source, true)].some(
      (found) => found?.dev === destination.dev && found.ino === destination.ino
    )
  );
  if (same) return `'${target}' and '${linkName}' are the same file`;

  // A hard link needs a source that can be linked. Find out now, not after the
  // destination has gone.
  if (!symbolic) {
    const source = look(target, false);
    if (source === null) return `failed to access '${target}'`;
    if (source.isDirectory()) return `'${target}': hard link not allowed for directory`;
  }
  return null;
}

// ---------------------------------------------------------------------------
// Business Logic: Create a single link.
// ---------------------------------------------------------------------------

/**
 * Create a single link (hard or symbolic).
 *
 * If `force` is true, we remove the destination first if it exists.
 * If `symbolic` is true, we create a symbolic link; otherwise a hard link.
 *
 * The `noDereference` flag affects how we treat existing symlinks at the
 * destination: if the destination is a symlink to a directory, normally
 * ln would create the link inside that directory. With -n, it treats the
 * symlink as a regular file and replaces it.
 */
function createLink(
  host: ToolHost,
  target: string,
  linkName: string,
  symbolic: boolean,
  force: boolean,
  verbose: boolean,
  noDereference: boolean
): void {
  // Handle the case where linkName is a directory (or symlink to directory).
  let finalLinkName = linkName;
  try {
    const stat = noDereference
      ? fs.lstatSync(linkName)
      : fs.statSync(linkName);
    if (stat.isDirectory()) {
      finalLinkName = joinPath(linkName, path.basename(target));
    }
  } catch {
    // Doesn't exist -- that's fine.
  }

  // Remove existing file if force is set, once it is safe to.
  if (force) {
    const refusal = whyNotReplace(target, finalLinkName, symbolic);
    if (refusal !== null) {
      host.stderr.write(`ln: ${refusal}\n`);
      host.exitCode = 1;
      return;
    }

    try {
      fs.unlinkSync(finalLinkName);
    } catch {
      // Ignore errors -- file might not exist.
    }
  }

  try {
    if (symbolic) {
      fs.symlinkSync(target, finalLinkName);
    } else {
      fs.linkSync(target, finalLinkName);
    }

    if (verbose) {
      const arrow = symbolic ? " -> " : " => ";
      host.stdout.write(`'${finalLinkName}'${arrow}'${target}'\n`);
    }
  } catch (err: unknown) {
    const message = err instanceof Error ? err.message : String(err);
    host.stderr.write(`ln: ${message}\n`);
    host.exitCode = 1;
  }
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
