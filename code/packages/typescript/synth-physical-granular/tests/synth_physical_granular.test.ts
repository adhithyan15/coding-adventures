import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  BidirectionalWaveguide,
  FractionalDelayMode,
  GrainInterpolation,
  GrainWindow,
  GrainWindowType,
  GranularSynth,
  KarplusStrongString,
  ModalResonator,
  SUBNORMAL_THRESHOLD,
  defaultBidirectionalWaveguideConfig,
  defaultGranularConfig,
  defaultKarplusStrongConfig,
  defaultModalMode,
  evalGrainWindow,
  msToSamplesChecked,
  validateBridgeGain,
  validateGrainWindow,
  validateNyquistFreq,
  validatePositiveBounded,
  validateRange,
  validateSampleRate,
} from "../src/index.js";

function dftMag(sig: Float64Array, freq: number, sr: number): number {
  let re = 0.0;
  let im = 0.0;
  for (let n = 0; n < sig.length; n++) {
    const ang = (2.0 * Math.PI * freq * n) / sr;
    re += sig[n] * Math.cos(ang);
    im -= sig[n] * Math.sin(ang);
  }
  return Math.hypot(re, im);
}

describe("SYN03 Physical Modeling & Granular Synthesis Unit Tests", () => {
  it("KarplusStrongString: Thiran passive Lyapunov energy decay, tuning, and setters", () => {
    const sr = 48_000.0;
    const ks = new KarplusStrongString(sr, {
      ...defaultKarplusStrongConfig(),
      frequencyHz: 440.0,
      dampingGain: 0.996,
      brightness: 0.5,
      pickPosition: 0.25,
      fractionalMode: FractionalDelayMode.ThiranAllpass,
    });
    assert.equal(ks.sampleRateHz, sr);
    assert.equal(ks.frequencyHz, 440.0);
    assert.equal(ks.targetFrequencyHz, 440.0);
    assert.ok(ks.minFrequencyHz > 0.0 && ks.minFrequencyHz <= 440.0);
    assert.ok(Math.abs(ks.thiranCoeff) < 1.0);
    assert.ok(Math.abs(ks.bridgeGain) < 1.0);
    assert.ok(ks.lowpassPole > 0.0 && ks.lowpassPole < 1.0);

    ks.pluck(1.0, 0xcafe_baben);
    let prevE = ks.totalEnergySq();
    assert.ok(prevE > 0.0);
    const stepOut = new Float64Array(1);
    for (let i = 0; i < 32; i++) {
      ks.processBlock(null, stepOut);
      const nextE = ks.totalEnergySq();
      assert.ok(nextE <= prevE + 1.0e-12, `KS energy grew: ${prevE} -> ${nextE}`);
      prevE = nextE;
    }

    const tail = new Float64Array(4_000);
    ks.processBlock(null, tail);
    assert.ok(ks.totalEnergySq() < prevE);

    // Zero-frame no-op, setters, glide, and reset
    ks.processBlock(null, new Float64Array(0));
    ks.setPickPosition(0.35);
    ks.setDampingGain(0.99);
    assert.equal(ks.bridgeGain, 0.99);
    ks.setPitchBendSemitones(440.0, 12.0, 10.0);
    assert.ok(Math.abs(ks.targetFrequencyHz - 880.0) < 1.0e-9);
    const glideOut = new Float64Array(480);
    ks.processBlock(null, glideOut);
    assert.ok(Math.abs(ks.frequencyHz - 880.0) < 1.0e-6);

    ks.setFrequency(330.0, 0.0);
    assert.equal(ks.frequencyHz, 330.0);
    ks.reset();
    assert.equal(ks.totalEnergySq(), 0.0);
  });

  it("KarplusStrongString: pick-position comb notches 2nd harmonic and supports bridgeCutoffHz + excitation", () => {
    const sr = 48_000.0;
    const f0 = 240.0;
    const ksCenter = new KarplusStrongString(sr, {
      ...defaultKarplusStrongConfig(),
      frequencyHz: f0,
      dampingGain: 0.999,
      brightness: 1.0,
      pickPosition: 0.5,
    });
    ksCenter.pluck(1.0, 42);
    const buf = new Float64Array(2_000);
    ksCenter.processBlock(null, buf);
    const fund = dftMag(buf, f0, sr);
    const h2 = dftMag(buf, 2.0 * f0, sr);
    assert.ok(fund > 1.0);
    assert.ok(h2 < fund * 0.25);

    // Explicit bridgeCutoffHz, LagrangeCubic, pluckWithExcitation, clone, processBlockWithFreq
    const ksCutoff = new KarplusStrongString(sr, {
      ...defaultKarplusStrongConfig(),
      frequencyHz: 300.0,
      minFrequencyHz: 100.0,
      bridgeCutoffHz: 4_000.0,
      fractionalMode: FractionalDelayMode.LagrangeCubic,
    });
    assert.ok(ksCutoff.lowpassPole > 0.0 && ksCutoff.lowpassPole < 1.0);
    ksCutoff.pluckWithExcitation(new Float64Array(0));
    const exc = new Float64Array(64);
    exc[0] = 0.8;
    exc[1] = -0.4;
    ksCutoff.pluckWithExcitation(exc);
    assert.ok(ksCutoff.totalEnergySq() > 0.0);

    const cloned = ksCutoff.clone();
    const curve = new Float64Array(64);
    for (let i = 0; i < 64; i++) curve[i] = 300.0 + i * 2.0;
    const o1 = new Float64Array(64);
    const o2 = new Float64Array(64);
    ksCutoff.processBlockWithFreq(curve, exc, o1);
    cloned.processBlockWithFreq(curve, exc, o2);
    assert.deepEqual(o1, o2);
    ksCutoff.processBlockWithFreq(new Float64Array(0), null, new Float64Array(0));
  });

  it("BidirectionalWaveguide: passive decay, meend glide, bridgeCutoffHz, and clone parity", () => {
    const sr = 48_000.0;
    const wg = new BidirectionalWaveguide(sr, {
      ...defaultBidirectionalWaveguideConfig(),
      frequencyHz: 220.0,
      bridgeDampingGain: 0.995,
      nutReflectionGain: -1.0,
      fractionalMode: FractionalDelayMode.ThiranAllpass,
    });
    assert.equal(wg.sampleRateHz, sr);
    assert.equal(wg.frequencyHz, 220.0);
    assert.equal(wg.targetFrequencyHz, 220.0);
    assert.equal(wg.bridgeGain, 0.995);
    assert.equal(wg.nutReflectionGain, -1.0);
    assert.ok(wg.minFrequencyHz > 0.0);
    assert.ok(wg.lowpassPole > 0.0);
    assert.ok(Math.abs(wg.thiranCoeff) < 1.0);

    wg.pluck(1.0, 0x1234_5678);
    let prevE = wg.totalEnergySq();
    assert.ok(prevE > 0.0);
    const stepOut = new Float64Array(1);
    for (let i = 0; i < 48; i++) {
      wg.processBlock(null, stepOut);
      const nextE = wg.totalEnergySq();
      assert.ok(nextE <= prevE + 1.0e-12);
      prevE = nextE;
    }

    wg.setPitchBendSemitones(220.0, 7.0, 25.0);
    const glideBuf = new Float64Array(1_200);
    wg.processBlock(null, glideBuf);
    assert.ok(Math.abs(wg.frequencyHz - 220.0 * Math.pow(2.0, 7.0 / 12.0)) < 1.0e-6);
    assert.ok(glideBuf.every((s) => Number.isFinite(s)));

    // Clone and processBlockWithFreq parity
    const wg2 = wg.clone();
    const curve = new Float64Array(32).fill(330.0);
    const exc = new Float64Array(32);
    exc[0] = 0.5;
    const a = new Float64Array(32);
    const b = new Float64Array(32);
    wg.processBlockWithFreq(curve, exc, a);
    wg2.processBlockWithFreq(curve, exc, b);
    assert.deepEqual(a, b);
    wg.processBlock(null, new Float64Array(0));
    wg.processBlockWithFreq(new Float64Array(0), null, new Float64Array(0));
    wg.setFrequency(220.0, 0.0);
    assert.equal(wg.frequencyHz, 220.0);
    wg.reset();
    assert.equal(wg.totalEnergySq(), 0.0);
  });

  it("ModalResonator: strict per-sample energy decay, pole radii, strike, reset, and clone", () => {
    const sr = 48_000.0;
    const modes = [
      { freqHz: 220.0, decaySeconds: 0.8, amplitude: 0.8 },
      { freqHz: 587.0, decaySeconds: 0.4, amplitude: 0.5 },
      { freqHz: 1_240.0, decaySeconds: 0.2, amplitude: 0.3 },
    ];
    const modal = new ModalResonator(sr, modes);
    assert.equal(modal.sampleRateHz, sr);
    assert.equal(modal.modeCount, 3);
    const radii = modal.poleRadii();
    assert.ok(radii instanceof Float64Array);
    assert.equal(radii.length, 3);
    assert.ok(radii.every((r) => r > 0.0 && r < 1.0));

    modal.strike(1.0);
    let prevE = modal.totalEnergySq();
    assert.ok(prevE > 0.0);
    const zIn = new Float64Array([0.0]);
    const zOut = new Float64Array(1);
    for (let i = 0; i < 200; i++) {
      modal.processBlock(zIn, zOut);
      const nextE = modal.totalEnergySq();
      assert.ok(nextE < prevE, `modal energy failed strict decay: ${prevE} -> ${nextE}`);
      prevE = nextE;
    }

    const cloned = modal.clone();
    const inBlk = new Float64Array([0.25, -0.5, 0.125, 0.0]);
    const o1 = new Float64Array(4);
    const o2 = new Float64Array(4);
    modal.processBlock(inBlk, o1);
    cloned.processBlock(inBlk, o2);
    assert.deepEqual(o1, o2);

    modal.processBlock(new Float64Array(0), new Float64Array(0));
    modal.reset();
    assert.equal(modal.totalEnergySq(), 0.0);
  });

  it("GranularSynth: deterministic Hann/Tukey/Gaussian windows, overlap normalization, stereo & config", () => {
    const sr = 48_000.0;
    const src = new Float64Array(4_800);
    for (let n = 0; n < src.length; n++) {
      src[n] = Math.sin((2.0 * Math.PI * 330.0 * n) / sr);
    }

    const windows = [
      GrainWindow.Hann,
      GrainWindow.tukey(0.5),
      GrainWindow.tukey(0.0),
      GrainWindow.gaussian(0.25),
    ];

    for (const window of windows) {
      const cfg = {
        ...defaultGranularConfig(),
        window,
        interpolation: GrainInterpolation.CubicHermite,
        densityHz: 200.0,
        grainDurationMs: 40.0,
        positionSpray: 0.15,
        pitchSpraySemitones: 3.0,
        panSpray: 0.5,
        gain: 1.0,
        seed: 0xdead_beefn,
      };
      const g1 = new GranularSynth(sr, src, cfg);
      const g2 = new GranularSynth(sr, src, cfg);
      assert.equal(g1.sampleRateHz, sr);
      assert.equal(g1.sourceLength, 4_800);
      assert.equal(g1.activeGrainCount, 0);
      assert.equal(g1.config.seed, 0xdead_beefn);

      const l1 = new Float64Array(2_048);
      const r1 = new Float64Array(2_048);
      const l2 = new Float64Array(2_048);
      const r2 = new Float64Array(2_048);
      g1.renderBlock(l1, r1);
      g2.renderStereo([l2, r2]);
      assert.deepEqual(l1, l2);
      assert.deepEqual(r1, r2);
      assert.ok(l1.some((s) => Math.abs(s) > 0.05));
      assert.ok(l1.every((s) => Math.abs(s) <= 1.05));
      assert.ok(r1.every((s) => Math.abs(s) <= 1.05));
    }

    // Window evaluation, setConfig truncation, setSource, clone, reset, single-sample source
    assert.equal(evalGrainWindow(GrainWindow.Hann, 0.5), 1.0);
    assert.equal(evalGrainWindow(GrainWindow.tukey(0.5), 0.5), 1.0);
    assert.ok(
      Math.abs(evalGrainWindow(GrainWindow.tukey(0.5), 0.1) - evalGrainWindow(GrainWindow.tukey(0.5), 0.9)) <
        1.0e-15,
    );
    assert.ok(evalGrainWindow(GrainWindow.gaussian(0.25), 0.5) === 1.0);
    assert.deepEqual(validateGrainWindow({ kind: GrainWindowType.Hann }), GrainWindow.Hann);

    const gs = new GranularSynth(sr, new Float64Array([0.5]), {
      ...defaultGranularConfig(),
      densityHz: 0.0,
      interpolation: GrainInterpolation.Linear,
      maxGrains: 4,
    });
    gs.triggerGrain(0.5, 1.0, 0.0, 1.0);
    gs.triggerGrain(0.5, 1.0, 0.0, 1.0);
    gs.triggerGrain(0.5, 1.0, 0.0, 1.0);
    assert.equal(gs.activeGrainCount, 3);
    gs.setConfig({ ...gs.config, maxGrains: 2 });
    assert.equal(gs.activeGrainCount, 2);

    const gsClone = gs.clone();
    const lA = new Float64Array(64);
    const rA = new Float64Array(64);
    const lB = new Float64Array(64);
    const rB = new Float64Array(64);
    gs.renderBlock(lA, rA);
    gsClone.renderBlock(lB, rB);
    assert.deepEqual(lA, lB);
    assert.deepEqual(rA, rB);

    // High density saturation against maxGrains cap
    const gsSat = new GranularSynth(sr, src, {
      ...defaultGranularConfig(),
      densityHz: 2_000.0,
      grainDurationMs: 50.0,
      maxGrains: 2,
    });
    gsSat.renderBlock(new Float64Array(128), new Float64Array(128));
    assert.equal(gsSat.activeGrainCount, 2);

    gs.setSource(src);
    assert.equal(gs.activeGrainCount, 0);
    gs.reset();
    gs.renderBlock(new Float64Array(0), new Float64Array(0));

    // Waveguide LagrangeCubic high-freq (< 2.0 delay) + integer period + Bidirectional totalEnergySq
    const ksLagHi = new KarplusStrongString(48_000.0, {
      ...defaultKarplusStrongConfig(),
      frequencyHz: 20_000.0,
      brightness: 0.0,
      fractionalMode: FractionalDelayMode.LagrangeCubic,
    });
    ksLagHi.pluck(0.5, 11);
    ksLagHi.processBlock(null, new Float64Array(16));
    assert.ok(ksLagHi.totalEnergySq() >= 0.0);

    const ksLagExact = new KarplusStrongString(48_000.0, {
      ...defaultKarplusStrongConfig(),
      frequencyHz: 2_400.0,
      brightness: 1.0,
      fractionalMode: FractionalDelayMode.LagrangeCubic,
    });
    ksLagExact.pluck(0.5, 12);
    ksLagExact.processBlock(null, new Float64Array(8));
    assert.ok(ksLagExact.totalEnergySq() > 0.0);

    const wgLag = new BidirectionalWaveguide(48_000.0, {
      ...defaultBidirectionalWaveguideConfig(),
      frequencyHz: 220.0,
      fractionalMode: FractionalDelayMode.LagrangeCubic,
    });
    wgLag.pluck(0.5, 13);
    wgLag.processBlock(null, new Float64Array(8));
    assert.ok(wgLag.totalEnergySq() > 0.0);

    const wgLagHi = new BidirectionalWaveguide(48_000.0, {
      ...defaultBidirectionalWaveguideConfig(),
      frequencyHz: 20_000.0,
      brightness: 1.0,
      fractionalMode: FractionalDelayMode.LagrangeCubic,
    });
    wgLagHi.pluck(0.5, 14);
    wgLagHi.processBlock(null, new Float64Array(8));
    assert.ok(wgLagHi.totalEnergySq() >= 0.0);
  });

  it("Validation helpers cover boundary and valid paths cleanly", () => {
    assert.equal(validateSampleRate(48_000.0), 48_000.0);
    assert.equal(validateRange("x", 5e-324, 0.0, 1.0), 0.0);
    assert.equal(validatePositiveBounded("p", 0.5, 0.1, 1.0), 0.5);
    assert.equal(validateNyquistFreq("f", 440.0, 48_000.0, 10.0), 440.0);
    assert.equal(validateBridgeGain("g", 0.999_999), 0.999_999);
    assert.equal(msToSamplesChecked("d", 0.0, 48_000.0, 100), 0);
    assert.equal(msToSamplesChecked("d", 10.0, 48_000.0, 1000), 480);
    assert.equal(defaultModalMode().freqHz, 440.0);
    assert.ok(SUBNORMAL_THRESHOLD === 1.0e-30);
  });
});
