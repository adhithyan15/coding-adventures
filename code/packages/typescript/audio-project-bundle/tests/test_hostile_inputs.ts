import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  AssetKind,
  AssetRef,
  AudacityLabel,
  AutosaveJournal,
  BundleError,
  CanonicalRelPath,
  EdlDocument,
  EdlEditType,
  EdlEvent,
  EdlFrameRate,
  JournalEntry,
  JournalOpKind,
  JournalRecovery,
  MAX_ALLOC_BYTES,
  MAX_ASSETS,
  MAX_ASSET_BYTES,
  MAX_EDL_BYTES,
  MAX_EDL_EVENTS,
  MAX_EDL_LINE_BYTES,
  MAX_JOURNAL_BYTES,
  MAX_JOURNAL_ENTRIES,
  MAX_JOURNAL_PAYLOAD_BYTES,
  MAX_JSON_DEPTH,
  MAX_JSON_NUMBER_BYTES,
  MAX_JSON_STRING_BYTES,
  MAX_LABELS,
  MAX_LABEL_BYTES,
  MAX_LABEL_TEXT_BYTES,
  MAX_MANIFEST_BYTES,
  MAX_PATH_BYTES,
  MAX_PATH_SEGMENTS,
  MAX_SEGMENT_BYTES,
  MAX_TRACKS,
  MAX_WORK_BUDGET,
  ProjectManifest,
  RecoveryStopReason,
  SCHEMA_VERSION,
  SUBNORMAL_THRESHOLD,
  Sha256Hasher,
  Timecode,
  U64_MAX,
  WorkBudget,
  assertAssetRef,
  assertAudacityLabel,
  assertAutosaveJournal,
  assertCanonicalRelPath,
  assertEdlDocument,
  assertEdlEditType,
  assertEdlEvent,
  assertJournalEntry,
  assertPlainRecord,
  assertProjectManifest,
  assertRecoveryStopReason,
  assertSha256Hasher,
  assertTimecode,
  assertWorkBudget,
  copyDenseArray,
  decodeHexDigest,
  encodeHexLower,
  formatAudacityLabels,
  formatCmx3600Edl,
  isForbiddenControlOrBidi,
  isRealFloat64Array,
  isRealUint8Array,
  isWindowsReservedDeviceName,
  parseAssetKind,
  parseAudacityLabels,
  parseCmx3600Edl,
  parseEdlFrameRate,
  parseJournalOpKind,
  parseJsonBudgeted,
  readOwnProp,
  recoverJournal,
  resolveWorkBudget,
  safeFormatValue,
  safeText,
  serializeCanonicalJsonBudgeted,
  sha256Bytes,
  utf8DecodeStrict,
  validateAllocBudgetU64,
  validateAssetBudgetU64,
  validateAssetId,
  validateBytesInput,
  validateEdlLabelBoundsU64,
  validateFiniteF64,
  validateJournalStepU64,
  validateManifestBytesU64,
  validateNonNegSafeInt,
  validateNonSymlinkMetadata,
  validatePathBoundsU64,
  validateProjectName,
  validateRelativePath,
  validateSampleRate,
  validateSignedSafeInt,
  validateStrUtf8Bounded,
  validateU32,
  validateU64,
  validateWorkBudgetU64,
  verifyAssetBytes,
  verifyChainStepU64,
  verifyJournalStrict,
} from "../src/index.js";

const enc = new TextEncoder();

describe("AUD10 Zero-CVE Hostile Input Tests", () => {
  it("blocks CWE-22 path traversal, Windows devices, BIDI spoofing, and symlinks", () => {
    const budget = WorkBudget.new();

    const badPaths = [
      "",
      ".",
      "..",
      "../secret.wav",
      "audio/../secret.wav",
      "audio/./take.wav",
      "/etc/passwd",
      "/",
      "audio/",
      "audio//take.wav",
      "\\windows\\system32",
      "\\\\server\\share\\clip.wav",
      "..\\clip.wav",
      "audio\\take.wav",
      "C:",
      "C:clip.wav",
      "C:\\audio\\clip.wav",
      "C:/audio/clip.wav",
      "clip.wav:Zone.Identifier",
      "audio:stream/clip.wav",
      "clip\0.wav",
      "audio/\x01bad.wav",
      "audio/\x7fbad.wav",
      "audio/clip\n.wav",
      "audio/clip\t.wav",
      "audio/bad*name.wav",
      "audio/bad?name.wav",
      'audio/bad"name.wav',
      "audio/bad<name.wav",
      "audio/bad>name.wav",
      "audio/bad|name.wav",
      " leading.wav",
      "audio/foo. ",
      "CON .wav",
      "audio/trailing ",
      "audio/trailing.",
      "audio/con.",
      "audio/con.wav",
      "PRN",
      "aux.txt",
      "audio/NUL.wav",
      "audio/sub/nul.tar.gz",
      "CONIN$",
      "CONOUT$.txt",
      "audio/CLOCK$",
      "audio/COM\u00B9.wav",
      "audio/LPT\u00B2.txt",
      "audio/com\u00B3",
      "audio/lpt\u00B9.flac",
      "audio/take_\u202Evaw.exe",
      "audio/\uFEFFclip.wav",
      "audio/clip\u200B.wav",
      "audio/soft\u00ADhyphen.wav",
      "audio/nbsp\u00A0clip.wav",
      "audio/\uD800lone.wav",
      "a".repeat(MAX_PATH_BYTES + 1),
      "a".repeat(MAX_SEGMENT_BYTES + 1),
      new Array(MAX_PATH_SEGMENTS + 1).fill("s").join("/"),
    ];
    for (let n = 1; n <= 9; n++) {
      badPaths.push(`COM${n}`, `audio/com${n}.wav`, `LPT${n}`, `audio/lpt${n}.flac`);
    }

    for (const p of badPaths) {
      assert.throws(() => validateRelativePath(p, budget), BundleError);
    }

    for (const ok of [
      "audio/console.wav",
      "audio/v1.2.take_01-final.wav",
      "audio/aux_bus.wav",
      "takes/my clip 01.wav",
    ]) {
      assert.equal(validateRelativePath(ok, budget).asStr(), ok);
    }

    assert.equal(isWindowsReservedDeviceName("COM\u00B9.wav"), true);
    assert.equal(isWindowsReservedDeviceName("regular.wav"), false);

    const asset = AssetRef.fromBytes(
      "c1",
      AssetKind.AUDIO_PCM,
      "audio/c1.wav",
      enc.encode("pcm"),
      budget,
    );
    const assetMap = asset.toJsonValue();
    const hexDigest = assetMap.get("content_sha256") as string;
    const bindHex = assetMap.get("binding_sha256") as string;

    for (const badKind of [
      "symlink",
      "junction",
      "hardlink",
      "reparse",
      "device",
      "fifo",
      "socket",
    ]) {
      const raw = enc.encode(
        `{"schema_version":"${SCHEMA_VERSION}","project_name":"P",` +
          `"sample_rate_hz":48000,"frame_rate":"30","tracks_count":1,` +
          `"assets":[{"asset_id":"c1","kind":"${badKind}",` +
          `"rel_path":"audio/c1.wav","byte_len":3,` +
          `"content_sha256":"${hexDigest}","binding_sha256":"${bindHex}"}]}`,
      );
      assert.throws(
        () => ProjectManifest.fromJsonBytes(raw, budget),
        (err: unknown) => err instanceof BundleError && err.kind === "PathViolation",
      );
    }

    for (const marker of ['"is_symlink":true', '"is_symlink":false']) {
      const rawM = enc.encode(
        `{"schema_version":"${SCHEMA_VERSION}","project_name":"P",` +
          `"sample_rate_hz":48000,"frame_rate":"30",${marker},` +
          `"tracks_count":1,"assets":[]}`,
      );
      assert.throws(
        () => ProjectManifest.fromJsonBytes(rawM, budget),
        (err: unknown) => err instanceof BundleError && err.kind === "PathViolation",
      );
    }

    const rawTarget = enc.encode(
      `{"schema_version":"${SCHEMA_VERSION}","project_name":"P",` +
        `"sample_rate_hz":48000,"frame_rate":"30","tracks_count":1,` +
        `"assets":[{"asset_id":"c1","kind":"audio_pcm",` +
        `"rel_path":"audio/c1.wav","byte_len":3,` +
        `"content_sha256":"${hexDigest}","binding_sha256":"${bindHex}",` +
        `"symlink_target":"/etc/passwd"}]}`,
    );
    assert.throws(
      () => ProjectManifest.fromJsonBytes(rawTarget, budget),
      (err: unknown) => err instanceof BundleError && err.kind === "PathViolation",
    );

    assert.throws(
      () => validateNonSymlinkMetadata("regular", true, false),
      (err: unknown) => err instanceof BundleError && err.kind === "PathViolation",
    );
    assert.throws(
      () => validateNonSymlinkMetadata("regular", undefined, true),
      (err: unknown) => err instanceof BundleError && err.kind === "PathViolation",
    );
  });

  it("blocks hostile JSON bounds, duplicate keys, trailing data, and non-finite floats", () => {
    const budget = WorkBudget.new();

    const huge = new Uint8Array(MAX_MANIFEST_BYTES + 1).fill(0x20);
    assert.throws(
      () => parseJsonBudgeted(huge, budget),
      (err: unknown) =>
        err instanceof BundleError && err.limit === "MAX_MANIFEST_BYTES",
    );

    const tooDeep = enc.encode(
      "[".repeat(MAX_JSON_DEPTH + 1) + "0" + "]".repeat(MAX_JSON_DEPTH + 1),
    );
    assert.throws(
      () => parseJsonBudgeted(tooDeep, budget),
      (err: unknown) =>
        err instanceof BundleError && err.limit === "MAX_JSON_DEPTH",
    );

    const exactDeep = enc.encode(
      "[".repeat(MAX_JSON_DEPTH) + "0" + "]".repeat(MAX_JSON_DEPTH),
    );
    const parsedDeep = parseJsonBudgeted(exactDeep, budget);
    assert.deepEqual(
      serializeCanonicalJsonBudgeted(parsedDeep, budget),
      exactDeep,
    );

    let nested: unknown = 1;
    for (let i = 0; i <= MAX_JSON_DEPTH; i++) {
      nested = [nested];
    }
    assert.throws(
      () => serializeCanonicalJsonBudgeted(nested, budget),
      (err: unknown) =>
        err instanceof BundleError && err.limit === "MAX_JSON_DEPTH",
    );

    assert.throws(
      () => parseJsonBudgeted(enc.encode('{"a":1,"a":2}'), budget),
      (err: unknown) =>
        err instanceof BundleError && err.kind === "DuplicateKey",
    );
    assert.throws(
      () => parseJsonBudgeted(enc.encode('{"outer":{"k":1,"k":2}}'), budget),
      (err: unknown) =>
        err instanceof BundleError && err.kind === "DuplicateKey",
    );

    for (const trailing of ['{"a":1} trailing', "[1,2] 3"]) {
      assert.throws(
        () => parseJsonBudgeted(enc.encode(trailing), budget),
        (err: unknown) =>
          err instanceof BundleError && err.kind === "MalformedJson",
      );
    }

    const badJsonCases: Uint8Array[] = [
      enc.encode(""),
      enc.encode("   "),
      enc.encode("NaN"),
      enc.encode("Infinity"),
      enc.encode("-Infinity"),
      enc.encode("[1, NaN]"),
      enc.encode("1e500"),
      enc.encode("01"),
      enc.encode("+1"),
      enc.encode(".5"),
      enc.encode("1."),
      enc.encode("1e"),
      enc.encode("[1,]"),
      enc.encode('{"a":1,}'),
      enc.encode('"\\uD800"'),
      enc.encode('"\\uDC00"'),
      enc.encode('"\\uD800\\u0041"'),
      enc.encode('"raw\nnewline"'),
      enc.encode('"\\q"'),
      enc.encode("tru"),
      enc.encode("fals"),
      enc.encode("nul"),
      new Uint8Array([0x22, 0xff, 0x22]),
      new Uint8Array([0x22, 0xc2, 0x22]),
    ];
    for (const bj of badJsonCases) {
      assert.throws(() => parseJsonBudgeted(bj, budget), BundleError);
    }

    for (const nonFin of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
      assert.throws(
        () => serializeCanonicalJsonBudgeted(nonFin, budget),
        BundleError,
      );
    }

    for (const badObj of [
      new Uint8Array([1]),
      new Map<unknown, unknown>([[1, "non-str-key"]]),
      () => undefined,
      Symbol("x"),
    ]) {
      assert.throws(
        () => serializeCanonicalJsonBudgeted(badObj, budget),
        BundleError,
      );
    }

    const hugeStr = enc.encode(`"${"x".repeat(MAX_JSON_STRING_BYTES + 1)}"`);
    assert.throws(
      () => parseJsonBudgeted(hugeStr, budget),
      (err: unknown) =>
        err instanceof BundleError && err.limit === "MAX_JSON_STRING_BYTES",
    );
  });

  it("blocks prototype pollution, TOCTOU, sparse arrays, and WorkBudget bypass", () => {
    // Prototype pollution via __proto__ JSON key is safely contained in Map
    const budget = WorkBudget.new();
    const protoJson = parseJsonBudgeted(
      enc.encode('{"__proto__":{"polluted":true},"constructor":1}'),
      budget,
    ) as Map<string, unknown>;
    assert.ok(protoJson instanceof Map);
    assert.equal(({} as Record<string, unknown>).polluted, undefined);
    assert.equal(protoJson.has("__proto__"), true);

    // assertPlainRecord / readOwnProp / copyDenseArray
    assert.throws(
      () => assertPlainRecord(JSON.parse('{"__proto__":1}'), "obj"),
      BundleError,
    );
    class CustomProto {}
    assert.throws(
      () => assertPlainRecord(new CustomProto(), "obj"),
      BundleError,
    );
    assert.equal(readOwnProp({ a: 1 }, "__proto__"), undefined);
    assert.equal(readOwnProp({ a: 1 }, "constructor"), undefined);
    assert.equal(readOwnProp({ a: 1 }, "prototype"), undefined);
    assert.equal(readOwnProp({ a: 1 }, "toString"), undefined);
    assert.equal(readOwnProp({ a: 1 }, "a"), 1);

    // Sparse array bomb
    const sparse = new Array<number>(100);
    sparse[0] = 1;
    assert.throws(
      () => copyDenseArray(sparse, "arr", 200, "MAX"),
      BundleError,
    );
    assert.throws(
      () => copyDenseArray([], "arr", -1, "MAX"),
      BundleError,
    );

    // TypedArray spoofing / detached buffer
    const fakeU8 = Object.create(Uint8Array.prototype);
    assert.equal(isRealUint8Array(fakeU8), false);
    const overridden = new Uint8Array(4);
    Object.defineProperty(overridden, "length", { value: 999 });
    assert.equal(isRealUint8Array(overridden), false);
    assert.equal(isRealFloat64Array(new Float64Array(2)), true);
    assert.equal(isRealFloat64Array([1, 2]), false);

    // Detached ArrayBuffer
    const buf = new ArrayBuffer(8);
    const detachedView = new Uint8Array(buf);
    structuredClone(buf, { transfer: [buf] });
    assert.equal(isRealUint8Array(detachedView), false);

    // WeakSet-spoofed WorkBudget rejected
    const fakeBudget = Object.create(WorkBudget.prototype);
    assert.throws(() => assertWorkBudget(fakeBudget), BundleError);
    assert.throws(() => resolveWorkBudget(fakeBudget), BundleError);

    // WorkBudget exhaustion zeroes remaining and never rolls back
    const small = WorkBudget.withLimits(10, 64);
    assert.throws(
      () => small.charge(11),
      (err: unknown) =>
        err instanceof BundleError && err.kind === "WorkBudgetExhausted",
    );
    assert.equal(small.remaining(), 0);
    assert.throws(
      () => small.charge(1),
      (err: unknown) =>
        err instanceof BundleError && err.kind === "WorkBudgetExhausted",
    );

    const allocSmall = WorkBudget.withLimits(100, 16);
    assert.throws(
      () => allocSmall.chargeAlloc(32),
      (err: unknown) =>
        err instanceof BundleError && err.limit === "MAX_ALLOC_BYTES",
    );
    assert.equal(allocSmall.remainingAlloc(), 0);
    assert.throws(
      () => allocSmall.checkAvailable(1, 1),
      (err: unknown) =>
        err instanceof BundleError && err.limit === "MAX_ALLOC_BYTES",
    );
    assert.throws(() => WorkBudget.withLimits(MAX_WORK_BUDGET + 1), BundleError);
    assert.throws(
      () => WorkBudget.withLimits(10, MAX_ALLOC_BYTES + 1),
      BundleError,
    );
  });

  it("enforces manifest asset caps, bindings, and type checks", () => {
    const budget = WorkBudget.new();

    assert.throws(
      () => validateAssetBudgetU64(BigInt(MAX_ASSETS), 1n),
      (err: unknown) =>
        err instanceof BundleError && err.limit === "MAX_ASSETS",
    );

    const realAsset = AssetRef.fromBytes(
      "real",
      AssetKind.AUDIO_PCM,
      "audio/real.wav",
      enc.encode("hello"),
      budget,
    );
    assert.throws(
      () => verifyAssetBytes(realAsset, enc.encode("hellx"), budget),
      (err: unknown) =>
        err instanceof BundleError && err.kind === "ChecksumMismatch",
    );
    assert.throws(
      () => verifyAssetBytes(realAsset, enc.encode("hello!"), budget),
      (err: unknown) =>
        err instanceof BundleError && err.kind === "ChecksumMismatch",
    );

    const mOk = ProjectManifest.new("Orig", 48_000, EdlFrameRate.FPS_24, 2);
    mOk.addAsset(realAsset, budget);
    const validJson = new TextDecoder().decode(mOk.toCanonicalJsonBytes(budget));

    const badFr = validJson.replace('"frame_rate":"24"', '"frame_rate":[1,2,3]');
    assert.throws(
      () => ProjectManifest.fromJsonBytes(enc.encode(badFr), budget),
      (err: unknown) =>
        err instanceof BundleError && err.field === "frame_rate",
    );

    const boolSr = validJson.replace(
      '"sample_rate_hz":48000',
      '"sample_rate_hz":true',
    );
    assert.throws(
      () => ProjectManifest.fromJsonBytes(enc.encode(boolSr), budget),
      BundleError,
    );

    const boolTc = validJson.replace('"tracks_count":2', '"tracks_count":false');
    assert.throws(
      () => ProjectManifest.fromJsonBytes(enc.encode(boolTc), budget),
      BundleError,
    );

    const contentHex = realAsset.toJsonValue().get("content_sha256") as string;
    const noBind = enc.encode(
      `{"schema_version":"${SCHEMA_VERSION}","project_name":"P",` +
        `"sample_rate_hz":48000,"frame_rate":"30","tracks_count":1,` +
        `"assets":[{"asset_id":"c1","kind":"audio_pcm",` +
        `"rel_path":"audio/c1.wav","byte_len":5,` +
        `"content_sha256":"${contentHex}"}]}`,
    );
    assert.throws(
      () => ProjectManifest.fromJsonBytes(noBind, budget),
      (err: unknown) =>
        err instanceof BundleError && err.field === "binding_sha256",
    );
  });

  it("blocks hostile journal corruption, truncation, sequence errors, and limits", () => {
    const budget = WorkBudget.new();
    const journal = AutosaveJournal.new();
    for (let i = 0; i < 5; i++) {
      journal.append(
        JournalOpKind.ADD_LABEL,
        enc.encode(`${i}.0\t${i}.5\tMark ${i}\n`),
        budget,
      );
    }
    const encoded = journal.encodeBytes(budget);

    // Flip 1 byte in payload of entry 4
    const tampered = new Uint8Array(encoded);
    tampered[tampered.byteLength - 3] ^= 0x01;
    assert.throws(
      () => verifyJournalStrict(tampered, budget),
      (err: unknown) =>
        err instanceof BundleError &&
        err.kind === "ChecksumMismatch" &&
        err.seq === 4,
    );

    const rec = recoverJournal(tampered, budget);
    assert.equal(rec.entries.length, 4);
    assert.equal(rec.stopReason.kind, "CorruptEntryAt");
    assert.equal(rec.stopReason.seq, 4);

    // Corrupt seq in entry 2
    const seqTampered = new Uint8Array(encoded);
    // Entry 0 header+payload: locate entry 2 via prefix lengths
    const entries = journal.entries();
    const off2 =
      6 +
      (81 + entries[0].payload.byteLength) +
      (81 + entries[1].payload.byteLength);
    seqTampered[off2] = 99;
    const recSeq = recoverJournal(seqTampered, budget);
    assert.equal(recSeq.entries.length, 2);
    assert.equal(recSeq.stopReason.kind, "SequenceErrorAt");
    assert.equal(recSeq.stopReason.expected, 2);
    assert.equal(recSeq.stopReason.actual, 99);

    assert.throws(
      () => verifyJournalStrict(seqTampered, budget),
      (err: unknown) =>
        err instanceof BundleError && err.kind === "SequenceError",
    );

    // Bad header / magic / version
    assert.throws(() => verifyJournalStrict(enc.encode("AJR"), budget), BundleError);
    assert.throws(
      () => verifyJournalStrict(enc.encode("BAD1\x01\x00"), budget),
      BundleError,
    );
    assert.throws(
      () => verifyJournalStrict(enc.encode("AJR1\x02\x00"), budget),
      BundleError,
    );

    // Empty and wrong-type UpdateMetadata
    const manifest = ProjectManifest.new("M", 48_000, EdlFrameRate.FPS_30, 1);
    const jEmpty = AutosaveJournal.new();
    jEmpty.append(JournalOpKind.UPDATE_METADATA, enc.encode("{}"), budget);
    assert.throws(
      () => AutosaveJournal.replayManifest(manifest, jEmpty.entries(), budget),
      BundleError,
    );

    const jBadType = AutosaveJournal.new();
    jBadType.append(
      JournalOpKind.UPDATE_METADATA,
      enc.encode('{"project_name":"Ok","tracks_count":true}'),
      budget,
    );
    assert.throws(
      () =>
        AutosaveJournal.replayManifest(manifest, jBadType.entries(), budget),
      BundleError,
    );

    assert.throws(
      () =>
        validateJournalStepU64(
          BigInt(MAX_JOURNAL_ENTRIES),
          BigInt(MAX_JOURNAL_ENTRIES),
          BigInt(MAX_JOURNAL_ENTRIES),
        ),
      (err: unknown) =>
        err instanceof BundleError && err.limit === "MAX_JOURNAL_ENTRIES",
    );
    assert.throws(
      () =>
        new Uint8Array(MAX_JOURNAL_PAYLOAD_BYTES + 1) &&
        journal.append(
          JournalOpKind.ADD_LABEL,
          new Uint8Array(MAX_JOURNAL_PAYLOAD_BYTES + 1),
          budget,
        ),
      (err: unknown) =>
        err instanceof BundleError &&
        err.limit === "MAX_JOURNAL_PAYLOAD_BYTES",
    );
    assert.equal(MAX_JOURNAL_BYTES, 33_554_432);
  });

  it("blocks hostile CMX 3600 EDL and Audacity label inputs (CWE-116 / CWE-20 / CWE-400)", () => {
    const budget = WorkBudget.new();

    for (const badEdl of [
      "001 R1 A1 C 24:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n",
      "001 R1 A1 C 00:60:00:00 00:60:01:00 00:00:00:00 00:00:01:00\n",
      "001 R1 A1 C 00:00:00:24 00:00:01:00 00:00:00:00 00:00:01:00\n",
      "001 R1 A1 C 00:00:05:00 00:00:04:00 00:00:00:00 00:00:01:00\n",
      "001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:05:00 00:00:04:00\n",
      "001 R1 A1 C 00:00:00;00 00:00:01;00 00:00:00;00 00:00:01;00\n",
      "002 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n" +
        "001 R1 A1 C 00:00:01:00 00:00:02:00 00:00:01:00 00:00:02:00\n",
      "FCM: DROP FRAME\n001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n",
      "* COMMENT: BEFORE EVENT\n",
      "001 R1 A1 Z 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n",
    ]) {
      assert.throws(
        () => parseCmx3600Edl(badEdl, EdlFrameRate.FPS_24, budget),
        BundleError,
      );
    }

    const badDf =
      "FCM: DROP FRAME\n001 R1 A1 C 00:01:00;00 00:01:01;00 00:00:00;00 00:00:01;00\n";
    assert.throws(
      () => parseCmx3600Edl(badDf, EdlFrameRate.FPS_29_97, budget),
      BundleError,
    );

    const longLine = `TITLE: ${"A".repeat(MAX_EDL_LINE_BYTES + 1)}\n`;
    assert.throws(
      () => parseCmx3600Edl(longLine, EdlFrameRate.FPS_24, budget),
      (err: unknown) =>
        err instanceof BundleError && err.limit === "MAX_EDL_LINE_BYTES",
    );

    const hugeEdl = " ".repeat(MAX_EDL_BYTES + 1);
    assert.throws(
      () => parseCmx3600Edl(hugeEdl, EdlFrameRate.FPS_24, budget),
      (err: unknown) =>
        err instanceof BundleError && err.limit === "MAX_EDL_BYTES",
    );

    assert.throws(
      () => validateEdlLabelBoundsU64(BigInt(MAX_EDL_EVENTS + 1), 0n),
      (err: unknown) =>
        err instanceof BundleError && err.limit === "MAX_EDL_EVENTS",
    );

    // CWE-116 newline/control injection in reel / title / clipName / comment rejected
    assert.throws(
      () =>
        new EdlEvent({
          eventNum: 1,
          reel: "R1\n002 INJECTED",
          track: "A1",
          editType: EdlEditType.cut(),
          transitionFrames: 0,
          srcIn: new Timecode(0, 0, 0, 0),
          srcOut: new Timecode(0, 0, 5, 0),
          recIn: new Timecode(0, 0, 0, 0),
          recOut: new Timecode(0, 0, 5, 0),
        }),
      BundleError,
    );
    assert.throws(
      () =>
        new EdlDocument({
          title: "TITLE\uFEFF",
          frameRate: EdlFrameRate.FPS_24,
          dropFrame: false,
          events: [],
        }),
      BundleError,
    );

    for (const badLbl of [
      "\n",
      "NaN\t1.0\tA\n",
      "0.0\tInf\tA\n",
      "-0.1\t1.0\tA\n",
      "-0.0\t1.0\tA\n",
      "1_0.0\t20.0\tA\n",
      "2.0\t1.0\tInverted\n",
      "2.0\t3.0\tFirst\n1.0\t2.0\tDecreasing\n",
      "0.0\t1.0\tExtra\tTab\n",
      "0.0\t1.0\n",
      "0.0\t1.0\tBad\x00Null\n",
      "0.0\t1.0\tlbl\u200B\n",
    ]) {
      assert.throws(() => parseAudacityLabels(badLbl, budget), BundleError);
    }

    const hugeLblText = `0.0\t1.0\t${"x".repeat(MAX_LABEL_TEXT_BYTES + 1)}\n`;
    assert.throws(
      () => parseAudacityLabels(hugeLblText, budget),
      (err: unknown) =>
        err instanceof BundleError && err.limit === "MAX_LABEL_TEXT_BYTES",
    );

    const hugeLblFile = " ".repeat(MAX_LABEL_BYTES + 1);
    assert.throws(
      () => parseAudacityLabels(hugeLblFile, budget),
      (err: unknown) =>
        err instanceof BundleError && err.limit === "MAX_LABEL_BYTES",
    );

    const tooMany = "0.0\t1.0\tx\n".repeat(MAX_LABELS + 1);
    assert.throws(
      () => parseAudacityLabels(tooMany, budget),
      (err: unknown) =>
        err instanceof BundleError && err.limit === "MAX_LABELS",
    );

    // FTZ subnormal threshold & -0.0 canonicalization
    const subLbl = AudacityLabel.create(
      1.0e-35,
      SUBNORMAL_THRESHOLD * 0.5,
      "tiny",
    );
    assert.equal(Object.is(subLbl.startSec, 0), true);
    assert.equal(Object.is(subLbl.endSec, 0), true);
    assert.equal(Object.is(validateFiniteF64(-0.0), 0), true);
    assert.equal(Object.is(validateFiniteF64(1.0e-31), 0), true);
    const fmtSub = formatAudacityLabels([subLbl], budget);
    assert.deepEqual(parseAudacityLabels(fmtSub, budget), [subLbl]);

    // Additional scalar/diagnostic coverage
    assert.equal(validateProjectName("ok"), "ok");
    assert.equal(validateAssetId("a_1.b-2"), "a_1.b-2");
    assert.throws(() => validateAssetId(".."), BundleError);
    assert.throws(() => validateAssetId("bad/id"), BundleError);
    assert.throws(() => validateSampleRate(7999), BundleError);
    assert.throws(() => validateSampleRate(384001), BundleError);
    assert.throws(() => validateU32("x", 0x1_0000_0000), BundleError);
    assert.throws(() => validateU64("x", -1n), BundleError);
    assert.throws(() => validateU64("x", U64_MAX + 1n), BundleError);
    assert.throws(() => validateNonNegSafeInt("x", -1), BundleError);
    assert.throws(() => validateSignedSafeInt("x", 1.5), BundleError);
    assert.throws(
      () => validateBytesInput("not-bytes", "ctx", 10, "MAX"),
      BundleError,
    );
    assert.throws(
      () => validateStrUtf8Bounded("f", "\uD800", 10, "MAX"),
      BundleError,
    );
    assert.throws(
      () => utf8DecodeStrict("f", new Uint8Array([0xff])),
      BundleError,
    );
    assert.throws(() => decodeHexDigest("ZZ".repeat(32)), BundleError);
    assert.equal(isForbiddenControlOrBidi("\u202E"), true);
    assert.equal(isForbiddenControlOrBidi("A"), false);
    assert.equal(safeFormatValue(Symbol("s")), "Symbol(s)");
    assert.equal(safeText("", "fb"), "fb");
    assert.throws(() => new CanonicalRelPath("../x"), BundleError);
    assert.throws(() => validateManifestBytesU64(0n), BundleError);
    assert.throws(() => validatePathBoundsU64(0n, 1n, 1n), BundleError);
    assert.throws(() => validateWorkBudgetU64(10n, 1n, 5n), BundleError);
    assert.throws(() => validateAllocBudgetU64(10n, 1n, 5n), BundleError);
    assert.throws(() => verifyChainStepU64(1n, 2n, 0n, 0n), BundleError);
    assert.throws(
      () => new RecoveryStopReason("CleanEof", 1),
      BundleError,
    );
    assert.throws(
      () => new JournalEntry({
        seq: 0,
        opKind: JournalOpKind.ADD_LABEL,
        payload: enc.encode("x"),
        prevChainSha256: new Uint8Array(32),
        entrySha256: new Uint8Array(32),
        frameCrc32c: 0,
      }),
      BundleError,
    );
  });

  it("enforces WeakSet brand checks, Warrant overflow bounds, and remaining edge cases", () => {
    const budget = WorkBudget.new();

    // WeakSet brand checks across all classes
    assert.throws(() => assertSha256Hasher(Object.create(Sha256Hasher.prototype)), BundleError);
    assert.throws(() => assertCanonicalRelPath(Object.create(CanonicalRelPath.prototype)), BundleError);
    assert.throws(() => assertTimecode(Object.create(Timecode.prototype)), BundleError);
    assert.throws(() => assertEdlEditType(Object.create(EdlEditType.prototype)), BundleError);
    assert.throws(() => assertEdlEvent(Object.create(EdlEvent.prototype)), BundleError);
    assert.throws(() => assertEdlDocument(Object.create(EdlDocument.prototype)), BundleError);
    assert.throws(() => assertAudacityLabel(Object.create(AudacityLabel.prototype)), BundleError);
    assert.throws(() => assertAssetRef(Object.create(AssetRef.prototype)), BundleError);
    assert.throws(() => assertProjectManifest(Object.create(ProjectManifest.prototype)), BundleError);
    assert.throws(() => assertJournalEntry(Object.create(JournalEntry.prototype)), BundleError);
    assert.throws(() => assertRecoveryStopReason(Object.create(RecoveryStopReason.prototype)), BundleError);
    assert.throws(() => assertAutosaveJournal(Object.create(AutosaveJournal.prototype)), BundleError);

    // Warrant U64 overflow & cap edges
    assert.throws(() => validateManifestBytesU64(BigInt(MAX_MANIFEST_BYTES) + 1n), BundleError);
    assert.throws(() => validateAssetBudgetU64(U64_MAX, 1n), BundleError);
    assert.throws(() => validateJournalStepU64(0n, U64_MAX, U64_MAX), BundleError);
    assert.throws(
      () => verifyChainStepU64(1n, 1n, BigInt(MAX_JOURNAL_ENTRIES), BigInt(MAX_JOURNAL_ENTRIES)),
      BundleError,
    );
    assert.throws(() => validatePathBoundsU64(4n, 3n, 2n), BundleError);
    assert.throws(() => validatePathBoundsU64(BigInt(MAX_PATH_BYTES) + 1n, 1n, 1n), BundleError);
    assert.throws(() => validatePathBoundsU64(100n, BigInt(MAX_PATH_SEGMENTS) + 1n, 1n), BundleError);
    assert.throws(() => validatePathBoundsU64(200n, 1n, BigInt(MAX_SEGMENT_BYTES) + 1n), BundleError);
    assert.throws(() => validateWorkBudgetU64(0n, 1n, BigInt(MAX_WORK_BUDGET) + 1n), BundleError);
    assert.throws(() => validateWorkBudgetU64(U64_MAX, 1n, 100n), BundleError);
    assert.throws(() => validateWorkBudgetU64(100n, U64_MAX, 1000n), BundleError);
    assert.throws(() => validateAllocBudgetU64(0n, 1n, BigInt(MAX_ALLOC_BYTES) + 1n), BundleError);
    assert.throws(() => validateAllocBudgetU64(U64_MAX, 1n, 100n), BundleError);
    assert.throws(() => validateAllocBudgetU64(100n, U64_MAX, 1000n), BundleError);
    assert.throws(() => validateEdlLabelBoundsU64(0n, BigInt(MAX_LABELS) + 1n), BundleError);

    // Budget upfront checkAvailable work exhaustion
    const tinyWork = WorkBudget.withLimits(5, 1024);
    assert.throws(() => tinyWork.checkAvailable(6, 0), BundleError);
    assert.equal(tinyWork.remaining(), 0);

    // Checksum hex edge cases
    assert.throws(() => encodeHexLower(new Uint8Array(16)), BundleError);
    assert.throws(() => decodeHexDigest(123), BundleError);
    assert.throws(() => decodeHexDigest("ab"), BundleError);

    // Error / scalar edge cases
    assert.throws(() => validateStrUtf8Bounded("f", 123, 10, "MAX"), BundleError);
    assert.throws(() => validateStrUtf8Bounded("f", "\u{1F600}".repeat(4), 10, "MAX"), BundleError);
    assert.throws(() => validateStrUtf8Bounded("f", "a\uDC00", 10, "MAX"), BundleError);
    assert.throws(() => validateProjectName(""), BundleError);
    assert.throws(() => validateProjectName("bad\u202Ename"), BundleError);
    assert.throws(() => validateAssetId(""), BundleError);
    assert.throws(() => validateU64("x", "not-bigint"), BundleError);
    assert.throws(() => validateFiniteF64("bad"), BundleError);
    assert.throws(() => copyDenseArray("not-arr", "f", 10, "MAX"), BundleError);
    assert.throws(() => isForbiddenControlOrBidi("ab"), BundleError);
    assert.equal(safeFormatValue(Object.create(null)), "[object Object]");
    assert.equal(safeFormatValue(() => 1), "[Function]");
    assert.equal(safeFormatValue([1, 2]), "[Array(2)]");
    assert.equal(safeFormatValue(new Uint8Array(3)), "[Uint8Array(3)]");

    // Path guard non-string / type checks
    assert.throws(() => isWindowsReservedDeviceName(123 as unknown as string), BundleError);
    assert.throws(() => validateNonSymlinkMetadata(123), BundleError);
    assert.throws(() => validateNonSymlinkMetadata("regular", "bad"), BundleError);
    assert.throws(() => validateNonSymlinkMetadata("regular", false, "bad"), BundleError);
    assert.throws(() => validateRelativePath(123 as unknown as string, budget), BundleError);

    // JSON canon extra edge cases
    assert.equal(parseJsonBudgeted(enc.encode('"\\u004a"'), budget), "J");
    assert.throws(() => parseJsonBudgeted(enc.encode('"\\u00"'), budget), BundleError);
    assert.throws(() => parseJsonBudgeted(enc.encode('"\\u00ZZ"'), budget), BundleError);
    assert.throws(() => parseJsonBudgeted(enc.encode('"unterminated'), budget), BundleError);
    assert.throws(() => parseJsonBudgeted(enc.encode("-"), budget), BundleError);
    assert.throws(
      () => parseJsonBudgeted(enc.encode("1".repeat(MAX_JSON_NUMBER_BYTES + 1)), budget),
      BundleError,
    );
    assert.throws(() => serializeCanonicalJsonBudgeted(1n << 70n, budget), BundleError);
    const sparseSer: unknown[] = [];
    sparseSer[2] = 1;
    assert.throws(() => serializeCanonicalJsonBudgeted(sparseSer, budget), BundleError);
    assert.throws(() => parseJsonBudgeted(enc.encode("[1 2]"), budget), BundleError);
    assert.throws(() => parseJsonBudgeted(enc.encode('{"a" 1}'), budget), BundleError);
    assert.throws(() => parseJsonBudgeted(enc.encode('{"a":1 "b":2}'), budget), BundleError);
    assert.throws(() => parseJsonBudgeted(enc.encode("[1"), budget), BundleError);
    assert.throws(() => parseJsonBudgeted(enc.encode("@"), budget), BundleError);

    // Interchange edge cases
    assert.throws(() => parseEdlFrameRate(123), BundleError);
    assert.throws(() => parseEdlFrameRate("99"), BundleError);
    assert.throws(() => new Timecode(25, 0, 0, 0), BundleError);
    assert.throws(
      () => Timecode.create(0, 0, 0, 0, EdlFrameRate.FPS_24, "bad" as unknown as boolean),
      BundleError,
    );
    assert.throws(() => Timecode.create(0, 0, 0, 0, EdlFrameRate.FPS_24, true), BundleError);
    assert.throws(() => Timecode.parse("short", EdlFrameRate.FPS_24, false, 1), BundleError);
    assert.throws(() => Timecode.parse("00:00:00:\u00e90", EdlFrameRate.FPS_24, false, 1), BundleError);
    assert.throws(() => Timecode.parse("00-00-00-00", EdlFrameRate.FPS_24, false, 1), BundleError);
    assert.throws(() => Timecode.parse("0a:00:00:00", EdlFrameRate.FPS_24, false, 1), BundleError);
    assert.throws(
      () => new Timecode(0, 0, 0, 0).formatCanonical("bad" as unknown as boolean),
      BundleError,
    );
    assert.throws(
      () => new Timecode(0, 0, 0, 0).toFrameCount(EdlFrameRate.FPS_24, "bad" as unknown as boolean),
      BundleError,
    );
    assert.throws(() => new EdlEditType("Bad" as "Cut"), BundleError);
    assert.throws(() => new EdlEditType("Cut", 1), BundleError);
    assert.throws(() => EdlEditType.wipe(1000), BundleError);
    assert.throws(
      () =>
        new EdlEvent({
          eventNum: 0,
          reel: "R1",
          track: "A1",
          editType: EdlEditType.cut(),
          transitionFrames: 0,
          srcIn: new Timecode(0, 0, 0, 0),
          srcOut: new Timecode(0, 0, 1, 0),
          recIn: new Timecode(0, 0, 0, 0),
          recOut: new Timecode(0, 0, 1, 0),
        }),
      BundleError,
    );
    assert.throws(
      () =>
        new EdlEvent({
          eventNum: 1,
          reel: "R1",
          track: "A1",
          editType: EdlEditType.cut(),
          transitionFrames: 1,
          srcIn: new Timecode(0, 0, 0, 0),
          srcOut: new Timecode(0, 0, 1, 0),
          recIn: new Timecode(0, 0, 0, 0),
          recOut: new Timecode(0, 0, 1, 0),
        }),
      BundleError,
    );
    assert.throws(
      () =>
        new EdlEvent({
          eventNum: 1,
          reel: "R1",
          track: "A1",
          editType: EdlEditType.dissolve(),
          transitionFrames: 0,
          srcIn: new Timecode(0, 0, 0, 0),
          srcOut: new Timecode(0, 0, 1, 0),
          recIn: new Timecode(0, 0, 0, 0),
          recOut: new Timecode(0, 0, 1, 0),
        }),
      BundleError,
    );
    assert.throws(
      () =>
        new EdlEvent({
          eventNum: 1,
          reel: "R1",
          track: "BAD TRACK!",
          editType: EdlEditType.cut(),
          transitionFrames: 0,
          srcIn: new Timecode(0, 0, 0, 0),
          srcOut: new Timecode(0, 0, 1, 0),
          recIn: new Timecode(0, 0, 0, 0),
          recOut: new Timecode(0, 0, 1, 0),
        }),
      BundleError,
    );
    assert.throws(
      () =>
        new EdlDocument({
          title: "T",
          frameRate: EdlFrameRate.FPS_24,
          dropFrame: true,
          events: [],
        }),
      BundleError,
    );
    assert.throws(
      () =>
        parseCmx3600Edl(
          "001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\nFCM: NON-DROP FRAME\n",
          EdlFrameRate.FPS_24,
          budget,
        ),
      BundleError,
    );
    assert.throws(
      () =>
        parseCmx3600Edl(
          "001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\u202E\n",
          EdlFrameRate.FPS_24,
          budget,
        ),
      BundleError,
    );
    assert.throws(
      () =>
        parseCmx3600Edl(
          "001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00 extra\n",
          EdlFrameRate.FPS_24,
          budget,
        ),
      BundleError,
    );
    assert.throws(
      () =>
        parseCmx3600Edl(
          "001 R1 A1 W001 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n",
          EdlFrameRate.FPS_24,
          budget,
        ),
      BundleError,
    );
    assert.throws(
      () =>
        parseCmx3600Edl(
          "001 R1 A1 D 000 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n",
          EdlFrameRate.FPS_24,
          budget,
        ),
      BundleError,
    );
    assert.throws(
      () =>
        parseCmx3600Edl(
          "001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n",
          EdlFrameRate.FPS_24,
          budget,
        ),
      BundleError,
    );
    assert.throws(() => AudacityLabel.create(0, 1, 123 as unknown as string), BundleError);
    assert.throws(() => parseAudacityLabels("1.0\t2.0\tbad\uDC00\n", budget), BundleError);
    assert.throws(() => parseAudacityLabels("1.0e\t2.0\tok\n", budget), BundleError);
    assert.throws(() => parseAudacityLabels("1.0\n", budget), BundleError);
    assert.throws(() => parseAudacityLabels("1e99\t2e99\tok\n", budget), BundleError);

    // Manifest missing/bad fields & mutators
    assert.throws(() => parseAssetKind(123), BundleError);
    assert.throws(() => parseAssetKind("unknown"), BundleError);
    const asset1 = AssetRef.fromBytes("a1", AssetKind.MIDI, "midi/a1.mid", enc.encode("m1"), budget);
    const asset2 = AssetRef.fromBytes("a2", AssetKind.MIDI, "midi/a1.mid", enc.encode("m2"), budget);
    assert.equal(asset1.equals("not-asset"), false);
    const m = ProjectManifest.new("Test", 48_000, EdlFrameRate.FPS_24, 1);
    m.addAsset(asset1, budget);
    assert.throws(() => m.addAsset(asset1, budget), BundleError);
    assert.throws(() => m.addAsset(asset2, budget), BundleError);
    assert.throws(() => m.removeAsset("missing", budget), BundleError);
    assert.throws(() => m.removeAsset(123 as unknown as string, budget), BundleError);
    assert.throws(() => m.getAsset(123 as unknown as string), BundleError);
    assert.throws(() => m.setTracksCount(-1), BundleError);
    assert.throws(() => m.setTracksCount(MAX_TRACKS + 1), BundleError);
    m.appendLabels([AudacityLabel.create(5.0, 6.0, "Five")]);
    assert.throws(() => m.appendLabels([AudacityLabel.create(1.0, 2.0, "Earlier")]), BundleError);
    assert.equal(m.equals("not-manifest"), false);

    assert.throws(() => ProjectManifest.fromJsonBytes(enc.encode("[]"), budget), BundleError);
    assert.throws(() => ProjectManifest.fromJsonBytes(enc.encode('{"unknown":1}'), budget), BundleError);
    assert.throws(() => ProjectManifest.fromJsonBytes(enc.encode('{"schema_version":"bad"}'), budget), BundleError);
    assert.throws(
      () =>
        ProjectManifest.fromJsonBytes(
          enc.encode(`{"schema_version":"${SCHEMA_VERSION}","project_name":1}`),
          budget,
        ),
      BundleError,
    );
    assert.throws(
      () =>
        ProjectManifest.fromJsonBytes(
          enc.encode(
            `{"schema_version":"${SCHEMA_VERSION}","project_name":"P","sample_rate_hz":5000000000,"tracks_count":1,"assets":[]}`,
          ),
          budget,
        ),
      BundleError,
    );
    assert.throws(
      () =>
        ProjectManifest.fromJsonBytes(
          enc.encode(
            `{"schema_version":"${SCHEMA_VERSION}","project_name":"P","sample_rate_hz":48000,"tracks_count":${MAX_TRACKS + 1},"assets":[]}`,
          ),
          budget,
        ),
      BundleError,
    );
    assert.throws(
      () =>
        ProjectManifest.fromJsonBytes(
          enc.encode(
            `{"schema_version":"${SCHEMA_VERSION}","project_name":"P","sample_rate_hz":48000,"tracks_count":1,"assets":{}}`,
          ),
          budget,
        ),
      BundleError,
    );

    // Journal error branches
    assert.throws(() => parseJournalOpKind("x"), BundleError);
    assert.throws(() => parseJournalOpKind(99), BundleError);
    assert.throws(() => new RecoveryStopReason("Bad" as "CleanEof"), BundleError);
    assert.throws(() => new RecoveryStopReason("CorruptEntryAt", 0, 1), BundleError);
    assert.throws(() => new RecoveryStopReason("SequenceErrorAt", 0, 1, 2), BundleError);
    assert.throws(
      () =>
        new JournalRecovery({
          entries: [],
          headSha256: new Uint8Array(32),
          bytesConsumed: MAX_JOURNAL_BYTES + 1,
          stopReason: RecoveryStopReason.cleanEof(),
        }),
      BundleError,
    );

    const j = AutosaveJournal.new();
    j.append(JournalOpKind.ADD_LABEL, enc.encode("0\t1\ta\n"), budget);
    const wire = j.encodeBytes(budget);
    const badOp = new Uint8Array(wire);
    badOp[6 + 8] = 99;
    assert.equal(recoverJournal(badOp, budget).stopReason.kind, "CorruptEntryAt");
    const badPrev = new Uint8Array(wire);
    badPrev[6 + 13] ^= 1;
    assert.equal(recoverJournal(badPrev, budget).stopReason.kind, "CorruptEntryAt");
    const badCrc = new Uint8Array(wire);
    badCrc[6 + 77] ^= 1;
    assert.equal(recoverJournal(badCrc, budget).stopReason.kind, "CorruptEntryAt");

    // Replay invalid UTF-8 / unknown metadata key
    const jBadMeta = AutosaveJournal.new();
    jBadMeta.append(JournalOpKind.UPDATE_METADATA, enc.encode('{"bad_key":1}'), budget);
    assert.throws(
      () => AutosaveJournal.replayManifest(m, jBadMeta.entries(), budget),
      BundleError,
    );
    const jBadUtf8 = AutosaveJournal.new();
    jBadUtf8.append(JournalOpKind.REMOVE_ASSET, new Uint8Array([0xff, 0xfe]), budget);
    assert.throws(
      () => AutosaveJournal.replayManifest(m, jBadUtf8.entries(), budget),
      BundleError,
    );
    const jBadLblUtf8 = AutosaveJournal.new();
    jBadLblUtf8.append(JournalOpKind.ADD_LABEL, new Uint8Array([0xff]), budget);
    assert.throws(
      () => AutosaveJournal.replayManifest(m, jBadLblUtf8.entries(), budget),
      BundleError,
    );
    const jBadEdlUtf8 = AutosaveJournal.new();
    jBadEdlUtf8.append(JournalOpKind.UPDATE_EDL, new Uint8Array([0xff]), budget);
    assert.throws(
      () => AutosaveJournal.replayManifest(m, jBadEdlUtf8.entries(), budget),
      BundleError,
    );
    assert.equal(sha256Bytes(new Uint8Array(0)).byteLength, 32);
    assert.equal(MAX_ASSET_BYTES, 1_073_741_824);
  });

  it("covers manifest, journal replay, and interchange validation branches", () => {
    const budget = WorkBudget.new();

    // Manifest equals & missing asset fields & plain object fromJsonValue
    const a1 = AssetRef.fromBytes("id1", AssetKind.AUDIO_PCM, "audio/1.wav", enc.encode("one"), budget);
    const a2 = AssetRef.fromBytes("id2", AssetKind.AUDIO_PCM, "audio/2.wav", enc.encode("two"), budget);
    const hex1 = a1.toJsonValue().get("content_sha256") as string;
    const bind1 = a1.toJsonValue().get("binding_sha256") as string;

    // Plain JS object input to AssetRef.fromJsonValue
    const plainAsset = AssetRef.fromJsonValue(
      {
        asset_id: "id1",
        kind: "audio_pcm",
        rel_path: "audio/1.wav",
        byte_len: 3,
        content_sha256: hex1,
        binding_sha256: bind1,
      },
      budget,
    );
    assert.equal(plainAsset.equals(a1), true);
    assert.equal(a1.equals(a2), false);

    // Missing/bad AssetRef JSON fields & binding mismatch
    const badAssetObjs: Record<string, unknown>[] = [
      { kind: "audio_pcm", rel_path: "a.wav", byte_len: 0, content_sha256: hex1, binding_sha256: bind1, extra: 1 },
      { kind: "audio_pcm", rel_path: "a.wav", byte_len: 0, content_sha256: hex1, binding_sha256: bind1 },
      { asset_id: "x", kind: "audio_pcm", byte_len: 0, content_sha256: hex1, binding_sha256: bind1 },
      { asset_id: "x", kind: "audio_pcm", rel_path: "a.wav", byte_len: -1, content_sha256: hex1, binding_sha256: bind1 },
      { asset_id: "x", kind: "audio_pcm", rel_path: "a.wav", byte_len: 0, binding_sha256: bind1 },
      { asset_id: "id1", kind: "audio_pcm", rel_path: "audio/1.wav", byte_len: 3, content_sha256: hex1, binding_sha256: "0".repeat(64) },
    ];
    for (const obj of badAssetObjs) {
      assert.throws(() => AssetRef.fromJsonValue(obj, budget), BundleError);
    }

    // ProjectManifest equals mismatches & entry_type symlink & bad labels/edl types
    const edl1 = parseCmx3600Edl("TITLE: E1\n001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n", EdlFrameRate.FPS_24, budget);
    const edl2 = parseCmx3600Edl("TITLE: E2\n001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n", EdlFrameRate.FPS_24, budget);
    const mBase = new ProjectManifest({
      projectName: "Base",
      sampleRateHz: 48_000,
      frameRate: EdlFrameRate.FPS_24,
      tracksCount: 2,
      assets: [a1],
      labels: [AudacityLabel.create(0, 1, "L1")],
      edl: edl1,
    });
    assert.equal(mBase.equals(new ProjectManifest({ projectName: "Other", sampleRateHz: 48_000, frameRate: EdlFrameRate.FPS_24, tracksCount: 2 })), false);
    assert.equal(mBase.equals(new ProjectManifest({ projectName: "Base", sampleRateHz: 48_000, frameRate: EdlFrameRate.FPS_24, tracksCount: 2, assets: [a2], labels: [AudacityLabel.create(0, 1, "L1")], edl: edl1 })), false);
    assert.equal(mBase.equals(new ProjectManifest({ projectName: "Base", sampleRateHz: 48_000, frameRate: EdlFrameRate.FPS_24, tracksCount: 2, assets: [a1], labels: [AudacityLabel.create(0, 2, "L1")], edl: edl1 })), false);
    assert.equal(mBase.equals(new ProjectManifest({ projectName: "Base", sampleRateHz: 48_000, frameRate: EdlFrameRate.FPS_24, tracksCount: 2, assets: [a1], labels: [AudacityLabel.create(0, 1, "L1")], edl: null })), false);
    assert.equal(mBase.equals(new ProjectManifest({ projectName: "Base", sampleRateHz: 48_000, frameRate: EdlFrameRate.FPS_24, tracksCount: 2, assets: [a1], labels: [AudacityLabel.create(0, 1, "L1")], edl: edl2 })), false);

    assert.throws(
      () => ProjectManifest.fromJsonBytes(enc.encode(`{"schema_version":"${SCHEMA_VERSION}","project_name":"P","sample_rate_hz":48000,"tracks_count":1,"assets":[],"entry_type":"symlink"}`), budget),
      BundleError,
    );
    assert.throws(
      () => ProjectManifest.fromJsonBytes(enc.encode(`{"schema_version":"${SCHEMA_VERSION}","project_name":"P","sample_rate_hz":48000,"tracks_count":1,"assets":[],"labels":123}`), budget),
      BundleError,
    );
    assert.throws(
      () => ProjectManifest.fromJsonBytes(enc.encode(`{"schema_version":"${SCHEMA_VERSION}","project_name":"P","sample_rate_hz":48000,"tracks_count":1,"assets":[],"edl":123}`), budget),
      BundleError,
    );

    // Journal replay with non-empty base manifest (exercises asset/label/edl clone cost accounting)
    const jClone = AutosaveJournal.new();
    jClone.append(JournalOpKind.UPDATE_METADATA, enc.encode('{"project_name":"Updated"}'), budget);
    const clonedOut = AutosaveJournal.replayManifest(mBase, jClone.entries(), budget);
    assert.equal(clonedOut.projectName, "Updated");
    assert.equal(assertAutosaveJournal(jClone), jClone);
    assert.equal(jClone.entries()[0].equals("not-entry"), false);

    const jBadName = AutosaveJournal.new();
    jBadName.append(JournalOpKind.UPDATE_METADATA, enc.encode('{"project_name":123}'), budget);
    assert.throws(() => AutosaveJournal.replayManifest(mBase, jBadName.entries(), budget), BundleError);

    const jBadTracks = AutosaveJournal.new();
    jBadTracks.append(JournalOpKind.UPDATE_METADATA, enc.encode(`{"tracks_count":${MAX_TRACKS + 1}}`), budget);
    assert.throws(() => AutosaveJournal.replayManifest(mBase, jBadTracks.entries(), budget), BundleError);

    // Interchange remaining branches
    assert.throws(() => parseCmx3600Edl("001 R1 A1 C 00:00:00;00 00:00:01;00 00:00:00;00 00:00:01;00\n", EdlFrameRate.FPS_24, budget), BundleError);
    assert.throws(() => parseCmx3600Edl("001 R1 A1\u00A0C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n", EdlFrameRate.FPS_24, budget), BundleError);
    assert.throws(
      () =>
        new EdlDocument({
          title: "BadOrder",
          frameRate: EdlFrameRate.FPS_24,
          dropFrame: false,
          events: [
            new EdlEvent({
              eventNum: 1,
              reel: "R1",
              track: "A1",
              editType: EdlEditType.cut(),
              transitionFrames: 0,
              srcIn: new Timecode(0, 0, 5, 0),
              srcOut: new Timecode(0, 0, 1, 0),
              recIn: new Timecode(0, 0, 0, 0),
              recOut: new Timecode(0, 0, 1, 0),
            }),
          ],
        }),
      BundleError,
    );

    // Warrant work/alloc edge: spent > max_work
    assert.throws(() => validateWorkBudgetU64(500n, 1n, 100n), BundleError);
    assert.throws(() => validateAllocBudgetU64(500n, 1n, 100n), BundleError);
  });

  it("blocks F1 *Init non-plain records, __proto__, and getter TOCTOU across all 6 *Init constructors", () => {
    const budget = WorkBudget.new();
    const tc0 = new Timecode(0, 0, 0, 0);
    const tc1 = new Timecode(0, 0, 1, 0);
    const validRelPath = validateRelativePath("audio/take.wav", budget);
    const contentDigest = sha256Bytes(enc.encode("audio"));
    const baseAsset = AssetRef.create(
      "take1",
      AssetKind.AUDIO_PCM,
      "audio/take.wav",
      5,
      contentDigest,
      budget,
    );
    const j = AutosaveJournal.new();
    const je = j.append(JournalOpKind.ADD_LABEL, enc.encode("0\t1\ta\n"), budget);

    // Non-plain inputs must throw BundleError("InvalidInput"), never raw TypeError
    const nonPlainInputs: unknown[] = [
      null,
      undefined,
      [],
      new Uint8Array(8),
      new Map(),
      Object.create({ eventNum: 1 }),
    ];
    for (const bad of nonPlainInputs) {
      assert.throws(
        () => new EdlEvent(bad as never),
        (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
      );
      assert.throws(
        () => new EdlDocument(bad as never),
        (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
      );
      assert.throws(
        () => new AssetRef(bad as never),
        (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
      );
      assert.throws(
        () => new ProjectManifest(bad as never),
        (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
      );
      assert.throws(
        () => new JournalEntry(bad as never),
        (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
      );
      assert.throws(
        () => new JournalRecovery(bad as never),
        (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
      );
    }

    // Own __proto__ / constructor / prototype keys rejected
    const protoPolluted = JSON.parse('{"__proto__":{"polluted":1}}') as Record<string, unknown>;
    assert.throws(
      () =>
        new EdlEvent(
          Object.assign(Object.create(Object.prototype), protoPolluted, {
            eventNum: 1,
            reel: "AX",
            track: "V",
            editType: EdlEditType.cut(),
            transitionFrames: 0,
            srcIn: tc0,
            srcOut: tc1,
            recIn: tc0,
            recOut: tc1,
          }) as never,
        ),
      (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
    );
    assert.throws(
      () =>
        new EdlDocument({
          ...JSON.parse('{"__proto__":{"x":1}}'),
          title: "T",
          frameRate: EdlFrameRate.FPS_24,
          dropFrame: false,
          events: [],
        }),
      (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
    );
    assert.throws(
      () =>
        new ProjectManifest({
          ...JSON.parse('{"__proto__":{"x":1}}'),
          projectName: "P",
          sampleRateHz: 48_000,
          frameRate: EdlFrameRate.FPS_24,
          tracksCount: 1,
        }),
      (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
    );
    assert.throws(
      () =>
        new AssetRef({
          ...JSON.parse('{"__proto__":{"x":1}}'),
          assetId: "take1",
          kind: AssetKind.AUDIO_PCM,
          relPath: validRelPath,
          byteLen: 5,
          contentSha256: baseAsset.contentSha256,
          bindingSha256: baseAsset.bindingSha256,
        }),
      (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
    );
    assert.throws(
      () =>
        new JournalEntry({
          ...JSON.parse('{"__proto__":{"x":1}}'),
          seq: je.seq,
          opKind: je.opKind,
          payload: je.payload,
          prevChainSha256: je.prevChainSha256,
          entrySha256: je.entrySha256,
          frameCrc32c: je.frameCrc32c,
        }),
      (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
    );
    assert.throws(
      () =>
        new JournalRecovery({
          ...JSON.parse('{"__proto__":{"x":1}}'),
          entries: [je],
          headSha256: je.entrySha256,
          bytesConsumed: 100,
          stopReason: RecoveryStopReason.cleanEof(),
        }),
      (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
    );

    // EdlEvent single-read TOCTOU: getter mutating after read #1 cannot inject newline
    let reelReads = 0;
    let trackReads = 0;
    const ev = new EdlEvent({
      eventNum: 1,
      get reel() {
        reelReads++;
        return reelReads === 1
          ? "AX"
          : "AX       V    C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n002  INJECT   V    C 00:00:00:00 00:00:01:00 00:00:01:00 00:00:02:00\n* COMMENT:";
      },
      get track() {
        trackReads++;
        return trackReads === 1 ? "V" : "V\nINJECT";
      },
      editType: EdlEditType.cut(),
      transitionFrames: 0,
      srcIn: tc0,
      srcOut: tc1,
      recIn: tc0,
      recOut: tc1,
    });
    assert.equal(reelReads, 1);
    assert.equal(trackReads, 1);
    assert.equal(ev.reel, "AX");
    assert.equal(ev.track, "V");

    // EdlDocument single-read TOCTOU: getter on dropFrame read once, cannot flip to true on 24fps
    let dfReads = 0;
    const doc = new EdlDocument({
      title: "SingleRead",
      frameRate: EdlFrameRate.FPS_24,
      get dropFrame() {
        dfReads++;
        return dfReads > 1;
      },
      events: [ev],
    });
    assert.equal(dfReads, 1);
    assert.equal(doc.dropFrame, false);
    const parsedDoc = parseCmx3600Edl(formatCmx3600Edl(doc, budget), EdlFrameRate.FPS_24, budget);
    assert.equal(parsedDoc.events.length, 1);

    // ProjectManifest single-read TOCTOU
    let edlReads = 0;
    const pm = new ProjectManifest({
      projectName: "P",
      sampleRateHz: 48_000,
      frameRate: EdlFrameRate.FPS_24,
      tracksCount: 1,
      assets: [baseAsset],
      get edl() {
        edlReads++;
        return edlReads === 1 ? doc : null;
      },
    });
    assert.equal(edlReads, 1);
    assert.equal(pm.edl?.title, "SingleRead");

    // AssetRef, JournalEntry, JournalRecovery single-read checks
    let assetIdReads = 0;
    const aSingle = new AssetRef({
      get assetId() {
        assetIdReads++;
        return assetIdReads === 1 ? "take1" : "evil";
      },
      kind: AssetKind.AUDIO_PCM,
      relPath: validRelPath,
      byteLen: 5,
      contentSha256: baseAsset.contentSha256,
      bindingSha256: baseAsset.bindingSha256,
    });
    assert.equal(assetIdReads, 1);
    assert.equal(aSingle.assetId, "take1");

    let crcReads = 0;
    const jeSingle = new JournalEntry({
      seq: je.seq,
      opKind: je.opKind,
      payload: je.payload,
      prevChainSha256: je.prevChainSha256,
      entrySha256: je.entrySha256,
      get frameCrc32c() {
        crcReads++;
        return crcReads === 1 ? je.frameCrc32c : 0;
      },
    });
    assert.equal(crcReads, 1);
    assert.equal(jeSingle.frameCrc32c, je.frameCrc32c);

    let bcReads = 0;
    const recSingle = new JournalRecovery({
      entries: [je],
      headSha256: je.entrySha256,
      get bytesConsumed() {
        bcReads++;
        return bcReads === 1 ? 100 : MAX_JOURNAL_BYTES + 1;
      },
      stopReason: RecoveryStopReason.cleanEof(),
    });
    assert.equal(bcReads, 1);
    assert.equal(recSingle.bytesConsumed, 100);
  });

  it("blocks F4 Proxy traps and own/prototype byteLength getters in safeFormatValue", () => {
    const throwingArrayProxy = new Proxy([], {
      get() {
        throw new Error("PROXY_TRAP");
      },
    });
    assert.doesNotThrow(() => safeFormatValue(throwingArrayProxy));
    assert.throws(
      () => assertPlainRecord(throwingArrayProxy, "arr"),
      (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
    );

    const gopdProxy = new Proxy([], {
      getOwnPropertyDescriptor() {
        throw new Error("GOPD_TRAP");
      },
    });
    assert.equal(safeFormatValue(gopdProxy), "[Array]");
    assert.throws(
      () => copyDenseArray(gopdProxy, "arr", 10, "MAX"),
      (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
    );

    const nullProtoArr = Object.setPrototypeOf([], null);
    assert.equal(safeFormatValue(nullProtoArr), "[Array]");
    assert.throws(
      () => copyDenseArray(nullProtoArr, "arr", 10, "MAX"),
      (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
    );

    const revocable = Proxy.revocable([], {});
    revocable.revoke();
    assert.equal(safeFormatValue(revocable.proxy), "[Array]");
    assert.throws(
      () => copyDenseArray(revocable.proxy, "arr", 10, "MAX"),
      (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
    );

    // Own byteLength getter on Uint8Array & DataView
    const u8Trap = new Uint8Array(8);
    Object.defineProperty(u8Trap, "byteLength", {
      get() {
        throw new Error("OWN_U8_TRAP");
      },
    });
    assert.equal(isRealUint8Array(u8Trap), false);
    assert.equal(safeFormatValue(u8Trap), "[ArrayBufferView]");
    assert.throws(
      () => validateBytesInput(u8Trap),
      (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
    );

    const dvClean = new DataView(new ArrayBuffer(8));
    assert.equal(safeFormatValue(dvClean), "[DataView(8)]");
    const dvNullProto = Object.setPrototypeOf(new DataView(new ArrayBuffer(8)), null);
    assert.equal(safeFormatValue(dvNullProto), "[ArrayBufferView]");
    const dvTrap = new DataView(new ArrayBuffer(8));
    Object.defineProperty(dvTrap, "byteLength", {
      get() {
        throw new Error("OWN_DV_TRAP");
      },
    });
    assert.equal(safeFormatValue(dvTrap), "[ArrayBufferView]");

    // Prototype byteLength getter on Uint8Array bypassed via intrinsic %TypedArray%.prototype getter
    const u8ProtoTrap = Object.setPrototypeOf(new Uint8Array(4), {
      get byteLength() {
        throw new Error("PROTO_TRAP");
      },
    });
    assert.equal(safeFormatValue(u8ProtoTrap), "[Uint8Array(4)]");
  });

  it("blocks F6 negative subnormal FTZ bypass in AudacityLabel", () => {
    assert.throws(
      () => AudacityLabel.create(-1e-31, 1.0, "neg-subnormal"),
      (err: unknown) => err instanceof BundleError && err.kind === "MalformedExchange",
    );
    assert.throws(
      () => new AudacityLabel(-1e-31, 1.0, "neg-subnormal"),
      (err: unknown) => err instanceof BundleError && err.kind === "MalformedExchange",
    );
    assert.throws(
      () => AudacityLabel.create(1e-31, 0.0, "reversed-subnormal"),
      (err: unknown) => err instanceof BundleError && err.kind === "MalformedExchange",
    );
    assert.throws(
      () => AudacityLabel.create(1.0, -1e-31, "neg-end-subnormal"),
      (err: unknown) => err instanceof BundleError && err.kind === "MalformedExchange",
    );

    const posSub = AudacityLabel.create(1e-31, 1.0, "pos-subnormal");
    assert.equal(Object.is(posSub.startSec, 0), true);
    const negZero = AudacityLabel.create(-0.0, 1.0, "neg-zero");
    assert.equal(Object.is(negZero.startSec, 0), true);
  });

  it("blocks F7 upfront array/Map/object copy before WorkBudget and limit checks", () => {
    const budget = WorkBudget.new();
    const manifest = ProjectManifest.new("F7", 48_000, EdlFrameRate.FPS_24, 1);

    const makeTrappedArray = (len: number, trapIdx: number): unknown[] => {
      const arr = new Array<unknown>(len).fill(undefined);
      Object.defineProperty(arr, trapIdx, {
        configurable: true,
        enumerable: true,
        get() {
          throw new Error(`COPIED_ELEMENT_${trapIdx}_BEFORE_BUDGET_CHECK`);
        },
      });
      return arr;
    };

    // 1. replayManifest: > MAX_JOURNAL_ENTRIES and tight WorkBudget fail before touching [50]
    const overJournal = makeTrappedArray(MAX_JOURNAL_ENTRIES + 1, 50);
    assert.throws(
      () => AutosaveJournal.replayManifest(manifest, overJournal as never, budget),
      (err: unknown) => err instanceof BundleError && err.kind === "LimitExceeded",
    );
    const smallJournal = makeTrappedArray(100, 50);
    assert.throws(
      () =>
        AutosaveJournal.replayManifest(
          manifest,
          smallJournal as never,
          WorkBudget.withLimits(5, MAX_ALLOC_BYTES),
        ),
      (err: unknown) => err instanceof BundleError && err.kind === "WorkBudgetExhausted",
    );
    assert.throws(
      () =>
        AutosaveJournal.replayManifest(
          manifest,
          smallJournal as never,
          WorkBudget.withLimits(MAX_WORK_BUDGET, 16),
        ),
      (err: unknown) => err instanceof BundleError && err.kind === "LimitExceeded",
    );

    // 2. formatAudacityLabels: > MAX_LABELS and tight WorkBudget fail before touching [50]
    const overLabels = makeTrappedArray(MAX_LABELS + 1, 50);
    assert.throws(
      () => formatAudacityLabels(overLabels as never, budget),
      (err: unknown) => err instanceof BundleError && err.kind === "LimitExceeded",
    );
    const smallLabels = makeTrappedArray(100, 50);
    assert.throws(
      () =>
        formatAudacityLabels(
          smallLabels as never,
          WorkBudget.withLimits(5, MAX_ALLOC_BYTES),
        ),
      (err: unknown) => err instanceof BundleError && err.kind === "WorkBudgetExhausted",
    );
    assert.throws(
      () =>
        formatAudacityLabels(
          smallLabels as never,
          WorkBudget.withLimits(MAX_WORK_BUDGET, 16),
        ),
      (err: unknown) => err instanceof BundleError && err.kind === "LimitExceeded",
    );

    // 3. formatCmx3600Edl: tight WorkBudget fails upfront
    const tc0 = new Timecode(0, 0, 0, 0);
    const tc1 = new Timecode(0, 0, 1, 0);
    const events: EdlEvent[] = [];
    for (let i = 1; i <= 10; i++) {
      events.push(
        new EdlEvent({
          eventNum: i,
          reel: "R1",
          track: "V",
          editType: EdlEditType.cut(),
          transitionFrames: 0,
          srcIn: tc0,
          srcOut: tc1,
          recIn: tc0,
          recOut: tc1,
        }),
      );
    }
    const edlDoc = new EdlDocument({
      title: "T",
      frameRate: EdlFrameRate.FPS_24,
      dropFrame: false,
      events,
    });
    assert.throws(
      () => formatCmx3600Edl(edlDoc, WorkBudget.withLimits(5, MAX_ALLOC_BYTES)),
      (err: unknown) => err instanceof BundleError && err.kind === "WorkBudgetExhausted",
    );

    // 4. serializeCanonicalJsonBudgeted: array, Map, plain object fail upfront before reading children
    const jsonArrTrap = makeTrappedArray(100, 50);
    assert.throws(
      () =>
        serializeCanonicalJsonBudgeted(
          jsonArrTrap,
          WorkBudget.withLimits(5, MAX_ALLOC_BYTES),
        ),
      (err: unknown) => err instanceof BundleError && err.kind === "WorkBudgetExhausted",
    );
    assert.throws(
      () =>
        serializeCanonicalJsonBudgeted(
          jsonArrTrap,
          WorkBudget.withLimits(MAX_WORK_BUDGET, 16),
        ),
      (err: unknown) => err instanceof BundleError && err.kind === "LimitExceeded",
    );

    const bigMap = new Map<string, number>();
    for (let i = 0; i < 100; i++) {
      bigMap.set(`k${i}`, i);
    }
    assert.throws(
      () =>
        serializeCanonicalJsonBudgeted(
          bigMap,
          WorkBudget.withLimits(5, MAX_ALLOC_BYTES),
        ),
      (err: unknown) => err instanceof BundleError && err.kind === "WorkBudgetExhausted",
    );
    assert.throws(
      () =>
        serializeCanonicalJsonBudgeted(
          new Proxy(new Map(), {}),
          budget,
        ),
      (err: unknown) => err instanceof BundleError && err.kind === "InvalidInput",
    );

    const objTrap: Record<string, unknown> = {};
    for (let i = 0; i < 100; i++) {
      if (i === 50) {
        Object.defineProperty(objTrap, "k50", {
          enumerable: true,
          get() {
            throw new Error("READ_K50_BEFORE_BUDGET_CHECK");
          },
        });
      } else {
        objTrap[`k${i}`] = i;
      }
    }
    assert.throws(
      () =>
        serializeCanonicalJsonBudgeted(
          objTrap,
          WorkBudget.withLimits(5, MAX_ALLOC_BYTES),
        ),
      (err: unknown) => err instanceof BundleError && err.kind === "WorkBudgetExhausted",
    );
  });
});
