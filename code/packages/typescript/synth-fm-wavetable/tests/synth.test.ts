import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  DX7_TOPOLOGIES,
  EnvelopeStage,
  FmVoice,
  FmWavetableSynth,
  Lfo,
  LfoWaveform,
  MAX_DX7_ALGORITHMS,
  NUM_OPERATORS,
  NonFiniteInputError,
  OperatorEnvelope,
  SampleInterpolation,
  SplitMix64,
  StealPolicy,
  TAU,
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
  safeTanh,
  warpPhaseDistortion,
} from "../src/index.js";

function dftBinMagnitude(samples: Float64Array, sampleRate: number, targetHz: number): number {
  const n = samples.length;
  let re = 0.0;
  let im = 0.0;
  for (let i = 0; i < n; i++) {
    const angle = (TAU * targetHz * i) / sampleRate;
    re += samples[i] * Math.cos(angle);
    im -= samples[i] * Math.sin(angle);
  }
  return Math.hypot(re, im) / n;
}

describe("Unit & Integration Tests for synth-fm-wavetable (SYN02)", () => {
  it("all 32 DX7 algorithms render finite, bounded, non-silent audio", () => {
    const sr = 48_000.0;
    for (let alg = 1; alg <= MAX_DX7_ALGORITHMS; alg++) {
      const baseOp = defaultFmOperatorConfig();
      const ops = Array.from({ length: NUM_OPERATORS }, () => ({
        ...baseOp,
        level: 0.8,
        modIndex: 2.0,
        envelope: adsrEnvelopeConfig(0.001, 0.1, 0.8, 0.1),
      }));
      const patch = {
        ...defaultFmPatchConfig(),
        routing: dx7Routing(alg),
        operators: ops,
      };
      const voice = new FmVoice(sr, patch);
      voice.noteOn(60, patch);
      let peak = 0.0;
      for (let i = 0; i < 512; i++) {
        const s = voice.processSample(440.0, 0.9, 1.0, patch);
        assert.ok(Number.isFinite(s), `alg ${alg} produced non-finite sample`);
        assert.ok(Math.abs(s) <= 1.0 + 1.0e-12, `alg ${alg} clipped > 1.0: ${s}`);
        peak = Math.max(peak, Math.abs(s));
      }
      assert.ok(peak > 0.05, `alg ${alg} produced near-silent output: ${peak}`);

      const topo = dx7Topology(alg);
      assert.equal(topo.carriersMask, DX7_TOPOLOGIES[alg - 1].carriersMask);
    }
  });

  it("DX7 feedback 2-sample average prevents Nyquist hunting oscillation", () => {
    const sr = 48_000.0;
    const ops = Array.from({ length: NUM_OPERATORS }, (_, idx) => ({
      ...defaultFmOperatorConfig(),
      level: idx === 5 ? 1.0 : 0.0,
      freqMode: freqRatio(1.0),
      envelope: adsrEnvelopeConfig(0.0, 0.0, 1.0, 0.05),
    }));
    const patch = {
      routing: dx7Routing(32),
      feedback: 1.0,
      operators: ops,
    };

    const voice = new FmVoice(sr, patch);
    voice.noteOn(69, patch);
    const buf = new Float64Array(2048);
    for (let i = 0; i < buf.length; i++) {
      buf[i] = voice.processSample(440.0, 1.0, 1.0, patch);
      assert.ok(Number.isFinite(buf[i]));
    }
    const nyqMag = dftBinMagnitude(buf.subarray(512), sr, sr * 0.5);
    const fundMag = dftBinMagnitude(buf.subarray(512), sr, 440.0);
    assert.ok(fundMag > 0.05, `expected strong 440 Hz fundamental: ${fundMag}`);
    assert.ok(nyqMag < 0.01 * fundMag, `expected suppressed Nyquist hunting: nyq=${nyqMag}, fund=${fundMag}`);
  });

  it("custom 6x6 FM matrix modulates carrier, handles back-edges, and stays bounded", () => {
    const sr = 48_000.0;
    const matrix = Array.from({ length: NUM_OPERATORS }, () => [0, 0, 0, 0, 0, 0]);
    matrix[0][1] = 4.0;
    matrix[1][0] = 0.5;
    const ops = Array.from({ length: NUM_OPERATORS }, (_, idx) => ({
      ...defaultFmOperatorConfig(),
      freqMode: idx === 1 ? freqRatio(2.0) : freqRatio(1.0),
      envelope: adsrEnvelopeConfig(0.0, 0.0, 1.0, 0.1),
    }));
    const patch = {
      routing: customFmRouting({
        matrix,
        carrierWeights: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        feedback: [0.0, 0.6, 0.0, 0.0, 0.0, 0.0],
      }),
      feedback: 0.0,
      operators: ops,
    };

    const voice = new FmVoice(sr, patch);
    voice.noteOn(60, patch);
    const buf = new Float64Array(1024);
    for (let i = 0; i < 1024; i++) {
      const s = voice.processSample(440.0, 1.0, 1.0, patch);
      assert.ok(Number.isFinite(s) && Math.abs(s) <= 1.0);
      buf[i] = s;
    }
    const sidebandEnergy = dftBinMagnitude(buf, sr, 440.0 + 880.0);
    assert.ok(sidebandEnergy > 0.05, `expected FM sideband at 1320 Hz: ${sidebandEnergy}`);
    assert.ok(voice.carrierEnvelopeLevel(patch) > 0.9);
    assert.equal(voice.isActive(), true);

    const zeroWeightPatch = {
      ...patch,
      routing: customFmRouting({
        ...defaultCustomFmRouting(),
        carrierWeights: [0, 0, 0, 0, 0, 0],
      }),
    };
    assert.equal(voice.processSample(440.0, 1.0, 1.0, zeroWeightPatch), 0.0);
    assert.equal(voice.carrierEnvelopeLevel(zeroWeightPatch), 0.0);

    const cloned = voice.clone();
    assert.equal(
      cloned.processSample(440.0, 1.0, 1.0, patch),
      voice.processSample(440.0, 1.0, 1.0, patch),
    );
    voice.applyPatch(96_000.0, patch);
    voice.noteOff();
    voice.reset();
    assert.equal(voice.isActive(), false);
  });

  it("wavetable mip-map eliminates aliasing above Nyquist and supports Linear/HarmonicMorph", () => {
    const sr = 48_000.0;
    const bank = WavetableBank.basicShapes(2048);
    assert.equal(bank.numFrames(), 4);
    assert.equal(bank.frameLen(), 2048);
    assert.ok(bank.numLevels() >= 10);
    assert.equal(bank.levelMaxHarmonic(0), 1024);
    assert.equal(bank.levelMaxHarmonic(999), undefined);
    assert.ok(Number.isFinite(bank.readMipSample(0, 0, 0)));

    const cfg = {
      ...defaultWavetableConfig(),
      wtPos: 2.0 / 3.0,
      interpolation: SampleInterpolation.CubicHermite,
      unisonVoices: 1,
    };
    const wt = new WavetableVoiceState(sr);
    wt.noteOn(1);

    const n = 2400;
    const buf = new Float64Array(n);
    for (let i = 0; i < n; i++) {
      const [l, r] = wt.processSample(bank, cfg, 10_000.0, 0.0);
      assert.ok(Number.isFinite(l) && Number.isFinite(r));
      buf[i] = l;
    }
    const fund = dftBinMagnitude(buf, sr, 10_000.0);
    const alias8k = dftBinMagnitude(buf, sr, 8_000.0);
    const alias18k = dftBinMagnitude(buf, sr, 18_000.0);
    assert.ok(fund > 0.15, `expected 10 kHz fundamental: ${fund}`);
    assert.ok(alias8k < 1.0e-5 && alias18k < 1.0e-5, `expected zero aliasing: 8k=${alias8k}, 18k=${alias18k}`);

    // Linear interpolation, harmonicMorph (including 1 frame edge), and clone/setSampleRate
    const morphBank1 = WavetableBank.harmonicMorph(1, 128);
    assert.equal(morphBank1.numFrames(), 1);
    const morphBank8 = WavetableBank.harmonicMorph(8, 256);
    const sLin = morphBank8.sampleBandlimited(0.5, 0.25, 440.0, sr, SampleInterpolation.Linear);
    assert.ok(Number.isFinite(sLin));
    assert.equal(morphBank8.sampleBandlimited(0.5, 0.25, 24_000.0, sr, SampleInterpolation.Linear), 0.0);
    const wtCopy = wt.clone();
    wtCopy.setSampleRate(96_000.0);
    wtCopy.reset();
    const [zL, zR] = wtCopy.processSample(
      morphBank1,
      { ...cfg, interpolation: SampleInterpolation.Linear },
      440.0,
      0.0,
    );
    assert.ok(Math.abs(zL) < 1.0e-12 && Math.abs(zR) < 1.0e-12);
  });

  it("wavetable unison spread, wavefolder, phase distortion, and spectral tilt stay bounded", () => {
    const sr = 48_000.0;
    const bank = WavetableBank.pwmSweep(16, 1024);
    const singleFramePwm = WavetableBank.pwmSweep(1, 64);
    assert.equal(singleFramePwm.numFrames(), 1);

    const cfg = {
      wtPos: 0.4,
      interpolation: SampleInterpolation.CubicHermite,
      unisonVoices: 8,
      unisonDetuneCents: 35.0,
      stereoSpread: 1.0,
      phaseDistortion: 0.65,
      wavefoldDrive: 6.0,
      wavefoldMix: 0.8,
      spectralTilt: 0.3,
    };
    const wt = new WavetableVoiceState(sr);
    wt.noteOn(cfg.unisonVoices);

    let diffLr = 0.0;
    for (let i = 0; i < 1024; i++) {
      const [l, r] = wt.processSample(bank, cfg, 220.0, 0.0);
      assert.ok(Number.isFinite(l) && Number.isFinite(r));
      assert.ok(Math.abs(l) <= 2.0 && Math.abs(r) <= 2.0);
      diffLr += Math.abs(l - r);
    }
    assert.ok(diffLr > 1.0, "expected stereo width from unison spread");
  });

  it("5-stage envelope traverses all stages and LFO generates all 4 waveforms", () => {
    const sr = 10_000.0;
    const cfg = {
      delaySeconds: 0.005,
      attackSeconds: 0.01,
      decay1Seconds: 0.01,
      breakLevel: 0.5,
      decay2Seconds: 0.01,
      sustainLevel: 0.25,
      releaseSeconds: 0.01,
    };
    const env = new OperatorEnvelope(sr, cfg);
    env.trigger(60, 0.0);
    assert.equal(env.stage(), EnvelopeStage.Delay);

    let seenAttack = false;
    let seenD1 = false;
    let seenD2 = false;
    let seenSustain = false;
    for (let i = 0; i < 500; i++) {
      const v = env.nextSample();
      assert.ok(Number.isFinite(v) && v >= 0.0 && v <= 1.0);
      if (env.stage() === EnvelopeStage.Attack) seenAttack = true;
      if (env.stage() === EnvelopeStage.Decay1) seenD1 = true;
      if (env.stage() === EnvelopeStage.Decay2) seenD2 = true;
      if (env.stage() === EnvelopeStage.Sustain) seenSustain = true;
    }
    assert.ok(seenAttack && seenD1 && seenD2 && seenSustain);
    env.release();
    assert.equal(env.stage(), EnvelopeStage.Release);
    const clonedEnv = env.clone();
    assert.equal(clonedEnv.stage(), EnvelopeStage.Release);
    for (let i = 0; i < 200; i++) {
      env.nextSample();
    }
    assert.equal(env.stage(), EnvelopeStage.Idle);
    assert.equal(env.currentLevel(), 0.0);
    // Releasing an already idle envelope is a safe no-op
    env.release();
    assert.equal(env.stage(), EnvelopeStage.Idle);
    env.setSampleRate(48_000.0);
    env.setConfig(defaultOperatorEnvelopeConfig());
    env.reset();

    for (const wf of [LfoWaveform.Sine, LfoWaveform.Triangle, LfoWaveform.Saw, LfoWaveform.Square]) {
      const lfo = new Lfo(48_000.0, { ...defaultLfoConfig(), waveform: wf, rateHz: 100.0 });
      lfo.trigger();
      let minV = 2.0;
      let maxV = -2.0;
      for (let i = 0; i < 600; i++) {
        const v = lfo.nextSample();
        assert.ok(v >= -1.0 && v <= 1.0);
        if (v < minV) minV = v;
        if (v > maxV) maxV = v;
      }
      assert.ok(maxV > 0.5 && minV < -0.5, `waveform ${wf} range [${minV}, ${maxV}]`);
      const lfo2 = lfo.clone();
      lfo2.setSampleRate(96_000.0);
      lfo2.setConfig({ waveform: wf, rateHz: 0.0, initialPhase: 0.25 });
      assert.ok(Number.isFinite(lfo2.nextSample()));
    }
  });

  it("hybrid synth renders polyphonic notes, supports config/bank/MPE/clone, and releases cleanly", () => {
    const cfg = {
      ...defaultSynthConfig(),
      maxVoices: 8,
    };
    const synth = FmWavetableSynth.create(48_000.0, cfg);
    assert.equal(synth.sampleRateHz(), 48_000.0);
    assert.equal(synth.config().maxVoices, 8);
    assert.equal(synth.wavetableBank().numFrames(), 4);

    synth.noteOn(0, 60, 0.8);
    synth.noteOn(0, 64, 0.8);
    synth.noteOn(0, 67, 0.8);
    assert.equal(synth.activeVoiceCount(), 3);

    const l = new Float64Array(512);
    const r = new Float64Array(512);
    synth.renderBlock(l, r);
    let energy = 0.0;
    for (let i = 0; i < 512; i++) {
      energy += l[i] * l[i] + r[i] * r[i];
    }
    assert.ok(energy > 1.0, `expected audible polyphonic output, got ${energy}`);

    // Clone produces identical subsequent block
    const synthClone = synth.clone();
    const l2 = new Float64Array(128);
    const r2 = new Float64Array(128);
    const l3 = new Float64Array(128);
    const r3 = new Float64Array(128);
    synth.renderBlock(l2, r2);
    synthClone.renderBlock(l3, r3);
    assert.deepEqual(l2, l3);
    assert.deepEqual(r2, r3);

    // MPE & bank/config updates
    synth.setPitchBend(0, 2.0);
    synth.setChannelAftertouch(0, 0.5);
    synth.setNoteAftertouch(0, 60, 0.9);
    synth.setCc74(0, 0.75);
    synth.setWavetableBank(WavetableBank.pwmSweep(4, 128));
    synth.setConfig({ ...cfg, softClip: false, stealPolicy: StealPolicy.Lowest });
    synth.renderBlock(l2, r2);
    assert.ok(l2.every((x) => Number.isFinite(x)));

    // Custom withWavetable + reset
    const customSynth = FmWavetableSynth.withWavetable(48_000.0, cfg, WavetableBank.basicShapes(64));
    customSynth.noteOn(0, 60, 1.0);
    customSynth.reset();
    assert.equal(customSynth.activeVoiceCount(), 0);

    synth.noteOff(0, 60);
    synth.noteOff(0, 64);
    synth.noteOff(0, 67);
    for (let i = 0; i < 100; i++) {
      synth.renderBlock(l, r);
    }
    assert.equal(synth.activeVoiceCount(), 0);
  });

  it("VoiceAllocator steal policies (Oldest, Quietest, Lowest, Highest) and retrigger work deterministically", () => {
    for (const policy of [StealPolicy.Oldest, StealPolicy.Quietest, StealPolicy.Lowest, StealPolicy.Highest]) {
      const alloc = new VoiceAllocator(2, policy);
      assert.equal(alloc.maxVoices(), 2);
      assert.equal(alloc.policy(), policy);
      alloc.allocate(0, 60, 0.8);
      alloc.allocate(0, 72, 0.4);
      // Retrigger existing note
      const retrig = alloc.allocate(0, 60, 0.9);
      assert.equal(retrig.stolen, false);
      // Steal when full
      const stolen = alloc.allocate(0, 64, 0.7);
      assert.equal(stolen.stolen, true);
      if (policy === StealPolicy.Lowest) {
        assert.equal(alloc.slots().some((s) => s.note === 72), true);
      }
      if (policy === StealPolicy.Highest) {
        assert.equal(alloc.slots().some((s) => s.note === 60), true);
      }
      // Prefer releasing voices when stealing
      alloc.releaseNote(0, 64);
      const stolenRel = alloc.allocate(0, 67, 0.7);
      assert.equal(stolenRel.stolen, true);
      assert.equal(alloc.slots()[stolenRel.slot].state, VoiceState.Active);

      const cloneAlloc = alloc.clone();
      cloneAlloc.setPolicy(StealPolicy.Oldest);
      assert.equal(cloneAlloc.policy(), StealPolicy.Oldest);
      cloneAlloc.reset();
      assert.equal(cloneAlloc.activeCount(), 0);
    }
  });

  it("math & PRNG helpers (midiNoteToHz, convexMix, safeTanh, flushDenormal, flushCoeff, SplitMix64)", () => {
    assert.ok(Math.abs(midiNoteToHz(69, 0.0) - 440.0) < 1.0e-12);
    assert.ok(Math.abs(midiNoteToHz(69, 12.0) - 880.0) < 1.0e-12);
    assert.equal(convexMix(0.0, 10.0, 0.5), 5.0);
    assert.throws(() => safeTanh(Number.NaN), NonFiniteInputError);
    assert.throws(() => safeTanh(Number.POSITIVE_INFINITY), NonFiniteInputError);
    assert.throws(() => safeTanh(Number.NEGATIVE_INFINITY), NonFiniteInputError);
    assert.equal(safeTanh(25.0), 1.0);
    assert.equal(safeTanh(-25.0), -1.0);
    assert.ok(Math.abs(safeTanh(0.5) - Math.tanh(0.5)) < 1.0e-12);
    assert.equal(flushDenormal(1e-35), 0.0);
    assert.equal(flushCoeff(-1.0), 0.0);
    assert.equal(flushCoeff(0.5), 0.5);
    assert.equal(warpPhaseDistortion(0.25, 0.0), 0.25);
    assert.ok(Math.abs(applyWavefolder(0.5, 2.0, 0.0) - 0.5) < 1.0e-12);

    const rng = new SplitMix64(12345n);
    const u = rng.nextUnitF64();
    const b = rng.nextBipolarF64();
    assert.ok(u >= 0.0 && u < 1.0);
    assert.ok(b >= -1.0 && b < 1.0);
    const rngNum = new SplitMix64(42);
    assert.equal(typeof rngNum.nextU64(), "bigint");
  });
});
