import assert from "node:assert/strict";
import { realpathSync } from "node:fs";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import {
  FileSystemErrorCode,
} from "@coding-adventures/filesystem-contracts";
import { runDownwardVerification } from "@coding-adventures/filesystem-test-kit";

import {
  createMemoryFileSystemFactory,
} from "../dist/index.js";

describe("filesystem-memory-implementation: downward certificate evidence", () => {
  it("passes unit, PBT, fuzzing, and 5-class CWE closure suites at >=95% coverage", async (context) => {
    for (const name of ["filesystem-contracts", "filesystem-test-kit"]) {
      assert.equal(
        realpathSync(fileURLToPath(import.meta.resolve(`@coding-adventures/${name}`))),
        realpathSync(new URL(`../../${name}/dist/index.js`, import.meta.url)),
        `conformance must use the sibling ${name} build`,
      );
    }
    const factory = createMemoryFileSystemFactory();
    const report = await runDownwardVerification(factory, {
      pbtTrials: 200,
      pbtSeed: 0x5eedcafe,
      fuzzBudget: 256,
    });
    assert.equal(report.passed, true, `Downward failures: ${report.failures.join("; ")}`);

    // Exercise root / invalid-buffer edge branches directly for 100% branch coverage
    const inst = factory.create({ max_file_bytes: 32, max_total_bytes: 64, max_entries: 8 }).value;
    assert.equal((await inst.stat("/")).value.kind, "directory");
    assert.equal((await inst.stat("bad")).error.code, FileSystemErrorCode.INVALID_PATH);
    assert.equal((await inst.stat("/missing")).error.code, FileSystemErrorCode.NOT_FOUND);
    assert.equal((await inst.writeFile("/", new Uint8Array([1]))).error.code, FileSystemErrorCode.IS_A_DIRECTORY);
    assert.equal((await inst.writeFile("/x", "not-bytes")).error.code, FileSystemErrorCode.INVALID_PATH);
    assert.equal((await inst.removeFile("/")).error.code, FileSystemErrorCode.IS_A_DIRECTORY);
    assert.equal((await inst.removeFile("bad")).error.code, FileSystemErrorCode.INVALID_PATH);
    assert.equal((await inst.makeDir("bad")).error.code, FileSystemErrorCode.INVALID_PATH);
    await inst.writeFile("/f", new Uint8Array([1]));
    assert.equal((await inst.readDir("/f")).error.code, FileSystemErrorCode.NOT_A_DIRECTORY);
    context.diagnostic(`VER39_IMPLEMENTATION_EVIDENCE ${JSON.stringify(report)}`);
  });
});
