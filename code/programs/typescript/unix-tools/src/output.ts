/**
 * output.ts -- writing to standard output, and failing to (#23067).
 *
 * Node queues what it writes to a pipe, and hears that the reader has gone
 * only when the program next rests. A tool that copies an endless input never
 * rests: the queue grows for ever. So a tool's standard output is written here,
 * straight to the descriptor, and a failure is known at the write that met it.
 *
 *     the failure         said                        then
 *     EPIPE               nothing                     leave with 141
 *     anything else       "tool: write error: why"    `write` answers false,
 *                                                     and the status is 1
 *
 * 141 is what a shell shows for GNU's tools, which SIGPIPE kills. Node ignores
 * that signal, so the number is given by hand. After any other failure the
 * tool goes on, as GNU's do (`rm -v > /dev/full` still removes every file);
 * one that would never stop by itself has to heed the `false`.
 *
 * @module output
 */

import { writeSync } from "node:fs";
import { reason } from "./quote.js";

/** The status of a program whose reader went away. */
export const BROKEN_PIPE = 141;

/** `writeSync`, or a stand-in: write from `at`, and say how much was taken. */
export type WriteSome = (fd: number, bytes: Uint8Array, at: number) => number;

const writeSome: WriteSome = (fd, bytes, at) => writeSync(fd, bytes, at);

/**
 * A writer to descriptor `fd`. It writes the whole of each chunk, waiting on a
 * full pipe, and answers false once a write has failed.
 *
 * @param failed  Told the first failure, once.
 */
export function descriptorWriter(
  fd: number,
  failed: (err: NodeJS.ErrnoException) => void,
  write: WriteSome = writeSome,
): (chunk: string | Uint8Array) => boolean {
  let broken = false;
  return (chunk) => {
    if (broken) return false;
    const bytes = typeof chunk === "string" ? Buffer.from(chunk, "utf-8") : chunk;
    let at = 0;
    while (at < bytes.length) {
      try {
        at += write(fd, bytes, at);
      } catch (err) {
        if ((err as NodeJS.ErrnoException).code === "EAGAIN") {
          Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 10);
          continue;
        }
        broken = true;
        failed(err as NodeJS.ErrnoException);
        return false;
      }
    }
    return true;
  };
}

/** What to say of a failed write, or null for the one that goes unsaid. */
export const writeErrorLine = (tool: string, err: NodeJS.ErrnoException): string | null =>
  err.code === "EPIPE" ? null : `${tool}: write error: ${reason(err)}\n`;
