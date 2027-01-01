import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  FileSystemErrorCode,
  err,
  makeFileSystemError,
  ok,
  utf8Decode,
  validateLimits,
} from "@coding-adventures/filesystem-contracts";

import {
  HyrumRelianceError,
  MANDATORY_SHATTER_SCHEDULES,
  Xorshift32,
  createShatterShim,
  createShatteringFileSystem,
  renderMarkdownWitness,
  runAgainstShatteringDoubles,
  runDownwardVerification,
  verifyErrorExclusivityObligationInLane,
} from "../dist/index.js";

describe("filesystem-test-kit: PRNG and upward anti-Hyrum shattering", () => {
  it("runs deterministic xorshift32, witness diversity, and shatter shim", async () => {
    const rngZero = new Xorshift32(0);
    const rngA = new Xorshift32(42);
    const rngB = new Xorshift32(42);
    assert.ok(rngZero.nextU32() > 0);
    assert.deepEqual(rngA.shuffle([1, 2, 3, 4]), rngB.shuffle([1, 2, 3, 4]));

    for (const v of [0, 1, 2]) {
      const w = renderMarkdownWitness("Alpha", "body", v);
      assert.equal(utf8Decode(w).value.includes("Alpha"), true);
    }
    assert.throws(() => renderMarkdownWitness("\ud800", "x", 0), /surrogate/);
    assert.throws(
      () =>
        createShatteringFileSystem(
          { max_file_bytes: 99, max_total_bytes: 10, max_entries: 1 },
          MANDATORY_SHATTER_SCHEDULES[0],
        ),
      /invalid limits/,
    );

    const backing = createShatteringFileSystem(
      { max_file_bytes: 64, max_total_bytes: 256, max_entries: 16 },
      MANDATORY_SHATTER_SCHEDULES[0],
    );
    const shim = createShatterShim(backing, MANDATORY_SHATTER_SCHEDULES[2]);
    assert.equal((await shim.makeDir("/d")).ok, true);
    assert.equal((await shim.writeFile("/d/a.md", renderMarkdownWitness("A", "1", 0))).ok, true);
    assert.equal((await shim.writeFile("/d/b.md", renderMarkdownWitness("B", "2", 0))).ok, true);
    assert.equal((await shim.writeFile("/d/invalid.md", "not bytes")).error.code,
      FileSystemErrorCode.INVALID_PATH);
    const ls = await shim.readDir("/d");
    assert.equal(ls.ok, true);
    assert.deepEqual(ls.value, ["b.md", "a.md"]);
    assert.equal((await shim.readDir("/missing")).ok, false);
    assert.equal((await shim.stat("/d/a.md")).ok, true);
    assert.equal((await shim.readFile("/d/a.md")).ok, true);
    assert.equal((await shim.removeFile("/d/a.md")).ok, true);

    // Exercise edge branches on shattering fs (`writeFile("/", ...)`, non-Uint8Array, root stat)
    assert.equal((await backing.stat("/")).ok, true);
    assert.equal((await backing.writeFile("/", new Uint8Array([1]))).error.code, FileSystemErrorCode.IS_A_DIRECTORY);
    assert.equal((await backing.writeFile("/x", "bad")).error.code, FileSystemErrorCode.INVALID_PATH);
    assert.equal((await backing.removeFile("/")).error.code, FileSystemErrorCode.IS_A_DIRECTORY);
    assert.equal((await backing.readDir("/d/b.md")).error.code, FileSystemErrorCode.NOT_A_DIRECTORY);
  });

  it("catches Hyrum ordering and unawaited-write timing assumptions with 100% certainty", async () => {
    // 1. Compliant caller sorts readDir output and awaits writeFile before readFile
    const goodReport = await runAgainstShatteringDoubles(
      async ({ fs, schedule }) => {
        await fs.makeDir("/notes");
        await fs.writeFile("/notes/z.md", renderMarkdownWitness("Zeta", "body", schedule.witnessVariant));
        await fs.writeFile("/notes/a.md", renderMarkdownWitness("Alpha", "body", schedule.witnessVariant));
        const names = await fs.readDir("/notes");
        assert.equal(names.ok, true);
        const sorted = [...names.value].sort();
        assert.deepEqual(sorted, ["a.md", "z.md"]);
      },
      { randomSeeds: 16 },
    );
    assert.equal(goodReport.schedulesExecuted, 6 + 16);

    // 2. Negative control 1a: caller omits .sort() and relies on insertion order
    await assert.rejects(
      () =>
        runAgainstShatteringDoubles(async ({ fs }) => {
          await fs.makeDir("/notes");
          await fs.writeFile("/notes/b.md", new Uint8Array([1]));
          await fs.writeFile("/notes/a.md", new Uint8Array([2]));
          const names = await fs.readDir("/notes");
          assert.deepEqual(names.value, ["b.md", "a.md"]);
        }),
      (e) =>
        e instanceof HyrumRelianceError &&
        e.dimension.includes("readDir=lex") &&
        e.replayHint.includes("mandatory-lex-fifo-v1"),
    );

    // 3. Negative control 1b: caller issues unawaited writeFile concurrent with readFile
    await assert.rejects(
      () =>
        runAgainstShatteringDoubles(async ({ fs }) => {
          const pWrite = fs.writeFile("/race.md", new Uint8Array([7]));
          const pRead = fs.readFile("/race.md");
          const [, readRes] = await Promise.all([pWrite, pRead]);
          assert.equal(readRes.ok, true);
        }),
      (e) =>
        e instanceof HyrumRelianceError &&
        e.dimension.includes("async=latest_first"),
    );
  });
});

describe("filesystem-test-kit: downward conformance and mutant killing", () => {
  it("passes compliant reference factory and kills defective CWE/quota mutants", async () => {
    assert.equal(verifyErrorExclusivityObligationInLane(), true);

    const compliantFactory = {
      create(rawLimits) {
        const checked = validateLimits(rawLimits);
        if (!checked.ok) return checked;
        return ok(
          createShatteringFileSystem(checked.value, MANDATORY_SHATTER_SCHEDULES[0]),
        );
      },
    };

    const report = await runDownwardVerification(compliantFactory, {
      pbtTrials: 60,
      fuzzBudget: 64,
    });
    assert.equal(report.passed, true);
    assert.equal(report.failures.length, 0);
    for (const cweId of ["CWE-22", "CWE-176", "CWE-209", "CWE-400", "CWE-1321"]) {
      assert.equal(report.cweResults[cweId].passed, true);
    }

    // Defective mutant m4: forgets to subtract oldBytes on overwrite (CWE-400)
    const mutantM4Factory = {
      create(rawLimits) {
        const base = compliantFactory.create(rawLimits);
        if (!base.ok) return base;
        const inner = base.value;
        let naiveUsed = 0;
        return ok({
          ...inner,
          async writeFile(path, data) {
            if (naiveUsed + data.byteLength > rawLimits.max_total_bytes) {
              return err(makeFileSystemError(FileSystemErrorCode.QUOTA_EXCEEDED));
            }
            const res = await inner.writeFile(path, data);
            if (res.ok) naiveUsed += data.byteLength;
            return res;
          },
        });
      },
    };
    const m4Report = await runDownwardVerification(mutantM4Factory, {
      pbtTrials: 20,
      fuzzBudget: 32,
    });
    assert.equal(m4Report.passed, false);
    assert.equal(m4Report.cweResults["CWE-400"].passed, false);

    // Defective mutant m3: leaks raw path in error message (CWE-209)
    const mutantM3Factory = {
      create(rawLimits) {
        const base = compliantFactory.create(rawLimits);
        if (!base.ok) return base;
        const inner = base.value;
        return ok({
          ...inner,
          async readFile(path) {
            const res = await inner.readFile(path);
            if (!res.ok) {
              return err({
                kind: "FileSystemError",
                code: 1,
                name: "NOT_FOUND",
                message: `ENOENT: no such file ${path}`,
              });
            }
            return res;
          },
        });
      },
    };
    const m3Report = await runDownwardVerification(mutantM3Factory, {
      pbtTrials: 10,
      fuzzBudget: 32,
    });
    assert.equal(m3Report.passed, false);
    assert.equal(m3Report.cweResults["CWE-209"].passed, false);

    // Defective mutant m1/m2: accepts traversal or __proto__ paths instead of INVALID_PATH
    const mutantPermissiveFactory = {
      create(rawLimits) {
        const base = compliantFactory.create(rawLimits);
        if (!base.ok) return base;
        const inner = base.value;
        return ok({
          ...inner,
          async readFile(path) {
            if (path.includes("..") || path.includes("__proto__") || path.includes("\u0000")) {
              return ok(new Uint8Array([0]));
            }
            return inner.readFile(path);
          },
          async writeFile(path, data) {
            if (path.includes("..") || path.includes("__proto__") || path.includes("\u0000")) {
              return ok(undefined);
            }
            return inner.writeFile(path, data);
          },
          async makeDir(path) {
            if (path.includes("__proto__")) return ok(undefined);
            return inner.makeDir(path);
          },
        });
      },
    };
    const permReport = await runDownwardVerification(mutantPermissiveFactory, {
      pbtTrials: 5,
      fuzzBudget: 24,
    });
    assert.equal(permReport.passed, false);
    assert.equal(permReport.cweResults["CWE-22"].passed, false);
    assert.equal(permReport.cweResults["CWE-176"].passed, false);
    assert.equal(permReport.cweResults["CWE-1321"].passed, false);

    // Broken factory (always fails create) exercises defensive factory-failure branches
    const alwaysFailFactory = {
      create() {
        return err(makeFileSystemError(FileSystemErrorCode.INVALID_LIMITS));
      },
    };
    const failFactoryReport = await runDownwardVerification(alwaysFailFactory, {
      pbtTrials: 2,
      fuzzBudget: 4,
    });
    assert.equal(failFactoryReport.passed, false);

    // Divergent PBT / non-canonical fuzz error factory exercises remaining diagnostic branches
    const divergentFactory = {
      create(rawLimits) {
        const base = compliantFactory.create(rawLimits);
        if (!base.ok) return base;
        const inner = base.value;
        return ok({
          ...inner,
          async readFile(path) {
            if (path === "") {
              return err({ kind: "NotAFileSystemError" });
            }
            const res = await inner.readFile(path);
            if (res.ok) return ok(new Uint8Array([255, 254, 253]));
            return res;
          },
          async readDir(path) {
            const res = await inner.readDir(path);
            if (res.ok) return ok(["ghost.md"]);
            return res;
          },
          async removeFile() {
            return ok(undefined);
          },
        });
      },
    };
    const divReport = await runDownwardVerification(divergentFactory, {
      pbtTrials: 25,
      fuzzBudget: 16,
    });
    assert.equal(divReport.passed, false);

    // Exercise individual PBT op mismatch arms (makeDir, writeFile, readFile ok, readDir entries) and CWE-400 rollback branches
    for (const tweak of [
      "makeDir",
      "writeFileMismatch",
      "readFileOk",
      "readDirOk",
      "readDirEntries",
      "rollbackCorrupt",
      "statCorrupt",
    ]) {
      const f = {
        create(rawLimits) {
          const base = compliantFactory.create(rawLimits);
          if (!base.ok) return base;
          const inner = base.value;
          return ok({
            ...inner,
            async makeDir(p) {
              if (tweak === "makeDir") return ok(undefined);
              return inner.makeDir(p);
            },
            async readFile(p) {
              if (tweak === "readFileOk") return ok(new Uint8Array([1]));
              return inner.readFile(p);
            },
            async readDir(p) {
              if (tweak === "readDirOk") return err(makeFileSystemError(FileSystemErrorCode.NOT_FOUND));
              const r = await inner.readDir(p);
              if (tweak === "readDirEntries" && r.ok) return ok(["wrong.md"]);
              return r;
            },
            async stat(p) {
              if (tweak === "statCorrupt" && p === "/a.bin") {
                return ok({ kind: "file", size: 0 });
              }
              return inner.stat(p);
            },
            async writeFile(p, d) {
              if (tweak === "writeFileMismatch") return ok(undefined);
              if (tweak === "rollbackCorrupt" && d.byteLength === 8 && p === "/a.bin") {
                await inner.writeFile("/a.bin", new Uint8Array([0]));
                return err(makeFileSystemError(FileSystemErrorCode.QUOTA_EXCEEDED));
              }
              return inner.writeFile(p, d);
            },
          });
        },
      };
      const rep = await runDownwardVerification(f, { pbtTrials: 12, fuzzBudget: 4 });
      assert.equal(rep.passed, false);
    }

    // Exercise default options path
    const defaultOptsReport = await runDownwardVerification(compliantFactory);
    assert.equal(defaultOptsReport.passed, true);

    // Also exercise HyrumRelianceError rethrow and TurnLinearizer rejection propagation
    await assert.rejects(
      () =>
        runAgainstShatteringDoubles(async ({ schedule }) => {
          throw new HyrumRelianceError(schedule, "pre-wrapped");
        }),
      HyrumRelianceError,
    );
  });
});
