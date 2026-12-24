import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  AiffCompression,
  AiffFile,
  AiffMarker,
  AiffVariant,
  AuEncoding,
  AuFile,
  AudioLabel,
  AudioSamples,
  BextMetadata,
  BitReader,
  BitWriter,
  ContainerError,
  CuePoint,
  Ds64ChunkEntry,
  Ds64Table,
  FlacFile,
  InfoTag,
  MAX_CHANNELS,
  MAX_CHUNKS,
  MAX_CONTAINER_BYTES,
  MAX_FLAC_BLOCK_SIZE,
  MAX_FLAC_LPC_ORDER,
  MAX_FRAMES,
  MAX_LABELS,
  MAX_TEXT_BYTES,
  MAX_WORK_BUDGET,
  RiffVariant,
  StreamInfo,
  U64_MAX,
  WavFile,
  WavSampleFormat,
  WorkBudget,
  alawToLinear,
  assertAudioLabel,
  assertAudioSamples,
  assertPlainRecord,
  assertWorkBudget,
  auEncodingBytesPerSample,
  auEncodingFromCode,
  checkedAllocLen,
  checkedRiffChunkEnd,
  copyDenseArray,
  decodeExtended80,
  decodeNulTrimmedText,
  encodeAiff,
  encodeAu,
  encodeExtended80,
  encodeFlac,
  encodeWavRf64,
  flacCrc8,
  flacCrc16,
  formatAudacityLabels,
  isRealFloat64Array,
  isRealUint8Array,
  linearToAlaw,
  linearToUlaw,
  parseAiff,
  parseAu,
  parseAudacityLabels,
  parseAudacityLabelsBytes,
  parseFlac,
  parseWavRf64,
  readFlacUtf8U64,
  readOwnProp,
  safeFormatValue,
  safeText,
  ulawToLinear,
  validateAuHeaderBounds,
  validateAudioFrameBytes,
  validateBytesInput,
  validateChannelCount,
  validateChunkBudget,
  validateCleanText,
  validateContainerBytes,
  validateFiniteF32,
  validateFiniteF64,
  validateFlacBlockBounds,
  validateFlacRicePartition,
  validateLabelCount,
  validateNonNegSafeInt,
  validateSampleRate,
  validateSignedSafeInt,
  validateU64,
  wavSampleFormatBits,
  wavSampleFormatBytes,
  wavSampleFormatTag,
} from "../src/index.js";

function minimalSamples(): AudioSamples {
  return AudioSamples.intPcm(16, [[100, -100, 200, -200]]);
}

function writeU16LE(buf: Uint8Array, off: number, val: number): void {
  new DataView(buf.buffer, buf.byteOffset, buf.byteLength).setUint16(off, val, true);
}
function writeU32LE(buf: Uint8Array, off: number, val: number): void {
  new DataView(buf.buffer, buf.byteOffset, buf.byteLength).setUint32(off, val, true);
}
function writeU32BE(buf: Uint8Array, off: number, val: number): void {
  new DataView(buf.buffer, buf.byteOffset, buf.byteLength).setUint32(off, val, false);
}
function writeU64BE(buf: Uint8Array, off: number, val: bigint): void {
  new DataView(buf.buffer, buf.byteOffset, buf.byteLength).setBigUint64(off, val, false);
}
function writeAscii(buf: Uint8Array, off: number, s: string): void {
  for (let i = 0; i < s.length; i++) buf[off + i] = s.charCodeAt(i);
}

describe("AUD06 Hostile Inputs & Zero-CVE Security Hardening", () => {
  it("enforces hardened WorkBudget (WeakSet brand, limit <= MAX_WORK_BUDGET, zeroed on exhaustion, no rollback)", () => {
    assert.throws(() => new WorkBudget(-1), ContainerError);
    assert.throws(() => new WorkBudget(MAX_WORK_BUDGET + 1), ContainerError);
    assert.throws(() => new WorkBudget(1.5), ContainerError);
    assert.throws(() => new WorkBudget(10).charge(-1), ContainerError);
    assert.throws(() => new WorkBudget(10).charge(Number.NaN), ContainerError);

    const wb = new WorkBudget(5);
    assert.equal(wb.limit(), 5);
    wb.charge(3);
    assert.equal(wb.remaining(), 2);
    assert.throws(() => wb.charge(4), ContainerError);
    assert.equal(wb.remaining(), 0);
    assert.throws(() => wb.charge(1), ContainerError);

    const fakeBudget = { remaining: () => 999, limit: () => 999, charge: () => {} };
    Object.setPrototypeOf(fakeBudget, WorkBudget.prototype);
    assert.throws(() => assertWorkBudget(fakeBudget), ContainerError);
    assert.throws(() => assertWorkBudget(null), ContainerError);

    const shared = new WorkBudget(10);
    const wavBytes = encodeWavRf64(
      new WavFile({
        variant: RiffVariant.RIFF,
        sampleFormat: WavSampleFormat.PCM16,
        sampleRateHz: 48_000,
        samples: AudioSamples.intPcm(16, [new Array<number>(50).fill(0)]),
      }),
    );
    assert.throws(() => parseWavRf64(wavBytes, shared), ContainerError);
    assert.equal(shared.remaining(), 0);
  });

  it("enforces CWE-1321 prototype-pollution, sparse-array, and single-snapshot getter TOCTOU guards", () => {
    const jsonProto = JSON.parse('{"__proto__": {"polluted": true}}') as unknown;
    assert.throws(() => assertPlainRecord(jsonProto, "opt"), ContainerError);
    assert.throws(() => assertPlainRecord({ constructor: {} }, "opt"), ContainerError);
    assert.throws(() => assertPlainRecord({ prototype: {} }, "opt"), ContainerError);
    assert.throws(() => assertPlainRecord([], "opt"), ContainerError);
    assert.throws(() => assertPlainRecord(null, "opt"), ContainerError);
    assert.throws(() => assertPlainRecord(new Map(), "opt"), ContainerError);

    const inherited = Object.create({ sampleRateHz: 48_000 }) as object;
    assert.equal(readOwnProp(inherited, "sampleRateHz"), undefined);
    assert.equal(readOwnProp({}, "__proto__"), undefined);

    const bomb: number[] = [];
    bomb.length = 1_000_000_000;
    assert.throws(() => copyDenseArray(bomb, "arr", 16, "MAX_LABELS"), ContainerError);
    const holey: number[] = [];
    holey.length = 2;
    holey[0] = 1;
    assert.throws(() => copyDenseArray(holey, "arr", 16, "MAX_LABELS"), ContainerError);
    class SubArray extends Array<number> {}
    assert.throws(
      () => copyDenseArray(new SubArray(1, 2), "arr", 16, "MAX_LABELS"),
      ContainerError,
    );

    let srReads = 0;
    const toctouOptions = {
      variant: RiffVariant.RIFF,
      sampleFormat: WavSampleFormat.PCM16,
      get sampleRateHz(): number {
        srReads++;
        return srReads === 1 ? 48_000 : -1;
      },
      samples: minimalSamples(),
    };
    const wav = new WavFile(toctouOptions);
    assert.equal(srReads, 1);
    assert.equal(wav.sampleRateHz, 48_000);
    assert.ok(Object.isFrozen(wav));

    let elemReads = 0;
    const getterArr = [0];
    Object.defineProperty(getterArr, 0, {
      enumerable: true,
      get(): number {
        elemReads++;
        return elemReads === 1 ? 42 : 999_999;
      },
    });
    const smp = AudioSamples.intPcm(16, [getterArr]);
    assert.equal(elemReads, 1);
    assert.equal(smp.channels[0][0], 42);
    assert.ok(Object.isFrozen(smp));
  });

  it("rejects prototype-spoofed/detached TypedArrays, bad AudioSamples, and hostile scalar/text inputs", () => {
    const fakeU8: unknown = [];
    Object.setPrototypeOf(fakeU8, Uint8Array.prototype);
    assert.equal(isRealUint8Array(fakeU8), false);

    const realU8WithLen = new Uint8Array(4);
    Object.defineProperty(realU8WithLen, "length", { value: 4 });
    assert.equal(isRealUint8Array(realU8WithLen), false);

    const realF64WithByteLen = new Float64Array(2);
    Object.defineProperty(realF64WithByteLen, "byteLength", { value: 16 });
    assert.equal(isRealFloat64Array(realF64WithByteLen), false);

    const buf = new ArrayBuffer(8);
    const u8 = new Uint8Array(buf);
    structuredClone(buf, { transfer: [buf] });
    assert.equal(isRealUint8Array(u8), false);

    const fbuf = new ArrayBuffer(16);
    const f64 = new Float64Array(fbuf);
    structuredClone(fbuf, { transfer: [fbuf] });
    assert.equal(isRealFloat64Array(f64), false);

    assert.throws(() => parseWavRf64(fakeU8 as Uint8Array), ContainerError);
    assert.throws(() => parseAiff(fakeU8 as Uint8Array), ContainerError);
    assert.throws(() => parseAu(fakeU8 as Uint8Array), ContainerError);
    assert.throws(() => parseFlac(fakeU8 as Uint8Array), ContainerError);
    assert.throws(
      () => AudioSamples.float64([new Int32Array([1]) as unknown as Float64Array]),
      ContainerError,
    );

    // Scalar & text validators
    for (const bad of [
      "bad\x00nul",
      "bad\x07bell",
      "bad\x7fdel",
      "bad\x85c1",
      "\ud800",
      "\udfff",
      "\ud800a",
      "\ud800x",
      "a".repeat(MAX_TEXT_BYTES + 1),
      "\u{1F3B5}".repeat(1025),
    ]) {
      assert.throws(() => validateCleanText("ctx", bad), ContainerError);
    }
    assert.throws(() => validateCleanText("ctx", 123), ContainerError);
    assert.throws(() => validateSampleRate(7_999), ContainerError);
    assert.throws(() => validateSampleRate(48_000.5), ContainerError);
    assert.throws(() => validateChannelCount(0), ContainerError);
    assert.throws(() => validateChannelCount(MAX_CHANNELS + 1), ContainerError);
    assert.throws(() => validateChannelCount("1"), ContainerError);
    assert.throws(() => validateFiniteF32(Number.NaN), ContainerError);
    assert.throws(() => validateFiniteF32(1.0e39), ContainerError);
    assert.throws(() => validateFiniteF64(Number.POSITIVE_INFINITY), ContainerError);
    assert.throws(() => validateNonNegSafeInt("f", -1), ContainerError);
    assert.throws(() => validateSignedSafeInt("f", 1.5), ContainerError);
    assert.throws(() => checkedAllocLen(-1, "ctx"), ContainerError);
    assert.throws(() => checkedAllocLen(MAX_CONTAINER_BYTES + 1, "ctx"), ContainerError);
    assert.throws(() => checkedAllocLen(1.5, "ctx"), ContainerError);

    assert.throws(
      () => decodeNulTrimmedText("ctx", new Uint8Array([0x61, 0x00, 0x62])),
      ContainerError,
    );
    assert.throws(
      () => decodeNulTrimmedText("ctx", new Uint8Array([0xff, 0xfe])),
      ContainerError,
    );
    assert.throws(
      () => decodeNulTrimmedText("ctx", new Uint8Array(MAX_TEXT_BYTES + 1)),
      ContainerError,
    );
    assert.throws(
      () => decodeNulTrimmedText("ctx", "not-u8" as unknown as Uint8Array),
      ContainerError,
    );

    // AudioSamples hostile paths
    assert.throws(() => new AudioSamples("bad" as "int", 16, [[1]]), ContainerError);
    assert.throws(() => AudioSamples.intPcm(17, [[1]]), ContainerError);
    assert.throws(() => AudioSamples.intPcm(16, [[40_000]]), ContainerError);
    assert.throws(() => AudioSamples.intPcm(16, [[1, 2], [1]]), ContainerError);
    assert.throws(() => AudioSamples.intPcm(16, [new Int32Array([40_000])]), ContainerError);
    assert.throws(
      () => AudioSamples.intPcm(16, [new Int32Array([1, 2]), new Int32Array([1])]),
      ContainerError,
    );
    assert.throws(() => new AudioSamples("float32", 64, [[0]]), ContainerError);
    assert.throws(() => AudioSamples.float32([new Float64Array([0, 1]), new Float64Array([0])]), ContainerError);
    assert.throws(() => AudioSamples.float32([[0, 1], [0]]), ContainerError);
    assert.throws(() => AudioSamples.fromPcm16Interleaved(2, [1, 2, 3]), ContainerError);
    assert.throws(() => minimalSamples().channel(5), ContainerError);
    assert.throws(() => assertAudioSamples({}), ContainerError);

    // safeFormatValue edge cases
    const throwingObj = {
      toString(): string {
        throw new Error("boom");
      },
      get [Symbol.toStringTag](): string {
        throw new Error("tag");
      },
    };
    assert.equal(safeFormatValue(throwingObj), "[object Object]");
    assert.equal(safeFormatValue(Object.create(null)), "[object Object]");
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.equal(safeFormatValue(Symbol("s")), "Symbol(s)");
    assert.equal(safeFormatValue(() => 1), "[Function]");
    assert.equal(safeFormatValue([1, 2]), "[Array(2)]");
    assert.equal(safeFormatValue(new Uint8Array(3)), "[Uint8Array(3)]");
    assert.equal(safeFormatValue("x".repeat(200)).endsWith("..."), true);
    assert.equal(safeText("", "fallback"), "fallback");
  });

  it("rejects hostile WAV / RF64 / BWF inputs and enforces cumulative LIST/adtl caps", () => {
    for (const bad of [
      new Uint8Array(0),
      new TextEncoder().encode("RIFF\x02\x00\x00\x00WAVE"),
      new TextEncoder().encode("RIFF\x04\x00\x00\x00WAVE"),
      new TextEncoder().encode("NOPE\x04\x00\x00\x00WAVE"),
      new TextEncoder().encode("RIFF\x04\x00\x00\x00XXXX"),
      new TextEncoder().encode("RIFF\xff\x00\x00\x00WAVEfmt "),
      new TextEncoder().encode("RF64\x04\x00\x00\x00WAVE"),
    ]) {
      assert.throws(() => parseWavRf64(bad), ContainerError);
    }

    const validWav = encodeWavRf64(
      new WavFile({
        variant: RiffVariant.RIFF,
        sampleFormat: WavSampleFormat.PCM16,
        sampleRateHz: 48_000,
        samples: minimalSamples(),
      }),
    );

    // Duplicate fmt / data / bext / cue
    const dupFmt = new Uint8Array(validWav.length + 24);
    dupFmt.set(validWav, 0);
    dupFmt.set(validWav.subarray(12, 36), validWav.length);
    writeU32LE(dupFmt, 4, dupFmt.length - 8);
    assert.throws(() => parseWavRf64(dupFmt), (e: unknown) => (e as ContainerError).kind === "DuplicateChunk");

    const dupData = new Uint8Array(validWav.length + 16);
    dupData.set(validWav, 0);
    dupData.set(validWav.subarray(36), validWav.length);
    writeU32LE(dupData, 4, dupData.length - 8);
    assert.throws(() => parseWavRf64(dupData), (e: unknown) => (e as ContainerError).kind === "DuplicateChunk");

    // Invalid block_align & invalid byte_rate
    const badAlign = new Uint8Array(validWav);
    writeU16LE(badAlign, 32, 99);
    assert.throws(() => parseWavRf64(badAlign), ContainerError);

    const badByteRate = new Uint8Array(validWav);
    writeU32LE(badByteRate, 28, 12345);
    assert.throws(() => parseWavRf64(badByteRate), ContainerError);

    // OOB chunk size & 0xFFFF_FFFF in RIFF
    const oobData = new Uint8Array(validWav);
    writeU32LE(oobData, 40, 0x1000_0000);
    assert.throws(() => parseWavRf64(oobData), (e: unknown) => (e as ContainerError).kind === "OutOfBounds");

    const sentinelInRiff = new Uint8Array(validWav);
    writeU32LE(sentinelInRiff, 40, 0xffff_ffff);
    assert.throws(() => parseWavRf64(sentinelInRiff), ContainerError);

    // RF64 without ds64 first
    const badRf64 = new Uint8Array(validWav);
    badRf64.set(new TextEncoder().encode("RF64"), 0);
    writeU32LE(badRf64, 4, 0xffff_ffff);
    assert.throws(() => parseWavRf64(badRf64), ContainerError);

    // RF64 mismatched ds64 dataSize64 / sampleCount64 / truncated ds64
    const rf64Valid = encodeWavRf64(
      new WavFile({
        variant: RiffVariant.RF64,
        sampleFormat: WavSampleFormat.PCM16,
        sampleRateHz: 48_000,
        samples: minimalSamples(),
      }),
    );
    const badDs64Data = new Uint8Array(rf64Valid);
    badDs64Data[28] ^= 1;
    assert.throws(() => parseWavRf64(badDs64Data), ContainerError);
    const badDs64Frames = new Uint8Array(rf64Valid);
    badDs64Frames[36] ^= 1;
    assert.throws(() => parseWavRf64(badDs64Frames), ContainerError);

    // Non-finite F32 & F64 inside WAV bytes
    const f32Wav = encodeWavRf64(
      new WavFile({
        variant: RiffVariant.RIFF,
        sampleFormat: WavSampleFormat.IEEE_FLOAT32,
        sampleRateHz: 48_000,
        samples: AudioSamples.float32([[0.5]]),
      }),
    );
    new DataView(f32Wav.buffer).setFloat32(f32Wav.length - 4, Number.POSITIVE_INFINITY, true);
    assert.throws(() => parseWavRf64(f32Wav), ContainerError);

    const f64Wav = encodeWavRf64(
      new WavFile({
        variant: RiffVariant.RIFF,
        sampleFormat: WavSampleFormat.IEEE_FLOAT64,
        sampleRateHz: 48_000,
        samples: AudioSamples.float64([[0.5]]),
      }),
    );
    new DataView(f64Wav.buffer).setFloat64(f64Wav.length - 8, Number.NaN, true);
    assert.throws(() => parseWavRf64(f64Wav), ContainerError);

    // WAVE_FORMAT_EXTENSIBLE bad cbSize / bad GUID / truncated fmt / missing data / missing fmt / misaligned data
    const badExt = new Uint8Array(12 + 48);
    writeAscii(badExt, 0, "RIFF");
    writeU32LE(badExt, 4, badExt.length - 8);
    writeAscii(badExt, 8, "WAVE");
    writeAscii(badExt, 12, "fmt ");
    writeU32LE(badExt, 16, 40);
    writeU16LE(badExt, 20, 0xfffe);
    writeU16LE(badExt, 22, 1);
    writeU32LE(badExt, 24, 48_000);
    writeU32LE(badExt, 28, 96_000);
    writeU16LE(badExt, 32, 2);
    writeU16LE(badExt, 34, 16);
    writeU16LE(badExt, 36, 10);
    assert.throws(() => parseWavRf64(badExt), ContainerError);
    writeU16LE(badExt, 36, 22);
    assert.throws(() => parseWavRf64(badExt), ContainerError);

    // Missing data chunk & missing fmt chunk & misaligned data chunk
    const onlyFmt = validWav.subarray(0, 36);
    const onlyFmtFixed = new Uint8Array(onlyFmt);
    writeU32LE(onlyFmtFixed, 4, onlyFmtFixed.length - 8);
    assert.throws(() => parseWavRf64(onlyFmtFixed), ContainerError);

    const noFmt = new Uint8Array(12 + 10);
    writeAscii(noFmt, 0, "RIFF");
    writeU32LE(noFmt, 4, noFmt.length - 8);
    writeAscii(noFmt, 8, "WAVE");
    writeAscii(noFmt, 12, "data");
    writeU32LE(noFmt, 16, 2);
    assert.throws(() => parseWavRf64(noFmt), ContainerError);

    const misData = new Uint8Array(validWav.length + 1);
    misData.set(validWav, 0);
    writeU32LE(misData, 4, misData.length - 8);
    writeU32LE(misData, 40, 3);
    assert.throws(() => parseWavRf64(misData), ContainerError);

    // Cumulative MAX_CHUNKS (> 4096 non-label adtl subchunks) and MAX_LABELS (> 16384 labl/note across multiple LIST/adtl chunks)
    const buildMultiAdtlWav = (subId: string, perListCount: number, listCount: number): Uint8Array => {
      const listSub = new Uint8Array(12);
      writeAscii(listSub, 0, subId);
      writeU32LE(listSub, 4, 4);
      const listPayloadLen = 4 + perListCount * 12;
      const listChunkLen = 8 + listPayloadLen;
      const totalLen = validWav.length + listCount * listChunkLen;
      const out = new Uint8Array(totalLen);
      out.set(validWav, 0);
      for (let l = 0; l < listCount; l++) {
        const base = validWav.length + l * listChunkLen;
        writeAscii(out, base, "LIST");
        writeU32LE(out, base + 4, listPayloadLen);
        writeAscii(out, base + 8, "adtl");
        for (let i = 0; i < perListCount; i++) {
          out.set(listSub, base + 12 + i * 12);
        }
      }
      writeU32LE(out, 4, totalLen - 8);
      return out;
    };
    // > 4,096 non-label adtl subchunks across 2 LIST/adtl chunks -> LimitExceeded (MAX_CHUNKS)
    assert.throws(
      () => parseWavRf64(buildMultiAdtlWav("JUNK", 2_050, 2)),
      (e: unknown) => (e as ContainerError).kind === "LimitExceeded",
    );
    // > 16,384 cumulative labl subchunks across 2 LIST/adtl chunks -> LimitExceeded (MAX_LABELS)
    assert.throws(
      () => parseWavRf64(buildMultiAdtlWav("labl", 8_200, 2)),
      (e: unknown) => (e as ContainerError).kind === "LimitExceeded",
    );
    // > 16,384 cumulative note subchunks across 2 LIST/adtl chunks -> LimitExceeded (MAX_LABELS)
    assert.throws(
      () => parseWavRf64(buildMultiAdtlWav("note", 8_200, 2)),
      (e: unknown) => (e as ContainerError).kind === "LimitExceeded",
    );

    // Constructor & encodeWavRf64 validation errors
    assert.throws(() => new BextMetadata({ originator: "x".repeat(33) }), ContainerError);
    assert.throws(() => new BextMetadata({ umid: new Uint8Array(10) }), ContainerError);
    assert.throws(() => new BextMetadata({ version: 70_000 }), ContainerError);
    assert.throws(() => new BextMetadata({ loudnessValue: 40_000 }), ContainerError);
    assert.throws(() => new Ds64ChunkEntry("toolong", 1n), ContainerError);
    assert.throws(() => new InfoTag("bad", "val"), ContainerError);
    assert.throws(() => new InfoTag("IN\u0100M", "val"), ContainerError);
    assert.throws(() => new CuePoint({ id: -1, position: 0 }), ContainerError);
    assert.throws(
      () =>
        new Ds64Table({
          riffSize64: 10n,
          dataSize64: 10n,
          sampleCount64: 10n,
          entries: ["bad" as unknown as Ds64ChunkEntry],
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new WavFile({
          variant: "BAD" as RiffVariant,
          sampleFormat: WavSampleFormat.PCM16,
          sampleRateHz: 48_000,
          samples: minimalSamples(),
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new WavFile({
          variant: RiffVariant.RIFF,
          sampleFormat: "bad" as WavSampleFormat,
          sampleRateHz: 48_000,
          samples: minimalSamples(),
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new WavFile({
          variant: RiffVariant.RIFF,
          sampleFormat: WavSampleFormat.PCM16,
          sampleRateHz: 48_000,
          samples: minimalSamples(),
          ds64: {} as Ds64Table,
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new WavFile({
          variant: RiffVariant.RIFF,
          sampleFormat: WavSampleFormat.PCM16,
          sampleRateHz: 48_000,
          samples: minimalSamples(),
          bext: {} as BextMetadata,
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new WavFile({
          variant: RiffVariant.RIFF,
          sampleFormat: WavSampleFormat.PCM16,
          sampleRateHz: 48_000,
          samples: minimalSamples(),
          cues: [{} as CuePoint],
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new WavFile({
          variant: RiffVariant.RIFF,
          sampleFormat: WavSampleFormat.PCM16,
          sampleRateHz: 48_000,
          samples: minimalSamples(),
          infoTags: [{} as InfoTag],
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        encodeWavRf64(
          new WavFile({
            variant: RiffVariant.RIFF,
            sampleFormat: WavSampleFormat.PCM16,
            sampleRateHz: 48_000,
            samples: AudioSamples.float32([[0.5]]),
          }),
        ),
      ContainerError,
    );
    assert.throws(() => encodeWavRf64({} as WavFile), ContainerError);
  });

  it("rejects hostile AIFF and 80-bit extended float edge cases", () => {
    const hostileExt80 = [
      [0xc0, 0x0e, 0xac, 0x44, 0, 0, 0, 0, 0, 0],
      [0x7f, 0xff, 0xc0, 0, 0, 0, 0, 0, 0, 0],
      [0x7f, 0xff, 0x80, 0, 0, 0, 0, 0, 0, 0],
      [0xff, 0xff, 0x80, 0, 0, 0, 0, 0, 0, 0],
      [0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0],
      [0x80, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0],
      [0x00, 0x00, 0x40, 0, 0, 0, 0, 0, 0, 0],
      [0x40, 0x0e, 0x20, 0, 0, 0, 0, 0, 0, 0],
      [0x40, 0x4f, 0x80, 0, 0, 0, 0, 0, 0, 0],
      [0x40, 0x0a, 0xfa, 0x00, 0, 0, 0, 0, 0, 0],
      [0x40, 0x0e, 0xac, 0x44, 0, 0, 0, 0, 0, 1],
    ];
    for (const arr of hostileExt80) {
      assert.throws(() => decodeExtended80(new Uint8Array(arr)), ContainerError);
    }
    assert.throws(() => decodeExtended80([] as unknown as Uint8Array), ContainerError);
    assert.throws(() => encodeExtended80(7_999), ContainerError);
    assert.throws(() => encodeExtended80(384_001), ContainerError);
    assert.throws(() => decodeExtended80(new Uint8Array(9)), ContainerError);

    const validAiff = encodeAiff(
      new AiffFile({
        variant: AiffVariant.AIFF,
        compression: AiffCompression.NONE,
        sampleRateHz: 48_000,
        samples: minimalSamples(),
      }),
    );
    assert.throws(() => parseAiff(new Uint8Array(4)), ContainerError);
    assert.throws(() => parseAiff(validAiff.subarray(0, validAiff.length - 1)), ContainerError);
    const badFormSize = new Uint8Array(12);
    writeAscii(badFormSize, 0, "FORM");
    writeU32BE(badFormSize, 4, 2);
    writeAscii(badFormSize, 8, "AIFF");
    assert.throws(() => parseAiff(badFormSize), ContainerError);
    const noComm = new Uint8Array(12);
    writeAscii(noComm, 0, "FORM");
    writeU32BE(noComm, 4, 4);
    writeAscii(noComm, 8, "AIFF");
    assert.throws(() => parseAiff(noComm), ContainerError);

    const badMagic = new Uint8Array(validAiff);
    writeAscii(badMagic, 8, "WAVE");
    assert.throws(() => parseAiff(badMagic), (e: unknown) => (e as ContainerError).kind === "InvalidMagic");

    // Unsupported AIFC compression & bad COMM sample sizes
    const validAifc = encodeAiff(
      new AiffFile({
        variant: AiffVariant.AIFC,
        compression: AiffCompression.FL32,
        sampleRateHz: 48_000,
        samples: AudioSamples.float32([[0.5]]),
      }),
    );
    const badAifcComp = new Uint8Array(validAifc);
    writeAscii(badAifcComp, 38, "ulaw");
    assert.throws(() => parseAiff(badAifcComp), ContainerError);
    const badFl32Bits = new Uint8Array(validAifc);
    badFl32Bits[27] = 16;
    assert.throws(() => parseAiff(badFl32Bits), ContainerError);

    assert.throws(() => new AiffMarker(70_000, 0, "x"), ContainerError);
    assert.throws(() => new AiffMarker(1, -1, "x"), ContainerError);
    assert.throws(() => new AiffMarker(1, 0, "a".repeat(256)), ContainerError);
    assert.throws(
      () =>
        new AiffFile({
          variant: "BAD" as AiffVariant,
          compression: AiffCompression.NONE,
          sampleRateHz: 48_000,
          samples: minimalSamples(),
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new AiffFile({
          variant: AiffVariant.AIFF,
          compression: "BAD" as AiffCompression,
          sampleRateHz: 48_000,
          samples: minimalSamples(),
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new AiffFile({
          variant: AiffVariant.AIFF,
          compression: AiffCompression.NONE,
          sampleRateHz: 48_000,
          samples: minimalSamples(),
          markers: [{} as AiffMarker],
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        encodeAiff(
          new AiffFile({
            variant: AiffVariant.AIFF,
            compression: AiffCompression.SOWT,
            sampleRateHz: 48_000,
            samples: minimalSamples(),
          }),
        ),
      ContainerError,
    );
    assert.throws(
      () =>
        encodeAiff(
          new AiffFile({
            variant: AiffVariant.AIFC,
            compression: AiffCompression.FL32,
            sampleRateHz: 48_000,
            samples: minimalSamples(),
          }),
        ),
      ContainerError,
    );
    assert.throws(
      () =>
        encodeAiff(
          new AiffFile({
            variant: AiffVariant.AIFF,
            compression: AiffCompression.NONE,
            sampleRateHz: 48_000,
            samples: AudioSamples.intPcm(12, [[0]]),
          }),
        ),
      ContainerError,
    );
    assert.throws(() => encodeAiff({} as AiffFile), ContainerError);
  });

  it("rejects hostile AU/.snd and FLAC subset streams (truncated, bad CRC/MD5, LPC/Rice bombs)", () => {
    const validAu = encodeAu(new AuFile(48_000, AuEncoding.PCM_S16, "test", minimalSamples()));
    assert.throws(() => parseAu(validAu.subarray(0, 10)), ContainerError);
    const badMagicAu = new Uint8Array(validAu);
    badMagicAu[0] = 0x58;
    assert.throws(() => parseAu(badMagicAu), ContainerError);
    const badOff = new Uint8Array(validAu);
    writeU32BE(badOff, 4, 20);
    assert.throws(() => parseAu(badOff), ContainerError);
    const badEnc = new Uint8Array(validAu);
    writeU32BE(badEnc, 12, 99);
    assert.throws(() => parseAu(badEnc), (e: unknown) => (e as ContainerError).kind === "UnsupportedFormat");
    const badChAu = new Uint8Array(validAu);
    writeU32BE(badChAu, 20, MAX_CHANNELS + 1);
    assert.throws(() => parseAu(badChAu), ContainerError);
    const badSz = new Uint8Array(validAu);
    writeU32BE(badSz, 8, 0x0010_0000);
    assert.throws(() => parseAu(badSz), (e: unknown) => (e as ContainerError).kind === "OutOfBounds");
    const misSz = new Uint8Array(validAu.length + 1);
    misSz.set(validAu, 0);
    writeU32BE(misSz, 8, 9);
    assert.throws(() => parseAu(misSz), ContainerError);
    const badAnn = new Uint8Array(validAu);
    badAnn[25] = 0x07;
    assert.throws(() => parseAu(badAnn), (e: unknown) => (e as ContainerError).kind === "InvalidText");

    assert.throws(() => auEncodingFromCode(999), ContainerError);
    assert.throws(() => auEncodingBytesPerSample(999 as AuEncoding), ContainerError);
    assert.throws(() => ulawToLinear(256), ContainerError);
    assert.throws(() => alawToLinear(-1), ContainerError);
    assert.throws(() => linearToUlaw(40_000), ContainerError);
    assert.throws(() => linearToAlaw(-40_000), ContainerError);
    assert.throws(() => new AuFile(48_000, AuEncoding.PCM_S16, "a".repeat(MAX_TEXT_BYTES + 1), minimalSamples()), ContainerError);
    assert.throws(() => encodeAu({} as AuFile), ContainerError);
    assert.throws(
      () => encodeAu(new AuFile(48_000, AuEncoding.IEEE_F32, "", minimalSamples())),
      ContainerError,
    );
    assert.throws(
      () => encodeAu(new AuFile(48_000, AuEncoding.PCM_S24, "", minimalSamples())),
      ContainerError,
    );
    assert.throws(
      () => encodeAu(new AuFile(48_000, AuEncoding.PCM_S16, "a".repeat(MAX_TEXT_BYTES), minimalSamples())),
      ContainerError,
    );

    // FLAC truncation at every byte
    const validFlac = encodeFlac(48_000, minimalSamples());
    for (let cut = 1; cut < validFlac.length; cut++) {
      assert.throws(() => parseFlac(validFlac.subarray(0, cut)), ContainerError);
    }
    const badFlacMagic = new Uint8Array(validFlac);
    badFlacMagic[0] = 0x58;
    assert.throws(() => parseFlac(badFlacMagic), ContainerError);
    const badMetaType = new Uint8Array(validFlac);
    badMetaType[4] = 0xff; // type 127
    assert.throws(() => parseFlac(badMetaType), ContainerError);
    const nonStreamInfoFirst = new Uint8Array(validFlac);
    nonStreamInfoFirst[4] = 0x81; // PADDING first
    assert.throws(() => parseFlac(nonStreamInfoFirst), ContainerError);
    const badBlockMinMax = new Uint8Array(validFlac);
    writeU16LE(badBlockMinMax, 8, 0);
    assert.throws(() => parseFlac(badBlockMinMax), ContainerError);
    const badCrc8 = new Uint8Array(validFlac);
    badCrc8[48] ^= 0x01;
    assert.throws(() => parseFlac(badCrc8), (e: unknown) => (e as ContainerError).crcKind === "CRC-8");
    const badCrc16 = new Uint8Array(validFlac);
    badCrc16[badCrc16.length - 1] ^= 0xff;
    assert.throws(() => parseFlac(badCrc16), (e: unknown) => (e as ContainerError).crcKind === "CRC-16");
    const badMd5 = new Uint8Array(validFlac);
    badMd5[26] ^= 0x55;
    assert.throws(() => parseFlac(badMd5), (e: unknown) => (e as ContainerError).crcKind === "MD5");

    // Non-zero frame padding bits & unaligned read & EOF errors
    const br = new BitReader(new Uint8Array([0x01]));
    assert.equal(br.readBits(7), 0);
    assert.throws(() => br.readAlignedU8(), ContainerError);
    assert.throws(() => br.alignToByteZeroPad(), ContainerError);
    assert.throws(() => br.readBit(), ContainerError);
    assert.throws(() => br.readBits(1), ContainerError);
    assert.throws(() => br.readAlignedU8(), ContainerError);

    assert.throws(() => new BitReader(new Uint8Array(10)).readUnaryZeros(16), ContainerError);
    assert.throws(() => new BitReader(new Uint8Array(0)).readUnaryZeros(16), ContainerError);
    assert.throws(() => readFlacUtf8U64(new BitReader(new Uint8Array([0xc0, 0x80]))), ContainerError);
    assert.throws(() => readFlacUtf8U64(new BitReader(new Uint8Array([0xff]))), ContainerError);
    assert.throws(() => readFlacUtf8U64(new BitReader(new Uint8Array([0xc2, 0x00]))), ContainerError);

    assert.throws(() => new BitReader(new Uint8Array([0])).readBits(54), ContainerError);
    assert.throws(() => new BitReader(new Uint8Array([0])).readBits(55), ContainerError);
    assert.throws(() => new BitReader(new Uint8Array([0])).readBits(56), ContainerError);
    assert.throws(() => new BitReader(new Uint8Array([0])).readSignedBits(0), ContainerError);
    assert.throws(() => new BitWriter().writeBits(0, 54), ContainerError);
    assert.throws(() => new BitWriter().writeBits(0, 55), ContainerError);
    assert.throws(() => new BitWriter().writeBits(0, 56), ContainerError);
    assert.throws(() => new BitWriter().writeBits(1, 0), ContainerError);
    assert.throws(() => new BitWriter().writeBits(16, 4), ContainerError);
    assert.throws(() => new BitWriter().writeSignedBits(0, 0), ContainerError);
    assert.throws(() => new BitWriter().writeSignedBits(8, 4), ContainerError);
    assert.throws(() => new BitWriter().writeUnaryZeros(-1), ContainerError);

    // StreamInfo validation errors
    const zeroMd5 = new Uint8Array(16);
    assert.throws(
      () =>
        new StreamInfo({
          minBlockSize: 4,
          maxBlockSize: 16,
          minFrameSize: 0,
          maxFrameSize: 0,
          sampleRateHz: 48_000,
          channels: 1,
          bitsPerSample: 16,
          totalSamples: 0,
          md5: zeroMd5,
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new StreamInfo({
          minBlockSize: 16,
          maxBlockSize: MAX_FLAC_BLOCK_SIZE + 1,
          minFrameSize: 0,
          maxFrameSize: 0,
          sampleRateHz: 48_000,
          channels: 1,
          bitsPerSample: 16,
          totalSamples: 0,
          md5: zeroMd5,
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new StreamInfo({
          minBlockSize: 16,
          maxBlockSize: 16,
          minFrameSize: 0x100_0000,
          maxFrameSize: 0,
          sampleRateHz: 48_000,
          channels: 1,
          bitsPerSample: 16,
          totalSamples: 0,
          md5: zeroMd5,
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new StreamInfo({
          minBlockSize: 16,
          maxBlockSize: 16,
          minFrameSize: 0,
          maxFrameSize: 0,
          sampleRateHz: 48_000,
          channels: 9,
          bitsPerSample: 16,
          totalSamples: 0,
          md5: zeroMd5,
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new StreamInfo({
          minBlockSize: 16,
          maxBlockSize: 16,
          minFrameSize: 0,
          maxFrameSize: 0,
          sampleRateHz: 48_000,
          channels: 1,
          bitsPerSample: 32,
          totalSamples: 0,
          md5: zeroMd5,
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new StreamInfo({
          minBlockSize: 16,
          maxBlockSize: 16,
          minFrameSize: 0,
          maxFrameSize: 0,
          sampleRateHz: 48_000,
          channels: 1,
          bitsPerSample: 16,
          totalSamples: MAX_FRAMES + 1,
          md5: zeroMd5,
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new StreamInfo({
          minBlockSize: 16,
          maxBlockSize: 16,
          minFrameSize: 0,
          maxFrameSize: 0,
          sampleRateHz: 48_000,
          channels: 1,
          bitsPerSample: 16,
          totalSamples: 0,
          md5: new Uint8Array(4),
        }),
      ContainerError,
    );

    assert.throws(() => encodeFlac(48_000, AudioSamples.float32([[0]])), ContainerError);
    assert.throws(() => encodeFlac(48_000, AudioSamples.intPcm(32, [[0]])), ContainerError);
    assert.throws(() => encodeFlac(48_000, AudioSamples.intPcm(16, Array.from({ length: 9 }, () => [0]))), ContainerError);
    assert.throws(() => new FlacFile({} as unknown as StreamInfo, minimalSamples()), ContainerError);
    assert.equal(flacCrc8(new Uint8Array([0])), 0);
    assert.equal(flacCrc16(new Uint8Array([0])), 0);
  });

  it("rejects hostile Audacity label tracks and Warrant U64 violations", () => {
    for (const badTxt of [
      "1.0\t0.5\tbackwards",
      "nan\t1.0\tnan",
      "inf\t1.0\tinf",
      "0x10\t20.0\thex",
      " 0.0\t1.0\tspace",
      "+\t1.0\tplus",
      ".\t1.0\tdot",
      "1.0e\t2.0\texp",
      "1.0ex\t2.0\texpchar",
      "1.0a\t2.0\talpha",
      "-1.0\t2.0\tneg",
      "0.0\t1.0",
      "0.0\t1.0\textra\tcol",
      "0.0\t1.0\tbad\x00nul",
      "0.0\t1.0\tbad\x07ctrl",
      "1_0.0\t20.0\tunderscore",
      "0.0\t1.0\ta\n\n",
      `0.0\t1.0\t${"x".repeat(5_000)}`,
    ]) {
      assert.throws(() => parseAudacityLabels(badTxt), ContainerError);
    }

    assert.throws(() => parseAudacityLabels(123 as unknown as string), ContainerError);
    assert.throws(() => new AudioLabel(-0.1, 1.0, "neg"), ContainerError);
    assert.throws(() => new AudioLabel(2.0, 1.0, "rev"), ContainerError);
    assert.throws(() => assertAudioLabel({}), ContainerError);
    assert.throws(() => parseAudacityLabelsBytes(new Uint8Array([0xff, 0xfe])), ContainerError);
    assert.throws(
      () => formatAudacityLabels(new Array<AudioLabel>(MAX_LABELS + 1).fill(new AudioLabel(0, 1, "x"))),
      ContainerError,
    );

    assert.throws(() => validateU64("x", "1" as unknown as bigint), ContainerError);
    assert.throws(() => validateU64("x", -1n), ContainerError);
    assert.throws(() => validateU64("x", U64_MAX + 1n), ContainerError);
    assert.throws(() => validateContainerBytes(0n), ContainerError);
    assert.throws(() => validateContainerBytes(BigInt(MAX_CONTAINER_BYTES + 1)), ContainerError);
    assert.throws(() => validateChunkBudget(BigInt(MAX_CHUNKS), 1n), ContainerError);
    assert.throws(() => validateChunkBudget(U64_MAX, 1n), ContainerError);
    assert.throws(() => validateAudioFrameBytes(1n, 0n, 2n), ContainerError);
    assert.throws(() => validateAudioFrameBytes(1n, BigInt(MAX_CHANNELS + 1), 2n), ContainerError);
    assert.throws(() => validateAudioFrameBytes(1n, 1n, 5n), ContainerError);
    assert.throws(() => validateAudioFrameBytes(BigInt(MAX_FRAMES + 1), 1n, 1n), ContainerError);
    assert.throws(() => validateAudioFrameBytes(BigInt(MAX_FRAMES), BigInt(MAX_CHANNELS), 8n), ContainerError);
    assert.throws(() => validateFlacBlockBounds(0n, 0n), ContainerError);
    assert.throws(() => validateFlacBlockBounds(BigInt(MAX_FLAC_BLOCK_SIZE + 1), 0n), ContainerError);
    assert.throws(() => validateFlacBlockBounds(64n, BigInt(MAX_FLAC_LPC_ORDER + 1)), ContainerError);
    assert.throws(() => validateFlacBlockBounds(8n, 12n), ContainerError);
    assert.throws(() => validateFlacRicePartition(64n, 0n, 16n), ContainerError);
    assert.throws(() => validateFlacRicePartition(1000n, 2n, 4n), ContainerError);
    assert.throws(() => validateFlacRicePartition(64n, 8n, 4n), ContainerError);
    assert.throws(() => validateAuHeaderBounds(24n, 0n, BigInt(MAX_CONTAINER_BYTES + 1)), ContainerError);
    assert.throws(() => validateAuHeaderBounds(20n, 100n, 512n), ContainerError);
    assert.throws(() => validateAuHeaderBounds(100n, 10n, 50n), ContainerError);
    assert.throws(() => validateAuHeaderBounds(24n, U64_MAX, 100n), ContainerError);
    assert.throws(() => validateLabelCount(BigInt(MAX_LABELS), 1n), ContainerError);
    assert.throws(() => validateLabelCount(U64_MAX, 1n), ContainerError);
    assert.throws(() => checkedRiffChunkEnd(12n, 0n, BigInt(MAX_CONTAINER_BYTES + 1)), ContainerError);
    assert.throws(() => checkedRiffChunkEnd(100n, 0n, 50n), ContainerError);
    assert.throws(() => checkedRiffChunkEnd(48n, 10n, 50n), ContainerError);
    assert.throws(() => checkedRiffChunkEnd(12n, U64_MAX, 100n), ContainerError);
    assert.throws(() => checkedRiffChunkEnd(12n, 100n, 64n), ContainerError);
  });

  it("covers deep hostile & edge branches across WAV/RF64, AIFF/AIFC, FLAC, and Labels", () => {
    // WAV/RF64 deep branches: RF64 with 0xFFFF_FFFF on extra chunk in ds64.entries (valid & missing)
    const junkWav = encodeWavRf64(
      new WavFile({
        variant: RiffVariant.RF64,
        sampleFormat: WavSampleFormat.PCM16,
        sampleRateHz: 48_000,
        samples: minimalSamples(),
      }),
    );
    // Test ds64 table truncation, length mismatch, duplicate ds64/bext/cue, bext truncation, cue truncation, LIST truncation
    const rawRiffHdr = (cid: string, payload: Uint8Array): Uint8Array => {
      const pad = payload.byteLength & 1;
      const out = new Uint8Array(8 + payload.byteLength + pad);
      writeAscii(out, 0, cid);
      writeU32LE(out, 4, payload.byteLength);
      out.set(payload, 8);
      return out;
    };
    const wrapRiff = (chunks: Uint8Array[]): Uint8Array => {
      const bodyLen = 4 + chunks.reduce((a, c) => a + c.byteLength, 0);
      const out = new Uint8Array(8 + bodyLen);
      writeAscii(out, 0, "RIFF");
      writeU32LE(out, 4, bodyLen);
      writeAscii(out, 8, "WAVE");
      let off = 12;
      for (const c of chunks) {
        out.set(c, off);
        off += c.byteLength;
      }
      return out;
    };
    const validFmtPayload = new Uint8Array(16);
    writeU16LE(validFmtPayload, 0, 1);
    writeU16LE(validFmtPayload, 2, 1);
    writeU32LE(validFmtPayload, 4, 48_000);
    writeU32LE(validFmtPayload, 8, 96_000);
    writeU16LE(validFmtPayload, 12, 2);
    writeU16LE(validFmtPayload, 14, 16);
    const fmtChunk = rawRiffHdr("fmt ", validFmtPayload);
    const dataChunk = rawRiffHdr("data", new Uint8Array([0, 0]));

    assert.throws(() => parseWavRf64(wrapRiff([rawRiffHdr("fmt ", new Uint8Array(8))])), ContainerError);
    const badFmtTag = new Uint8Array(validFmtPayload);
    writeU16LE(badFmtTag, 0, 99);
    assert.throws(() => parseWavRf64(wrapRiff([rawRiffHdr("fmt ", badFmtTag), dataChunk])), ContainerError);
    assert.throws(() => parseWavRf64(wrapRiff([fmtChunk, rawRiffHdr("bext", new Uint8Array(100)), dataChunk])), ContainerError);
    assert.throws(
      () => parseWavRf64(wrapRiff([fmtChunk, rawRiffHdr("bext", new Uint8Array(602 + MAX_TEXT_BYTES + 1)), dataChunk])),
      ContainerError,
    );
    const bextChunk = rawRiffHdr("bext", new Uint8Array(602));
    assert.throws(() => parseWavRf64(wrapRiff([fmtChunk, bextChunk, bextChunk, dataChunk])), ContainerError);
    assert.throws(() => parseWavRf64(wrapRiff([fmtChunk, rawRiffHdr("cue ", new Uint8Array(2)), dataChunk])), ContainerError);
    assert.throws(() => parseWavRf64(wrapRiff([fmtChunk, rawRiffHdr("cue ", new Uint8Array([1, 0, 0, 0, 0])), dataChunk])), ContainerError);
    const cueChunk = rawRiffHdr("cue ", new Uint8Array(4));
    assert.throws(() => parseWavRf64(wrapRiff([fmtChunk, cueChunk, cueChunk, dataChunk])), ContainerError);
    assert.throws(() => parseWavRf64(wrapRiff([fmtChunk, rawRiffHdr("LIST", new Uint8Array(2)), dataChunk])), ContainerError);
    assert.throws(
      () => parseWavRf64(wrapRiff([fmtChunk, rawRiffHdr("LIST", new Uint8Array([0x49, 0x4e, 0x46, 0x4f, 0x49, 0x4e])), dataChunk])),
      ContainerError,
    );
    assert.throws(
      () =>
        parseWavRf64(
          wrapRiff([
            fmtChunk,
            rawRiffHdr("LIST", new Uint8Array([0x61, 0x64, 0x74, 0x6c, 0x6c, 0x61, 0x62, 0x6c, 2, 0, 0, 0, 1, 0])),
            dataChunk,
          ]),
        ),
      ContainerError,
    );
    assert.throws(() => parseWavRf64(wrapRiff([fmtChunk, rawRiffHdr("ds64", new Uint8Array(10)), dataChunk])), ContainerError);
    const badDs64Tbl = new Uint8Array(28);
    writeU32LE(badDs64Tbl, 24, 1);
    assert.throws(() => parseWavRf64(wrapRiff([fmtChunk, rawRiffHdr("ds64", badDs64Tbl), dataChunk])), ContainerError);

    // RF64 extra chunk in ds64.entries sentinel lookup
    const rf64Extra = new Uint8Array(junkWav.length + 12 + 12);
    rf64Extra.set(junkWav.subarray(0, 16), 0);
    writeU32LE(rf64Extra, 16, 40); // ds64 payload = 28 + 12
    rf64Extra.set(junkWav.subarray(20, 48), 20);
    writeU32LE(rf64Extra, 44, 1); // tableLen = 1
    writeAscii(rf64Extra, 48, "JUNK");
    new DataView(rf64Extra.buffer).setBigUint64(52, 4n, true);
    writeAscii(rf64Extra, 60, "JUNK");
    writeU32LE(rf64Extra, 64, 0xffff_ffff);
    rf64Extra.set(junkWav.subarray(48), 72);
    new DataView(rf64Extra.buffer).setBigUint64(20, BigInt(rf64Extra.length - 8), true);
    const parsedRf64Extra = parseWavRf64(rf64Extra);
    assert.equal(parsedRf64Extra.ds64?.entries[0].chunkId, "JUNK");
    // Missing JUNK from ds64 table
    writeAscii(rf64Extra, 48, "OTHR");
    assert.throws(() => parseWavRf64(rf64Extra), ContainerError);

    // WavFile invalid infoTags Map key
    assert.throws(
      () =>
        new WavFile({
          variant: RiffVariant.RIFF,
          sampleFormat: WavSampleFormat.PCM16,
          sampleRateHz: 48_000,
          samples: minimalSamples(),
          infoTags: new Map([["BAD", "v"]]),
        }),
      ContainerError,
    );

    // AIFF deep branches
    const makeAiffChunk = (cid: string, payload: Uint8Array): Uint8Array => {
      const pad = payload.byteLength & 1;
      const out = new Uint8Array(8 + payload.byteLength + pad);
      writeAscii(out, 0, cid);
      writeU32BE(out, 4, payload.byteLength);
      out.set(payload, 8);
      return out;
    };
    const wrapAiff = (formType: string, chunks: Uint8Array[]): Uint8Array => {
      const bodyLen = 4 + chunks.reduce((a, c) => a + c.byteLength, 0);
      const out = new Uint8Array(8 + bodyLen);
      writeAscii(out, 0, "FORM");
      writeU32BE(out, 4, bodyLen);
      writeAscii(out, 8, formType);
      let off = 12;
      for (const c of chunks) {
        out.set(c, off);
        off += c.byteLength;
      }
      return out;
    };
    const comm18 = new Uint8Array(18);
    new DataView(comm18.buffer).setInt16(0, 1, false);
    writeU32BE(comm18, 2, 1);
    new DataView(comm18.buffer).setInt16(6, 16, false);
    comm18.set(encodeExtended80(48_000), 8);
    const commChunk = makeAiffChunk("COMM", comm18);
    const ssndChunk = makeAiffChunk("SSND", new Uint8Array(10));

    assert.throws(() => parseAiff(wrapAiff("AIFF", [makeAiffChunk("COMM", new Uint8Array(10)), ssndChunk])), ContainerError);
    assert.throws(() => parseAiff(wrapAiff("AIFF", [makeAiffChunk("COMM", new Uint8Array(20)), ssndChunk])), ContainerError);
    const badCommCh = new Uint8Array(comm18);
    new DataView(badCommCh.buffer).setInt16(0, 0, false);
    assert.throws(() => parseAiff(wrapAiff("AIFF", [makeAiffChunk("COMM", badCommCh), ssndChunk])), ContainerError);
    const badCommBits0 = new Uint8Array(comm18);
    new DataView(badCommBits0.buffer).setInt16(6, 0, false);
    assert.throws(() => parseAiff(wrapAiff("AIFF", [makeAiffChunk("COMM", badCommBits0), ssndChunk])), ContainerError);
    const badCommBits12 = new Uint8Array(comm18);
    new DataView(badCommBits12.buffer).setInt16(6, 12, false);
    assert.throws(() => parseAiff(wrapAiff("AIFF", [makeAiffChunk("COMM", badCommBits12), ssndChunk])), ContainerError);

    const commAifc12 = new Uint8Array(22);
    commAifc12.set(badCommBits12, 0);
    writeAscii(commAifc12, 18, "NONE");
    assert.throws(() => parseAiff(wrapAiff("AIFC", [makeAiffChunk("COMM", commAifc12), ssndChunk])), ContainerError);
    writeAscii(commAifc12, 18, "sowt");
    assert.throws(() => parseAiff(wrapAiff("AIFC", [makeAiffChunk("COMM", commAifc12), ssndChunk])), ContainerError);
    writeAscii(commAifc12, 18, "fl64");
    assert.throws(() => parseAiff(wrapAiff("AIFC", [makeAiffChunk("COMM", commAifc12), ssndChunk])), ContainerError);
    const commAifcTruncName = new Uint8Array(23);
    commAifcTruncName.set(comm18, 0);
    writeAscii(commAifcTruncName, 18, "NONE");
    commAifcTruncName[22] = 10;
    assert.throws(() => parseAiff(wrapAiff("AIFC", [makeAiffChunk("COMM", commAifcTruncName), ssndChunk])), ContainerError);

    assert.throws(() => parseAiff(wrapAiff("AIFF", [commChunk, commChunk, ssndChunk])), ContainerError);
    assert.throws(() => parseAiff(wrapAiff("AIFF", [commChunk, ssndChunk, ssndChunk])), ContainerError);
    assert.throws(() => parseAiff(wrapAiff("AIFF", [commChunk, makeAiffChunk("SSND", new Uint8Array(4))])), ContainerError);
    const ssndOob = new Uint8Array(8);
    writeU32BE(ssndOob, 0, 100);
    assert.throws(() => parseAiff(wrapAiff("AIFF", [commChunk, makeAiffChunk("SSND", ssndOob)])), ContainerError);
    assert.throws(() => parseAiff(wrapAiff("AIFF", [commChunk])), ContainerError);
    assert.throws(() => parseAiff(wrapAiff("AIFF", [commChunk, makeAiffChunk("SSND", new Uint8Array(8))])), ContainerError);
    assert.throws(() => parseAiff(wrapAiff("AIFF", [commChunk, makeAiffChunk("MARK", new Uint8Array(1)), ssndChunk])), ContainerError);
    assert.throws(() => parseAiff(wrapAiff("AIFF", [commChunk, makeAiffChunk("MARK", new Uint8Array([0, 1, 0, 1])), ssndChunk])), ContainerError);
    assert.throws(() => parseAiff(wrapAiff("AIFF", [commChunk, makeAiffChunk("MARK", new Uint8Array([0, 1, 0, 1, 0, 0, 0, 0, 5, 0x61])), ssndChunk])), ContainerError);
    const markOk = makeAiffChunk("MARK", new Uint8Array([0, 0]));
    assert.throws(() => parseAiff(wrapAiff("AIFF", [commChunk, markOk, markOk, ssndChunk])), ContainerError);
    const nameOk = makeAiffChunk("NAME", new Uint8Array([0x41]));
    assert.throws(() => parseAiff(wrapAiff("AIFF", [commChunk, nameOk, nameOk, ssndChunk])), ContainerError);
    const authOk = makeAiffChunk("AUTH", new Uint8Array([0x41]));
    assert.throws(() => parseAiff(wrapAiff("AIFF", [commChunk, authOk, authOk, ssndChunk])), ContainerError);
    assert.throws(() => parseAiff(wrapAiff("AIFF", [commChunk, makeAiffChunk("NAME", new Uint8Array(MAX_TEXT_BYTES + 1)), ssndChunk])), ContainerError);
    assert.throws(
      () =>
        encodeAiff(
          new AiffFile({
            variant: AiffVariant.AIFC,
            compression: AiffCompression.FL64,
            sampleRateHz: 48_000,
            samples: minimalSamples(),
          }),
        ),
      ContainerError,
    );

    // FLAC deep branches: duplicate STREAMINFO, bad STREAMINFO length, bad frame header codes, LPC/FIXED WorkBudget exhaustion
    const validFlac = encodeFlac(48_000, AudioSamples.intPcm(16, [Array.from({ length: 32 }, (_, i) => i * 100)]));
    assert.throws(() => parseFlac(validFlac, new WorkBudget(5)), ContainerError); // WorkBudget exhausted during FLAC decode

    const dupSi = new Uint8Array(4 + 38 + 38);
    dupSi.set(validFlac.subarray(0, 42), 0);
    dupSi[4] = 0x00; // not last
    dupSi.set(validFlac.subarray(4, 42), 42);
    dupSi[42] = 0x80;
    assert.throws(() => parseFlac(dupSi), ContainerError);

    const shortSi = new Uint8Array(42);
    shortSi.set(validFlac.subarray(0, 42), 0);
    shortSi[7] = 20;
    assert.throws(() => parseFlac(shortSi), ContainerError);

    // Bad sync code in frame header
    const badSync = new Uint8Array(validFlac);
    badSync[42] = 0x00;
    assert.throws(() => parseFlac(badSync), ContainerError);

    // Frame header reserved bit = 1
    const badRes1 = new Uint8Array(validFlac);
    badRes1[43] |= 0x02;
    assert.throws(() => parseFlac(badRes1), ContainerError);

    // Frame header trailing reserved bit = 1
    const badRes2 = new Uint8Array(validFlac);
    badRes2[45] |= 0x01;
    assert.throws(() => parseFlac(badRes2), ContainerError);

    // Frame header total_samples mismatch
    const badTotal = new Uint8Array(validFlac);
    badTotal[25] = 10;
    assert.throws(() => parseFlac(badTotal), ContainerError);

    // Frame block_size code 0, sr code 15, ch code 11, bps code 3
    const makeCustomFlacFrame = (
      bsCode: number,
      srCode: number,
      chCode: number,
      bpsCode: number,
      subType: number,
    ): Uint8Array => {
      const hdr = new Uint8Array([0xff, 0xf8, (bsCode << 4) | srCode, (chCode << 4) | (bpsCode << 1), 0x00]);
      const bw = new BitWriter();
      bw.writeBits(0, 1);
      bw.writeBits(subType, 6);
      bw.writeBits(0, 1);
      bw.writeSignedBits(0, 16);
      const body = bw.intoBytes();
      const frame = new Uint8Array(hdr.length + 1 + body.length + 2);
      frame.set(hdr, 0);
      frame[hdr.length] = flacCrc8(hdr);
      frame.set(body, hdr.length + 1);
      const c16 = flacCrc16(frame.subarray(0, frame.length - 2));
      frame[frame.length - 2] = (c16 >>> 8) & 0xff;
      frame[frame.length - 1] = c16 & 0xff;
      const out = new Uint8Array(42 + frame.length);
      out.set(validFlac.subarray(0, 42), 0);
      out[25] = 0; // totalSamples = 0
      out.set(frame, 42);
      return out;
    };
    assert.throws(() => parseFlac(makeCustomFlacFrame(0, 10, 0, 4, 0)), ContainerError);
    assert.throws(() => parseFlac(makeCustomFlacFrame(12, 10, 0, 4, 0)), ContainerError); // > maxBlockSize
    assert.throws(() => parseFlac(makeCustomFlacFrame(8, 15, 0, 4, 0)), ContainerError); // srCode 15
    assert.throws(() => parseFlac(makeCustomFlacFrame(8, 9, 0, 4, 0)), ContainerError); // sr mismatch
    assert.throws(() => parseFlac(makeCustomFlacFrame(8, 10, 11, 4, 0)), ContainerError); // reserved ch
    assert.throws(() => parseFlac(makeCustomFlacFrame(8, 10, 1, 4, 0)), ContainerError); // ch mismatch
    assert.throws(() => parseFlac(makeCustomFlacFrame(8, 10, 0, 3, 0)), ContainerError); // reserved bps
    assert.throws(() => parseFlac(makeCustomFlacFrame(8, 10, 0, 1, 0)), ContainerError); // bps mismatch
    assert.throws(() => parseFlac(makeCustomFlacFrame(1, 10, 0, 4, 2)), ContainerError); // reserved subframe type
  });

  it("enforces Round-1 regression guards (Findings 1-6)", () => {
    // Finding 1: TypedArray subclass & own-method override rejection + clean view in validateBytesInput / decodeNulTrimmedText
    class SubU8 extends Uint8Array {}
    class SubF64 extends Float64Array {}
    class SubI32 extends Int32Array {}
    assert.equal(isRealUint8Array(new SubU8(4)), false);
    assert.equal(isRealFloat64Array(new SubF64(4)), false);
    assert.throws(() => AudioSamples.intPcm(16, [new SubI32([1, 2])]), ContainerError);
    assert.throws(() => AudioSamples.float64([new SubF64([0.5])]), ContainerError);

    for (const prop of ["subarray", "indexOf", "slice", "set", "buffer", "length", "byteLength", "byteOffset"]) {
      const poisonedU8 = new Uint8Array(8);
      Object.defineProperty(poisonedU8, prop, { value: () => poisonedU8, configurable: true });
      assert.equal(isRealUint8Array(poisonedU8), false);
      assert.throws(() => validateBytesInput(poisonedU8, "test"), ContainerError);
      assert.throws(() => decodeNulTrimmedText("test", poisonedU8), ContainerError);

      const poisonedF64 = new Float64Array(4);
      Object.defineProperty(poisonedF64, prop, { value: () => poisonedF64, configurable: true });
      assert.equal(isRealFloat64Array(poisonedF64), false);

      const poisonedI32 = new Int32Array(4);
      Object.defineProperty(poisonedI32, prop, { value: () => poisonedI32, configurable: true });
      assert.throws(() => AudioSamples.intPcm(16, [poisonedI32]), ContainerError);
    }

    // Live PoC: corrupted FLAC frame with own .subarray trap cannot bypass CRC-8/CRC-16
    const cleanFlac = encodeFlac(48_000, minimalSamples());
    const corruptFlac = new Uint8Array(cleanFlac);
    corruptFlac[corruptFlac.length - 5] ^= 0xff;
    Object.defineProperty(corruptFlac, "subarray", {
      value(start?: number, end?: number): Uint8Array {
        return end === undefined
          ? Uint8Array.prototype.subarray.call(corruptFlac, start)
          : Uint8Array.prototype.subarray.call(cleanFlac, start, end);
      },
    });
    assert.throws(
      () => parseFlac(corruptFlac),
      (e: unknown) => e instanceof ContainerError && e.kind === "InvalidParameter",
    );

    const backing = new Uint8Array([10, 20, 30, 40]);
    const sub = backing.subarray(1, 3);
    const cleanView = validateBytesInput(sub, "slice");
    assert.equal(Object.getPrototypeOf(cleanView), Uint8Array.prototype);
    assert.equal(cleanView.byteLength, 2);
    assert.deepEqual(Array.from(cleanView), [20, 30]);

    // Finding 2: BitReader.readBits / BitWriter.writeBits 53-bit exact safe-integer domain
    const bw53 = new BitWriter();
    bw53.writeBits(Number.MAX_SAFE_INTEGER, 53);
    const br53 = new BitReader(bw53.intoBytes());
    const read53 = br53.readBits(53);
    assert.equal(read53, Number.MAX_SAFE_INTEGER);
    assert.equal(Number.isSafeInteger(read53), true);

    // Finding 3: WavFile rawInfoTags Map spoofing & subclass rejection
    class SubMap extends Map<string, string> {}
    assert.throws(
      () =>
        new WavFile({
          variant: RiffVariant.RIFF,
          sampleFormat: WavSampleFormat.PCM16,
          sampleRateHz: 48_000,
          samples: minimalSamples(),
          infoTags: new SubMap([["INAM", "ok"]]),
        }),
      ContainerError,
    );
    assert.throws(
      () =>
        new WavFile({
          variant: RiffVariant.RIFF,
          sampleFormat: WavSampleFormat.PCM16,
          sampleRateHz: 48_000,
          samples: minimalSamples(),
          infoTags: Object.create(Map.prototype) as Map<string, string>,
        }),
      ContainerError,
    );
    const spoofedMap = new Map<string, string>();
    Object.defineProperty(spoofedMap, "entries", {
      *value() {
        for (let i = 0; i < 5_000; i++) {
          yield ["INAM", "x"] as [string, string];
        }
      },
    });
    assert.throws(
      () =>
        new WavFile({
          variant: RiffVariant.RIFF,
          sampleFormat: WavSampleFormat.PCM16,
          sampleRateHz: 48_000,
          samples: minimalSamples(),
          infoTags: spoofedMap,
        }),
      ContainerError,
    );
    const sizeSpoofMap = new Map<string, string>([["INAM", "ok"]]);
    Object.defineProperty(sizeSpoofMap, "size", { value: 0 });
    assert.throws(
      () =>
        new WavFile({
          variant: RiffVariant.RIFF,
          sampleFormat: WavSampleFormat.PCM16,
          sampleRateHz: 48_000,
          samples: minimalSamples(),
          infoTags: sizeSpoofMap,
        }),
      ContainerError,
    );

    // Finding 4: RF64 ds64.riffSize64 + 8n U64_MAX overflow & TruncatedInput.needed safe-int cap
    const baseRf64 = encodeWavRf64(
      new WavFile({
        variant: RiffVariant.RF64,
        sampleFormat: WavSampleFormat.PCM16,
        sampleRateHz: 48_000,
        samples: minimalSamples(),
      }),
    );
    const overflowRf64 = new Uint8Array(baseRf64);
    new DataView(overflowRf64.buffer).setBigUint64(20, U64_MAX, true);
    assert.throws(
      () => parseWavRf64(overflowRf64),
      (e: unknown) => e instanceof ContainerError && e.kind === "ArithmeticOverflow",
    );
    const capNeededRf64 = new Uint8Array(baseRf64);
    new DataView(capNeededRf64.buffer).setBigUint64(20, U64_MAX - 8n, true);
    assert.throws(
      () => parseWavRf64(capNeededRf64),
      (e: unknown) =>
        e instanceof ContainerError &&
        e.kind === "TruncatedInput" &&
        e.needed === Number.MAX_SAFE_INTEGER,
    );

    // Finding 5: Valid 5,000-cue WAV round-trip (> MAX_CHUNKS = 4,096, <= MAX_LABELS = 16,384)
    const cues5000: CuePoint[] = [];
    for (let i = 0; i < 5_000; i++) {
      cues5000.push(
        new CuePoint({
          id: i + 1,
          position: i % 4,
          label: `L${i}`,
          note: i % 2 === 0 ? `N${i}` : null,
        }),
      );
    }
    const wav5000 = new WavFile({
      variant: RiffVariant.RIFF,
      sampleFormat: WavSampleFormat.PCM16,
      sampleRateHz: 48_000,
      samples: minimalSamples(),
      cues: cues5000,
    });
    const encoded5000 = encodeWavRf64(wav5000);
    const parsed5000 = parseWavRf64(encoded5000);
    assert.equal(parsed5000.cues.length, 5_000);
    assert.equal(parsed5000.cues[0].label, "L0");
    assert.equal(parsed5000.cues[0].note, "N0");
    assert.equal(parsed5000.cues[4999].label, "L4999");
    assert.equal(parsed5000.cues[4999].note, null);

    // Finding 6: Exported readFlacUtf8U64 & wavSampleFormat{Bits,Bytes,Tag} input validation
    assert.throws(
      () => readFlacUtf8U64(null as unknown as BitReader),
      (e: unknown) => e instanceof ContainerError && e.kind === "InvalidParameter",
    );
    assert.throws(
      () => readFlacUtf8U64(Object.create(BitReader.prototype) as BitReader),
      (e: unknown) => e instanceof ContainerError && e.kind === "InvalidParameter",
    );
    for (const badFmt of ["bad", null, undefined, 123]) {
      assert.throws(
        () => wavSampleFormatBits(badFmt as unknown as WavSampleFormat),
        (e: unknown) => e instanceof ContainerError && e.kind === "InvalidParameter",
      );
      assert.throws(
        () => wavSampleFormatBytes(badFmt as unknown as WavSampleFormat),
        (e: unknown) => e instanceof ContainerError && e.kind === "InvalidParameter",
      );
      assert.throws(
        () => wavSampleFormatTag(badFmt as unknown as WavSampleFormat),
        (e: unknown) => e instanceof ContainerError && e.kind === "InvalidParameter",
      );
    }
  });
});
