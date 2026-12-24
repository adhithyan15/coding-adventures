import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { checkProperty } from "@coding-adventures/test-bootstrap";
import {
  KWeightingFilter,
  MAX_FEATHER_BINS,
  MAX_FEATHER_FRAMES,
  MAX_INPUT_FRAMES,
  MAX_MASKS,
  MAX_OUTPUT_FRAMES,
  MAX_SPOT_RADIUS,
  SpectralConfig,
  SpectralMask,
  SpectralRegion,
  WorkBudget,
  applySpectralMasks,
  chargeWorkBudget,
  flushSubnormalAbs,
  irfftScalar,
  phaseCorrelation,
  rfftScalar,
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
} from "../src/index.js";

describe("AUD04 Property-Based Tests (SplitMix64)", () => {
  it("PBT: Warrant integer domain models match across valid and out-of-domain inputs", () => {
    const verdict = checkProperty(
      0x4155_4430_345f_5731n,
      { numTests: 500 },
      (rng) => ({
        rate: rng.bounded(400_000),
        ch: rng.bounded(24),
        inF: rng.bounded(MAX_INPUT_FRAMES + 100),
        outF: rng.bounded(MAX_OUTPUT_FRAMES + 100),
        masks: rng.bounded(MAX_MASKS + 32),
        fb: rng.bounded(MAX_FEATHER_BINS + 16),
        ff: rng.bounded(MAX_FEATHER_FRAMES + 16),
        rad: rng.bounded(MAX_SPOT_RADIUS + 8),
        cdb: rng.bounded(15_000) - 11_000,
        clipM: rng.bounded(1_200),
        runLen: rng.bounded(MAX_INPUT_FRAMES + 16),
      }),
      (s) => {
        // sample rate
        const rateOk = s.rate >= 8_000 && s.rate <= 384_000;
        let ratePass = false;
        try {
          ratePass = validateSampleRateInt(s.rate) === s.rate && rateOk;
        } catch {
          ratePass = !rateOk;
        }
        if (!ratePass) return false;

        // channels
        const chOk = s.ch >= 1 && s.ch <= 16;
        let chPass = false;
        try {
          chPass = validateChannels(s.ch) === s.ch && chOk;
        } catch {
          chPass = !chOk;
        }
        if (!chPass) return false;

        // input/output frames, masks, feather, radius, cdb, clipMilli, minRun
        try {
          if (validateInputFrames(s.inF) !== s.inF || s.inF > MAX_INPUT_FRAMES) return false;
        } catch {
          if (s.inF <= MAX_INPUT_FRAMES) return false;
        }
        try {
          if (validateOutputFrames(s.outF) !== s.outF || s.outF > MAX_OUTPUT_FRAMES) return false;
        } catch {
          if (s.outF <= MAX_OUTPUT_FRAMES) return false;
        }
        try {
          if (validateMaskCount(s.masks) !== s.masks || s.masks > MAX_MASKS) return false;
        } catch {
          if (s.masks <= MAX_MASKS) return false;
        }
        try {
          if (validateFeatherBins(s.fb) !== s.fb || s.fb > MAX_FEATHER_BINS) return false;
        } catch {
          if (s.fb <= MAX_FEATHER_BINS) return false;
        }
        try {
          if (validateFeatherFrames(s.ff) !== s.ff || s.ff > MAX_FEATHER_FRAMES) return false;
        } catch {
          if (s.ff <= MAX_FEATHER_FRAMES) return false;
        }
        try {
          if (validateSpotRadius(s.rad) !== s.rad || s.rad < 1 || s.rad > MAX_SPOT_RADIUS) return false;
        } catch {
          if (s.rad >= 1 && s.rad <= MAX_SPOT_RADIUS) return false;
        }
        try {
          if (validateMaskGainCdb(s.cdb) !== s.cdb || s.cdb < -9_600 || s.cdb > 2_400) return false;
        } catch {
          if (s.cdb >= -9_600 && s.cdb <= 2_400) return false;
        }
        try {
          if (validateClipThresholdMilli(s.clipM) !== s.clipM || s.clipM < 100 || s.clipM > 1_000) return false;
        } catch {
          if (s.clipM >= 100 && s.clipM <= 1_000) return false;
        }
        try {
          if (validateMinRun(s.runLen) !== s.runLen || s.runLen < 1 || s.runLen > MAX_INPUT_FRAMES) return false;
        } catch {
          if (s.runLen >= 1 && s.runLen <= MAX_INPUT_FRAMES) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: validateSpectralRegionFrames, chargeWorkBudget, and flushSubnormalAbs match models", () => {
    const verdict = checkProperty(
      0x4155_4430_345f_5732n,
      { numTests: 500 },
      (rng) => ({
        total: rng.bounded(10_000),
        start: rng.bounded(10_000),
        end: rng.bounded(10_500),
        rem: rng.bounded(100_000),
        units: rng.bounded(120_000),
        absScaled: rng.bounded(2_000),
        thresh: rng.bounded(1_000),
      }),
      ({ total, start, end, rem, units, absScaled, thresh }) => {
        const regOk = start < end && end <= total;
        try {
          const span = validateSpectralRegionFrames(start, end, total);
          if (!regOk || span !== end - start) return false;
        } catch {
          if (regOk) return false;
        }

        try {
          const after = chargeWorkBudget(rem, units);
          if (units > rem || after !== rem - units) return false;
        } catch {
          if (units <= rem) return false;
        }

        const flushed = flushSubnormalAbs(absScaled, thresh);
        if (absScaled < thresh && flushed !== 0) return false;
        if (absScaled >= thresh && flushed !== absScaled) return false;
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: phaseCorrelation is always bounded in [-1, 1] and KWeightingFilter poles are strictly < 1", () => {
    const verdict = checkProperty(
      0x4155_4430_345f_5043n,
      { numTests: 100 },
      (rng) => {
        const n = 16 + rng.bounded(256);
        const l = new Float64Array(n);
        const r = new Float64Array(n);
        for (let i = 0; i < n; i++) {
          l[i] = (rng.bounded(2_000_000) - 1_000_000) / 1_000_000.0;
          r[i] = (rng.bounded(2_000_000) - 1_000_000) / 1_000_000.0;
        }
        const sr = 8_000 + rng.bounded(376_000);
        return { l, r, sr };
      },
      ({ l, r, sr }) => {
        const corr = phaseCorrelation(l, r);
        if (!Number.isFinite(corr) || corr < -1.0 || corr > 1.0) return false;
        const kw = new KWeightingFilter(sr, 2);
        return kw.stage1Coeffs().maxPoleRadius < 1.0 && kw.stage2Coeffs().maxPoleRadius < 1.0;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: rfftScalar/irfftScalar and 0 dB SpectralMask roundtrip preserve energy and finite bounds", () => {
    const verdict = checkProperty(
      0x4155_4430_345f_4654n,
      { numTests: 60 },
      (rng) => {
        const n = 128;
        const x = new Float64Array(n);
        for (let i = 0; i < n; i++) {
          x[i] = (rng.bounded(100_000) - 50_000) / 100_000.0;
        }
        return x;
      },
      (x) => {
        const b = new WorkBudget();
        const rec = irfftScalar(rfftScalar(x, b), x.length, b);
        for (let i = 0; i < x.length; i++) {
          if (Math.abs(rec[i] - x[i]) > 1.0e-10) return false;
        }
        const cfg = new SpectralConfig({ fftSize: 64, hopSize: 16 });
        const masked = applySpectralMasks(x, cfg, [
          new SpectralMask(new SpectralRegion(0, 64, 100, 1_000), 0.0),
        ]);
        for (let i = 0; i < x.length; i++) {
          if (Math.abs(masked[i] - x[i]) > 1.0e-6) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });
});
