/**
 * Reproducible TypeScript experiment runner for VER39 / Zenodo v1 (`E1`, `E2`, `E3-TS`, `E4`).
 *
 * Executes live positive and negative controls against the compiled artifacts of:
 *   - `@coding-adventures/filesystem-contracts`
 *   - `@coding-adventures/filesystem-test-kit`
 *   - `@coding-adventures/filesystem-memory-implementation`
 *   - `@coding-adventures/note-index`
 *   - `@coding-adventures/note-index-composition`
 * and prints deterministic JSON metrics to stdout.
 */

import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { performance } from "node:perf_hooks";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(HERE, "../../../../..");
const TS_PKGS = join(REPO_ROOT, "code/packages/typescript");

const contracts = await import(join(TS_PKGS, "filesystem-contracts/dist/index.js"));
const testKit = await import(join(TS_PKGS, "filesystem-test-kit/dist/index.js"));
const memImpl = await import(join(TS_PKGS, "filesystem-memory-implementation/dist/index.js"));
const noteIndex = await import(join(TS_PKGS, "note-index/dist/index.js"));
const composition = await import(join(TS_PKGS, "note-index-composition/dist/index.js"));

function median(nums) {
  const sorted = [...nums].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 0 ? (sorted[mid - 1] + sorted[mid]) / 2 : sorted[mid];
}

function p99(nums) {
  const sorted = [...nums].sort((a, b) => a - b);
  const idx = Math.min(sorted.length - 1, Math.floor(sorted.length * 0.99));
  return sorted[idx];
}

// ---------------------------------------------------------------------------
// E1: Upward Anti-Hyrum Shattering (6 mandatory + 64 random = 70 schedules)
// ---------------------------------------------------------------------------
async function runE1() {
  const subjects = [
    {
      id: "compliant_note_index",
      description: "Compliant buildNoteIndex (sorts titles, awaits writes, parses ATX headings)",
      expectPass: true,
      fn: async ({ fs, schedule }) => {
        await fs.makeDir("/notes");
        await fs.writeFile(
          "/notes/z.md",
          testKit.renderMarkdownWitness("Zeta", "body", schedule.witnessVariant),
        );
        await fs.writeFile(
          "/notes/a.md",
          testKit.renderMarkdownWitness("Alpha", "body", schedule.witnessVariant),
        );
        const view = contracts.attenuateToReadView(fs);
        const res = await noteIndex.buildNoteIndex(view, "/notes");
        if (!res.ok || res.value[0] !== "Alpha" || res.value[1] !== "Zeta") {
          throw new Error("unexpected index result");
        }
      },
    },
    {
      id: "hyrum_readdir_order_caller",
      description: "Caller omitting .sort() and assuming insertion readDir order",
      expectPass: false,
      fn: async ({ fs, schedule }) => {
        await fs.makeDir("/notes");
        await fs.writeFile(
          "/notes/z.md",
          testKit.renderMarkdownWitness("Zeta", "body", schedule.witnessVariant),
        );
        await fs.writeFile(
          "/notes/a.md",
          testKit.renderMarkdownWitness("Alpha", "body", schedule.witnessVariant),
        );
        const ls = await fs.readDir("/notes");
        if (!ls.ok || ls.value[0] !== "z.md" || ls.value[1] !== "a.md") {
          throw new Error(`assumed insertion order [z.md, a.md], got [${ls.ok ? ls.value.join(", ") : "err"}]`);
        }
      },
    },
    {
      id: "hyrum_unawaited_write_caller",
      description: "Caller firing unawaited writeFile concurrent with readFile",
      expectPass: false,
      fn: async ({ fs }) => {
        const pWrite = fs.writeFile("/race.md", contracts.utf8Encode("# Race\n").value);
        const pRead = fs.readFile("/race.md");
        const [, rRead] = await Promise.all([pWrite, pRead]);
        if (!rRead.ok) {
          throw new Error("assumed concurrent readFile linearizes after unawaited writeFile");
        }
      },
    },
    {
      id: "hyrum_fake_byte_offset_caller",
      description: "Caller slicing fixed byte offset [2..7] instead of parsing Markdown heading",
      expectPass: false,
      fn: async ({ fs, schedule }) => {
        await fs.writeFile(
          "/a.md",
          testKit.renderMarkdownWitness("Alpha", "body", schedule.witnessVariant),
        );
        const rf = await fs.readFile("/a.md");
        const raw = contracts.utf8Decode(rf.value).value;
        if (raw.slice(2, 7) !== "Alpha") {
          throw new Error(`assumed fixed fake template '# Alpha\\n', got ${JSON.stringify(raw.slice(0, 14))}`);
        }
      },
    },
  ];

  // Also count per-schedule detection frequency across all 70 schedules individually
  const seedGen = new testKit.Xorshift32(0x51a77e21);
  const modes = ["insertion", "lex", "reverse_lex", "seeded_shuffle"];
  const settlements = ["fifo", "latest_first"];
  const all70 = [...testKit.MANDATORY_SHATTER_SCHEDULES];
  for (let i = 0; i < 64; i += 1) {
    const s = seedGen.nextU32();
    all70.push({
      name: `random-seed-${i}`,
      seed: s,
      readDirOrder: modes[s % modes.length],
      asyncSettlement: settlements[(s >>> 2) % settlements.length],
      witnessVariant: (s >>> 4) % 3,
    });
  }

  const results = [];
  for (const subj of subjects) {
    let mandatoryFailures = 0;
    let randomFailures = 0;
    for (let idx = 0; idx < all70.length; idx += 1) {
      const sched = all70[idx];
      const fs = testKit.createShatteringFileSystem(
        { max_file_bytes: 65536, max_total_bytes: 262144, max_entries: 256 },
        sched,
      );
      try {
        await subj.fn({ fs, schedule: sched });
      } catch {
        if (idx < 6) mandatoryFailures += 1;
        else randomFailures += 1;
      }
    }

    const t0 = performance.now();
    let caughtBy = null;
    try {
      await testKit.runAgainstShatteringDoubles(subj.fn, { randomSeeds: 64 });
    } catch (err) {
      caughtBy = {
        scheduleName: err.scheduleName,
        seedHex: `0x${err.seed.toString(16)}`,
        dimension: err.dimension,
      };
    }
    const elapsedMs = performance.now() - t0;
    if (subj.expectPass && caughtBy !== null) {
      throw new Error(`E1 compliant caller unexpectedly failed: ${JSON.stringify(caughtBy)}`);
    }
    if (!subj.expectPass && caughtBy === null) {
      throw new Error(`E1 buggy caller ${subj.id} was not caught!`);
    }
    results.push({
      id: subj.id,
      description: subj.description,
      suiteCaught: caughtBy !== null,
      firstFailure: caughtBy,
      mandatorySchedulesFailed: `${mandatoryFailures}/6`,
      randomSchedulesFailed: `${randomFailures}/64`,
      totalSchedulesFailed: `${mandatoryFailures + randomFailures}/70`,
      elapsedMs: Number(elapsedMs.toFixed(3)),
    });
  }
  return results;
}

// ---------------------------------------------------------------------------
// E2: Compile-Time & Runtime Capability-Projected Partial Views
// ---------------------------------------------------------------------------
function runE2() {
  const factory = memImpl.createMemoryFileSystemFactory();
  const fullFs = factory.create({ max_file_bytes: 1024, max_total_bytes: 4096, max_entries: 16 }).value;
  const readView = contracts.attenuateToReadView(fullFs);
  const writeSeedView = contracts.attenuateToWriteSeedView(fullFs);
  const seedFactoryView = contracts.attenuateToSeedView(factory);

  const fullOps = Object.keys(fullFs).sort();
  const readOps = Object.keys(readView).sort();
  const writeSeedOps = Object.keys(writeSeedView).sort();
  const seedFactoryOps = Object.keys(seedFactoryView).sort();

  // Static tsc --noEmit verification of 5 forbidden ungranted calls
  const scratch = mkdtempSync(join(tmpdir(), "ver39-e2-"));
  let staticErrorsCaught = 0;
  try {
    const probePath = join(scratch, "probe.ts");
    const contractsDts = join(TS_PKGS, "filesystem-contracts/dist/index.d.ts");
    writeFileSync(
      probePath,
      [
        `import type { FileSystemReadView, FileSystemWriteSeedView } from ${JSON.stringify(contractsDts)};`,
        `export async function forbiddenCalls(r: FileSystemReadView, w: FileSystemWriteSeedView) {`,
        `  await r.writeFile("/a.md", new Uint8Array([1]));`,
        `  await r.makeDir("/d");`,
        `  await r.removeFile("/a.md");`,
        `  await r.stat("/a.md");`,
        `  await w.readFile("/a.md");`,
        `}`,
      ].join("\n"),
      "utf-8",
    );
    const tscBin = join(TS_PKGS, "filesystem-contracts/node_modules/typescript/bin/tsc");
    try {
      execFileSync(
        process.execPath,
        [tscBin, "--noEmit", "--strict", "--target", "ES2022", "--moduleResolution", "bundler", probePath],
        { encoding: "utf-8", stdio: "pipe" },
      );
    } catch (tscErr) {
      const stdout = String(tscErr.stdout ?? "");
      staticErrorsCaught = (stdout.match(/error TS2339/g) ?? []).length;
    }
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
  if (staticErrorsCaught !== 5) {
    throw new Error(`E2 expected 5 static TS2339 errors on ungranted view ops, got ${staticErrorsCaught}`);
  }

  let mutationBlocked = false;
  try {
    readView.writeFile = async () => ({ ok: true, value: undefined });
  } catch {
    mutationBlocked = true;
  }

  return {
    fullPortOps: fullOps,
    views: [
      {
        view: "FileSystemReadView",
        exposedOps: readOps,
        authorityReductionPct: Number(((1 - readOps.length / fullOps.length) * 100).toFixed(1)),
        nullPrototype: Object.getPrototypeOf(readView) === null,
        frozen: Object.isFrozen(readView),
        ungrantedUndefined:
          readView.writeFile === undefined &&
          readView.makeDir === undefined &&
          readView.removeFile === undefined &&
          readView.stat === undefined,
        runtimeAttachBlocked: mutationBlocked,
      },
      {
        view: "FileSystemWriteSeedView",
        exposedOps: writeSeedOps,
        authorityReductionPct: Number(((1 - writeSeedOps.length / fullOps.length) * 100).toFixed(1)),
        nullPrototype: Object.getPrototypeOf(writeSeedView) === null,
        frozen: Object.isFrozen(writeSeedView),
        ungrantedUndefined:
          writeSeedView.readFile === undefined &&
          writeSeedView.readDir === undefined &&
          writeSeedView.removeFile === undefined &&
          writeSeedView.stat === undefined,
      },
      {
        view: "FileSystemSeedView",
        exposedOps: seedFactoryOps,
        nullPrototype: Object.getPrototypeOf(seedFactoryView) === null,
        frozen: Object.isFrozen(seedFactoryView),
      },
    ],
    staticForbiddenCallsRejected: `${staticErrorsCaught}/5`,
  };
}

// ---------------------------------------------------------------------------
// E3 (TypeScript half): Compliant Implementation vs. 4 Defective CWE Mutants
// ---------------------------------------------------------------------------
async function runE3Ts() {
  const realFactory = memImpl.createMemoryFileSystemFactory();

  // m1: Plain JS object directory map susceptible to __proto__ / constructor keys (CWE-1321)
  const m1ProtoFactory = {
    create(lim) {
      const base = realFactory.create(lim);
      if (!base.ok) return base;
      const inner = base.value;
      const plainObj = {};
      return contracts.ok({
        ...inner,
        async writeFile(p, d) {
          if (p.includes("__proto__") || p.includes("constructor")) {
            plainObj[p.slice(1)] = d;
            return contracts.ok(undefined);
          }
          return inner.writeFile(p, d);
        },
      });
    },
  };

  // m2: Naive string path resolver allowing `..` traversal (CWE-22)
  const m2TraversalFactory = {
    create(lim) {
      const base = realFactory.create(lim);
      if (!base.ok) return base;
      const inner = base.value;
      return contracts.ok({
        ...inner,
        async readFile(p) {
          if (p.includes("..")) {
            const collapsed = p.replace(/\/[^/]+\/\.\./g, "") || "/";
            return inner.readFile(collapsed);
          }
          return inner.readFile(p);
        },
      });
    },
  };

  // m3: Error message echoes raw caller path / secret token (CWE-209)
  const m3LeakFactory = {
    create(lim) {
      const base = realFactory.create(lim);
      if (!base.ok) return base;
      const inner = base.value;
      return contracts.ok({
        ...inner,
        async readFile(p) {
          const r = await inner.readFile(p);
          if (!r.ok) {
            return contracts.err({
              kind: "FileSystemError",
              code: 1,
              name: "NOT_FOUND",
              message: `File not found at path: ${p}`,
            });
          }
          return r;
        },
      });
    },
  };

  // m4: Overwrite quota bug (`usedBytes + newBytes` without subtracting `oldBytes`, CWE-400)
  const m4QuotaFactory = {
    create(lim) {
      const base = realFactory.create(lim);
      if (!base.ok) return base;
      const inner = base.value;
      let monotonicBytes = 0;
      return contracts.ok({
        ...inner,
        async writeFile(p, d) {
          if (monotonicBytes + d.byteLength > lim.max_total_bytes) {
            return contracts.err(
              contracts.makeFileSystemError(contracts.FileSystemErrorCode.QUOTA_EXCEEDED),
            );
          }
          const r = await inner.writeFile(p, d);
          if (r.ok) monotonicBytes += d.byteLength;
          return r;
        },
      });
    },
  };

  const targets = [
    { id: "compliant_memory_fs", targetCwe: "NONE (sealed baseline)", factory: realFactory, expectPass: true },
    { id: "mutant_m1_proto_store", targetCwe: "CWE-1321", factory: m1ProtoFactory, expectPass: false },
    { id: "mutant_m2_dotdot_collapse", targetCwe: "CWE-22", factory: m2TraversalFactory, expectPass: false },
    { id: "mutant_m3_error_path_echo", targetCwe: "CWE-209", factory: m3LeakFactory, expectPass: false },
    { id: "mutant_m4_naive_overwrite_quota", targetCwe: "CWE-400", factory: m4QuotaFactory, expectPass: false },
  ];

  const rows = [];
  for (const t of targets) {
    const t0 = performance.now();
    const rep = await testKit.runDownwardVerification(t.factory, {
      pbtTrials: 200,
      pbtSeed: 0x5eedcafe,
      fuzzBudget: 256,
    });
    const elapsedMs = performance.now() - t0;
    if (rep.passed !== t.expectPass) {
      throw new Error(`E3 unexpected outcome for ${t.id}: passed=${rep.passed}`);
    }
    rows.push({
      id: t.id,
      targetCwe: t.targetCwe,
      passed: rep.passed,
      killed: !rep.passed,
      cweVerdicts: Object.fromEntries(
        Object.entries(rep.cweResults).map(([k, v]) => [k, v.passed ? "PASS" : "KILLED"]),
      ),
      elapsedMs: Number(elapsedMs.toFixed(3)),
    });
  }
  return rows;
}

// ---------------------------------------------------------------------------
// E4: Compositional Certificate Cutoff (< 1 ms vs. Full Downward Re-Verification)
// ---------------------------------------------------------------------------
async function runE4() {
  const realFactory = memImpl.createMemoryFileSystemFactory();

  // Warm up JIT for fair steady-state measurement
  await testKit.runDownwardVerification(realFactory, { pbtTrials: 20, fuzzBudget: 32 });
  composition.verifyImplementationCertificate();

  const downwardSamplesMs = [];
  for (let i = 0; i < 15; i += 1) {
    const t0 = performance.now();
    const r = await testKit.runDownwardVerification(realFactory, {
      pbtTrials: 200,
      pbtSeed: 0x5eedcafe,
      fuzzBudget: 256,
    });
    if (!r.passed) throw new Error("downward verification failed");
    downwardSamplesMs.push(performance.now() - t0);
  }

  const certSamplesMs = [];
  for (let i = 0; i < 500; i += 1) {
    const t0 = performance.now();
    const r = composition.verifyImplementationCertificate();
    if (!r.ok) throw new Error("certificate verification failed");
    certSamplesMs.push(performance.now() - t0);
  }

  // Both spellings are accepted and cover identical body bytes. Alternating
  // the optional final LF misses the one-entry parse cache on every call.
  const baseCert = memImpl.MEMORY_FILESYSTEM_CERTIFICATE;
  const certWithoutFinalLf = baseCert.slice(0, -1);
  const reparseSamplesMs = [];
  for (let i = 0; i < 500; i += 1) {
    const cert = i % 2 === 0 ? certWithoutFinalLf : baseCert;
    const t0 = performance.now();
    const r = composition.verifyImplementationCertificate(cert);
    if (!r.ok) throw new Error("certificate verification with reparse failed");
    reparseSamplesMs.push(performance.now() - t0);
  }

  // 5 Tamper negative controls
  const changedBody = baseCert.replace(
    /^(evidence unit_vectors: pass count=)(\d+)$/m,
    (_, prefix, count) => `${prefix}${Number(count) + 1}`,
  );
  if (changedBody === baseCert) throw new Error("unit evidence row missing from certificate");
  const reSeal = (fn) => {
    const lines = baseCert.trimEnd().split("\n");
    const body = `${fn(lines.slice(0, -2)).join("\n")}\n`;
    return `${body}cert_body_sha256: ${contracts.sha256Hex(body)}\nend warrant-cert\n`;
  };

  const tamperControls = [
    {
      name: "corrupted_body_without_reseal",
      verdict: composition.verifyImplementationCertificate(changedBody),
    },
    {
      name: "modified_implementation_sha256",
      verdict: composition.verifyImplementationCertificate(
        reSeal((ls) =>
          ls.map((l) =>
            l.startsWith("implementation_sha256:")
              ? `implementation_sha256: ${"0".repeat(64)}`
              : l,
          ),
        ),
      ),
    },
    {
      name: "stale_contract_sha256",
      verdict: composition.verifyImplementationCertificate(
        reSeal((ls) =>
          ls.map((l) =>
            l.startsWith("contract_sha256:") ? `contract_sha256: ${"f".repeat(64)}` : l,
          ),
        ),
      ),
    },
    {
      name: "missing_cwe_1321_closure",
      verdict: composition.verifyImplementationCertificate(
        reSeal((ls) => ls.filter((l) => !l.startsWith("cwe CWE-1321:"))),
      ),
    },
    {
      name: "widened_consumer_delegation_ops",
      verdict: composition.verifyImplementationCertificate(
        baseCert,
        composition.NOTE_INDEX_COMPOSITION_CAPABILITIES_MANIFEST.replace(
          "delegate view FileSystemReadView of port FileSystem to typescript/note-index\n      ops: readDir, readFile",
          "delegate view FileSystemReadView of port FileSystem to typescript/note-index\n      ops: readDir, readFile, writeFile",
        ),
      ),
    },
  ];

  for (const tc of tamperControls) {
    if (tc.verdict.ok) {
      throw new Error(`E4 tamper control ${tc.name} unexpectedly passed!`);
    }
  }

  return {
    downwardTsMedianMs: Number(median(downwardSamplesMs).toFixed(3)),
    downwardTsP99Ms: Number(p99(downwardSamplesMs).toFixed(3)),
    certVerifyMedianMs: Number(median(certSamplesMs).toFixed(4)),
    certVerifyP99Ms: Number(p99(certSamplesMs).toFixed(4)),
    certReparseMedianMs: Number(median(reparseSamplesMs).toFixed(4)),
    certReparseP99Ms: Number(p99(reparseSamplesMs).toFixed(4)),
    certBytes: contracts.utf8ByteLength(baseCert),
    tamperControlsRejected: tamperControls.map((t) => ({
      control: t.name,
      rejectedWithCode: t.verdict.error.code,
    })),
  };
}

const output = {
  e1_anti_hyrum: await runE1(),
  e2_capability_views: runE2(),
  e3_ts_mutants: await runE3Ts(),
  e4_certificate_cutoff: await runE4(),
};

process.stdout.write(`${JSON.stringify(output, null, 2)}\n`);
