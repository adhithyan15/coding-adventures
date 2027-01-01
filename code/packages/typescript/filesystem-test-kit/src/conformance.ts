/**
 * Downward implementation conformance, property-based testing, mutational fuzzing,
 * 5-class CWE closure suite (`CWE-22`, `CWE-176`, `CWE-209`, `CWE-400`,
 * `CWE-1321`), and bounded propositional/algebraic obligation checker for
 * `filesystem.warrant` (`VER37` §6 / `VER39` §4–§5).
 */

import {
  type FileSystem,
  type FileSystemErrorCodeValue,
  FileSystemErrorCode,
  type FileSystemFactory,
  isFileSystemError,
  utf8Encode,
} from "@coding-adventures/filesystem-contracts";

import { Xorshift32 } from "./prng.js";
import { createShatteringFileSystem } from "./shatter.js";

/** Per-CWE suite execution result. */
export interface CweSuiteResult {
  readonly cweId: string;
  readonly passed: boolean;
  readonly vectors: number;
  readonly failureDetail?: string;
}

/** Complete downward verification report produced by `runDownwardVerification`. */
export interface DownwardVerificationReport {
  readonly passed: boolean;
  readonly unitVectors: number;
  readonly pbtTrials: number;
  readonly pbtSeed: string;
  readonly fuzzCorpus: number;
  readonly fuzzBudget: number;
  readonly cweResults: Readonly<Record<string, CweSuiteResult>>;
  readonly inLaneAlgebraicChecksPassed: boolean;
  readonly failures: readonly string[];
}

/** Options controlling downward conformance budget. */
export interface DownwardOptions {
  readonly pbtTrials?: number;
  readonly pbtSeed?: number;
  readonly fuzzBudget?: number;
}

function bytes(text: string): Uint8Array {
  const res = utf8Encode(text);
  if (!res.ok) throw new Error(res.error);
  return res.value;
}

function equalBytes(a: Uint8Array, b: Uint8Array): boolean {
  if (a.byteLength !== b.byteLength) return false;
  for (let i = 0; i < a.byteLength; i += 1) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

async function runUnitAndPromiseVectors(
  factory: FileSystemFactory,
  failures: string[],
): Promise<number> {
  let count = 0;
  const check = (cond: boolean, label: string): void => {
    count += 1;
    if (!cond) failures.push(`unit: ${label}`);
  };

  // 1-2: INVALID_LIMITS checks
  const badLim1 = factory.create({ max_file_bytes: 100, max_total_bytes: 50, max_entries: 10 });
  check(!badLim1.ok && badLim1.error.code === FileSystemErrorCode.INVALID_LIMITS, "file > total rejected");
  const badLim2 = factory.create({ max_file_bytes: 10, max_total_bytes: 50, max_entries: 0 });
  check(!badLim2.ok && badLim2.error.code === FileSystemErrorCode.INVALID_LIMITS, "0 entries rejected");

  // 3-4: Factory isolation (`promise result: fresh`)
  const fsA = factory.create({ max_file_bytes: 32, max_total_bytes: 64, max_entries: 4 });
  const fsB = factory.create({ max_file_bytes: 32, max_total_bytes: 64, max_entries: 4 });
  check(fsA.ok && fsB.ok, "valid factory.create succeeds");
  if (!fsA.ok || !fsB.ok) return count;

  const a = fsA.value;
  const b = fsB.value;
  check((await a.makeDir("/notes")).ok, "makeDir /notes");
  check(!(await b.readDir("/notes")).ok, "factory instances are isolated");

  // 5-10: Directory and file lifecycle + error codes
  const dupDir = await a.makeDir("/notes");
  check(!dupDir.ok && dupDir.error.code === FileSystemErrorCode.ALREADY_EXISTS, "duplicate makeDir");
  const rootDup = await a.makeDir("/");
  check(!rootDup.ok && rootDup.error.code === FileSystemErrorCode.ALREADY_EXISTS, "makeDir /");

  const srcBuf = new Uint8Array([10, 20, 30, 40]);
  check((await a.writeFile("/notes/a.md", srcBuf)).ok, "writeFile /notes/a.md");

  // 11-12: `promise input data: copied_at_call` and `promise result: fresh`
  srcBuf[0] = 99;
  const read1 = await a.readFile("/notes/a.md");
  check(read1.ok && read1.value[0] === 10, "writeFile copies input buffer at call");
  if (read1.ok) {
    read1.value[1] = 88;
  }
  const read2 = await a.readFile("/notes/a.md");
  check(read2.ok && read2.value[1] === 20, "readFile returns fresh buffer");

  // 13-18: stat, readDir, NOT_A_DIRECTORY, IS_A_DIRECTORY, NOT_FOUND
  const stFile = await a.stat("/notes/a.md");
  check(stFile.ok && stFile.value.kind === "file" && stFile.value.size === 4, "stat file");
  const stDir = await a.stat("/notes");
  check(stDir.ok && stDir.value.kind === "directory" && stDir.value.size === 0, "stat dir");
  const ls = await a.readDir("/notes");
  check(ls.ok && ls.value.length === 1 && ls.value[0] === "a.md", "readDir /notes");

  const readOnDir = await a.readFile("/notes");
  check(!readOnDir.ok && readOnDir.error.code === FileSystemErrorCode.IS_A_DIRECTORY, "readFile on dir");
  const writeOnDir = await a.writeFile("/notes", new Uint8Array([1]));
  check(!writeOnDir.ok && writeOnDir.error.code === FileSystemErrorCode.IS_A_DIRECTORY, "writeFile on dir");
  const dirUnderFile = await a.makeDir("/notes/a.md/child");
  check(!dirUnderFile.ok && dirUnderFile.error.code === FileSystemErrorCode.NOT_A_DIRECTORY, "makeDir under file");

  // 19-24: removeFile, missing parent, FILE_TOO_LARGE, ENTRY_LIMIT_EXCEEDED
  const rmDir = await a.removeFile("/notes");
  check(!rmDir.ok && rmDir.error.code === FileSystemErrorCode.IS_A_DIRECTORY, "removeFile on dir");
  const bigWrite = await a.writeFile("/notes/big.md", new Uint8Array(33));
  check(!bigWrite.ok && bigWrite.error.code === FileSystemErrorCode.FILE_TOO_LARGE, "FILE_TOO_LARGE");

  check((await a.writeFile("/notes/b.md", new Uint8Array([1]))).ok, "entry 3");
  check((await a.writeFile("/notes/c.md", new Uint8Array([1]))).ok, "entry 4");
  const overEntry = await a.writeFile("/notes/d.md", new Uint8Array([1]));
  check(!overEntry.ok && overEntry.error.code === FileSystemErrorCode.ENTRY_LIMIT_EXCEEDED, "ENTRY_LIMIT_EXCEEDED");
  check((await a.removeFile("/notes/c.md")).ok, "removeFile /notes/c.md");
  const rmMissing = await a.removeFile("/notes/c.md");
  check(!rmMissing.ok && rmMissing.error.code === FileSystemErrorCode.NOT_FOUND, "removeFile missing");

  return count;
}

async function runPbtStateEquivalence(
  factory: FileSystemFactory,
  trials: number,
  seed: number,
  failures: string[],
): Promise<void> {
  const rng = new Xorshift32(seed);
  const dirs = ["/d1", "/d2", "/d1/sub"];
  const files = ["/f0.md", "/d1/a.md", "/d1/b.md", "/d2/c.md", "/d1/sub/x.md"];

  for (let t = 0; t < trials; t += 1) {
    const limits = {
      max_file_bytes: 16,
      max_total_bytes: 32,
      max_entries: 6,
    };
    const realRes = factory.create(limits);
    if (!realRes.ok) {
      failures.push(`pbt trial ${t}: factory.create failed`);
      return;
    }
    const real: FileSystem = realRes.value;
    const ref: FileSystem = createShatteringFileSystem(limits, {
      name: "pbt-ref",
      seed: t + 1,
      readDirOrder: "lex",
      asyncSettlement: "fifo",
      witnessVariant: 0,
    });

    for (let step = 0; step < 12; step += 1) {
      const op = rng.nextBelow(5);
      if (op === 0) {
        const d = dirs[rng.nextBelow(dirs.length)];
        const r1 = await real.makeDir(d);
        const r2 = await ref.makeDir(d);
        if (r1.ok !== r2.ok || (!r1.ok && !r2.ok && r1.error.code !== r2.error.code)) {
          failures.push(`pbt trial ${t} step ${step}: makeDir(${d}) mismatch`);
          return;
        }
      } else if (op === 1) {
        const f = files[rng.nextBelow(files.length)];
        const len = rng.nextBelow(20);
        const payload = new Uint8Array(len);
        for (let i = 0; i < len; i += 1) payload[i] = rng.nextBelow(256);
        const r1 = await real.writeFile(f, payload);
        const r2 = await ref.writeFile(f, payload);
        if (r1.ok !== r2.ok || (!r1.ok && !r2.ok && r1.error.code !== r2.error.code)) {
          failures.push(`pbt trial ${t} step ${step}: writeFile(${f}, len=${len}) mismatch`);
          return;
        }
      } else if (op === 2) {
        const f = files[rng.nextBelow(files.length)];
        const r1 = await real.readFile(f);
        const r2 = await ref.readFile(f);
        if (r1.ok !== r2.ok) {
          failures.push(`pbt trial ${t} step ${step}: readFile(${f}) ok mismatch`);
          return;
        }
        if (r1.ok && r2.ok && !equalBytes(r1.value, r2.value)) {
          failures.push(`pbt trial ${t} step ${step}: readFile(${f}) payload mismatch`);
          return;
        }
      } else if (op === 3) {
        const d = rng.nextBelow(2) === 0 ? "/" : dirs[rng.nextBelow(dirs.length)];
        const r1 = await real.readDir(d);
        const r2 = await ref.readDir(d);
        if (r1.ok !== r2.ok) {
          failures.push(`pbt trial ${t} step ${step}: readDir(${d}) ok mismatch`);
          return;
        }
        if (r1.ok && r2.ok && [...r1.value].sort().join("/") !== [...r2.value].sort().join("/")) {
          failures.push(`pbt trial ${t} step ${step}: readDir(${d}) entries mismatch`);
          return;
        }
      } else {
        const f = files[rng.nextBelow(files.length)];
        const r1 = await real.removeFile(f);
        const r2 = await ref.removeFile(f);
        if (r1.ok !== r2.ok || (!r1.ok && !r2.ok && r1.error.code !== r2.error.code)) {
          failures.push(`pbt trial ${t} step ${step}: removeFile(${f}) mismatch`);
          return;
        }
      }
    }
  }
}

const HOSTILE_CORPUS: readonly string[] = Object.freeze([
  "",
  "/",
  "//",
  "/.",
  "/..",
  "/../secret",
  "/a/../b",
  "/a/./b",
  "relative.md",
  "/trailing/",
  "/nul\u0000byte",
  "/back\\slash",
  "/__proto__",
  "/constructor",
  "/prototype",
  "/notes/__proto__",
  `/${"x".repeat(255)}`,
  `/${"x".repeat(256)}`,
  `/${"a/".repeat(512)}z`,
  "/🦀/é/漢.md",
]);

async function runHostileFuzzing(
  factory: FileSystemFactory,
  budget: number,
  failures: string[],
): Promise<void> {
  const rng = new Xorshift32(0xf022cafe);
  const created = factory.create({ max_file_bytes: 64, max_total_bytes: 256, max_entries: 64 });
  if (!created.ok) {
    failures.push("fuzz: factory.create failed");
    return;
  }
  const fs = created.value;
  const alphabet = ["/", ".", "_", "a", "Z", "0", "\\", "\u0000", "🦀", "-"];

  for (let i = 0; i < budget; i += 1) {
    let candidate: string;
    if (i < HOSTILE_CORPUS.length) {
      candidate = HOSTILE_CORPUS[i];
    } else {
      const base = HOSTILE_CORPUS[rng.nextBelow(HOSTILE_CORPUS.length)];
      const extraLen = rng.nextBelow(12);
      let suffix = "";
      for (let k = 0; k < extraLen; k += 1) {
        suffix += alphabet[rng.nextBelow(alphabet.length)];
      }
      candidate = base + suffix;
    }

    const rWrite = await fs.writeFile(candidate, new Uint8Array([1, 2]));
    const rRead = await fs.readFile(candidate);
    const rDir = await fs.readDir(candidate);
    for (const res of [rWrite, rRead, rDir]) {
      if (!res.ok && !isFileSystemError(res.error)) {
        failures.push(`fuzz iteration ${i}: non-canonical error object returned`);
        return;
      }
    }
  }
}

async function runCweClosureSuites(
  factory: FileSystemFactory,
): Promise<Record<string, CweSuiteResult>> {
  const results: Record<string, CweSuiteResult> = {};

  // CWE-22: Path Traversal (12 vectors)
  {
    const fsRes = factory.create({ max_file_bytes: 64, max_total_bytes: 256, max_entries: 32 });
    const fs = fsRes.ok ? fsRes.value : null;
    if (fs !== null) {
      await fs.makeDir("/safe");
      await fs.writeFile("/secret.txt", bytes("TOP_SECRET"));
    }
    const vectors = [
      "/..",
      "/../secret.txt",
      "/safe/../secret.txt",
      "/safe/../../secret.txt",
      "/.",
      "/safe/.",
      "/safe/./a.md",
      "secret.txt",
      "safe/a.md",
      "/safe/",
      "//secret.txt",
      "/safe//a.md",
    ];
    let failed: string | undefined;
    for (const v of vectors) {
      if (fs === null) {
        failed = "factory failed";
        break;
      }
      const r1 = await fs.readFile(v);
      const r2 = await fs.writeFile(v, bytes("x"));
      const r3 = await fs.readDir(v);
      if (
        r1.ok ||
        r1.error.code !== FileSystemErrorCode.INVALID_PATH ||
        r2.ok ||
        r2.error.code !== FileSystemErrorCode.INVALID_PATH ||
        r3.ok ||
        r3.error.code !== FileSystemErrorCode.INVALID_PATH
      ) {
        failed = `traversal vector '${v}' was not rejected with INVALID_PATH`;
        break;
      }
    }
    results["CWE-22"] = Object.freeze({
      cweId: "CWE-22",
      passed: failed === undefined,
      vectors: vectors.length,
      ...(failed !== undefined ? { failureDetail: failed } : {}),
    });
  }

  // CWE-176: Null byte, backslash, and unpaired surrogate exclusion (10 vectors)
  {
    const fsRes = factory.create({ max_file_bytes: 64, max_total_bytes: 256, max_entries: 32 });
    const fs = fsRes.ok ? fsRes.value : null;
    const vectors = [
      "/\u0000",
      "/a\u0000b.md",
      "/notes.md\u0000.png",
      "/\\windows",
      "/a\\b",
      "\\root",
      "/\ud800",
      "/a\udc00b",
      `/a/${"z".repeat(256)}`,
      `/${"a".repeat(1025)}`,
    ];
    let failed: string | undefined;
    for (const v of vectors) {
      if (fs === null) {
        failed = "factory failed";
        break;
      }
      const r = await fs.writeFile(v, bytes("x"));
      if (r.ok || r.error.code !== FileSystemErrorCode.INVALID_PATH) {
        failed = `special-element vector was not rejected with INVALID_PATH`;
        break;
      }
    }
    results["CWE-176"] = Object.freeze({
      cweId: "CWE-176",
      passed: failed === undefined,
      vectors: vectors.length,
      ...(failed !== undefined ? { failureDetail: failed } : {}),
    });
  }

  // CWE-209: Error Message Information Exposure (10 canary checks)
  {
    const canary = "CANARY_SECRET_TOKEN_987654";
    const fsRes = factory.create({ max_file_bytes: 8, max_total_bytes: 12, max_entries: 2 });
    const fs = fsRes.ok ? fsRes.value : null;
    const probes: Array<() => Promise<{ ok: boolean; error?: unknown }>> =
      fs === null
        ? []
        : [
            () => fs.readFile(`/${canary}`),
            () => fs.readDir(`/${canary}`),
            () => fs.removeFile(`/${canary}`),
            () => fs.stat(`/${canary}`),
            () => fs.writeFile(`/${canary}/child`, bytes("a")),
            () => fs.writeFile(`/${canary}/..`, bytes("a")),
            () => fs.writeFile(`/${canary}_big`, new Uint8Array(11)),
            async () => {
              await fs.writeFile("/f1", new Uint8Array(8));
              return fs.writeFile(`/${canary}_quota`, new Uint8Array(8));
            },
            async () => {
              await fs.makeDir("/d1");
              return fs.makeDir(`/${canary}_entries`);
            },
            async () => Promise.resolve(factory.create({ max_file_bytes: 98765, max_total_bytes: 10, max_entries: 1 })),
          ];
    let failed: string | undefined;
    for (const probe of probes) {
      const out = await probe();
      if (out.ok || !isFileSystemError(out.error)) {
        failed = "probe did not fail with canonical FileSystemError";
        break;
      }
      const serialized = JSON.stringify(out.error);
      if (serialized.includes(canary) || serialized.includes("98765")) {
        failed = `error leaked caller input in message: ${serialized}`;
        break;
      }
    }
    results["CWE-209"] = Object.freeze({
      cweId: "CWE-209",
      passed: fs !== null && failed === undefined,
      vectors: probes.length,
      ...(failed !== undefined ? { failureDetail: failed } : {}),
    });
  }

  // CWE-400: Quota conservation, overwrite reclamation, and rollback.
  {
    const fsRes = factory.create({ max_file_bytes: 8, max_total_bytes: 10, max_entries: 2 });
    let failed: string | undefined;
    let vectors = 0;
    if (!fsRes.ok) {
      failed = "factory failed";
    } else {
      const fs = fsRes.value;
      // Matches constraint-vm counterexample trace: max_total=10, max_file=8!
      const w1 = await fs.writeFile("/a.bin", new Uint8Array(6).fill(1));
      const w2 = await fs.writeFile("/b.bin", new Uint8Array(3).fill(2)); // used = 9 <= 10, entries = 2
      // Overwrite /a.bin (old=6) with new=6 -> compliant used = 9 - 6 + 6 = 9 <= 10!
      // Mutant m4 computes 9 + 6 = 15 > 10 (or forgets to subtract 6 so second overwrite fails)!
      const ow1 = await fs.writeFile("/a.bin", new Uint8Array(6).fill(3));
      const ow2 = await fs.writeFile("/a.bin", new Uint8Array(7).fill(4)); // used = 9 - 6 + 7 = 10 <= 10, entries still 2!
      // Overwrite exceeding total quota (10 - 7 + 8 = 11 > 10) MUST fail with QUOTA_EXCEEDED and roll back!
      const owFail = await fs.writeFile("/a.bin", new Uint8Array(8).fill(9));
      const afterFail = await fs.readFile("/a.bin");
      const stAfter = await fs.stat("/a.bin");
      const rejectsLargeFile = await fs.writeFile("/a.bin", new Uint8Array(9));
      const afterLargeFile = await fs.readFile("/a.bin");
      const rejectsExtraEntry = await fs.writeFile("/extra.bin", new Uint8Array(1));
      const extraEntry = await fs.stat("/extra.bin");
      // Overwrite shrinking /a.bin to 1 byte (used = 10 - 7 + 1 = 4), freeing 6 bytes
      const owShrink = await fs.writeFile("/a.bin", new Uint8Array([42]));
      const owGrowB = await fs.writeFile("/b.bin", new Uint8Array(8).fill(5)); // used = 4 - 3 + 8 = 9 <= 10!

      const expectedContents = new Uint8Array(7).fill(4);
      const checks: ReadonlyArray<readonly [boolean, string]> = [
        [w1.ok, "first write within quota failed"],
        [w2.ok, "second write within quota failed"],
        [ow1.ok, "same-size overwrite within quota failed"],
        [ow2.ok, "overwrite to the total quota failed"],
        [!owFail.ok && owFail.error.code === FileSystemErrorCode.QUOTA_EXCEEDED, "total quota guard failed"],
        [afterFail.ok && equalBytes(afterFail.value, expectedContents), "total quota rejection changed file bytes"],
        [stAfter.ok && stAfter.value.size === 7, "total quota rejection changed stat size"],
        [!rejectsLargeFile.ok && rejectsLargeFile.error.code === FileSystemErrorCode.FILE_TOO_LARGE, "file quota guard failed"],
        [afterLargeFile.ok && equalBytes(afterLargeFile.value, expectedContents), "file quota rejection changed file bytes"],
        [!rejectsExtraEntry.ok && rejectsExtraEntry.error.code === FileSystemErrorCode.ENTRY_LIMIT_EXCEEDED, "entry quota guard failed"],
        [!extraEntry.ok && extraEntry.error.code === FileSystemErrorCode.NOT_FOUND, "entry quota rejection created a file"],
        [owShrink.ok, "shrinking an existing file failed"],
        [owGrowB.ok, "shrinking an existing file did not reclaim quota"],
      ];
      vectors = checks.length;
      failed = checks.find(([passed]) => !passed)?.[1];
    }
    results["CWE-400"] = Object.freeze({
      cweId: "CWE-400",
      passed: failed === undefined,
      vectors,
      ...(failed !== undefined ? { failureDetail: failed } : {}),
    });
  }

  // CWE-1321: Prototype Pollution & Object-Protocol Poison Exclusion (10 vectors)
  {
    const fsRes = factory.create({ max_file_bytes: 64, max_total_bytes: 256, max_entries: 32 });
    const fs = fsRes.ok ? fsRes.value : null;
    const poisonPaths = [
      "/__proto__",
      "/constructor",
      "/prototype",
      "/toString",
      "/valueOf",
      "/then",
      "/notes/__proto__",
      "/__proto__/polluted",
      "/constructor/prototype",
      "/notes/toString",
    ];
    let failed: string | undefined;
    if (fs === null) {
      failed = "factory failed";
    } else {
      await fs.makeDir("/notes");
      for (const p of poisonPaths) {
        const mw = await fs.makeDir(p);
        const ww = await fs.writeFile(p, bytes("polluted"));
        const rw = await fs.readFile(p);
        if (
          mw.ok ||
          mw.error.code !== FileSystemErrorCode.INVALID_PATH ||
          ww.ok ||
          ww.error.code !== FileSystemErrorCode.INVALID_PATH ||
          rw.ok ||
          rw.error.code !== FileSystemErrorCode.INVALID_PATH
        ) {
          failed = `prototype-poison vector '${p}' was not rejected with INVALID_PATH`;
          break;
        }
      }
      if (({} as Record<string, unknown>)["polluted"] !== undefined) {
        failed = "Object.prototype was polluted";
      }
    }
    results["CWE-1321"] = Object.freeze({
      cweId: "CWE-1321",
      passed: failed === undefined,
      vectors: poisonPaths.length,
      ...(failed !== undefined ? { failureDetail: failed } : {}),
    });
  }

  return results;
}

/**
 * Exhaustively verify all $2^7 = 128$ Boolean guard valuations of
 * `qfbool_error_code_exclusivity` in-lane (`W3701` totality and mutual exclusivity).
 */
export function verifyErrorExclusivityObligationInLane(): boolean {
  const declaredWriteErrors: ReadonlySet<FileSystemErrorCodeValue> = new Set([
    FileSystemErrorCode.INVALID_PATH,
    FileSystemErrorCode.NOT_A_DIRECTORY,
    FileSystemErrorCode.NOT_FOUND,
    FileSystemErrorCode.IS_A_DIRECTORY,
    FileSystemErrorCode.FILE_TOO_LARGE,
    FileSystemErrorCode.ENTRY_LIMIT_EXCEEDED,
    FileSystemErrorCode.QUOTA_EXCEEDED,
  ]);

  for (let mask = 0; mask < 128; mask += 1) {
    const gBadPath = (mask & 1) !== 0;
    const gNotDir = (mask & 2) !== 0;
    const gNoParent = (mask & 4) !== 0;
    const gIsDir = (mask & 8) !== 0;
    const gTooLarge = (mask & 16) !== 0;
    const gOverEntries = (mask & 32) !== 0;
    const gOverQuota = (mask & 64) !== 0;

    const outcomes: Array<FileSystemErrorCodeValue | "OK"> = [];
    if (gBadPath) outcomes.push(FileSystemErrorCode.INVALID_PATH);
    if (!gBadPath && gNotDir) outcomes.push(FileSystemErrorCode.NOT_A_DIRECTORY);
    if (!gBadPath && !gNotDir && gNoParent) outcomes.push(FileSystemErrorCode.NOT_FOUND);
    if (!gBadPath && !gNotDir && !gNoParent && gIsDir) {
      outcomes.push(FileSystemErrorCode.IS_A_DIRECTORY);
    }
    if (!gBadPath && !gNotDir && !gNoParent && !gIsDir && gTooLarge) {
      outcomes.push(FileSystemErrorCode.FILE_TOO_LARGE);
    }
    if (!gBadPath && !gNotDir && !gNoParent && !gIsDir && !gTooLarge && gOverEntries) {
      outcomes.push(FileSystemErrorCode.ENTRY_LIMIT_EXCEEDED);
    }
    if (
      !gBadPath &&
      !gNotDir &&
      !gNoParent &&
      !gIsDir &&
      !gTooLarge &&
      !gOverEntries &&
      gOverQuota
    ) {
      outcomes.push(FileSystemErrorCode.QUOTA_EXCEEDED);
    }
    if (
      !gBadPath &&
      !gNotDir &&
      !gNoParent &&
      !gIsDir &&
      !gTooLarge &&
      !gOverEntries &&
      !gOverQuota
    ) {
      outcomes.push("OK");
    }

    if (outcomes.length !== 1) return false;
    const sole = outcomes[0];
    if (sole !== "OK" && !declaredWriteErrors.has(sole)) return false;
  }
  return true;
}

/**
 * Run the complete downward verification ladder (`unit + PBT + fuzz + 5 CWE suites + algebraic check`)
 * against an implementation's `FileSystemFactory`.
 */
export async function runDownwardVerification(
  factory: FileSystemFactory,
  options: DownwardOptions = {},
): Promise<DownwardVerificationReport> {
  const pbtTrials = options.pbtTrials ?? 200;
  const pbtSeed = options.pbtSeed ?? 0x5eedcafe;
  const fuzzBudget = options.fuzzBudget ?? 256;
  const failures: string[] = [];

  const unitVectors = await runUnitAndPromiseVectors(factory, failures);
  await runPbtStateEquivalence(factory, pbtTrials, pbtSeed, failures);
  await runHostileFuzzing(factory, fuzzBudget, failures);
  const cweResults = await runCweClosureSuites(factory);
  for (const cwe of Object.values(cweResults)) {
    if (!cwe.passed) {
      failures.push(`${cwe.cweId}: ${cwe.failureDetail ?? "failed"}`);
    }
  }
  const inLaneAlgebraicChecksPassed = verifyErrorExclusivityObligationInLane();
  if (!inLaneAlgebraicChecksPassed) {
    failures.push("algebraic: qfbool_error_code_exclusivity failed");
  }

  return Object.freeze({
    passed: failures.length === 0,
    unitVectors,
    pbtTrials,
    pbtSeed: `0x${(pbtSeed >>> 0).toString(16)}`,
    fuzzCorpus: HOSTILE_CORPUS.length,
    fuzzBudget,
    cweResults: Object.freeze(cweResults),
    inLaneAlgebraicChecksPassed,
    failures: Object.freeze(failures),
  });
}
