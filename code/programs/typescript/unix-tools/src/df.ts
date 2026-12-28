/**
 * df -- report file system disk space usage.
 *
 * === What This Program Does ===
 *
 * This is a reimplementation of the GNU `df` utility in TypeScript. It
 * displays information about file system disk space usage, showing the
 * total size, used space, available space, and usage percentage for each
 * mounted file system.
 *
 * === Default Output ===
 *
 * With no arguments, df shows all mounted file systems:
 *
 *     Filesystem     1K-blocks      Used Available Use% Mounted on
 *     /dev/disk1s1   976490576 234567890 741922686  24% /
 *
 * === Human-Readable Mode (-h) ===
 *
 * With `-h`, sizes are shown with SI suffixes:
 *
 *     Filesystem     Size  Used Avail Use% Mounted on
 *     /dev/disk1s1   932G  224G  708G  24% /
 *
 * === Implementation ===
 *
 * Node.js doesn't have a native API for listing mounted file systems.
 * We shell out to the system `df` command and parse its output. This
 * approach works on all POSIX systems (Linux, macOS, FreeBSD).
 *
 * === Options ===
 *
 * An option is either honoured or refused; it is never dropped, because a
 * caller who gets rows back assumes the filter it typed was applied. Most are
 * the system df's own work, so they are handed to it, each as its own argv
 * element, and what it prints is laid out here:
 *
 * | Typed        | System df | Who formats the numbers and headings        |
 * |--------------|-----------|---------------------------------------------|
 * | (nothing)    | -P -k     | here: `1K-blocks ... Use%`                  |
 * | -P           | -P -k     | here: `1024-blocks ... Capacity`            |
 * | -h, -H       | -P -k     | here: `Size Used Avail Use%`                |
 * | -T           | -T        | as above, plus a Type column                |
 * | -a -l --total| the same  | as above                                    |
 * | -t X, -x X   | the same  | as above                                    |
 * | -i           | -i        | the system df (with -h or -H: passed along) |
 * | -B SIZE      | -B SIZE   | the system df                               |
 *
 * As in GNU df, the last of -B, -h and -H wins. All of these but -P mean
 * something else, or nothing, outside Linux, and are refused there.
 *
 * @module df
 */

import * as path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import {
  Parser,
  flagValues,
  givenFlags,
  lossyEnvironment,
  operands,
} from "./unix-parser.js";
import { runAsTool } from "./node-io.js";
import { printable, type ToolHost } from "./tool-io.js";
import { questionMarks } from "./quote.js";
import { findOnPath } from "./path-lookup.js";

// ---------------------------------------------------------------------------
// Locate the JSON spec file.
// ---------------------------------------------------------------------------

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const SPEC_FILE = path.resolve(__dirname, "..", "df.json");

// ---------------------------------------------------------------------------
// Types: File system information.
// ---------------------------------------------------------------------------

/**
 * Information about a single mounted file system.
 *
 * All sizes are in 1K-blocks unless human-readable mode is active.
 */
export interface FsInfo {
  /** Device name (e.g., "/dev/disk1s1"). */
  filesystem: string;
  /** Total size in 1K-blocks (or formatted string). */
  size: string;
  /** Used space in 1K-blocks (or formatted string). */
  used: string;
  /** Available space in 1K-blocks (or formatted string). */
  available: string;
  /** Usage percentage (e.g., "24%"). */
  usePercent: string;
  /** Mount point (e.g., "/"). */
  mountedOn: string;
  /** File system type (e.g., "apfs", "ext4"). */
  fsType?: string;
}

// ---------------------------------------------------------------------------
// Business Logic: Format bytes in human-readable form.
// ---------------------------------------------------------------------------

/**
 * Format a number of 1K-blocks into a human-readable string.
 *
 * Uses powers of 1024 (like df -h):
 *   < 1024K     => show as K
 *   < 1024M     => show as M
 *   < 1024G     => show as G
 *   >= 1024G    => show as T
 *
 * @param kBlocks - Size in 1K-blocks.
 * @param si      - If true, use powers of 1000 instead of 1024.
 * @returns A formatted string like "1.2G".
 */
export function formatSize(kBlocks: number, si: boolean = false): string {
  const base = si ? 1000 : 1024;
  const bytes = kBlocks * 1024;

  if (bytes < base) return kBlocks + "K";

  const units = ["K", "M", "G", "T", "P", "E"];
  let value = kBlocks;
  let unitIndex = 0;

  while (value >= base && unitIndex < units.length - 1) {
    value /= base;
    unitIndex++;
  }

  // Use one decimal place if the value is less than 10.
  if (value < 10) {
    return value.toFixed(1) + units[unitIndex];
  }
  return Math.round(value) + units[unitIndex];
}

// ---------------------------------------------------------------------------
// Business Logic: Parse system df output.
// ---------------------------------------------------------------------------

/** Run the system's df on these arguments and return what it printed. */
export type SystemDf = (args: string[]) => string;

/** The part of `execFileSync` that starting df needs. */
export type StartDf = (
  file: string,
  args: string[],
  options: { encoding: "utf-8"; stdio: ["ignore", "pipe", "pipe"] },
) => string;

// The system's df is started directly, with no shell, so a path is only ever a
// path: quoting one into a command string let `$(...)` in a file name run.
// Its standard error is collected, not inherited, so that it reaches the
// caller's terminal through `onFailure` like every other message here.
export const systemDfFrom =
  (start: StartDf, find: () => string | undefined): SystemDf =>
  (args) => {
    // Never the bare name: see `findOnPath`.
    const df = find();
    if (df === undefined) throw Object.assign(new Error("spawnSync df ENOENT"), { code: "ENOENT" });
    return start(df, args, { encoding: "utf-8", stdio: ["ignore", "pipe", "pipe"] });
  };

/** What to ask the system's df for, beyond the default listing. */
export interface DfRequest {
  /** `-P` was typed. */
  portability?: boolean;
  /** Arguments that change what is counted (`-i`, `-B SIZE`). */
  units?: string[];
  /** Arguments that choose the file systems (`-a`, `-t TYPE`, `--total`). */
  select?: string[];
  systemDf: SystemDf;
  /** Told the four column headings df printed over its numbers. */
  onHeadings?: (headings: string[]) => void;
}

// One row, anchored on the percentage column so that a name with spaces in it
// stays whole. A column df cannot fill is a dash. The numbers are kept as df
// wrote them: with -B or -h they carry suffixes such as `M` or `kB`.
//
//   filesystem  [type]  size  used  available  percent  mounted on
const ROW = /^(.*?\S)\s+(\S+)\s+(\S+)\s+(\S+)\s+(\d+%|-)\s+(.*)$/;
const TYPED_ROW = /^(.*?\S)\s+(\S+)\s+(\S+)\s+(\S+)\s+(\S+)\s+(\d+%|-)\s+(.*)$/;

/**
 * Run the system `df` command and parse its output.
 *
 * We use `df -P -k` for POSIX-compatible output with 1K-blocks. The
 * output format is:
 *
 *     Filesystem     1024-blocks      Used Available Capacity Mounted on
 *     /dev/disk1s1   976490576   234567890 741922686      24% /
 *
 * We skip the header line and parse each subsequent line.
 *
 * @param paths       - Optional paths to show info for.
 * @param humanReadable - Format sizes for humans.
 * @param si          - Use powers of 1000 instead of 1024.
 * @param showType    - Include file system type in output (`df -T`, which
 *                      is how Linux spells it; `run` refuses it elsewhere).
 * @param onFailure   - Told what the system's df complained about, when it
 *                      failed. It may still have listed some file systems.
 * @param request     - The df to run, which has no default here (`run` chooses
 *                      the system's), and the other options.
 * @returns Array of FsInfo objects.
 */
export function getFilesystemInfo(
  paths: string[] | undefined,
  humanReadable: boolean = false,
  si: boolean = false,
  showType: boolean = false,
  onFailure: (message: string) => void = () => {},
  request: DfRequest
): FsInfo[] {
  const { portability, units, select = [], systemDf } = request;

  // -P keeps one line to a file system. It is left out when df is asked to
  // count differently and the user did not type it, because it would also
  // change the heading (`1048576-blocks` for `1M-blocks`); GNU df does not
  // wrap long lines either way.
  // --: everything after it is a path, even if it begins with a dash.
  const args = [
    ...(portability || !units ? ["-P"] : []),
    ...(units ?? ["-k"]),
    ...(showType ? ["-T"] : []),
    ...select,
    "--",
    ...(paths ?? []),
  ];

  let output: string;
  try {
    output = systemDf(args);
  } catch (err: unknown) {
    const failed = err as Error & {
      code?: string;
      stdout?: string;
      stderr?: string;
    };
    // No df at all is worth saying. `run` puts "df: " in front.
    if (failed.code === "ENOENT") {
      throw new Error("command not found");
    }
    // One missing path among several makes df exit 1 after listing the
    // others, so keep what it printed and report what it could not do.
    onFailure(failed.stderr?.trim() || failed.message);
    output = failed.stdout ?? "";
  }

  const lines = output.trim().split("\n");
  if (lines.length < 2) return [];

  // The heading line: `Filesystem [Type] <4 headings> Mounted on`.
  const first = showType ? 2 : 1;
  request.onHeadings?.(lines[0].split(/\s+/).slice(first, first + 4));

  const results: FsInfo[] = [];

  for (const line of lines.slice(1)) {
    const match = (showType ? TYPED_ROW : ROW).exec(line);
    if (!match) {
      // A row left out without a word would read as a file system that is
      // not there.
      onFailure(`df: cannot read this line from df: ${line}`);
      continue;
    }
    const cells = match.slice(1);
    const filesystem = cells.shift()!;
    const fsType = showType ? cells.shift() : undefined;
    const [size, used, available, usePercent, mountedOn] = cells;
    const format = (value: string): string =>
      humanReadable && /^\d+$/.test(value) ? formatSize(Number(value), si) : value;

    results.push({
      filesystem,
      size: format(size),
      used: format(used),
      available: format(available),
      usePercent,
      mountedOn,
      ...(fsType === undefined ? {} : { fsType }),
    });
  }

  return results;
}

// ---------------------------------------------------------------------------
// Business Logic: Format df output as a table.
// ---------------------------------------------------------------------------

/**
 * Format an array of FsInfo objects as a table string.
 *
 * Each column is right-aligned (except Filesystem, Type and Mounted on,
 * which are left-aligned). Column widths are computed from the data. The
 * Type column appears when the rows carry a type.
 *
 * @param infos       - Array of file system info objects.
 * @param humanReadable - Whether sizes are human-readable.
 * @param headings    - The four headings over the numbers, if not the usual.
 * @returns Formatted table string (with trailing newlines).
 */
export function formatDfTable(
  infos: FsInfo[],
  humanReadable: boolean = false,
  headings: string[] = [
    humanReadable ? "Size" : "1K-blocks",
    "Used",
    humanReadable ? "Avail" : "Available",
    "Use%",
  ]
): string {
  if (infos.length === 0) return "";

  // Headers. `Type` sits second, as in GNU df, and only with -T.
  const showType = infos.some((info) => info.fsType !== undefined);
  const withType = (first: string, type: string, rest: string[]): string[] =>
    showType ? [first, type, ...rest] : [first, ...rest];

  const rows = [
    withType("Filesystem", "Type", [...headings, "Mounted on"]),
    ...infos.map((info) =>
      withType(info.filesystem, info.fsType ?? "", [
        info.size,
        info.used,
        info.available,
        info.usePercent,
        info.mountedOn,
      ])
    ),
  ];

  // A mount point is whatever someone named it. GNU df shows controls as `?`.
  for (const row of rows) row.forEach((cell, i) => (row[i] = questionMarks(cell)));

  // Compute column widths.
  const widths = rows[0].map((_, column) =>
    Math.max(...rows.map((row) => row[column].length))
  );

  // The names on the left are padded after, the numbers before; the last
  // column (the mount point) is left as it is.
  const textColumns = showType ? 2 : 1;
  const formatRow = (row: string[]): string =>
    row
      .map((cell, column) => {
        if (column === row.length - 1) return cell;
        return column < textColumns
          ? cell.padEnd(widths[column])
          : cell.padStart(widths[column]);
      })
      .join(" ");

  return rows.map(formatRow).join("\n") + "\n";
}

// ---------------------------------------------------------------------------
// Main: parse args via CLI Builder, then report disk space.
// ---------------------------------------------------------------------------

export function run(
  host: ToolHost,
  systemDf: SystemDf = systemDfFrom(execFileSync, () =>
    findOnPath("df", host.env, host.platform),
  ),
): void {
  let result;

  try {
    const parser = new Parser(SPEC_FILE, host.argv);
    result = parser.parse();
  } catch (err: unknown) {
    if (err && typeof err === "object" && "errors" in err) {
      const errors = (err as { errors: Array<{ message: string }> }).errors;
      for (const error of errors) {
        host.stderr.write(`df: ${error.message}\n`);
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

  const flags = flagValues(result);
  const args = operands(result);
  const given = givenFlags(result);
  const showType = !!flags["print_type"];
  const inodes = !!flags["inodes"];
  const portability = !!flags["portability"];

  // Only -P means here what it means elsewhere. -T and the rest are how GNU
  // (and mostly BusyBox) df spell these; macOS df takes some of the letters
  // for other things, so they are refused: an ignored or misread option would
  // look like an answer.
  if (host.platform !== "linux") {
    const linuxOnly: Array<[string, string]> = [
      ["print_type", "-T"],
      ["all", "-a"],
      ["inodes", "-i"],
      ["block_size", "-B"],
      ["local", "-l"],
      ["type", "-t"],
      ["exclude_type", "-x"],
      ["total", "--total"],
    ];
    const refused = linuxOnly.find(([id]) => given.has(id));
    if (refused) {
      host.stderr.write(`df: option ${refused[1]} is not supported on ${host.platform}\n`);
      host.exit(1);
    }
  }

  // The options that choose file systems go to df as they are. Each value is
  // its own argv element after its letter, so it cannot be read as an option.
  const select = [
    ...(flags["all"] ? ["-a"] : []),
    ...(flags["local"] ? ["-l"] : []),
    ...(flags["type"] as string[]).flatMap((type) => ["-t", type]),
    ...(flags["exclude_type"] as string[]).flatMap((type) => ["-x", type]),
    ...(flags["total"] ? ["--total"] : []),
  ];

  // -B, -h and -H each say how to write a size, and the last one typed wins.
  const lastSize = [...given]
    .filter((id) => ["block_size", "human_readable", "si"].includes(id))
    .pop();
  const blockSize = lastSize === "block_size" ? ["-B", flags["block_size"] as string] : [];
  const human = lastSize === "human_readable" ? "-h" : lastSize === "si" ? "-H" : null;

  // Inode counts and -B sizes are df's to format; 1K-blocks are formatted here.
  const units = inodes
    ? ["-i", ...(human ? [human] : blockSize)]
    : blockSize.length > 0
      ? blockSize
      : undefined;
  const scale = units === undefined && human !== null;

  let files = args["files"] as string[] | string | undefined;
  if (typeof files === "string") {
    files = [files];
  }

  // df is found on PATH and reads the environment, re-encoded (#24028).
  const refusal = lossyEnvironment(host.env);
  if (refusal !== null) {
    host.stderr.write(`df: ${refusal}\n`);
    host.exit(1);
  }

  let infos: FsInfo[];
  let headings: string[] | undefined;
  try {
    infos = getFilesystemInfo(
      files as string[] | undefined,
      scale,
      human === "-H",
      showType,
      (message) => {
        // A file name is part of the message and may hold control characters.
        for (const line of message.split("\n")) {
          host.stderr.write(`${printable(line)}\n`);
        }
        host.exitCode = 1;
      },
      {
        portability,
        units,
        select,
        systemDf,
        onHeadings: (printed) => {
          if (units) headings = printed;
        },
      }
    );
  } catch (err: unknown) {
    host.stderr.write(`df: ${(err as Error).message}\n`);
    host.exit(1);
  }

  // POSIX words the headings of -P differently.
  if (!headings && portability && !scale) {
    headings = ["1024-blocks", "Used", "Available", "Capacity"];
  }

  host.stdout.write(formatDfTable(infos, scale, headings));
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
