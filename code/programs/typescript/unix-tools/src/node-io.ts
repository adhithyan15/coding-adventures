/**
 * node-io -- plugging a tool into the real process. The boundary: the only
 * module, besides `node-safe-fs.ts`, through which the file-changing tools
 * reach the host.
 *
 * @module node-io
 */

import { existsSync, fstatSync, readFileSync, readSync, realpathSync, statSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { createNodeFs } from "./node-safe-fs.js";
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
export type HostProcess = Omit<
  ToolHost,
  "readStdin" | "readDevStdin" | "readFile" | "isStandardInput" | "after" | "every"
>;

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
 * It fails closed, because "yes" is the careful answer (entries named `-` are
 * then refused):
 *
 * | What cannot be asked | Answer | Why                                     |
 * |----------------------|--------|-----------------------------------------|
 * | descriptor 0         | yes    | the path might be it                    |
 * | the path             | no     | it cannot be read as a list either      |
 */
export function sameAsStdin(path: string, ops: IdentityOps = identity): boolean {
  let input: { dev: bigint; ino: bigint };
  try {
    input = ops.input();
  } catch {
    return true;
  }
  try {
    const named = ops.stat(path);
    return named.dev === input.dev && named.ino === input.ino;
  } catch {
    return false;
  }
}

/**
 * A `ToolHost` over a process. The streams are getters because merely asking
 * Node for `process.stdin` changes how descriptor 0 behaves.
 */
export function createToolHost(
  host: HostProcess,
  read: (path: 0 | string | Buffer) => Buffer = (path) => readFileSync(path),
  isStandardInput: (path: string) => boolean = (path) => sameAsStdin(path),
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
    readFile: (path: string | Buffer) => read(path),
    isStandardInput,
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
