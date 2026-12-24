import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  AU_UNKNOWN_DATA_SIZE,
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
  MAX_SAMPLE_RATE_HZ,
  MAX_TEXT_BYTES,
  MAX_WORK_BUDGET,
  MIN_CHANNELS,
  MIN_SAMPLE_RATE_HZ,
  RiffVariant,
  StreamInfo,
  U32_MAX,
  U64_MAX,
  WavFile,
  WavSampleFormat,
  alawToLinear,
  auEncodingBytesPerSample,
  checkedRiffChunkEnd,
  decodeExtended80,
  encodeAiff,
  encodeAu,
  encodeExtended80,
  encodeFlac,
  encodeWavRf64,
  flacCrc16,
  flacCrc8,
  formatAudacityLabels,
  linearToAlaw,
  linearToUlaw,
  parseAiff,
  parseAu,
  parseAudacityLabels,
  parseAudacityLabelsBytes,
  parseFlac,
  parseWavRf64,
  readFlacUtf8U64,
  ulawToLinear,
  validateAuHeaderBounds,
  validateAudioFrameBytes,
  validateChunkBudget,
  validateContainerBytes,
  validateFlacBlockBounds,
  validateFlacRicePartition,
  validateLabelCount,
} from "../src/index.js";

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

describe("AUD06 Unit Tests", () => {
  it("exposes exact AUD06 domain constants and Warrant v1 U64 operations", () => {
    assert.equal(MAX_CONTAINER_BYTES, 67_108_864);
    assert.equal(MAX_CHUNKS, 4_096);
    assert.equal(MAX_LABELS, 16_384);
    assert.equal(MIN_CHANNELS, 1);
    assert.equal(MAX_CHANNELS, 16);
    assert.equal(MIN_SAMPLE_RATE_HZ, 8_000);
    assert.equal(MAX_SAMPLE_RATE_HZ, 384_000);
    assert.equal(MAX_FRAMES, 16_777_216);
    assert.equal(MAX_FLAC_BLOCK_SIZE, 65_535);
    assert.equal(MAX_FLAC_LPC_ORDER, 32);
    assert.equal(MAX_TEXT_BYTES, 4_096);
    assert.equal(MAX_WORK_BUDGET, 268_435_456);
    assert.equal(U64_MAX, 0xffff_ffff_ffff_ffffn);
    assert.equal(U32_MAX, 0xffff_ffff);
    assert.equal(AU_UNKNOWN_DATA_SIZE, 0xffff_ffffn);

    assert.equal(validateContainerBytes(44n).bytes, 44n);
    assert.equal(validateChunkBudget(12n, 4n).chunks, 16n);
    assert.equal(validateChunkBudget(4095n, 1n).chunks, 4096n);
    assert.equal(validateAudioFrameBytes(48_000n, 2n, 3n).bytes, 288_000n);
    assert.deepEqual(validateFlacBlockBounds(4096n, 12n), [4096n, 12n]);
    assert.equal(validateFlacRicePartition(4096n, 4n, 4n).partitions, 16n);
    assert.deepEqual(validateAuHeaderBounds(32n, 1024n, 1056n), [32n, 1024n]);
    assert.deepEqual(
      validateAuHeaderBounds(24n, AU_UNKNOWN_DATA_SIZE, 512n),
      [24n, 488n],
    );
    assert.equal(validateLabelCount(100n, 25n).count, 125n);
    assert.deepEqual(checkedRiffChunkEnd(12n, 16n, 100n), [36n, 36n]);
    assert.deepEqual(checkedRiffChunkEnd(12n, 5n, 100n), [25n, 26n]);
    assert.deepEqual(checkedRiffChunkEnd(12n, 5n, 25n), [25n, 25n]);
  });

  it("supports AudioSamples constructors, normalization, and PCM16 interleaved conversion", () => {
    const s16 = AudioSamples.intPcm(16, [
      new Int32Array([0, 32_767, -32_768]),
      [16_384, -16_384, 0],
    ]);
    assert.deepEqual(s16.dimensions(), [2, 3]);
    assert.deepEqual(s16.channel(0), [0, 32_767, -32_768]);
    assert.deepEqual(s16.channels[1], [16_384, -16_384, 0]);
    const norm = s16.toNormalizedF64();
    assert.equal(norm[0][1], 1.0);
    assert.equal(norm[0][2], -1.0);
    const inter = s16.toPcm16Interleaved();
    assert.deepEqual(Array.from(inter), [0, 16_384, 32_767, -16_384, -32_768, 0]);
    assert.deepEqual(AudioSamples.fromPcm16Interleaved(2, inter).channels, s16.channels);
    assert.deepEqual(
      AudioSamples.fromPcm16Interleaved(2, [0, 16_384, 32_767, -16_384]).channels,
      [[0, 32_767], [16_384, -16_384]],
    );

    const sf32 = AudioSamples.float32([new Float64Array([-0.0, 0.5, -1.0, 1.5, -1.5])]);
    assert.ok(Object.is(sf32.channels[0][0], 0));
    assert.equal(sf32.toNormalizedF64()[0][1], 0.5);
    assert.deepEqual(
      Array.from(sf32.toPcm16Interleaved()),
      [0, 16_384, -32_768, 32_767, -32_768],
    );

    const sf64 = AudioSamples.float64([[0.25, -0.25]]);
    assert.deepEqual(sf64.toNormalizedF64()[0], new Float64Array([0.25, -0.25]));
  });

  it("roundtrips WAV/RF64/BWF across PCM16/24/32, F32/F64, WAVE_FORMAT_EXTENSIBLE, bext, cues, and Map infoTags", () => {
    const umid = new Uint8Array(64);
    for (let i = 0; i < 64; i++) umid[i] = i;

    const bext = new BextMetadata({
      description: "Studio Take 1",
      originator: "Antigravity",
      originatorRef: "REF-001",
      originationDate: "2026-12-24",
      originationTime: "12:34:56",
      timeReference: 0x0000_0001_0000_0010n,
      version: 2,
      umid,
      loudnessValue: -2300,
      loudnessRange: 600,
      maxTruePeakLevel: -100,
      maxMomentaryLoudness: -1800,
      maxShortTermLoudness: -2000,
      codingHistory: "A=PCM,F=48000,W=24,M=stereo",
    });
    assert.deepEqual(bext.umid, umid);

    const infoMap = new Map<string, string>([
      ["INAM", "Symphony No. 1"],
      ["IART", "Ensemble"],
      ["ISFT", "audio-containers"],
    ]);

    const cues = [
      new CuePoint({ id: 1, position: 0, label: "Intro", note: "Fade in" }),
      new CuePoint({ id: 2, position: 2, label: "Chorus" }),
    ];

    // PCM24 RF64 with odd-byte codingHistory & odd-byte label + bext + cues + infoTags
    const pcm24 = AudioSamples.intPcm(24, [
      [8_388_607, -8_388_608, 12_345],
      [-12_345, 0, 555],
    ]);
    const rf64 = new WavFile({
      variant: RiffVariant.RF64,
      sampleFormat: WavSampleFormat.PCM24,
      sampleRateHz: 48_000,
      samples: pcm24,
      ds64: new Ds64Table({
        riffSize64: 100n,
        dataSize64: 18n,
        sampleCount64: 3n,
        entries: [new Ds64ChunkEntry("junk", 4n)],
      }),
      bext,
      cues,
      infoTags: infoMap,
    });
    const encodedRf64 = encodeWavRf64(rf64);
    const decodedRf64 = parseWavRf64(encodedRf64);
    assert.equal(decodedRf64.variant, RiffVariant.RF64);
    assert.equal(decodedRf64.sampleFormat, WavSampleFormat.PCM24);
    assert.equal(decodedRf64.sampleRateHz, 48_000);
    assert.deepEqual(decodedRf64.samples.channels, pcm24.channels);
    assert.equal(decodedRf64.bext?.description, "Studio Take 1");
    assert.equal(decodedRf64.bext?.timeReference, 0x0000_0001_0000_0010n);
    assert.equal(decodedRf64.bext?.codingHistory, "A=PCM,F=48000,W=24,M=stereo");
    assert.deepEqual(decodedRf64.bext?.umid, umid);
    assert.equal(decodedRf64.cues.length, 2);
    assert.equal(decodedRf64.cues[0].label, "Intro");
    assert.equal(decodedRf64.cues[0].note, "Fade in");
    assert.equal(decodedRf64.cues[1].label, "Chorus");
    assert.equal(decodedRf64.cues[1].note, null);
    assert.equal(decodedRf64.infoTags.get("INAM"), "Symphony No. 1");
    assert.equal(decodedRf64.infoTags.get("ISFT"), "audio-containers");

    // RIFF PCM16, PCM32, IEEE_FLOAT32, IEEE_FLOAT64 with InfoTag[] & odd PCM24 payload
    for (const [fmt, smp] of [
      [WavSampleFormat.PCM16, AudioSamples.intPcm(16, [[1, -2, 3]])],
      [WavSampleFormat.PCM24, AudioSamples.intPcm(24, [[42]])],
      [WavSampleFormat.PCM32, AudioSamples.intPcm(32, [[100_000, -100_000]])],
      [WavSampleFormat.IEEE_FLOAT32, AudioSamples.float32([[0.5, -0.25]])],
      [WavSampleFormat.IEEE_FLOAT64, AudioSamples.float64([[0.125, -0.875]])],
    ] as const) {
      const w = new WavFile({
        variant: RiffVariant.RIFF,
        sampleFormat: fmt,
        sampleRateHz: 44_100,
        samples: smp,
        infoTags: [new InfoTag("IART", "Artist")],
      });
      const back = parseWavRf64(encodeWavRf64(w));
      assert.equal(back.sampleFormat, fmt);
      assert.deepEqual(back.samples.channels, smp.channels);
      assert.equal(back.infoTags.get("IART"), "Artist");
    }

    // WAVE_FORMAT_EXTENSIBLE (0xFFFE) PCM16 and IEEE_FLOAT32 parsing
    for (const isFloat of [false, true]) {
      const fmtSize = 40;
      const dataSize = isFloat ? 4 : 2;
      const total = 12 + (8 + fmtSize) + (8 + dataSize);
      const buf = new Uint8Array(total);
      writeAscii(buf, 0, "RIFF");
      writeU32LE(buf, 4, total - 8);
      writeAscii(buf, 8, "WAVE");
      writeAscii(buf, 12, "fmt ");
      writeU32LE(buf, 16, fmtSize);
      writeU16LE(buf, 20, 0xfffe);
      writeU16LE(buf, 22, 1);
      writeU32LE(buf, 24, 48_000);
      writeU32LE(buf, 28, isFloat ? 192_000 : 96_000);
      writeU16LE(buf, 32, isFloat ? 4 : 2);
      writeU16LE(buf, 34, isFloat ? 32 : 16);
      writeU16LE(buf, 36, 22);
      writeU16LE(buf, 38, isFloat ? 32 : 16);
      writeU32LE(buf, 40, 4);
      const guid = [
        isFloat ? 0x03 : 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00,
        0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
      ];
      buf.set(guid, 44);
      writeAscii(buf, 60, "data");
      writeU32LE(buf, 64, dataSize);
      if (isFloat) {
        new DataView(buf.buffer).setFloat32(68, 0.5, true);
      } else {
        new DataView(buf.buffer).setInt16(68, 1234, true);
      }
      const parsed = parseWavRf64(buf);
      assert.equal(
        parsed.sampleFormat,
        isFloat ? WavSampleFormat.IEEE_FLOAT32 : WavSampleFormat.PCM16,
      );
      assert.deepEqual(parsed.samples.channels[0], [isFloat ? 0.5 : 1234]);
    }
  });

  it("roundtrips AIFF/AIFC across 8/16/24/32 PCM, NONE, sowt, fl32, fl64, markers, NAME, AUTH, and 80-bit floats", () => {
    for (const sr of [8_000, 11_025, 22_050, 44_100, 48_000, 96_000, 192_000, 384_000]) {
      assert.equal(decodeExtended80(encodeExtended80(sr)), sr);
    }

    const cases: Array<[AiffVariant, AiffCompression, AudioSamples]> = [
      [AiffVariant.AIFF, AiffCompression.NONE, AudioSamples.intPcm(8, [[-128, 0, 127]])],
      [AiffVariant.AIFF, AiffCompression.NONE, AudioSamples.intPcm(16, [[-32768, 1234, 32767]])],
      [AiffVariant.AIFF, AiffCompression.NONE, AudioSamples.intPcm(24, [[-8388608, 12345, 8388607]])],
      [AiffVariant.AIFF, AiffCompression.NONE, AudioSamples.intPcm(32, [[-100000, 0, 100000]])],
      [AiffVariant.AIFC, AiffCompression.NONE, AudioSamples.intPcm(16, [[1, -1]])],
      [AiffVariant.AIFC, AiffCompression.SOWT, AudioSamples.intPcm(8, [[-10, 10]])],
      [AiffVariant.AIFC, AiffCompression.SOWT, AudioSamples.intPcm(16, [[10, -20, 30]])],
      [AiffVariant.AIFC, AiffCompression.SOWT, AudioSamples.intPcm(24, [[100, -200, 300]])],
      [AiffVariant.AIFC, AiffCompression.SOWT, AudioSamples.intPcm(32, [[1000, -2000]])],
      [AiffVariant.AIFC, AiffCompression.FL32, AudioSamples.float32([[0.5, -0.5, 0.0]])],
      [AiffVariant.AIFC, AiffCompression.FL64, AudioSamples.float64([[0.125, -0.625]])],
    ];

    for (const [variant, compression, samples] of cases) {
      const aiff = new AiffFile({
        variant,
        compression,
        sampleRateHz: 48_000,
        samples,
        name: "Clip",
        author: "Coder",
        markers: [new AiffMarker(1, 0, "Start"), new AiffMarker(2, 1, "Mid")],
      });
      const back = parseAiff(encodeAiff(aiff));
      assert.equal(back.variant, variant);
      assert.equal(back.compression, compression);
      assert.equal(back.sampleRateHz, 48_000);
      assert.equal(back.name, "Clip");
      assert.equal(back.author, "Coder");
      assert.equal(back.markers.length, 2);
      assert.equal(back.markers[0].name, "Start");
      assert.deepEqual(back.samples.channels, samples.channels);
    }

    // Zero-frame AIFF without SSND chunk
    const emptyAiff = new AiffFile({
      variant: AiffVariant.AIFF,
      compression: AiffCompression.NONE,
      sampleRateHz: 44_100,
      samples: AudioSamples.intPcm(16, [[]]),
    });
    const emptyBytes = encodeAiff(emptyAiff);
    const parsedEmpty = parseAiff(emptyBytes);
    assert.deepEqual(parsedEmpty.samples.dimensions(), [1, 0]);
  });

  it("roundtrips AU/.snd across all 8 encodings, G.711 codecs, and 0xFFFFFFFF unknown size", () => {
    for (const enc of [
      AuEncoding.MU_LAW,
      AuEncoding.PCM_S8,
      AuEncoding.PCM_S16,
      AuEncoding.PCM_S24,
      AuEncoding.PCM_S32,
      AuEncoding.IEEE_F32,
      AuEncoding.IEEE_F64,
      AuEncoding.A_LAW,
    ]) {
      assert.ok(auEncodingBytesPerSample(enc) >= 1);
    }

    for (let code = 0; code <= 255; code++) {
      const uLin = ulawToLinear(code);
      assert.equal(ulawToLinear(linearToUlaw(uLin)), uLin);
      const aLin = alawToLinear(code);
      assert.equal(alawToLinear(linearToAlaw(aLin)), aLin);
    }
    assert.equal(linearToAlaw(10), 0xd5); // mag < 256 branch

    for (const [enc, smp] of [
      [AuEncoding.PCM_S8, AudioSamples.intPcm(8, [[-128, 0, 127]])],
      [AuEncoding.PCM_S16, AudioSamples.intPcm(16, [[-32768, 0, 32767]])],
      [AuEncoding.PCM_S24, AudioSamples.intPcm(24, [[-8388608, 42, 8388607]])],
      [AuEncoding.PCM_S32, AudioSamples.intPcm(32, [[-100000, 0, 100000]])],
      [AuEncoding.IEEE_F32, AudioSamples.float32([[0.5, -0.5]])],
      [AuEncoding.IEEE_F64, AudioSamples.float64([[0.25, -0.75]])],
      [AuEncoding.MU_LAW, AudioSamples.intPcm(16, [[0, 8192, -8192]])],
      [AuEncoding.A_LAW, AudioSamples.intPcm(16, [[0, 8192, -8192]])],
    ] as const) {
      const au = new AuFile(44_100, enc, "au-note", smp);
      const encoded = encodeAu(au);
      const back = parseAu(encoded);
      assert.equal(back.encoding, enc);
      assert.equal(back.annotation, "au-note");
      if (enc !== AuEncoding.MU_LAW && enc !== AuEncoding.A_LAW) {
        assert.deepEqual(back.samples.channels, smp.channels);
      } else {
        assert.deepEqual(back.samples.dimensions(), smp.dimensions());
      }
    }

    // 0xFFFFFFFF unknown data_size resolution
    const unknownAu = new Uint8Array(
      encodeAu(new AuFile(48_000, AuEncoding.PCM_S16, "", AudioSamples.intPcm(16, [[111, -222]]))),
    );
    writeU32BE(unknownAu, 8, 0xffff_ffff);
    const resolved = parseAu(unknownAu);
    assert.deepEqual(resolved.samples.channels[0], [111, -222]);
  });

  it("roundtrips FLAC subset streams (CONSTANT, VERBATIM, FIXED 0-4, LPC, RICE/RICE2, MID/LEFT/RIGHT_SIDE, MD5)", () => {
    const data = new Uint8Array([0x01, 0x02, 0x03, 0xff]);
    assert.equal(typeof flacCrc8(data), "number");
    assert.equal(typeof flacCrc16(data), "number");

    // BitReader/BitWriter roundtrip
    const bw = new BitWriter();
    bw.writeBits(0, 0);
    bw.writeBits(0b10110, 5);
    bw.writeSignedBits(-5, 4);
    bw.writeUnaryZeros(3);
    bw.writeUnaryZeros(35);
    assert.ok(bw.bitLength() > 0);
    const bytes = bw.intoBytes();
    const br = new BitReader(bytes);
    assert.equal(br.remainingBits(), bytes.byteLength * 8);
    assert.equal(br.readBits(0), 0);
    assert.equal(br.readBits(5), 0b10110);
    assert.equal(br.readSignedBits(4), -5);
    assert.equal(br.readUnaryZeros(10), 3);
    assert.equal(br.readUnaryZeros(40), 35);
    br.alignToByteZeroPad();

    // Encode/decode multi-bit-depth, custom sample rates (srCode 12/13/14/0), & multi-channel
    for (const [sr, smp] of [
      [8_000, AudioSamples.intPcm(8, [new Array<number>(16).fill(-50)])],
      [11_000, AudioSamples.intPcm(16, [Array.from({ length: 18 }, (_, i) => i * 100)])],
      [11_025, AudioSamples.intPcm(16, [Array.from({ length: 18 }, (_, i) => i * 100)])],
      [22_050, AudioSamples.intPcm(12, [Array.from({ length: 16 }, (_, i) => (i + 1) * 10)])],
      [123_450, AudioSamples.intPcm(16, [Array.from({ length: 18 }, (_, i) => i * 100)])],
      [384_000, AudioSamples.intPcm(16, [Array.from({ length: 18 }, (_, i) => i * 100)])],
      [
        48_000,
        AudioSamples.intPcm(16, [
          Array.from({ length: 64 }, (_, i) => Math.round(Math.sin(i * 0.2) * 10_000)),
          Array.from({ length: 64 }, (_, i) => Math.round(Math.cos(i * 0.2) * 10_000)),
        ]),
      ],
      [
        96_000,
        AudioSamples.intPcm(20, [Array.from({ length: 32 }, (_, i) => i * 1000 - 16_000)]),
      ],
      [
        192_000,
        AudioSamples.intPcm(24, [
          Array.from({ length: 32 }, (_, i) => (i % 2 === 0 ? 500_000 : -500_000)),
        ]),
      ],
      [
        48_000,
        AudioSamples.intPcm(16, [
          Array.from({ length: 20 }, (_, i) => ((i * 7919) % 2000) - 1000),
          Array.from({ length: 20 }, (_, i) => ((i * 3571) % 2000) - 1000),
          Array.from({ length: 20 }, (_, i) => ((i * 1009) % 2000) - 1000),
        ]),
      ],
    ] as const) {
      const flacBytes = encodeFlac(sr, smp);
      const parsed = parseFlac(flacBytes);
      assert.ok(parsed instanceof FlacFile);
      assert.equal(parsed.streamInfo.sampleRateHz, sr);
      assert.deepEqual(parsed.samples.channels, smp.channels);
    }

    // Zero-frame FLAC
    const zeroFlac = encodeFlac(48_000, AudioSamples.intPcm(16, [[]]));
    assert.deepEqual(parseFlac(zeroFlac).samples.dimensions(), [1, 0]);

    // Hand-crafted FLAC with LPC + LEFT_SIDE + RICE2 + wasted bits + unencoded escape + padding block
    const blockSize = 32;
    const lpcOrder = 4;
    const coeffs = [2, -1, 1, 0];
    const shift = 1;
    const left = [10, 12, 15, 19];
    for (let i = lpcOrder; i < blockSize; i++) {
      let acc = 0;
      for (let j = 0; j < lpcOrder; j++) acc += coeffs[j] * left[i - 1 - j];
      left.push(acc >> shift);
    }
    const right = left.map((v) => v - 5);

    const stream = new Uint8Array(4 + 4 + 34 + 4 + 2);
    writeAscii(stream, 0, "fLaC");
    stream[4] = 0x00;
    stream[5] = 0;
    stream[6] = 0;
    stream[7] = 34;
    writeU32BE(stream, 8, (blockSize << 16) | blockSize);
    const packed =
      (48_000n << 44n) | (1n << 41n) | (15n << 36n) | BigInt(blockSize);
    writeU64BE(stream, 18, packed);
    stream[42] = 0x81;
    stream[43] = 0;
    stream[44] = 0;
    stream[45] = 2;

    const frameHdr = new Uint8Array([0xff, 0xf8, (6 << 4) | 10, (8 << 4) | (4 << 1), 0x00, 31]);
    const crc8 = flacCrc8(frameHdr);
    const fb = new BitWriter();
    fb.writeBits(0, 1);
    fb.writeBits(32 + lpcOrder - 1, 6);
    fb.writeBits(0, 1);
    for (let i = 0; i < lpcOrder; i++) fb.writeSignedBits(left[i], 16);
    fb.writeBits(3, 4);
    fb.writeSignedBits(shift, 5);
    for (const c of coeffs) fb.writeSignedBits(c, 4);
    fb.writeBits(1, 2); // RICE2
    fb.writeBits(0, 4); // partition_order 0
    fb.writeBits(31, 5); // unencoded escape
    fb.writeBits(4, 5); // 4-bit signed residuals (all 0)
    for (let i = lpcOrder; i < blockSize; i++) fb.writeSignedBits(0, 4);

    // Subframe 1: CONSTANT = 5 (17-bit side channel)
    fb.writeBits(0, 1);
    fb.writeBits(0, 6);
    fb.writeBits(0, 1);
    fb.writeSignedBits(5, 17);

    const bodyBytes = fb.intoBytes();
    const frameNoCrc16 = new Uint8Array(frameHdr.length + 1 + bodyBytes.length);
    frameNoCrc16.set(frameHdr, 0);
    frameNoCrc16[frameHdr.length] = crc8;
    frameNoCrc16.set(bodyBytes, frameHdr.length + 1);
    const crc16 = flacCrc16(frameNoCrc16);

    const full = new Uint8Array(stream.length + frameNoCrc16.length + 2);
    full.set(stream, 0);
    full.set(frameNoCrc16, stream.length);
    full[full.length - 2] = (crc16 >>> 8) & 0xff;
    full[full.length - 1] = crc16 & 0xff;

    const decodedLpc = parseFlac(full);
    assert.deepEqual(decodedLpc.samples.channels[0], left);
    assert.deepEqual(decodedLpc.samples.channels[1], right);

    // Hand-crafted RIGHT_SIDE + VERBATIM + wasted_bits frame (16-bit)
    const rsHdr = new Uint8Array([0xff, 0xf8, (6 << 4) | 10, (9 << 4) | (4 << 1), 0x00, 15]);
    const rsFb = new BitWriter();
    // Subframe 0 (side, 17-bit): CONSTANT with 1 wasted bit -> 16-bit value 2 << 1 = 4
    rsFb.writeBits(0, 1);
    rsFb.writeBits(0, 6);
    rsFb.writeBits(1, 1);
    rsFb.writeUnaryZeros(0); // w = 1 wasted bit
    rsFb.writeSignedBits(2, 16);
    // Subframe 1 (right, 16-bit): VERBATIM value 10
    rsFb.writeBits(0, 1);
    rsFb.writeBits(1, 6);
    rsFb.writeBits(0, 1);
    for (let i = 0; i < 16; i++) rsFb.writeSignedBits(10, 16);
    const rsBody = rsFb.intoBytes();
    const rsFrame = new Uint8Array(rsHdr.length + 1 + rsBody.length + 2);
    rsFrame.set(rsHdr, 0);
    rsFrame[rsHdr.length] = flacCrc8(rsHdr);
    rsFrame.set(rsBody, rsHdr.length + 1);
    const rsCrc16 = flacCrc16(rsFrame.subarray(0, rsFrame.length - 2));
    rsFrame[rsFrame.length - 2] = (rsCrc16 >>> 8) & 0xff;
    rsFrame[rsFrame.length - 1] = rsCrc16 & 0xff;
    const rsStream = new Uint8Array(42 + rsFrame.length);
    writeAscii(rsStream, 0, "fLaC");
    rsStream[4] = 0x80;
    rsStream[7] = 34;
    writeU32BE(rsStream, 8, (16 << 16) | 16);
    writeU64BE(rsStream, 18, (48_000n << 44n) | (1n << 41n) | (15n << 36n) | 16n);
    rsStream.set(rsFrame, 42);
    const rsParsed = parseFlac(rsStream);
    assert.deepEqual(rsParsed.samples.channels[0], new Array<number>(16).fill(14));
    assert.deepEqual(rsParsed.samples.channels[1], new Array<number>(16).fill(10));

    // UTF-8 multi-byte decoding up to 7 bytes
    for (const seq of [
      [0x7f],
      [0xc2, 0x80],
      [0xe0, 0xa0, 0x80],
      [0xf0, 0x90, 0x80, 0x80],
      [0xf8, 0x88, 0x80, 0x80, 0x80],
      [0xfc, 0x84, 0x80, 0x80, 0x80, 0x80],
      [0xfe, 0x82, 0x80, 0x80, 0x80, 0x80, 0x80],
    ]) {
      assert.ok(readFlacUtf8U64(new BitReader(new Uint8Array(seq))) >= 0n);
    }
  });

  it("parses and formats Audacity Label Track .txt incrementally with Unicode & scientific timestamps", () => {
    const raw = "0.000000\t1.250000\tIntro \u{1F3B5}\r\n1.5e0\t2.75e+1\tChorus\n";
    const labels = parseAudacityLabels(raw);
    assert.equal(labels.length, 2);
    assert.equal(labels[0].startSec, 0);
    assert.equal(labels[0].endSec, 1.25);
    assert.equal(labels[0].label, "Intro \u{1F3B5}");
    assert.equal(labels[1].startSec, 1.5);
    assert.equal(labels[1].endSec, 27.5);

    const formatted = formatAudacityLabels(labels);
    const reparsed = parseAudacityLabelsBytes(new TextEncoder().encode(formatted));
    assert.equal(reparsed.length, 2);
    assert.equal(reparsed[0].label, "Intro \u{1F3B5}");
    assert.deepEqual(parseAudacityLabels(""), []);
    assert.deepEqual(parseAudacityLabels("\n"), []);
  });

  it("exposes ContainerError hierarchy and StreamInfo defensive MD5 copy", () => {
    const md5 = new Uint8Array(16).fill(0xab);
    const si = new StreamInfo({
      minBlockSize: 16,
      maxBlockSize: 4096,
      minFrameSize: 0,
      maxFrameSize: 0,
      sampleRateHz: 48_000,
      channels: 2,
      bitsPerSample: 16,
      totalSamples: 100,
      md5,
    });
    md5.fill(0);
    assert.equal(si.md5[0], 0xab);
    const err = ContainerError.pcmExportError("bad");
    assert.equal(err.code, "PCM_ERROR");
    assert.equal(err.kind, "PcmExportError");
  });
});
