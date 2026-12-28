/**
 * mv -- move (rename) files and directories.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `mv` utility in TypeScript.
 * It moves or renames files and directories. Moving is conceptually
 * "rename in place" when source and destination are on the same
 * filesystem, or "copy + delete" when they're on different filesystems.
 *
 * === How mv Works ===
 *
 *     mv old.txt new.txt        =>  rename old.txt to new.txt
 *     mv a.txt b.txt dir/       =>  move both files into dir/
 *     mv olddir/ newdir/        =>  rename directory
 *
 * === rename vs copy+delete ===
 *
 * `mv` tries `rename(2)` first: it moves a directory entry, not data, and it
 * never follows the final link on either side. It fails across filesystems
 * (EXDEV), and then:
 *
 *   1. make a private (0700) staging directory beside the destination;
 *   2. copy the source into it, links kept as links;
 *   3. rename the copy over the destination -- one atomic step;
 *   4. remove from the source exactly what was copied.
 *
 * A failure before step 3 leaves the source untouched. A file created in the
 * source during the copy is not in the list of copied files, so it survives.
 *
 * === Overwrite Semantics ===
 *
 *     Flag        Existing file?    Action
 *     ----        --------------    ------
 *     (none)      yes               Overwrite silently
 *     -f          yes               Force overwrite (same as default)
 *     -i          yes               Prompt user (interactive)
 *     -n          yes               Skip (do nothing)
 *
 * @module mv
 */

import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { flagValues, givenFlags, operands, unsupportedOption } from "./unix-parser.js";
import { copyEntry, newRun } from "./copy-tree.js";
import { runAsProgram } from "./node-io.js";
import { type Exit, type OpenFs, type ToolIo, openOrRefuse, parseCommandLine, quoting } from "./tool-io.js";
import { type Dir, type Info, type SafeFs, hasCode, identity, isWithin, referent, sameFile, splitOperand, using } from "./safe-fs.js";
import { failure, quoteaf } from "./quote.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const SPEC_FILE = path.resolve(__dirname, "..", "mv.json");

// ---------------------------------------------------------------------------
// Types: Options that control mv's behavior.
// ---------------------------------------------------------------------------

/**
 * Configuration options for move operations.
 */
export interface MoveOptions {
  /** Force overwrite without prompting (-f). */
  force: boolean;
  /** Never overwrite an existing file (-n). */
  noClobber: boolean;
  /** Print each file as it is moved (-v). */
  verbose: boolean;
  /** Only move when source is newer than destination (-u). */
  update: boolean;
  /** Treat the destination as the file itself (-T). */
  noTargetDirectory?: boolean;
}

// ---------------------------------------------------------------------------
// Business Logic.
// ---------------------------------------------------------------------------

/**
 * Move (rename) `src` to `dst`, or into `dst` if that is a directory.
 *
 * @param written  Files this run has already put in place; they are not
 *                 overwritten by a later source (`mv a/f b/f dir`).
 * @returns        Verbose messages (empty unless `opts.verbose`).
 */
export function moveFile(
  fs: SafeFs,
  src: string,
  dst: string,
  opts: MoveOptions,
  written: Set<string> = new Set(),
): string[] {
  const source = splitOperand(src);
  if (source.name === ".") throw new Error(`cannot move ${quoteaf(src)}: Device or resource busy`);
  return using(fs.openDir(source.parent), (from) => {
    const info = from.lstat(source.name);
    if (info === null) throw new Error(`cannot stat ${quoteaf(src)}: No such file or directory`);
    if (source.mustBeDir && info.kind !== "dir") throw new Error(`${quoteaf(src)} is not a directory`);

    const target = splitOperand(dst);
    return using(fs.openDir(target.parent), (parent) => {
      const there = parent.stat(target.name);
      const into = !opts.noTargetDirectory && there?.kind === "dir";
      if (target.mustBeDir && there?.kind !== "dir" && info.kind !== "dir") {
        throw new Error(`${quoteaf(dst)} is not a directory`);
      }
      const use = (to: Dir, toName: string, label: string): string[] => {
        if (!place(fs.euid, from, source.name, info, to, toName, opts, written, src, label)) return [];
        return opts.verbose ? [`renamed ${quoteaf(src)} -> ${quoteaf(label)}`] : [];
      };
      if (!into) return use(parent, target.name, dst);
      return using(parent.pin(target.name, true), (held) =>
        using(held.openDir(), (to) => use(to, source.name, `${dst.replace(/\/+$/, "")}/${source.name}`)),
      );
    });
  });
}

/** Do the move between two held directories. false means "skipped". */
function place(
  euid: number,
  from: Dir,
  fromName: string,
  info: Info,
  to: Dir,
  toName: string,
  opts: MoveOptions,
  written: Set<string>,
  src: string,
  label: string,
): boolean {
  if (toName === ".") throw new Error(`cannot move ${quoteaf(src)} to ${quoteaf(label)}: Device or resource busy`);
  const existing = to.lstat(toName);
  if (existing !== null) {
    // Follow both: `mv link-to-f f` would replace f with a link to itself.
    if (
      sameFile(info, existing) ||
      sameFile(info, referent(to, toName)) ||
      sameFile(referent(from, fromName), existing)
    ) {
      throw new Error(`${quoteaf(src)} and ${quoteaf(label)} are the same file`);
    }
    if (opts.noClobber) return false;
    if (written.has(identity(existing))) {
      throw new Error(`will not overwrite just-created ${quoteaf(label)} with ${quoteaf(src)}`);
    }
    if (opts.update && existing.mtimeNs >= info.mtimeNs) return false;
    if ((info.kind === "dir") !== (existing.kind === "dir")) {
      throw new Error(`cannot overwrite ${quoteaf(label)}: one of it and ${quoteaf(src)} is a directory`);
    }
  }
  if (info.kind === "dir" && isWithin(to, info)) {
    throw new Error(`cannot move ${quoteaf(src)} to a subdirectory of itself, ${quoteaf(label)}`);
  }

  try {
    if (opts.noClobber && info.kind !== "dir") {
      // link(2) refuses to replace, so nothing that appeared meanwhile is lost.
      from.link(fromName, to, toName);
      from.unlink(fromName);
    } else {
      from.rename(fromName, to, toName);
    }
    written.add(identity(info));
  } catch (err: unknown) {
    if (!hasCode(err, "EXDEV")) throw err;
    moveAcross(euid, from, fromName, to, toName, opts, src, label);
    written.add(identity(to.lstat(toName)!));
  }
  return true;
}

/** Copy, publish with one rename, then remove what was copied. */
function moveAcross(
  euid: number,
  from: Dir,
  fromName: string,
  to: Dir,
  toName: string,
  opts: MoveOptions,
  src: string,
  label: string,
): void {
  const run = newRun({
    euid,
    force: false,
    noClobber: false,
    update: false,
    preserve: true,
    exclusive: true,
    umask: 0o077,
  });
  const stage = makeStage(to);
  using(to.openDir(stage), (staging) => {
    // We made a directory; make sure it is what we opened. Another writer of
    // `to` could have put a different one there. It is not ours to remove.
    const { uid, mode } = staging.info();
    if (uid !== euid || (mode & 0o777) !== 0o700 || staging.list().length !== 0) {
      discardStage(to, stage, staging);
      throw new Error(`staging directory ${quoteaf(stage)} was tampered with; not moving ${quoteaf(src)}`);
    }
    try {
      try {
        copyEntry(run, {
          from, fromName, to: staging, toName, label: src, toLabel: label, follow: false,
        });
        publish(staging, toName, to, opts.noClobber, label);
      } finally {
        // Empty after a successful rename; our own partial copy otherwise.
        removeTree(staging, toName, () => true, true);
      }
    } finally {
      to.rmdir(stage);
    }
  });
  removeTree(from, fromName, (info) => run.copied.has(identity(info)));
}

/**
 * Rename the staged copy into place. Moving a directory to a new parent needs
 * write permission on the directory itself, so a read-only one is made
 * writable for the one step.
 *
 * With `noClobber` a non-directory is published by hard link, which refuses to
 * replace. A directory has only a check: `rename` can replace nothing but an
 * empty directory.
 */
function publish(staging: Dir, name: string, to: Dir, noClobber: boolean, label: string): void {
  using(staging.pin(name, false), (pinned) => {
    const { kind, mode } = pinned.info();
    if (kind !== "dir" && noClobber) {
      staging.link(name, to, name);
      return staging.unlink(name);
    }
    if (noClobber && to.lstat(name) !== null) {
      throw new Error(`${quoteaf(label)} appeared while moving; not replacing it`);
    }
    if (kind !== "dir") return staging.rename(name, to, name);
    pinned.chmod(mode | 0o700);
    staging.rename(name, to, name);
    pinned.chmod(mode);
  });
}

/**
 * After a failed check, remove the staging directory if that can lose nothing:
 * it is empty, and the name still leads to the directory we hold. (On vfat or
 * root-squashed NFS our own directory fails the check.)
 */
function discardStage(to: Dir, stage: string, held: Dir): void {
  try {
    if (held.list().length === 0 && sameFile(to.lstat(stage), held.info())) to.rmdir(stage);
  } catch {
    // Leaving it behind is safe; the reason for aborting matters more.
  }
}

/** A fresh directory only we can enter. `mkdir` fails if the name is taken. */
function makeStage(dir: Dir): string {
  for (let n = 0; ; n++) {
    const name = `.mv-staging-${n}`;
    try {
      dir.mkdir(name, 0o700);
      return name;
    } catch (err) {
      if (!hasCode(err, "EEXIST") || n >= 1000) throw err;
    }
  }
}

/**
 * Remove an entry and what is below it, but only what `ours` approves.
 *
 * @param unlock  Make directories writable first (for our own staging copy).
 */
function removeTree(dir: Dir, name: string, ours: (info: Info) => boolean, unlock = false): void {
  const info = dir.lstat(name);
  if (info === null || !ours(info)) return;
  if (info.kind !== "dir") {
    dir.unlink(name);
    return;
  }
  if (unlock) using(dir.pin(name, false), (pinned) => pinned.chmod(info.mode | 0o700));
  using(dir.openDir(name), (inner) => {
    for (const entry of inner.list()) removeTree(inner, entry, ours, unlock);
  });
  dir.rmdir(name); // fails, loudly, if something new is inside
}

/** Move several sources into a directory: `mv a b dir/`. */
export function moveMultiple(
  fs: SafeFs,
  sources: string[],
  targetDir: string,
  opts: MoveOptions,
): string[] {
  requireDirectory(fs, targetDir);
  const written = new Set<string>();
  return sources.flatMap((src) => moveFile(fs, src, targetDir, opts, written));
}

function requireDirectory(fs: SafeFs, dir: string): void {
  try {
    fs.openDir(dir).close();
  } catch {
    throw new Error(`target ${quoteaf(dir)} is not a directory`);
  }
}

// ---------------------------------------------------------------------------
// The command line: parse, refuse what must be refused, then act.
// ---------------------------------------------------------------------------

/** The whole program, given everything it may touch (see `tool-io.ts`). */
export function run(argv: string[], terminal: ToolIo, openFs: OpenFs, exit: Exit): void {
  const result = parseCommandLine("mv", SPEC_FILE, argv, terminal, exit);
  if (result === null) return;
  const io = quoting(terminal);

  const flags = flagValues(result);
  const args = [...(operands(result).sources as string[])];
  const refused = unsupportedOption(givenFlags(result), { interactive: "-i" });
  if (refused !== null) {
    io.stderr(`mv: ${refused}\n`);
    return exit(2);
  }

  const opts: MoveOptions = {
    force: flags.force || false,
    noClobber: flags.no_clobber || false,
    verbose: flags.verbose || false,
    update: flags.update || false,
    noTargetDirectory: flags.no_target_directory || false,
  };

  const directory: string | undefined = flags.target_directory || undefined;
  const destination = directory ?? args.pop()!;
  if (args.length === 0) {
    io.stderr("mv: missing destination file operand\n");
    return exit(1);
  }

  const fs = openOrRefuse("mv", openFs, io, exit);
  if (fs === null) return;
  try {
    if (directory !== undefined || args.length > 1) requireDirectory(fs, destination);
    if (opts.noTargetDirectory && args.length > 1) throw new Error(`extra operand ${quoteaf(args[1])}`);
  } catch (err: unknown) {
    io.stderr(`mv: ${failure(err)}\n`);
    return exit(1);
  }

  const written = new Set<string>();
  let status = 0;
  for (const src of args) {
    try {
      for (const msg of moveFile(fs, src, destination, opts, written)) {
        io.stdout(msg + "\n");
      }
    } catch (err: unknown) {
      io.stderr(`mv: ${failure(err)}\n`);
      status = 1;
    }
  }
  exit(status);
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

runAsProgram(import.meta.url, run);
