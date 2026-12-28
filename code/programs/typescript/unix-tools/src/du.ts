/**
 * du -- estimate file space usage.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `du` utility in TypeScript. It
 * estimates and reports the disk space used by files and directories.
 *
 * === How du Works ===
 *
 * By default, du recursively walks a directory tree and reports the
 * cumulative size of each directory:
 *
 *     $ du /tmp
 *     4       /tmp/subdir
 *     12      /tmp
 *
 * === Key Flags ===
 *
 * - `-s` (summarize): Only show a total for each argument.
 * - `-h` (human-readable): Print sizes with K, M, G suffixes.
 * - `-a` (all): Show sizes for individual files, not just directories.
 * - `-c` (total): Print a grand total at the end.
 * - `-d N` (max-depth): Limit output to N levels of depth.
 *
 * === Size Calculation ===
 *
 * du reports the actual disk usage, not the apparent file size. In this
 * implementation, we use `fs.statSync().size` (apparent size) since
 * Node.js doesn't expose block-level information portably. We convert
 * bytes to 1K-blocks (rounded up) to match traditional du output.
 *
 * @module du
 */

import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, isLossy, operands, refuseName } from "./unix-parser.js";
import { runAsTool } from "./node-io.js";
import { joinPath } from "./physical-path.js";
import type { ToolHost } from "./tool-io.js";
import { quoteaf, reason, onTerminal } from "./quote.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const SPEC_FILE = path.resolve(__dirname, "..", "du.json");

// ---------------------------------------------------------------------------
// Types: Options and result entries.
// ---------------------------------------------------------------------------

/**
 * Options controlling how du traverses and reports.
 */
export interface DuOptions {
  /** Show individual files, not just directories. */
  all: boolean;
  /** Format sizes as human-readable (K, M, G). */
  humanReadable: boolean;
  /** Use powers of 1000 instead of 1024. */
  si: boolean;
  /** Only show totals for each argument. */
  summarize: boolean;
  /** Show a grand total at the end. */
  total: boolean;
  /** Maximum depth to show (-1 for unlimited). */
  maxDepth: number;
  /** Follow symlinks. */
  dereference: boolean;
  /** Patterns to exclude. */
  exclude: string[];
  /** End lines with NUL instead of newline. */
  nullTerminated: boolean;
  /**
   * Told of each entry whose name did not decode, which is then left out
   * (#24028). Without it, such an entry is an error.
   */
  refuse?: (message: string) => void;
}

/**
 * A single entry in the du output.
 *
 * Each entry represents a file or directory with its cumulative size.
 */
export interface DuEntry {
  /** Size in bytes. */
  sizeBytes: number;
  /** Path to the file or directory. */
  path: string;
}

// ---------------------------------------------------------------------------
// Business Logic: Format size.
// ---------------------------------------------------------------------------

/**
 * Format a byte count for display.
 *
 * In default mode, du shows sizes in 1K-blocks (bytes / 1024, rounded up).
 * In human-readable mode, it uses K/M/G/T suffixes.
 *
 * @param bytes         - Size in bytes.
 * @param humanReadable - Whether to use human-readable format.
 * @param si            - Whether to use powers of 1000.
 * @returns Formatted size string.
 */
export function formatDuSize(
  bytes: number,
  humanReadable: boolean,
  si: boolean
): string {
  if (!humanReadable) {
    // Show in 1K-blocks (rounded up).
    return String(Math.ceil(bytes / 1024));
  }

  const base = si ? 1000 : 1024;
  const units = ["B", "K", "M", "G", "T", "P"];

  if (bytes < base) return bytes + "B";

  let value = bytes;
  let unitIndex = 0;

  while (value >= base && unitIndex < units.length - 1) {
    value /= base;
    unitIndex++;
  }

  if (value < 10) {
    return value.toFixed(1) + units[unitIndex];
  }
  return Math.round(value) + units[unitIndex];
}

// ---------------------------------------------------------------------------
// Business Logic: Check if a path matches an exclude pattern.
// ---------------------------------------------------------------------------

/**
 * Check if a filename matches any of the exclude patterns.
 *
 * We do a simple substring/glob match. For simplicity, we support
 * basic patterns: exact match and prefix/suffix wildcards.
 *
 * @param name     - The file or directory name (not full path).
 * @param patterns - Array of exclude patterns.
 * @returns True if the name should be excluded.
 */
export function shouldExclude(name: string, patterns: string[]): boolean {
  for (const pattern of patterns) {
    // Simple glob: if pattern starts/ends with *, do substring match.
    if (pattern.startsWith("*") && pattern.endsWith("*")) {
      if (name.includes(pattern.slice(1, -1))) return true;
    } else if (pattern.startsWith("*")) {
      if (name.endsWith(pattern.slice(1))) return true;
    } else if (pattern.endsWith("*")) {
      if (name.startsWith(pattern.slice(0, -1))) return true;
    } else {
      if (name === pattern) return true;
    }
  }
  return false;
}

// ---------------------------------------------------------------------------
// Business Logic: Calculate disk usage recursively.
// ---------------------------------------------------------------------------

/**
 * Calculate disk usage for a path, recursively traversing directories.
 *
 * This function walks the file tree depth-first. For each directory, it
 * sums the sizes of all contained files and subdirectories. The results
 * are collected into the `entries` array.
 *
 * === Walk Algorithm ===
 *
 * 1. If the path is a file, return its size.
 * 2. If the path is a directory:
 *    a. Recursively process each child.
 *    b. Sum all child sizes to get the directory's total.
 *    c. Add the directory entry (if not suppressed by depth/summarize).
 *
 * @param dirPath  - Path to measure.
 * @param opts     - Du options.
 * @param entries  - Output array to collect entries.
 * @param depth    - Current recursion depth (0 = argument itself).
 * @returns Total size in bytes of the path.
 */
export function diskUsage(
  dirPath: string,
  opts: DuOptions,
  entries: DuEntry[],
  depth: number = 0
): number {
  let stat: fs.Stats;
  try {
    stat = opts.dereference
      ? fs.statSync(dirPath)
      : fs.lstatSync(dirPath);
  } catch {
    return 0;
  }

  const name = path.basename(dirPath);

  // Check exclusion.
  if (shouldExclude(name, opts.exclude)) {
    return 0;
  }

  // If it's a file (not a directory), return its size.
  if (!stat.isDirectory()) {
    const size = stat.size;
    // A file named on the command line is always listed; one found on the
    // way only with -a, down to the depth asked for.
    if (depth === 0 || (opts.all && !opts.summarize && (opts.maxDepth < 0 || depth <= opts.maxDepth))) {
      entries.push({ sizeBytes: size, path: dirPath });
    }
    return size;
  }

  // It's a directory. Walk its contents.
  let totalSize = 0;

  let children: string[] = [];
  try {
    children = fs.readdirSync(dirPath);
  } catch {
    // Permission denied or other error -- skip silently.
  }

  for (const child of children) {
    // Joined as text: `path.join` would rewrite `l/..` (#24031).
    const childPath = joinPath(dirPath, child);
    // Measuring it would measure its look-alike (#24028).
    if (isLossy(child)) {
      refuseName(opts.refuse, childPath);
      continue;
    }
    totalSize += diskUsage(childPath, opts, entries, depth + 1);
  }

  // Add the directory's own size (metadata).
  totalSize += stat.size;

  // Report this directory if appropriate.
  if (!opts.summarize || depth === 0) {
    if (opts.maxDepth < 0 || depth <= opts.maxDepth) {
      entries.push({ sizeBytes: totalSize, path: dirPath });
    }
  }

  return totalSize;
}

/** Why the operand `file` cannot be measured, or null if it can. */
function cannotReach(file: string, dereference: boolean): string | null {
  if (file === "") return "invalid zero-length file name";
  try {
    if (dereference) fs.statSync(file);
    else fs.lstatSync(file);
    return null;
  } catch (err: unknown) {
    return `cannot access ${quoteaf(file)}: ${reason(err)}`;
  }
}

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then estimate disk usage.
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
        host.stderr.write(`du: ${error.message}\n`);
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

  const flags = (result as { flags: Record<string, unknown> }).flags;
  const args = operands(result);

  const opts: DuOptions = {
    all: !!flags["all"],
    humanReadable: !!flags["human_readable"],
    si: !!flags["si"],
    summarize: !!flags["summarize"],
    total: !!flags["total"],
    // An option that was not given arrives as `null`, not `undefined`.
    maxDepth: (flags["max_depth"] as number | null) ?? -1,
    dereference: !!flags["dereference"],
    exclude: ((flags["exclude"] as string[]) ?? []),
    nullTerminated: !!flags["null"],
    refuse: (message) => {
      host.stderr.write(`du: ${message}\n`);
      host.exitCode = 1;
    },
  };

  // -s is --max-depth=0. GNU refuses it beside -a or another depth.
  if (opts.summarize) {
    const depth = flags["max_depth"] as number | null;
    const usage = (message: string): never => {
      host.stderr.write(`du: ${message}\nTry 'du --help' for more information.\n`);
      return host.exit(1);
    };
    if (opts.all) usage("cannot both summarize and show all entries");
    if (depth === 0) {
      host.stderr.write("du: warning: summarizing is the same as using --max-depth=0\n");
    } else if (depth !== null) {
      usage(`warning: summarizing conflicts with --max-depth=${depth}`);
    }
    opts.maxDepth = 0;
  }

  const lineEnd = opts.nullTerminated ? "\0" : "\n";

  let files = args["files"] as string[] | string | undefined;
  if (!files) {
    files = ["."];
  } else if (typeof files === "string") {
    files = [files];
  }

  let grandTotal = 0;

  for (const file of files) {
    // `diskUsage` passes over what it cannot reach, which is right for an
    // entry that vanished during the walk and wrong for one that was asked for.
    const trouble = cannotReach(file, opts.dereference);
    if (trouble !== null) {
      host.stderr.write(`du: ${trouble}\n`);
      host.exitCode = 1;
      continue;
    }
    const entries: DuEntry[] = [];
    const total = diskUsage(file, opts, entries, 0);
    grandTotal += total;

    for (const entry of entries) {
      const size = formatDuSize(entry.sizeBytes, opts.humanReadable, opts.si);
      const name = onTerminal(entry.path, host.stdout.isTTY);
      host.stdout.write(`${size}\t${name}${lineEnd}`);
    }
  }

  if (opts.total) {
    const size = formatDuSize(grandTotal, opts.humanReadable, opts.si);
    host.stdout.write(`${size}\ttotal${lineEnd}`);
  }
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
