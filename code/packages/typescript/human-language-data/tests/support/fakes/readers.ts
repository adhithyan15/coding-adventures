/**
 * Fake owner-reader spawners (HLD01 section 4.1). No process is started. The
 * test scripts what each reader "does"; the fake records what it was asked.
 *
 * The sync fake answers from a queue. The async fake hands out children whose
 * events the test emits one at a time, because the property under test is their
 * *order*.
 */
import type {
  AsyncReaderSpawner,
  OwnerReader,
  ReaderChild,
  ReaderLimits,
  ReaderOutcome,
  ReaderRequests,
  SyncReaderSpawner,
} from "../../../src/ports.js";

/**
 * The fake's own copy of the closed set, used to refuse a cast or a plain
 * JavaScript caller at run time, as the real adapter must. The `Record` type
 * makes the compiler reject a missing or extra name.
 */
const READERS: Record<OwnerReader, true> = {
  "modality": true,
  "curriculum-membership": true,
  "generated-hash": true,
  "book-generation": true,
  "mock-evidence": true,
};

function refuseUnknown(reader: string): void {
  if (!Object.prototype.hasOwnProperty.call(READERS, reader)) {
    throw new Error(`fake reader: unknown owner reader '${reader}'`);
  }
}

/** A successful or failed exit whose stdout is the given text. */
export function exited(stdout: string, code: number | null = 0): ReaderOutcome {
  return { kind: "exited", code, stdout: new TextEncoder().encode(stdout) };
}

/** The interpreter could not be started (`ENOENT`, `EACCES`). */
export function spawnFailed(code: "ENOENT" | "EACCES"): ReaderOutcome {
  return { kind: "spawn-failed", cause: Object.assign(new Error(`spawn ${code}`), { code }) };
}

export interface ReaderCall {
  reader: OwnerReader;
  request: unknown;
  limits: ReaderLimits | undefined;
}

export interface FakeSyncSpawner extends SyncReaderSpawner {
  readonly calls: readonly ReaderCall[];
}

/**
 * `script` gives each reader's outcomes in call order. An unscripted call
 * throws: a fake that invents a success would hide a missing expectation.
 */
export function fakeSyncSpawner(
  script: Partial<Record<OwnerReader, readonly ReaderOutcome[]>> = {},
): FakeSyncSpawner {
  const calls: ReaderCall[] = [];
  const used = new Map<OwnerReader, number>();
  return {
    calls,
    runReader(reader, request, limits) {
      refuseUnknown(reader);
      calls.push({ reader, request, limits });
      const index = used.get(reader) ?? 0;
      used.set(reader, index + 1);
      const outcome = script[reader]?.[index];
      if (outcome === undefined) {
        throw new Error(`fake reader: no scripted outcome ${index} for '${reader}'`);
      }
      return outcome;
    },
  };
}

export interface FakeReaderChild<R extends OwnerReader> extends ReaderChild<R> {
  readonly reader: R;
  readonly sent: readonly ReaderRequests[R][];
  readonly kills: readonly ("SIGKILL" | "SIGTERM")[];
  emitStdout(text: string): void;
  emitError(cause: Error): void;
  emitClose(code: number | null): void;
}

export interface FakeAsyncSpawner extends AsyncReaderSpawner {
  /** Every child in spawn order, so the test can drive each one. */
  readonly children: readonly FakeReaderChild<OwnerReader>[];
}

function fakeChild<R extends OwnerReader>(reader: R): FakeReaderChild<R> {
  const sent: ReaderRequests[R][] = [];
  const kills: ("SIGKILL" | "SIGTERM")[] = [];
  const stdout: ((chunk: Uint8Array) => void)[] = [];
  const errors: ((cause: Error) => void)[] = [];
  const closes: ((code: number | null) => void)[] = [];
  return {
    reader,
    sent,
    kills,
    send(request) {
      // `send` writes and closes stdin, so a second call is a core bug.
      if (sent.length > 0) throw new Error("fake reader: stdin already closed");
      sent.push(request);
    },
    onStdout: (listener) => void stdout.push(listener),
    onError: (listener) => void errors.push(listener),
    onClose: (listener) => void closes.push(listener),
    // Killing does not emit `close`; the test does, so ordering stays visible.
    kill: (signal) => void kills.push(signal),
    emitStdout(text) {
      const chunk = new TextEncoder().encode(text);
      for (const listener of stdout) listener(chunk);
    },
    emitError(cause) {
      for (const listener of errors) listener(cause);
    },
    emitClose(code) {
      for (const listener of closes) listener(code);
    },
  };
}

export function fakeAsyncSpawner(): FakeAsyncSpawner {
  const children: FakeReaderChild<OwnerReader>[] = [];
  return {
    children,
    spawnReader<R extends OwnerReader>(reader: R) {
      refuseUnknown(reader);
      const child = fakeChild(reader);
      children.push(child as unknown as FakeReaderChild<OwnerReader>);
      return child;
    },
  };
}
