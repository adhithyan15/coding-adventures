import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { checkProperty } from "@coding-adventures/test-bootstrap";
import {
  BeatAnchor,
  MAX_INPUT_FRAMES,
  MAX_OUTPUT_FRAMES,
  MAX_SAMPLE_AMPLITUDE,
  MAX_WORK_BUDGET,
  PhaseVocoder,
  RingFloat64,
  SUBNORMAL_THRESHOLD,
  TimePitchError,
  WsolaTimeStretcher,
  beatSyncWarp,
  chargeWorkBudget,
  checkedOutputFramesU64,
  clampSampleMicro,
  flushSubnormalAbs,
  irfftScalar,
  rfftScalar,
  validateFrameSize,
  validatePitchMilli,
  validateSampleRateInt,
  validateSearchWindow,
  validateTimeRatioMilli,
} from "../src/index.js";

describe("AUD02 Property-Based Tests (SplitMix64)", () => {
  it("PBT: Warrant clampSampleMicro, flushSubnormalAbs, and chargeWorkBudget match specification claims", () => {
    const verdict = checkProperty(
      0x4155_4430_3257_4152n,
      { numTests: 500 },
      (rng) => {
        const s = -2_000_000 + rng.bounded(4_000_001);
        const absScaled = rng.bounded(1_000_000);
        const threshold = rng.bounded(500_000);
        const r = rng.bounded(MAX_WORK_BUDGET + 1);
        const c = rng.bounded(MAX_WORK_BUDGET + 1);
        return { s, absScaled, threshold, r, c };
      },
      ({ s, absScaled, threshold, r, c }) => {
        const expectedClamp =
          s > 1_000_000 ? 1_000_000 : s < -1_000_000 ? -1_000_000 : s;
        if (clampSampleMicro(s) !== expectedClamp) return false;
        if (flushSubnormalAbs(0, threshold) !== 0) return false;
        const expectedFtz = absScaled < threshold ? 0 : absScaled;
        if (flushSubnormalAbs(absScaled, threshold) !== expectedFtz) return false;

        if (c > r) {
          try {
            chargeWorkBudget(r, c);
            return false;
          } catch (err) {
            return err instanceof TimePitchError && err.kind === "LimitExceeded";
          }
        }
        return chargeWorkBudget(r, c) === r - c;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: Warrant checkedOutputFramesU64 and scalar integer validators are consistent", () => {
    const verdict = checkProperty(
      0x4155_4430_3243_484bn,
      { numTests: 400 },
      (rng) => {
        const f1 = rng.bounded(MAX_INPUT_FRAMES + 1);
        const f2 = Math.min(MAX_INPUT_FRAMES, f1 + rng.bounded(10_000));
        const rm = 250 + rng.bounded(3_751);
        const sr = 8_000 + rng.bounded(376_001);
        const pitch = -24_000 + rng.bounded(48_001);
        const sw = rng.bounded(1_025);
        const shift = 6 + rng.bounded(8); // 64..8192
        return { f1, f2, rm, sr, pitch, sw, fs: 1 << shift };
      },
      ({ f1, f2, rm, sr, pitch, sw, fs }) => {
        if (validateSampleRateInt(sr) !== sr) return false;
        if (validateTimeRatioMilli(rm) !== rm) return false;
        if (validatePitchMilli(pitch) !== pitch) return false;
        if (validateSearchWindow(sw) !== sw) return false;
        if (validateFrameSize(fs) !== fs) return false;
        const o1 = checkedOutputFramesU64(f1, rm);
        const o2 = checkedOutputFramesU64(f2, rm);
        return o1 <= o2 && o2 <= MAX_OUTPUT_FRAMES;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: RingFloat64 matches reference array under arbitrary push/drop/pop/slice sequences", () => {
    const verdict = checkProperty(
      0x5249_4e47_4636_3431n,
      { numTests: 200 },
      (rng) => {
        const ops: Array<{ op: number; arg: number }> = [];
        for (let i = 0; i < 60; i++) {
          ops.push({ op: rng.bounded(5), arg: rng.bounded(32) });
        }
        return ops;
      },
      (ops) => {
        const ring = new RingFloat64(16);
        let ref: number[] = [];
        let counter = 1;
        for (const { op, arg } of ops) {
          if (op === 0) {
            const arr = new Float64Array(arg);
            for (let i = 0; i < arg; i++) {
              arr[i] = counter;
              ref.push(counter++);
            }
            ring.extendFrom(arr);
          } else if (op === 1) {
            ring.push(counter);
            ref.push(counter++);
          } else if (op === 2) {
            const k = Math.min(arg, ref.length);
            ring.dropLeft(k);
            ref = ref.slice(k);
          } else if (op === 3 && ref.length > 0) {
            if (ring.popLeft() !== ref.shift()) return false;
          } else if (op === 4) {
            ring.extendZeros(arg);
            for (let i = 0; i < arg; i++) ref.push(0);
          }
          if (ring.length !== ref.length) return false;
        }
        if (ref.length > 0) {
          const dst = new Float64Array(ref.length);
          ring.copySlice(0, ref.length, dst, 0);
          for (let i = 0; i < ref.length; i++) {
            if (dst[i] !== ref[i]) return false;
          }
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: rfftScalar / irfftScalar roundtrip preserves signals across power-of-two sizes", () => {
    const verdict = checkProperty(
      0x4646_545f_5042_5431n,
      { numTests: 100 },
      (rng) => {
        const n = 1 << (6 + rng.bounded(5)); // 64..1024
        const sig = new Float64Array(n);
        for (let i = 0; i < n; i++) {
          sig[i] = (rng.bounded(2_001) - 1_000) / 1_000.0;
        }
        return sig;
      },
      (sig) => {
        const rec = irfftScalar(rfftScalar(sig), sig.length);
        for (let i = 0; i < sig.length; i++) {
          if (Math.abs(rec[i] - sig[i]) > 1.0e-11) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: WsolaTimeStretcher and PhaseVocoder preserve length, finiteness, and FTZ hygiene", () => {
    const verdict = checkProperty(
      0x5354_5245_5443_4831n,
      { numTests: 40 },
      (rng) => {
        const usePv = rng.bounded(2) === 1;
        const ch = 1 + rng.bounded(3);
        const frames = 512 + rng.bounded(1_024);
        const ratio = (50 + rng.bounded(151)) / 100.0; // [0.5, 2.0]
        const pitch = usePv ? -12 + rng.bounded(25) : 0;
        const chunkFrames = 64 + rng.bounded(384);
        const sig = new Float64Array(frames * ch);
        for (let f = 0; f < frames; f++) {
          for (let c = 0; c < ch; c++) {
            sig[f * ch + c] = 0.35 * Math.sin((2.0 * Math.PI * (220 + 40 * c) * f) / 48_000.0);
          }
        }
        return { usePv, ch, frames, ratio, pitch, chunkFrames, sig };
      },
      ({ usePv, ch, frames, ratio, pitch, chunkFrames, sig }) => {
        const proc = usePv
          ? new PhaseVocoder({
              sampleRateHz: 48_000,
              channels: ch,
              timeRatio: ratio,
              pitchSemitones: pitch,
              frameSize: 256,
            })
          : new WsolaTimeStretcher({
              sampleRateHz: 48_000,
              channels: ch,
              timeRatio: ratio,
              frameSize: 256,
              searchWindow: 64,
            });

        let total = 0;
        const step = chunkFrames * ch;
        for (let off = 0; off < sig.length; off += step) {
          const out = proc.process(sig.subarray(off, Math.min(sig.length, off + step)));
          for (let i = 0; i < out.length; i++) {
            const s = out[i];
            if (!Number.isFinite(s)) return false;
            if (Object.is(s, -0.0)) return false;
            if (s !== 0.0 && Math.abs(s) < SUBNORMAL_THRESHOLD) return false;
            if (Math.abs(s) > MAX_SAMPLE_AMPLITUDE) return false;
          }
          total += out.length;
        }
        const tail = proc.flush();
        for (let i = 0; i < tail.length; i++) {
          const s = tail[i];
          if (!Number.isFinite(s) || Object.is(s, -0.0)) return false;
        }
        total += tail.length;
        return total === Math.round(frames * ratio) * ch;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: beatSyncWarp hits exact target anchor length across random monotonic segments", () => {
    const verdict = checkProperty(
      0x4245_4154_5359_4e43n,
      { numTests: 30 },
      (rng) => {
        const ch = 1 + rng.bounded(2);
        const segCount = 2 + rng.bounded(3);
        const anchors: BeatAnchor[] = [new BeatAnchor(0, 0)];
        let inPos = 0;
        let outPos = 0;
        for (let s = 0; s < segCount; s++) {
          const segIn = 256 + rng.bounded(512);
          const ratio = (50 + rng.bounded(151)) / 100.0;
          const segOut = Math.round(segIn * ratio);
          inPos += segIn;
          outPos += segOut;
          anchors.push(new BeatAnchor(inPos, outPos));
        }
        const input = new Float64Array(inPos * ch);
        for (let f = 0; f < inPos; f++) {
          for (let c = 0; c < ch; c++) {
            input[f * ch + c] = 0.25 * Math.sin((2.0 * Math.PI * 330.0 * f) / 48_000.0);
          }
        }
        return { ch, anchors, outPos, input };
      },
      ({ ch, anchors, outPos, input }) => {
        const out = beatSyncWarp(input, ch, anchors, {
          sampleRateHz: 48_000,
          frameSize: 256,
          searchWindow: 64,
        });
        return out instanceof Float64Array && out.length === outPos * ch;
      },
    );
    assert.equal(verdict.status, "pass");
  });
});
