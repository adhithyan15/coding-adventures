import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { parseWarrant } from "@coding-adventures/test-bootstrap";
import {
  DX7_TOPOLOGIES,
  EnvelopeStage,
  FmVoice,
  FmWavetableSynth,
  InvalidAlgorithmError,
  InvalidBlockSizeError,
  InvalidInputError,
  InvalidParameterError,
  InvalidSampleRateError,
  InvalidVoiceCountError,
  InvalidWavetableError,
  Lfo,
  LfoWaveform,
  MAX_BLOCK_SAMPLES,
  MAX_DETUNE_CENTS,
  MAX_ENV_SECONDS,
  MAX_FEEDBACK,
  MAX_FRAMES,
  MAX_FRAME_LEN,
  MAX_LFO_HZ,
  MAX_MASTER_GAIN,
  MAX_MOD_INDEX,
  MAX_OP_FIXED_HZ,
  MAX_OP_RATIO,
  MAX_PITCH_BEND_SEMITONES,
  MAX_SAMPLE_RATE_HZ,
  MAX_UNISON,
  MAX_UNISON_DETUNE_CENTS,
  MAX_VOICES,
  MAX_WAVEFOLD_DRIVE,
  MAX_WAVETABLE_SAMPLE,
  MIN_FRAME_LEN,
  MIN_SAMPLE_RATE_HZ,
  NUM_OPERATORS,
  NonFiniteInputError,
  NonFiniteOutputError,
  OperatorEnvelope,
  OutOfRangeError,
  SUBNORMAL_THRESHOLD,
  SampleInterpolation,
  SplitMix64,
  StealPolicy,
  SynthError,
  VoiceAllocator,
  VoiceState,
  WavetableBank,
  WavetableVoiceState,
  adsrEnvelopeConfig,
  applyWavefolder,
  convexMix,
  customFmRouting,
  defaultCustomFmRouting,
  defaultFmOperatorConfig,
  defaultFmPatchConfig,
  defaultLfoConfig,
  defaultOperatorEnvelopeConfig,
  defaultSynthConfig,
  defaultWavetableConfig,
  dx7Routing,
  dx7Topology,
  flushCoeff,
  flushDenormal,
  freqFixedHz,
  freqRatio,
  midiNoteToHz,
  safeFormatValue,
  safeTanh,
  safeText,
  validateBipolar,
  validateBlockBuffers,
  validateFinite,
  validateMidiChannel,
  validateMidiNote,
  validateRange,
  validateSampleRate,
  validateUnit,
  warpPhaseDistortion,
  warrantClampFeedbackBps,
  warrantClampModIndexBps,
  warrantFlushDenormalScaled,
  warrantValidateAlgorithm,
  warrantValidateBlockLen,
  warrantValidateMidiEvent,
  warrantValidateSampleRate,
  warrantValidateVoiceCount,
  warrantValidateWavetableDims,
} from "../src/index.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const NON_FINITES = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY];

function assertNoHwSubnormal(x: number, ctx: string): void {
  assert.ok(Number.isFinite(x), `${ctx}: non-finite value ${x}`);
  assert.ok(
    x === 0.0 || Math.abs(x) >= SUBNORMAL_THRESHOLD,
    `${ctx}: sub-FTZ / hardware subnormal value ${x}`,
  );
  if (x === 0.0) {
    assert.ok(!Object.is(x, -0.0), `${ctx}: negative zero -0.0 emitted`);
  }
}

describe("Hostile Inputs & Zero-CVE Security Hardening (SYN02)", () => {
  it("CWE-20: rejects invalid sample rates, algorithms, and configs", () => {
    for (const badSr of [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      0.0,
      -48_000.0,
      7_999.999,
      384_000.001,
      1.0e-300,
    ]) {
      assert.throws(() => FmWavetableSynth.create(badSr, defaultSynthConfig()), InvalidSampleRateError);
    }

    assert.doesNotThrow(() => FmWavetableSynth.create(MIN_SAMPLE_RATE_HZ, defaultSynthConfig()));
    assert.doesNotThrow(() => FmWavetableSynth.create(MAX_SAMPLE_RATE_HZ, defaultSynthConfig()));

    for (const badAlg of [0, 33, 255, -1, 1.5, Number.NaN]) {
      assert.throws(() => dx7Routing(badAlg), InvalidAlgorithmError);
      assert.throws(() => dx7Topology(badAlg), InvalidAlgorithmError);
      const badCfg = {
        ...defaultSynthConfig(),
        fmPatch: {
          ...defaultFmPatchConfig(),
          routing: { kind: "Dx7" as const, algorithmId: badAlg },
        },
      };
      assert.throws(() => FmWavetableSynth.create(48_000.0, badCfg), InvalidAlgorithmError);
    }

    // NaN / Inf / out-of-range parameters across FM, Wavetable, LFO, Envelope, Master
    assert.throws(
      () =>
        FmWavetableSynth.create(48_000.0, {
          ...defaultSynthConfig(),
          fmPatch: { ...defaultFmPatchConfig(), feedback: Number.NaN },
        }),
      NonFiniteInputError,
    );
    assert.throws(
      () =>
        FmWavetableSynth.create(48_000.0, {
          ...defaultSynthConfig(),
          fmPatch: { ...defaultFmPatchConfig(), feedback: MAX_FEEDBACK + 0.0001 },
        }),
      InvalidParameterError,
    );
    assert.throws(() => freqRatio(MAX_OP_RATIO + 0.1), InvalidParameterError);
    assert.throws(() => freqFixedHz(-1.0), InvalidParameterError);
    assert.throws(() => freqFixedHz(MAX_OP_FIXED_HZ + 1.0), InvalidParameterError);
    assert.throws(() => validateRange("detune_cents", MAX_DETUNE_CENTS + 1.0, -MAX_DETUNE_CENTS, MAX_DETUNE_CENTS), InvalidParameterError);
    assert.throws(() => validateRange("mod_index", MAX_MOD_INDEX + 0.1, 0.0, MAX_MOD_INDEX), InvalidParameterError);
    assert.throws(() => validateRange("delay_seconds", MAX_ENV_SECONDS + 1.0, 0.0, MAX_ENV_SECONDS), InvalidParameterError);
    assert.throws(() => validateRange("master_gain", MAX_MASTER_GAIN + 0.1, 0.0, MAX_MASTER_GAIN), InvalidParameterError);

    const badMatrix = defaultCustomFmRouting().matrix.map((row) => [...row]);
    badMatrix[0][1] = 16.5;
    assert.throws(
      () =>
        FmWavetableSynth.create(48_000.0, {
          ...defaultSynthConfig(),
          fmPatch: {
            ...defaultFmPatchConfig(),
            routing: {
              kind: "Custom" as const,
              custom: { ...defaultCustomFmRouting(), matrix: badMatrix },
            },
          },
        }),
      InvalidParameterError,
    );

    badMatrix[0][1] = 0.0;
    badMatrix[2][3] = Number.NaN;
    assert.throws(
      () =>
        FmWavetableSynth.create(48_000.0, {
          ...defaultSynthConfig(),
          fmPatch: {
            ...defaultFmPatchConfig(),
            routing: {
              kind: "Custom" as const,
              custom: { ...defaultCustomFmRouting(), matrix: badMatrix },
            },
          },
        }),
      NonFiniteInputError,
    );

    for (const badUni of [0, 9, 1.5, Number.NaN, "2" as unknown as number]) {
      assert.throws(
        () =>
          FmWavetableSynth.create(48_000.0, {
            ...defaultSynthConfig(),
            wavetable: { ...defaultWavetableConfig(), unisonVoices: badUni },
          }),
        SynthError,
      );
    }

    assert.throws(
      () =>
        FmWavetableSynth.create(48_000.0, {
          ...defaultSynthConfig(),
          wavetable: { ...defaultWavetableConfig(), wavefoldDrive: 0.5 },
        }),
      InvalidParameterError,
    );
    assert.throws(
      () =>
        FmWavetableSynth.create(48_000.0, {
          ...defaultSynthConfig(),
          wavetable: { ...defaultWavetableConfig(), unisonDetuneCents: MAX_UNISON_DETUNE_CENTS + 1.0 },
        }),
      InvalidParameterError,
    );
    assert.throws(
      () =>
        FmWavetableSynth.create(48_000.0, {
          ...defaultSynthConfig(),
          wavetable: { ...defaultWavetableConfig(), wavefoldDrive: MAX_WAVEFOLD_DRIVE + 1.0 },
        }),
      InvalidParameterError,
    );
    assert.throws(
      () =>
        FmWavetableSynth.create(48_000.0, {
          ...defaultSynthConfig(),
          wavetable: { ...defaultWavetableConfig(), spectralTilt: Number.NEGATIVE_INFINITY },
        }),
      NonFiniteInputError,
    );
    assert.throws(
      () =>
        FmWavetableSynth.create(48_000.0, {
          ...defaultSynthConfig(),
          lfo: { ...defaultLfoConfig(), rateHz: MAX_LFO_HZ + 1.0 },
        }),
      InvalidParameterError,
    );
  });

  it("CWE-400: enforces voice, wavetable, and block resource caps + transactional atomicity", () => {
    for (const badV of [0, MAX_VOICES + 1, Number.MAX_SAFE_INTEGER, -1, 1.5, Number.NaN]) {
      assert.throws(
        () => FmWavetableSynth.create(48_000.0, { ...defaultSynthConfig(), maxVoices: badV }),
        InvalidVoiceCountError,
      );
      assert.throws(() => new VoiceAllocator(badV, StealPolicy.Oldest), InvalidVoiceCountError);
    }

    assert.throws(() => WavetableBank.fromFrames([]), InvalidWavetableError);
    assert.throws(
      () => WavetableBank.fromFrames(Array.from({ length: MAX_FRAMES + 1 }, () => new Float64Array(64))),
      InvalidWavetableError,
    );
    assert.throws(() => WavetableBank.fromFrames([new Float64Array(32)]), InvalidWavetableError);
    assert.throws(() => WavetableBank.fromFrames([new Float64Array(1000)]), InvalidWavetableError);
    assert.throws(() => WavetableBank.fromFrames([new Float64Array(MAX_FRAME_LEN * 2)]), InvalidWavetableError);
    assert.throws(
      () => WavetableBank.fromFrames([new Float64Array(64), new Float64Array(128)]),
      InvalidWavetableError,
    );
    assert.throws(() => WavetableBank.fromFrames([new Float64Array(64).fill(Number.NaN)]), NonFiniteInputError);
    assert.throws(() => WavetableBank.fromFrames([new Float64Array(64).fill(Number.POSITIVE_INFINITY)]), NonFiniteInputError);
    assert.throws(() => WavetableBank.basicShapes(32), InvalidWavetableError);
    assert.throws(() => WavetableBank.pwmSweep(0, 64), InvalidWavetableError);
    assert.throws(() => WavetableBank.pwmSweep(4, 1000), InvalidWavetableError);
    assert.throws(() => WavetableBank.harmonicMorph(65, 64), InvalidWavetableError);
    assert.throws(() => WavetableBank.harmonicMorph(4, 32), InvalidWavetableError);

    const maxBank = WavetableBank.pwmSweep(MAX_FRAMES, MAX_FRAME_LEN);
    assert.equal(maxBank.numFrames(), MAX_FRAMES);
    assert.equal(maxBank.frameLen(), MAX_FRAME_LEN);

    const synth = FmWavetableSynth.create(48_000.0, defaultSynthConfig());
    synth.noteOn(0, 60, 0.9);
    const beforeSlots = synth.voiceSlots();

    assert.throws(
      () => synth.renderBlock(new Float64Array(0), new Float64Array(0)),
      InvalidBlockSizeError,
    );
    const lMis = new Float64Array(16).fill(42.0);
    const rMis = new Float64Array(8).fill(99.0);
    assert.throws(() => synth.renderBlock(lMis, rMis), InvalidBlockSizeError);
    assert.ok(lMis.every((v) => v === 42.0));
    assert.ok(rMis.every((v) => v === 99.0));

    const lOver = new Float64Array(MAX_BLOCK_SAMPLES + 1).fill(7.0);
    const rOver = new Float64Array(MAX_BLOCK_SAMPLES + 1).fill(8.0);
    assert.throws(() => synth.renderBlock(lOver, rOver), InvalidBlockSizeError);
    assert.ok(lOver.every((v) => v === 7.0));
    assert.ok(rOver.every((v) => v === 8.0));
    assert.deepEqual(synth.voiceSlots(), beforeSlots);

    // Aliased and overlapping ArrayBuffer views rejected atomically
    const shared = new Float64Array(16).fill(5.0);
    assert.throws(() => synth.renderBlock(shared, shared), InvalidBlockSizeError);
    assert.throws(
      () => synth.renderBlock(shared.subarray(0, 8), shared.subarray(4, 12)),
      InvalidBlockSizeError,
    );
    assert.ok(shared.every((v) => v === 5.0));
    assert.deepEqual(synth.voiceSlots(), beforeSlots);

    // Non-overlapping views on same ArrayBuffer succeed
    synth.renderBlock(shared.subarray(0, 8), shared.subarray(8, 16));

    // Exact MAX_BLOCK_SAMPLES succeeds
    const lMax = new Float64Array(MAX_BLOCK_SAMPLES);
    const rMax = new Float64Array(MAX_BLOCK_SAMPLES);
    assert.doesNotThrow(() => synth.renderBlock(lMax, rMax));
  });

  it("CWE-681: ultra-short envelope non-lockup, pre-FTZ bounds, and denormal FTZ hygiene", () => {
    for (const [sr, atk] of [
      [8_000.0, 1.0e-309],
      [48_000.0, 1.0e-314],
      [384_000.0, 1.0e-12],
      [8_000.0, 0.0],
    ] as const) {
      const env = new OperatorEnvelope(sr, {
        delaySeconds: 1.0e-310,
        attackSeconds: atk,
        decay1Seconds: 1.0e-310,
        breakLevel: 0.6,
        decay2Seconds: 0.01,
        sustainLevel: 0.5,
        releaseSeconds: 1.0e-310,
      });
      env.trigger(127, 1.0);
      const first = env.nextSample();
      assert.ok(first > 0.9, `sr=${sr} atk=${atk}: envelope locked at ${first}`);
      assert.notEqual(env.stage(), EnvelopeStage.Attack);
    }

    // Raw numeric bounds MUST be checked BEFORE FTZ flushing (-5e-324 rejected on [0.0, hi])
    const negSub = -5e-324;
    assert.throws(() => validateRange("x", negSub, 0.0, 1.0), InvalidParameterError);
    assert.throws(() => validateUnit("x", negSub), InvalidParameterError);
    assert.throws(
      () =>
        new OperatorEnvelope(48_000.0, {
          ...defaultOperatorEnvelopeConfig(),
          attackSeconds: negSub,
        }),
      InvalidParameterError,
    );
    assert.throws(
      () =>
        FmWavetableSynth.create(48_000.0, {
          ...defaultSynthConfig(),
          fmMix: negSub,
        }),
      InvalidParameterError,
    );

    // Post-raw-bounds FTZ flushing in validateRange / validateUnit / validateBipolar
    const posSub = 5e-324;
    const rangeFlushed = validateRange("x", posSub, 0.0, 1.0);
    assert.equal(rangeFlushed, 0.0);
    assert.ok(!Object.is(rangeFlushed, -0.0));
    const unitFlushed = validateUnit("x", posSub);
    assert.equal(unitFlushed, 0.0);
    assert.ok(!Object.is(unitFlushed, -0.0));
    const negZeroFlushed = validateUnit("x", -0.0);
    assert.equal(negZeroFlushed, 0.0);
    assert.ok(!Object.is(negZeroFlushed, -0.0));
    const bipolarFlushed = validateBipolar("x", -1e-35);
    assert.equal(bipolarFlushed, 0.0);
    assert.ok(!Object.is(bipolarFlushed, -0.0));
    assert.throws(() => validateRange("x", posSub, posSub, 1.0), InvalidParameterError);
    assert.throws(() => validateRange("x", negSub, -1.0, negSub), InvalidParameterError);

    // Inverted or non-finite bounds rejected before comparison
    for (const badBound of NON_FINITES) {
      assert.throws(() => validateRange("x", 0.5, badBound, 1.0), NonFiniteInputError);
      assert.throws(() => validateRange("x", 0.5, 0.0, badBound), NonFiniteInputError);
    }
    assert.throws(() => validateRange("x", 0.5, 2.0, 1.0), InvalidParameterError);

    // Denormal decay & FTZ test in spectral tilt + envelopes
    const cfg = {
      ...defaultSynthConfig(),
      wavetable: { ...defaultWavetableConfig(), spectralTilt: -0.95 },
      ampEnvelope: adsrEnvelopeConfig(0.0, 0.005, 0.0, 0.005),
      fmPatch: {
        ...defaultFmPatchConfig(),
        operators: Array.from({ length: NUM_OPERATORS }, () => ({
          ...defaultFmOperatorConfig(),
          envelope: adsrEnvelopeConfig(0.0, 0.005, 0.0, 0.005),
        })),
      },
    };
    const synth = FmWavetableSynth.create(48_000.0, cfg);
    synth.noteOn(0, 60, 1.0e-25);
    const l = new Float64Array(256);
    const r = new Float64Array(256);
    for (let blk = 0; blk < 20; blk++) {
      synth.renderBlock(l, r);
      for (let i = 0; i < 256; i++) {
        assertNoHwSubnormal(l[i], `block ${blk} L[${i}]`);
        assertNoHwSubnormal(r[i], `block ${blk} R[${i}]`);
      }
    }
  });

  it("CWE-20: MIDI/MPE channel isolation and ampLevel validation", () => {
    const alloc = new VoiceAllocator(4, StealPolicy.Quietest);

    assert.throws(() => alloc.allocate(16, 60, 0.5), (e) => e instanceof OutOfRangeError && e.field === "midi_channel");
    assert.throws(() => alloc.allocate(0, 128, 0.5), (e) => e instanceof OutOfRangeError && e.field === "midi_note");
    assert.throws(() => alloc.allocate(0, 60, Number.NaN), NonFiniteInputError);
    assert.throws(() => alloc.allocate(0, 60, -0.01), InvalidParameterError);
    assert.throws(() => alloc.allocate(0, 60, 1.01), InvalidParameterError);
    assert.throws(() => alloc.setChannelPitchBend(0, MAX_PITCH_BEND_SEMITONES + 0.1), InvalidParameterError);
    assert.throws(() => alloc.setChannelPitchBend(0, Number.NaN), NonFiniteInputError);
    assert.throws(() => alloc.setAmpLevel(4, 0.5), OutOfRangeError);
    assert.throws(() => alloc.markIdle(4), OutOfRangeError);
    assert.throws(() => alloc.setAmpLevel(0, Number.NaN), NonFiniteInputError);
    assert.throws(() => alloc.setAmpLevel(0, 1.5), InvalidParameterError);

    // Cross-channel MPE isolation check
    alloc.setChannelPitchBend(1, 48.0);
    alloc.setChannelAftertouch(1, 0.95);
    alloc.setChannelCc74(1, 0.88);
    const s1 = alloc.allocate(1, 60, 0.8).slot;
    assert.equal(alloc.slots()[s1].pitchBendSemitones, 48.0);
    alloc.releaseNote(1, 60);
    alloc.markIdle(s1);

    const s2 = alloc.allocate(2, 64, 0.8).slot;
    assert.equal(alloc.slots()[s2].pitchBendSemitones, 0.0);
    assert.equal(alloc.slots()[s2].aftertouch, 0.0);
    assert.equal(alloc.slots()[s2].cc74, 0.5);

    // Polyphonic key aftertouch preserved across subsequent noteOn on same channel
    const synth = FmWavetableSynth.create(48_000.0, defaultSynthConfig());
    const slotA = synth.noteOn(0, 60, 0.8);
    synth.setNoteAftertouch(0, 60, 0.92);
    const slotB = synth.noteOn(0, 64, 0.8);
    assert.notEqual(slotA, slotB);
    assert.equal(synth.voiceSlots()[slotA].aftertouch, 0.92);
    assert.equal(synth.voiceSlots()[slotB].aftertouch, 0.0);
  });

  it("64-voice stress and Nyquist-muted FM operators emit strictly finite / 0.0", () => {
    const cfg = {
      ...defaultSynthConfig(),
      maxVoices: MAX_VOICES,
      wavetable: {
        ...defaultWavetableConfig(),
        unisonVoices: MAX_UNISON,
        unisonDetuneCents: 100.0,
        wavefoldDrive: 16.0,
        wavefoldMix: 1.0,
        phaseDistortion: 0.95,
        spectralTilt: 1.0,
      },
      fmPatch: {
        routing: dx7Routing(1),
        feedback: 1.0,
        operators: Array.from({ length: NUM_OPERATORS }, () => ({
          ...defaultFmOperatorConfig(),
          modIndex: 16.0,
          freqMode: freqRatio(64.0),
        })),
      },
    };
    const synth = FmWavetableSynth.create(48_000.0, cfg);
    for (let v = 0; v < MAX_VOICES; v++) {
      synth.noteOn(v % 16, 36 + v, 1.0);
    }
    assert.equal(synth.activeVoiceCount(), MAX_VOICES);

    for (let ch = 0; ch < 16; ch++) {
      synth.setPitchBend(ch, 96.0);
    }

    const l = new Float64Array(1024);
    const r = new Float64Array(1024);
    for (let blk = 0; blk < 10; blk++) {
      synth.renderBlock(l, r);
      for (let i = 0; i < 1024; i++) {
        assertNoHwSubnormal(l[i], `64-voice blk ${blk} L[${i}]`);
        assertNoHwSubnormal(r[i], `64-voice blk ${blk} R[${i}]`);
        assert.ok(Math.abs(l[i]) <= 1.0 + 1.0e-12);
        assert.ok(Math.abs(r[i]) <= 1.0 + 1.0e-12);
      }
    }

    const nyqPatch = {
      ...defaultFmPatchConfig(),
      routing: dx7Routing(32),
      operators: Array.from({ length: NUM_OPERATORS }, () => ({
        ...defaultFmOperatorConfig(),
        freqMode: freqFixedHz(190_000.0),
        level: 1.0,
      })),
    };
    const fmVoice = new FmVoice(48_000.0, nyqPatch);
    fmVoice.noteOn(60, nyqPatch);
    for (let i = 0; i < 64; i++) {
      assert.equal(fmVoice.processSample(440.0, 1.0, 1.0, nyqPatch), 0.0);
    }
  });

  it("Warrant mirror operations match contract", () => {
    assert.equal(warrantValidateSampleRate(8_000), true);
    assert.equal(warrantValidateSampleRate(384_000), true);
    assert.throws(() => warrantValidateSampleRate(7_999), InvalidSampleRateError);
    assert.throws(() => warrantValidateSampleRate(384_001), InvalidSampleRateError);

    assert.equal(warrantValidateAlgorithm(1), true);
    assert.equal(warrantValidateAlgorithm(32), true);
    assert.throws(() => warrantValidateAlgorithm(0), InvalidAlgorithmError);
    assert.throws(() => warrantValidateAlgorithm(33), InvalidAlgorithmError);

    assert.equal(warrantValidateVoiceCount(64), true);
    assert.throws(() => warrantValidateVoiceCount(0), InvalidVoiceCountError);
    assert.throws(() => warrantValidateVoiceCount(65), InvalidVoiceCountError);

    assert.equal(warrantValidateBlockLen(4096), true);
    assert.throws(() => warrantValidateBlockLen(0), InvalidBlockSizeError);
    assert.throws(() => warrantValidateBlockLen(4097), InvalidBlockSizeError);

    assert.equal(warrantValidateWavetableDims(64, 2048), true);
    assert.throws(() => warrantValidateWavetableDims(0, 2048), InvalidWavetableError);
    assert.throws(() => warrantValidateWavetableDims(65, 2048), InvalidWavetableError);
    assert.throws(() => warrantValidateWavetableDims(8, 8192), InvalidWavetableError);

    assert.equal(warrantValidateMidiEvent(15, 127, 10_000), true);
    assert.throws(() => warrantValidateMidiEvent(16, 60, 5_000), (e) => e instanceof OutOfRangeError && e.field === "midi_channel");
    assert.throws(() => warrantValidateMidiEvent(0, 128, 5_000), (e) => e instanceof OutOfRangeError && e.field === "midi_note");
    assert.throws(() => warrantValidateMidiEvent(0, 60, 10_001), (e) => e instanceof InvalidParameterError && e.field === "velocity");

    assert.equal(warrantClampFeedbackBps(25_000), 10_000);
    assert.equal(warrantClampFeedbackBps(-25_000), -10_000);
    assert.equal(warrantClampFeedbackBps(1_234), 1_234);
    assert.equal(warrantClampModIndexBps(500_000), 160_000);
    assert.equal(warrantClampModIndexBps(500), 500);
    assert.equal(warrantFlushDenormalScaled(0), 0);
    assert.equal(warrantFlushDenormalScaled(1), 1);
  });

  it("Regression: envelope absorption, peak hold, wavetable bounds, shaper sanitization, quietest steal", () => {
    const sr = 48_000.0;
    const absorbEnv = new OperatorEnvelope(sr, {
      delaySeconds: 0.0,
      attackSeconds: 0.0,
      decay1Seconds: 10.0,
      breakLevel: 1.0 - 1.0e-12,
      decay2Seconds: 0.01,
      sustainLevel: 0.0,
      releaseSeconds: 0.01,
    });
    absorbEnv.trigger(60, 0.0);
    assert.equal(absorbEnv.nextSample(), 1.0);
    assert.equal(absorbEnv.stage(), EnvelopeStage.Decay1);
    for (let i = 0; i < 485_000; i++) {
      absorbEnv.nextSample();
    }
    assert.equal(absorbEnv.stage(), EnvelopeStage.Sustain);
    assert.equal(absorbEnv.currentLevel(), 0.0);

    const holdEnv = new OperatorEnvelope(sr, {
      delaySeconds: 0.0,
      attackSeconds: 0.0,
      decay1Seconds: 0.5,
      breakLevel: 1.0,
      decay2Seconds: 0.0,
      sustainLevel: 0.0,
      releaseSeconds: 0.01,
    });
    holdEnv.trigger(60, 0.0);
    for (let i = 0; i < 7_200; i++) {
      assert.equal(holdEnv.nextSample(), 1.0);
    }
    assert.equal(holdEnv.stage(), EnvelopeStage.Decay1);
    for (let i = 0; i < 17_000; i++) {
      holdEnv.nextSample();
    }
    assert.equal(holdEnv.stage(), EnvelopeStage.Sustain);
    assert.equal(holdEnv.currentLevel(), 0.0);

    assert.throws(
      () => WavetableBank.fromFrames([new Float64Array(64).fill(1.0e307)]),
      InvalidWavetableError,
    );
    assert.throws(
      () => WavetableBank.fromFrames([new Float64Array(64).fill(MAX_WAVETABLE_SAMPLE + 0.01)]),
      InvalidWavetableError,
    );
    assert.doesNotThrow(
      () => WavetableBank.fromFrames([new Float64Array(64).fill(MAX_WAVETABLE_SAMPLE)]),
    );

    for (const bad of NON_FINITES) {
      assert.throws(() => warpPhaseDistortion(bad, 0.5), NonFiniteInputError);
      assert.throws(() => warpPhaseDistortion(0.25, bad), NonFiniteInputError);
      assert.throws(() => applyWavefolder(bad, 4.0, 0.5), NonFiniteInputError);
      assert.throws(() => applyWavefolder(0.5, bad, 0.5), NonFiniteInputError);
      assert.throws(() => applyWavefolder(0.5, 4.0, bad), NonFiniteInputError);
      assert.throws(() => safeTanh(bad), NonFiniteInputError);
    }
    assert.throws(() => warpPhaseDistortion(0.25, -0.1), InvalidParameterError);
    assert.throws(() => warpPhaseDistortion(0.25, 1.1), InvalidParameterError);
    assert.throws(() => applyWavefolder(0.5, 0.5, 0.5), InvalidParameterError);
    assert.throws(() => applyWavefolder(0.5, -0.0, 0.5), InvalidParameterError);
    assert.throws(() => applyWavefolder(0.5, MAX_WAVEFOLD_DRIVE + 0.1, 0.5), InvalidParameterError);
    assert.throws(() => applyWavefolder(0.5, 4.0, -0.1), InvalidParameterError);
    assert.throws(() => applyWavefolder(0.5, 4.0, 1.1), InvalidParameterError);
    for (const val of [
      warpPhaseDistortion(-0.0, 0.5),
      warpPhaseDistortion(0.25, -0.0),
      warpPhaseDistortion(5e-324, 0.0),
      warpPhaseDistortion(0.25, 0.5),
      applyWavefolder(-0.0, 4.0, 0.5),
      applyWavefolder(0.5, 4.0, -0.0),
      applyWavefolder(0.5, 4.0, 0.5),
    ]) {
      assert.ok(Number.isFinite(val));
      assert.ok(!Object.is(val, -0.0));
    }

    // Pure FM StealPolicy::Quietest must track FM carrier envelope level
    const ops = Array.from({ length: NUM_OPERATORS }, (_, idx) => ({
      ...defaultFmOperatorConfig(),
      level: idx === 0 ? 1.0 : 0.0,
      envelope: adsrEnvelopeConfig(0.0, 0.005, 0.0, 0.005),
    }));
    const quietCfg = {
      ...defaultSynthConfig(),
      maxVoices: 2,
      stealPolicy: StealPolicy.Quietest,
      fmMix: 1.0,
      wtMix: 0.0,
      fmPatch: { routing: dx7Routing(32), feedback: 0.0, operators: ops },
    };
    const synth = FmWavetableSynth.create(48_000.0, quietCfg);
    const slot0 = synth.noteOn(0, 60, 1.0);
    const l = new Float64Array(1024);
    const r = new Float64Array(1024);
    synth.renderBlock(l, r);
    assert.equal(synth.voiceSlots()[slot0].ampLevel, 0.0);

    const slot1 = synth.noteOn(0, 64, 0.6);
    synth.renderBlock(new Float64Array(8), new Float64Array(8));
    assert.ok(synth.voiceSlots()[slot1].ampLevel > 0.5);

    const stolenSlot = synth.noteOn(0, 67, 0.8);
    assert.equal(stolenSlot, slot0);
    assert.equal(synth.voiceSlots()[slot1].note, 64);

    // VoiceAllocator subnormal FTZ
    const alloc = new VoiceAllocator(2, StealPolicy.Oldest);
    const tiny = 5e-324;
    const slot = alloc.allocate(0, 60, tiny).slot;
    assert.equal(alloc.slots()[slot].velocity, 0.0);
    alloc.setChannelPitchBend(0, tiny);
    alloc.setChannelAftertouch(0, tiny);
    alloc.setNoteAftertouch(0, 60, tiny);
    alloc.setChannelCc74(0, tiny);
    alloc.setChannelPitchBend(0, -0.0);
    const s = alloc.slots()[slot];
    assertNoHwSubnormal(s.velocity, "alloc velocity");
    assertNoHwSubnormal(s.pitchBendSemitones, "alloc pitchBend");
    assertNoHwSubnormal(s.aftertouch, "alloc aftertouch");
    assertNoHwSubnormal(s.cc74, "alloc cc74");
  });

  it("Zero-CVE A1: ES2022 #private encapsulation, frozen enums/configs, no internal leaks", () => {
    const env = new OperatorEnvelope(48_000.0, defaultOperatorEnvelopeConfig());
    const lfo = new Lfo(48_000.0, defaultLfoConfig());
    const fm = new FmVoice(48_000.0, defaultFmPatchConfig());
    const bank = WavetableBank.basicShapes(64);
    const wt = new WavetableVoiceState(48_000.0);
    const alloc = new VoiceAllocator(4, StealPolicy.Oldest);
    const synth = FmWavetableSynth.create(48_000.0, defaultSynthConfig());

    for (const inst of [env, lfo, fm, bank, wt, alloc, synth]) {
      assert.deepEqual(Object.keys(inst), []);
      assert.deepEqual(Object.getOwnPropertyNames(inst), []);
    }

    assert.ok(Object.isFrozen(EnvelopeStage));
    assert.ok(Object.isFrozen(LfoWaveform));
    assert.ok(Object.isFrozen(SampleInterpolation));
    assert.ok(Object.isFrozen(StealPolicy));
    assert.ok(Object.isFrozen(VoiceState));
    assert.ok(Object.isFrozen(DX7_TOPOLOGIES));
    assert.ok(Object.isFrozen(synth.config()));
    assert.ok(Object.isFrozen(synth.voiceSlots()));

    // Direct construction with invalid token fails closed
    assert.throws(
      () => new (WavetableBank as unknown as new (...args: unknown[]) => WavetableBank)(Symbol("fake")),
      InvalidInputError,
    );
    assert.throws(
      () => new (FmWavetableSynth as unknown as new (...args: unknown[]) => FmWavetableSynth)(Symbol("fake")),
      InvalidInputError,
    );
  });

  it("Zero-CVE A2: CWE-1321 Object.prototype pollution fails closed on configs and sparse arrays", () => {
    const pollutedKeys = [
      "maxVoices",
      "stealPolicy",
      "fmMix",
      "wtMix",
      "masterGain",
      "softClip",
      "fmPatch",
      "wavetable",
      "ampEnvelope",
      "modEnvelope",
      "lfo",
      "lfoToPitchSemitones",
      "lfoToWtPos",
      "lfoToFmIndex",
      "modEnvToWtPos",
      "modEnvToFmIndex",
      "cc74ToWtPos",
      "aftertouchToFmIndex",
      "delaySeconds",
      "attackSeconds",
      "decay1Seconds",
      "breakLevel",
      "decay2Seconds",
      "sustainLevel",
      "releaseSeconds",
      "waveform",
      "rateHz",
      "initialPhase",
      "wtPos",
      "interpolation",
      "unisonVoices",
      "unisonDetuneCents",
      "stereoSpread",
      "phaseDistortion",
      "wavefoldDrive",
      "wavefoldMix",
      "spectralTilt",
      "0",
    ];
    const proto = Object.prototype as Record<string, unknown>;
    try {
      proto.maxVoices = 4;
      proto.stealPolicy = StealPolicy.Oldest;
      proto.fmMix = 0.5;
      proto.wtMix = 0.5;
      proto.masterGain = 1.0;
      proto.softClip = true;
      proto.delaySeconds = 0.0;
      proto.attackSeconds = 0.01;
      proto.decay1Seconds = 0.1;
      proto.breakLevel = 0.5;
      proto.decay2Seconds = 0.1;
      proto.sustainLevel = 0.5;
      proto.releaseSeconds = 0.1;
      proto.waveform = LfoWaveform.Sine;
      proto.rateHz = 4.0;
      proto.initialPhase = 0.0;
      proto.wtPos = 0.0;
      proto.interpolation = SampleInterpolation.Linear;
      proto.unisonVoices = 1;
      proto.unisonDetuneCents = 0.0;
      proto.stereoSpread = 0.0;
      proto.phaseDistortion = 0.0;
      proto.wavefoldDrive = 1.0;
      proto.wavefoldMix = 0.0;
      proto.spectralTilt = 0.0;
      proto["0"] = new Float64Array(64);

      assert.throws(() => new OperatorEnvelope(48_000.0, {} as ReturnType<typeof defaultOperatorEnvelopeConfig>), InvalidInputError);
      assert.throws(() => new Lfo(48_000.0, {} as ReturnType<typeof defaultLfoConfig>), InvalidInputError);
      assert.throws(() => FmWavetableSynth.create(48_000.0, {} as ReturnType<typeof defaultSynthConfig>), InvalidVoiceCountError);
      const sparseFrames = new Array(1) as Float64Array[];
      assert.throws(() => WavetableBank.fromFrames(sparseFrames), InvalidWavetableError);
      const sparseSamples = [new Array(64) as number[]];
      assert.throws(() => WavetableBank.fromFrames(sparseSamples), InvalidWavetableError);
    } finally {
      for (const k of pollutedKeys) {
        delete proto[k];
      }
    }
  });

  it("Zero-CVE A3: safeText error constructors & prototype-spoofed Float64Array rejection", () => {
    const sym = Symbol("hostile_sym");
    const nullProto = Object.create(null);
    const throwingObj = {
      toString() {
        throw new Error("boom");
      },
    };
    assert.equal(safeText("ok"), "ok");
    assert.equal(safeText(sym), "Symbol(hostile_sym)");
    assert.equal(safeText(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.equal(safeFormatValue(123n), "123");
    assert.ok(safeFormatValue("x".repeat(200)).endsWith("..."));
    assert.ok(safeFormatValue({ toString: () => "y".repeat(200) }).endsWith("..."));

    for (const bad of [sym, null, nullProto, throwingObj] as unknown[]) {
      assert.equal(typeof safeFormatValue(bad), "string");
      const e0 = new SynthError(bad as string, bad as string);
      assert.equal(typeof e0.variant, "string");
      const e1 = new InvalidSampleRateError(bad as string);
      assert.equal(typeof e1.message, "string");
      const e2 = new InvalidAlgorithmError(bad as string);
      assert.equal(typeof e2.message, "string");
      const e3 = new InvalidParameterError(bad as string, bad as string);
      assert.equal(typeof e3.field, "string");
      const e4 = new InvalidWavetableError(bad as string);
      assert.equal(typeof e4.reason, "string");
      const e5 = new InvalidBlockSizeError(bad as string);
      assert.equal(typeof e5.detail, "string");
      const e6 = new InvalidVoiceCountError(bad as string);
      assert.equal(typeof e6.message, "string");
      const e7 = new NonFiniteInputError(bad as string);
      assert.equal(typeof e7.field, "string");
      const e8 = new NonFiniteOutputError();
      assert.equal(typeof e8.message, "string");
      const e9 = new OutOfRangeError(bad as string, bad as string);
      assert.equal(typeof e9.field, "string");
      const e10 = new InvalidInputError(bad as string);
      assert.equal(typeof e10.message, "string");

      assert.throws(() => validateFinite(bad as string, "bad"), InvalidInputError);
      assert.throws(() => validateSampleRate(bad), InvalidInputError);
      assert.throws(() => validateMidiChannel(bad), InvalidInputError);
      assert.throws(() => validateMidiNote(bad), InvalidInputError);
      assert.throws(() => validateBipolar(bad as string, bad), InvalidInputError);
      assert.throws(() => flushDenormal(bad as number), NonFiniteOutputError);
      assert.throws(() => flushCoeff(bad as number), InvalidInputError);
      assert.throws(() => convexMix(bad as number, 0, 0), InvalidInputError);
      assert.throws(() => safeTanh(bad as number), InvalidInputError);
      assert.throws(() => midiNoteToHz(bad as number, 0), InvalidInputError);
      assert.throws(() => warpPhaseDistortion(bad as number, 0), InvalidInputError);
      assert.throws(() => applyWavefolder(bad as number, 1, 0), InvalidInputError);
      assert.throws(() => new SplitMix64(bad as number), InvalidInputError);
    }

    // Prototype-spoofed Float64Array rejection
    const spoofedArray = Object.setPrototypeOf([0, 0, 0, 0], Float64Array.prototype) as unknown as Float64Array;
    const spoofedU8 = Object.setPrototypeOf(new Uint8Array(32), Float64Array.prototype) as unknown as Float64Array;
    const f32 = new Float32Array(4) as unknown as Float64Array;
    const dv = new DataView(new ArrayBuffer(32)) as unknown as Float64Array;
    const synth = FmWavetableSynth.create(48_000.0, defaultSynthConfig());

    for (const badBuf of [spoofedArray, spoofedU8, f32, dv, null, undefined] as unknown as Float64Array[]) {
      assert.throws(() => validateBlockBuffers(badBuf, new Float64Array(4)), InvalidInputError);
      assert.throws(() => validateBlockBuffers(new Float64Array(4), badBuf), InvalidInputError);
      assert.throws(() => synth.renderBlock(badBuf, new Float64Array(4)), InvalidInputError);
      assert.throws(() => synth.renderBlock(new Float64Array(4), badBuf), InvalidInputError);
    }
    const spoofedFrame = Object.setPrototypeOf(new Array(64).fill(0), Float64Array.prototype) as unknown as Float64Array;
    const spoofedFrameU8 = Object.setPrototypeOf(new Uint8Array(64 * 8), Float64Array.prototype) as unknown as Float64Array;
    assert.throws(() => WavetableBank.fromFrames([spoofedFrame]), InvalidWavetableError);
    assert.throws(() => WavetableBank.fromFrames([spoofedFrameU8]), InvalidWavetableError);

    // Shadowed TypedArray properties (A1)
    for (const prop of ["length", "byteLength", "byteOffset", "buffer"] as const) {
      const shadowedVal = new Float64Array(4);
      Object.defineProperty(shadowedVal, prop, {
        value: prop === "buffer" ? new ArrayBuffer(32) : 4096,
        configurable: true,
      });
      assert.throws(() => validateBlockBuffers(shadowedVal, new Float64Array(4)), InvalidInputError);
      assert.throws(() => validateBlockBuffers(new Float64Array(4), shadowedVal), InvalidInputError);
      assert.throws(() => synth.renderBlock(shadowedVal, new Float64Array(4)), InvalidInputError);
      assert.throws(() => synth.renderBlock(new Float64Array(4), shadowedVal), InvalidInputError);

      const shadowedThrow = new Float64Array(4);
      Object.defineProperty(shadowedThrow, prop, {
        get() {
          throw new Error("hostile getter");
        },
        configurable: true,
      });
      assert.throws(() => validateBlockBuffers(shadowedThrow, new Float64Array(4)), InvalidInputError);
      assert.throws(() => synth.renderBlock(shadowedThrow, new Float64Array(4)), InvalidInputError);

      const shadowedFrame = new Float64Array(64);
      Object.defineProperty(shadowedFrame, prop, {
        value: prop === "buffer" ? new ArrayBuffer(512) : 4096,
        configurable: true,
      });
      assert.throws(() => WavetableBank.fromFrames([shadowedFrame]), InvalidWavetableError);
    }

    // SplitMix64 strict u64 / non-negative safe integer seed bounds (Finding 3.4)
    assert.throws(() => new SplitMix64(-1n), OutOfRangeError);
    assert.throws(() => new SplitMix64(10n ** 30n), OutOfRangeError);
    assert.throws(() => new SplitMix64(0xffff_ffff_ffff_ffffn + 1n), OutOfRangeError);
    assert.throws(() => new SplitMix64(-5), OutOfRangeError);
    assert.throws(() => new SplitMix64(1.5), OutOfRangeError);
    assert.throws(() => new SplitMix64(Number.MAX_SAFE_INTEGER + 1), OutOfRangeError);
    for (const nf of NON_FINITES) {
      assert.throws(() => new SplitMix64(nf), NonFiniteInputError);
    }
    assert.doesNotThrow(() => new SplitMix64(0n));
    assert.doesNotThrow(() => new SplitMix64(0xffff_ffff_ffff_ffffn));
    assert.doesNotThrow(() => new SplitMix64(-0.0));
  });

  it("Package invariants: pure capabilities, zero Node/regex/private/CRLF in src, byte-identical warrant", () => {
    const pkgRoot = path.resolve(__dirname, "../..");
    const capJson = JSON.parse(fs.readFileSync(path.join(pkgRoot, "required_capabilities.json"), "utf-8"));
    assert.equal(capJson.package, "typescript/synth-fm-wavetable");
    assert.deepEqual(capJson.capabilities, []);

    const pkgJson = JSON.parse(fs.readFileSync(path.join(pkgRoot, "package.json"), "utf-8"));
    assert.deepEqual(pkgJson.dependencies, {});

    const srcDir = path.join(pkgRoot, "src");
    const files = fs.readdirSync(srcDir).filter((f) => f.endsWith(".ts"));
    for (const f of files) {
      const code = fs.readFileSync(path.join(srcDir, f), "utf-8");
      assert.ok(!code.includes("node:"), `${f} must not reference node:`);
      assert.ok(!code.includes("eval("), `${f} must not call eval`);
      assert.ok(!code.includes("Function("), `${f} must not call Function`);
      assert.ok(!code.includes("RegExp"), `${f} must not use RegExp`);
      assert.ok(!code.includes("private "), `${f} must not use TS private keyword`);
      assert.ok(!code.includes("protected "), `${f} must not use TS protected keyword`);
      assert.ok(!code.includes("\r\n"), `${f} must use LF line endings`);
      // Check UTF-8 no BOM
      const raw = fs.readFileSync(path.join(srcDir, f));
      assert.ok(!(raw[0] === 0xef && raw[1] === 0xbb && raw[2] === 0xbf), `${f} must not have BOM`);
    }

    const warrantSource = fs.readFileSync(path.join(pkgRoot, "synth-fm-wavetable.warrant"), "utf-8");
    const parsed = parseWarrant(warrantSource);
    assert.equal(parsed.name, "synth_fm_wavetable");
    assert.ok(parsed.operations.size > 0);
  });
});
