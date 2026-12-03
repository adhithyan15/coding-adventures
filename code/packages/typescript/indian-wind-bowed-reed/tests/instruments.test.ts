import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  Bansuri,
  DcBlocker,
  FormantBank,
  FormantFilter,
  Harmonium,
  MAX_BLOCK_SAMPLES,
  MAX_TARAF_STRINGS,
  MAX_VOICES,
  MIN_FREQ_HZ,
  MAX_FREQ_HZ,
  OnePoleLoss,
  PitchExpression,
  ReedBankMode,
  SUBNORMAL_THRESHOLD,
  Sarangi,
  Shehnai,
  SplitMix64,
  TuningSystem,
  WaveguideDelay,
  clampDerivedFreqHz,
  defaultBansuriConfig,
  defaultHarmoniumConfig,
  defaultSarangiConfig,
  defaultShehnaiConfig,
} from "../src/index.js";

function assertAudioHygienic(buf: Float64Array): void {
  for (let i = 0; i < buf.length; i++) {
    const s = buf[i];
    assert.ok(Number.isFinite(s), `non-finite sample ${s}`);
    assert.ok(s >= -1.0 && s <= 1.0, `sample out of [-1, 1]: ${s}`);
    assert.ok(s === 0.0 || Math.abs(s) >= SUBNORMAL_THRESHOLD, `subnormal sample ${s}`);
    assert.ok(!Object.is(s, -0.0), "negative zero emitted");
  }
}

function dftMagnitudeAt(samples: Float64Array, freqHz: number, sr: number): number {
  let re = 0.0;
  let im = 0.0;
  const step = (2.0 * Math.PI * freqHz) / sr;
  for (let n = 0; n < samples.length; n++) {
    const ang = step * n;
    re += samples[n] * Math.cos(ang);
    im -= samples[n] * Math.sin(ang);
  }
  return Math.sqrt(re * re + im * im) / samples.length;
}

function peakFreqInBand(
  samples: Float64Array,
  sr: number,
  fMin: number,
  fMax: number,
  steps: number,
): [number, number] {
  let bestF = fMin;
  let bestMag = -1.0;
  for (let i = 0; i <= steps; i++) {
    const f = fMin + (fMax - fMin) * (i / steps);
    const mag = dftMagnitudeAt(samples, f, sr);
    if (mag > bestMag) {
      bestMag = mag;
      bestF = f;
    }
  }
  return [bestF, bestMag];
}

describe("IND03 Unit & Physical Acoustic Tests", () => {
  it("SplitMix64 matches golden vectors, unit/bipolar bounds, reset, and clone", () => {
    const rng = new SplitMix64(0n);
    assert.equal(rng.nextU64(), 16294208416658607535n);
    assert.equal(rng.nextU64(), 7960286522194355700n);
    assert.equal(rng.nextU64(), 487617019471545679n);
    const cloned = rng.clone();
    assert.equal(rng.nextU64(), cloned.nextU64());
    const u = rng.nextUnitF64();
    assert.ok(u >= 0.0 && u < 1.0);
    const b = rng.nextBipolarF64();
    assert.ok(b >= -1.0 && b < 1.0);
    rng.reset(0);
    assert.equal(rng.nextU64(), 16294208416658607535n);
  });

  it("Bore primitives: WaveguideDelay, OnePoleLoss, DcBlocker, FormantBank, PitchExpression", () => {
    const delay = new WaveguideDelay(64);
    assert.equal(delay.maxDelay, 64);
    delay.push(1.0);
    delay.push(0.5);
    assert.ok(Math.abs(delay.readFractional(1.5) - 0.75) < 1e-12);
    const delayCopy = delay.clone();
    assert.equal(delayCopy.readFractional(1.5), delay.readFractional(1.5));
    delay.reset();
    assert.equal(delay.readFractional(1.0), 0.0);

    const loss = new OnePoleLoss(0.9);
    assert.equal(loss.damping, 0.9);
    let y = 0.0;
    for (let i = 0; i < 500; i++) {
      y = loss.process(0.5);
    }
    assert.ok(Math.abs(y - 0.5) < 1e-10);
    loss.setDamping(0.5);
    assert.equal(loss.damping, 0.5);
    loss.reset();
    assert.equal(loss.process(0.0), 0.0);

    const dc = new DcBlocker(0.99);
    assert.equal(dc.poleRadius, 0.99);
    let dcy = 0.0;
    for (let i = 0; i < 2000; i++) {
      dcy = dc.process(0.5);
    }
    assert.ok(Math.abs(dcy) < 1e-3);
    const dcCopy = dc.clone();
    assert.equal(dcCopy.process(0.1), dc.process(0.1));
    dc.reset();

    const emptyBank = new FormantBank([], 48_000);
    assert.equal(emptyBank.length, 0);
    assert.equal(emptyBank.isEmpty, true);
    assert.equal(emptyBank.process(0.5), 0.0);

    const formant = new FormantFilter({ freqHz: 1_000, bandwidthHz: 120, gain: 1.5 }, 48_000);
    assert.ok(formant.poleRadius < 1.0);
    let fy = 0.0;
    for (let i = 0; i < 6_000; i++) {
      fy = formant.process(0.5);
    }
    assert.ok(Math.abs(fy) < 1e-12);

    const expr = new PitchExpression(48_000, 440, 0.05, 5.0, 10.0);
    expr.setMeendCents(200);
    assert.ok(expr.targetFreqHz() > 490 && expr.targetFreqHz() < 498);
    expr.setGlideSeconds(0.0);
    assert.ok(expr.nextFreqHz() > 490);
    assert.ok(Math.abs(expr.currentCents - 200) < 1e-9);
    expr.setTargetFrequency(220);
    expr.setGamaka(0.0, 0.0);
    expr.triggerMurki(150, 0.02);
    for (let i = 0; i < 1200; i++) {
      expr.nextFreqHz();
    }
    expr.reset();
    assert.equal(expr.currentCents, 0.0);
  });

  it("Bansuri self-oscillates, glides with meend/murki, and is deterministic across reset & clone", () => {
    const cfg = defaultBansuriConfig(48_000);
    const flute = new Bansuri(cfg);
    assert.equal(flute.sampleRateHz, 48_000);
    assert.equal(flute.breathPressure, cfg.breathPressure);

    const block = new Float64Array(1024);
    flute.renderBlock(block);
    assertAudioHygienic(block);

    let energy = 0.0;
    for (let i = 0; i < block.length; i++) energy += block[i] * block[i];
    assert.ok(energy > 0.1, `bansuri failed to sustain oscillation: ${energy}`);

    flute.setMeendCents(200);
    flute.triggerMurki(150, 0.04);
    flute.setMeendGlideSeconds(0.03);
    flute.setGamaka(6.0, 15.0);
    flute.renderBlock(block);
    assertAudioHygienic(block);
    const target = flute.targetFrequencyHz();
    assert.ok(target > 360 && target < 380, `unexpected target freq ${target}`);

    flute.setBreathPressure(0.0);
    flute.setTargetFrequency(440);
    flute.renderBlock(new Float64Array(64));

    const b1 = new Bansuri(defaultBansuriConfig(44_100));
    const b2 = new Bansuri(defaultBansuriConfig(44_100));
    const out1 = new Float64Array(512);
    const out2 = new Float64Array(512);
    b1.renderBlock(out1);
    b2.renderBlock(out2);
    assert.deepEqual(out1, out2);
    const cloned = b1.clone();
    const c1 = new Float64Array(128);
    const c2 = new Float64Array(128);
    b1.renderBlock(c1);
    cloned.renderBlock(c2);
    assert.deepEqual(c1, c2);

    b1.reset();
    const out3 = new Float64Array(512);
    b1.renderBlock(out3);
    assert.deepEqual(out1, out3);
  });

  it("Shehnai quad-reed and nasal formants render cleanly", () => {
    const cfg = defaultShehnaiConfig(48_000);
    const shehnai = new Shehnai(cfg);
    assert.equal(shehnai.sampleRateHz, 48_000);
    assert.equal(shehnai.formantCount, 4);

    const block = new Float64Array(2048);
    shehnai.renderBlock(block);
    shehnai.renderBlock(block);
    assertAudioHygienic(block);

    let energy = 0.0;
    for (let i = 0; i < block.length; i++) energy += block[i] * block[i];
    assert.ok(energy > 0.1, `shehnai failed to produce sustained tone: ${energy}`);

    shehnai.setTargetFrequency(392.0);
    assert.ok(Math.abs(shehnai.targetFrequencyHz() - 392.0) < 1e-9);
    shehnai.setMeendCents(100);
    shehnai.setGamaka(7.0, 25.0);
    shehnai.triggerMurki(-120, 0.03);
    shehnai.setBreathPressure(0.9);
    shehnai.renderBlock(block);
    assertAudioHygienic(block);

    const cloned = shehnai.clone();
    const a = new Float64Array(64);
    const b = new Float64Array(64);
    shehnai.renderBlock(a);
    cloned.renderBlock(b);
    assert.deepEqual(a, b);
    shehnai.reset();
  });

  it("Harmonium 22-Shruti vs 12-TET, bellows decay, drones, and 32-voice cap", () => {
    const h = new Harmonium(defaultHarmoniumConfig(48_000));
    assert.equal(h.sampleRateHz, 48_000);
    assert.equal(h.tuning, TuningSystem.Shruti22);

    const fShruti = h.tuningFreqHz(7, 0);
    h.setTuning(TuningSystem.TwelveTet);
    const fTet = h.tuningFreqHz(4, 0);
    assert.ok(Math.abs((fShruti * 4.0) / 5.0 - 261.625_565_300_598_6) < 1e-6);
    assert.ok(Math.abs(fTet - fShruti) > 1.5);

    h.setTuning(TuningSystem.Shruti22);
    h.pumpBellows(1.0);
    h.noteOn(0, 0, 0.9);
    h.noteOn(13, 0, 0.8);
    h.setDroneStop(0, { enabled: true, degree: 0, octaveOffset: -1, gain: 0.5 });
    const d0 = h.droneStop(0);
    assert.ok(Object.isFrozen(d0));
    assert.equal(d0.enabled, true);

    const b1 = new Float64Array(512);
    h.renderBlock(b1);
    assertAudioHygienic(b1);
    const pAfter1 = h.bellowsPressure;
    assert.ok(pAfter1 > 0.5 && pAfter1 < 1.0);

    const b2 = new Float64Array(4096);
    for (let i = 0; i < 20; i++) {
      h.renderBlock(b2);
      assertAudioHygienic(b2);
    }
    assert.ok(h.bellowsPressure < pAfter1 * 0.4);

    // Reed modes, coupler, release, and voice stealing
    h.setPumpRate(2.0);
    h.pumpBellows(1.0);
    h.setReedBank(ReedBankMode.Triple, 6.0, true);
    for (let oct = -1; oct <= 1; oct++) {
      for (let deg = 0; deg < 22; deg++) {
        h.noteOn(deg, oct, 0.8);
      }
    }
    assert.equal(h.activeVoiceCount, MAX_VOICES);
    h.noteOff(0, 0);
    h.noteOn(1, 0, 0.0);
    const b3 = new Float64Array(512);
    h.renderBlock(b3);
    assertAudioHygienic(b3);

    h.setReedBank(ReedBankMode.Single, 0.0, false);
    h.renderBlock(new Float64Array(256));
    const cloned = h.clone();
    const r1 = new Float64Array(64);
    const r2 = new Float64Array(64);
    h.renderBlock(r1);
    cloned.renderBlock(r2);
    assert.deepEqual(r1, r2);
    h.reset();
    assert.equal(h.activeVoiceCount, 0);
  });

  it("Sarangi sympathetic taraf resonates, decays passively, and supports 36 strings", () => {
    const cfg = defaultSarangiConfig(48_000);
    cfg.gamakaDepthCents = 0.0;
    cfg.tarafStrings = [
      { freqHz: cfg.mainStringFreqsHz[0], damping: 0.05, coupling: 0.85 },
      { freqHz: 371.0, damping: 0.05, coupling: 0.85 },
    ];
    const sarangi = new Sarangi(cfg);
    assert.equal(sarangi.sampleRateHz, 48_000);
    assert.equal(sarangi.activeString, 0);
    assert.equal(sarangi.tarafCount, 2);
    assert.equal(sarangi.bridgeCoupling, 0.65);

    const block = new Float64Array(2048);
    let matchAcc = 0.0;
    let mismatchAcc = 0.0;
    for (let iter = 0; iter < 16; iter++) {
      for (let i = 0; i < block.length; i++) {
        block[i] = sarangi.processSample();
        if (iter >= 12) {
          matchAcc += sarangi.tarafWaveAmplitude(0);
          mismatchAcc += sarangi.tarafWaveAmplitude(1);
        }
      }
      assertAudioHygienic(block);
    }
    assert.ok(
      matchAcc > mismatchAcc * 4.0,
      `matched sympathetic string (${matchAcc}) should resonate >4x detuned (${mismatchAcc})`,
    );

    sarangi.setBow(0.0, 0.0);
    const tailA = new Float64Array(2048);
    const tailB = new Float64Array(2048);
    sarangi.renderBlock(tailA);
    for (let i = 0; i < 8; i++) {
      sarangi.renderBlock(tailB);
    }
    let rmsA = 0.0;
    let rmsB = 0.0;
    for (let i = 0; i < 2048; i++) {
      rmsA += tailA[i] * tailA[i];
      rmsB += tailB[i] * tailB[i];
    }
    assert.ok(rmsB < rmsA, `unbowed sarangi must decay passively: rmsA=${rmsA}, rmsB=${rmsB}`);

    // 36 taraf strings + expression setters
    const cfg36 = defaultSarangiConfig(48_000);
    cfg36.tarafStrings = Array.from({ length: MAX_TARAF_STRINGS }, (_, i) => ({
      freqHz: 180.0 + i * 18.0,
      damping: 0.1,
      coupling: 0.7,
    }));
    const sar36 = new Sarangi(cfg36);
    assert.equal(sar36.tarafCount, 36);
    sar36.selectMainString(1);
    sar36.setBowPosition(0.18);
    sar36.setBridgeCoupling(0.5);
    sar36.setMeendCents(350);
    sar36.setGamaka(6.0, 20.0);
    sar36.triggerMurki(120, 0.03);
    sar36.setTargetFrequency(330.0);
    sar36.setTarafStrings([{ freqHz: 261.63, damping: 0.1, coupling: 0.6 }]);
    assert.equal(sar36.tarafCount, 1);
    const out = new Float64Array(512);
    sar36.renderBlock(out);
    assertAudioHygienic(out);
    sar36.reset();
  });

  it("Derived frequency clamps within Nyquist bounds and long-horizon pitch accuracy holds", () => {
    assert.equal(clampDerivedFreqHz(50_000.0, 8_000.0), 3_600.0);
    assert.equal(clampDerivedFreqHz(2.0, 8_000.0), MIN_FREQ_HZ);
    assert.equal(clampDerivedFreqHz(50_000.0, 192_000.0), MAX_FREQ_HZ);

    for (const sr of [8_000.0, 48_000.0, 192_000.0]) {
      const warmupSamples = Math.floor(sr * 0.55);
      const measureBlocks = sr > 96_000.0 ? 4 : 1;
      const measureLen = MAX_BLOCK_SAMPLES * measureBlocks;

      const bCfg = defaultBansuriConfig(sr);
      bCfg.breathNoiseLevel = 0.0;
      bCfg.gamakaDepthCents = 0.0;
      const bTarget = bCfg.baseFreqHz;
      const bansuri = new Bansuri(bCfg);
      const tmp = new Float64Array(MAX_BLOCK_SAMPLES);
      let rem = warmupSamples;
      while (rem > 0) {
        const n = Math.min(rem, MAX_BLOCK_SAMPLES);
        bansuri.renderBlock(tmp.subarray(0, n));
        rem -= n;
      }
      const bMeas = new Float64Array(measureLen);
      for (let off = 0; off < measureLen; off += MAX_BLOCK_SAMPLES) {
        const chunk = bMeas.subarray(off, off + MAX_BLOCK_SAMPLES);
        bansuri.renderBlock(chunk);
        assertAudioHygienic(chunk);
      }
      let bSumSq = 0.0;
      for (let i = 0; i < bMeas.length; i++) bSumSq += bMeas[i] * bMeas[i];
      const bRms = Math.sqrt(bSumSq / measureLen);
      assert.ok(bRms > 0.05, `bansuri decayed at sr=${sr}: rms=${bRms}`);
      const [bPeak] = peakFreqInBand(bMeas, sr, bTarget * 0.7, bTarget * 1.3, 120);
      const bCents = Math.abs(1200.0 * Math.log2(bPeak / bTarget));
      assert.ok(bCents <= 30.0, `bansuri sr=${sr} pitch drift ${bCents}c`);

      const sCfg = defaultShehnaiConfig(sr);
      sCfg.gamakaDepthCents = 0.0;
      const sTarget = sCfg.baseFreqHz;
      const shehnai = new Shehnai(sCfg);
      rem = warmupSamples;
      while (rem > 0) {
        const n = Math.min(rem, MAX_BLOCK_SAMPLES);
        shehnai.renderBlock(tmp.subarray(0, n));
        rem -= n;
      }
      const sMeas = new Float64Array(measureLen);
      for (let off = 0; off < measureLen; off += MAX_BLOCK_SAMPLES) {
        const chunk = sMeas.subarray(off, off + MAX_BLOCK_SAMPLES);
        shehnai.renderBlock(chunk);
        assertAudioHygienic(chunk);
      }
      let sSumSq = 0.0;
      for (let i = 0; i < sMeas.length; i++) sSumSq += sMeas[i] * sMeas[i];
      const sRms = Math.sqrt(sSumSq / measureLen);
      assert.ok(sRms > 0.05, `shehnai decayed at sr=${sr}: rms=${sRms}`);
      const [sPeak] = peakFreqInBand(sMeas, sr, sTarget * 0.7, sTarget * 1.3, 120);
      const sCents = Math.abs(1200.0 * Math.log2(sPeak / sTarget));
      assert.ok(sCents <= 30.0, `shehnai sr=${sr} pitch drift ${sCents}c`);
    }

    // Sarangi f0 dominance over 2*f0
    const sr = 48_000.0;
    const sarCfg = defaultSarangiConfig(sr);
    sarCfg.gamakaDepthCents = 0.0;
    const f0 = sarCfg.mainStringFreqsHz[0];
    const sarangi = new Sarangi(sarCfg);
    const tmp = new Float64Array(MAX_BLOCK_SAMPLES);
    for (let i = 0; i < 7; i++) sarangi.renderBlock(tmp);
    const meas = new Float64Array(MAX_BLOCK_SAMPLES);
    sarangi.renderBlock(meas);
    assertAudioHygienic(meas);
    const magF0 = dftMagnitudeAt(meas, f0, sr);
    const mag2F0 = dftMagnitudeAt(meas, 2.0 * f0, sr);
    const [peakF] = peakFreqInBand(meas, sr, f0 * 0.7, f0 * 1.3, 120);
    const sarCents = Math.abs(1200.0 * Math.log2(peakF / f0));
    assert.ok(magF0 > mag2F0, `sarangi octave-locked: magF0=${magF0}, mag2F0=${mag2F0}`);
    assert.ok(sarCents <= 25.0, `sarangi pitch drift ${sarCents}c`);
  });
});
