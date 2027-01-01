/**
 * Upward Anti-Hyrum's Law verification kit (`VER37` §5 / `VER39` §5.2).
 *
 * Consumers never import a concrete implementation in unit tests. Instead, they
 * run against `createShatteringFileSystem` across `MANDATORY_SHATTER_SCHEDULES`
 * and seeded random schedules. Every dimension left `UNSPECIFIED` in
 * `filesystem.warrant` is actively varied:
 *   1. `readDir` element ordering (`insertion`, `lex`, `reverse_lex`,
 *      `seeded_shuffle`).
 *   2. Linearizable concurrent operation ordering (`fifo`, `latest_first`) via a
 *      deterministic microtask turn barrier—catching callers that issue
 *      unawaited writes before reads without relying on flaky wall-clock timers.
 *   3. Witness formatting diversity (`witnessVariant` `0 | 1 | 2`), varying
 *      valid Markdown representations so callers cannot couple to a fake's
 *      incidental whitespace or byte offsets.
 */

import {
  type EntryName,
  type EntryStat,
  type FileSystem,
  type FileSystemError,
  FileSystemErrorCode,
  type Limits,
  type QuotaBytes,
  type RawLimits,
  type Result,
  err,
  makeFileSystemError,
  ok,
  parsePortablePath,
  utf8Encode,
  validateLimits,
} from "@coding-adventures/filesystem-contracts";

import { Xorshift32 } from "./prng.js";

/** Ordering strategies applied to unpromised `readDir` listings. */
export type ReadDirOrderMode = "insertion" | "lex" | "reverse_lex" | "seeded_shuffle";

/** Linearization strategies applied to concurrent unawaited operations in the same turn. */
export type AsyncSettlementMode = "fifo" | "latest_first";

/** Complete shattering configuration for one adversarial test replay. */
export interface ShatterSchedule {
  readonly name: string;
  readonly seed: number;
  readonly readDirOrder: ReadDirOrderMode;
  readonly asyncSettlement: AsyncSettlementMode;
  readonly witnessVariant: 0 | 1 | 2;
}

/** Structured diagnostic raised when a caller exhibits a Hyrum's Law reliance. */
export class HyrumRelianceError extends Error {
  public readonly scheduleName: string;
  public readonly seed: number;
  public readonly dimension: string;
  public readonly replayHint: string;

  public constructor(schedule: ShatterSchedule, causeMessage: string) {
    const dimension = `readDir=${schedule.readDirOrder},async=${schedule.asyncSettlement},witness=${schedule.witnessVariant}`;
    const replayHint = `runAgainstShatteringDoubles(fn, { onlySchedule: "${schedule.name}", seed: 0x${schedule.seed.toString(16)} })`;
    super(
      `Hyrum's Law caller reliance detected under schedule '${schedule.name}' (seed=0x${schedule.seed.toString(16)}, ${dimension}): ${causeMessage}. Replay: ${replayHint}`,
    );
    this.name = "HyrumRelianceError";
    this.scheduleName = schedule.name;
    this.seed = schedule.seed;
    this.dimension = dimension;
    this.replayHint = replayHint;
  }
}

/** Mandatory adversarial schedules executed on every consumer test run. */
export const MANDATORY_SHATTER_SCHEDULES: readonly ShatterSchedule[] = Object.freeze([
  Object.freeze({
    name: "mandatory-insertion-fifo-v0",
    seed: 0x1001,
    readDirOrder: "insertion",
    asyncSettlement: "fifo",
    witnessVariant: 0,
  }),
  Object.freeze({
    name: "mandatory-lex-fifo-v1",
    seed: 0x1002,
    readDirOrder: "lex",
    asyncSettlement: "fifo",
    witnessVariant: 1,
  }),
  Object.freeze({
    name: "mandatory-reverse-lex-fifo-v2",
    seed: 0x1003,
    readDirOrder: "reverse_lex",
    asyncSettlement: "fifo",
    witnessVariant: 2,
  }),
  Object.freeze({
    name: "mandatory-insertion-latest-first-v0",
    seed: 0x1004,
    readDirOrder: "insertion",
    asyncSettlement: "latest_first",
    witnessVariant: 0,
  }),
  Object.freeze({
    name: "mandatory-reverse-lex-latest-first-v1",
    seed: 0x1005,
    readDirOrder: "reverse_lex",
    asyncSettlement: "latest_first",
    witnessVariant: 1,
  }),
  Object.freeze({
    name: "mandatory-shuffle-latest-first-v2",
    seed: 0x1006,
    readDirOrder: "seeded_shuffle",
    asyncSettlement: "latest_first",
    witnessVariant: 2,
  }),
]);

/**
 * Synthesize valid Markdown bytes for a title + body using `schedule.witnessVariant`
 * so callers cannot couple to fixed line offsets or trailing whitespace quirks.
 */
export function renderMarkdownWitness(
  title: string,
  body: string,
  variant: 0 | 1 | 2,
): Uint8Array {
  let text: string;
  if (variant === 0) {
    text = `# ${title}\n${body}\n`;
  } else if (variant === 1) {
    text = `\n#   ${title}   \n\n${body}\n`;
  } else {
    text = `<!-- preamble -->\n# ${title}\n${body}`;
  }
  const encoded = utf8Encode(text);
  if (!encoded.ok) {
    throw new Error(`renderMarkdownWitness: ${encoded.error}`);
  }
  return encoded.value;
}

function permuteNames(
  names: readonly EntryName[],
  mode: ReadDirOrderMode,
  rng: Xorshift32,
): readonly EntryName[] {
  const copy = [...names];
  if (mode === "lex") {
    copy.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  } else if (mode === "reverse_lex") {
    copy.sort((a, b) => (a > b ? -1 : a < b ? 1 : 0));
  } else if (mode === "seeded_shuffle") {
    return Object.freeze(rng.shuffle(copy));
  }
  return Object.freeze(copy);
}

/**
 * Deterministic microtask turn scheduler implementing `promise concurrency: linearizable`.
 *
 * Operations invoked synchronously within the same microtask turn are collected
 * into a batch and executed when the turn yields:
 *   - `"fifo"` executes them in call order `[0, 1, ..., k-1]`.
 *   - `"latest_first"` executes them in reverse call order `[k-1, ..., 1, 0]`,
 *     which is a legal linearization whenever none of the concurrent calls had
 *     returned before the latest call was invoked! Any caller that fires
 *     `fs.writeFile(p, d)` without `await` and immediately calls `fs.readFile(p)`
 *     deterministically observes `NOT_FOUND`.
 */
class TurnLinearizer {
  private readonly mode: AsyncSettlementMode;
  private queue: Array<() => Promise<void>> = [];
  private scheduled = false;

  public constructor(mode: AsyncSettlementMode) {
    this.mode = mode;
  }

  public run<T>(thunk: () => T | Promise<T>): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      this.queue.push(async () => {
        try {
          resolve(await thunk());
        } catch (error) {
          reject(error);
        }
      });
      if (!this.scheduled) {
        this.scheduled = true;
        void Promise.resolve().then(() => this.flush());
      }
    });
  }

  private async flush(): Promise<void> {
    const batch = this.queue;
    this.queue = [];
    this.scheduled = false;
    const ordered = this.mode === "latest_first" ? [...batch].reverse() : batch;
    for (const job of ordered) {
      await job();
    }
  }
}

interface ModelDir {
  readonly kind: "directory";
  readonly children: Map<string, ModelNode>;
}

interface ModelFile {
  readonly kind: "file";
  data: Uint8Array;
}

type ModelNode = ModelDir | ModelFile;

/**
 * Construct an in-memory shattering `FileSystem` double governed by `schedule`.
 */
export function createShatteringFileSystem(
  rawLimits: RawLimits | Limits,
  schedule: ShatterSchedule,
): FileSystem {
  const checkedLimits = validateLimits(rawLimits);
  if (!checkedLimits.ok) {
    throw new Error(`createShatteringFileSystem: invalid limits (${checkedLimits.error.name})`);
  }
  const limits = checkedLimits.value;
  const rng = new Xorshift32(schedule.seed);
  const linearizer = new TurnLinearizer(schedule.asyncSettlement);
  const root: ModelDir = { kind: "directory", children: new Map() };
  let usedBytes = 0;
  let entryCount = 0;

  const resolveParent = (
    canonicalPath: string,
  ): Result<{ parent: ModelDir; leaf: string }, FileSystemError> => {
    const parts = canonicalPath.slice(1).split("/");
    let cur: ModelDir = root;
    for (let i = 0; i < parts.length - 1; i += 1) {
      const next = cur.children.get(parts[i]);
      if (next === undefined) {
        return err(makeFileSystemError(FileSystemErrorCode.NOT_FOUND));
      }
      if (next.kind !== "directory") {
        return err(makeFileSystemError(FileSystemErrorCode.NOT_A_DIRECTORY));
      }
      cur = next;
    }
    return ok({ parent: cur, leaf: parts[parts.length - 1] });
  };

  const resolveNode = (canonicalPath: string): Result<ModelNode, FileSystemError> => {
    if (canonicalPath === "/") return ok(root);
    const par = resolveParent(canonicalPath);
    if (!par.ok) return par;
    const node = par.value.parent.children.get(par.value.leaf);
    if (node === undefined) {
      return err(makeFileSystemError(FileSystemErrorCode.NOT_FOUND));
    }
    return ok(node);
  };

  const fs: FileSystem = {
    readFile(path: string): Promise<Result<Uint8Array, FileSystemError>> {
      return linearizer.run(() => {
        const p = parsePortablePath(path);
        if (!p.ok) return p;
        const node = resolveNode(p.value);
        if (!node.ok) return node;
        if (node.value.kind === "directory") {
          return err(makeFileSystemError(FileSystemErrorCode.IS_A_DIRECTORY));
        }
        return ok(new Uint8Array(node.value.data));
      });
    },

    writeFile(path: string, data: Uint8Array): Promise<Result<undefined, FileSystemError>> {
      const isBytes = data instanceof Uint8Array;
      const oversizeAtCall = isBytes && data.byteLength > limits.max_file_bytes;
      const copiedAtCall = isBytes && !oversizeAtCall ? new Uint8Array(data) : null;
      return linearizer.run(() => {
        const p = parsePortablePath(path);
        if (!p.ok) return p;
        if (!isBytes) {
          return err(makeFileSystemError(FileSystemErrorCode.INVALID_PATH));
        }
        if (p.value === "/") {
          return err(makeFileSystemError(FileSystemErrorCode.IS_A_DIRECTORY));
        }
        const par = resolveParent(p.value);
        if (!par.ok) return par;
        const existing = par.value.parent.children.get(par.value.leaf);
        if (existing !== undefined && existing.kind === "directory") {
          return err(makeFileSystemError(FileSystemErrorCode.IS_A_DIRECTORY));
        }
        if (oversizeAtCall || copiedAtCall === null || copiedAtCall.byteLength > limits.max_file_bytes) {
          return err(makeFileSystemError(FileSystemErrorCode.FILE_TOO_LARGE));
        }
        const isNew = existing === undefined;
        const oldBytes = existing !== undefined ? existing.data.byteLength : 0;
        const nextEntries = isNew ? entryCount + 1 : entryCount;
        if (nextEntries > limits.max_entries) {
          return err(makeFileSystemError(FileSystemErrorCode.ENTRY_LIMIT_EXCEEDED));
        }
        const nextUsed = usedBytes - oldBytes + copiedAtCall.byteLength;
        if (nextUsed > limits.max_total_bytes) {
          return err(makeFileSystemError(FileSystemErrorCode.QUOTA_EXCEEDED));
        }
        par.value.parent.children.set(par.value.leaf, {
          kind: "file",
          data: new Uint8Array(copiedAtCall),
        });
        usedBytes = nextUsed;
        entryCount = nextEntries;
        return ok(undefined);
      });
    },

    readDir(path: string): Promise<Result<readonly EntryName[], FileSystemError>> {
      return linearizer.run(() => {
        const p = parsePortablePath(path);
        if (!p.ok) return p;
        const node = resolveNode(p.value);
        if (!node.ok) return node;
        if (node.value.kind !== "directory") {
          return err(makeFileSystemError(FileSystemErrorCode.NOT_A_DIRECTORY));
        }
        const names = [...node.value.children.keys()] as EntryName[];
        return ok(permuteNames(names, schedule.readDirOrder, rng));
      });
    },

    makeDir(path: string): Promise<Result<undefined, FileSystemError>> {
      return linearizer.run(() => {
        const p = parsePortablePath(path);
        if (!p.ok) return p;
        if (p.value === "/") {
          return err(makeFileSystemError(FileSystemErrorCode.ALREADY_EXISTS));
        }
        const par = resolveParent(p.value);
        if (!par.ok) return par;
        if (par.value.parent.children.has(par.value.leaf)) {
          return err(makeFileSystemError(FileSystemErrorCode.ALREADY_EXISTS));
        }
        if (entryCount + 1 > limits.max_entries) {
          return err(makeFileSystemError(FileSystemErrorCode.ENTRY_LIMIT_EXCEEDED));
        }
        par.value.parent.children.set(par.value.leaf, {
          kind: "directory",
          children: new Map(),
        });
        entryCount += 1;
        return ok(undefined);
      });
    },

    removeFile(path: string): Promise<Result<undefined, FileSystemError>> {
      return linearizer.run(() => {
        const p = parsePortablePath(path);
        if (!p.ok) return p;
        if (p.value === "/") {
          return err(makeFileSystemError(FileSystemErrorCode.IS_A_DIRECTORY));
        }
        const par = resolveParent(p.value);
        if (!par.ok) return par;
        const existing = par.value.parent.children.get(par.value.leaf);
        if (existing === undefined) {
          return err(makeFileSystemError(FileSystemErrorCode.NOT_FOUND));
        }
        if (existing.kind === "directory") {
          return err(makeFileSystemError(FileSystemErrorCode.IS_A_DIRECTORY));
        }
        par.value.parent.children.delete(par.value.leaf);
        usedBytes -= existing.data.byteLength;
        entryCount -= 1;
        return ok(undefined);
      });
    },

    stat(path: string): Promise<Result<EntryStat, FileSystemError>> {
      return linearizer.run(() => {
        const p = parsePortablePath(path);
        if (!p.ok) return p;
        const node = resolveNode(p.value);
        if (!node.ok) return node;
        const size = (node.value.kind === "file" ? node.value.data.byteLength : 0) as QuotaBytes;
        return ok(Object.freeze({ kind: node.value.kind, size }));
      });
    },
  };

  return Object.freeze(fs);
}

/**
 * Wrap a real `FileSystem` implementation in a composer integration-test shatter
 * shim (`VER37` §5.8), permuting `readDir` order and linearizing concurrent calls
 * without altering the backing implementation's semantics.
 */
export function createShatterShim(backing: FileSystem, schedule: ShatterSchedule): FileSystem {
  const rng = new Xorshift32(schedule.seed);
  const linearizer = new TurnLinearizer(schedule.asyncSettlement);
  return Object.freeze({
    readFile: (path: string) => linearizer.run(() => backing.readFile(path)),
    writeFile: (path: string, data: Uint8Array) => {
      const snapshot = new Uint8Array(data);
      return linearizer.run(() => backing.writeFile(path, snapshot));
    },
    readDir: (path: string) =>
      linearizer.run(async () => {
        const res = await backing.readDir(path);
        if (!res.ok) return res;
        return ok(permuteNames(res.value, schedule.readDirOrder, rng));
      }),
    makeDir: (path: string) => linearizer.run(() => backing.makeDir(path)),
    removeFile: (path: string) => linearizer.run(() => backing.removeFile(path)),
    stat: (path: string) => linearizer.run(() => backing.stat(path)),
  });
}

/** Options controlling `runAgainstShatteringDoubles`. */
export interface ShatterRunOptions {
  readonly limits?: RawLimits;
  readonly randomSeeds?: number;
  readonly baseSeed?: number;
}

/** Summary returned when a caller passes all mandatory and random shattering schedules. */
export interface ShatterRunReport {
  readonly schedulesExecuted: number;
  readonly mandatoryCount: number;
  readonly randomCount: number;
}

const DEFAULT_SHATTER_LIMITS: RawLimits = Object.freeze({
  max_file_bytes: 65_536,
  max_total_bytes: 262_144,
  max_entries: 256,
});

/**
 * Replay `scenario` across all 6 `MANDATORY_SHATTER_SCHEDULES` plus `randomSeeds`
 * seeded random schedules (default `64`, total `70` executions). Any failure is
 * wrapped in a `HyrumRelianceError` naming the schedule, seed, and replay recipe.
 */
export async function runAgainstShatteringDoubles(
  scenario: (ctx: {
    readonly fs: FileSystem;
    readonly schedule: ShatterSchedule;
  }) => Promise<void>,
  options: ShatterRunOptions = {},
): Promise<ShatterRunReport> {
  const limits = options.limits ?? DEFAULT_SHATTER_LIMITS;
  const randomCount = options.randomSeeds ?? 64;
  const seedGen = new Xorshift32(options.baseSeed ?? 0x51a77e21);

  const modes: readonly ReadDirOrderMode[] = ["insertion", "lex", "reverse_lex", "seeded_shuffle"];
  const settlements: readonly AsyncSettlementMode[] = ["fifo", "latest_first"];
  const schedules: ShatterSchedule[] = [...MANDATORY_SHATTER_SCHEDULES];

  for (let i = 0; i < randomCount; i += 1) {
    const s = seedGen.nextU32();
    schedules.push(
      Object.freeze({
        name: `random-seed-${i}`,
        seed: s,
        readDirOrder: modes[s % modes.length],
        asyncSettlement: settlements[(s >>> 2) % settlements.length],
        witnessVariant: ((s >>> 4) % 3) as 0 | 1 | 2,
      }),
    );
  }

  for (const schedule of schedules) {
    const fs = createShatteringFileSystem(limits, schedule);
    try {
      await scenario({ fs, schedule });
    } catch (error) {
      if (error instanceof HyrumRelianceError) throw error;
      const msg = error instanceof Error ? error.message : String(error);
      throw new HyrumRelianceError(schedule, msg);
    }
  }

  return Object.freeze({
    schedulesExecuted: schedules.length,
    mandatoryCount: MANDATORY_SHATTER_SCHEDULES.length,
    randomCount,
  });
}
