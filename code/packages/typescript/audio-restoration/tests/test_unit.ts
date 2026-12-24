import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  BiquadState,
  DcRemover,
  DcRemoverConfig,
  DeClicker,
  DeClickerConfig,
  DeClipper,
  DeClipperConfig,
  DeCrackle,
  DeCrackleConfig,
  DeEsser,
  DeEsserConfig,
  DeHummer,
  DeHummerConfig,
  HumFrequency,
  MAX_CHAIN_STAGES,
  MAX_CLICK_RUN,
  MAX_CLIP_RUN,
  MAX_FFT_SIZE,
  MAX_FREQ_SMOOTHING_BINS,
  MAX_HUM_HARMONICS,
  MAX_INPUT_FRAMES,
  PhaseRepair,
  PhaseRepairConfig,
  RestorationChain,
  RestorationError,
  SpectralDenoiser,
  SpectralDenoiserConfig,
  WorkBudget,
  canonicalizeSample,
  canonicalizeScalar,
  chargeWorkBudget,
  dbToLinearClamped,
  finalizeBiquad,
  finishOutputSample,
  flushDenormalUnchecked,
  flushSubnormalAbs,
  irfftScalar,
  removeDcMean,
  removeDcMeanInplace,
  repairStereoPhase,
  rfftScalar,
  validateChannels,
  validateClickRun,
  validateClipRun,
  validateClipThresholdMilli,
  validateDcPoleBps,
  validateDeessFreqHz,
  validateDeessRatioCenti,
  validateFftSize,
  validateFiniteRange,
  validateFreqSmoothing,
  validateHumHarmonics,
  validateInputFrames,
  validatePositiveNonzero,
  validateReductionCdb,
  validateSampleRate,
  validateSampleRateInt,
  verifyBiquadPoles,
} from "../src/index.js";

function makeSine(
  len: number,
  freqHz: number,
  sr: number,
  amp = 0.5,
  offset = 0.0,
): Float64Array {
  const out = new Float64Array(len);
  for (let i = 0; i < len; i++) {
    out[i] = offset + amp * Math.sin((2.0 * Math.PI * freqHz * i) / sr);
  }
  return out;
}

describe("AUD03 Unit Tests", () => {
  it("rfftScalar and irfftScalar round-trip signals accurately and charge WorkBudget", () => {
    for (const n of [2, 8, 64, 256]) {
      const sig = makeSine(n, 3.0, n, 0.75, 0.125);
      const budget = new WorkBudget(100_000);
      const spec = rfftScalar(sig, budget);
      assert.equal(spec.length, (n / 2 + 1) * 2);
      const rec = irfftScalar(spec, n, budget);
      assert.equal(rec.length, n);
      assert.ok(budget.remaining() < 100_000);
      for (let i = 0; i < n; i++) {
        assert.ok(Math.abs(rec[i] - sig[i]) < 1.0e-12);
      }
    }
    const plain = [1.0, 0.0, -1.0, 0.0];
    const rec = irfftScalar(rfftScalar(plain), 4);
    for (let i = 0; i < 4; i++) {
      assert.ok(Math.abs(rec[i] - plain[i]) < 1.0e-12);
    }
  });

  it("DcRemover rejects DC offset and removeDcMean centers via Neumaier summation", () => {
    const sr = 48_000.0;
    const n = 4_096;
    const sig = makeSine(n, 440.0, sr, 0.4, 0.35);

    const [centered, mean] = removeDcMean(sig);
    assert.ok(Math.abs(mean - 0.35) < 0.01);
    let meanAfter = 0.0;
    for (let i = 0; i < n; i++) meanAfter += centered[i];
    meanAfter /= n;
    assert.ok(Math.abs(meanAfter) < 1.0e-12);

    const inplaceBuf = new Float64Array(sig);
    const removedMean = removeDcMeanInplace(inplaceBuf);
    assert.equal(removedMean, mean);
    assert.equal(removeDcMeanInplace(new Float64Array(0)), 0.0);

    const dc = new DcRemover(2, new DcRemoverConfig({ poleR: 0.995 }));
    assert.equal(dc.poleR(), 0.995);
    assert.equal(dc.channels(), 2);
    assert.equal(dc.config().poleR, 0.995);

    const filtered = dc.process(0, sig);
    let tailMean = 0.0;
    for (let i = n / 2; i < n; i++) tailMean += filtered[i];
    tailMean /= n / 2;
    assert.ok(Math.abs(tailMean) < 0.01);

    const ch1 = new Float64Array(sig);
    dc.processInplace(1, ch1);
    assert.deepEqual(ch1, filtered);

    dc.processInplace(0, new Float64Array(0));
    const cloned = dc.clone();
    dc.reset();
    assert.notDeepEqual(cloned.process(0, [0.5, 0.5]), dc.process(0, [0.5, 0.5]));
  });

  it("PhaseRepair and repairStereoPhase align delayed and polarity-inverted stereo pairs", () => {
    const sr = 48_000.0;
    const n = 2_048;
    const left = new Float64Array(n);
    const right = new Float64Array(n);
    for (let i = 0; i < n; i++) {
      left[i] =
        0.5 * Math.sin((2.0 * Math.PI * 300.0 * i) / sr) +
        0.3 * Math.sin((2.0 * Math.PI * 730.0 * i) / sr);
    }
    const lag = 7;
    for (let i = 0; i < n; i++) {
      right[i] = i >= lag ? -left[i - lag] : 0.0;
    }

    const pr = new PhaseRepair(
      new PhaseRepairConfig({ maxDelayFrames: 32, autoPolarity: true }),
    );
    assert.equal(pr.config().maxDelayFrames, 32);
    const [lOut, rOut] = pr.process(left, right);
    assert.equal(pr.lastDetectedLag(), -lag);
    assert.equal(pr.lastPolarityInverted(), true);
    let err = 0.0;
    for (let i = 64; i < n - 64; i++) {
      err += Math.abs(lOut[i] - rOut[i]);
    }
    assert.ok(err < 1.0e-10);

    const [l2, r2] = repairStereoPhase(left, right, {
      maxDelayFrames: 32,
      autoPolarity: true,
    });
    assert.deepEqual(l2, lOut);
    assert.deepEqual(r2, rOut);

    const [emptyL, emptyR] = pr.process([], []);
    assert.equal(emptyL.length, 0);
    assert.equal(emptyR.length, 0);
    assert.equal(pr.lastDetectedLag(), 0);
    assert.equal(pr.lastPolarityInverted(), false);

    // Uncorrelated / silent right channel triggers minCorrelation bypass
    const [lSil, rSil] = pr.process(left, new Float64Array(n));
    assert.equal(lSil.length, n);
    assert.equal(pr.lastDetectedLag(), 0);
    assert.equal(pr.lastPolarityInverted(), false);
    assert.equal(rSil[100], 0.0);
  });

  it("DeHummer attenuates 50/60 Hz hum harmonics and tracks off-nominal fundamental", () => {
    const sr = 48_000.0;
    const n = 16_384;
    const cleanRef = makeSine(n, 1_000.0, sr, 0.5);
    const sig = new Float64Array(n);
    for (let i = 0; i < n; i++) {
      const t = i / sr;
      sig[i] =
        0.3 * Math.sin(2.0 * Math.PI * 60.0 * t) +
        0.2 * Math.sin(2.0 * Math.PI * 120.0 * t) +
        cleanRef[i];
    }

    const hum = new DeHummer(
      sr,
      2,
      new DeHummerConfig({
        fundamental: HumFrequency.Hz60,
        harmonics: 5,
        q: 20.0,
      }),
    );
    assert.equal(hum.sampleRateHz(), sr);
    assert.equal(hum.channels(), 2);
    assert.equal(hum.stageCount(), 5);
    assert.equal(hum.trackedFundamentalHz(), 60.0);
    assert.equal(hum.config().q, 20.0);
    for (let s = 0; s < hum.stageCount(); s++) {
      const rad = hum.stageMaxPoleRadius(s);
      assert.ok(rad !== null && rad < 1.0);
    }
    assert.equal(hum.stageMaxPoleRadius(-1), null);
    assert.equal(hum.stageMaxPoleRadius(99), null);

    const out = hum.process(0, sig);
    let errBefore = 0.0;
    let errAfter = 0.0;
    for (let i = n / 2; i < n; i++) {
      errBefore += (sig[i] - cleanRef[i]) ** 2;
      errAfter += (out[i] - cleanRef[i]) ** 2;
    }
    assert.ok(errAfter < errBefore * 0.02);

    const inplaceBuf = new Float64Array(sig);
    hum.processInplace(1, inplaceBuf);
    assert.deepEqual(inplaceBuf, out);
    hum.processInplace(0, new Float64Array(0));
    const cloned = hum.clone();
    hum.reset();
    assert.equal(cloned.stageCount(), 5);

    // Adaptive tracking at 50 Hz (+1.2 Hz drift -> 51.2 Hz)
    const humTrack = new DeHummer(sr, 1, {
      fundamental: HumFrequency.Hz50,
      harmonics: 3,
      q: 25.0,
      adaptiveTracking: true,
      trackWindowHz: 2.0,
    });
    const drifted = makeSine(4_096, 51.2, sr, 0.5);
    humTrack.process(0, drifted);
    assert.ok(Math.abs(humTrack.trackedFundamentalHz() - 51.2) < 0.35);
  });

  it("DeClicker (Hermite & AR) and DeCrackle repair impulses while preserving clean signal", () => {
    const sr = 48_000.0;
    const n = 1_024;
    const clean = makeSine(n, 440.0, sr, 0.4);
    const clicked = new Float64Array(clean);
    clicked[200] = 0.95;
    clicked[500] = -0.98;
    clicked[501] = -0.97;
    clicked[502] = -0.96;

    const dcHermite = new DeClicker(new DeClickerConfig({ interpolationMode: "hermite" }));
    assert.equal(dcHermite.config().interpolationMode, "hermite");
    const repaired = dcHermite.process(clicked);
    assert.ok(dcHermite.lastRepairedSamples() >= 4);
    assert.ok(Math.abs(repaired[200] - clean[200]) < 0.02);
    assert.ok(Math.abs(repaired[501] - clean[501]) < 0.02);
    assert.ok(Math.abs(repaired[700] - clean[700]) < 1.0e-12);

    const dcAr = new DeClicker({ interpolationMode: "ar" });
    const repairedAr = dcAr.process(clicked);
    assert.ok(dcAr.lastRepairedSamples() >= 4);
    assert.ok(Math.abs(repairedAr[200] - clean[200]) < 0.05);

    // Boundary clicks & short slices & long runs (> maxClickLen)
    const boundary = new Float64Array(clean);
    boundary[0] = 0.99;
    boundary[n - 1] = -0.99;
    const bOut = dcHermite.process(boundary);
    assert.ok(Math.abs(bOut[0] - clean[0]) < 0.05);
    assert.ok(Math.abs(bOut[n - 1] - clean[n - 1]) < 0.05);

    // Short-context AR interpolation fallback (click near start & end)
    const nearEdge = new Float64Array(clean);
    nearEdge[2] = 0.99;
    nearEdge[n - 3] = -0.99;
    const nearEdgeOut = dcAr.process(nearEdge);
    assert.ok(Math.abs(nearEdgeOut[2] - clean[2]) < 0.08);
    assert.ok(Math.abs(nearEdgeOut[n - 3] - clean[n - 3]) < 0.08);

    const shortArr = new Float64Array([0.1, -0.2, 0.3]);
    dcHermite.processInplace(shortArr);
    assert.equal(dcHermite.lastRepairedSamples(), 0);
    assert.equal(dcHermite.process([]).length, 0);

    const longClick = new Float64Array(200);
    for (let i = 40; i < 60; i++) longClick[i] = 0.95;
    const dcShortRun = new DeClicker({ maxClickLen: 4 });
    const longOut = dcShortRun.process(longClick);
    assert.equal(longOut[50], 0.95);
    assert.equal(dcShortRun.clone().config().maxClickLen, 4);

    // DeCrackle
    const crackled = new Float64Array(clean);
    crackled[100] = 0.9;
    crackled[101] = 0.85;
    const deCrackle = new DeCrackle(new DeCrackleConfig());
    assert.equal(deCrackle.config().maxCrackleLen, 3);
    const decrackled = deCrackle.process(crackled);
    assert.ok(deCrackle.lastRepairedSamples() >= 2);
    assert.ok(Math.abs(decrackled[100] - clean[100]) < 0.1);
    const decrackleInplace = new Float64Array(crackled);
    deCrackle.processInplace(decrackleInplace);
    assert.deepEqual(decrackleInplace, decrackled);
  });

  it("DeClipper reconstructs clipped domes via Hermite and LS methods", () => {
    const sr = 48_000.0;
    const n = 1_024;
    const unclipped = makeSine(n, 220.0, sr, 1.2);
    const clipped = new Float64Array(n);
    for (let i = 0; i < n; i++) {
      clipped[i] = Math.max(-0.85, Math.min(0.85, unclipped[i]));
    }

    for (const method of ["hermite", "ls"] as const) {
      const dclip = new DeClipper(
        new DeClipperConfig({
          threshold: 0.85,
          maxClipRun: MAX_CLIP_RUN,
          gainHeadroomDb: 0.0,
          method,
        }),
      );
      assert.equal(dclip.config().method, method);
      const restored = dclip.process(clipped);
      assert.ok(dclip.lastRepairedSamples() > 0);
      let mseClipped = 0.0;
      let mseRestored = 0.0;
      for (let i = 0; i < n; i++) {
        mseClipped += (clipped[i] - unclipped[i]) ** 2;
        mseRestored += (restored[i] - unclipped[i]) ** 2;
      }
      if (method === "hermite") {
        assert.ok(mseRestored < mseClipped * 0.5);
      } else {
        assert.ok(mseRestored < mseClipped);
      }
    }

    // LS method on higher-frequency sine (narrower clip run) achieves strong reduction
    const fastSine = makeSine(512, 1_000.0, sr, 1.2);
    const fastClipped = Float64Array.from(fastSine, (x) => Math.max(-0.85, Math.min(0.85, x)));
    const lsFast = new DeClipper({ threshold: 0.85, method: "ls" });
    const lsFastOut = lsFast.process(fastClipped);
    let lsMc = 0.0;
    let lsMr = 0.0;
    for (let i = 0; i < 512; i++) {
      lsMc += (fastClipped[i] - fastSine[i]) ** 2;
      lsMr += (lsFastOut[i] - fastSine[i]) ** 2;
    }
    assert.ok(lsMr < lsMc * 0.7);
    let maxRestored = 0.0;
    for (let i = 0; i < 512; i++) {
      if (lsFastOut[i] > maxRestored) maxRestored = lsFastOut[i];
    }
    assert.ok(maxRestored > 0.9);

    const dclipGain = new DeClipper({
      threshold: 0.85,
      gainHeadroomDb: -6.0,
    });
    const attenuated = new Float64Array(clipped);
    dclipGain.processInplace(attenuated);
    assert.ok(Math.abs(attenuated[0]) <= 0.85 * dbToLinearClamped(-6.0) + 0.2);
    assert.equal(dclipGain.process([]).length, 0);
    assert.equal(dclipGain.clone().config().gainHeadroomDb, -6.0);
  });

  it("DeEsser attenuates sibilance without attenuating 200 Hz vowels", () => {
    const sr = 48_000.0;
    const n = 4_096;
    const deess = new DeEsser(
      sr,
      2,
      new DeEsserConfig({
        sibilanceFreqHz: 6_500.0,
        thresholdDb: -24.0,
        ratio: 8.0,
        attackMs: 1.0,
        releaseMs: 30.0,
      }),
    );
    assert.equal(deess.sampleRateHz(), sr);
    assert.equal(deess.channels(), 2);
    assert.ok(deess.maxPoleRadius() < 1.0);
    assert.equal(deess.config().ratio, 8.0);

    const lowTone = makeSine(n, 200.0, sr, 0.5);
    const outLow = deess.process(0, lowTone);
    let rmsLowIn = 0.0;
    let rmsLowOut = 0.0;
    for (let i = n / 2; i < n; i++) {
      rmsLowIn += lowTone[i] ** 2;
      rmsLowOut += outLow[i] ** 2;
    }
    rmsLowIn = Math.sqrt(rmsLowIn / (n / 2));
    rmsLowOut = Math.sqrt(rmsLowOut / (n / 2));
    assert.ok(Math.abs(rmsLowIn - rmsLowOut) < 0.01);

    deess.reset();
    const sibilant = makeSine(n, 6_500.0, sr, 0.5);
    const outSib = deess.process(0, sibilant);
    let rmsSibIn = 0.0;
    let rmsSibOut = 0.0;
    for (let i = n / 2; i < n; i++) {
      rmsSibIn += sibilant[i] ** 2;
      rmsSibOut += outSib[i] ** 2;
    }
    rmsSibIn = Math.sqrt(rmsSibIn / (n / 2));
    rmsSibOut = Math.sqrt(rmsSibOut / (n / 2));
    assert.ok(rmsSibOut < rmsSibIn * 0.45);

    const ch1 = new Float64Array(sibilant);
    deess.processInplace(1, ch1);
    assert.deepEqual(ch1, outSib);
    deess.processInplace(0, new Float64Array(0));
    assert.equal(deess.clone().channels(), 2);
  });

  it("SpectralDenoiser reduces broadband noise, handles short profiles, and respects COLA_NORM_FLOOR", () => {
    const sr = 48_000.0;
    const n = 16_384;
    let state = 0x1234_5678_9abc_def0n;
    const noise = new Float64Array(n);
    for (let i = 0; i < n; i++) {
      state = BigInt.asUintN(64, state * 6364136223846793005n + 1n);
      noise[i] = (Number(state >> 33n) / 2147483648.0 - 0.5) * 0.06;
    }

    const denoiser = new SpectralDenoiser(
      new SpectralDenoiserConfig({
        sampleRateHz: sr,
        fftSize: 1_024,
        hopSize: 256,
        reductionDb: 24.0,
        sensitivity: 1.5,
        freqSmoothingBins: 3,
        timeSmoothing: 0.7,
        oversubtraction: 1.0,
      }),
    );
    assert.equal(denoiser.hasNoiseProfile(), false);
    assert.equal(denoiser.noiseProfile(), null);
    denoiser.captureNoiseProfile(noise);
    assert.equal(denoiser.hasNoiseProfile(), true);
    const prof = denoiser.noiseProfile();
    assert.ok(prof !== null && prof.length === 513);

    const cleanTone = makeSine(n, 1_000.0, sr, 0.5);
    const noisyTone = new Float64Array(n);
    for (let i = 0; i < n; i++) {
      noisyTone[i] = noise[i] + cleanTone[i];
    }

    const out = denoiser.process(noisyTone);
    let mseIn = 0.0;
    let mseOut = 0.0;
    for (let i = 1024; i < n - 1024; i++) {
      mseIn += (noisyTone[i] - cleanTone[i]) ** 2;
      mseOut += (out[i] - cleanTone[i]) ** 2;
    }
    assert.ok(mseOut < mseIn * 0.35);

    // Silent-edge roundoff check
    denoiser.resetTemporalState();
    const silentPrefix = new Float64Array(5120);
    silentPrefix.set(noisyTone.subarray(0, 4096), 1024);
    const edgeOut = denoiser.process(silentPrefix);
    let maxEdge = 0.0;
    for (let i = 0; i < 512; i++) {
      maxEdge = Math.max(maxEdge, Math.abs(edgeOut[i]));
    }
    assert.ok(maxEdge < 1.0e-5);

    // Short noise profile (< fftSize) + freqSmoothingBins=0 + empty process
    const d0 = new SpectralDenoiser({
      fftSize: 256,
      hopSize: 128,
      reductionDb: 0.0,
      freqSmoothingBins: 0,
    });
    d0.captureNoiseProfile(new Float64Array(64).fill(0.01));
    assert.equal(d0.process([]).length, 0);
    const inplaceBuf = makeSine(512, 440.0, 48_000.0, 0.25);
    d0.processInplace(inplaceBuf);
    assert.ok(d0.clone().hasNoiseProfile());

    // Strided median (> MAX_NOISE_STAT_FRAMES = 512 frames)
    const dStrided = new SpectralDenoiser({ fftSize: 64, hopSize: 32 });
    dStrided.captureNoiseProfile(new Float64Array(64 * 600).fill(0.005));
    assert.ok(dStrided.hasNoiseProfile());
  });

  it("RestorationChain composes all 6 stages across stereo channels", () => {
    const denoiser = new SpectralDenoiser({
      fftSize: 512,
      hopSize: 128,
      reductionDb: 12.0,
    });
    denoiser.captureNoiseProfile(new Float64Array(1_024).fill(0.001));

    const chain = new RestorationChain(48_000.0, 2);
    assert.equal(chain.sampleRateHz(), 48_000.0);
    assert.equal(chain.channels(), 2);
    chain.addDcRemover();
    chain.addDeHummer();
    chain.addDeClicker();
    chain.addDeClipper();
    chain.addDeEsser();
    chain.addSpectralDenoiser(denoiser);
    assert.equal(chain.stageCount(), 6);

    const left = new Float64Array(2_048).fill(0.25);
    const right = new Float64Array(2_048).fill(-0.25);
    const out = chain.process([left, right]);
    assert.equal(out.length, 2);
    assert.equal(out[0].length, 2_048);
    assert.equal(out[1].length, 2_048);
    for (let i = 0; i < 2_048; i++) {
      assert.ok(Number.isFinite(out[0][i]));
      assert.ok(Number.isFinite(out[1][i]));
    }

    chain.reset();
    const blockL = new Float64Array(512).fill(0.2);
    const blockR = new Float64Array(512).fill(-0.2);
    chain.processBlock([blockL, blockR]);
    assert.ok(Number.isFinite(blockL[511]));
    assert.ok(Number.isFinite(blockR[511]));
  });

  it("Warrant exact-domain scalar validators and BiquadState behave per contract", () => {
    assert.equal(validateSampleRateInt(48_000), 48_000);
    assert.equal(validateChannels(2), 2);
    assert.equal(validateInputFrames(MAX_INPUT_FRAMES), MAX_INPUT_FRAMES);
    assert.equal(validateFftSize(2_048), 2_048);
    assert.equal(validateReductionCdb(2_400), 2_400);
    assert.equal(validateFreqSmoothing(MAX_FREQ_SMOOTHING_BINS), MAX_FREQ_SMOOTHING_BINS);
    assert.equal(validateClickRun(MAX_CLICK_RUN), MAX_CLICK_RUN);
    assert.equal(validateClipRun(MAX_CLIP_RUN), MAX_CLIP_RUN);
    assert.equal(validateClipThresholdMilli(950), 950);
    assert.equal(validateHumHarmonics(MAX_HUM_HARMONICS), MAX_HUM_HARMONICS);
    assert.equal(validateDeessFreqHz(6_000, 48_000), 6_000);
    assert.equal(validateDeessRatioCenti(400), 400);
    assert.equal(validateDcPoleBps(9_950), 9_950);
    assert.equal(chargeWorkBudget(100, 25), 75);
    assert.equal(flushSubnormalAbs(5, 10), 0);
    assert.equal(flushSubnormalAbs(10, 10), 10);

    assert.equal(validateSampleRate(48_000), 48_000);
    assert.equal(validateFiniteRange("x", 0.5, 0.0, 1.0), 0.5);
    assert.equal(validatePositiveNonzero("q", 2.0, 1.0, 10.0), 2.0);
    assert.equal(canonicalizeScalar("s", -0.0), 0.0);
    assert.equal(canonicalizeSample("s", 0.5), 0.5);
    assert.equal(flushDenormalUnchecked(1.0e-35), 0.0);
    assert.equal(finishOutputSample(2.0e6), 1.0e6);
    assert.equal(dbToLinearClamped(-200.0), 0.0);
    assert.ok(verifyBiquadPoles(0.0, 0.25) < 1.0);
    assert.ok(verifyBiquadPoles(0.5, 0.0) < 1.0);

    const coeffs = finalizeBiquad(1.0, 0.0, 0.0, 1.0, 0.0, 0.25);
    const st = new BiquadState();
    assert.equal(st.processSample(coeffs, 0.5), 0.5);
    const cloned = st.clone();
    assert.equal(cloned.z2, st.z2);
    st.reset();
    assert.equal(st.z1, 0.0);

    assert.throws(() => validateSampleRateInt(0), RestorationError);
    assert.throws(() => validateFftSize(MAX_FFT_SIZE + 1), RestorationError);
    assert.throws(() => validateClickRun(0), RestorationError);
    assert.throws(() => validateClipRun(0), RestorationError);
    assert.throws(() => validateHumHarmonics(0), RestorationError);
    assert.throws(() => validateDeessRatioCenti(0), RestorationError);
    assert.throws(() => validateDeessFreqHz(6_000, 8_000), RestorationError);
    assert.throws(() => chargeWorkBudget(10, 11), RestorationError);
    assert.equal(MAX_CHAIN_STAGES, 16);
  });
});
