import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  AudioRegion,
  BiquadState,
  ChannelWeights,
  ClipRegion,
  KWeightingFilter,
  LoudnessConfig,
  LoudnessReport,
  OnsetConfig,
  SpectralConfig,
  SpectralEditorError,
  SpectralMask,
  SpectralRegion,
  SpectralSpotHeal,
  TruncateSilenceConfig,
  WindowType,
  WorkBudget,
  applySpectralMasks,
  applySpectralMasksBlock,
  applySpectralMasksBlockInplace,
  applySpotHeal,
  applySpotHealBlock,
  chargeWorkBudget,
  dbToLinear,
  finalizeBiquad,
  findClipping,
  findClippingMono,
  findOnsets,
  findOnsetsSimple,
  findSilence,
  findSilenceMono,
  findSound,
  findSoundMono,
  flushSubnormalAbs,
  hpss,
  irfftScalar,
  measureLoudness,
  measureTruePeak4x,
  normalizeLufs,
  normalizeLufsInplace,
  phaseCorrelation,
  resolveChannelWeights,
  rfftScalar,
  spectralFreeze,
  spectralMorph,
  truncateSilence,
  truncateSilenceMono,
  validateChannels,
  validateClipThresholdMilli,
  validateFeatherBins,
  validateFeatherFrames,
  validateInputFrames,
  validateMaskCount,
  validateMaskGainCdb,
  validateMinRun,
  validateOutputFrames,
  validateSampleRateInt,
  validateSpectralRegionFrames,
  validateSpotRadius,
  verifyBiquadPoles,
} from "../src/index.js";

function sineWave(sr: number, frames: number, freqHz: number, amp = 0.5, phase = 0.0): Float64Array {
  const out = new Float64Array(frames);
  for (let i = 0; i < frames; i++) {
    out[i] = amp * Math.sin((2.0 * Math.PI * freqHz * i) / sr + phase);
  }
  return out;
}

function rms(buf: Float64Array, start = 0, end = buf.length): number {
  let sq = 0.0;
  for (let i = start; i < end; i++) {
    sq += buf[i] * buf[i];
  }
  return Math.sqrt(sq / Math.max(1, end - start));
}

describe("AUD04 Spectral Editing, Finders, and Loudness Unit Suite", () => {
  it("FFT roundtrip and window types work deterministically", () => {
    const n = 64;
    const x = sineWave(48_000, n, 1_500, 0.75);
    const budget = new WorkBudget();
    const spec = rfftScalar(x, budget);
    const rec = irfftScalar(spec, n, budget);
    for (let i = 0; i < n; i++) {
      assert.ok(Math.abs(rec[i] - x[i]) < 1.0e-11);
    }

    for (const w of [
      WindowType.Rectangular,
      WindowType.Hamming,
      WindowType.Hann,
      WindowType.Blackman,
    ]) {
      const cfg = new SpectralConfig({
        sampleRateHz: 48_000,
        fftSize: 256,
        hopSize: 64,
        window: w,
      });
      const y = applySpectralMasks(x, cfg, []);
      assert.equal(y.length, x.length);
      for (let i = 0; i < x.length; i++) {
        assert.ok(Math.abs(y[i] - x[i]) < 1.0e-6);
      }
    }
  });

  it("SpectralMask attenuates targeted band/time while preserving untouched bins", () => {
    const sr = 48_000;
    const n = 16_384;
    const low = sineWave(sr, n, 500, 0.4);
    const high = sineWave(sr, n, 4_000, 0.4);
    const sig = new Float64Array(n);
    for (let i = 0; i < n; i++) {
      sig[i] = low[i] + high[i];
    }

    const region = new SpectralRegion(4_096, 12_288, 3_200, 4_800, 4, 2, sr);
    const mask = new SpectralMask(region, -48.0);
    const cfg = new SpectralConfig({ sampleRateHz: sr, fftSize: 2_048, hopSize: 512 });

    const out = applySpectralMasks(sig, cfg, [mask]);
    assert.equal(out.length, n);
    // Mid-section energy should drop noticeably because 4000 Hz was attenuated
    const inMid = rms(sig, 5_000, 11_000);
    const outMid = rms(out, 5_000, 11_000);
    assert.ok(outMid < inMid * 0.85, `expected attenuation: outMid=${outMid}, inMid=${inMid}`);

    // Unity 0 dB mask preserves signal
    const unity = applySpectralMasks(sig, cfg, [new SpectralMask(region, 0.0)]);
    for (let i = 0; i < n; i++) {
      assert.ok(Math.abs(unity[i] - sig[i]) < 1.0e-6);
    }

    // Multi-channel block and in-place variants
    const blockOut = applySpectralMasksBlock([sig, sig], cfg, [mask]);
    assert.equal(blockOut.length, 2);
    const inplace = [new Float64Array(sig), new Float64Array(sig)];
    applySpectralMasksBlockInplace(inplace, cfg, [mask]);
    for (let i = 0; i < n; i++) {
      assert.ok(Math.abs(inplace[0][i] - blockOut[0][i]) < 1.0e-12);
    }
  });

  it("SpectralSpotHeal repairs localized impulse/tone defects and supports multi-channel", () => {
    const sr = 48_000;
    const n = 8_192;
    const base = sineWave(sr, n, 440, 0.35);
    const corrupted = new Float64Array(base);
    // Inject narrowband burst around frame 4096 at ~3000 Hz
    for (let i = 3_800; i < 4_400; i++) {
      corrupted[i] += 0.5 * Math.sin((2.0 * Math.PI * 3_000 * i) / sr);
    }
    const region = new SpectralRegion(3_600, 4_600, 2_400, 3_600, 2, 2, sr);
    const heal = new SpectralSpotHeal(region, 4, 1.0);
    const cfg = new SpectralConfig({ sampleRateHz: sr, fftSize: 1_024, hopSize: 256 });

    const healed = applySpotHeal(corrupted, cfg, [heal]);
    const errBefore = rms(
      Float64Array.from(corrupted, (v, idx) => v - base[idx]),
      3_900,
      4_300,
    );
    const errAfter = rms(
      Float64Array.from(healed, (v, idx) => v - base[idx]),
      3_900,
      4_300,
    );
    assert.ok(errAfter < errBefore * 0.5, `errBefore=${errBefore}, errAfter=${errAfter}`);

    // Strength 0.0 is a no-op heal
    const zeroHeal = new SpectralSpotHeal(region, 2, 0.0);
    const noOp = applySpotHeal(corrupted, cfg, [zeroHeal]);
    assert.equal(noOp.length, n);

    const blockHealed = applySpotHealBlock([corrupted, corrupted], cfg, [heal]);
    assert.equal(blockHealed.length, 2);
    assert.ok(Math.abs(blockHealed[0][4_096] - healed[4_096]) < 1.0e-12);
  });

  it("spectralFreeze, spectralMorph, and hpss produce coherent outputs", () => {
    const sr = 48_000;
    const n = 4_096;
    const cfg = new SpectralConfig({ sampleRateHz: sr, fftSize: 512, hopSize: 128 });
    const toneA = sineWave(sr, n, 440, 0.5);
    const toneB = sineWave(sr, n, 880, 0.5);

    const frozen = spectralFreeze(toneA, cfg, 1_024, 6_144);
    assert.equal(frozen.length, 6_144);
    assert.ok(rms(frozen, 1_000, 5_000) > 0.1);

    const morphed = spectralMorph(toneA, toneB, cfg, 0.5);
    assert.equal(morphed.length, n);
    assert.ok(rms(morphed) > 0.1);

    // Mixed signal with steady tone + sharp click for HPSS
    const mix = new Float64Array(n);
    for (let i = 0; i < n; i++) {
      mix[i] = 0.4 * Math.sin((2.0 * Math.PI * 500 * i) / sr);
    }
    mix[2_048] += 0.9;
    const [harm, perc] = hpss(mix, cfg, 9, 9, 1.5);
    assert.equal(harm.length, n);
    assert.equal(perc.length, n);
    assert.ok(rms(harm) > 0.1);
    assert.ok(Math.abs(perc[2_048]) > 0.05);
  });

  it("findSilence, findSound, findClipping, phaseCorrelation, findOnsets, and truncateSilence work", () => {
    const sr = 48_000;
    const sig = new Float64Array(24_000);
    for (let i = 0; i < 4_800; i++) {
      sig[i] = 0.5 * Math.sin((2.0 * Math.PI * 440 * i) / sr + 0.5);
    }
    for (let i = 19_200; i < 24_000; i++) {
      sig[i] = 0.5 * Math.sin((2.0 * Math.PI * 440 * i) / sr + 0.5);
    }

    const sil = findSilenceMono(sig, sr, -40.0, 100.0);
    assert.equal(sil.length, 1);
    assert.equal(sil[0].startFrame, 4_800);
    assert.equal(sil[0].endFrame, 19_200);
    assert.equal(sil[0].lenFrames(), 14_400);
    assert.ok(Math.abs(sil[0].durationMs(sr) - 300.0) < 1.0e-6);
    assert.equal(sil[0].durationMs(0), 0.0);

    const snd = findSoundMono(sig, sr, -40.0, 50.0);
    assert.equal(snd.length, 2);
    assert.equal(findSilence([sig, sig], sr, -40.0, 100.0).length, 1);
    assert.equal(findSound([sig, sig], sr, -40.0, 50.0).length, 2);

    // Hard truncate vs compression ratio
    const hard = truncateSilenceMono(
      sig,
      new TruncateSilenceConfig({
        sampleRateHz: sr,
        thresholdDb: -40.0,
        minSilenceMs: 100.0,
        maxRetainedSilenceMs: 20.0,
        compressionRatio: null,
        crossfadeMs: 2.0,
      }),
    );
    assert.equal(hard.length, 10_560);

    const compressed = truncateSilence(
      [sig],
      new TruncateSilenceConfig({
        sampleRateHz: sr,
        thresholdDb: -40.0,
        minSilenceMs: 100.0,
        maxRetainedSilenceMs: 20.0,
        compressionRatio: 3.0,
        crossfadeMs: 2.0,
      }),
    );
    assert.equal(compressed[0].length, 14_400);

    // Clipping detection (positive & negative runs)
    const clipSig = new Float64Array(64);
    for (let i = 5; i < 12; i++) clipSig[i] = 0.99;
    for (let i = 20; i < 25; i++) clipSig[i] = -0.96;
    const clips = findClippingMono(clipSig, 0.95, 4);
    assert.equal(clips.length, 2);
    assert.equal(clips[0].polarity, 1);
    assert.equal(clips[1].polarity, -1);
    assert.equal(findClipping([clipSig, clipSig], 0.95, 4).length, 4);

    // Phase correlation: +1 in-phase, -1 inverted, 0 silent
    const a = sineWave(sr, 2_048, 300, 0.5);
    const invA = Float64Array.from(a, (v) => -v);
    assert.ok(Math.abs(phaseCorrelation(a, a) - 1.0) < 1.0e-12);
    assert.ok(Math.abs(phaseCorrelation(a, invA) + 1.0) < 1.0e-12);
    assert.equal(phaseCorrelation(new Float64Array(2_048), a), 0.0);

    // Onset finder (multi-transient signal, short signal, high sample rate)
    const onsetSig = new Float64Array(24_000);
    for (let i = 2_000; i < 5_000; i++) {
      onsetSig[i] = 0.6 * Math.sin((2.0 * Math.PI * 500 * i) / sr);
    }
    for (let i = 12_000; i < 16_000; i++) {
      onsetSig[i] = 0.7 * Math.sin((2.0 * Math.PI * 1_200 * i) / sr);
    }
    const onsets = findOnsetsSimple(onsetSig, sr);
    assert.ok(onsets.length >= 1);
    const onsetsHighSr = findOnsets(
      onsetSig,
      384_000,
      new OnsetConfig({ fftSize: 512, hopSize: 256, thresholdFactor: 1.2, minDistanceMs: 10.0 }),
    );
    assert.ok(onsetsHighSr.length >= 1);
    assert.equal(findOnsetsSimple(new Float64Array(4_096), sr).length, 0);
    const shortLoud = new Float64Array(256).fill(0.5);
    assert.equal(findOnsetsSimple(shortLoud, sr).length, 1);
    const singleFrame = sineWave(sr, 1_024, 440, 0.5);
    assert.equal(findOnsetsSimple(singleFrame, sr).length, 1);
  });

  it("BS.1770-4 loudness metering, surround weights, 4x true-peak, LRA, and normalizeLufs work", () => {
    const sr = 48_000;
    const frames = sr * 4;
    const mono0db = sineWave(sr, frames, 1_000, 1.0);

    const r1 = measureLoudness([mono0db], new LoudnessConfig());
    assert.ok(r1.integratedLufs !== null);
    assert.ok(Math.abs(r1.integratedLufs - -3.0036) < 0.05);
    assert.ok(r1.shortTermMaxLufs !== null);
    assert.ok(r1.lraLu < 0.2);

    const r2 = measureLoudness([mono0db, mono0db]);
    assert.ok(r2.integratedLufs !== null);
    assert.ok(Math.abs(r2.integratedLufs - 0.0067) < 0.05);

    // Non-48kHz bilinear path + ITU 5.1 with LFE + custom weights
    const k96 = new KWeightingFilter(96_000, 2);
    assert.equal(k96.sampleRateHz(), 96_000);
    assert.ok(k96.stage1Coeffs().maxPoleRadius < 1.0);
    assert.ok(k96.stage2Coeffs().maxPoleRadius < 1.0);
    const y0 = k96.processSample(0, 0.25);
    assert.ok(Number.isFinite(y0));
    k96.reset();
    assert.equal(k96.processSample(0, 0.25), y0);

    assert.deepEqual(resolveChannelWeights(4, ChannelWeights.AUTO), [1.0, 1.0, 1.41, 1.41]);
    assert.deepEqual(resolveChannelWeights(6, ChannelWeights.ITU_51_WITH_LFE), [
      1.0, 1.0, 1.0, 0.0, 1.41, 1.41,
    ]);
    assert.deepEqual(resolveChannelWeights(2, ChannelWeights.custom([0.5, 1.5])), [0.5, 1.5]);

    const silent = new Float64Array(frames);
    const rFront = measureLoudness([mono0db, silent, silent, silent]);
    const rSurr = measureLoudness([silent, silent, silent, mono0db]);
    const delta = (rSurr.integratedLufs ?? 0) - (rFront.integratedLufs ?? 0);
    assert.ok(Math.abs(delta - 10.0 * Math.log10(1.41)) < 0.05);

    // 4x True-Peak inter-sample overshoot detection
    const isp = new Float64Array(128);
    for (let i = 0; i < 128; i++) {
      isp[i] = Math.cos(Math.PI * 0.25 + Math.PI * 0.5 * i);
    }
    const tp = measureTruePeak4x([isp]);
    assert.ok(tp > 0.95);

    // normalizeLufs & normalizeLufsInplace respect truePeakCeilingDbtp
    const quiet = Float64Array.from(mono0db, (v) => v * 0.1);
    const normTpLimited = normalizeLufs([quiet], new LoudnessConfig(), -1.0, -3.0);
    const postTp = measureLoudness([normTpLimited[0]]);
    assert.ok((postTp.truePeakDbtp ?? 0) <= -3.0 + 1.0e-6);

    const inplaceBuf = [new Float64Array(quiet)];
    const postTarget = normalizeLufsInplace(inplaceBuf, new LoudnessConfig(), -14.0, -1.0);
    assert.ok(Math.abs((postTarget.integratedLufs ?? 0) - -14.0) < 0.05);

    // Multi-level signal exercises LRA > 0 and relative gate
    const varied = new Float64Array(frames);
    for (let i = 0; i < frames; i++) {
      const amp = i < frames / 2 ? 0.8 : 0.15;
      varied[i] = amp * Math.sin((2.0 * Math.PI * 1_000 * i) / sr);
    }
    const rVaried = measureLoudness([varied], new LoudnessConfig({ sampleRateHz: 44_100 }));
    assert.ok(rVaried.lraLu > 1.0);
  });

  it("Warrant helpers, biquad helpers, and constructors expose clean contracts", () => {
    assert.equal(validateSampleRateInt(48_000), 48_000);
    assert.equal(validateChannels(2), 2);
    assert.equal(validateInputFrames(1_024), 1_024);
    assert.equal(validateOutputFrames(4_096), 4_096);
    assert.equal(validateMaskCount(8), 8);
    assert.equal(validateFeatherBins(4), 4);
    assert.equal(validateFeatherFrames(2), 2);
    assert.equal(validateSpotRadius(3), 3);
    assert.equal(validateMaskGainCdb(-1200), -1200);
    assert.equal(validateClipThresholdMilli(950), 950);
    assert.equal(validateMinRun(4), 4);
    assert.equal(validateSpectralRegionFrames(10, 50, 100), 40);
    assert.equal(chargeWorkBudget(100, 25), 75);
    assert.equal(flushSubnormalAbs(5, 10), 0);
    assert.equal(flushSubnormalAbs(10, 10), 10);

    const coeffs = finalizeBiquad(1, 0, 0, 2, -1.0, 0.25);
    assert.ok(coeffs.maxPoleRadius < 1.0);
    assert.ok(verifyBiquadPoles(-0.5, 0.25) < 1.0);
    const st = new BiquadState();
    assert.equal(st.processSample(coeffs, 1.0), 0.5);
    assert.ok(Math.abs(dbToLinear(-20) - 0.1) < 1.0e-12);

    // Positional vs init object constructors + copy construction + edge cases
    const reg1 = new SpectralRegion(0, 100, 100, 1_000, 2, 2, 48_000);
    const reg2 = new SpectralRegion({
      startFrame: 0,
      endFrame: 100,
      lowHz: 100,
      highHz: 1_000,
      featherBins: 2,
      featherFrames: 2,
      sampleRateHz: 48_000,
    });
    assert.equal(reg1.endFrame, reg2.endFrame);
    const mObj = new SpectralMask({ region: reg1, gainDb: -6.0 });
    const mCopy = new SpectralMask(mObj);
    assert.equal(mCopy.gainDb, -6.0);
    const hObj = new SpectralSpotHeal({ region: reg1, neighborhoodRadius: 2 });
    const hCopy = new SpectralSpotHeal(hObj);
    assert.equal(hCopy.strength, 1.0);
    const cfgObj = new SpectralConfig();
    assert.equal(new SpectralConfig(cfgObj).fftSize, 2_048);

    // Sub-bin and sub-frame region clamping + plain Array input
    const narrowReg = new SpectralRegion(5, 6, 400, 401, 0, 0, 48_000);
    const plainTone = Array.from(sineWave(48_000, 256, 400, 0.25));
    const maskedPlain = applySpectralMasks(
      plainTone,
      new SpectralConfig({ fftSize: 64, hopSize: 16 }),
      [new SpectralMask(narrowReg, -12.0), new SpectralMask(narrowReg, -12.0)],
    );
    assert.equal(maskedPlain.length, 256);

    // Short signal (< 400ms) loudness + silent truePeakDbtp === null + 5ch auto weights
    const shortTone = sineWave(48_000, 4_000, 1_000, 0.2);
    const shortRep = measureLoudness([shortTone]);
    assert.equal(shortRep.momentaryLufs.length, 1);
    const silentRep = measureLoudness([new Float64Array(4_000)]);
    assert.equal(silentRep.truePeakDbtp, null);
    assert.equal(silentRep.integratedLufs, null);
    assert.deepEqual(resolveChannelWeights(5, new ChannelWeights({ mode: "auto" })), [
      1.0, 1.0, 1.0, 1.41, 1.41,
    ]);
    assert.deepEqual(resolveChannelWeights(2, { mode: "custom", weights: new Float64Array([0.8, 1.2]) }), [
      0.8, 1.2,
    ]);

    // SpectralMorph edge cases: silent A / silent B / anti-phase cancellation
    const silHalf = new Float64Array(512);
    const morphSilA = spectralMorph(silHalf, sineWave(48_000, 512, 500, 0.4), new SpectralConfig({ fftSize: 64, hopSize: 16 }), 0.5);
    assert.equal(morphSilA.length, 512);
    const morphSilB = spectralMorph(sineWave(48_000, 512, 500, 0.4), silHalf, new SpectralConfig({ fftSize: 64, hopSize: 16 }), 0.5);
    assert.equal(morphSilB.length, 512);
    const t500 = sineWave(48_000, 512, 500, 0.4);
    const invT500 = Float64Array.from(t500, (v) => -v);
    const morphAnti = spectralMorph(t500, invT500, new SpectralConfig({ fftSize: 64, hopSize: 16 }), 0.25);
    assert.equal(morphAnti.length, 512);

    // SpotHeal over a completely silent notch inside a tone (exercises neighbor phasor interpolation)
    const notched = sineWave(48_000, 2_048, 500, 0.4);
    for (let i = 940; i < 1_060; i++) notched[i] = 0.0;
    const notchReg = new SpectralRegion(940, 1_060, 0, 2_000, 2, 2, 48_000);
    const healedNotch = applySpotHeal(
      notched,
      new SpectralConfig({ fftSize: 128, hopSize: 32 }),
      [new SpectralSpotHeal(notchReg, 4, 0.8)],
    );
    assert.ok(rms(healedNotch, 940, 1_060) > rms(notched, 940, 1_060));

    // Zero-duration minDurationMs in findSilence/findSound
    assert.ok(findSilenceMono(silHalf, 48_000, -40, 0).length >= 1);
    assert.equal(findSoundMono(silHalf, 48_000, -40, 0).length, 0);

    // Multi-burst signal for findOnsets
    const burst = new Float64Array(16_384);
    for (let i = 1_000; i < 2_500; i++) burst[i] = 0.8 * Math.sin((2.0 * Math.PI * 1_000 * i) / 48_000);
    for (let i = 6_000; i < 7_500; i++) burst[i] = 0.8 * Math.sin((2.0 * Math.PI * 1_800 * i) / 48_000);
    for (let i = 11_000; i < 12_500; i++) burst[i] = 0.8 * Math.sin((2.0 * Math.PI * 2_400 * i) / 48_000);
    assert.ok(findOnsetsSimple(burst, 48_000).length >= 2);

    assert.equal(new AudioRegion({ startFrame: 0, endFrame: 10, peakAmplitude: 0.5, rmsDb: -6 }).lenFrames(), 10);
    assert.equal(new ClipRegion({ channel: 0, startFrame: 0, endFrame: 5, polarity: 1, peakAmplitude: 0.99 }).polarity, 1);
    const rep = new LoudnessReport({
      integratedLufs: -14.0,
      momentaryMaxLufs: -12.0,
      shortTermMaxLufs: -13.0,
      momentaryLufs: new Float64Array([-14.0, -15.0]) as unknown as number[],
      shortTermLufs: [-14.0, null],
      lraLu: 2.0,
      truePeakLinear: 0.5,
      truePeakDbtp: -6.0,
    });
    assert.ok(Object.isFrozen(rep));
    assert.ok(Object.isFrozen(rep.momentaryLufs));
    assert.ok(new SpectralEditorError("NonFiniteOutput", "msg").name === "SpectralEditorError");
  });
});
