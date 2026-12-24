import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { checkProperty } from "@coding-adventures/test-bootstrap";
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
  CuePoint,
  MAX_CHANNELS,
  MAX_CHUNKS,
  MAX_CONTAINER_BYTES,
  MAX_FLAC_BLOCK_SIZE,
  MAX_FLAC_LPC_ORDER,
  MAX_FRAMES,
  MAX_LABELS,
  MAX_SAMPLE_RATE_HZ,
  MIN_SAMPLE_RATE_HZ,
  RiffVariant,
  U64_MAX,
  WavFile,
  WavSampleFormat,
  alawToLinear,
  checkedRiffChunkEnd,
  decodeExtended80,
  encodeAiff,
  encodeAu,
  encodeExtended80,
  encodeFlac,
  encodeWavRf64,
  formatAudacityLabels,
  linearToAlaw,
  linearToUlaw,
  parseAiff,
  parseAu,
  parseAudacityLabelsBytes,
  parseFlac,
  parseWavRf64,
  ulawToLinear,
  validateAuHeaderBounds,
  validateAudioFrameBytes,
  validateChunkBudget,
  validateContainerBytes,
  validateFlacBlockBounds,
  validateFlacRicePartition,
  validateLabelCount,
} from "../src/index.js";

function toI16(u: bigint): number {
  const v = Number(u & 0xffffn);
  return (v & 0x8000) !== 0 ? v - 0x1_0000 : v;
}

function toI24(u: bigint): number {
  const v = Number(u & 0xff_ffffn);
  return (v & 0x80_0000) !== 0 ? v - 0x100_0000 : v;
}

describe("AUD06 Property-Based Tests (SplitMix64)", () => {
  it("PBT: all 8 Warrant v1 U64 operations match exact formal models", () => {
    const verdict = checkProperty(
      0x4155_4430_365f_5741n,
      { numTests: 400 },
      (rng) => ({
        byteLen: BigInt(rng.bounded(MAX_CONTAINER_BYTES + 128)),
        curChunks: BigInt(rng.bounded(MAX_CHUNKS + 10)),
        deltaChunks: BigInt(rng.bounded(32)),
        frames: BigInt(rng.bounded(500_000)),
        channels: BigInt(rng.bounded(MAX_CHANNELS + 4)),
        bps: BigInt([1, 2, 3, 4, 5, 8][rng.bounded(6)]),
        blockSize: BigInt(rng.bounded(MAX_FLAC_BLOCK_SIZE + 16)),
        lpcOrder: BigInt(rng.bounded(MAX_FLAC_LPC_ORDER + 8)),
        partOrder: BigInt(rng.bounded(17)),
        auOff: BigInt(rng.bounded(128)),
        auSize: rng.bounded(4) === 0 ? AU_UNKNOWN_DATA_SIZE : BigInt(rng.bounded(1024)),
        auTot: BigInt(rng.bounded(1024)),
        curLabels: BigInt(rng.bounded(MAX_LABELS + 10)),
        deltaLabels: BigInt(rng.bounded(32)),
        riffOff: BigInt(rng.bounded(512)),
        riffSize: BigInt(rng.bounded(512)),
        riffLen: BigInt(rng.bounded(1024)),
      }),
      (d) => {
        // 1. validateContainerBytes
        try {
          const res = validateContainerBytes(d.byteLen);
          if (d.byteLen === 0n || d.byteLen > BigInt(MAX_CONTAINER_BYTES)) return false;
          if (res.bytes !== d.byteLen) return false;
        } catch {
          if (d.byteLen >= 1n && d.byteLen <= BigInt(MAX_CONTAINER_BYTES)) return false;
        }

        // 2. validateChunkBudget
        try {
          const res = validateChunkBudget(d.curChunks, d.deltaChunks);
          if (d.curChunks + d.deltaChunks > BigInt(MAX_CHUNKS)) return false;
          if (res.chunks !== d.curChunks + d.deltaChunks) return false;
        } catch {
          if (d.curChunks + d.deltaChunks <= BigInt(MAX_CHUNKS)) return false;
        }

        // 3. validateAudioFrameBytes
        const bpsValid = d.bps === 1n || d.bps === 2n || d.bps === 3n || d.bps === 4n || d.bps === 8n;
        const prod = d.frames * d.channels * d.bps;
        const frameOk =
          d.channels >= 1n &&
          d.channels <= BigInt(MAX_CHANNELS) &&
          bpsValid &&
          d.frames <= BigInt(MAX_FRAMES) &&
          prod <= BigInt(MAX_CONTAINER_BYTES);
        try {
          const res = validateAudioFrameBytes(d.frames, d.channels, d.bps);
          if (!frameOk || res.bytes !== prod) return false;
        } catch {
          if (frameOk) return false;
        }

        // 4. validateFlacBlockBounds
        const flacBlockOk =
          d.blockSize >= 1n &&
          d.blockSize <= BigInt(MAX_FLAC_BLOCK_SIZE) &&
          d.lpcOrder <= BigInt(MAX_FLAC_LPC_ORDER) &&
          d.lpcOrder <= d.blockSize;
        try {
          const [b, l] = validateFlacBlockBounds(d.blockSize, d.lpcOrder);
          if (!flacBlockOk || b !== d.blockSize || l !== d.lpcOrder) return false;
        } catch {
          if (flacBlockOk) return false;
        }

        // 5. validateFlacRicePartition
        const parts = 1n << d.partOrder;
        const riceOk =
          flacBlockOk &&
          d.partOrder <= 15n &&
          d.blockSize % parts === 0n &&
          d.blockSize / parts >= d.lpcOrder;
        try {
          const res = validateFlacRicePartition(d.blockSize, d.lpcOrder, d.partOrder);
          if (!riceOk || res.partitions !== parts) return false;
        } catch {
          if (riceOk) return false;
        }

        // 6. validateAuHeaderBounds
        const auOk =
          d.auTot <= BigInt(MAX_CONTAINER_BYTES) &&
          d.auOff >= 24n &&
          d.auOff <= d.auTot &&
          (d.auSize === AU_UNKNOWN_DATA_SIZE || d.auOff + d.auSize <= d.auTot);
        try {
          const [o, s] = validateAuHeaderBounds(d.auOff, d.auSize, d.auTot);
          const expSz = d.auSize === AU_UNKNOWN_DATA_SIZE ? d.auTot - d.auOff : d.auSize;
          if (!auOk || o !== d.auOff || s !== expSz) return false;
        } catch {
          if (auOk) return false;
        }

        // 7. validateLabelCount
        try {
          const res = validateLabelCount(d.curLabels, d.deltaLabels);
          if (d.curLabels + d.deltaLabels > BigInt(MAX_LABELS)) return false;
          if (res.count !== d.curLabels + d.deltaLabels) return false;
        } catch {
          if (d.curLabels + d.deltaLabels <= BigInt(MAX_LABELS)) return false;
        }

        // 8. checkedRiffChunkEnd
        const pEnd = d.riffOff + 8n + d.riffSize;
        const riffOk = d.riffLen <= BigInt(MAX_CONTAINER_BYTES) && pEnd <= d.riffLen;
        try {
          const [e, n] = checkedRiffChunkEnd(d.riffOff, d.riffSize, d.riffLen);
          const pad = d.riffSize & 1n;
          const expNext = pEnd + pad <= d.riffLen ? pEnd + pad : pEnd;
          if (!riffOk || e !== pEnd || n !== expNext) return false;
        } catch {
          if (riffOk) return false;
        }

        return true;
      },
    );
    assert.equal(verdict.status, "pass");

    // U64_MAX overflow check
    assert.throws(() => validateChunkBudget(U64_MAX, 1n), Error);
  });

  it("PBT: 80-bit IEEE 754 extended float BigInt roundtrips exactly across [8000, 384000]", () => {
    const verdict = checkProperty(
      0x80b1_7f10_a700_0001n,
      { numTests: 1_000 },
      (rng) => MIN_SAMPLE_RATE_HZ + rng.bounded(MAX_SAMPLE_RATE_HZ - MIN_SAMPLE_RATE_HZ + 1),
      (sr) => decodeExtended80(encodeExtended80(sr)) === sr,
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: WAV/RF64, AIFF/AIFC, AU, FLAC, and Audacity label roundtrips", () => {
    const sampleRates = [8_000, 16_000, 24_000, 44_100, 48_000, 96_000, 192_000, 384_000];
    const verdict = checkProperty(
      0xa0d0_0006_2026_1224n,
      { numTests: 48 },
      (rng) => {
        const sr = sampleRates[rng.bounded(sampleRates.length)];
        const channels = 1 + rng.bounded(4);
        const frames = 1 + rng.bounded(96);
        const c16: number[][] = [];
        const c24: number[][] = [];
        const cf32: number[][] = [];
        for (let c = 0; c < channels; c++) {
          const r16: number[] = [];
          const r24: number[] = [];
          const rf32: number[] = [];
          for (let f = 0; f < frames; f++) {
            r16.push(toI16(rng.nextU64()));
            r24.push(toI24(rng.nextU64()));
            rf32.push((rng.bounded(20_000) - 10_000) / 10_000.0);
          }
          c16.push(r16);
          c24.push(r24);
          cf32.push(rf32);
        }
        return {
          sr,
          variantFlag: rng.bounded(2) === 0,
          use24: rng.bounded(3) === 0,
          timeRef: rng.nextU64() & 0xffff_ffffn,
          s16: AudioSamples.intPcm(16, c16),
          s24: AudioSamples.intPcm(24, c24),
          sf32: AudioSamples.float32(cf32),
        };
      },
      ({ sr, variantFlag, use24, timeRef, s16, s24, sf32 }) => {
        const wav = new WavFile({
          variant: variantFlag ? RiffVariant.RIFF : RiffVariant.RF64,
          sampleFormat: use24 ? WavSampleFormat.PCM24 : WavSampleFormat.PCM16,
          sampleRateHz: sr,
          samples: use24 ? s24 : s16,
          bext: new BextMetadata({
            description: "Take",
            originator: "PBT",
            timeReference: timeRef,
          }),
          cues: [new CuePoint({ id: 1, position: 0, label: "Cue1" })],
          infoTags: new Map([["ISFT", "audio-containers"]]),
        });
        const wavBack = parseWavRf64(encodeWavRf64(wav));
        if (JSON.stringify(wavBack.samples.channels) !== JSON.stringify(wav.samples.channels)) {
          return false;
        }
        if (wavBack.sampleRateHz !== sr || wavBack.cues[0].label !== "Cue1") return false;

        const aiff = new AiffFile({
          variant: variantFlag ? AiffVariant.AIFF : AiffVariant.AIFC,
          compression: variantFlag ? AiffCompression.NONE : AiffCompression.FL32,
          sampleRateHz: sr,
          samples: variantFlag ? s16 : sf32,
          name: "AiffTrack",
          author: "PBT",
          markers: [new AiffMarker(1, 0, "M")],
        });
        const aiffBack = parseAiff(encodeAiff(aiff));
        if (variantFlag) {
          if (JSON.stringify(aiffBack.samples.channels) !== JSON.stringify(s16.channels)) {
            return false;
          }
        } else {
          const [c1, f1] = aiffBack.samples.dimensions();
          const [c2, f2] = sf32.dimensions();
          if (c1 !== c2 || f1 !== f2) return false;
        }

        const au = new AuFile(sr, AuEncoding.PCM_S24, "ann", s24);
        const auBack = parseAu(encodeAu(au));
        if (JSON.stringify(auBack.samples.channels) !== JSON.stringify(s24.channels)) {
          return false;
        }

        const flacSmp = use24 ? s24 : s16;
        const flacBack = parseFlac(encodeFlac(sr, flacSmp));
        if (JSON.stringify(flacBack.samples.channels) !== JSON.stringify(flacSmp.channels)) {
          return false;
        }
        return flacBack.streamInfo.sampleRateHz === sr;
      },
    );
    assert.equal(verdict.status, "pass");

    // G.711 idempotent linear roundtrip
    for (let code = 0; code <= 255; code++) {
      const u = ulawToLinear(code);
      assert.equal(ulawToLinear(linearToUlaw(u)), u);
      const a = alawToLinear(code);
      assert.equal(alawToLinear(linearToAlaw(a)), a);
    }

    // Labels roundtrip
    const labels = Array.from(
      { length: 25 },
      (_, i) => new AudioLabel(i * 0.25, i * 0.25 + 0.125, `L${i}`),
    );
    const txt = formatAudacityLabels(labels);
    const back = parseAudacityLabelsBytes(new TextEncoder().encode(txt));
    assert.equal(back.length, 25);
    assert.equal(back[24].label, "L24");
  });

  it("PBT: BitReader / BitWriter arbitrary bit-width roundtrips (including > 32-bit widths)", () => {
    const verdict = checkProperty(
      0x4249_5452_5736_3401n,
      { numTests: 200 },
      (rng) => {
        const w1 = 1 + rng.bounded(33); // 1..=33 signed
        const minS = -(1n << BigInt(w1 - 1));
        const span = 1n << BigInt(w1);
        const sVal = Number(minS + (rng.nextU64() % span));
        const w2 = rng.bounded(54); // 0..=53 unsigned
        const uMask = w2 === 0 ? 0n : (1n << BigInt(w2)) - 1n;
        const uVal = Number(rng.nextU64() & uMask);
        const zeros = rng.bounded(64);
        return { w1, sVal, w2, uVal, zeros };
      },
      ({ w1, sVal, w2, uVal, zeros }) => {
        const bw = new BitWriter();
        bw.writeSignedBits(sVal, w1);
        bw.writeBits(uVal, w2);
        bw.writeUnaryZeros(zeros);
        const br = new BitReader(bw.intoBytes());
        return (
          br.readSignedBits(w1) === sVal &&
          br.readBits(w2) === uVal &&
          br.readUnaryZeros(128) === zeros
        );
      },
    );
    assert.equal(verdict.status, "pass");
  });
});
