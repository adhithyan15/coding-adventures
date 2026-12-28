/**
 * node-io -- plugging a tool into the real process. The boundary: the only
 * module, besides `node-safe-fs.ts`, through which the file-changing tools
 * reach the host.
 *
 * @module node-io
 */

import { randomBytes } from "node:crypto";
import {
  accessSync,
  closeSync,
  constants,
  existsSync,
  fchmodSync,
  fchownSync,
  fstatSync,
  fsyncSync,
  lstatSync,
  openSync,
  readFileSync,
  readlinkSync,
  readSync,
  realpathSync,
  renameSync,
  statSync,
  type Stats,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { createNodeFs } from "./node-safe-fs.js";
import type { SortFiles } from "./sort.js";
import type { SplitIo } from "./split.js";
import type { Exit, OpenFs, ToolHost } from "./tool-io.js";

/** The parts of `process` a tool is connected to. */
export interface Process {
  argv: string[];
  platform: string;
  exitCode?: number | string | null;
  stdout: { write(text: string): unknown };
  stderr: { write(text: string): unknown };
  umask(): number;
}

/** The two calls that reach standard input. */
export interface Stdin {
  stat(): { dev: bigint; ino: bigint; size: bigint; isFile(): boolean };
  read(buffer: Uint8Array): number;
}

const realStdin: Stdin = {
  stat: () => fstatSync(0, { bigint: true }),
  read: (buffer) => readSync(0, buffer),
};

export function createNodeIo(host: Process, stdin: Stdin = realStdin): SplitIo {
  return Object.freeze({
    stdout: (text: string) => void host.stdout.write(text),
    stderr: (text: string) => void host.stderr.write(text),
    umask: () => host.umask(),
    stdin: () => {
      // Described by its descriptor, so that `split < xaa` still knows that
      // xaa is its input.
      const stat = stdin.stat();
      return {
        info: stat,
        size: stat.isFile() ? Number(stat.size) : null,
        read(buffer: Uint8Array): number {
          for (;;) {
            try {
              return stdin.read(buffer);
            } catch (err) {
              // A pipe left non-blocking by the parent has nothing *yet*.
              if ((err as NodeJS.ErrnoException).code !== "EAGAIN") throw err;
              Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 10);
            }
          }
        },
        close: () => {},
      };
    },
  });
}

/** The host calls behind `sort`'s files. A test hands in ones that fail. */
export interface SortOps {
  readFileSync(path: string): Buffer;
  lstatSync(path: string): Stats;
  statSync(path: string): Stats;
  fstatSync(fd: number): Stats;
  readlinkSync(path: string): string;
  realpathSync(path: string): string;
  accessSync(path: string, mode: number): void;
  openSync(path: string, flags: "wx", mode: number): number;
  writeFileSync(file: number | string, data: Uint8Array): void;
  fchownSync(fd: number, uid: number, gid: number): void;
  fchmodSync(fd: number, mode: number): void;
  fsyncSync(fd: number): void;
  closeSync(fd: number): void;
  renameSync(from: string, to: string): void;
  unlinkSync(path: string): void;
  /** Something nobody can guess, for the temporary file's name. */
  randomName(): string;
}

export const nodeSortOps: SortOps = Object.freeze({
  readFileSync: (file: string) => readFileSync(file),
  lstatSync: (file: string) => lstatSync(file),
  statSync: (file: string) => statSync(file),
  fstatSync: (fd: number) => fstatSync(fd),
  readlinkSync: (file: string) => readlinkSync(file, "utf-8"),
  realpathSync: (file: string) => realpathSync(file),
  accessSync,
  openSync,
  writeFileSync,
  fchownSync,
  fchmodSync,
  fsyncSync,
  closeSync,
  renameSync,
  unlinkSync,
  randomName: () => randomBytes(12).toString("hex"),
});

/**
 * The file that writing to `name` would change, or null if it must be written
 * where it is. Symbolic links are followed, so that a link stays a link:
 *
 *     link -> data       rename over `data`
 *     link -> nothing    create `nothing`
 *     /dev/stdout        leads into /proc: an open descriptor, not a name
 *     /dev/null, a FIFO  not a regular file: replacing it would destroy it
 */
function replaceable(ops: SortOps, name: string): string | null {
  let current = name;
  // Linux gives up after 40 links too.
  for (let hops = 0; hops <= 40; hops++) {
    if (current === "" || current.endsWith("/")) return null;
    const dir = ops.realpathSync(path.dirname(current));
    if (dir === "/proc" || dir.startsWith("/proc/")) return null;
    const real = path.join(dir, path.basename(current));
    let stats: Stats;
    try {
      stats = ops.lstatSync(real);
    } catch (err) {
      if ((err as NodeJS.ErrnoException).code === "ENOENT") return real;
      throw err;
    }
    if (!stats.isSymbolicLink()) return stats.isFile() ? real : null;
    current = path.resolve(dir, ops.readlinkSync(real));
  }
  throw new Error(`ELOOP: too many symbolic links encountered, open '${name}'`);
}

/**
 * Give the new file the old one's owner, group and mode, as far as we may.
 * Only root can give a file away. Where the owner or group cannot be kept, the
 * mode is narrowed: no set-id bits, and a different group gets no more than
 * everybody else had.
 */
function keepAttributes(ops: SortOps, fd: number, old: Stats): void {
  try {
    ops.fchownSync(fd, old.uid, old.gid);
  } catch {
    try {
      ops.fchownSync(fd, -1, old.gid);
    } catch {
      // Judged below, by what the file ended up with.
    }
  }
  const made = ops.fstatSync(fd);
  let mode = old.mode & 0o7777;
  if (made.uid !== old.uid || made.gid !== old.gid) mode &= ~0o6000;
  if (made.gid !== old.gid) mode = (mode & ~0o070) | ((mode & 0o007) << 3);
  // After the change of owner, which clears set-id bits.
  ops.fchmodSync(fd, mode);
}

/**
 * The real files behind `sort`: each input whole, and the `-o` output.
 *
 * The output is written to a new file beside the target and then renamed over
 * it. A rename within a directory is atomic, so a reader, or a full disk,
 * sees the old contents or the new, never part of either:
 *
 *     open .sort-RANDOM.tmp (wx)   fails if the name exists, even as a link
 *     write, owner, mode, fsync
 *     rename over the target       any failure above: remove the temporary
 *
 * What a rename cannot keep: other hard links go on naming the old contents,
 * and ACLs and extended attributes are not copied.
 */
export function createSortFiles(ops: SortOps = nodeSortOps): SortFiles {
  return Object.freeze({
    read: (file: string) => ops.readFileSync(file),
    replaceAtomically(file: string, data: Uint8Array): void {
      const target = replaceable(ops, file);
      if (target === null) return ops.writeFileSync(file, data);

      let old: Stats | null = null;
      try {
        old = ops.statSync(target);
      } catch (err) {
        if ((err as NodeJS.ErrnoException).code !== "ENOENT") throw err;
      }
      // A rename needs only the directory. Writing in place would have needed
      // the file too, and `chmod a-w FILE` must go on protecting it.
      if (old) ops.accessSync(target, constants.W_OK);

      const temporary = path.join(path.dirname(target), `.sort-${ops.randomName()}.tmp`);
      // Private until it has the old mode; a new file gets 0666 less umask.
      // If this throws, the name is not ours, and nothing is removed.
      let fd: number | null = ops.openSync(temporary, "wx", old ? 0o600 : 0o666);
      try {
        ops.writeFileSync(fd, data);
        if (old) keepAttributes(ops, fd, old);
        ops.fsyncSync(fd);
        const open = fd;
        fd = null;
        ops.closeSync(open);
        ops.renameSync(temporary, target);
      } catch (err) {
        // The first failure is the one to report.
        try {
          if (fd !== null) ops.closeSync(fd);
        } catch {}
        try {
          ops.unlinkSync(temporary);
        } catch {}
        throw err;
      }
    },
  });
}

export const nodeSortFiles: SortFiles = createSortFiles();

/**
 * Is the module at `moduleUrl` the program being run? Asked of the command
 * line, never of the environment: a stray variable must not turn a tool into
 * one that does nothing and reports success.
 *
 * A loader such as tsx runs a file under names that are not its own, and
 * `argv[1]` keeps the name that was typed. Missing one of them is the
 * dangerous direction: the tool loads, skips `main` and exits 0.
 *
 * | Typed             | On disk                | Runs    |
 * |-------------------|------------------------|---------|
 * | `tsx cp.ts`       | `cp.ts`                | `cp.ts` |
 * | `tsx cp`          | `cp.ts`                | `cp.ts` |
 * | `tsx cp.js`       | `cp.ts` only           | `cp.ts` |
 * | `tsx cp.js`       | `cp.ts` and `cp.js`    | `cp.js` |
 * | `tsx cp.jsx`      | `cp.ts` only           | `cp.ts` |
 * | `tsx cp.jsx`      | `cp.ts` and `cp.jsx`   | `cp.jsx`|
 *
 * The "both on disk" rows are why `.js` and `.jsx` stand for `.ts` only when
 * there is no file of that name: a real one is a different program, even if it
 * imports `cp.ts`.
 *
 * The extensionless row is not so careful. With a real `cp.js` beside `cp.ts`,
 * `tsx cp` runs `cp.js`, but the `.ts` candidate still matches, so a `cp.ts`
 * that `cp.js` imports takes itself for the program too. No tool here has
 * such a `.js` file.
 * Every candidate is compared by real path, so links resolve as usual.
 */
export function isEntry(moduleUrl: string, script: string | undefined): boolean {
  if (script === undefined) return false;
  const module = realpathSync(fileURLToPath(moduleUrl));
  const candidates = [script, `${script}.ts`, `${script}.js`];
  if (/\.jsx?$/.test(script) && !existsSync(script)) {
    candidates.push(script.replace(/\.jsx?$/, ".ts"));
  }
  return candidates.some((candidate) => {
    try {
      return realpathSync(candidate) === module;
    } catch {
      return false;
    }
  });
}

/**
 * Run a tool on this process, if it is the program rather than an import.
 *
 * The status is left in `exitCode`, not passed to `process.exit`, which could
 * cut off output still on its way down a pipe.
 */
export function runAsProgram(
  moduleUrl: string,
  run: (argv: string[], io: SplitIo, openFs: OpenFs, exit: Exit) => void,
  host: Process = process,
): void {
  if (!isEntry(moduleUrl, host.argv[1])) return;
  run(
    host.argv,
    createNodeIo(host),
    () => createNodeFs(host.platform),
    (status) => {
      host.exitCode = status;
    },
  );
}

/** The parts of `process` that become a `ToolHost`. */
export type HostProcess = Omit<ToolHost, "readStdin" | "readDevStdin" | "after" | "every">;

/**
 * A `ToolHost` over a process. The streams are getters because merely asking
 * Node for `process.stdin` changes how descriptor 0 behaves.
 */
export function createToolHost(
  host: HostProcess,
  read: (path: 0 | "/dev/stdin") => Buffer = (path) => readFileSync(path),
): ToolHost {
  return Object.freeze({
    get argv() { return host.argv; },
    get platform() { return host.platform; },
    get env() { return host.env; },
    get stdout() { return host.stdout; },
    get stderr() { return host.stderr; },
    get stdin() { return host.stdin; },
    get exitCode() { return host.exitCode; },
    set exitCode(status) { host.exitCode = status; },
    cwd: () => host.cwd(),
    readStdin: () => read(0),
    readDevStdin: () => read("/dev/stdin"),
    getgroups: host.getgroups && (() => host.getgroups!()),
    on: (event: "SIGINT", listener: () => void) => host.on(event, listener),
    exit: (status?: number) => host.exit(status),
    after: (ms: number, then: () => void) => void setTimeout(then, ms),
    every: (ms: number, tick: () => void) => void setInterval(tick, ms),
  });
}

/**
 * The guard of every tool that is run with a `ToolHost`: call `run` if the
 * module is the program, and do nothing if it was imported.
 */
export function runAsTool(
  moduleUrl: string,
  run: (host: ToolHost) => unknown,
  host: HostProcess = process,
): void {
  if (!isEntry(moduleUrl, host.argv[1])) return;
  run(createToolHost(host));
}
