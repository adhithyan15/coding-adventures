import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  CoverageBitmap,
  SplitMix64,
  checkProperty,
  fuzzTarget,
  type FuzzOutcome,
} from "@coding-adventures/test-bootstrap";
import {
  BidirectionalWaveguide,
  FractionalDelayMode,
  GrainInterpolation,
  GrainWindow,
  GranularSynth,
  KarplusStrongString,
  MAX_GRAINS,
  MAX_MODES,
  ModalResonator,
  NonFiniteInputError,
  SUBNORMAL_THRESHOLD,
  SynthError,
  defaultBidirectionalWaveguideConfig,
  defaultGranularConfig,
  defaultKarplusStrongConfig,
  type ModalMode,
} from "../src/index.js";

function rngUnit(rng: SplitMix64): number {
  return Number(rng.nextU64() >> 11n) / Number(1n << 53n);
}

function rngBipolar(rng: SplitMix64): number {
  return rngUnit(rng) * 2.0 - 1.0;
}

function assertHygienic(v: number): void {
  assert.ok(Number.isFinite(v), `non-finite sample ${v}`);
  assert.ok(v === 0.0 || Math.abs(v) >= SUBNORMAL_THRESHOLD, `subnormal sample ${v}`);
  assert.ok(!Object.is(v, -0.0), "negative zero emitted");
}

describe("Property-Based Tests (SplitMix64) & Fuzzing for synth-physical-granular (SYN03)", () => {
  it("PBT: KarplusStrongString Thiran passive Lyapunov energy decay & hygiene", () => {
    const verdict = checkProperty(
      0x5e03_0001_0002_0003n,
      { numTests: 40 },
      (rng) => {
        const sr = 8_000.0 + rngUnit(rng) * 88_000.0;
        const freq = 50.0 + rngUnit(rng) * (0.20 * sr);
        const damping = Math.max(-0.998, Math.min(0.998, rngBipolar(rng) * 0.998));
        const brightness = rngUnit(rng);
        const pickPos = rngUnit(rng);
        const pluckSeed = rng.nextU64();
        return { sr, freq, damping, brightness, pickPos, pluckSeed };
      },
      ({ sr, freq, damping, brightness, pickPos, pluckSeed }) => {
        const ks = new KarplusStrongString(sr, {
          ...defaultKarplusStrongConfig(),
          frequencyHz: freq,
          dampingGain: damping,
          brightness,
          pickPosition: pickPos,
          fractionalMode: FractionalDelayMode.ThiranAllpass,
        });
        if (Math.abs(ks.thiranCoeff) >= 1.0 || Math.abs(ks.bridgeGain) >= 1.0) {
          return false;
        }
        ks.pluck(0.8, pluckSeed);
        let prevE = ks.totalEnergySq();
        assertHygienic(prevE);
        const out = new Float64Array(1);
        for (let step = 0; step < 24; step++) {
          ks.processBlock(null, out);
          assertHygienic(out[0]);
          const nextE = ks.totalEnergySq();
          assertHygienic(nextE);
          if (nextE > prevE + 1.0e-12) {
            return false;
          }
          prevE = nextE;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: BidirectionalWaveguide passive decay and LagrangeCubic meend glides", () => {
    const verdict = checkProperty(
      0x5e03_1111_2222_3333n,
      { numTests: 32 },
      (rng) => {
        const sr = 16_000.0 + rngUnit(rng) * 80_000.0;
        const f0 = 80.0 + rngUnit(rng) * 800.0;
        const f1 = 80.0 + rngUnit(rng) * 800.0;
        const bridge = 0.9 + rngUnit(rng) * 0.095;
        const nut = -(0.8 + rngUnit(rng) * 0.2);
        const brightness = rngUnit(rng);
        const pickPosition = rngUnit(rng);
        const pickupPosition = rngUnit(rng);
        const frames = 64 + rng.bounded(128);
        const s1 = rng.nextU64();
        const s2 = rng.nextU64();
        return { sr, f0, f1, bridge, nut, brightness, pickPosition, pickupPosition, frames, s1, s2 };
      },
      ({ sr, f0, f1, bridge, nut, brightness, pickPosition, pickupPosition, frames, s1, s2 }) => {
        const wg = new BidirectionalWaveguide(sr, {
          ...defaultBidirectionalWaveguideConfig(),
          frequencyHz: f0,
          bridgeDampingGain: bridge,
          nutReflectionGain: nut,
          brightness,
          pickPosition,
          pickupPosition,
          fractionalMode: FractionalDelayMode.ThiranAllpass,
        });
        wg.pluck(0.9, s1);
        let prevE = wg.totalEnergySq();
        const zOut = new Float64Array(1);
        for (let i = 0; i < 16; i++) {
          wg.processBlock(null, zOut);
          assertHygienic(zOut[0]);
          const nextE = wg.totalEnergySq();
          if (nextE > prevE + 1.0e-12) {
            return false;
          }
          prevE = nextE;
        }

        const wgLag = new BidirectionalWaveguide(sr, {
          ...defaultBidirectionalWaveguideConfig(),
          frequencyHz: f0,
          fractionalMode: FractionalDelayMode.LagrangeCubic,
        });
        wgLag.pluck(0.75, s2);
        const curve = new Float64Array(frames);
        for (let i = 0; i < frames; i++) {
          curve[i] = f0 + ((f1 - f0) * i) / frames;
        }
        const out = new Float64Array(frames);
        wgLag.processBlockWithFreq(curve, null, out);
        for (let i = 0; i < frames; i++) {
          assertHygienic(out[i]);
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: ModalResonator strict energy decay and pole bounds", () => {
    const verdict = checkProperty(
      0x5e03_4444_5555_6666n,
      { numTests: 32 },
      (rng) => {
        const sr = 1.0 + rngUnit(rng) * 191_999.0;
        const count = 1 + rng.bounded(MAX_MODES);
        const minHz = Math.max(1.0e-6 * sr, 1.0e-4);
        const maxHz = 0.49 * sr;
        const modes: ModalMode[] = [];
        for (let i = 0; i < count; i++) {
          modes.push({
            freqHz: minHz + rngUnit(rng) * (maxHz - minHz),
            decaySeconds: 0.005 + rngUnit(rng) * 5.0,
            amplitude: rngBipolar(rng) * 2.0,
          });
        }
        const frames = 16 + rng.bounded(64);
        const input = new Float64Array(frames);
        for (let i = 0; i < frames; i++) {
          input[i] = rngBipolar(rng);
        }
        return { sr, modes, input };
      },
      ({ sr, modes, input }) => {
        const modal = new ModalResonator(sr, modes);
        const radii = modal.poleRadii();
        for (let i = 0; i < radii.length; i++) {
          if (radii[i] >= 1.0 || (radii[i] !== 0.0 && radii[i] < SUBNORMAL_THRESHOLD)) {
            return false;
          }
        }
        const out = new Float64Array(input.length);
        modal.processBlock(input, out);
        for (let i = 0; i < out.length; i++) {
          assertHygienic(out[i]);
        }
        let prevE = modal.totalEnergySq();
        assertHygienic(prevE);
        const zIn = new Float64Array([0.0]);
        const zOut = new Float64Array(1);
        for (let i = 0; i < 12; i++) {
          modal.processBlock(zIn, zOut);
          assertHygienic(zOut[0]);
          const nextE = modal.totalEnergySq();
          assertHygienic(nextE);
          if (nextE > prevE + 1.0e-12) {
            return false;
          }
          prevE = nextE;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: GranularSynth determinism, bounded active grains, and hygiene", () => {
    const verdict = checkProperty(
      0x5e03_7777_8888_9999n,
      { numTests: 24 },
      (rng) => {
        const sr = 8_000.0 + rngUnit(rng) * 88_000.0;
        const srcLen = 32 + rng.bounded(1024);
        const source = new Float64Array(srcLen);
        for (let i = 0; i < srcLen; i++) source[i] = rngBipolar(rng);
        const wKind = rng.bounded(3);
        const window =
          wKind === 0
            ? GrainWindow.Hann
            : wKind === 1
              ? GrainWindow.tukey(rngUnit(rng))
              : GrainWindow.gaussian(0.05 + rngUnit(rng) * 0.95);
        const interpolation =
          rng.bounded(2) === 0 ? GrainInterpolation.Linear : GrainInterpolation.CubicHermite;
        const maxGrains = 1 + rng.bounded(MAX_GRAINS);
        const cfg = {
          window,
          interpolation,
          position: rngUnit(rng),
          grainDurationMs: 1.0 + rngUnit(rng) * 80.0,
          densityHz: rngUnit(rng) * 800.0,
          pitchRatio: 0.25 + rngUnit(rng) * 3.75,
          positionSpray: rngUnit(rng),
          pitchSpraySemitones: rngUnit(rng) * 12.0,
          pan: rngBipolar(rng),
          panSpray: rngUnit(rng),
          gain: rngUnit(rng) * 2.0,
          maxGrains,
          seed: rng.nextU64(),
        };
        const frames = 32 + rng.bounded(256);
        return { sr, source, cfg, frames };
      },
      ({ sr, source, cfg, frames }) => {
        const g1 = new GranularSynth(sr, source, cfg);
        const g2 = new GranularSynth(sr, source, cfg);
        const l1 = new Float64Array(frames);
        const r1 = new Float64Array(frames);
        const l2 = new Float64Array(frames);
        const r2 = new Float64Array(frames);
        g1.renderBlock(l1, r1);
        g2.renderBlock(l2, r2);
        assert.deepEqual(l1, l2);
        assert.deepEqual(r1, r2);
        if (g1.activeGrainCount > cfg.maxGrains || g1.activeGrainCount > MAX_GRAINS) {
          return false;
        }
        for (let i = 0; i < frames; i++) {
          assertHygienic(l1[i]);
          assertHygienic(r1[i]);
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: Transactional rollback equivalence on mid-block excitation NaN", () => {
    const rng = new SplitMix64(0x5e03_aaaa_bbbb_ccccn);
    for (let trial = 0; trial < 20; trial++) {
      const ks = new KarplusStrongString(48_000.0, defaultKarplusStrongConfig());
      ks.pluck(0.7, rng.nextU64());
      const warm = 1 + rng.bounded(64);
      ks.processBlock(null, new Float64Array(warm));

      const ksExpected = ks.clone();
      const badIdx = rng.bounded(8);
      const badExc = new Float64Array(8).fill(0.1);
      badExc[badIdx] = Number.NaN;
      const out = new Float64Array(8).fill(123.456);
      assert.throws(
        () => ks.processBlock(badExc, out),
        (err) => err instanceof NonFiniteInputError && err.field === "excitation",
      );
      assert.ok(out.every((x) => x === 123.456));

      const a = new Float64Array(32);
      const b = new Float64Array(32);
      ks.processBlock(null, a);
      ksExpected.processBlock(null, b);
      assert.deepEqual(a, b);
    }
  });

  it("Fuzz: CWE-20/190/369/400/1321 fuzzing fails closed with SynthError", () => {
    const report = fuzzTarget(
      [new Uint8Array([0, 1, 2, 3]), new Uint8Array([255, 254, 128, 7])],
      { maxIterations: 150, seed: 0x5e03_f022n, maxInputLen: 32 },
      (input: Uint8Array, cov: CoverageBitmap): FuzzOutcome => {
        const b0 = input[0] ?? 0;
        const b1 = input[1] ?? 0;
        const b2 = input[2] ?? 0;
        const srProbe =
          b0 === 255
            ? Number.NaN
            : b0 === 254
              ? Number.POSITIVE_INFINITY
              : b0 === 253
                ? 0.0
                : b0 === 252
                  ? -5e-324
                  : b0 === 251
                    ? 1.0e100
                    : 48_000.0;
        const freqProbe = b1 === 255 ? 0.0 : b1 === 254 ? 24_000.0 : b1 === 253 ? Number.NaN : 220.0;
        const dampProbe = b2 === 255 ? 1.0 : b2 === 254 ? -1.0 : b2 === 253 ? Number.NaN : 0.995;

        try {
          cov.recordEdge(1);
          const ks = new KarplusStrongString(srProbe, {
            ...defaultKarplusStrongConfig(),
            frequencyHz: freqProbe,
            dampingGain: dampProbe,
          });
          const wg = new BidirectionalWaveguide(srProbe, {
            ...defaultBidirectionalWaveguideConfig(),
            frequencyHz: freqProbe,
            bridgeDampingGain: dampProbe,
          });
          const modal = new ModalResonator(srProbe, [
            { freqHz: freqProbe, decaySeconds: 0.5, amplitude: 0.5 },
          ]);
          const gs = new GranularSynth(srProbe, new Float64Array([0.1, -0.2, 0.3, -0.4]), {
            ...defaultGranularConfig(),
            maxGrains: 1 + (b1 % 16),
          });

          const buf = new Float64Array(16);
          const out = new Float64Array(16);
          const r = new Float64Array(16);
          ks.processBlock(buf, out);
          wg.processBlock(buf, out);
          modal.processBlock(buf, out);
          gs.renderBlock(out, r);
          cov.recordEdge(2);
          return { status: "pass" };
        } catch (err) {
          if (err instanceof SynthError) {
            cov.recordEdge(3);
            return { status: "pass" };
          }
          return {
            status: "crash",
            kind: err instanceof Error ? err.name : "UnknownError",
            frames: ["fuzzSyn03"],
          };
        }
      },
    );
    assert.equal(report.clean, true);
    assert.equal(report.crashes.length, 0);
  });
});
