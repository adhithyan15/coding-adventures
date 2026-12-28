/**
 * input.ts -- reading input that may never end (#23067, CWE-400).
 *
 * `readFileSync` reads until end of file. `/dev/zero` has none, and neither has
 * the pipe from `yes`, so a tool that asks for "the whole file" grows until the
 * process dies. Every input is therefore read through here, under one of three
 * limits, and a tool picks by what it has to hold:
 *
 *     limit      capped inputs       used by
 *     "all"      every one           tools that need it all at once to order or
 *                                    pair it: sort, join, comm, paste, uniq, diff
 *     "special"  all but regular     other tools that hold the whole input: a
 *                files               file on disk has an end, however far off
 *     "device"   character devices   tools that stream and hold one piece: a
 *                                    pipe may be long, /dev/zero is endless
 *
 * "Capped" means that byte number `max + 1` throws `TooLarge`.
 *
 * @module input
 */

import { closeSync, fstatSync, openSync, readFileSync, readSync } from "node:fs";

/** The default cap on one input, 256 MiB. */
export const MAX_INPUT = 256 * 1024 * 1024;

/** The default cap on the pairs `join` may make from its two inputs. */
export const MAX_PAIRS = 10_000_000;

/** How much is asked for at a time. */
export const CHUNK = 64 * 1024;

/** Other caps, for whoever builds the `ToolHost`. Never the environment. */
export interface Limits {
  maxInput?: number;
  maxPairs?: number;
}

/**
 * An input, or an output, past its cap. It is shaped like a system error
 * (`syscall`, `path`), so `failure()` names the file and `reason()` gives the
 * message.
 */
export class TooLarge extends Error {
  readonly syscall = "read";
  readonly path?: string;

  constructor(path?: string | Buffer | number, message = "input too large") {
    super(message);
    if (typeof path === "string") this.path = path;
  }
}

/** The status for a failed read: 2 past a cap, `otherwise` for anything else. */
export const readStatus = (err: unknown, otherwise = 1): number =>
  err instanceof TooLarge ? 2 : otherwise;

export type Limit = "all" | "special" | "device";

export interface ReadOptions {
  max?: number;
  limit?: Limit;
}

/** The host calls behind a read. A test hands in ones of its own. */
export interface InputOps {
  open(path: string | Buffer): number;
  fstat(fd: number): { isFile(): boolean; isCharacterDevice(): boolean; size: number };
  read(fd: number, buffer: Buffer): number;
  readAll(fd: number): Buffer;
  close(fd: number): void;
}

const nodeInputOps: InputOps = Object.freeze({
  open: (path: string | Buffer) => openSync(path, "r"),
  fstat: (fd: number) => fstatSync(fd),
  read: (fd: number, buffer: Buffer) => readSync(fd, buffer),
  readAll: (fd: number) => readFileSync(fd),
  close: (fd: number) => closeSync(fd),
});

/** A path, or 0 for the descriptor that is already open as standard input. */
export type Source = 0 | string | Buffer;

export interface InputStream {
  /** The descriptor being read, where there is one. */
  readonly fd?: number;
  /** Put the next bytes in `buffer` and say how many; 0 at the end. */
  read(buffer: Buffer): number;
  close(): void;
}

/** One read that waits for a pipe with nothing *yet*. */
function readOnce(ops: InputOps, fd: number, buffer: Buffer): number {
  for (;;) {
    try {
      return ops.read(fd, buffer);
    } catch (err) {
      const { code } = err as NodeJS.ErrnoException;
      // Windows reports the end of a pipe or console as an error.
      if (code === "EOF") return 0;
      if (code !== "EAGAIN") throw err;
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 10);
    }
  }
}

/**
 * Open `source` to be read a piece at a time.
 *
 * @throws TooLarge  At once for a file already known to be past the cap, and
 *                   otherwise from the `read` that crosses it.
 */
export function openInput(
  source: Source,
  { max = MAX_INPUT, limit = "device" }: ReadOptions = {},
  ops: InputOps = nodeInputOps,
): InputStream & { readonly fd: number; readonly regular: boolean } {
  const fd = source === 0 ? 0 : ops.open(source);
  const close = () => {
    if (source !== 0) ops.close(fd);
  };
  let regular = false;
  let device = false;
  let size = 0;
  try {
    const stat = ops.fstat(fd);
    regular = stat.isFile();
    device = stat.isCharacterDevice();
    size = stat.size;
  } catch {
    // What cannot be described is capped, unless only devices are.
    device = true;
  }
  const capped = limit === "all" || (limit === "special" ? !regular : device);
  if (capped && regular && size > max) {
    close();
    throw new TooLarge(source);
  }
  let total = 0;
  return {
    fd,
    regular,
    close,
    read(buffer: Buffer): number {
      const count = readOnce(ops, fd, buffer);
      total += count;
      if (capped && total > max) throw new TooLarge(source);
      return count;
    },
  };
}

/**
 * No more than the next `count` bytes of `input`. For an input that is being
 * written to as it is read: without an end set beforehand, it has none.
 */
export function atMost(input: InputStream, count: number): InputStream {
  let left = count;
  return {
    fd: input.fd,
    close: () => input.close(),
    read(buffer: Buffer): number {
      if (left <= 0) return 0;
      const got = input.read(buffer.subarray(0, Math.min(buffer.length, left)));
      left -= got;
      return got;
    },
  };
}

/** Bytes already in hand, to be read as a stream is. */
export function memoryInput(bytes: Buffer): InputStream {
  let at = 0;
  return {
    read(buffer: Buffer): number {
      const count = bytes.copy(buffer, 0, at);
      at += count;
      return count;
    },
    close: () => {},
  };
}

/**
 * Hand each piece of `stream` to `take`, which may answer false to stop, and
 * close it. A piece is the caller's to keep.
 */
export function eachChunk(stream: InputStream, take: (chunk: Buffer) => boolean | void): void {
  const buffer = Buffer.alloc(CHUNK);
  try {
    for (;;) {
      const count = stream.read(buffer);
      // Copied: a short read must not hold on to the whole of the buffer.
      if (count === 0 || take(Buffer.from(buffer.subarray(0, count))) === false) return;
    }
  } finally {
    stream.close();
  }
}

/** Has enough been read? Told each piece in turn. */
export type Enough = (chunk: Buffer) => boolean;

/**
 * All of `source`, or as much of it as `enough` asks for.
 */
export function readInput(
  source: Source,
  { max = MAX_INPUT, limit = "special", enough }: ReadOptions & { enough?: Enough } = {},
  ops: InputOps = nodeInputOps,
): Buffer {
  const stream = openInput(source, { max, limit }, ops);
  if (limit === "special" && stream.regular && !enough) {
    try {
      return ops.readAll(stream.fd);
    } finally {
      stream.close();
    }
  }
  const chunks: Buffer[] = [];
  eachChunk(stream, (chunk) => {
    chunks.push(chunk);
    return !enough?.(chunk);
  });
  return Buffer.concat(chunks);
}
