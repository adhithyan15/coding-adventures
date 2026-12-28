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
 * For specific paths, we can also use `fs.statfsSync()` (Node 18.15+)
 * to get file system statistics without shelling out.
 *
 * @module df
 */

import * as path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

// ---------------------------------------------------------------------------
// Import CLI Builder.
// ---------------------------------------------------------------------------

import { Parser, operands } from "./unix-parser.js";
import { runAsTool } from "./node-io.js";
import { printable, type ToolHost } from "./tool-io.js";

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

/**
 * Run the system `df` command and parse its output.
 *
 * We use `df -Pk` for POSIX-compatible output with 1K-blocks. The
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
 * @returns Array of FsInfo objects.
 */
export function getFilesystemInfo(
  paths?: string[],
  humanReadable: boolean = false,
  si: boolean = false,
  showType: boolean = false,
  onFailure: (message: string) => void = () => {}
): FsInfo[] {
  // The system's df is started directly, with no shell, so a path is only ever
  // a path: quoting one into a command string let `$(...)` in a file name run.
  // -P: POSIX output format (single-line per filesystem).
  // -k: 1K-blocks.
  // --: everything after it is a path, even if it begins with a dash.
  // -T: add a Type column after the device name.
  //
  // Its standard error is collected, not inherited, so that it reaches the
  // caller's terminal through `onFailure` like every other message here.
  let output: string;
  try {
    output = execFileSync(
      "df",
      [showType ? "-PkT" : "-Pk", "--", ...(paths ?? [])],
      { encoding: "utf-8", stdio: ["ignore", "pipe", "pipe"] }
    );
  } catch (err: unknown) {
    const failed = err as Error & {
      code?: string;
      stdout?: string;
      stderr?: string;
    };
    // No df at all is worth saying.
    if (failed.code === "ENOENT") {
      throw new Error("df: command not found");
    }
    // One missing path among several makes df exit 1 after listing the
    // others, so keep what it printed and report what it could not do.
    onFailure(failed.stderr?.trim() || failed.message);
    output = failed.stdout ?? "";
  }

  const lines = output.trim().split("\n");
  if (lines.length < 2) return [];

  const results: FsInfo[] = [];

  // Skip header line (line 0).
  for (let i = 1; i < lines.length; i++) {
    const parts = lines[i].split(/\s+/);
    // With -T the second field is the type; take it out, and the rest of the
    // row has the same shape either way.
    const fsType = showType ? parts.splice(1, 1)[0] : undefined;
    if (parts.length < 6) continue;

    // The mount point may contain spaces, so rejoin everything after
    // the 5th field.
    const filesystem = parts[0];
    const sizeBlocks = parseInt(parts[1], 10);
    const usedBlocks = parseInt(parts[2], 10);
    const availBlocks = parseInt(parts[3], 10);
    const usePercent = parts[4];
    const mountedOn = parts.slice(5).join(" ");

    const info: FsInfo = {
      filesystem,
      size: humanReadable ? formatSize(sizeBlocks, si) : String(sizeBlocks),
      used: humanReadable ? formatSize(usedBlocks, si) : String(usedBlocks),
      available: humanReadable
        ? formatSize(availBlocks, si)
        : String(availBlocks),
      usePercent,
      mountedOn,
      ...(fsType === undefined ? {} : { fsType }),
    };

    results.push(info);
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
 * @returns Formatted table string (with trailing newlines).
 */
export function formatDfTable(
  infos: FsInfo[],
  humanReadable: boolean = false
): string {
  if (infos.length === 0) return "";

  // Headers. `Type` sits second, as in GNU df, and only with -T.
  const showType = infos.some((info) => info.fsType !== undefined);
  const withType = (first: string, type: string, rest: string[]): string[] =>
    showType ? [first, type, ...rest] : [first, ...rest];

  const sizeHeader = humanReadable ? "Size" : "1K-blocks";
  const rows = [
    withType("Filesystem", "Type", [
      sizeHeader,
      "Used",
      humanReadable ? "Avail" : "Available",
      "Use%",
      "Mounted on",
    ]),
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

export function run(host: ToolHost): void {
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

  const flags = (result as { flags: Record<string, unknown> }).flags;
  const args = operands(result);

  const humanReadable = !!flags["human_readable"];
  const si = !!flags["si"];
  const showType = !!flags["print_type"];

  // -T is how GNU and BusyBox df print the type. Elsewhere it means something
  // else or nothing (macOS takes it as a filter with an argument), so it is
  // refused: an ignored option would look like an answer.
  if (showType && host.platform !== "linux") {
    host.stderr.write(`df: option -T is not supported on ${host.platform}\n`);
    host.exit(1);
  }

  let files = args["files"] as string[] | string | undefined;
  if (typeof files === "string") {
    files = [files];
  }

  let infos: FsInfo[];
  try {
    infos = getFilesystemInfo(
      files as string[] | undefined,
      humanReadable,
      si,
      showType,
      (message) => {
        // A file name is part of the message and may hold control characters.
        for (const line of message.split("\n")) {
          host.stderr.write(`${printable(line)}\n`);
        }
        host.exitCode = 1;
      }
    );
  } catch (err: unknown) {
    host.stderr.write(`df: ${(err as Error).message}\n`);
    host.exit(1);
  }

  host.stdout.write(formatDfTable(infos, humanReadable || si));
}

// ---------------------------------------------------------------------------
// Run the program.
// ---------------------------------------------------------------------------

// Run only when this file is the program: decided by the command line, never
// by the environment (see `isEntry`). An import does nothing.
runAsTool(import.meta.url, run);
