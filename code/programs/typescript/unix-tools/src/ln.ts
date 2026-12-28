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
 * === Replacing With -f ===
 *
 * The destination is never removed first. If the link could then not be made
 * (another device, a full disk, no permission), both would be gone. Instead:
 *
 *     make the link as DIR/.NAME.ln-RANDOM  --fails--> destination untouched
 *     rename it over DIR/NAME               --fails--> remove the temporary
 *     remove the temporary if still there   (rename may succeed and do nothing)
 *
 * A rename within one directory is atomic: a reader sees the old entry or the
 * new one, never neither. `ln -sfn v2 cur` relies on that to retarget a link
 * that is in use.
 *
 * @module ln
 */

import type { BigIntStats } from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, operands } from "./unix-parser.js";
import { nodeLnOps, runAsTool } from "./node-io.js";
import { joinPath } from "./physical-path.js";
import type { ToolHost } from "./tool-io.js";
import { failure, quoteaf, quotef } from "./quote.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const SPEC_FILE = path.resolve(__dirname, "..", "ln.json");

// ---------------------------------------------------------------------------
// The host calls `ln` needs. A test hands in ones that fail.
// ---------------------------------------------------------------------------

export interface LnOps {
  statSync(path: string): BigIntStats;
  lstatSync(path: string): BigIntStats;
  /** Fails with EEXIST if `path` is taken, without following it. */
  linkSync(target: string, path: string): void;
  /** Fails with EEXIST if `path` is taken, without following it. */
  symlinkSync(target: string, path: string): void;
  renameSync(from: string, to: string): void;
  unlinkSync(path: string): void;
  /** Something nobody can guess, for the temporary link's name. */
  randomName(): string;
}

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then create links.
// ---------------------------------------------------------------------------

export function run(host: ToolHost, ops: LnOps = nodeLnOps): void {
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
    createLink(host, ops, target, linkName, symbolic, force, verbose);
  } else if (targets.length === 2) {
    // Check if the last argument is an existing directory.
    const last = targets[targets.length - 1];
    // With `-n`, a link to a directory is a link, to be replaced, not a
    // directory to put the new one in: `ln -sfn v2 cur`.
    const isDir = !!look(ops, last, !noDereference)?.isDirectory();

    if (isDir) {
      // Create link inside the directory.
      const target = targets[0];
      // Joined as text: `path.join` would rewrite `l/..` (#24031).
      const linkName = joinPath(last, path.basename(target));
      createLink(host, ops, target, linkName, symbolic, force, verbose);
    } else {
      // Two-argument form: target and link name.
      createLink(host, ops, targets[0], targets[1], symbolic, force, verbose);
    }
  } else {
    // Multiple targets: last must be a directory.
    const dir = targets[targets.length - 1];
    // With `-n` a link to a directory is not one, as in the two-operand form.
    if (!look(ops, dir, !noDereference)?.isDirectory()) {
      host.stderr.write(`ln: target ${quoteaf(dir)} is not a directory\n`);
      host.exit(1);
    }

    for (let i = 0; i < targets.length - 1; i++) {
      const target = targets[i];
      const linkName = joinPath(dir, path.basename(target));
      createLink(host, ops, target, linkName, symbolic, force, verbose);
    }
  }
}

// ---------------------------------------------------------------------------
// Business Logic: When `-f` must not remove the destination.
// ---------------------------------------------------------------------------

/** What is at `file`, or null if it cannot be looked at. */
function look(ops: LnOps, file: string, follow: boolean): BigIntStats | null {
  try {
    return follow ? ops.statSync(file) : ops.lstatSync(file);
  } catch {
    return null;
  }
}

/**
 * `-f` puts the link where the destination was. If the destination is what
 * the link is made *from*, that destroys it:
 *
 *     ln -f  d/g d       d/g replaced by itself: nothing to gain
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
function whyNotReplace(
  ops: LnOps,
  target: string,
  linkName: string,
  symbolic: boolean
): string | null {
  const destination = look(ops, linkName, false);
  if (destination === null) return null; // Nothing there to lose.

  const sources = [target];
  if (symbolic) sources.push(joinPath(path.dirname(linkName), target));
  const same = sources.some((source) =>
    [look(ops, source, false), look(ops, source, true)].some(
      (found) => found?.dev === destination.dev && found.ino === destination.ino
    )
  );
  if (same) return `${quoteaf(target)} and ${quoteaf(linkName)} are the same file`;

  // A hard link needs a source that can be linked. Say so in those words,
  // rather than in the kernel's.
  if (!symbolic) {
    const source = look(ops, target, false);
    if (source === null) return `failed to access ${quoteaf(target)}`;
    if (source.isDirectory()) return `${quoteaf(target)}: hard link not allowed for directory`;
  }
  return null;
}

// ---------------------------------------------------------------------------
// Business Logic: Replace a destination without ever being without one.
// ---------------------------------------------------------------------------

/** How many taken names to pass over before giving up. */
const TEMPORARY_TRIES = 100;

/**
 * Make a link under a new name beside `linkName`, and return that name.
 *
 * Only a part of `linkName`'s own name goes into it, so that a name already as
 * long as the filesystem allows still leaves room for the rest.
 */
function linkBeside(ops: LnOps, make: (name: string) => void, linkName: string): string {
  const base = Array.from(path.basename(linkName)).slice(0, 32).join("");
  for (let tries = 1; ; tries++) {
    // Joined as text: `path.join` would rewrite any `..` in the directory.
    const temporary = joinPath(path.dirname(linkName), `.${base}.ln-${ops.randomName()}`);
    try {
      make(temporary);
      return temporary;
    } catch (err: unknown) {
      const taken = (err as NodeJS.ErrnoException).code === "EEXIST";
      if (!taken || tries === TEMPORARY_TRIES) throw err;
    }
  }
}

/** Put the link `make` makes at `linkName`, whatever non-directory is there. */
function replaceWith(
  host: ToolHost,
  ops: LnOps,
  make: (name: string) => void,
  linkName: string
): void {
  // If this throws, no name is ours, and there is nothing to remove.
  const temporary = linkBeside(ops, make, linkName);
  try {
    ops.renameSync(temporary, linkName);
  } catch (err: unknown) {
    removeTemporary(host, ops, temporary);
    throw err; // The first failure is the one to report.
  }
  // Success does not mean the name moved: when both names are already one
  // inode (another `ln -f` got there first), rename does nothing.
  removeTemporary(host, ops, temporary);
}

/** Remove `temporary` if it is still there, and say so if it cannot be. */
function removeTemporary(host: ToolHost, ops: LnOps, temporary: string): void {
  try {
    ops.unlinkSync(temporary);
  } catch (err: unknown) {
    if ((err as NodeJS.ErrnoException).code === "ENOENT") return;
    host.stderr.write(`ln: could not remove temporary ${quoteaf(temporary)}\n`);
    host.exitCode = 1;
  }
}

// ---------------------------------------------------------------------------
// Business Logic: Create a single link.
// ---------------------------------------------------------------------------

/**
 * Create a single link (hard or symbolic).
 *
 * If `force` is true, the new link is renamed over whatever is there.
 * If `symbolic` is true, we create a symbolic link; otherwise a hard link.
 *
 * `linkName` is the name of the link itself. `run` has already turned a
 * directory operand into `DIR/NAME`, once, and it is never entered again:
 *
 *     ln -sf x d     d/x is        then
 *                    -----------   ------------------------------------
 *                    a directory   "cannot overwrite directory"
 *                    a link to     the link itself is replaced, with or
 *                    a directory   without -n
 *
 * Without -f, either one is simply taken (EEXIST). This is GNU's behaviour.
 */
function createLink(
  host: ToolHost,
  ops: LnOps,
  target: string,
  linkName: string,
  symbolic: boolean,
  force: boolean,
  verbose: boolean
): void {
  // `-f` replaces what is there, once it is safe to.
  if (force) {
    // `lstat`: a link to a directory is a link, and may be replaced.
    const refusal = look(ops, linkName, false)?.isDirectory()
      ? `${quotef(linkName)}: cannot overwrite directory`
      : whyNotReplace(ops, target, linkName, symbolic);
    if (refusal !== null) {
      host.stderr.write(`ln: ${refusal}\n`);
      host.exitCode = 1;
      return;
    }
  }

  const make = (name: string): void =>
    symbolic ? ops.symlinkSync(target, name) : ops.linkSync(target, name);

  try {
    if (force) replaceWith(host, ops, make, linkName);
    else make(linkName);

    if (verbose) {
      const arrow = symbolic ? " -> " : " => ";
      host.stdout.write(`${quoteaf(linkName)}${arrow}${quoteaf(target)}\n`);
    }
  } catch (err: unknown) {
    // The kernel's message may name the temporary file, so say what was asked.
    const what = force ? `cannot replace ${quoteaf(linkName)}: ` : "";
    host.stderr.write(`ln: ${what}${failure(err)}\n`);
    host.exitCode = 1;
  }
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
