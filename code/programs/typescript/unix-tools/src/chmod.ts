/**
 * chmod -- change file mode bits.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the POSIX `chmod` utility in TypeScript.
 * It changes the permission bits of files and directories.
 *
 * === How File Permissions Work ===
 *
 * Unix permissions are organized as three sets of three bits:
 *
 *     Owner    Group    Others
 *     r w x    r w x    r w x
 *     4 2 1    4 2 1    4 2 1
 *
 * Each set controls read (r=4), write (w=2), and execute (x=1)
 * permissions. The three values are combined into an octal number:
 *
 *     755 = rwxr-xr-x = owner can do everything, others can read+execute
 *     644 = rw-r--r-- = owner can read+write, others can only read
 *     700 = rwx------ = only the owner can access the file
 *
 * === Symbolic Mode Notation ===
 *
 * chmod supports two ways to specify permissions:
 *
 * **Octal mode** -- a 3 or 4 digit octal number:
 *
 *     chmod 755 myfile     =>  rwxr-xr-x
 *     chmod 0644 myfile    =>  rw-r--r--
 *
 * **Symbolic mode** -- human-readable permission changes:
 *
 *     chmod u+x myfile     =>  add execute for owner
 *     chmod go-w myfile    =>  remove write for group and others
 *     chmod a=r myfile     =>  set read-only for all
 *     chmod u+rwx,go+rx    =>  multiple changes separated by commas
 *
 * The symbolic format is: [ugoa][+-=][rwxXst]
 *
 *     Who:   u=owner, g=group, o=others, a=all
 *     Op:    +=add, -=remove, ==set exactly
 *     What:  r=read, w=write, x=execute, X=execute if directory or already executable,
 *            s=setuid/setgid, t=sticky bit
 *
 * === Safety ===
 *
 * A link named on the command line is followed, as GNU chmod does. A link
 * *found* while walking a tree is skipped: following it would change files
 * outside the tree the user named (CWE-59). Each file is pinned, inspected
 * and changed through one handle (`safe-fs.ts`), so it cannot be swapped for
 * a link in between (CWE-367).
 *
 * @module chmod
 */

import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { fileOperands, flagValues, givenFlags, operands, unsupportedOption } from "./unix-parser.js";
import { runAsProgram } from "./node-io.js";
import { type Exit, type OpenFs, type ToolIo, openOrRefuse, parseCommandLine, quoting } from "./tool-io.js";
import { type Pinned, type SafeFs, splitOperand, using } from "./safe-fs.js";
import { failure, quoteaf, quotef } from "./quote.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename_chmod = fileURLToPath(import.meta.url);
const __dirname_chmod = path.dirname(__filename_chmod);
const SPEC_FILE = path.resolve(__dirname_chmod, "..", "chmod.json");

// ---------------------------------------------------------------------------
// Types: Options that control chmod's behavior.
// ---------------------------------------------------------------------------

/**
 * Configuration options for chmod operations.
 *
 *     Flag   Option      Meaning
 *     ----   ------      -------
 *     -R     recursive   Change files and directories recursively
 *     -v     verbose     Print a diagnostic for every file processed
 *     -c     changes     Like verbose but only report actual changes
 *     -f     silent      Suppress most error messages
 */
export interface ChmodOptions {
  /** Change files and directories recursively (-R). */
  recursive: boolean;
  /** Print a diagnostic for every file processed (-v). */
  verbose: boolean;
  /** Like verbose, but only report when a change is made (-c). */
  changes: boolean;
  /** Suppress most error messages (-f). */
  silent: boolean;
  /** Bits a mode with no `ugoa` leaves alone, as in `chmod +w`. */
  umask?: number;
}

// ---------------------------------------------------------------------------
// Types: Parsed symbolic mode expression.
// ---------------------------------------------------------------------------

/**
 * A single symbolic mode clause like "u+rx" or "go-w".
 *
 * A symbolic mode string like "u+rx,go-w" is parsed into an array
 * of these clauses, each applied in sequence to the current mode.
 */
export interface SymbolicClause {
  /** Which permission sets to modify: 'u', 'g', 'o', or 'a'. */
  who: string[];
  /** The operation: '+' (add), '-' (remove), or '=' (set). */
  operator: "+" | "-" | "=";
  /** Which permission bits: 'r', 'w', 'x', 'X', 's', 't'; or 'u', 'g', 'o' to copy. */
  permissions: string[];
  /** Set instead of letters when the action is an octal number. */
  numeric?: number;
}

// ---------------------------------------------------------------------------
// Business Logic: Parse octal mode strings.
// ---------------------------------------------------------------------------

/**
 * Parse an octal mode string into a numeric file mode.
 *
 * Octal modes are 1-4 digits, after any number of leading zeros:
 *
 *     "755"  =>  0o755  (rwxr-xr-x)
 *     "0644" =>  0o644  (rw-r--r--)
 *     "7"    =>  0o7    (------rwx)
 *
 * @param modeStr  The octal mode string.
 * @returns        The numeric mode, or null if not a valid octal string.
 *
 * @example
 * ```ts
 * parseOctalMode("755");   // => 0o755
 * parseOctalMode("u+x");  // => null (not octal)
 * ```
 */
export function parseOctalMode(modeStr: string): number | null {
  // Digits 0-7 only, and no more than 07777 once leading zeros are dropped.
  if (!/^0*[0-7]{1,4}$/.test(modeStr)) {
    return null;
  }

  return parseInt(modeStr, 8);
}

// ---------------------------------------------------------------------------
// Business Logic: Parse symbolic mode strings.
// ---------------------------------------------------------------------------

/**
 * Parse a symbolic mode string into an array of clauses.
 *
 * The symbolic mode format is a comma-separated list of clauses:
 *
 *     "u+rx,go-w,o=r"
 *
 * Each clause has the format: [ugoa]*[+-=][rwxXst]*
 *
 * If no "who" is specified, 'a' (all) is implied:
 *
 *     "+x"   =>  same as "a+x"
 *     "=rw"  =>  same as "a=rw"
 *
 * @param modeStr  The symbolic mode string.
 * @returns        Array of parsed clauses.
 * @throws         If the mode string is invalid.
 *
 * @example
 * ```ts
 * parseSymbolicMode("u+rx");
 * // => [{ who: ["u"], operator: "+", permissions: ["r", "x"] }]
 *
 * parseSymbolicMode("u+rx,go-w");
 * // => [
 * //   { who: ["u"], operator: "+", permissions: ["r", "x"] },
 * //   { who: ["g", "o"], operator: "-", permissions: ["w"] },
 * // ]
 * ```
 */
export function parseSymbolicMode(modeStr: string): SymbolicClause[] {
  const invalid = (): Error => new Error(`chmod: invalid mode: ${quoteaf(modeStr)}`);

  return modeStr.split(",").flatMap((part): SymbolicClause[] => {
    // Who (optional), then one or more actions: "go-w+x", "g=u". An action
    // copies one of u, g, o, or lists permission letters. The last one may
    // instead be an operator with an octal number: "+111", "=755", "+x-022".
    const match = part.match(/^([ugoa]*)((?:[+\-=](?:[ugo]|[rwxXst]*))*?)([+\-=][0-7]+)?$/);
    if (!match || (match[2] === "" && match[3] === undefined)) throw invalid();
    const [, letters, actions, octal] = match;

    // Expand 'a', or no who at all, into ['u', 'g', 'o'].
    const who = letters === "" || letters.includes("a") ? ["u", "g", "o"] : [...new Set(letters)];

    const clauses = (actions.match(/[+\-=](?:[ugo]|[rwxXst]*)/g) ?? []).map(
      (action): SymbolicClause => ({
        who,
        operator: action[0] as SymbolicClause["operator"],
        permissions: [...action.slice(1)],
      }),
    );

    if (octal !== undefined) {
      // A number names every bit itself, so it takes no "who".
      const numeric = parseInt(octal.slice(1), 8);
      if (letters !== "" || numeric > 0o7777) throw invalid();
      const operator = octal[0] as SymbolicClause["operator"];
      clauses.push({ who, operator, permissions: [], numeric });
    }
    return clauses;
  });
}

// ---------------------------------------------------------------------------
// Business Logic: Apply symbolic mode to a file mode.
// ---------------------------------------------------------------------------

/**
 * Apply a single symbolic clause to a numeric file mode.
 *
 * This is where the bit manipulation happens. Each clause specifies
 * WHO gets WHAT permissions through WHICH operation.
 *
 * The permission bits are laid out in an octal mode like this:
 *
 *     Bit layout (12 bits total):
 *
 *     [setuid][setgid][sticky]  [owner r][owner w][owner x]  [group r][group w][group x]  [other r][other w][other x]
 *       2048    1024     512       256      128       64          32       16        8          4        2        1
 *       0o4000  0o2000  0o1000   0o400    0o200    0o100       0o040    0o020    0o010      0o004    0o002    0o001
 *
 * @param currentMode  The current numeric file mode.
 * @param clause       The symbolic clause to apply.
 * @param isDirectory  Whether the target is a directory (affects 'X').
 * @returns            The new numeric file mode.
 */
export function applySymbolicClause(
  currentMode: number,
  clause: SymbolicClause,
  isDirectory: boolean,
  umask = 0
): number {
  let mode = currentMode;

  if (clause.numeric !== undefined) {
    if (clause.operator === "+") return mode | clause.numeric;
    if (clause.operator === "-") return mode & ~clause.numeric;
    return clause.numeric; // "=" means exactly this, directory or not
  }

  // --- Step 1: Calculate the permission bits to modify -----------------
  // For each "who" target, calculate which bits to set/clear.

  for (const target of clause.who) {
    let bits = 0;

    // Map the permission characters to bit positions for this target.
    for (const perm of clause.permissions) {
      switch (perm) {
        case "u":
        case "g":
        case "o": {
          // Copy what another class has now into the target's place.
          const shift = { u: 6, g: 3, o: 0 } as const;
          const source = (currentMode >> shift[perm]) & 7;
          bits |= source << shift[target as keyof typeof shift];
          break;
        }

        case "r":
          if (target === "u") bits |= 0o400;
          else if (target === "g") bits |= 0o040;
          else if (target === "o") bits |= 0o004;
          break;

        case "w":
          if (target === "u") bits |= 0o200;
          else if (target === "g") bits |= 0o020;
          else if (target === "o") bits |= 0o002;
          break;

        case "x":
          if (target === "u") bits |= 0o100;
          else if (target === "g") bits |= 0o010;
          else if (target === "o") bits |= 0o001;
          break;

        case "X":
          // 'X' sets execute only if the file is a directory or
          // already has execute permission for some user.
          if (isDirectory || (currentMode & 0o111)) {
            if (target === "u") bits |= 0o100;
            else if (target === "g") bits |= 0o010;
            else if (target === "o") bits |= 0o001;
          }
          break;

        case "s":
          // setuid (for owner) or setgid (for group).
          if (target === "u") bits |= 0o4000;
          else if (target === "g") bits |= 0o2000;
          break;

        case "t":
          // The sticky bit belongs to "others": "u+t" and "g=t" do nothing
          // with it, while "o+t", "a+t" and "+t" set it.
          if (target === "o") bits |= 0o1000;
          break;
      }
    }

    // With no "who", the umask says which permissions may not be touched:
    // under umask 022, "+w" means "u+w", not world-writable.
    bits &= ~(umask & 0o777);

    // --- Step 2: Apply the operation -----------------------------------

    switch (clause.operator) {
      case "+":
        // Add the specified bits.
        mode |= bits;
        break;

      case "-":
        // Remove the specified bits.
        mode &= ~bits;
        break;

      case "=": {
        // Set exactly: clear the target's bits, then set new ones. A
        // directory's set-id bits are the exception: they decide who owns
        // what is created inside, so GNU keeps them unless "s" or "-s" names
        // them, and "u=rwx" says nothing about them.
        const owned = { u: 0o4700, g: 0o2070, o: 0o1007 }[target as "u" | "g" | "o"];
        mode &= ~(isDirectory ? owned & ~0o6000 : owned);
        mode |= bits;
        break;
      }
    }
  }

  return mode;
}

// ---------------------------------------------------------------------------
// Business Logic: Apply a complete mode specification.
// ---------------------------------------------------------------------------

/**
 * Calculate the new mode for a file given a mode specification string.
 *
 * This function handles both octal and symbolic modes. It's the
 * single entry point for mode calculation.
 *
 * @param modeStr      The mode specification (e.g., "755" or "u+rx,go-w").
 * @param currentMode  The file's current mode (needed for symbolic modes).
 * @param isDirectory  Whether the target is a directory.
 * @returns            The new numeric mode.
 * @throws             If the mode string is invalid.
 *
 * @example
 * ```ts
 * calculateMode("755", 0o644, false);      // => 0o755
 * calculateMode("u+x", 0o644, false);      // => 0o744
 * calculateMode("go-rwx", 0o755, false);   // => 0o700
 * ```
 */
export function calculateMode(
  modeStr: string,
  currentMode: number,
  isDirectory: boolean,
  umask = 0
): number {
  // Try octal first -- it's simpler.
  const octal = parseOctalMode(modeStr);
  if (octal !== null) {
    // GNU keeps a directory's set-id bits unless the mode spells them out,
    // which a fifth digit does: "755" keeps them, "00755" clears them.
    return isDirectory && modeStr.length < 5 ? octal | (currentMode & 0o6000) : octal;
  }

  // Parse as symbolic mode, all of it, before applying any.
  parseSymbolicMode(modeStr);

  // Apply each clause in sequence.
  let mode = currentMode;
  for (const part of modeStr.split(",")) {
    const implicit = /^[+\-=]/.test(part);
    for (const clause of parseSymbolicMode(part)) {
      mode = applySymbolicClause(mode, clause, isDirectory, implicit ? umask : 0);
    }
  }

  return mode;
}

// ---------------------------------------------------------------------------
// Business Logic: Apply chmod to a single file.
// ---------------------------------------------------------------------------

/**
 * Result of a chmod operation on a single file.
 */
export interface ChmodResult {
  /** The file path that was changed. */
  filePath: string;
  /** The old mode (before chmod). */
  oldMode: number;
  /** The new mode (after chmod). */
  newMode: number;
  /** What the mode would have given under an empty umask. */
  naiveMode: number;
  /** Whether the mode actually changed. */
  changed: boolean;
  /** Diagnostic message (for verbose/changes output). */
  message: string;
}

/**
 * Format a file mode as an octal string for display.
 *
 * @param mode  The numeric file mode.
 * @returns     A 4-digit octal string like "0755".
 */
export function formatMode(mode: number): string {
  return "0" + (mode & 0o7777).toString(8).padStart(3, "0");
}

/** Change the mode of one pinned object. */
function chmodPinned(
  pinned: Pinned,
  filePath: string,
  modeStr: string,
  opts: ChmodOptions
): ChmodResult {
  const info = pinned.info();
  const oldMode = info.mode;
  const newMode = calculateMode(modeStr, oldMode, info.kind === "dir", opts.umask ?? 0o022);
  const changed = oldMode !== newMode;
  if (changed) {
    pinned.chmod(newMode);
  }
  const message = `mode of ${quoteaf(filePath)} changed from ${formatMode(oldMode)} to ${formatMode(newMode)}`;
  const naiveMode = calculateMode(modeStr, oldMode, info.kind === "dir", 0);
  return { filePath, oldMode, newMode, naiveMode, changed, message };
}

/** Pin a command-line operand. Its own links are followed. */
function pinOperand(fs: SafeFs, filePath: string): Pinned {
  const { parent, name, mustBeDir } = splitOperand(filePath);
  const pinned = using(fs.openDir(parent), (dir) => dir.pin(name, true));
  if (mustBeDir && pinned.info().kind !== "dir") {
    pinned.close();
    throw new Error(`${quoteaf(filePath)} is not a directory`);
  }
  return pinned;
}

/**
 * Apply a mode change to a single file or directory.
 *
 * @throws  If the file doesn't exist or can't be modified.
 */
export function chmodFile(
  fs: SafeFs,
  filePath: string,
  modeStr: string,
  opts: ChmodOptions
): ChmodResult {
  return using(pinOperand(fs, filePath), (pinned) => chmodPinned(pinned, filePath, modeStr, opts));
}

// ---------------------------------------------------------------------------
// Business Logic: Recursive chmod.
// ---------------------------------------------------------------------------

/**
 * Apply a mode change to a tree, directory first, skipping every link found
 * inside it.
 *
 * @param onError  Told of each entry that fails. By default the first failure
 *                 is thrown, unless `opts.silent`.
 */
export function chmodRecursive(
  fs: SafeFs,
  dirPath: string,
  modeStr: string,
  opts: ChmodOptions,
  onError: (err: unknown) => void = (err) => {
    if (!opts.silent) throw err;
  }
): ChmodResult[] {
  const results: ChmodResult[] = [];

  const visit = (pinned: Pinned, label: string): void => {
    try {
      results.push(chmodPinned(pinned, label, modeStr, opts));
    } catch (err) {
      onError(err);
    }
    if (pinned.info().kind !== "dir") return;
    try {
      using(pinned.openDir(), (dir) => {
        for (const name of dir.list()) {
          try {
            using(dir.pin(name, false), (child) => {
              if (child.info().kind !== "symlink") visit(child, path.posix.join(label, name));
            });
          } catch (err) {
            onError(err);
          }
        }
      });
    } catch (err) {
      onError(err);
    }
  };

  using(pinOperand(fs, dirPath), (pinned) => visit(pinned, dirPath));
  return results;
}

// ---------------------------------------------------------------------------
// A mode that starts with "-".
// ---------------------------------------------------------------------------
//
// `chmod -x f` looks like an option to any option parser. GNU chmod takes it
// as the mode, and so do we: among the leading options, the first word that
// parses completely as a mode is lifted out and a plain placeholder put where
// the MODE operand goes.
//
//     chmod -v -x f   ->  chmod -v = f    with mode "-x"
//
// -R, -c, -f and -v are not modes, so they stay options; -r is a mode. Nothing
// after the first operand is touched, so a late "-x" is still refused.

export interface DashMode {
  argv: string[];
  /** The lifted mode, or null. */
  mode: string | null;
  /** A second dash mode, which is not accepted. */
  extra: string | null;
}

function isMode(word: string): boolean {
  if (parseOctalMode(word) !== null) return true;
  try {
    parseSymbolicMode(word);
    return true;
  } catch {
    return false;
  }
}

export function liftDashMode(argv: string[]): DashMode {
  // Where the arguments start, by the parser's own rule (see cli-builder).
  const first = argv[0] === "chmod" || argv[0]?.endsWith("/chmod") ? 1 : 2;
  const options: string[] = [];
  let mode: string | null = null;
  let extra: string | null = null;
  let next = first;
  for (; next < argv.length; next++) {
    const word = argv[next];
    if (word === "--" || word === "-" || !word.startsWith("-")) break;
    if (word.startsWith("--") || !isMode(word)) options.push(word);
    else if (mode === null) mode = word;
    else extra ??= word;
  }
  if (mode === null) return { argv, mode, extra };
  return { argv: [...argv.slice(0, first), ...options, "=", ...argv.slice(next)], mode, extra };
}

/** Permissions as `ls` shows them, for the report below. */
function symbolic(mode: number): string {
  return [..."rwxrwxrwx"].map((letter, i) => (mode & (0o400 >> i) ? letter : "-")).join("");
}

// ---------------------------------------------------------------------------
// The command line: parse, refuse what must be refused, then act.
// ---------------------------------------------------------------------------

/** The whole program, given everything it may touch (see `tool-io.ts`). */
export function run(commandLine: string[], terminal: ToolIo, openFs: OpenFs, exit: Exit): void {
  const { argv, mode: dashMode, extra } = liftDashMode(commandLine);
  const result = parseCommandLine("chmod", SPEC_FILE, argv, terminal, exit);
  if (result === null) return;
  const io = quoting(terminal);

  const refused = unsupportedOption(givenFlags(result), { reference: "--reference" });
  if (refused !== null) {
    io.stderr(`chmod: ${refused}\n`);
    return exit(2);
  }

  const flags = flagValues(result);
  const args = operands(result);

  if (extra !== null) {
    io.stderr(`chmod: ${quoteaf(extra)}: only one mode may start with '-'; write ${quoteaf(`${dashMode},${extra}`)}\n`);
    return exit(1);
  }
  const modeStr = dashMode ?? (args.mode as string);
  const { files, late } = fileOperands(
    result,
    argv,
    Array.isArray(args.files) ? args.files : [args.files as string],
  );
  if (late !== null) {
    io.stderr(
      `chmod: ${quoteaf(late)} follows an operand: put options first; only if a file is really named ${quoteaf(late)}, write './${late}'\n`,
    );
    return exit(1);
  }
  if (files.length === 0) {
    io.stderr("chmod: missing file operand\n");
    return exit(1);
  }

  const opts: ChmodOptions = {
    recursive: flags.recursive || false,
    verbose: flags.verbose || false,
    changes: flags.changes || false,
    silent: flags.silent || false,
    umask: io.umask(),
  };

  let exitCode = 0;
  const report = (err: unknown): void => {
    if (!opts.silent) io.stderr(`chmod: ${failure(err)}\n`);
    exitCode = 1;
  };
  try {
    // A bad mode is reported once, before anything is changed.
    calculateMode(modeStr, 0, false);
  } catch (err: unknown) {
    io.stderr(`chmod: ${(err as Error).message.replace(/^chmod: /, "")}\n`);
    return exit(1);
  }

  const fs = openOrRefuse("chmod", openFs, io, exit);
  if (fs === null) return;

  for (const filePath of files) {
    try {
      let results: ChmodResult[];

      if (opts.recursive) {
        results = chmodRecursive(fs, filePath, modeStr, opts, report);
      } else {
        results = [chmodFile(fs, filePath, modeStr, opts)];
      }

      for (const r of results) {
        // `chmod -w f` under umask 022 leaves group and others able to write.
        // GNU says so rather than let "-w" read as done.
        if (dashMode !== null && (r.newMode & ~r.naiveMode) !== 0) {
          io.stderr(
            `chmod: ${quotef(r.filePath)}: new permissions are ${symbolic(r.newMode)}, not ${symbolic(r.naiveMode)}\n`,
          );
          exitCode = 1;
        }
        if (opts.verbose) {
          io.stdout(r.message + "\n");
        } else if (opts.changes && r.changed) {
          io.stdout(r.message + "\n");
        }
      }
    } catch (err: unknown) {
      report(err);
    }
  }

  exit(exitCode);
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

runAsProgram(import.meta.url, run);
