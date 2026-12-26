/**
 * cp -- copy files and directories.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `cp` utility in TypeScript.
 * It copies one or more source files or directories to a destination.
 *
 * === How cp Works ===
 *
 * The basic operation is straightforward: read bytes from a source
 * file and write them to a destination file.
 *
 *     cp src.txt dst.txt        =>  copy src.txt to dst.txt
 *     cp a.txt b.txt dir/       =>  copy both files into dir/
 *     cp -r srcdir/ dstdir/     =>  copy entire directory tree
 *
 * === Overwrite Semantics ===
 *
 * By default, cp silently overwrites existing files. Three flags
 * modify this behavior, and they are mutually exclusive:
 *
 *     -f (--force):       Remove destination if it can't be opened, then retry.
 *     -i (--interactive): Prompt the user before overwriting (we skip in lib).
 *     -n (--no-clobber):  Never overwrite an existing file.
 *
 *     Flag        Existing file?    Action
 *     ----        --------------    ------
 *     (none)      yes               Overwrite silently
 *     -f          yes               Remove, then write
 *     -i          yes               Prompt user
 *     -n          yes               Skip (do nothing)
 *
 * === Recursive Copying ===
 *
 * Without -R (--recursive), cp refuses to copy directories. With -R it
 * merges the source tree into the destination (see `copy-tree.ts`). It never
 * removes a tree: `cp -Rf` once deleted its own source that way.
 *
 * === Safety ===
 *
 *     cp -f a a            "are the same file"   (device and inode compared)
 *     cp -R d d/sub        "into itself"
 *     cp -R p/o/p .        "overlap": ./p contains the source
 *     cp f link            "not writing through symbolic link"
 *     cp -R tree out       links are copied as links, never followed
 *
 * The full contract is in code/specs/unix-tools-roadmap.md. All file access
 * goes through an injected `SafeFs` (`safe-fs.ts`).
 *
 * === Verbose Mode ===
 *
 * With -v (--verbose), cp prints each file copied:
 *
 *     'src.txt' -> 'dst.txt'
 *
 * @module cp
 */

import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, flagValues, givenFlags, operands, unsupportedOption } from "./unix-parser.js";
import { type CopyRun, copyEntry, newRun } from "./copy-tree.js";
import { createNodeFs } from "./node-safe-fs.js";
import { type Dir, type SafeFs, isWithin, splitOperand, using } from "./safe-fs.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const SPEC_FILE = path.resolve(__dirname, "..", "cp.json");

// ---------------------------------------------------------------------------
// Types: Options that control cp's behavior.
// ---------------------------------------------------------------------------

/**
 * Configuration options for copy operations.
 *
 * These correspond to the common cp flags. The `force`, `noClobber`,
 * and `interactive` flags are mutually exclusive in practice -- when
 * more than one is given, the last one wins (GNU behavior), but our
 * CLI spec enforces mutual exclusivity at parse time.
 */
export interface CopyOptions {
  /** Remove destination and retry if it can't be opened (-f). */
  force: boolean;
  /** Never overwrite an existing file (-n). */
  noClobber: boolean;
  /** Copy directories recursively (-R). */
  recursive: boolean;
  /** Print each file as it is copied (-v). */
  verbose: boolean;
  /** Copy only over an older destination (-u). */
  update?: boolean;
  /** Copy source links as links (-d; implied by -R). */
  noDereference?: boolean;
  /** Treat the destination as the file itself (-T). */
  noTargetDirectory?: boolean;
  /** Bits to withhold from new files. */
  umask?: number;
}

// ---------------------------------------------------------------------------
// Business Logic.
// ---------------------------------------------------------------------------

/** A run remembers what it wrote, so two sources cannot clobber each other. */
export function startCopy(opts: CopyOptions): CopyRun {
  return newRun({
    force: opts.force,
    noClobber: opts.noClobber,
    update: opts.update ?? false,
    preserve: false,
    umask: opts.umask ?? 0o022,
  });
}

/**
 * Copy `src` to `dst`, or into `dst` if that is a directory.
 *
 * @returns  Verbose messages (empty unless `opts.verbose`).
 * @throws   On any refusal or filesystem error.
 */
export function copyFile(
  fs: SafeFs,
  src: string,
  dst: string,
  opts: CopyOptions,
  run: CopyRun = startCopy(opts),
): string[] {
  const source = splitOperand(src);
  return using(fs.openDir(source.parent), (from) => {
    const follow = source.mustBeDir || source.name === "." || !(opts.recursive || opts.noDereference);
    const info = follow ? from.stat(source.name) : from.lstat(source.name);
    if (info === null) throw new Error(`cannot stat '${src}': No such file or directory`);
    if (source.mustBeDir && info.kind !== "dir") throw new Error(`'${src}' is not a directory`);
    if (info.kind === "dir" && !opts.recursive) {
      throw new Error(`-r not specified; omitting directory '${src}'`);
    }

    const target = splitOperand(dst);
    return using(fs.openDir(target.parent), (parent) => {
      const there = parent.stat(target.name);
      const into = !opts.noTargetDirectory && there?.kind === "dir";
      if (target.mustBeDir && there?.kind !== "dir" && info.kind !== "dir") {
        throw new Error(`'${dst}' is not a directory`);
      }
      const use = (to: Dir, toName: string, toLabel: string): string[] => {
        if (info.kind === "dir") refuseOverlap(from, source.name, to, toName, src, toLabel);
        copyEntry(run, { from, fromName: source.name, to, toName, label: src, toLabel, follow });
        return opts.verbose ? [`'${src}' -> '${toLabel}'`] : [];
      };
      if (!into) return use(parent, target.name, dst);

      // "src/." copies the contents; "src/.." has no last segment to keep.
      if (source.name === "." && /(^|\/)\.\.\/*$/.test(src)) {
        throw new Error(`refusing to copy '${src}': its name would leave '${dst}'`);
      }
      return using(parent.pin(target.name, true), (held) =>
        using(held.openDir(), (to) =>
          use(to, source.name, source.name === "." ? dst : `${dst.replace(/\/+$/, "")}/${source.name}`),
        ),
      );
    });
  });
}

/**
 * Before writing anything: the destination must not lie inside the source, nor
 * the source inside the destination.
 */
function refuseOverlap(
  from: Dir,
  fromName: string,
  to: Dir,
  toName: string,
  label: string,
  toLabel: string,
): void {
  using(from.pin(fromName, true), (held) =>
    using(held.openDir(), (sourceDir) => {
      const source = sourceDir.info();
      const existing = toName === "." ? to.info() : to.lstat(toName);
      if (existing !== null && existing.dev === source.dev && existing.ino === source.ino) {
        throw new Error(`'${label}' and '${toLabel}' are the same file`);
      }
      if (isWithin(to, source)) {
        throw new Error(`cannot copy a directory, '${label}', into itself, '${toLabel}'`);
      }
      if (existing?.kind === "dir" && isWithin(sourceDir, existing)) {
        throw new Error(`'${label}' and '${toLabel}' overlap`);
      }
    }),
  );
}

/**
 * Copy several sources into a directory: `cp a b dir/`. Stops at the first
 * error; `main` calls `copyFile` itself so that it can carry on.
 */
export function copyMultiple(
  fs: SafeFs,
  sources: string[],
  targetDir: string,
  opts: CopyOptions,
): string[] {
  requireDirectory(fs, targetDir);
  const run = startCopy(opts);
  return sources.flatMap((src) => copyFile(fs, src, targetDir, opts, run));
}

/** Fail unless `dir` names a directory (a link to one will do). */
export function requireDirectory(fs: SafeFs, dir: string): void {
  try {
    fs.openDir(dir).close();
  } catch {
    throw new Error(`target '${dir}' is not a directory`);
  }
}

/** Flags accepted by the spec file that this tool does not implement. */
const UNSUPPORTED = {
  archive: "-a",
  interactive: "-i",
  link: "-l",
  symbolic_link: "-s",
  preserve: "--preserve",
  no_preserve: "--no-preserve",
};

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then copy files.
// ---------------------------------------------------------------------------

function main(): void {
  // --- Step 1: Parse arguments -------------------------------------------

  let result;

  try {
    const parser = new Parser(SPEC_FILE, process.argv);
    result = parser.parse();
  } catch (err: unknown) {
    if (err && typeof err === "object" && "errors" in err) {
      const errors = (err as { errors: Array<{ message: string }> }).errors;
      for (const error of errors) {
        process.stderr.write(`cp: ${error.message}\n`);
      }
      process.exit(1);
    }
    throw err;
  }

  // --- Step 2: Dispatch on result type -----------------------------------

  if ("text" in result) {
    process.stdout.write(result.text + "\n");
    process.exit(0);
  }

  if ("version" in result && !("flags" in result)) {
    process.stdout.write(result.version + "\n");
    process.exit(0);
  }

  // --- Step 3: Refuse what we do not do, before touching anything ---------

  const flags = flagValues(result);
  const args = [...(operands(result).sources as string[])];
  const given = givenFlags(result);
  const refused =
    unsupportedOption(given, UNSUPPORTED) ??
    (flags.recursive && flags.dereference ? "-L with -R is not supported (see #23066)" : null);
  if (refused !== null) {
    process.stderr.write(`cp: ${refused}\n`);
    process.exit(2);
  }

  const opts: CopyOptions = {
    force: flags.force || false,
    noClobber: flags.no_clobber || false,
    recursive: flags.recursive || false,
    verbose: flags.verbose || false,
    update: flags.update || false,
    noDereference: flags.no_dereference || false,
    noTargetDirectory: flags.no_target_directory || false,
    umask: process.umask(),
  };

  // --- Step 4: Copy files ------------------------------------------------
  // With -t the directory is named by the flag; otherwise it is last.

  const directory: string | undefined = flags.target_directory || undefined;
  const destination = directory ?? args.pop()!;
  if (args.length === 0) {
    process.stderr.write("cp: missing destination file operand\n");
    process.exit(1);
  }

  let fs: SafeFs;
  try {
    fs = createNodeFs(process.platform);
    if (directory !== undefined || args.length > 1) requireDirectory(fs, destination);
    if (opts.noTargetDirectory && args.length > 1) throw new Error(`extra operand '${args[1]}'`);
  } catch (err: unknown) {
    process.stderr.write(`cp: ${(err as Error).message}\n`);
    process.exit(1);
  }

  // One failing source does not stop the others, as with GNU cp.
  const run = startCopy(opts);
  for (const src of args) {
    try {
      for (const msg of copyFile(fs, src, destination, opts, run)) {
        process.stdout.write(msg + "\n");
      }
    } catch (err: unknown) {
      process.stderr.write(`cp: ${(err as Error).message}\n`);
      process.exitCode = 1;
    }
  }
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

if (!process.env.VITEST) {
  main();
}
