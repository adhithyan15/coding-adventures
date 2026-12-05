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
  FmVoice,
  FmWavetableSynth,
  LfoWaveform,
  MAX_DX7_ALGORITHMS,
  NUM_OPERATORS,
  SUBNORMAL_THRESHOLD,
  SampleInterpolation,
  StealPolicy,
  SynthError,
  VoiceAllocator,
  WavetableBank,
  WavetableVoiceState,
  customFmRouting,
  defaultFmOperatorConfig,
  defaultFmPatchConfig,
  defaultSynthConfig,
  dx7Routing,
  freqFixedHz,
  freqRatio,
} from "../src/index.js";

function rngUnit(rng: SplitMix64): number {
  return Number(rng.nextU64() >> 11n) / Number(1n << 53n);
}

function rngBipolar(rng: SplitMix64): number {
  return rngUnit(rng) * 2.0 - 1.0;
}

function assertCleanSample(x: number, ctx: string): void {
  assert.ok(Number.isFinite(x), `${ctx}: non-finite sample ${x}`);
  assert.ok(
    x === 0.0 || Math.abs(x) >= SUBNORMAL_THRESHOLD,
    `${ctx}: subnormal ${x}`,
  );
  if (x === 0.0) {
    assert.ok(!Object.is(x, -0.0), `${ctx}: -0.0 emitted`);
  }
}

describe("Property-Based Tests (SplitMix64) & Fuzzing for synth-fm-wavetable (SYN02)", () => {
  it("PBT: random FM patches remain finite, bounded, and subnormal-free", () => {
    const verdict = checkProperty(
      0x5359_4e30_3246_4d01n,
      { numTests: 80 },
      (rng) => {
        const sr = 8_000.0 + rngUnit(rng) * (384_000.0 - 8_000.0);
        const useCustom = (rng.nextU64() & 3n) === 0n;
        const routing = useCustom
          ? (() => {
              const matrix: number[][] = Array.from({ length: NUM_OPERATORS }, () => [0, 0, 0, 0, 0, 0]);
              const carrierWeights: number[] = [];
              const feedback: number[] = [];
              for (let i = 0; i < NUM_OPERATORS; i++) {
                carrierWeights.push((rng.nextU64() & 1n) === 0n ? rngUnit(rng) : 0.0);
                feedback.push(rngBipolar(rng));
                for (let j = 0; j < NUM_OPERATORS; j++) {
                  if (i !== j && rng.bounded(3) === 0) {
                    matrix[i][j] = rngBipolar(rng) * 16.0;
                  }
                }
              }
              return customFmRouting({ matrix, carrierWeights, feedback });
            })()
          : dx7Routing(1 + rng.bounded(MAX_DX7_ALGORITHMS));

        const operators = Array.from({ length: NUM_OPERATORS }, () => ({
          ...defaultFmOperatorConfig(),
          freqMode:
            (rng.nextU64() & 3n) === 0n
              ? freqFixedHz(rngUnit(rng) * 20_000.0)
              : freqRatio(rngUnit(rng) * 16.0),
          detuneCents: rngBipolar(rng) * 1200.0,
          level: rngUnit(rng),
          modIndex: rngUnit(rng) * 16.0,
          velocitySensitivity: rngUnit(rng),
          keyRateScaling: rngUnit(rng),
          envelope: {
            delaySeconds: rngUnit(rng) * 0.005,
            attackSeconds: rngUnit(rng) * 0.02,
            decay1Seconds: rngUnit(rng) * 0.03,
            breakLevel: rngUnit(rng),
            decay2Seconds: rngUnit(rng) * 0.03,
            sustainLevel: rngUnit(rng),
            releaseSeconds: rngUnit(rng) * 0.02,
          },
        }));

        const patch = {
          routing,
          feedback: rngBipolar(rng),
          operators,
        };
        const note = rng.bounded(128);
        const vel = rngUnit(rng);
        const noteHz = 20.0 + rngUnit(rng) * 15_000.0;
        const modScale = rngUnit(rng) * 2.0;
        return { sr, patch, note, vel, noteHz, modScale };
      },
      ({ sr, patch, note, vel, noteHz, modScale }) => {
        const voice = new FmVoice(sr, patch);
        voice.noteOn(note, patch);
        for (let sIdx = 0; sIdx < 128; sIdx++) {
          if (sIdx === 80) {
            voice.noteOff();
          }
          const out = voice.processSample(noteHz, vel, modScale, patch);
          assertCleanSample(out, `FM sample ${sIdx}`);
          if (Math.abs(out) > 1.0 + 1.0e-12) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: random wavetable banks and unison stay bounded and finite", () => {
    const validLens = [64, 128, 256, 512, 1024];
    const verdict = checkProperty(
      0x5359_4e30_3257_5402n,
      { numTests: 40 },
      (rng) => {
        const numFrames = 1 + rng.bounded(8);
        const frameLen = validLens[rng.bounded(validLens.length)];
        const frames: Float64Array[] = [];
        for (let f = 0; f < numFrames; f++) {
          const buf = new Float64Array(frameLen);
          for (let i = 0; i < frameLen; i++) {
            buf[i] = rngBipolar(rng);
          }
          frames.push(buf);
        }
        const sr = 8_000.0 + rngUnit(rng) * 184_000.0;
        const cfg = {
          wtPos: rngUnit(rng),
          interpolation:
            (rng.nextU64() & 1n) === 0n
              ? SampleInterpolation.Linear
              : SampleInterpolation.CubicHermite,
          unisonVoices: 1 + rng.bounded(8),
          unisonDetuneCents: rngUnit(rng) * 100.0,
          stereoSpread: rngUnit(rng),
          phaseDistortion: rngUnit(rng),
          wavefoldDrive: 1.0 + rngUnit(rng) * 15.0,
          wavefoldMix: rngUnit(rng),
          spectralTilt: rngBipolar(rng),
        };
        const noteHz = 20.0 + rngUnit(rng) * (0.6 * sr);
        const wtMod = rngBipolar(rng) * 0.5;
        return { frames, sr, cfg, noteHz, wtMod };
      },
      ({ frames, sr, cfg, noteHz, wtMod }) => {
        const bank = WavetableBank.fromFrames(frames);
        const wt = new WavetableVoiceState(sr);
        wt.noteOn(cfg.unisonVoices);
        for (let sIdx = 0; sIdx < 128; sIdx++) {
          const [l, r] = wt.processSample(bank, cfg, noteHz, wtMod);
          assertCleanSample(l, `WT L[${sIdx}]`);
          assertCleanSample(r, `WT R[${sIdx}]`);
          if (Math.abs(l) > 4.0 || Math.abs(r) > 4.0) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: VoiceAllocator invariants and per-channel MPE isolation under all steal policies", () => {
    const rng = new SplitMix64(0x5359_4e30_3256_4f03n);
    const policies = [
      StealPolicy.Oldest,
      StealPolicy.Quietest,
      StealPolicy.Lowest,
      StealPolicy.Highest,
    ];

    for (const policy of policies) {
      const maxV = 1 + rng.bounded(32);
      const alloc = new VoiceAllocator(maxV, policy);
      const expectedBend = new Float64Array(16);
      const expectedCc74 = new Float64Array(16).fill(0.5);

      for (let step = 0; step < 500; step++) {
        const ch = rng.bounded(16);
        const note = rng.bounded(128);
        const op = rng.bounded(6);
        if (op === 0 || op === 1) {
          const vel = rngUnit(rng);
          const out = alloc.allocate(ch, note, vel);
          assert.ok(out.slot < maxV);
          const slot = alloc.slots()[out.slot];
          assert.equal(slot.channel, ch);
          assert.equal(slot.pitchBendSemitones, expectedBend[ch]);
          assert.equal(slot.cc74, expectedCc74[ch]);
        } else if (op === 2) {
          alloc.releaseNote(ch, note);
        } else if (op === 3) {
          const bend = rngBipolar(rng) * 96.0;
          alloc.setChannelPitchBend(ch, bend);
          expectedBend[ch] = bend === 0.0 || Math.abs(bend) < SUBNORMAL_THRESHOLD ? 0.0 : bend;
        } else if (op === 4) {
          const cc = rngUnit(rng);
          alloc.setChannelCc74(ch, cc);
          expectedCc74[ch] = cc === 0.0 || Math.abs(cc) < SUBNORMAL_THRESHOLD ? 0.0 : cc;
        } else {
          const slotIdx = rng.bounded(maxV);
          const lvl = rngUnit(rng);
          alloc.setAmpLevel(slotIdx, lvl);
        }
        assert.ok(alloc.activeCount() <= maxV, `step ${step}: activeCount exceeded maxVoices`);
      }
    }
  });

  it("PBT: FmWavetableSynth determinism and transactional error atomicity", () => {
    const rng = new SplitMix64(0x5359_4e30_3253_5904n);
    const waveforms = [LfoWaveform.Sine, LfoWaveform.Triangle, LfoWaveform.Saw, LfoWaveform.Square];

    for (let trial = 0; trial < 20; trial++) {
      const sr = 44_100.0 + rngUnit(rng) * 51_900.0;
      const cfg = {
        ...defaultSynthConfig(),
        maxVoices: 1 + rng.bounded(16),
        fmMix: rngUnit(rng),
        wtMix: rngUnit(rng),
        masterGain: rngUnit(rng) * 2.0,
        softClip: (rng.nextU64() & 1n) === 0n,
        lfo: {
          waveform: waveforms[rng.bounded(4)],
          rateHz: rngUnit(rng) * 20.0,
          initialPhase: rngUnit(rng),
        },
      };

      const synthA = FmWavetableSynth.create(sr, cfg);
      const synthB = FmWavetableSynth.create(sr, cfg);

      for (let step = 0; step < 20; step++) {
        const ch = rng.bounded(16);
        const note = 24 + rng.bounded(72);
        const vel = 0.1 + rngUnit(rng) * 0.9;
        if (step % 3 === 2) {
          synthA.noteOff(ch, note);
          synthB.noteOff(ch, note);
        } else {
          synthA.noteOn(ch, note, vel);
          synthB.noteOn(ch, note, vel);
        }

        const blkLen = 1 + rng.bounded(256);
        const la = new Float64Array(blkLen);
        const ra = new Float64Array(blkLen);
        const lb = new Float64Array(blkLen);
        const rb = new Float64Array(blkLen);

        synthA.renderBlock(la, ra);
        synthB.renderBlock(lb, rb);

        assert.deepEqual(la, lb, `trial ${trial} step ${step}: L determinism mismatch`);
        assert.deepEqual(ra, rb, `trial ${trial} step ${step}: R determinism mismatch`);

        for (let i = 0; i < blkLen; i++) {
          assertCleanSample(la[i], `PBT synth trial ${trial} step ${step} L[${i}]`);
          assertCleanSample(ra[i], `PBT synth trial ${trial} step ${step} R[${i}]`);
        }

        const badL = new Float64Array(17).fill(123.0);
        const badR = new Float64Array(16).fill(456.0);
        assert.throws(() => synthA.renderBlock(badL, badR), SynthError);
        assert.ok(badL.every((v) => v === 123.0));
        assert.ok(badR.every((v) => v === 456.0));
        assert.deepEqual(synthA.voiceSlots(), synthB.voiceSlots());
      }
    }
  });

  it("Fuzz: CWE-20/190/369/400/1321 fuzzing fails closed with SynthError", () => {
    const report = fuzzTarget(
      [new Uint8Array([0, 1, 2, 3]), new Uint8Array([255, 254, 128, 7])],
      { maxIterations: 150, seed: 0x5359_4e30_32f0n, maxInputLen: 32 },
      (input: Uint8Array, cov: CoverageBitmap): FuzzOutcome => {
        const b0 = input[0] ?? 0;
        const b1 = input[1] ?? 0;
        const b2 = input[2] ?? 0;
        const b3 = input[3] ?? 0;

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
                    ? 7_999.0
                    : 48_000.0;
        const voicesProbe = b1 === 255 ? 0 : b1 === 254 ? 65 : b1 === 253 ? 1.5 : 1 + (b1 % 8);
        const algProbe = b2 === 255 ? 0 : b2 === 254 ? 33 : 1 + (b2 % 32);
        const chProbe = b3 % 20;

        try {
          cov.recordEdge(1);
          const cfg = {
            ...defaultSynthConfig(),
            maxVoices: voicesProbe,
            fmPatch: {
              ...defaultFmPatchConfig(),
              routing: dx7Routing(algProbe),
            },
          };
          const synth = FmWavetableSynth.create(srProbe, cfg);
          synth.noteOn(chProbe, b1 % 140, 0.8);
          const l = new Float64Array(32);
          const r = new Float64Array(32);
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
            frames: ["fuzzSyn02"],
          };
        }
      },
    );
    assert.equal(report.clean, true);
    assert.equal(report.crashes.length, 0);
  });
});
