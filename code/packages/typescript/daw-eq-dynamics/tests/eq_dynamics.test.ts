import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  Compressor,
  DetectionMode,
  EqBandType,
  EqTopology,
  GateState,
  LookaheadLimiter,
  LoudnessMeter,
  NoiseGate,
  ParametricEq,
  SURROUND_WEIGHT,
  dbToLinear,
  defaultCompressorConfig,
  defaultEqBand,
  defaultLookaheadLimiterConfig,
  defaultNoiseGateConfig,
  flushDenormal,
  linearToDbFloored,
  measureTruePeak,
  msToSamples,
  softKneeGainReductionDb,
  verifyBiquadPoles,
  type EqBand,
} from "../src/index.js";

function sineWave(freqHz: number, sr: number, len: number, amp: number): Float64Array {
  const out = new Float64Array(len);
  for (let n = 0; n < len; n++) {
    out[n] = amp * Math.sin((2.0 * Math.PI * freqHz * n) / sr);
  }
  return out;
}

describe("DAW05 Unit Tests: ParametricEq, Compressor, Limiter, NoiseGate, LoudnessMeter", () => {
  it("ParametricEq: all band types and topologies are stable and accurate", () => {
    const types: EqBandType[] = [
      EqBandType.Hpf,
      EqBandType.Lpf,
      EqBandType.Bandpass,
      EqBandType.Notch,
      EqBandType.Peaking,
      EqBandType.LowShelf,
      EqBandType.HighShelf,
    ];
    for (const topo of [EqTopology.ZdfSvf, EqTopology.BiquadDf2t]) {
      const bands: EqBand[] = types.map((bt, i) => ({
        enabled: true,
        bandType: bt,
        topology: topo,
        freqHz: 120.0 * (i + 1),
        q: 0.707,
        gainDb:
          bt === EqBandType.Peaking || bt === EqBandType.LowShelf || bt === EqBandType.HighShelf
            ? 6.0
            : 0.0,
      }));
      const eq = new ParametricEq(48_000.0, 2, bands);
      assert.equal(eq.sampleRateHz, 48_000.0);
      assert.equal(eq.channels, 2);
      assert.equal(eq.bandCount, bands.length);
      assert.equal(eq.band(0)?.bandType, EqBandType.Hpf);
      assert.equal(eq.band(-1), undefined);
      assert.equal(eq.band(99), undefined);
      assert.equal(eq.bandMaxPoleRadius(99), undefined);

      for (let i = 0; i < bands.length; i++) {
        const r = eq.bandMaxPoleRadius(i);
        assert.ok(r !== undefined && r < 1.0, `pole radius ${r} >= 1.0`);
      }
      const l = sineWave(1_000.0, 48_000.0, 512, 0.5);
      const r = sineWave(1_000.0, 48_000.0, 512, 0.5);
      eq.processBlock([l, r]);
      for (let i = 0; i < 512; i++) {
        assert.ok(Number.isFinite(l[i]));
        assert.ok(Number.isFinite(r[i]));
      }
    }
  });

  it("ParametricEq: notch attenuates, peaking boosts, bypass/setBand/setBands/reset/processSample work", () => {
    const notch = new ParametricEq(48_000.0, 1, [
      {
        enabled: true,
        bandType: EqBandType.Notch,
        topology: EqTopology.ZdfSvf,
        freqHz: 1_000.0,
        q: 5.0,
        gainDb: 0.0,
      },
    ]);
    const sig = sineWave(1_000.0, 48_000.0, 4_096, 1.0);
    notch.processBlock([sig]);
    let steadyPeak = 0.0;
    for (let i = 3_072; i < 4_096; i++) {
      steadyPeak = Math.max(steadyPeak, Math.abs(sig[i]));
    }
    assert.ok(steadyPeak < 0.05, `notch residual too high: ${steadyPeak}`);

    const peakEq = new ParametricEq(48_000.0, 1, [
      {
        enabled: true,
        bandType: EqBandType.Peaking,
        topology: EqTopology.BiquadDf2t,
        freqHz: 1_000.0,
        q: 2.0,
        gainDb: 6.0,
      },
    ]);
    const sig2 = sineWave(1_000.0, 48_000.0, 4_096, 0.25);
    peakEq.processBlock([sig2]);
    let boostedPeak = 0.0;
    for (let i = 3_072; i < 4_096; i++) {
      boostedPeak = Math.max(boostedPeak, Math.abs(sig2[i]));
    }
    assert.ok(Math.abs(boostedPeak - 0.499) < 0.03, `boosted ${boostedPeak}`);

    // Bypassed band passes audio untouched, setBand & setBands & reset & processSample
    peakEq.setBand(0, { ...defaultEqBand(), enabled: false });
    assert.equal(peakEq.processSample(0, 0.42), 0.42);
    peakEq.reset();
    peakEq.setBands([{ ...defaultEqBand(), topology: EqTopology.BiquadDf2t, gainDb: 3.0 }]);
    const sOut = peakEq.processSample(0, 0.5);
    assert.ok(Number.isFinite(sOut) && sOut > 0.5);
    const cloned = peakEq.clone();
    assert.equal(cloned.processSample(0, 0.25), peakEq.processSample(0, 0.25));
  });

  it("Compressor: soft knee, external sidechain, lookahead, RMS & unlinked modes", () => {
    const comp = new Compressor(48_000.0, 2, {
      ...defaultCompressorConfig(),
      mode: DetectionMode.Peak,
      thresholdDb: -20.0,
      ratio: 4.0,
      kneeDb: 6.0,
      attackMs: 0.5,
      releaseMs: 50.0,
      makeupDb: 0.0,
      lookaheadMs: 2.0,
      rmsWindowMs: 10.0,
      linkChannels: true,
    });
    assert.equal(comp.sampleRateHz, 48_000.0);
    assert.equal(comp.channels, 2);
    assert.equal(comp.lookaheadFrames, 96);
    assert.equal(comp.config.thresholdDb, -20.0);

    const l = new Float64Array(512).fill(0.1);
    const r = new Float64Array(512).fill(0.1);
    const scHot = new Float64Array(512).fill(0.9);
    const tel = comp.processBlock([l, r], [scHot]);
    assert.ok(tel.maxGainReductionDb < -10.0);
    assert.ok(Math.abs(l[500]) < 0.03);
    assert.ok(Math.abs(l[500] - r[500]) < 1e-12);

    // Unlinked RMS mode with matched 2-ch sidechain and setConfig / reset
    comp.setConfig({
      ...defaultCompressorConfig(),
      mode: DetectionMode.Rms,
      linkChannels: false,
      lookaheadMs: 0.0,
      kneeDb: 0.0,
      attackMs: 0.0,
    });
    assert.equal(comp.lookaheadFrames, 0);
    comp.reset();
    const ul = new Float64Array(256).fill(0.8);
    const ur = new Float64Array(256).fill(0.05);
    const scL = new Float64Array(256).fill(0.9);
    const scR = new Float64Array(256).fill(0.001);
    const uTel = comp.processBlock([ul, ur], [scL, scR]);
    assert.ok(uTel.maxGainReductionDb < 0.0);
    assert.ok(Math.abs(ul[250]) < 0.8);
    assert.ok(Math.abs(ur[250] - 0.05) < 1e-12);

    // Mono sidechain in unlinked mode & hard-knee / zero-level checks
    const ml = new Float64Array(64).fill(0.5);
    const mr = new Float64Array(64).fill(0.5);
    const mSc = new Float64Array(64).fill(0.0);
    comp.processBlock([ml, mr], [mSc]);
    assert.equal(softKneeGainReductionDb(0.0, -20.0, 4.0, 6.0), 0.0);
    assert.equal(softKneeGainReductionDb(0.01, -10.0, 4.0, 0.0), 0.0);
    assert.ok(softKneeGainReductionDb(1.0, -10.0, 4.0, 0.0) < 0.0);
    assert.ok(softKneeGainReductionDb(0.25, -12.0, 4.0, 6.0) < 0.0);
  });

  it("LookaheadLimiter: enforces true-peak ceiling on inter-sample overshoot (linked & unlinked)", () => {
    for (const linkChannels of [true, false]) {
      const lim = new LookaheadLimiter(48_000.0, 2, {
        ...defaultLookaheadLimiterConfig(),
        ceilingDb: -1.0,
        lookaheadMs: 5.0,
        releaseMs: 50.0,
        linkChannels,
      });
      assert.equal(lim.sampleRateHz, 48_000.0);
      assert.equal(lim.channels, 2);
      assert.equal(lim.lookaheadFrames, 240);
      assert.equal(lim.config.linkChannels, linkChannels);
      const ceiling = lim.ceilingLinear;

      const l = new Float64Array(1_024);
      const r = new Float64Array(1_024);
      for (let i = 0; i < 512; i++) {
        const v = Math.floor(i / 2) % 2 === 0 ? 1.5 : -1.5;
        l[i] = v;
        r[i] = -v * 0.8;
      }
      const tel = lim.processBlock([l, r]);
      assert.ok(tel.minGainApplied < 1.0);
      assert.ok(tel.limitedSamples > 0);
      assert.ok(tel.outputPeak <= ceiling + 1e-12);
      const postTp = measureTruePeak([l, r]);
      assert.ok(
        postTp <= ceiling + 1.0e-9,
        `link=${linkChannels}: post true_peak ${postTp} exceeded ceiling ${ceiling}`,
      );

      lim.reset();
      const zeroL = new Float64Array(8);
      const zeroR = new Float64Array(8);
      const zTel = lim.processBlock([zeroL, zeroR]);
      assert.equal(zTel.limitedSamples, 0);
      assert.equal(zTel.minGainApplied, 1.0);
    }

    // Zero lookahead path
    const zeroLa = new LookaheadLimiter(48_000.0, 1, {
      ceilingDb: -3.0,
      lookaheadMs: 0.0,
      releaseMs: 0.0,
      linkChannels: true,
    });
    const mono = new Float64Array([0.0, 2.0, -2.0, 2.0, 0.0]);
    zeroLa.processBlock([mono]);
    assert.ok(measureTruePeak([mono]) <= zeroLa.ceilingLinear + 1.0e-9);
  });

  it("NoiseGate: hysteresis, hold, floor, external sidechain, linked & unlinked", () => {
    const gate = new NoiseGate(1_000.0, 1, {
      ...defaultNoiseGateConfig(),
      thresholdDb: -20.0,
      ratio: 50.0,
      hysteresisDb: 6.0, // close at -26 dB
      attackMs: 0.0,
      holdMs: 10.0, // 10 samples
      releaseMs: 0.0,
      floorDb: -60.0,
      linkChannels: true,
    });
    assert.equal(gate.sampleRateHz, 1_000.0);
    assert.equal(gate.channels, 1);
    assert.equal(gate.closeThresholdDb, -26.0);
    assert.equal(gate.state, GateState.Closed);
    assert.equal(gate.config.floorDb, -60.0);

    // Loud burst (-6 dBFS ~ 0.5) opens gate.
    const burst = new Float64Array(20).fill(0.5);
    const tel1 = gate.processBlock([burst]);
    assert.equal(tel1.state, GateState.Open);
    assert.ok(Math.abs(burst[19] - 0.5) < 1e-9);

    // Signal at -23 dBFS (~0.0708) is between -26 dB and -20 dB: hysteresis keeps gate Open.
    const mid = new Float64Array(25).fill(0.0708);
    const tel2 = gate.processBlock([mid]);
    assert.equal(tel2.state, GateState.Open);
    assert.ok(Math.abs(mid[24] - 0.0708) < 1e-9);

    // Enter Hold phase briefly (5 samples < 10 hold samples) then reopen.
    const silent5 = new Float64Array(5).fill(0.0001);
    const telHold = gate.processBlock([silent5]);
    assert.equal(telHold.state, GateState.Hold);
    const reopen = new Float64Array(2).fill(0.1);
    const telReopen = gate.processBlock([reopen]);
    assert.equal(telReopen.state, GateState.Open);

    // Silence drops through Hold into Closed at floorDb (-60 dB = 0.001x).
    const quiet = new Float64Array(20).fill(0.001);
    const tel3 = gate.processBlock([quiet]);
    assert.equal(tel3.state, GateState.Closed);
    assert.ok(Math.abs(quiet[19]) <= 0.001 * 0.002);

    // Unlinked stereo + sidechain + setConfig + reset
    const stereoGate = new NoiseGate(1_000.0, 2, {
      ...defaultNoiseGateConfig(),
      thresholdDb: -20.0,
      attackMs: 0.0,
      holdMs: 2.0,
      releaseMs: 0.0,
      linkChannels: false,
    });
    const gl = new Float64Array(16).fill(0.5);
    const gr = new Float64Array(16).fill(0.5);
    const sc = new Float64Array(16).fill(0.5);
    stereoGate.processBlockWithSidechain([gl, gr], [sc]);
    assert.ok(Math.abs(gl[15] - 0.5) < 1e-9);
    stereoGate.setConfig({ ...stereoGate.config, floorDb: -40.0, holdMs: 1.0 });
    stereoGate.reset();
    assert.equal(stereoGate.state, GateState.Closed);
  });

  it("LoudnessMeter: ITU-R BS.1770-4 calibration at 48k, 44.1k, 96k and channel layouts", () => {
    for (const sr of [48_000.0, 44_100.0, 96_000.0]) {
      const meter = new LoudnessMeter(sr, 2);
      assert.equal(meter.sampleRateHz, sr);
      assert.equal(meter.channels, 2);
      assert.equal(meter.hopFrames, Math.round(0.1 * sr));
      assert.deepEqual(Array.from(meter.channelWeights), [1.0, 1.0]);

      const frames = Math.floor(sr * 3.5);
      const amp = 0.1; // -20 dBFS peak; stereo 1kHz sine should read ~ -20.0 LUFS
      const sL = sineWave(997.0, sr, frames, amp);
      const sR = new Float64Array(sL);
      let pos = 0;
      let snap = meter.snapshot();
      while (pos < frames) {
        const end = Math.min(pos + 4_096, frames);
        const sliceL = sL.subarray(pos, end);
        const sliceR = sR.subarray(pos, end);
        snap = meter.processBlock([sliceL, sliceR]);
        pos = end;
      }
      assert.ok(
        Math.abs(snap.momentaryLufs - -20.0) < 0.25,
        `sr=${sr} momentary=${snap.momentaryLufs} expected ~ -20.0`,
      );
      assert.ok(
        Math.abs(snap.shortTermLufs - -20.0) < 0.25,
        `sr=${sr} shortTerm=${snap.shortTermLufs} expected ~ -20.0`,
      );
      assert.ok(
        Math.abs(snap.integratedLufs - -20.0) < 0.25,
        `sr=${sr} integrated=${snap.integratedLufs} expected ~ -20.0`,
      );
      assert.ok(snap.truePeak >= snap.samplePeak);

      meter.reset();
      const afterReset = meter.snapshot();
      assert.equal(afterReset.integratedLufs, -144.0);
      assert.equal(afterReset.rmsLinear, 0.0);
    }

    // Channel layout weights (1, 3, 4, 5, 6 channels) and custom weights
    assert.deepEqual(Array.from(new LoudnessMeter(48_000, 1).channelWeights), [1.0]);
    assert.deepEqual(Array.from(new LoudnessMeter(48_000, 3).channelWeights), [1.0, 1.0, 1.0]);
    assert.deepEqual(Array.from(new LoudnessMeter(48_000, 4).channelWeights), [
      1.0,
      1.0,
      SURROUND_WEIGHT,
      SURROUND_WEIGHT,
    ]);
    assert.deepEqual(Array.from(new LoudnessMeter(48_000, 5).channelWeights), [
      1.0,
      1.0,
      1.0,
      SURROUND_WEIGHT,
      SURROUND_WEIGHT,
    ]);
    assert.deepEqual(Array.from(new LoudnessMeter(48_000, 6).channelWeights), [
      1.0,
      1.0,
      1.0,
      0.0,
      SURROUND_WEIGHT,
      SURROUND_WEIGHT,
    ]);
    const custom = LoudnessMeter.withChannelWeights(48_000, [1.0, 0.5]);
    assert.deepEqual(Array.from(custom.channelWeights), [1.0, 0.5]);

    // Sub-hop partial snapshot before first 100 ms completes
    const partial = new LoudnessMeter(48_000, 1);
    const shortTone = sineWave(997.0, 48_000, 1_000, 0.1);
    const pSnap = partial.processBlock([shortTone]);
    assert.ok(pSnap.momentaryLufs > -40.0);
    assert.equal(pSnap.integratedLufs, -144.0);
  });

  it("LoudnessMeter: gating ignores leading silence and quiet background", () => {
    const sr = 48_000.0;
    const meter = new LoudnessMeter(sr, 2);
    const silenceL = new Float64Array(48_000);
    const silenceR = new Float64Array(48_000);
    meter.processBlock([silenceL, silenceR]);
    meter.processBlock([silenceL, silenceR]);

    // Quiet -40 LUFS background passes -70 LUFS absolute gate, excluded by -10 LU relative gate.
    const quietL = sineWave(997.0, sr, 48_000, 0.01);
    const quietR = new Float64Array(quietL);
    meter.processBlock([quietL, quietR]);
    meter.processBlock([quietL, quietR]);

    // 4 seconds of -20 LUFS foreground.
    const toneL = sineWave(997.0, sr, 48_000, 0.1);
    const toneR = new Float64Array(toneL);
    for (let i = 0; i < 4; i++) {
      meter.processBlock([toneL, toneR]);
    }
    const snap = meter.snapshot();
    assert.ok(
      Math.abs(snap.integratedLufs - -20.0) < 0.25,
      `gated integrated=${snap.integratedLufs} expected ~ -20.0`,
    );
  });

  it("Shared helpers: dbToLinear, linearToDbFloored, msToSamples, flushDenormal, verifyBiquadPoles", () => {
    assert.ok(Math.abs(dbToLinear(0.0) - 1.0) < 1e-12);
    assert.equal(linearToDbFloored(0.0, -144.0), -144.0);
    assert.equal(linearToDbFloored(1.0, -144.0), 0.0);
    assert.equal(msToSamples("lookahead_ms", 0.0, 50.0, 48_000.0), 0);
    assert.equal(msToSamples("lookahead_ms", 5.0, 50.0, 48_000.0), 240);
    assert.equal(flushDenormal(-0.0), 0.0);
    assert.ok(Object.is(flushDenormal(-0.0), 0.0));
    assert.ok(verifyBiquadPoles(0.0, 0.25) < 1.0);
    assert.ok(verifyBiquadPoles(-0.5, 0.0) < 1.0);
  });
});
