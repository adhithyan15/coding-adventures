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
  linkSync,
  lstatSync,
  openSync,
  readFileSync,
  readSync,
  realpathSync,
  renameSync,
  statSync,
  symlinkSync,
  type Stats,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { createNodeFs } from "./node-safe-fs.js";
import type { LnOps } from "./ln.js";
import type { SortFiles } from "./sort.js";
import type { SplitIo } from "./split.js";
import type { Exit, FileIdentity, OpenFs, StdinAnswer, ToolHost, Want } from "./tool-io.js";
import { openInput, readInput, readStatus, type Limits, type Source } from "./input.js";
import { BROKEN_PIPE, descriptorWriter, writeErrorLine } from "./output.js";
import { failure, printable, printableLines } from "./quote.js";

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
    stderr: (text: string) => void host.stderr.write(printableLines(text)),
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

/** The host calls behind `ln`. */
export const nodeLnOps: LnOps = Object.freeze({
  statSync: (file: string) => statSync(file, { bigint: true }),
  lstatSync: (file: string) => lstatSync(file, { bigint: true }),
  linkSync,
  symlinkSync,
  renameSync,
  unlinkSync,
  randomName: () => randomBytes(12).toString("hex"),
});

/** The host calls behind `sort`'s files. A test hands in ones that fail. */
export interface SortOps {
  /** The whole input, or `TooLarge` past `max` (256 MiB if unsaid). */
  readFileSync(path: string, max?: number): Buffer;
  lstatSync(path: string): Stats;
  fstatSync(fd: number): Stats;
  accessSync(path: string, mode: number): void;
  openSync(path: string, flags: "wx" | number, mode: number): number;
  writeFileSync(file: number | string, data: Uint8Array): void;
  fchownSync(fd: number, uid: number, gid: number): void;
  fchmodSync(fd: number, mode: number): void;
  fsyncSync(fd: number): void;
  closeSync(fd: number): void;
  renameSync(from: string, to: string): void;
  unlinkSync(path: string): void;
  /** The effective user id, or null where there is none (Windows). */
  euid(): number | null;
  /** Something nobody can guess, for the temporary file's name. */
  randomName(): string;
}

export const nodeSortOps: SortOps = Object.freeze({
  readFileSync: (file: string, max?: number) => readInput(file, { max, limit: "all" }),
  lstatSync: (file: string) => lstatSync(file),
  fstatSync: (fd: number) => fstatSync(fd),
  accessSync,
  openSync,
  writeFileSync,
  fchownSync,
  fchmodSync,
  fsyncSync,
  closeSync,
  renameSync,
  unlinkSync,
  euid: () => process.geteuid?.() ?? null,
  randomName: () => randomBytes(12).toString("hex"),
});

/**
 * What `name` is right now, not following a final symbolic link; null if
 * there is nothing there. The name goes to the kernel exactly as given.
 *
 * `sort` never resolves links or `..` itself. Done as text, `l/../data` means
 * `data`; to the kernel, with `l` a link, it means a file somewhere else.
 */
function look(ops: SortOps, name: string): Stats | null {
  try {
    return ops.lstatSync(name);
  } catch (err) {
    if ((err as NodeJS.ErrnoException).code === "ENOENT") return null;
    throw err;
  }
}

/**
 * May `name` be replaced by renaming a new file over it? Only when that does
 * what writing to it would:
 *
 *     nothing there                  yes
 *     our own regular file, one name yes
 *     another user's file            no: the kernel must judge the write, as
 *                                    `fs.protected_regular` does in /tmp
 *     a symbolic link                no: the kernel must follow it, and apply
 *                                    `fs.protected_symlinks` as it does
 *     a file with other hard links   no: they would keep the old contents
 *     a device, a FIFO, a directory  no: it must not be swapped for a file
 *     it cannot be examined          no: let `open` say why
 */
const renamable = (stats: Stats | null, euid: number | null): boolean =>
  stats === null ||
  (stats.isFile() && stats.nlink === 1 && (euid === null || stats.uid === euid));

/**
 * Write to `name` where it is, as GNU `sort` does. The kernel resolves the
 * name, and checks permissions and protected links, in the one `open`.
 */
function writeInPlace(ops: SortOps, name: string, data: Uint8Array): void {
  const fd = ops.openSync(name, constants.O_WRONLY | constants.O_CREAT | constants.O_TRUNC, 0o666);
  try {
    ops.writeFileSync(fd, data);
  } finally {
    ops.closeSync(fd);
  }
}

/**
 * Give the new file the old one's owner, group and mode, as far as we may.
 * `old` must come from `lstat`, so it describes the file being replaced and
 * not whatever a link might lead to.
 *
 * Set-user-ID and set-group-ID are never copied: the contents are new, and
 * often someone else's. The owner is already us (see `renamable`), except
 * where there are no user ids; where the group cannot be kept, the new group
 * gets no more than everybody else had.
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
  let mode = old.mode & 0o1777;
  if (ops.fstatSync(fd).gid !== old.gid) mode = (mode & ~0o070) | ((mode & 0o007) << 3);
  ops.fchmodSync(fd, mode);
}

/** Is `now` still the thing that was examined as `before`? */
function unchanged(before: Stats | null, now: Stats | null, euid: number | null): boolean {
  if (before === null || now === null) return before === now;
  return renamable(now, euid) && now.dev === before.dev && now.ino === before.ino;
}

/**
 * The real files behind `sort`: each input whole, and the `-o` output.
 *
 * Where `renamable` allows, the output is written to a new file beside the
 * target and then renamed over it. A rename within a directory is atomic, so
 * a reader, or a full disk, sees the old contents or the new, never part of
 * either:
 *
 *     lstat the target
 *     open DIR/.sort-RANDOM.tmp (wx)  fails if the name exists, even as a link
 *     write, owner, mode, fsync
 *     lstat the target again          it must be what it was
 *     rename over the target          any failure above: remove the temporary
 *
 * Everything else is written in place (`writeInPlace`), without that promise.
 *
 * What a rename cannot keep: ACLs and extended attributes are not copied.
 * With an ACL, the group bits of the mode are its mask, so dropping it can give
 * the owning group more than it had; group-write is kept as the mode says.
 *
 * A signal that kills the process part way (SIGINT, SIGTERM) leaves the
 * temporary file behind. The target is still whole. A library must not take
 * over the process's signals to tidy that up.
 */
export function createSortFiles(ops: SortOps = nodeSortOps): SortFiles {
  return Object.freeze({
    read: (file: string, max?: number) => ops.readFileSync(file, max),
    replaceAtomically(file: string, data: Uint8Array): void {
      const euid = ops.euid();
      let old: Stats | null;
      try {
        old = look(ops, file);
      } catch {
        return writeInPlace(ops, file, data);
      }
      // A trailing slash names a directory; `open` will refuse it.
      if (!renamable(old, euid) || file.endsWith("/")) return writeInPlace(ops, file, data);
      // A rename needs only the directory. Writing in place would have needed
      // the file too, and `chmod a-w FILE` must go on protecting it.
      if (old) ops.accessSync(file, constants.W_OK);

      // Joined as text: `path.join` would rewrite any `..` in the directory.
      const temporary = `${path.dirname(file)}/.sort-${ops.randomName()}.tmp`;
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
        if (!unchanged(old, look(ops, file), euid)) {
          throw new Error("changed while it was being written; left as it is");
        }
        ops.renameSync(temporary, file);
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

/** `…/src/xargs.ts` is the tool `xargs`. */
const toolName = (moduleUrl: string): string =>
  path.basename(fileURLToPath(moduleUrl)).replace(/\.[jt]sx?$/, "");

/** What both guards need of the process. */
interface Guarded {
  stdout: object;
  stderr: { write(text: string): unknown };
  exitCode?: number | string | null;
}

type OnError = (event: "error", listener: (err: NodeJS.ErrnoException) => void) => unknown;

/**
 * A stream that fails later, after the write has returned, says so with an
 * `error` event. With no listener Node prints a stack; these answer as
 * `output.ts` does for a write that fails at once.
 */
function watchStreams(tool: string, host: Guarded): void {
  for (const stream of [host.stdout, host.stderr] as Array<{ on?: OnError }>) {
    let told = false;
    stream.on?.("error", (err) => {
      if (told) return;
      told = true;
      const line = writeErrorLine(tool, err);
      const code = line === null ? BROKEN_PIPE : 1;
      if (stream !== host.stdout) {
        // There is nowhere to say that standard error cannot be written, and
        // a status already chosen says more than this would.
        host.exitCode ||= code;
        return;
      }
      host.exitCode = code;
      if (line !== null) host.stderr.write(line);
    });
  }
}

/**
 * The last resort under both guards: nothing a tool throws is left to Node,
 * which would print a stack with the message in it as it is, control
 * characters, forged lines and all (#23067).
 *
 *     thrown                          reported as            status
 *     a system error with a path      "tool: PATH: why"      1
 *     an input past its cap           "tool: PATH: why"      2
 *     anything else                   "tool: message"        1
 *     what `passes` recognises        not caught: rethrown   untouched
 *
 * The report is ONE line. A tool never worded this message, so a newline in
 * it is more likely to be part of a name than meant.
 *
 * A `run` that returns a promise is watched in the same way.
 */
function guarded(
  moduleUrl: string,
  host: Guarded,
  run: () => unknown,
  passes: (thrown: unknown) => boolean = () => false,
): void {
  const tool = toolName(moduleUrl);
  const report = (thrown: unknown): void => {
    if (passes(thrown)) throw thrown;
    host.stderr.write(`${tool}: ${printable(failure(thrown))}\n`);
    host.exitCode = readStatus(thrown);
  };
  watchStreams(tool, host);
  try {
    const result = run();
    if (result instanceof Promise) void result.catch(report);
  } catch (thrown) {
    report(thrown);
  }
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
  guarded(moduleUrl, host, () =>
    run(
      host.argv,
      createNodeIo(host),
      () => createNodeFs(host.platform),
      (status) => {
        host.exitCode = status;
      },
    ),
  );
}

/** The parts of `process` that become a `ToolHost`. */
export type HostProcess = Omit<
  ToolHost,
  "readStdin" | "readDevStdin" | "readFile" | "openStdin" | "identify" | "isStandardInput" | "after" | "every"
>;

/** What `runAsTool` changes in the host it builds. */
export interface HostChanges {
  exit?: (status?: number) => never;
  /** Instead of the process's own standard output. */
  stdout?: ToolHost["stdout"];
  /** The status to record when a tool sets one. */
  status?: (status: ToolHost["exitCode"]) => ToolHost["exitCode"];
  /** Instead of asking `fstat`. */
  identify?: (fd: number) => FileIdentity | null;
}

/** The two questions of identity that `sameAsStdin` asks. */
export interface IdentityOps {
  stat(path: string): { dev: bigint; ino: bigint };
  /** Descriptor 0. */
  input(): { dev: bigint; ino: bigint };
}

const identity: IdentityOps = {
  stat: (path) => statSync(path, { bigint: true }),
  input: () => fstatSync(0, { bigint: true }),
};

/**
 * Is `path` the file that descriptor 0 has open? Asked of the two files'
 * identity (device and inode), so no spelling gets past it.
 *
 * A question that cannot be asked is not answered by guessing:
 *
 * | What cannot be asked | Answer    | Why                                  |
 * |----------------------|-----------|--------------------------------------|
 * | descriptor 0         | "unknown" | the path might be it, or might not   |
 * | the path             | "no"      | it cannot be read as a list either   |
 *
 * "unknown" makes `-c` report entries named `-` as unreadable, which fails
 * the run. Saying "yes" would only call them badly formatted, and a run with
 * one good line besides would then pass with them unchecked.
 */
export function sameAsStdin(path: string, ops: IdentityOps = identity): StdinAnswer {
  let input: { dev: bigint; ino: bigint };
  try {
    input = ops.input();
  } catch {
    return "unknown";
  }
  try {
    const named = ops.stat(path);
    return named.dev === input.dev && named.ino === input.ino ? "yes" : "no";
  } catch {
    return "no";
  }
}

function identifyDescriptor(fd: number): FileIdentity | null {
  try {
    const stat = fstatSync(fd, { bigint: true });
    return { dev: stat.dev, ino: stat.ino, size: stat.size, regular: stat.isFile() };
  } catch {
    return null;
  }
}

/**
 * A `ToolHost` over a process. The streams are getters because merely asking
 * Node for `process.stdin` changes how descriptor 0 behaves.
 */
export function createToolHost(
  host: HostProcess,
  read: (from: Source, want?: Want) => Buffer = (from, want) =>
    readInput(from, { max: host.limits?.maxInput, ...want }),
  isStandardInput: (path: string) => StdinAnswer = (path) => sameAsStdin(path),
  {
    exit = (status) => host.exit(status),
    stdout,
    status = (s) => s,
    identify = identifyDescriptor,
  }: HostChanges = {},
): ToolHost {
  return Object.freeze({
    get argv() { return host.argv; },
    get platform() { return host.platform; },
    get env() { return host.env; },
    get stdout() { return stdout ?? host.stdout; },
    // Whatever a tool did not quote, no control reaches the terminal from here.
    get stderr() {
      return { write: (text: string) => host.stderr.write(printableLines(text)) };
    },
    get stdin() { return host.stdin; },
    get exitCode() { return host.exitCode; },
    set exitCode(code) { host.exitCode = status(code); },
    get limits() { return host.limits; },
    cwd: () => host.cwd(),
    readStdin: (want?: Want) => read(0, want),
    readDevStdin: (want?: Want) => read("/dev/stdin", want),
    readFile: (path: string | Buffer) => read(path),
    openStdin: (how: 0 | "/dev/stdin") => openInput(how, { max: host.limits?.maxInput }),
    identify,
    isStandardInput,
    getgroups: host.getgroups && (() => host.getgroups!()),
    on: (event: "SIGINT", listener: () => void) => host.on(event, listener),
    exit,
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
  const tool = toolName(moduleUrl);
  // `process.exit` does not return. A stand-in for it leaves by throwing, and
  // that throw is the tool stopping, not failing: it must get out as it is.
  let leaving: { signal: unknown } | undefined;
  // A write that failed decides the status, whatever the tool says after it.
  let writeFailed = false;
  const status = (code: ToolHost["exitCode"]) => (writeFailed && !code ? 1 : code);
  const exit = (code?: number): never => {
    try {
      return host.exit(writeFailed && !code ? 1 : code);
    } catch (signal) {
      leaving = { signal };
      throw signal;
    }
  };
  guarded(
    moduleUrl,
    host,
    () => {
      // A real process names its descriptor, and is written to directly.
      const fd = (host.stdout as { fd?: unknown }).fd;
      const stdout: ToolHost["stdout"] | undefined =
        typeof fd !== "number"
          ? undefined
          : {
              isTTY: host.stdout.isTTY,
              on: (event, listener) => host.stdout.on(event, listener),
              once: (event, listener) => host.stdout.once(event, listener),
              write: descriptorWriter(fd, (err) => {
                const line = writeErrorLine(tool, err);
                if (line === null) exit(BROKEN_PIPE);
                writeFailed = true;
                host.stderr.write(line!);
                host.exitCode = 1;
              }),
            };
      return run(createToolHost(host, undefined, undefined, { exit, stdout, status }));
    },
    (thrown) => leaving !== undefined && thrown === leaving.signal,
  );
}
