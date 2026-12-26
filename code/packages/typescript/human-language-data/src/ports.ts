/**
 * # Host ports (spec HLD01, slice A0a)
 *
 * A *port* is the shape of something this package needs from the outside world,
 * written as a TypeScript interface. A library core receives a port as a
 * parameter; it never goes and fetches the host itself.
 *
 * ```text
 *   entry file (*-cli.ts)  --builds adapter-->  library core(ports, root, args)
 *   test                   --builds fake----->  library core(ports, root, args)
 * ```
 *
 * Think of a wall socket: the lamp (the core) only knows the socket's shape.
 * Whether the power comes from the grid (the Node adapter, a later slice) or
 * from a battery on a test bench (a fake) is decided by whoever plugs it in.
 *
 * This module is **types only**. It has no runtime code, imports nothing, grants
 * no authority and has no native default (CLAUDE.md rule 17).
 *
 * **Recorded generation gap:** these are hand-written interim bridges (B06b,
 * "Interim bridges"), shaped after D21a's operations, to be generated from
 * capability contracts later. They are mostly synchronous and take host paths,
 * so they make authority *visible and fakeable* but do not attenuate it. They
 * are not a sandbox (HLD01 section 4).
 *
 * @module
 */

// ---------------------------------------------------------------------------
// 4.1 Owner readers: not "run a command", but "run one of these five readers"
// ---------------------------------------------------------------------------

/**
 * The closed set of Python owner readers. **Shrink-only**: a test pins these
 * five names. The port ends when issue #23053 removes the readers.
 */
export type OwnerReader =
  | "modality"
  | "curriculum-membership"
  | "generated-hash"
  | "book-generation"
  | "mock-evidence";

/**
 * One request type per reader, mirroring what its script reads on stdin. There
 * is deliberately no `root` field: an adapter is bound to one curriculum root
 * when it is built, so a caller cannot point a reader somewhere else.
 */
export interface ReaderRequests {
  "modality": { language: string; names: readonly string[] };
  "curriculum-membership": {
    tasks: readonly { language: string; names: readonly string[] }[];
  };
  "generated-hash": { tasks: readonly { kind: string; language: string }[] };
  "book-generation": Record<string, never>;
  "mock-evidence": { track: string; paths: readonly string[]; ledgers: readonly string[] };
}

/** A caller may only lower an adapter's per-reader limits, never raise them. */
export interface ReaderLimits {
  maxOutputBytes?: number;
  timeoutMs?: number;
}

/**
 * How a synchronous read ended. Only `exited` with `code === 0` (and a response
 * that passes shape validation) is success; `code: null` means killed.
 */
export type ReaderOutcome =
  | { kind: "exited"; code: number | null; stdout: Uint8Array }
  | { kind: "spawn-failed"; cause: Error }
  | { kind: "output-limit" }
  | { kind: "timed-out" };

export interface SyncReaderSpawner {
  runReader<R extends OwnerReader>(
    reader: R,
    request: ReaderRequests[R],
    limits?: ReaderLimits,
  ): ReaderOutcome;
}

/**
 * A running reader, event-shaped on purpose: the property the core must keep is
 * an ordering ("do not settle before `close`"), and it can only be unit-tested
 * if the core sees the events.
 */
export interface ReaderChild<R extends OwnerReader> {
  /** Write the request to stdin and close it. */
  send(request: ReaderRequests[R]): void;
  onStdout(listener: (chunk: Uint8Array) => void): void;
  onError(listener: (cause: Error) => void): void;
  onClose(listener: (code: number | null) => void): void;
  kill(signal: "SIGKILL" | "SIGTERM"): void;
}

export interface AsyncReaderSpawner {
  spawnReader<R extends OwnerReader>(reader: R): ReaderChild<R>;
}

// ---------------------------------------------------------------------------
// 4.2 Time and randomness
// ---------------------------------------------------------------------------

export interface Scheduler {
  schedule(ms: number, fn: () => void): { cancel(): void };
}

export interface Clock {
  nowMs(): number;
}

/** Names for temporary files. The host adapter uses pid plus 64 random bits. */
export interface TempNames {
  next(): string;
}

// ---------------------------------------------------------------------------
// 4.3 Filesystem, split by action so a reader is never handed a writer
// ---------------------------------------------------------------------------

export type FsErrorKind =
  | "NotFound"
  | "NotDirectory"
  | "PermissionDenied"
  | "Busy"
  | "AlreadyExists"
  | "NotEmpty"
  | "TooManyLinks"
  | "Io";

/** `code` keeps the errno string so that existing messages do not change. */
export interface FsFailure extends Error {
  kind: FsErrorKind;
  code?: string;
}

export interface Entry {
  name: string;
  kind: "file" | "dir" | "symlink" | "other";
}

export interface Stat {
  kind: Entry["kind"];
  size: number;
  mtimeMs: number;
}

/**
 * The most a read port offers; each core declares only what it calls, with
 * `Pick<ReadFs, ...>`. There is no `exists`: absence is a `NotFound` failure,
 * and `PermissionDenied` must never read as "absent".
 */
export interface ReadFs {
  readText(path: string): string;
  readBytes(path: string): Uint8Array;
  /** Never follows the final link. */
  lstat(path: string): Stat;
  /** Follows links; use only where the code follows today. */
  stat(path: string): Stat;
  list(path: string): Entry[];
  realPath(path: string): string;
}

export interface AsyncReadFs {
  readText(path: string): Promise<string>;
}

export interface WriteFs {
  writeText(path: string, text: string, options?: { exclusive: boolean }): void;
  makeDir(path: string, options?: { recursive: boolean }): void;
  removeFile(path: string): void;
}

// The next three are separate ports, given only to the staged installers.

export interface RenameFs {
  rename(from: string, to: string): void;
}

export interface TreeRemoveFs {
  removeTree(path: string): void;
}

export interface TempDirFs {
  makeTempDir(prefix: string): string;
}

// ---------------------------------------------------------------------------
// 4.4 Output
// ---------------------------------------------------------------------------

/**
 * Text is written exactly as given, with no added newline, because several CLIs
 * emit byte-exact documents. CLI cores return an exit code; only an entry sets
 * it.
 */
export interface Reporter {
  out(text: string): void;
  err(text: string): void;
}
