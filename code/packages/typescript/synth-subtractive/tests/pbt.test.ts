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
  FilterKind,
  FilterMode,
  LadderFilter,
  LfoWaveform,
  MAX_UNISON,
  MAX_VOICES,
  OscWaveform,
  PolyBlepOscillator,
  SUBNORMAL_THRESHOLD,
  StealPolicy,
  SubtractiveSynth,
  SynthError,
  VoiceAllocator,
  ZdfSvfFilter,
  defaultAdsrConfig,
  defaultLfoConfig,
  defaultPolyBlepOscConfig,
  defaultSubtractiveSynthConfig,
} from "../src/index.js";

function rngUnit(rng: SplitMix64): number {
  return Number(rng.nextU64() >> 11n) / Number(1n << 53n);
}

function rngRange(rng: SplitMix64, min: number, max: number): number {
  return min + (max - min) * rngUnit(rng);
}

function assertHygienic(v: number): void {
  assert.ok(Number.isFinite(v), `non-finite sample ${v}`);
  assert.ok(v === 0.0 || Math.abs(v) >= SUBNORMAL_THRESHOLD, `subnormal sample ${v}`);
  assert.ok(!Object.is(v, -0.0), "negative zero emitted");
}

describe("Property-Based Tests (SplitMix64) & Fuzzing for synth-subtractive (SYN01)", () => {
  it("PBT: PolyBlepOscillator is deterministic, bounded, and FTZ-hygienic", () => {
    const waveforms = [
      OscWaveform.Saw,
      OscWaveform.Square,
      OscWaveform.Triangle,
      OscWaveform.Sine,
      OscWaveform.SubOsc,
      OscWaveform.Noise,
    ];

    const verdict = checkProperty(
      0x5359_4e30_3101_0001n,
      { numTests: 64 },
      (rng) => {
        const sr = rngRange(rng, 8_000.0, 192_000.0);
        const wf = waveforms[rng.bounded(waveforms.length)];
        const freqHz = rngRange(rng, 20.0, 0.45 * sr);
        const dutyCycle = rngRange(rng, 0.05, 0.95);
        const unisonVoices = 1 + rng.bounded(MAX_UNISON);
        const detuneCents = rngRange(rng, 0.0, 1200.0);
        const stereoSpread = rngRange(rng, 0.0, 1.0);
        const seed = rng.nextU64();
        const frames = 16 + rng.bounded(241);
        return {
          sr,
          cfg: {
            waveform: wf,
            freqHz,
            dutyCycle,
            unisonVoices,
            detuneCents,
            stereoSpread,
            seed,
          },
          frames,
        };
      },
      ({ sr, cfg, frames }) => {
        const a = new PolyBlepOscillator(sr, cfg);
        const b = new PolyBlepOscillator(sr, cfg);
        const al = new Float64Array(frames);
        const ar = new Float64Array(frames);
        const bl = new Float64Array(frames);
        const br = new Float64Array(frames);
        a.renderStereoBlock(al, ar);
        b.renderStereoBlock(bl, br);

        for (let i = 0; i < frames; i++) {
          if (al[i] !== bl[i] || ar[i] !== br[i]) return false;
          assertHygienic(al[i]);
          assertHygienic(ar[i]);
          if (Math.abs(al[i]) > 1.5 || Math.abs(ar[i]) > 1.5) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: ZdfSvfFilter Lyapunov passive decay and bounded output under dynamic modulation", () => {
    const rng = new SplitMix64(0x5359_4e30_3102_0002n);
    const modes = [
      FilterMode.Lowpass,
      FilterMode.Highpass,
      FilterMode.Bandpass,
      FilterMode.Notch,
    ];

    for (let trial = 0; trial < 64; trial++) {
      const sr = rngRange(rng, 1_000.0, 192_000.0);
      const mode = modes[rng.bounded(4)];
      const fc = rngRange(rng, 20.0, 0.45 * sr);
      const res = rngRange(rng, 0.0, 0.995);
      const drive = rngRange(rng, 0.1, 10.0);

      const svf = new ZdfSvfFilter(sr, { mode, cutoffHz: fc, resonance: res, drive });
      assert.ok(svf.gCoeff >= SUBNORMAL_THRESHOLD);

      for (let i = 0; i < 32; i++) {
        const pick = rng.bounded(4);
        const x =
          pick === 0
            ? Number.MAX_VALUE
            : pick === 1
              ? -Number.MAX_VALUE
              : pick === 2
                ? rngRange(rng, -1.0, 1.0)
                : 1.0e-312;
        const y = svf.processSample(x);
        assertHygienic(y);
      }

      let prevE = svf.totalEnergySq();
      for (let step = 0; step < 128; step++) {
        if (step % 7 === 0) {
          svf.setCutoff(rngRange(rng, 20.0, 0.45 * sr));
        }
        const y = svf.processSample(0.0);
        assertHygienic(y);
        const e = svf.totalEnergySq();
        assert.ok(Number.isFinite(e));
        assert.ok(e <= prevE + 1.0e-12 * Math.max(prevE, 1.0));
        prevE = e;
      }
    }
  });

  it("PBT: LadderFilter stability across all modes and extreme inputs", () => {
    const rng = new SplitMix64(0x5359_4e30_3103_0003n);
    const modes = [
      FilterMode.Lowpass,
      FilterMode.Highpass,
      FilterMode.Bandpass,
      FilterMode.Notch,
    ];

    for (let trial = 0; trial < 64; trial++) {
      const sr = rngRange(rng, 1_000.0, 192_000.0);
      const mode = modes[rng.bounded(4)];
      const fc = rngRange(rng, 20.0, 0.45 * sr);
      const res = rngRange(rng, 0.0, 0.99);
      const drive = rngRange(rng, 0.1, 10.0);

      const ladder = new LadderFilter(sr, { mode, cutoffHz: fc, resonance: res, drive });
      assert.ok(ladder.gCoeff >= SUBNORMAL_THRESHOLD);

      for (let i = 0; i < 64; i++) {
        const pick = rng.bounded(4);
        const x =
          pick === 0
            ? Number.MAX_VALUE
            : pick === 1
              ? -Number.MAX_VALUE
              : pick === 2
                ? rngRange(rng, -2.0, 2.0)
                : -1.0e-315;
        const y = ladder.processSample(x);
        assertHygienic(y);
        assert.ok(Math.abs(y) < 1.0e4);
      }

      const startE = ladder.totalEnergySq();
      for (let i = 0; i < 4096; i++) {
        const y = ladder.processSample(0.0);
        assertHygienic(y);
      }
      const endE = ladder.totalEnergySq();
      assert.ok(endE <= startE + 1.0e-12);
    }
  });

  it("PBT: VoiceAllocator invariants across all steal policies", () => {
    const rng = new SplitMix64(0x5359_4e30_3104_0004n);
    const policies = [
      StealPolicy.Oldest,
      StealPolicy.Quietest,
      StealPolicy.Lowest,
      StealPolicy.Highest,
    ];

    for (const policy of policies) {
      for (let trial = 0; trial < 16; trial++) {
        const maxV = 1 + rng.bounded(MAX_VOICES);
        const alloc = new VoiceAllocator(maxV, policy);

        for (let step = 0; step < 200; step++) {
          const ch = rng.bounded(16);
          const note = rng.bounded(128);
          if (rngUnit(rng) < 0.7) {
            const vel = rngRange(rng, 0.05, 1.0);
            const [idx] = alloc.allocate(ch, note, vel);
            alloc.setAmpLevel(idx, rngRange(rng, 0.0, 1.0));
          } else {
            const released = alloc.release(ch, note);
            for (const idx of released) {
              if (rngUnit(rng) < 0.5) {
                alloc.markIdle(idx);
              }
            }
          }
          assert.ok(alloc.activeCount <= maxV);
        }
      }
    }
  });

  it("PBT: SubtractiveSynth MPE and chunk-partition invariance", () => {
    const rng = new SplitMix64(0x5359_4e30_3105_0005n);
    const kinds = [FilterKind.ZdfSvf, FilterKind.Ladder];
    const lfoWaves = [
      LfoWaveform.Sine,
      LfoWaveform.Triangle,
      LfoWaveform.Saw,
      LfoWaveform.Square,
      LfoWaveform.SampleAndHold,
    ];

    for (let trial = 0; trial < 24; trial++) {
      const sr = rngRange(rng, 22_050.0, 96_000.0);
      const kind = kinds[rng.bounded(2)];
      const cfg = {
        ...defaultSubtractiveSynthConfig(),
        maxVoices: 2 + rng.bounded(15),
        osc1Waveform: OscWaveform.Saw,
        osc2Waveform: OscWaveform.Square,
        unisonVoices: 1 + rng.bounded(4),
        filterKind: kind,
        filterCutoffHz: rngRange(rng, 100.0, 0.4 * sr),
        filterResonance: rngRange(rng, 0.0, 0.9),
        lfoConfig: {
          ...defaultLfoConfig(),
          waveform: lfoWaves[rng.bounded(5)],
          rateHz: rngRange(rng, 0.1, 20.0),
          bipolar: true,
          seed: rng.nextU64(),
        },
        ampAdsr: {
          ...defaultAdsrConfig(),
          attackSeconds: 0.002,
          decaySeconds: 0.05,
          sustainLevel: 0.7,
          releaseSeconds: 0.05,
        },
      };

      const whole = new SubtractiveSynth(sr, cfg);
      const chunked = new SubtractiveSynth(sr, cfg);

      for (let ch = 0; ch < 3; ch++) {
        const note = 36 + rng.bounded(49);
        const vel = rngRange(rng, 0.2, 1.0);
        const bend = rngRange(rng, -96.0, 96.0);
        const cc74 = rngRange(rng, 0.0, 1.0);
        const at = rngRange(rng, 0.0, 1.0);
        for (const s of [whole, chunked]) {
          s.noteOn(ch, note, vel);
          s.setPitchBend(ch, bend);
          s.setCc74(ch, cc74);
          s.setAftertouch(ch, at);
        }
      }

      const total = 256;
      const split = 1 + rng.bounded(total - 1);
      const wl = new Float64Array(total);
      const wr = new Float64Array(total);
      const cl = new Float64Array(total);
      const cr = new Float64Array(total);

      whole.renderBlock(wl, wr);
      chunked.renderBlock(cl.subarray(0, split), cr.subarray(0, split));
      chunked.renderBlock(cl.subarray(split), cr.subarray(split));

      for (let i = 0; i < total; i++) {
        assert.equal(wl[i], cl[i]);
        assert.equal(wr[i], cr[i]);
        assertHygienic(wl[i]);
        assertHygienic(wr[i]);
      }
    }
  });

  it("Fuzz: CWE-20/190/369/400/1321 fuzzing fails closed with SynthError", () => {
    const report = fuzzTarget(
      [new Uint8Array([0, 1, 2, 3]), new Uint8Array([255, 254, 128, 7])],
      { maxIterations: 150, seed: 0x5359_4e30_f022n, maxInputLen: 32 },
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
                    ? 1e100
                    : 48_000.0;
        const unisonProbe = b1 === 255 ? 0 : b1 === 254 ? 9 : b1 === 253 ? 1.5 : 1 + (b1 % 4);
        const dutyProbe = b2 === 255 ? 0.0 : b2 === 254 ? -5e-324 : 0.5;

        try {
          cov.recordEdge(1);
          const osc = new PolyBlepOscillator(srProbe, {
            ...defaultPolyBlepOscConfig(),
            unisonVoices: unisonProbe,
            dutyCycle: dutyProbe,
          });
          const synth = new SubtractiveSynth(srProbe, {
            ...defaultSubtractiveSynthConfig(),
            maxVoices: unisonProbe,
            unisonVoices: unisonProbe,
          });
          synth.noteOn(b1 % 16, b2 % 128, 0.8);
          const l = new Float64Array(8);
          const r = new Float64Array(8);
          osc.renderStereoBlock(l, r);
          synth.renderBlock(l, r);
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
            frames: ["fuzzSyn01"],
          };
        }
      },
    );
    assert.equal(report.clean, true);
    assert.equal(report.crashes.length, 0);
  });
});
