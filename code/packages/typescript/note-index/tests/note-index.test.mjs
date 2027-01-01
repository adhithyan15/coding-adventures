import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { describe, it } from "node:test";

import {
  FILESYSTEM_CONTRACT_PORTS,
  FileSystemErrorCode,
  attenuateToReadView,
  err,
  makeFileSystemError,
  ok,
  parseCapabilitiesManifest,
  utf8Encode,
} from "@coding-adventures/filesystem-contracts";
import {
  renderMarkdownWitness,
  runAgainstShatteringDoubles,
} from "@coding-adventures/filesystem-test-kit";

import {
  NOTE_INDEX_CAPABILITIES_MANIFEST,
  buildNoteIndex,
  extractMarkdownTitle,
} from "../dist/index.js";

describe("note-index: read-only capability view and Hyrum-shattering resilience", () => {
  it("keeps warrant.capabilities synced and survives all mandatory + 64 random shatter schedules", async () => {
    const diskManifest = readFileSync(
      new URL("../warrant.capabilities", import.meta.url),
      "utf-8",
    );
    const pDisk = parseCapabilitiesManifest(diskManifest, {
      filesystem: FILESYSTEM_CONTRACT_PORTS,
    });
    const pConst = parseCapabilitiesManifest(NOTE_INDEX_CAPABILITIES_MANIFEST, {
      filesystem: FILESYSTEM_CONTRACT_PORTS,
    });
    assert.equal(pDisk.ok && pConst.ok, true);
    assert.deepEqual(pDisk.value, pConst.value);

    const report = await runAgainstShatteringDoubles(
      async ({ fs, schedule }) => {
        await fs.makeDir("/notes");
        await fs.writeFile(
          "/notes/zeta.md",
          renderMarkdownWitness("Zeta Architecture", "details", schedule.witnessVariant),
        );
        await fs.writeFile(
          "/notes/alpha.md",
          renderMarkdownWitness("Alpha Specification", "details", schedule.witnessVariant),
        );
        await fs.writeFile("/notes/readme.txt", utf8Encode("ignored non-md").value);
        await fs.writeFile("/notes/untitled.md", utf8Encode("plain paragraph without heading").value);

        const readOnlyView = attenuateToReadView(fs);
        assert.equal(readOnlyView.writeFile, undefined);
        assert.deepEqual(Object.keys(readOnlyView).sort(), ["readDir", "readFile"]);

        const indexed = await buildNoteIndex(readOnlyView, "/notes");
        assert.equal(indexed.ok, true);
        assert.deepEqual(indexed.value, [
          "Alpha Specification",
          "Zeta Architecture",
          "untitled",
        ]);
      },
      { randomSeeds: 64 },
    );
    assert.equal(report.schedulesExecuted, 70);
  });

  it("handles root directory, tab headings, empty headings, missing dirs, read errors, and invalid UTF-8", async () => {
    assert.equal(extractMarkdownTitle("#\tTabbed Heading\n", "x.md"), "Tabbed Heading");
    assert.equal(extractMarkdownTitle("#   \n# Second Real Heading", "x.md"), "Second Real Heading");
    assert.equal(extractMarkdownTitle("no heading", "bare_name"), "bare_name");

    // Root path `/` join + invalid UTF-8 refusal + readFile error propagation
    const badUtf8View = {
      async readDir(p) {
        if (p === "/missing") return err(makeFileSystemError(FileSystemErrorCode.NOT_FOUND));
        if (p === "/readerr") return ok(["broken.md"]);
        return ok(["bad.md"]);
      },
      async readFile(p) {
        if (p === "/readerr/broken.md") {
          return err(makeFileSystemError(FileSystemErrorCode.IS_A_DIRECTORY));
        }
        return ok(new Uint8Array([0xff, 0xfe]));
      },
    };
    assert.equal((await buildNoteIndex(badUtf8View, "/missing")).error.code, FileSystemErrorCode.NOT_FOUND);
    assert.equal((await buildNoteIndex(badUtf8View, "/readerr")).error.code, FileSystemErrorCode.IS_A_DIRECTORY);
    assert.equal((await buildNoteIndex(badUtf8View, "/")).error.code, FileSystemErrorCode.INVALID_PATH);
  });
});
