import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { describe, it } from "node:test";

import {
  FILESYSTEM_CONTRACT_PORTS,
  FileSystemErrorCode,
  err,
  makeFileSystemError,
  ok,
  parseCapabilitiesManifest,
  validateLimits,
} from "@coding-adventures/filesystem-contracts";
import {
  MANDATORY_SHATTER_SCHEDULES,
  createShatterShim,
  createShatteringFileSystem,
} from "@coding-adventures/filesystem-test-kit";

import {
  NOTE_INDEX_COMPOSITION_CAPABILITIES_MANIFEST,
  composeAndBuildNoteIndex,
  verifyImplementationCertificate,
} from "../dist/index.js";

describe("note-index-composition: < 1 ms warrant.cert verification and attenuated wiring", () => {
  it("verifies certificate in < 1 ms and composes real implementation through shatter shim", async () => {
    const diskManifest = readFileSync(
      new URL("../warrant.capabilities", import.meta.url),
      "utf-8",
    );
    const pDisk = parseCapabilitiesManifest(diskManifest, {
      filesystem: FILESYSTEM_CONTRACT_PORTS,
    });
    const pConst = parseCapabilitiesManifest(
      NOTE_INDEX_COMPOSITION_CAPABILITIES_MANIFEST,
      { filesystem: FILESYSTEM_CONTRACT_PORTS },
    );
    assert.equal(pDisk.ok && pConst.ok, true);
    assert.deepEqual(pDisk.value, pConst.value);

    // Warm-up + 100-iteration mean timing check (< 1 ms per verification)
    const warm = verifyImplementationCertificate();
    assert.equal(warm.ok, true);

    const t0 = performance.now();
    for (let i = 0; i < 100; i += 1) {
      const v = verifyImplementationCertificate();
      assert.equal(v.ok, true);
    }
    const avgMs = (performance.now() - t0) / 100;
    assert.ok(avgMs < 1.0, `expected < 1.0 ms per certificate check, observed ${avgMs.toFixed(4)} ms`);

    // Integration test with real implementation wrapped in every mandatory shatter shim
    for (const schedule of MANDATORY_SHATTER_SCHEDULES) {
      const composed = await composeAndBuildNoteIndex(
        "/vault",
        [
          { fileName: "z-paper.md", markdown: "# Zenodo Flagship Preprint\nBody" },
          { fileName: "a-vm.md", markdown: "# Certifying Constraint VM\nBody" },
          { fileName: "ignore.txt", markdown: "# Not Indexed\n" },
        ],
        {
          wrapFileSystem: (realFs) => createShatterShim(realFs, schedule),
        },
      );
      assert.equal(composed.ok, true);
      assert.deepEqual(composed.value, [
        "Certifying Constraint VM",
        "Zenodo Flagship Preprint",
      ]);
    }
  });

  it("tests composer logic against doubles (VER37 R9) and rejects tampered certificates/manifests", async () => {
    const doubleFactory = {
      create(rawLimits) {
        const checked = validateLimits(rawLimits);
        if (!checked.ok) return checked;
        return ok(
          createShatteringFileSystem(checked.value, MANDATORY_SHATTER_SCHEDULES[2]),
        );
      },
    };

    // Root dir `/` seeding + double factory
    const rootRes = await composeAndBuildNoteIndex(
      "/",
      [{ fileName: "one.md", markdown: "# Root Note" }],
      { injectedFactory: doubleFactory },
    );
    assert.equal(rootRes.ok, true);
    assert.deepEqual(rootRes.value, ["Root Note"]);

    // Negative controls: tampered certificate, bad composer/consumer manifest, quota/limit/surrogate errors
    const badCert = await composeAndBuildNoteIndex("/vault", [], {
      certificateText: "tampered",
    });
    assert.equal(badCert.ok, false);

    const badCompCap = await composeAndBuildNoteIndex("/vault", [], {
      composerCapabilitiesText: "bad",
    });
    assert.equal(badCompCap.ok, false);

    const badConCap = await composeAndBuildNoteIndex("/vault", [], {
      consumerCapabilitiesText: "bad",
    });
    assert.equal(badConCap.ok, false);

    const badLimits = await composeAndBuildNoteIndex("/vault", [], {
      limits: { max_file_bytes: 999, max_total_bytes: 10, max_entries: 1 },
    });
    assert.equal(badLimits.ok, false);
    const createFailure = await composeAndBuildNoteIndex("/vault", [], {
      injectedFactory: { create: () => err(makeFileSystemError(FileSystemErrorCode.INVALID_LIMITS)) },
    });
    assert.equal(createFailure.error.code, FileSystemErrorCode.INVALID_LIMITS);

    const badDirPath = await composeAndBuildNoteIndex("relative_bad", [], {
      injectedFactory: doubleFactory,
    });
    assert.equal(badDirPath.ok, false);
    assert.equal(badDirPath.error.code, FileSystemErrorCode.INVALID_PATH);

    const badSurrogate = await composeAndBuildNoteIndex(
      "/vault",
      [{ fileName: "bad.md", markdown: "\ud800" }],
      { injectedFactory: doubleFactory },
    );
    assert.equal(badSurrogate.ok, false);
    assert.equal(badSurrogate.error.code, FileSystemErrorCode.INVALID_PATH);
    const badMarkdown = await composeAndBuildNoteIndex(
      "/vault",
      [{ fileName: "bad.md", markdown: 123 }],
    );
    assert.equal(badMarkdown.error.code, FileSystemErrorCode.INVALID_PATH);

    const tinyQuota = await composeAndBuildNoteIndex(
      "/vault",
      [{ fileName: "too_big.md", markdown: "# Too Big For Four Bytes" }],
      {
        injectedFactory: doubleFactory,
        limits: { max_file_bytes: 4, max_total_bytes: 8, max_entries: 4 },
      },
    );
    assert.equal(tinyQuota.ok, false);
    assert.equal(tinyQuota.error.code, FileSystemErrorCode.FILE_TOO_LARGE);
    const multiByteQuota = await composeAndBuildNoteIndex(
      "/vault",
      [{ fileName: "non-ascii.md", markdown: "éé" }],
      { limits: { max_file_bytes: 2, max_total_bytes: 10, max_entries: 8 } },
    );
    assert.equal(multiByteQuota.error.code, FileSystemErrorCode.FILE_TOO_LARGE);
  });
});
