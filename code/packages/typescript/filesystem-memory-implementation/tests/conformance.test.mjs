import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { describe, it } from "node:test";

import {
  FILESYSTEM_CONTRACT_PORTS,
  FileSystemErrorCode,
  parseCertificate,
  sha256Hex,
} from "@coding-adventures/filesystem-contracts";
import { runDownwardVerification } from "@coding-adventures/filesystem-test-kit";

import {
  MEMORY_FILESYSTEM_CERTIFICATE,
  MEMORY_FILESYSTEM_EXPECTED_DIGESTS,
  createMemoryFileSystemFactory,
} from "../dist/index.js";

describe("filesystem-memory-implementation: full downward conformance and certificate drift", () => {
  it("passes unit, PBT, fuzzing, and 5-class CWE closure suites at >=95% coverage", async () => {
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
  });

  it("keeps filesystem-memory-implementation.warrant.cert byte-identical and digest-pinned", () => {
    const diskCert = readFileSync(
      new URL("../filesystem-memory-implementation.warrant.cert", import.meta.url),
      "utf-8",
    );
    assert.equal(diskCert, MEMORY_FILESYSTEM_CERTIFICATE);

    const parsed = parseCertificate(diskCert);
    assert.equal(parsed.ok, true);

    const read = (path) => readFileSync(new URL(path, import.meta.url), "utf-8");
    const contract = read("../../../../specs/contracts/filesystem/filesystem.warrant");
    assert.equal(read("../../filesystem-contracts/contract.warrant"), contract);
    assert.equal(read("../../filesystem-test-kit/contract.warrant"), contract);
    const portOps = Object.entries(FILESYSTEM_CONTRACT_PORTS)
      .flatMap(([port, ops]) => [...ops].map((operation) => `${port}.${operation}`))
      .sort();
    const kitFiles = ["conformance.ts", "index.ts", "prng.ts", "shatter.ts"];
    const kitSources = kitFiles.map((name) => [
      `src/${name}`, read(`../../filesystem-test-kit/src/${name}`),
    ]);
    const liveDigests = {
      contractSha256: sha256Hex(contract),
      surfaceSha256: sha256Hex(`${portOps.join("\n")}\n`),
      testKitSha256: sha256Hex(JSON.stringify(kitSources)),
      implementationSha256: sha256Hex(read("../src/memory_fs.ts")),
    };
    assert.deepEqual([...parsed.value.portOps].sort(), portOps);
    for (const [key, hash] of Object.entries(liveDigests)) {
      assert.equal(MEMORY_FILESYSTEM_EXPECTED_DIGESTS[key], hash, key);
      assert.equal(parsed.value[key], hash, key);
    }
    assert.equal(parsed.value.certBodySha256, MEMORY_FILESYSTEM_EXPECTED_DIGESTS.certBodySha256);
  });
});
