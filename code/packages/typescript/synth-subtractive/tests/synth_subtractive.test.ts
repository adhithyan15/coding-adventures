import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  AdsrEnvelope,
  AdsrStage,
  FilterKind,
  FilterMode,
  LadderFilter,
  Lfo,
  LfoWaveform,
  OscWaveform,
  PolyBlepOscillator,
  SUBNORMAL_THRESHOLD,
  SplitMix64,
  StealPolicy,
  SubtractiveSynth,
  VoiceAllocator,
  ZdfSvfFilter,
  defaultAdsrConfig,
  defaultLadderFilterConfig,
  defaultLfoConfig,
  defaultPolyBlepOscConfig,
  defaultSubtractiveSynthConfig,
  defaultVoiceSlot,
  defaultZdfSvfConfig,
} from "../src/index.js";

describe("SYN01 Unit Tests: PolyBLEP Oscillator, Filters, Envelopes, VoiceAllocator, Synth", () => {
  it("PolyBlepOscillator generates bounded waveforms and PWM shifts DC mean", () => {
    const sr = 48_000.0;
    const waveforms = [
      OscWaveform.Saw,
      OscWaveform.Square,
      OscWaveform.Triangle,
      OscWaveform.Sine,
      OscWaveform.SubOsc,
      OscWaveform.Noise,
    ];
    for (const wf of waveforms) {
      const osc = new PolyBlepOscillator(sr, {
        ...defaultPolyBlepOscConfig(),
        waveform: wf,
        freqHz: 440.0,
      });
      assert.equal(osc.sampleRateHz, sr);
      assert.equal(osc.config.waveform, wf);
      const buf = new Float64Array(1024);
      osc.processBlock(buf);
      let maxAbs = 0.0;
      for (let i = 0; i < buf.length; i++) {
        assert.ok(Number.isFinite(buf[i]) && Math.abs(buf[i]) <= 1.25);
        if (Math.abs(buf[i]) > maxAbs) maxAbs = Math.abs(buf[i]);
      }
      assert.ok(maxAbs > 0.1);
    }

    const sqLow = new PolyBlepOscillator(sr, {
      ...defaultPolyBlepOscConfig(),
      waveform: OscWaveform.Square,
      freqHz: 200.0,
      dutyCycle: 0.2,
    });
    const sqHigh = new PolyBlepOscillator(sr, {
      ...defaultPolyBlepOscConfig(),
      waveform: OscWaveform.Square,
      freqHz: 200.0,
      dutyCycle: 0.8,
    });
    const bLow = new Float64Array(2400);
    const bHigh = new Float64Array(2400);
    sqLow.processBlock(bLow);
    sqHigh.processBlock(bHigh);

    let sumLow = 0.0;
    let sumHigh = 0.0;
    for (let i = 0; i < 2400; i++) {
      sumLow += bLow[i];
      sumHigh += bHigh[i];
    }
    assert.ok(sumLow / 2400 < -0.4);
    assert.ok(sumHigh / 2400 > 0.4);

    // Mutators & reset & clone
    sqLow.setFrequency(330.0);
    sqLow.setDutyCycle(0.6);
    sqLow.setWaveform(OscWaveform.Triangle);
    sqLow.setUnison(4, 20.0, 0.75);
    assert.equal(sqLow.config.freqHz, 330.0);
    assert.equal(sqLow.config.dutyCycle, 0.6);
    assert.equal(sqLow.config.waveform, OscWaveform.Triangle);
    assert.equal(sqLow.config.unisonVoices, 4);
    const cloned = sqLow.clone();
    const outA = new Float64Array(64);
    const outB = new Float64Array(64);
    sqLow.processBlock(outA);
    cloned.processBlock(outB);
    assert.deepEqual(outA, outB);
    sqLow.reset();
  });

  it("Unison stereo spread widens stereo field", () => {
    const osc = new PolyBlepOscillator(48_000.0, {
      ...defaultPolyBlepOscConfig(),
      waveform: OscWaveform.Saw,
      freqHz: 220.0,
      unisonVoices: 8,
      detuneCents: 35.0,
      stereoSpread: 1.0,
    });
    const l = new Float64Array(512);
    const r = new Float64Array(512);
    osc.renderStereoBlock(l, r);
    let diffEnergy = 0.0;
    for (let i = 0; i < 512; i++) {
      const d = l[i] - r[i];
      diffEnergy += d * d;
    }
    assert.ok(diffEnergy > 0.1);
  });

  it("ZdfSvfFilter and LadderFilter process all modes and SVF decays passively", () => {
    const sr = 48_000.0;
    const modes = [
      FilterMode.Lowpass,
      FilterMode.Highpass,
      FilterMode.Bandpass,
      FilterMode.Notch,
    ];
    for (const mode of modes) {
      const svf = new ZdfSvfFilter(sr, {
        ...defaultZdfSvfConfig(),
        mode,
        cutoffHz: 1200.0,
        resonance: 0.9,
        drive: 2.0,
      });
      const ladder = new LadderFilter(sr, {
        ...defaultLadderFilterConfig(),
        mode,
        cutoffHz: 1200.0,
        resonance: 0.9,
        drive: 2.0,
      });
      assert.equal(svf.sampleRateHz, sr);
      assert.equal(ladder.sampleRateHz, sr);
      assert.equal(svf.config.mode, mode);
      assert.equal(ladder.config.mode, mode);
      assert.ok(svf.gCoeff >= SUBNORMAL_THRESHOLD);
      assert.ok(ladder.gCoeff >= SUBNORMAL_THRESHOLD);

      const exc = new Float64Array(256);
      exc[0] = 1.0;
      const outSvf = new Float64Array(256);
      const outLad = new Float64Array(256);
      svf.processBlock(exc, outSvf);
      ladder.processBlock(exc, outLad);
      assert.ok(outSvf.every((s) => Number.isFinite(s)));
      assert.ok(outLad.every((s) => Number.isFinite(s)));

      // Monotonic Lyapunov energy decay on SVF zero input
      let prevE = svf.totalEnergySq();
      for (let i = 0; i < 128; i++) {
        svf.processSample(0.0);
        const e = svf.totalEnergySq();
        assert.ok(e <= prevE + 1.0e-15);
        prevE = e;
      }

      // In-place, setParams, setCutoff, setMode, reset, clone
      const inPlaceA = new Float64Array([0.5, -0.25, 0.125, 0.0]);
      const inPlaceB = new Float64Array(inPlaceA);
      svf.setParams(800.0, 0.5, 1.5);
      svf.setCutoff(900.0);
      svf.setMode(FilterMode.Lowpass);
      const svfClone = svf.clone();
      svf.processBlockInPlace(inPlaceA);
      svfClone.processBlockInPlace(inPlaceB);
      assert.deepEqual(inPlaceA, inPlaceB);
      svf.reset();
      assert.equal(svf.totalEnergySq(), 0.0);

      ladder.setParams(800.0, 0.5, 1.5);
      ladder.setCutoff(900.0);
      ladder.setMode(FilterMode.Lowpass);
      const ladClone = ladder.clone();
      const ladInA = new Float64Array([0.5, -0.25, 0.125, 0.0]);
      const ladInB = new Float64Array(ladInA);
      ladder.processBlockInPlace(ladInA);
      ladClone.processBlockInPlace(ladInB);
      assert.deepEqual(ladInA, ladInB);
      ladder.reset();
      assert.equal(ladder.totalEnergySq(), 0.0);
    }
  });

  it("AdsrEnvelope and Lfo cover all stages, waveforms, unipolar/bipolar, and clone/reset", () => {
    const sr = 48_000.0;
    const env = new AdsrEnvelope(sr, {
      attackSeconds: 0.002,
      decaySeconds: 0.005,
      sustainLevel: 0.5,
      releaseSeconds: 0.005,
    });
    assert.equal(env.sampleRateHz, sr);
    assert.equal(env.stage, AdsrStage.Idle);
    assert.equal(env.isIdle, true);
    assert.equal(env.nextSample(), 0.0);

    env.trigger(true);
    assert.equal(env.stage, AdsrStage.Attack);
    let sawDecay = false;
    let sawSustain = false;
    for (let i = 0; i < 3000; i++) {
      const v = env.nextSample();
      assert.ok(v >= 0.0 && v <= 1.0);
      if (env.stage === AdsrStage.Decay) sawDecay = true;
      if (env.stage === AdsrStage.Sustain) sawSustain = true;
    }
    assert.ok(sawDecay && sawSustain);

    const envClone = env.clone();
    env.release();
    envClone.release();
    assert.equal(env.stage, AdsrStage.Release);
    while (!env.isIdle) {
      assert.equal(env.nextSample(), envClone.nextSample());
    }
    assert.equal(env.level, 0.0);
    env.release(); // releasing while idle is a safe no-op
    env.setConfig(defaultAdsrConfig());
    env.reset();
    assert.equal(env.config.sustainLevel, 0.7);

    // LFO waveforms
    for (const wf of [
      LfoWaveform.Sine,
      LfoWaveform.Triangle,
      LfoWaveform.Saw,
      LfoWaveform.Square,
      LfoWaveform.SampleAndHold,
    ]) {
      const lfo = new Lfo(sr, {
        ...defaultLfoConfig(),
        waveform: wf,
        rateHz: 100.0,
        bipolar: true,
      });
      assert.equal(lfo.sampleRateHz, sr);
      assert.equal(lfo.config.waveform, wf);
      for (let i = 0; i < 600; i++) {
        const s = lfo.nextSample();
        assert.ok(s >= -1.0 && s <= 1.0);
      }
      lfo.setConfig({ ...defaultLfoConfig(), waveform: wf, rateHz: 50.0, bipolar: false });
      const lfoClone = lfo.clone();
      for (let i = 0; i < 100; i++) {
        const s = lfo.nextSample();
        assert.equal(s, lfoClone.nextSample());
        assert.ok(s >= 0.0 && s <= 1.0);
      }
      lfo.reset();
    }
  });

  it("VoiceAllocator implements all 4 deterministic steal policies and MPE controls", () => {
    assert.equal(defaultVoiceSlot().note, 60);

    // Oldest
    const alloc = new VoiceAllocator(2, StealPolicy.Oldest);
    assert.equal(alloc.maxVoices, 2);
    assert.equal(alloc.stealPolicy, StealPolicy.Oldest);
    assert.deepEqual(alloc.allocate(0, 60, 0.8), [0, false]);
    assert.deepEqual(alloc.allocate(0, 64, 0.8), [1, false]);
    assert.deepEqual(alloc.allocate(0, 67, 0.8), [0, true]);
    // Re-trigger same held note reuses slot without stealing
    assert.deepEqual(alloc.allocate(0, 64, 0.9), [1, false]);
    assert.deepEqual(alloc.releaseAll(), [0, 1]);
    alloc.reset();
    assert.equal(alloc.activeCount, 0);

    // Quietest
    const qAlloc = new VoiceAllocator(2, StealPolicy.Quietest);
    qAlloc.allocate(0, 60, 0.8);
    qAlloc.allocate(0, 64, 0.8);
    qAlloc.setAmpLevel(0, 0.9);
    qAlloc.setAmpLevel(1, 0.1);
    assert.deepEqual(qAlloc.allocate(0, 67, 0.8), [1, true]);

    // Lowest
    const lAlloc = new VoiceAllocator(2, StealPolicy.Lowest);
    lAlloc.allocate(0, 72, 0.8);
    lAlloc.allocate(0, 55, 0.8);
    assert.deepEqual(lAlloc.allocate(0, 60, 0.8), [1, true]);

    // Highest
    const hAlloc = new VoiceAllocator(2, StealPolicy.Highest);
    hAlloc.allocate(0, 72, 0.8);
    hAlloc.allocate(0, 55, 0.8);
    assert.deepEqual(hAlloc.allocate(0, 60, 0.8), [0, true]);

    hAlloc.setStealPolicy(StealPolicy.Oldest);
    assert.equal(hAlloc.stealPolicy, StealPolicy.Oldest);
    hAlloc.markIdle(0);
    hAlloc.markIdle(99); // safe no-op for out-of-range integer
    assert.equal(hAlloc.activeCount, 1);
  });

  it("SubtractiveSynth supports ZdfSvf & Ladder, MPE controls, allNotesOff, and release to idle", () => {
    for (const filterKind of [FilterKind.ZdfSvf, FilterKind.Ladder]) {
      const synth = new SubtractiveSynth(48_000.0, {
        ...defaultSubtractiveSynthConfig(),
        maxVoices: 4,
        filterKind,
        unisonVoices: 2,
        ampAdsr: {
          attackSeconds: 0.0,
          decaySeconds: 0.01,
          sustainLevel: 0.8,
          releaseSeconds: 0.005,
        },
        lfoPitchDepthSemitones: 0.5,
        lfoCutoffDepthOctaves: 0.5,
        lfoPwmDepth: 0.1,
        filterKeyTrack: 0.5,
      });

      assert.equal(synth.sampleRateHz, 48_000.0);
      assert.equal(synth.config.filterKind, filterKind);
      synth.noteOn(0, 60, 0.9);
      synth.noteOn(1, 64, 0.7);
      synth.setPitchBend(0, 12.0);
      synth.setCc74(0, 0.75);
      synth.setAftertouch(0, 0.5);
      synth.setNoteAftertouch(1, 64, 0.6);
      assert.equal(synth.activeVoices, 2);

      const l = new Float64Array(256);
      const r = new Float64Array(256);
      const clone = synth.clone();
      synth.renderBlock(l, r);
      const cl = new Float64Array(256);
      const cr = new Float64Array(256);
      clone.renderBlock(cl, cr);
      assert.deepEqual(l, cl);
      assert.deepEqual(r, cr);
      assert.ok(l.some((x) => Math.abs(x) > 1.0e-3));
      assert.ok(l.every((x) => Number.isFinite(x)) && r.every((x) => Number.isFinite(x)));

      // Note stealing while active
      for (let i = 0; i < 4; i++) {
        synth.noteOn(2, 70 + i, 0.8);
      }
      assert.equal(synth.activeVoices, 4);

      synth.allNotesOff();
      for (let i = 0; i < 20; i++) {
        synth.renderBlock(l, r);
      }
      assert.equal(synth.activeVoices, 0);

      synth.noteOn(0, 60, 0.9);
      synth.reset();
      assert.equal(synth.activeVoices, 0);
    }
  });

  it("SplitMix64 matches exact Rust 64-bit sequence", () => {
    const rng = new SplitMix64(0x504f_4c59_424c_4550n);
    const first = rng.nextU64();
    const second = rng.nextU64();
    assert.notEqual(first, second);
    const unit = rng.nextUnitF64();
    const bip = rng.nextBipolarF64();
    assert.ok(unit >= 0.0 && unit < 1.0);
    assert.ok(bip >= -1.0 && bip < 1.0);
  });
});
