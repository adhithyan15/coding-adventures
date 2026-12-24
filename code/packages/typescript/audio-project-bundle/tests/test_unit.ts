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
  MAX_ASSETS,
  MAX_TRACKS,
  MAX_WORK_BUDGET,
  ProjectManifest,
  RecoveryStopReason,
  SCHEMA_VERSION,
  Sha256Hasher,
  Timecode,
  WorkBudget,
  canonicalJsonBytesToString,
  crc32c,
  crc32cBudgeted,
  decodeHexDigest,
  edlFrameRateNominalFps,
  edlFrameRateSupportsDropFrame,
  encodeHexLower,
  formatAudacityLabels,
  formatCmx3600Edl,
  parseAssetKind,
  parseAudacityLabels,
  parseCmx3600Edl,
  parseEdlFrameRate,
  parseJournalOpKind,
  parseJsonBudgeted,
  recoverJournal,
  resolveWorkBudget,
  serializeCanonicalJsonBudgeted,
  sha256Bytes,
  sha256BytesBudgeted,
  sha256Hex,
  sha256HexBudgeted,
  validateAllocBudgetU64,
  validateAssetBudgetU64,
  validateEdlLabelBoundsU64,
  validateJournalStepU64,
  validateManifestBytesU64,
  validateNonSymlinkMetadata,
  validatePathBoundsU64,
  validateRelativePath,
  validateWorkBudgetU64,
  verifyAssetBytes,
  verifyChainStepU64,
  verifyJournalStrict,
} from "../src/index.js";

const enc = new TextEncoder();

describe("AUD10 Unit Tests", () => {
  it("computes FIPS 180-4 SHA-256 and Castagnoli CRC32C test vectors", () => {
    assert.equal(
      sha256Hex(enc.encode("")),
      "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    );
    assert.equal(
      sha256Hex(enc.encode("abc")),
      "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    );
    assert.equal(
      sha256Hex(
        enc.encode("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
      ),
      "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
    );

    const h = new Sha256Hasher();
    h.update(new Uint8Array(0));
    h.update(enc.encode("abcd"));
    const mid = h.finalize();
    assert.deepEqual(mid, sha256Bytes(enc.encode("abcd")));
    h.update(enc.encode("bcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"));
    assert.equal(
      encodeHexLower(h.finalize()),
      "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
    );
    assert.deepEqual(decodeHexDigest(encodeHexLower(mid)), mid);

    // Multi-block message (> 56 bytes in final block triggers extra compress)
    const block56 = new Uint8Array(56).fill(0x61);
    const h56 = new Sha256Hasher();
    h56.update(block56);
    assert.equal(h56.finalize().byteLength, 32);

    const budget = WorkBudget.new();
    assert.equal(
      sha256HexBudgeted(enc.encode("abc"), budget),
      sha256Hex(enc.encode("abc")),
    );
    assert.deepEqual(
      sha256BytesBudgeted(enc.encode("abc"), budget),
      sha256Bytes(enc.encode("abc")),
    );
    assert.equal(crc32c(enc.encode("123456789")), 0xe3069283);
    assert.equal(crc32cBudgeted(enc.encode("123456789"), budget), 0xe3069283);
  });

  it("canonicalizes JSON and escapes strings deterministically", () => {
    const budget = WorkBudget.new();
    const payload = new Map<string, unknown>([
      [
        "z",
        [true, false, null, -42, (1n << 64n) - 1n, -0.0, 3.25],
      ],
      ["a", 'hello\b\f\n\r\t"\\/\x01\u266b\u{1D11E}'],
      ["empty_obj", new Map()],
      ["empty_arr", []],
    ]);
    const raw = serializeCanonicalJsonBudgeted(payload, budget);
    const parsed = parseJsonBudgeted(raw, budget) as Map<string, unknown>;
    assert.ok(parsed instanceof Map);
    assert.deepEqual(Array.from(parsed.keys()), [
      "a",
      "empty_arr",
      "empty_obj",
      "z",
    ]);
    assert.equal(parsed.get("a"), payload.get("a"));
    const zArr = parsed.get("z") as unknown[];
    assert.equal(Object.is(zArr[5], 0), true);
    assert.deepEqual(serializeCanonicalJsonBudgeted(parsed, budget), raw);

    // Also supports safe plain record objects via assertPlainRecord
    const plainBytes = serializeCanonicalJsonBudgeted(
      { b: 2, a: "x" },
      budget,
    );
    assert.equal(canonicalJsonBytesToString(plainBytes), '{"a":"x","b":2}');

    // Surrogate pair \uD834\uDD1E -> U+1D11E and \u266B
    assert.equal(
      parseJsonBudgeted(enc.encode('"\\uD834\\uDD1E\\u266B"'), budget),
      "\u{1D11E}\u266B",
    );
    assert.equal(parseJsonBudgeted(enc.encode("1e2"), budget), 100);
    assert.equal(parseJsonBudgeted(enc.encode("-0.0"), budget), 0);
  });

  it("validates canonical relative paths", () => {
    const budget = WorkBudget.new();
    const p = validateRelativePath("audio/takes/clip 01.wav", budget);
    assert.equal(p.asStr(), "audio/takes/clip 01.wav");
    assert.equal(String(p), "audio/takes/clip 01.wav");
    assert.deepEqual(p.segments(), ["audio", "takes", "clip 01.wav"]);
    const p2 = CanonicalRelPath.parse("midi/lead_line.mid", budget);
    assert.deepEqual(p2.segments(), ["midi", "lead_line.mid"]);
    validateNonSymlinkMetadata("regular", false, false);
  });

  it("roundtrips ProjectManifest canonically independent of insertion order", () => {
    const budget = WorkBudget.new();
    const clipA = enc.encode("RIFF_PCM_CLIP_A");
    const clipB = enc.encode("RIFF_PCM_CLIP_B_LONGER");

    const assetA = AssetRef.fromBytes(
      "clip_a",
      AssetKind.AUDIO_PCM,
      "audio/takes/clip_a.wav",
      clipA,
      budget,
    );
    const assetB = AssetRef.fromBytes(
      "clip_b",
      AssetKind.MIDI,
      "midi/takes/clip_b.mid",
      clipB,
      budget,
    );

    const m1 = ProjectManifest.new("Session 1", 48_000, EdlFrameRate.FPS_24, 4);
    m1.addAsset(assetA, budget);
    m1.addAsset(assetB, budget);

    const m2 = ProjectManifest.new("Session 1", 48_000, EdlFrameRate.FPS_24, 4);
    m2.addAsset(assetB, budget);
    m2.addAsset(assetA, budget);

    const b1 = m1.toCanonicalJsonBytes(budget);
    const b2 = m2.toCanonicalJsonBytes(budget);
    assert.deepEqual(b1, b2);
    assert.deepEqual(m1.manifestSha256(budget), m2.manifestSha256(budget));

    const parsed = ProjectManifest.fromJsonBytes(b1, budget);
    assert.equal(parsed.equals(m1), true);
    assert.equal(parsed.schemaVersion, SCHEMA_VERSION);
    assert.equal(parsed.getAsset("clip_a")?.equals(assetA), true);
    assert.equal(parsed.getAsset("missing"), null);
    verifyAssetBytes(assetA, clipA, budget);

    // Defensive getters return independent copies
    const digestCopy = assetA.contentSha256;
    digestCopy[0] ^= 0xff;
    verifyAssetBytes(assetA, clipA, budget);

    const removed = parsed.removeAsset("clip_a", budget);
    assert.equal(removed.equals(assetA), true);
    assert.equal(parsed.getAsset("clip_a"), null);
  });

  it("supports journal append, strict verification, replay, and crash prefix recovery", () => {
    const budget = WorkBudget.new();
    const manifest = ProjectManifest.new(
      "Autosave",
      48_000,
      EdlFrameRate.FPS_30,
      2,
    );
    const snap = manifest.toCanonicalJsonBytes(budget);

    const asset = AssetRef.fromBytes(
      "vox_1",
      AssetKind.AUDIO_PCM,
      "vocals/take1.wav",
      enc.encode("pcm-audio-data"),
      budget,
    );
    const assetJson = serializeCanonicalJsonBudgeted(
      asset.toJsonValue(),
      budget,
    );

    const j = AutosaveJournal.new();
    assert.deepEqual(j.headSha256(), new Uint8Array(32));
    j.append(JournalOpKind.CHECKPOINT_MANIFEST, snap, budget);
    j.append(JournalOpKind.ADD_ASSET, assetJson, budget);
    j.append(
      JournalOpKind.ADD_LABEL,
      enc.encode("0.5\t1.25\tVerse 1\n"),
      budget,
    );
    j.append(
      JournalOpKind.UPDATE_METADATA,
      enc.encode('{"project_name":"Renamed","tracks_count":8}'),
      budget,
    );
    j.append(
      JournalOpKind.UPDATE_EDL,
      enc.encode(
        "TITLE: E1\nFCM: NON-DROP FRAME\n001 AX1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n",
      ),
      budget,
    );
    j.append(JournalOpKind.REMOVE_ASSET, enc.encode("vox_1"), budget);

    const raw = j.encodeBytes(budget);
    const verified = verifyJournalStrict(raw, budget);
    assert.equal(verified.entries().length, j.entries().length);
    for (let i = 0; i < verified.entries().length; i++) {
      assert.equal(verified.entries()[i].equals(j.entries()[i]), true);
    }
    assert.deepEqual(verified.headSha256(), j.headSha256());

    const replayed = AutosaveJournal.replayManifest(
      manifest,
      verified.entries(),
      budget,
    );
    assert.equal(replayed.projectName, "Renamed");
    assert.equal(replayed.tracksCount, 8);
    assert.equal(replayed.assets.length, 0);
    assert.equal(replayed.labels.length, 1);
    assert.ok(replayed.edl !== null);
    assert.equal(replayed.edl.events.length, 1);

    // Replay without leading checkpoint clones base manifest
    const jInc = AutosaveJournal.new();
    jInc.append(JournalOpKind.ADD_ASSET, assetJson, budget);
    const replayedInc = AutosaveJournal.replayManifest(
      manifest,
      jInc.entries(),
      budget,
    );
    assert.equal(replayedInc.assets.length, 1);
    assert.equal(manifest.assets.length, 0);

    // Truncate inside the last entry -> strict fails, recover returns valid prefix
    const truncated = raw.subarray(0, raw.byteLength - 5);
    assert.throws(() => verifyJournalStrict(truncated, budget), BundleError);
    const rec = recoverJournal(truncated, budget);
    assert.equal(rec.entries.length, 5);
    assert.equal(rec.stopReason.kind, "TruncatedTail");
    const recovered = AutosaveJournal.replayManifest(
      manifest,
      rec.entries,
      budget,
    );
    assert.ok(recovered.getAsset("vox_1") !== null);
  });

  it("roundtrips CMX 3600 EDL and Audacity Label Track formats", () => {
    const budget = WorkBudget.new();
    const edlText =
      "TITLE: REEL TEST\n" +
      "FCM: NON-DROP FRAME\n" +
      "001  AX1      AA/V C        00:00:00:00 00:00:10:00 01:00:00:00 01:00:10:00\n" +
      "* FROM CLIP NAME: DRUMS.WAV\n" +
      "* COMMENT: KEEP TAKE\n" +
      "002  AX2      A1   D    024 00:00:10:00 00:00:20:00 01:00:10:00 01:00:20:00\n" +
      "003  AX3      V    W045 012 00:00:20:00 00:00:30:00 01:00:20:00 01:00:30:00\n" +
      "004  AX4      V    K        00:00:30:00 00:00:40:00 01:00:30:00 01:00:40:00\n" +
      "005  AX5      V    K    008 00:00:40:00 00:00:50:00 01:00:40:00 01:00:50:00\n";
    const edl = parseCmx3600Edl(edlText, EdlFrameRate.FPS_24, budget);
    assert.equal(edl.events.length, 5);
    assert.equal(edl.events[0].clipName, "DRUMS.WAV");
    assert.equal(edl.events[0].comment, "KEEP TAKE");
    assert.deepEqual(edl.events[2].editType, EdlEditType.wipe(45));
    assert.deepEqual(edl.events[3].editType, EdlEditType.key());
    assert.equal(edl.events[4].transitionFrames, 8);
    const formatted = formatCmx3600Edl(edl, budget);
    const reparsed = parseCmx3600Edl(formatted, EdlFrameRate.FPS_24, budget);
    assert.deepEqual(reparsed, edl);

    // 29.97 drop-frame timecode check
    const tcDf = Timecode.create(0, 1, 0, 2, EdlFrameRate.FPS_29_97, true);
    assert.equal(tcDf.formatCanonical(true), "00:01:00;02");
    assert.equal(tcDf.toFrameCount(EdlFrameRate.FPS_29_97, true), 1800);
    const docDf = new EdlDocument({
      title: "DF_TEST",
      frameRate: EdlFrameRate.FPS_29_97,
      dropFrame: true,
      events: [
        new EdlEvent({
          eventNum: 1,
          reel: "R1",
          track: "A1",
          editType: EdlEditType.cut(),
          transitionFrames: 0,
          srcIn: new Timecode(0, 0, 0, 0),
          srcOut: tcDf,
          recIn: new Timecode(0, 0, 0, 0),
          recOut: tcDf,
        }),
      ],
    });
    const dfTxt = formatCmx3600Edl(docDf, budget);
    assert.deepEqual(
      parseCmx3600Edl(dfTxt, EdlFrameRate.FPS_29_97, budget),
      docDf,
    );

    // Frame rate helpers
    for (const [label, nominal, df] of [
      ["24", 24, false],
      ["25", 25, false],
      ["29.97", 30, true],
      ["30", 30, false],
      ["48", 48, false],
      ["50", 50, false],
      ["60", 60, false],
    ] as const) {
      const fr = parseEdlFrameRate(label);
      assert.equal(edlFrameRateNominalFps(fr), nominal);
      assert.equal(edlFrameRateSupportsDropFrame(fr), df);
    }

    assert.deepEqual(parseAudacityLabels("", budget), []);
    const labelsTxt = "0.0\t1.5\tIntro\n1.5\t4.25\tChorus\n";
    const labels = parseAudacityLabels(labelsTxt, budget);
    assert.equal(labels.length, 2);
    const formattedLbl = formatAudacityLabels(labels, budget);
    assert.deepEqual(parseAudacityLabels(formattedLbl, budget), labels);
  });

  it("executes Warrant v1 U64 ops, WorkBudget accessors, and embedded manifests", () => {
    assert.equal(validateManifestBytesU64(4096n).bytes, 4096n);
    assert.equal(validateAssetBudgetU64(100n, 5n).assets, 105n);
    const js = validateJournalStepU64(10n, 10n, 10n);
    assert.equal(js.countAfter, 11n);
    assert.equal(js.nextSeq, 11n);
    assert.equal(verifyChainStepU64(12345n, 12345n, 7n, 7n).nextSeq, 8n);
    const pb = validatePathBoundsU64(12n, 2n, 8n);
    assert.equal(pb.pathBytes, 12n);
    assert.equal(pb.segments, 2n);
    const wb = validateWorkBudgetU64(100n, 50n, 1000n);
    assert.equal(wb.usedAfter, 150n);
    assert.equal(wb.remaining, 850n);
    const ab = validateAllocBudgetU64(1024n, 512n, 4096n);
    assert.equal(ab.usedAfter, 1536n);
    assert.equal(ab.remaining, 2560n);
    assert.deepEqual(validateEdlLabelBoundsU64(100n, 200n), [100n, 200n]);

    const b = WorkBudget.new();
    assert.equal(b.maxWork(), b.limit());
    assert.equal(b.maxWork(), MAX_WORK_BUDGET);
    assert.ok(b.maxAllocBytes() > 0);
    assert.equal(b.remainingWork(), b.remaining());
    assert.equal(b.spentWork(), 0);
    assert.equal(b.allocUsed(), 0);
    assert.equal(resolveWorkBudget(undefined).limit(), MAX_WORK_BUDGET);

    assert.equal(parseAssetKind("audio_pcm"), AssetKind.AUDIO_PCM);
    assert.equal(parseJournalOpKind(1), JournalOpKind.CHECKPOINT_MANIFEST);
    assert.equal(RecoveryStopReason.cleanEof().kind, "CleanEof");

    const embedded = new ProjectManifest({
      projectName: "Embedded",
      sampleRateHz: 48_000,
      frameRate: EdlFrameRate.FPS_25,
      tracksCount: MAX_TRACKS,
      assets: [
        AssetRef.fromBytes(
          "a1",
          AssetKind.LABEL_TRACK,
          "labels/markers.txt",
          enc.encode("0\t1\tstart\n"),
          b,
        ),
      ],
      labels: [AudacityLabel.create(0.0, 1.0, "Intro")],
      edl: parseCmx3600Edl(
        "TITLE: EMB\n001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n",
        EdlFrameRate.FPS_25,
        b,
      ),
    });
    const rawEmb = embedded.toCanonicalJsonBytes(b);
    const parsedEmb = ProjectManifest.fromJsonBytes(rawEmb, b);
    assert.equal(parsedEmb.equals(embedded), true);
    assert.equal(MAX_ASSETS, 16384);
    assert.equal(JournalEntry.name, "JournalEntry");
  });
});
