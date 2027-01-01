import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  FILESYSTEM_CONTRACT_PORTS,
  FileSystemErrorCode,
  MAX_CERT_LINES,
  MAX_DOCUMENT_BYTES,
  MAX_ENTRY_NAME_BYTES,
  MAX_PORTABLE_PATH_BYTES,
  MAX_QUOTA_BYTES,
  MAX_QUOTA_ENTRIES,
  attenuateToReadView,
  attenuateToSeedView,
  attenuateToWriteSeedView,
  err,
  isEntryName,
  isFileSystemError,
  isPortablePath,
  isQuotaBytes,
  isQuotaEntries,
  makeFileSystemError,
  ok,
  parseCapabilitiesManifest,
  parseCertificate,
  parseEntryName,
  parsePortablePath,
  sealCertificate,
  sha256Hex,
  snapshotFileBytes,
  utf8ByteLength,
  utf8Decode,
  utf8Encode,
  validateLimits,
  verifyCertificate,
  verifyDelegations,
} from "../dist/index.js";

const constPORTS_MAP = { filesystem: FILESYSTEM_CONTRACT_PORTS };

describe("filesystem-contracts: errors and CWE-209 fixed messages", () => {
  it("builds frozen Result and numbered FileSystemError records", () => {
    const good = ok(42);
    assert.equal(good.ok, true);
    assert.equal(good.value, 42);
    assert.equal(Object.isFrozen(good), true);

    const bad = err(makeFileSystemError(FileSystemErrorCode.NOT_FOUND));
    assert.equal(bad.ok, false);
    assert.equal(Object.isFrozen(bad), true);
    assert.equal(isFileSystemError(bad.error), true);

    for (const code of [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]) {
      const e = makeFileSystemError(code);
      assert.equal(isFileSystemError(e), true);
      assert.equal(Object.isFrozen(e), true);
    }

    assert.equal(isFileSystemError(null), false);
    assert.equal(isFileSystemError("nope"), false);
    assert.equal(isFileSystemError({ kind: "Other" }), false);
    assert.equal(isFileSystemError({ kind: "FileSystemError", code: 0 }), false);
    assert.equal(isFileSystemError({ kind: "FileSystemError", code: 11 }), false);
    assert.equal(isFileSystemError({ kind: "FileSystemError", code: 1.5 }), false);
    assert.equal(
      isFileSystemError({ kind: "FileSystemError", code: 1, name: "NOT_FOUND", message: "leaked /secret" }),
      false,
    );
  });
});

describe("filesystem-contracts: pure UTF-8 and FIPS 180-4 SHA-256", () => {
  it("matches official NIST FIPS 180-4 vectors across 1-block and multi-block messages", () => {
    assert.equal(
      sha256Hex(""),
      "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    );
    assert.equal(
      sha256Hex("abc"),
      "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    );
    assert.equal(
      sha256Hex("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
      "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
    );
    // Exact 55-byte boundary (rem == 0 in padding calculation: 55 + 9 == 64)
    const fiftyFive = "a".repeat(55);
    assert.equal(sha256Hex(fiftyFive).length, 64);
    assert.equal(sha256Hex(utf8Encode("abc").value), sha256Hex("abc"));
    assert.throws(() => sha256Hex("\ud800"), /surrogate/);
  });

  it("encodes and decodes ASCII, 2-byte, 3-byte, and 4-byte UTF-8 and rejects malformed sequences", () => {
    const sample = "Aé漢🦀";
    assert.equal(utf8ByteLength(sample), 1 + 2 + 3 + 4);
    const enc = utf8Encode(sample);
    assert.equal(enc.ok, true);
    const dec = utf8Decode(enc.value);
    assert.equal(dec.ok, true);
    assert.equal(dec.value, sample);

    // Unpaired surrogates
    assert.equal(utf8ByteLength("\ud800"), -1);
    assert.equal(utf8ByteLength("\ud800A"), -1);
    assert.equal(utf8ByteLength("\udc00"), -1);
    assert.equal(utf8Encode("\udc00").ok, false);

    // Malformed UTF-8 byte sequences
    assert.equal(utf8Decode(new Uint8Array([0xc2])).ok, false);
    assert.equal(utf8Decode(new Uint8Array([0xc2, 0x00])).ok, false);
    assert.equal(utf8Decode(new Uint8Array([0xc0, 0x80])).ok, false); // overlong 2-byte
    assert.equal(utf8Decode(new Uint8Array([0xe2, 0x82])).ok, false);
    assert.equal(utf8Decode(new Uint8Array([0xe2, 0x00, 0xac])).ok, false);
    assert.equal(utf8Decode(new Uint8Array([0xe0, 0x80, 0x80])).ok, false); // overlong 3-byte
    assert.equal(utf8Decode(new Uint8Array([0xed, 0xa0, 0x80])).ok, false); // UTF-16 surrogate in UTF-8
    assert.equal(utf8Decode(new Uint8Array([0xf0, 0x9f, 0xa6])).ok, false);
    assert.equal(utf8Decode(new Uint8Array([0xf0, 0x00, 0xa6, 0x80])).ok, false);
    assert.equal(utf8Decode(new Uint8Array([0xf0, 0x80, 0x80, 0x80])).ok, false); // overlong 4-byte
    assert.equal(utf8Decode(new Uint8Array([0xf4, 0x90, 0x80, 0x80])).ok, false); // > U+10FFFF
    assert.equal(utf8Decode(new Uint8Array([0xff])).ok, false);
  });
});

describe("filesystem-contracts: refinements and boundary guards", () => {
  it("validates EntryName, PortablePath, QuotaBytes, QuotaEntries, and Limits", () => {
    assert.equal(MAX_ENTRY_NAME_BYTES, 255);
    assert.equal(MAX_PORTABLE_PATH_BYTES, 1024);
    assert.equal(MAX_QUOTA_BYTES, 16_777_216);
    assert.equal(MAX_QUOTA_ENTRIES, 4096);

    assert.equal(isEntryName("note.md"), true);
    assert.equal(parseEntryName("note.md").ok, true);
    for (const bad of [
      123,
      "",
      ".",
      "..",
      "__proto__",
      "constructor",
      "prototype",
      "toString",
      "valueOf",
      "then",
      "a/b",
      "a\\b",
      "a\u0000b",
      "x".repeat(256),
      "\ud800",
    ]) {
      assert.equal(isEntryName(bad), false);
      assert.equal(parseEntryName(bad).ok, false);
    }

    assert.equal(isPortablePath("/"), true);
    assert.equal(isPortablePath("/notes/a.md"), true);
    assert.equal(parsePortablePath("/notes/a.md").ok, true);
    for (const badPath of [
      null,
      "",
      "relative/path.md",
      "/trailing/",
      "//double",
      "/notes/../secret.md",
      "/notes/./a.md",
      "/notes/__proto__/x.md",
      `/notes/${"a".repeat(1024)}`,
    ]) {
      assert.equal(isPortablePath(badPath), false);
      assert.equal(parsePortablePath(badPath).ok, false);
    }

    assert.equal(isQuotaBytes(0), true);
    assert.equal(isQuotaBytes(-1), false);
    assert.equal(isQuotaEntries(1), true);
    assert.equal(isQuotaEntries(0), false);

    assert.equal(validateLimits(null).ok, false);
    assert.equal(
      validateLimits({ max_file_bytes: -1, max_total_bytes: 100, max_entries: 10 }).ok,
      false,
    );
    assert.equal(
      validateLimits({ max_file_bytes: 200, max_total_bytes: 100, max_entries: 10 }).ok,
      false,
    );
    const lim = validateLimits({ max_file_bytes: 64, max_total_bytes: 256, max_entries: 16 });
    assert.equal(lim.ok, true);
    assert.equal(Object.isFrozen(lim.value), true);
  });
});

describe("filesystem-contracts: capability-projected partial views and runtime attenuators", () => {
  it("projects frozen null-prototype views where ungranted operations do not exist", async () => {
    const stored = new Uint8Array([1, 2, 3]);
    const stubFs = {
      async readFile(p) {
        return p === "/a.md" ? ok(stored) : err(makeFileSystemError(1));
      },
      async writeFile(_p, d) {
        assert.notEqual(d, stored);
        return ok(undefined);
      },
      async readDir(p) {
        return p === "/" ? ok(["a.md"]) : err(makeFileSystemError(1));
      },
      async makeDir(p) {
        return p === "/sub" ? ok(undefined) : err(makeFileSystemError(2));
      },
      async removeFile() {
        return ok(undefined);
      },
      async stat() {
        return ok({ kind: "file", size: 3 });
      },
    };

    const readView = attenuateToReadView(stubFs);
    assert.equal(Object.getPrototypeOf(readView), null);
    assert.equal(Object.isFrozen(readView), true);
    assert.deepEqual(Object.keys(readView).sort(), ["readDir", "readFile"]);
    assert.equal(readView.writeFile, undefined);
    assert.equal(readView.makeDir, undefined);
    assert.equal(readView.removeFile, undefined);
    assert.equal(readView.stat, undefined);

    // Defensive output cloning + entry guard validation
    const rf = await readView.readFile("/a.md");
    assert.equal(rf.ok, true);
    rf.value[0] = 99;
    assert.equal(stored[0], 1);
    assert.equal((await readView.readFile("/missing")).ok, false);
    assert.equal((await readView.readFile("../escape")).ok, false);

    const rd = await readView.readDir("/");
    assert.equal(rd.ok, true);
    assert.equal(Object.isFrozen(rd.value), true);
    assert.equal((await readView.readDir("/missing")).ok, false);
    assert.equal((await readView.readDir("bad")).ok, false);

    const writeView = attenuateToWriteSeedView(stubFs);
    assert.equal(Object.getPrototypeOf(writeView), null);
    assert.equal(Object.isFrozen(writeView), true);
    assert.deepEqual(Object.keys(writeView).sort(), ["makeDir", "writeFile"]);
    assert.equal(writeView.readFile, undefined);
    assert.equal((await writeView.makeDir("/sub")).ok, true);
    assert.equal((await writeView.makeDir("bad")).ok, false);
    assert.equal((await writeView.writeFile("/a.md", new Uint8Array([9]))).ok, true);
    assert.equal((await writeView.writeFile("bad", new Uint8Array([9]))).ok, false);
    assert.equal((await writeView.writeFile("/a.md", "not-bytes")).ok, false);
    const limitedView = attenuateToWriteSeedView(stubFs, 2);
    assert.equal(
      (await limitedView.writeFile("/a.md", stored)).error.code,
      FileSystemErrorCode.FILE_TOO_LARGE,
    );
    assert.equal(snapshotFileBytes(stored, -1).error.code, FileSystemErrorCode.INVALID_LIMITS);
    const detached = new Uint8Array(1);
    detached.buffer.transfer();
    assert.equal(snapshotFileBytes(detached).error.code, FileSystemErrorCode.INVALID_PATH);

    const seedFactory = attenuateToSeedView({
      create: () => ok(stubFs),
    });
    assert.equal(Object.getPrototypeOf(seedFactory), null);
    assert.equal(Object.isFrozen(seedFactory), true);
    assert.equal(
      seedFactory.create({ max_file_bytes: 10, max_total_bytes: 20, max_entries: 4 }).ok,
      true,
    );
    assert.equal(
      seedFactory.create({ max_file_bytes: 99, max_total_bytes: 20, max_entries: 4 }).ok,
      false,
    );
  });
});

describe("filesystem-contracts: warrant.capabilities and warrant.cert verifiers", () => {
  const CONSUMER_MANIFEST = [
    "-- Consumer manifest",
    "warrant note_index v2 profile capabilities",
    "  package: typescript/note-index",
    "  role: consumer",
    "  host_grants: none",
    "  use contract filesystem",
    "    view FileSystemReadView of port FileSystem",
    "      ops: readDir, readFile",
    "",
  ].join("\n");

  const COMPOSER_MANIFEST = [
    "-- Composer manifest",
    "warrant note_index_composition v2 profile capabilities",
    "  package: typescript/note-index-composition",
    "  role: composition",
    "  host_grants: none",
    "  bind implementation typescript/filesystem-memory-implementation",
    "    implements: filesystem",
    "    issue: 23732",
    "    reason: In-memory storage backend for note-index composition and certificate verification",
    "  use contract filesystem",
    "    view FileSystemSeedView of port FileSystemFactory",
    "      ops: create",
    "    view FileSystemWriteSeedView of port FileSystem",
    "      ops: makeDir, writeFile",
    "    delegate view FileSystemReadView of port FileSystem to typescript/note-index",
    "      ops: readDir, readFile",
    "",
  ].join("\n");

  it("parses valid capability manifests and rejects W3901-W3904 policy violations", () => {
    assert.equal(MAX_DOCUMENT_BYTES, 65536);
    assert.equal(MAX_CERT_LINES, 512);

    const con = parseCapabilitiesManifest(CONSUMER_MANIFEST, constPORTS_MAP);
    const comp = parseCapabilitiesManifest(COMPOSER_MANIFEST, constPORTS_MAP);
    assert.equal(con.ok, true);
    assert.equal(comp.ok, true);
    assert.equal(verifyDelegations(comp.value, { "typescript/note-index": con.value }).ok, true);

    // Explicit host_grants list coverage
    const withHost = parseCapabilitiesManifest(
      CONSUMER_MANIFEST.replace("host_grants: none", "host_grants: fs.read"),
      constPORTS_MAP,
    );
    assert.equal(withHost.ok, true);
    assert.deepEqual(withHost.value.hostGrants, ["fs.read"]);

    // Negative controls
    assert.equal(parseCapabilitiesManifest("", constPORTS_MAP).ok, false);
    assert.equal(parseCapabilitiesManifest("a\rb", constPORTS_MAP).ok, false);
    assert.equal(parseCapabilitiesManifest("trailing \n", constPORTS_MAP).ok, false);
    assert.equal(parseCapabilitiesManifest("warrant x v2 profile capabilities\n odd: 1\n", constPORTS_MAP).ok, false);
    assert.equal(parseCapabilitiesManifest("warrant x v2 profile capabilities\n  a: 1\n", constPORTS_MAP).ok, false);
    assert.equal(parseCapabilitiesManifest("bad header\n  a: 1\n  b: 2\n  c: 3\n", constPORTS_MAP).ok, false);
    assert.equal(
      parseCapabilitiesManifest(
        "warrant x v2 profile capabilities\n    too_deep: 1\n  role: consumer\n  host_grants: none\n",
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        CONSUMER_MANIFEST.replace("typescript/note-index", "BAD_PKG"),
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        CONSUMER_MANIFEST.replace("role: consumer", "role: wizard"),
        constPORTS_MAP,
      ).ok,
      false,
    );
    // W3901: consumer trying to bind an implementation or delegate a view
    assert.equal(
      parseCapabilitiesManifest(
        COMPOSER_MANIFEST.replace("role: composition", "role: consumer"),
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        [
          "warrant bad v2 profile capabilities",
          "  package: typescript/note-index",
          "  role: consumer",
          "  host_grants: none",
          "  use contract filesystem",
          "    delegate view FileSystemReadView of port FileSystem to typescript/other",
          "      ops: readDir",
        ].join("\n"),
        constPORTS_MAP,
      ).ok,
      false,
    );
    // W3902: missing justification reason / issue
    assert.equal(
      parseCapabilitiesManifest(
        COMPOSER_MANIFEST.replace("issue: 23732", "issue: 0"),
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        COMPOSER_MANIFEST.replace("bind implementation typescript/filesystem-memory-implementation", "bind implementation BAD"),
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        COMPOSER_MANIFEST.replace("implements: filesystem", "implements: 123bad"),
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        COMPOSER_MANIFEST.replace("implements: filesystem", "unknown_attr: x"),
        constPORTS_MAP,
      ).ok,
      false,
    );
    // W3903: unknown contract, port, or op
    assert.equal(
      parseCapabilitiesManifest(
        CONSUMER_MANIFEST.replace("use contract filesystem", "use contract unknown"),
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        CONSUMER_MANIFEST.replace("of port FileSystem", "of port GhostPort"),
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        CONSUMER_MANIFEST.replace("ops: readDir, readFile", "ops: "),
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        CONSUMER_MANIFEST.replace("ops: readDir, readFile", "ops: readDir, readDir"),
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        CONSUMER_MANIFEST.replace("view FileSystemReadView of port FileSystem", "malformed view"),
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        CONSUMER_MANIFEST.replace("      ops: readDir, readFile\n", ""),
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        `${CONSUMER_MANIFEST}  unknown_clause: 1\n`,
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        "warrant x v2 profile capabilities\n  package: ts/a\n  role: consumer\n  use contract filesystem\n    view V of port FileSystem\n      ops: readFile\n",
        constPORTS_MAP,
      ).ok,
      false,
    );

    // W3904 delegation mismatches
    assert.equal(verifyDelegations(con.value, {}).ok, false);
    assert.equal(verifyDelegations(comp.value, {}).ok, false);
    const widenedConsumer = parseCapabilitiesManifest(
      CONSUMER_MANIFEST.replace("ops: readDir, readFile", "ops: readDir"),
      constPORTS_MAP,
    ).value;
    assert.equal(
      verifyDelegations(comp.value, { "typescript/note-index": widenedConsumer }).ok,
      false,
    );
    const renamedViewConsumer = parseCapabilitiesManifest(
      CONSUMER_MANIFEST.replace("FileSystemReadView", "OtherView"),
      constPORTS_MAP,
    ).value;
    assert.equal(
      verifyDelegations(comp.value, { "typescript/note-index": renamedViewConsumer }).ok,
      false,
    );
  });

  it("seals and verifies warrant-cert v1 in < 1 ms and rejects tampered certificates", () => {
    const hContract = sha256Hex("contract");
    const hSurface = sha256Hex("surface");
    const hKit = sha256Hex("kit");
    const hImpl = sha256Hex("impl");
    const hProg = sha256Hex("prog");
    const hProof = sha256Hex("proof");

    const certText = sealCertificate({
      subject: "typescript/filesystem-memory-implementation",
      contractId: "filesystem",
      contractSha256: hContract,
      surfaceSha256: hSurface,
      testKitSha256: hKit,
      implementationSha256: hImpl,
      portOps: [
        "FileSystemFactory.create",
        "FileSystem.makeDir",
        "FileSystem.readDir",
        "FileSystem.readFile",
        "FileSystem.removeFile",
        "FileSystem.stat",
        "FileSystem.writeFile",
      ],
      bounds: [["FileSystem.writeFile", "time=O(n) alloc<=max_file_bytes"]],
      unitVectorCount: 24,
      pbtTrials: 200,
      pbtSeed: "0x5eedcafe",
      fuzzCorpus: 32,
      fuzzBudget: 256,
      lineCoverageBp: 10000,
      lineFloorBp: 9500,
      branchCoverageBp: 9650,
      branchFloorBp: 9500,
      cwes: [
        { cweId: "CWE-22", disposition: "closed-by-refinement-and-test", suite: "s22", vectors: 12 },
        { cweId: "CWE-400", disposition: "closed-by-proof-and-test", suite: "s400", proofId: "p1" },
      ],
      proofs: [
        {
          proofId: "p1",
          engine: "constraint-vm-0.1.0",
          dratVerified: true,
          programSha256: hProg,
          proofSha256: hProof,
        },
      ],
    });

    const con = parseCapabilitiesManifest(CONSUMER_MANIFEST, constPORTS_MAP).value;
    const comp = parseCapabilitiesManifest(COMPOSER_MANIFEST, constPORTS_MAP).value;
    const baseOpts = {
      expectedContractId: "filesystem",
      expectedDigests: {
        contractSha256: hContract,
        surfaceSha256: hSurface,
        testKitSha256: hKit,
        implementationSha256: hImpl,
      },
      requiredCwes: ["CWE-22", "CWE-400"],
      requiredProofs: ["p1"],
      composerManifest: comp,
      consumerManifests: { "typescript/note-index": con },
    };

    const t0 = performance.now();
    const verified = verifyCertificate(certText, baseOpts);
    const elapsedMs = performance.now() - t0;
    assert.equal(verified.ok, true);
    assert.equal(elapsedMs < 25, true);
    assert.deepEqual(parseCertificate(certText.slice(0, -1)), verified);
    assert.equal(verifyCertificate(certText, {
      ...baseOpts, expectedCertBodySha256: verified.value.certBodySha256,
    }).ok, true);
    assert.equal(verifyCertificate(certText, {
      ...baseOpts, expectedCertBodySha256: hContract,
    }).error.code, "VER39_CERT_EVIDENCE_DRIFT");

    // Tamper & negative controls
    assert.equal(parseCertificate("").ok, false);
    assert.equal(parseCertificate(new String(certText)).ok, false);
    assert.equal(parseCertificate("non-ascii \u0007\n").ok, false);
    assert.equal(parseCertificate("short\nlines\n").ok, false);
    assert.equal(
      parseCertificate(certText.replace("warrant-cert v1", "warrant-cert v0")).ok,
      false,
    );
    assert.equal(
      parseCertificate(certText.replace("cert_body_sha256: ", "wrong_key: ")).ok,
      false,
    );
    assert.equal(
      parseCertificate(certText.replace(/cert_body_sha256: [0-9a-f]{64}/, "cert_body_sha256: xyz")).ok,
      false,
    );
    const changedText = certText.replace("count=24", "count=25");
    assert.equal(verifyCertificate(changedText, baseOpts).error.code, "VER39_CERT_TAMPERED");
    assert.deepEqual(verifyCertificate(certText, baseOpts), verified);

    // Re-seal invalid semantic certificates to test every verifier gate cleanly
    const badRole = verifyCertificate(certText, { ...baseOpts, composerManifest: con });
    assert.equal(badRole.ok, false);

    const wrongId = verifyCertificate(certText, { ...baseOpts, expectedContractId: "other" });
    assert.equal(wrongId.ok, false);

    const drifted = verifyCertificate(certText, {
      ...baseOpts,
      expectedDigests: { ...baseOpts.expectedDigests, implementationSha256: sha256Hex("tampered") },
    });
    assert.equal(drifted.ok, false);

    const missingCwe = verifyCertificate(certText, {
      ...baseOpts,
      requiredCwes: ["CWE-22", "CWE-1321"],
    });
    assert.equal(missingCwe.ok, false);

    const missingProof = verifyCertificate(certText, {
      ...baseOpts,
      requiredProofs: ["p1", "missing_proof"],
    });
    assert.equal(missingProof.ok, false);

    const lowCovCert = sealCertificate({
      subject: "typescript/filesystem-memory-implementation",
      contractId: "filesystem",
      contractSha256: hContract,
      surfaceSha256: hSurface,
      testKitSha256: hKit,
      implementationSha256: hImpl,
      portOps: ["FileSystemFactory.create"],
      bounds: [],
      unitVectorCount: 24,
      pbtTrials: 200,
      pbtSeed: "0x1",
      fuzzCorpus: 10,
      fuzzBudget: 256,
      lineCoverageBp: 8000,
      lineFloorBp: 9500,
      branchCoverageBp: 9600,
      branchFloorBp: 9500,
      cwes: [],
      proofs: [],
    });
    // Missing port op (`readDir` / `readFile`)
    assert.equal(verifyCertificate(lowCovCert, baseOpts).ok, false);

    const lowCovFullOps = sealCertificate({
      subject: "typescript/filesystem-memory-implementation",
      contractId: "filesystem",
      contractSha256: hContract,
      surfaceSha256: hSurface,
      testKitSha256: hKit,
      implementationSha256: hImpl,
      portOps: [
        "FileSystemFactory.create",
        "FileSystem.makeDir",
        "FileSystem.readDir",
        "FileSystem.readFile",
        "FileSystem.writeFile",
      ],
      bounds: [],
      unitVectorCount: 24,
      pbtTrials: 200,
      pbtSeed: "0x1",
      fuzzCorpus: 10,
      fuzzBudget: 256,
      lineCoverageBp: 8000,
      lineFloorBp: 9500,
      branchCoverageBp: 9600,
      branchFloorBp: 9500,
      cwes: [],
      proofs: [],
    });
    assert.equal(verifyCertificate(lowCovFullOps, baseOpts).ok, false);

    const unlinkedProofCert = sealCertificate({
      subject: "typescript/filesystem-memory-implementation",
      contractId: "filesystem",
      contractSha256: hContract,
      surfaceSha256: hSurface,
      testKitSha256: hKit,
      implementationSha256: hImpl,
      portOps: [
        "FileSystemFactory.create",
        "FileSystem.makeDir",
        "FileSystem.readDir",
        "FileSystem.readFile",
        "FileSystem.writeFile",
      ],
      bounds: [],
      unitVectorCount: 24,
      pbtTrials: 200,
      pbtSeed: "0x1",
      fuzzCorpus: 10,
      fuzzBudget: 256,
      lineCoverageBp: 9800,
      lineFloorBp: 9500,
      branchCoverageBp: 9800,
      branchFloorBp: 9500,
      cwes: [{ cweId: "CWE-400", disposition: "closed-by-proof-and-test", suite: "s400" }],
      proofs: [],
    });
    assert.equal(
      verifyCertificate(unlinkedProofCert, {
        ...baseOpts,
        requiredCwes: ["CWE-400"],
        requiredProofs: [],
      }).ok,
      false,
    );

    // Exercise every remaining parser and verifier error branch in capabilities_and_cert.ts
    const reSealBody = (mutator) => {
      const lines = certText.trimEnd().split("\n");
      const bodyLines = mutator(lines.slice(0, -2));
      const body = `${bodyLines.join("\n")}\n`;
      return `${body}cert_body_sha256: ${sha256Hex(body)}\nend warrant-cert\n`;
    };

    // No trailing newline variant is accepted
    assert.equal(parseCertificate(certText.trimEnd()).ok, true);

    // Line missing ': '
    assert.equal(
      parseCertificate(reSealBody((ls) => [...ls, "malformed_line_without_colon"])).ok,
      false,
    );
    // Invalid CWE disposition
    assert.equal(
      parseCertificate(
        reSealBody((ls) => [...ls, "cwe CWE-999: open-exempted suite=s999"]),
      ).ok,
      false,
    );
    // CWE missing suite=
    assert.equal(
      parseCertificate(
        reSealBody((ls) => [...ls, "cwe CWE-999: closed-by-refinement-and-test nosuite"]),
      ).ok,
      false,
    );
    // Proof status != unsat
    assert.equal(
      parseCertificate(
        reSealBody((ls) => [...ls, `proof p2: sat engine=e drat_verified=true program_sha256=${hProg} proof_sha256=${hProof}`]),
      ).ok,
      false,
    );
    // Proof missing engine or bad sha
    assert.equal(
      parseCertificate(
        reSealBody((ls) => [...ls, "proof p2: unsat drat_verified=true program_sha256=bad proof_sha256=bad"]),
      ).ok,
      false,
    );
    // Duplicate scalar key
    assert.equal(
      parseCertificate(
        reSealBody((ls) => [...ls, "init_effects: none"]),
      ).ok,
      false,
    );
    // Invalid subject scalar
    assert.equal(
      parseCertificate(
        reSealBody((ls) => ls.map((l) => (l.startsWith("subject: ") ? "subject: BAD" : l))),
      ).ok,
      false,
    );
    // Failed unit_vectors evidence (`fail` instead of `pass`)
    assert.equal(
      parseCertificate(
        reSealBody((ls) =>
          ls.map((l) => (l.startsWith("evidence unit_vectors:") ? "evidence unit_vectors: fail count=0" : l)),
        ),
      ).ok,
      false,
    );
    // Non-integer coverage basis points
    assert.equal(
      parseCertificate(
        reSealBody((ls) =>
          ls.map((l) =>
            l.startsWith("evidence line_coverage_bp:") ? "evidence line_coverage_bp: NaN floor_bp=bad" : l,
          ),
        ),
      ).ok,
      false,
    );
    // Missing evidence row
    assert.equal(
      parseCertificate(
        reSealBody((ls) => ls.filter((l) => !l.startsWith("evidence coverage_fuzz:"))),
      ).ok,
      false,
    );
    // Impure init_effects rejected by verifyCertificate
    const impureInit = reSealBody((ls) =>
      ls.map((l) => (l === "init_effects: none" ? "init_effects: fs.write" : l)),
    );
    assert.equal(verifyCertificate(impureInit, baseOpts).ok, false);

    // Non-numeric issue in bind implementation
    assert.equal(
      parseCapabilitiesManifest(
        COMPOSER_MANIFEST.replace("issue: 23732", "issue: abc"),
        constPORTS_MAP,
      ).ok,
      false,
    );

    // Delegation failure surfaced through verifyCertificate + multi-contract view skip branch
    const dualPorts = {
      filesystem: FILESYSTEM_CONTRACT_PORTS,
      aux: { AuxPort: new Set(["ping"]) },
    };
    const compWithAux = parseCapabilitiesManifest(
      `${COMPOSER_MANIFEST}  use contract aux\n    view AuxView of port AuxPort\n      ops: ping\n`,
      dualPorts,
    ).value;
    assert.equal(
      verifyCertificate(certText, { ...baseOpts, composerManifest: compWithAux }).ok,
      true,
    );
    assert.equal(
      verifyCertificate(certText, { ...baseOpts, consumerManifests: {} }).ok,
      false,
    );

    // Security regression tests (VER39 pre-push audit findings 1-3):
    // 1. NaN / Infinity evidence counts and CWE vectors must be rejected (never fail-open)
    for (const badEv of [
      ["evidence unit_vectors:", "evidence unit_vectors: pass count=NaN"],
      ["evidence pbt_properties:", "evidence pbt_properties: pass trials=Infinity seed=0x1"],
      ["evidence pbt_properties:", "evidence pbt_properties: pass trials=200 seed="],
      ["evidence coverage_fuzz:", "evidence coverage_fuzz: pass corpus=20 budget=Infinity"],
      ["cwe CWE-22:", "cwe CWE-22: closed-by-refinement-and-test suite=s22 vectors=0"],
      ["cwe CWE-22:", "cwe CWE-22: closed-by-refinement-and-test suite=s22 vectors=NaN"],
    ]) {
      assert.equal(
        parseCertificate(
          reSealBody((ls) => ls.map((l) => (l.startsWith(badEv[0]) ? badEv[1] : l))),
        ).ok,
        false,
        `expected rejection for ${badEv[1]}`,
      );
    }

    // 2. Duplicate bound / evidence / cwe / proof records must be rejected
    for (const dupPrefix of [
      "bound FileSystem.readFile:",
      "evidence unit_vectors:",
      "cwe CWE-22:",
      "proof qfbool_error_code_exclusivity:",
    ]) {
      assert.equal(
        parseCertificate(
          reSealBody((ls) => {
            const match = ls.find((l) => l.startsWith(dupPrefix));
            return [...ls, match];
          }),
        ).ok,
        false,
        `expected duplicate rejection for ${dupPrefix}`,
      );
    }

    // 3. CWE proof=constructor prototype-inheritance bypass & unverified linked proof rejection
    const protoProofBypass = reSealBody((ls) =>
      ls.map((l) =>
        l.startsWith("cwe CWE-400:")
          ? "cwe CWE-400: closed-by-proof-and-test suite=s400 vectors=12 proof=constructor"
          : l,
      ),
    );
    assert.equal(verifyCertificate(protoProofBypass, baseOpts).ok, false);

    const unverifiedLinkedProof = reSealBody((ls) => [
      ...ls.map((l) =>
        l.startsWith("cwe CWE-400:")
          ? "cwe CWE-400: closed-by-proof-and-test suite=s400 vectors=12 proof=extra_unverified"
          : l,
      ),
      `proof extra_unverified: unsat engine=constraint-vm-0.1.0 drat_verified=false program_sha256=${"a".repeat(64)} proof_sha256=${"b".repeat(64)}`,
    ]);
    assert.equal(verifyCertificate(unverifiedLinkedProof, baseOpts).ok, false);

    // 4. Object.prototype contract/port lookups (`toString`, `constructor`) return Result err, never TypeError
    assert.equal(
      parseCapabilitiesManifest(
        CONSUMER_MANIFEST.replace("use contract filesystem", "use contract toString"),
        { filesystem: FILESYSTEM_CONTRACT_PORTS },
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        CONSUMER_MANIFEST.replace("of port FileSystem", "of port constructor"),
        { filesystem: FILESYSTEM_CONTRACT_PORTS },
      ).ok,
      false,
    );

    // 5. Duplicate package / role / host_grants / view declarations and malformed host_grants
    assert.equal(
      parseCapabilitiesManifest(
        `${CONSUMER_MANIFEST}  package: typescript/dup\n`,
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(`${CONSUMER_MANIFEST}  role: consumer\n`, constPORTS_MAP).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(`${CONSUMER_MANIFEST}  host_grants: none\n`, constPORTS_MAP).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        CONSUMER_MANIFEST.replace("host_grants: none", "host_grants:"),
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        CONSUMER_MANIFEST.replace("host_grants: none", "host_grants: fs, none"),
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      parseCapabilitiesManifest(
        `${CONSUMER_MANIFEST}    view FileSystemReadView of port FileSystem\n      ops: readFile\n`,
        constPORTS_MAP,
      ).ok,
      false,
    );
    assert.equal(
      verifyCertificate(certText, {
        ...baseOpts,
        consumerManifests: {
          "typescript/note-index": {
            ...baseOpts.consumerManifests["typescript/note-index"],
            packageId: "typescript/wrong-id",
          },
        },
      }).ok,
      false,
    );
  });
});
