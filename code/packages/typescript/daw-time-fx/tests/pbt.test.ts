import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  checkProperty,
  CoverageBitmap,
  fuzzTarget,
  type FuzzOutcome,
  SplitMix64,
} from "@coding-adventures/test-bootstrap";
import {
  Chorus,
  DelayMode,
  FDN_CHANNELS,
  FdnMatrix,
  FdnReverb,
  MAX_STAGES,
  MAX_VOICES,
  Phaser,
  SUBNORMAL_THRESHOLD,
  TapeDelay,
  ThroughZeroFlanger,
  TimeFxError,
} from "../src/index.js";

function rngUnit(rng: SplitMix64): number {
  return rng.bounded(1_000_000) / 1_000_000;
}

function rngBipolar(rng: SplitMix64): number {
  return rngUnit(rng) * 2.0 - 1.0;
}

function assertHygienic(v: number): void {
  assert.ok(Number.isFinite(v), `non-finite sample ${v}`);
  assert.ok(
    v === 0.0 || Math.abs(v) >= SUBNORMAL_THRESHOLD,
    `subnormal sample ${v}`
  );
  assert.ok(!Object.is(v, -0.0), "negative zero emitted");
}

function gcd(aStart: number, bStart: number): number {
  let a = aStart;
  let b = bStart;
  while (b !== 0) {
    const t = a % b;
    a = b;
    b = t;
  }
  return a;
}

describe("Property-Based Tests (SplitMix64) & Fuzzing for daw-time-fx", () => {
  it("PBT: TapeDelay Stereo & PingPong outputs are hygienic and finite", () => {
    const verdict = checkProperty(
      0xda06_0001_0002_0003n,
      { numTests: 40 },
      (rng) => {
        const sr = 8_000.0 + rngUnit(rng) * 88_000.0;
        const pingPong = rng.bounded(2) === 1;
        const ch = pingPong ? 2 : 1 + rng.bounded(3);
        const mode = pingPong ? DelayMode.PingPong : DelayMode.Stereo;
        const fb = Math.max(-0.995, Math.min(0.995, rngBipolar(rng) * 0.995));
        const frames = 64 + rng.bounded(128);
        const buffers = Array.from({ length: ch }, () => {
          const buf = new Float64Array(frames);
          for (let i = 0; i < frames; i++) {
            buf[i] = rngBipolar(rng) * 2.0;
          }
          return buf;
        });
        return {
          sr,
          ch,
          mode,
          fb,
          delaySeconds: 0.002 + rngUnit(rng) * 0.04,
          rightDelaySeconds: rng.bounded(2) === 1 ? 0.002 + rngUnit(rng) * 0.04 : null,
          dampingHz: 200.0 + rngUnit(rng) * (0.45 * sr - 200.0),
          wowFlutterRateHz: rngUnit(rng) * 10.0,
          wowFlutterDepthMs: rngUnit(rng) * 5.0,
          saturationDrive: rngUnit(rng) * 4.0,
          mix: rngUnit(rng),
          buffers,
        };
      },
      (tc) => {
        const delay = new TapeDelay(tc.sr, tc.ch, {
          mode: tc.mode,
          delaySeconds: tc.delaySeconds,
          rightDelaySeconds: tc.rightDelaySeconds,
          feedback: tc.fb,
          dampingHz: tc.dampingHz,
          wowFlutterRateHz: tc.wowFlutterRateHz,
          wowFlutterDepthMs: tc.wowFlutterDepthMs,
          saturationDrive: tc.saturationDrive,
          mix: tc.mix,
        });
        delay.processBlock(tc.buffers);
        for (const buf of tc.buffers) {
          for (let i = 0; i < buf.length; i++) {
            assertHygienic(buf[i]);
          }
        }
        return true;
      }
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: Chorus all voices (1..8) are hygienic and bounded", () => {
    const verdict = checkProperty(
      0xda06_1111_2222_3333n,
      { numTests: 40 },
      (rng) => {
        const sr = 8_000.0 + rngUnit(rng) * 88_000.0;
        const ch = 1 + rng.bounded(4);
        const voices = 1 + rng.bounded(MAX_VOICES);
        const frames = 64 + rng.bounded(128);
        const buffers = Array.from({ length: ch }, () => {
          const buf = new Float64Array(frames);
          for (let i = 0; i < frames; i++) {
            buf[i] = rngBipolar(rng);
          }
          return buf;
        });
        return {
          sr,
          ch,
          voices,
          rateHz: rngUnit(rng) * 12.0,
          baseDelayMs: 0.5 + rngUnit(rng) * 25.0,
          depthMs: rngUnit(rng) * 15.0,
          phaseSpread: rngUnit(rng),
          feedback: rngBipolar(rng) * 0.9,
          mix: rngUnit(rng),
          buffers,
        };
      },
      (tc) => {
        const chorus = new Chorus(tc.sr, tc.ch, {
          voices: tc.voices,
          rateHz: tc.rateHz,
          baseDelayMs: tc.baseDelayMs,
          depthMs: tc.depthMs,
          phaseSpread: tc.phaseSpread,
          feedback: tc.feedback,
          mix: tc.mix,
        });
        chorus.processBlock(tc.buffers);
        for (const buf of tc.buffers) {
          for (let i = 0; i < buf.length; i++) {
            assertHygienic(buf[i]);
          }
        }
        return true;
      }
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: ThroughZeroFlanger bounded relative delay and hygienic output", () => {
    const verdict = checkProperty(
      0xda06_4444_5555_6666n,
      { numTests: 40 },
      (rng) => {
        const sr = 8_000.0 + rngUnit(rng) * 88_000.0;
        const ch = 1 + rng.bounded(4);
        const centerDelayMs = 0.5 + rngUnit(rng) * 20.0;
        const depthMs = rngUnit(rng) * centerDelayMs;
        const frames = 64 + rng.bounded(128);
        const buffers = Array.from({ length: ch }, () => {
          const buf = new Float64Array(frames);
          for (let i = 0; i < frames; i++) {
            buf[i] = rngBipolar(rng);
          }
          return buf;
        });
        return {
          sr,
          ch,
          centerDelayMs,
          depthMs,
          rateHz: rngUnit(rng) * 10.0,
          feedback: rngBipolar(rng) * 0.95,
          phaseSpread: rngUnit(rng),
          invert: rng.bounded(2) === 1,
          mix: rngUnit(rng),
          buffers,
        };
      },
      (tc) => {
        const flanger = new ThroughZeroFlanger(tc.sr, tc.ch, {
          centerDelayMs: tc.centerDelayMs,
          depthMs: tc.depthMs,
          rateHz: tc.rateHz,
          feedback: tc.feedback,
          phaseSpread: tc.phaseSpread,
          invert: tc.invert,
          mix: tc.mix,
        });
        flanger.processBlock(tc.buffers);
        for (const buf of tc.buffers) {
          for (let i = 0; i < buf.length; i++) {
            assertHygienic(buf[i]);
          }
        }
        const maxRel = tc.depthMs * 0.001 * tc.sr + 1.0e-9;
        for (let c = 0; c < tc.ch; c++) {
          if (Math.abs(flanger.currentRelativeDelaySamples(c)) > maxRel) {
            return false;
          }
        }
        return true;
      }
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: Phaser all stages (1..16) are BIBO-stable and hygienic", () => {
    const verdict = checkProperty(
      0xda06_7777_8888_9999n,
      { numTests: 40 },
      (rng) => {
        const sr = 8_000.0 + rngUnit(rng) * 88_000.0;
        const ch = 1 + rng.bounded(4);
        const stages = 1 + rng.bounded(MAX_STAGES);
        const fA = 20.0 + rngUnit(rng) * (0.45 * sr - 20.0);
        const fB = 20.0 + rngUnit(rng) * (0.45 * sr - 20.0);
        const frames = 256;
        const buffers = Array.from({ length: ch }, () => {
          const buf = new Float64Array(frames);
          for (let i = 0; i < frames; i++) {
            buf[i] = rngBipolar(rng);
          }
          return buf;
        });
        return {
          sr,
          ch,
          stages,
          minFreqHz: Math.min(fA, fB),
          maxFreqHz: Math.max(fA, fB),
          rateHz: rngUnit(rng) * 12.0,
          feedback: rngBipolar(rng) * 0.995,
          phaseSpread: rngUnit(rng),
          mix: rngUnit(rng),
          buffers,
        };
      },
      (tc) => {
        const phaser = new Phaser(tc.sr, tc.ch, {
          stages: tc.stages,
          minFreqHz: tc.minFreqHz,
          maxFreqHz: tc.maxFreqHz,
          rateHz: tc.rateHz,
          feedback: tc.feedback,
          phaseSpread: tc.phaseSpread,
          mix: tc.mix,
        });
        phaser.processBlock(tc.buffers);
        for (const buf of tc.buffers) {
          for (let i = 0; i < buf.length; i++) {
            assertHygienic(buf[i]);
            if (Math.abs(buf[i]) >= 500.0) {
              return false;
            }
          }
        }
        return true;
      }
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: FdnReverb coprime delay lengths and monotonic Lyapunov energy decay", () => {
    const verdict = checkProperty(
      0xda06_aaaa_bbbb_ccccn,
      { numTests: 30 },
      (rng) => {
        const sr = 8_000.0 + rngUnit(rng) * 88_000.0;
        const ch = 1 + rng.bounded(4);
        const matrix = rng.bounded(2) === 0 ? FdnMatrix.Hadamard : FdnMatrix.Householder;
        const frames = 128;
        const buffers = Array.from({ length: ch }, () => {
          const buf = new Float64Array(frames);
          for (let i = 0; i < frames; i++) {
            buf[i] = rngBipolar(rng);
          }
          return buf;
        });
        return {
          sr,
          ch,
          matrix,
          rt60Seconds: 0.1 + rngUnit(rng) * 8.0,
          roomSize: 0.25 + rngUnit(rng) * 1.25,
          dampingHz: 300.0 + rngUnit(rng) * (0.45 * sr - 300.0),
          preDelayMs: rngUnit(rng) * 25.0,
          mix: rngUnit(rng),
          buffers,
        };
      },
      (tc) => {
        const reverb = new FdnReverb(tc.sr, tc.ch, {
          matrix: tc.matrix,
          rt60Seconds: tc.rt60Seconds,
          roomSize: tc.roomSize,
          dampingHz: tc.dampingHz,
          preDelayMs: tc.preDelayMs,
          mix: tc.mix,
        });

        const lens = reverb.delayLengths();
        for (let i = 0; i < FDN_CHANNELS; i++) {
          for (let j = i + 1; j < FDN_CHANNELS; j++) {
            if (lens[i] === lens[j] || gcd(lens[i], lens[j]) !== 1) {
              return false;
            }
          }
        }
        if (!reverb.lineGains().every((g) => g < 1.0 && (g === 0.0 || g >= SUBNORMAL_THRESHOLD))) {
          return false;
        }

        reverb.processBlock(tc.buffers);
        for (const buf of tc.buffers) {
          for (let i = 0; i < buf.length; i++) {
            assertHygienic(buf[i]);
          }
        }

        const flushFrames = Math.ceil(25.0 * 0.001 * tc.sr) + 16;
        const flush = Array.from({ length: tc.ch }, () => new Float64Array(flushFrames));
        reverb.processBlock(flush);

        let prevE = reverb.tankEnergy();
        for (let step = 0; step < 6; step++) {
          const zeros = Array.from({ length: tc.ch }, () => new Float64Array(128));
          reverb.processBlock(zeros);
          const nextE = reverb.tankEnergy();
          if (nextE > prevE + 1.0e-11) {
            return false;
          }
          prevE = nextE;
        }
        return true;
      }
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: fuzzTarget over hostile scalars and buffers fails closed cleanly", () => {
    const report = fuzzTarget(
      [new Uint8Array([0, 1, 2, 3]), new Uint8Array([255, 254, 128, 7])],
      { maxIterations: 150, seed: 0xd506_f001n, maxInputLen: 16 },
      (input: Uint8Array, cov: CoverageBitmap): FuzzOutcome => {
        const b0 = input[0] ?? 0;
        const b1 = input[1] ?? 0;
        const b2 = input[2] ?? 0;
        const probe =
          b0 === 255
            ? Number.NaN
            : b0 === 254
              ? Number.POSITIVE_INFINITY
              : b0 === 253
                ? -5e-324
                : b0 === 252
                  ? 1e100
                  : b0 * 200;

        try {
          cov.recordEdge(1);
          const ch = 1 + (b1 % 3);
          const delay = new TapeDelay(probe, ch, {
            feedback: (b2 - 128) / 100,
          });
          const bufs = Array.from({ length: ch }, () => new Float64Array([0.25, -0.5]));
          delay.processBlock(bufs);
          cov.recordEdge(2);
        } catch (err) {
          if (err instanceof TimeFxError) {
            cov.recordEdge(3);
            return { status: "pass" };
          }
          return {
            status: "crash",
            kind: err instanceof Error ? err.name : "UnknownError",
            frames: ["fuzzTapeDelay"],
          };
        }
        cov.recordEdge(4);
        return { status: "pass" };
      }
    );

    assert.equal(report.clean, true);
    assert.equal(report.crashes.length, 0);
  });
});
