/**
 * node-io -- plugging a tool into the real process. The boundary: the only
 * module, besides `node-safe-fs.ts`, through which the file-changing tools
 * reach the host.
 *
 * @module node-io
 */

import { fstatSync, readSync, realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { createNodeFs } from "./node-safe-fs.js";
import type { SplitIo } from "./split.js";
import type { Exit, OpenFs } from "./tool-io.js";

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
 * one that does nothing and reports success. A loader such as tsx lets the
 * extension be left off.
 */
export function isEntry(moduleUrl: string, script: string | undefined): boolean {
  if (script === undefined) return false;
  const module = realpathSync(fileURLToPath(moduleUrl));
  return [script, `${script}.ts`, `${script}.js`].some((candidate) => {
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
