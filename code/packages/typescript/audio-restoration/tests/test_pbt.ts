import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  checkProperty,
  SplitMix64,
} from "@coding-adventures/test-bootstrap";
import {
  DcRemover,
  DeClicker,
  DeClipper,
  DeEsser,
  DeHummer,
  HumFrequency,
  MAX_SAMPLE_AMPLITUDE,
  PhaseRepair,
  RestorationChain,
  RestorationError,
  SUBNORMAL_THRESHOLD,
  SpectralDenoiser,
  chargeWorkBudget,
  flushSubnormalAbs,
  irfftScalar,
  removeDcMean,
  rfftScalar,
} from "../src/index.js";

function uniformFloat(rng: SplitMix64, lo: number, hi: number): number {
  const u = Number(rng.nextU64() >> 11n) / 9007199254740992.0;
  return lo + u * (hi - lo);
}

function assertCleanFloat64(arr: Float64Array, expectedLen: number): boolean {
  if (!(arr instanceof Float64Array) || arr.length !== expectedLen) return false;
  for (let i = 0; i < arr.length; i++) {
    const v = arr[i];
    if (!Number.isFinite(v) || Math.abs(v) > MAX_SAMPLE_AMPLITUDE) return false;
    if (Object.is(v, -0.0)) return false;
    if (v !== 0.0 && Math.abs(v) < SUBNORMAL_THRESHOLD) return false;
  }
  return true;
}

describe("Property-Based Tests (SplitMix64) for audio-restoration", () => {
  it("PBT: Warrant chargeWorkBudget & flushSubnormalAbs invariants", () => {
    const verdict = checkProperty(
      0x4155_4430_3350_4254n,
      { numTests: 500 },
      (rng) => ({
        rem: rng.bounded(512),
        units: rng.bounded(512),
        absScaled: rng.bounded(1_000),
        threshold: rng.bounded(1_000),
      }),
      ({ rem, units, absScaled, threshold }) => {
        if (units > rem) {
          let threw = false;
          try {
            chargeWorkBudget(rem, units);
          } catch (err) {
            threw = err instanceof RestorationError && err.kind === "LimitExceeded";
          }
          if (!threw) return false;
        } else {
          if (chargeWorkBudget(rem, units) !== rem - units) return false;
        }
        const flushed = flushSubnormalAbs(absScaled, threshold);
        return (
          flushSubnormalAbs(0, threshold) === 0 &&
          flushed === (absScaled < threshold ? 0 : absScaled)
        );
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: rfftScalar / irfftScalar round-trips arbitrary bounded signals", () => {
    const sizes = [2, 4, 8, 16, 32, 64, 128];
    const verdict = checkProperty(
      0x4646_545f_5042_5431n,
      { numTests: 250 },
      (rng) => {
        const n = sizes[rng.bounded(sizes.length)];
        const sig = new Float64Array(n);
        for (let i = 0; i < n; i++) {
          sig[i] = uniformFloat(rng, -10.0, 10.0);
        }
        return { n, sig };
      },
      ({ n, sig }) => {
        const spec = rfftScalar(sig);
        if (spec.length !== (n / 2 + 1) * 2) return false;
        const rec = irfftScalar(spec, n);
        if (rec.length !== n) return false;
        for (let i = 0; i < n; i++) {
          if (Math.abs(rec[i] - sig[i]) > 1.0e-11) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: removeDcMean achieves zero mean and FTZ-clean Float64Array outputs", () => {
    const verdict = checkProperty(
      0x4443_4d45_414e_3033n,
      { numTests: 250 },
      (rng) => {
        const n = 1 + rng.bounded(512);
        const bias = uniformFloat(rng, -5.0, 5.0);
        const sig = new Float64Array(n);
        for (let i = 0; i < n; i++) {
          sig[i] = bias + uniformFloat(rng, -1.0, 1.0);
        }
        return { n, sig };
      },
      ({ n, sig }) => {
        const [cleaned, mean] = removeDcMean(sig);
        if (!Number.isFinite(mean) || !assertCleanFloat64(cleaned, n)) return false;
        let sum = 0.0;
        for (let i = 0; i < n; i++) sum += cleaned[i];
        return Math.abs(sum / n) < 1.0e-11;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: DeClicker & DeClipper preserve shape, finiteness, FTZ hygiene, and bounded repair counts", () => {
    const verdict = checkProperty(
      0x434c_4943_4b43_4c50n,
      { numTests: 150 },
      (rng) => {
        const n = 16 + rng.bounded(256);
        const sig = new Float64Array(n);
        for (let i = 0; i < n; i++) {
          sig[i] = uniformFloat(rng, -1.2, 1.2);
        }
        const mode = rng.bounded(2) === 0 ? ("hermite" as const) : ("ar" as const);
        const method = rng.bounded(2) === 0 ? ("hermite" as const) : ("ls" as const);
        return { n, sig, mode, method };
      },
      ({ n, sig, mode, method }) => {
        const dclick = new DeClicker({ interpolationMode: mode });
        const outClick = dclick.process(sig);
        if (
          !assertCleanFloat64(outClick, n) ||
          dclick.lastRepairedSamples() > n
        ) {
          return false;
        }
        const dclip = new DeClipper({ threshold: 0.9, method });
        const outClip = dclip.process(sig);
        return (
          assertCleanFloat64(outClip, n) && dclip.lastRepairedSamples() <= n
        );
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: PhaseRepair detects planted lag & inversion and preserves length", () => {
    const verdict = checkProperty(
      0x5048_4153_4552_4550n,
      { numTests: 120 },
      (rng) => {
        const n = 256;
        const lag = rng.bounded(16) - 8;
        const invert = rng.bounded(2) === 1;
        const left = new Float64Array(n);
        for (let i = 0; i < n; i++) {
          left[i] = uniformFloat(rng, -0.8, 0.8);
        }
        const right = new Float64Array(n);
        const sign = invert ? -1.0 : 1.0;
        for (let i = 0; i < n; i++) {
          const src = i - lag;
          right[i] = src >= 0 && src < n ? left[src] * sign : 0.0;
        }
        return { n, lag, invert, left, right };
      },
      ({ n, lag, invert, left, right }) => {
        const pr = new PhaseRepair({ maxDelayFrames: 16, autoPolarity: true });
        const [lOut, rOut] = pr.process(left, right);
        if (!assertCleanFloat64(lOut, n) || !assertCleanFloat64(rOut, n)) {
          return false;
        }
        return (
          pr.lastDetectedLag() === -lag && pr.lastPolarityInverted() === invert
        );
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: RestorationChain is deterministic and transactional under tight WorkBudget", () => {
    const verdict = checkProperty(
      0x4348_4149_4e50_4254n,
      { numTests: 80 },
      (rng) => {
        const sr = rng.bounded(2) === 0 ? 44_100 : 48_000;
        const ch = 1 + rng.bounded(2);
        const frames = 64 + rng.bounded(256);
        const block = Array.from({ length: ch }, () => {
          const buf = new Float64Array(frames);
          for (let i = 0; i < frames; i++) {
            buf[i] = uniformFloat(rng, -1.0, 1.0);
          }
          return buf;
        });
        return { sr, ch, frames, block };
      },
      ({ sr, ch, frames, block }) => {
        const makeChain = (): RestorationChain => {
          const den = new SpectralDenoiser({
            sampleRateHz: sr,
            fftSize: 64,
            hopSize: 32,
            reductionDb: 12.0,
          });
          den.captureNoiseProfile(new Float64Array(128).fill(0.01));
          const c = new RestorationChain(sr, ch);
          c.addDcRemover();
          c.addDeHummer({ fundamental: HumFrequency.Hz60, harmonics: 3 });
          c.addDeClicker();
          c.addDeClipper();
          c.addDeEsser();
          c.addSpectralDenoiser(den);
          return c;
        };

        const c1 = makeChain();
        const c2 = makeChain();
        const out1 = c1.process(block);
        const out2 = c2.process(block);
        for (let c = 0; c < ch; c++) {
          if (!assertCleanFloat64(out1[c], frames)) return false;
          for (let i = 0; i < frames; i++) {
            if (out1[c][i] !== out2[c][i]) return false;
          }
        }

        // Tight budget rollback invariance
        const tightCopies = block.map((b) => new Float64Array(b));
        const origCopies = block.map((b) => new Float64Array(b));
        let failed = false;
        try {
          c1.processBlockWithBudget(tightCopies, ch * frames + 5);
        } catch (err) {
          failed = err instanceof RestorationError && err.kind === "LimitExceeded";
        }
        if (!failed) return false;
        for (let c = 0; c < ch; c++) {
          for (let i = 0; i < frames; i++) {
            if (tightCopies[c][i] !== origCopies[c][i]) return false;
          }
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: Individual IIR processors (DcRemover, DeHummer, DeEsser) produce FTZ-clean outputs", () => {
    const verdict = checkProperty(
      0x4949_5246_494c_5453n,
      { numTests: 120 },
      (rng) => {
        const n = 32 + rng.bounded(256);
        const sig = new Float64Array(n);
        for (let i = 0; i < n; i++) {
          sig[i] = uniformFloat(rng, -10.0, 10.0);
        }
        return { n, sig };
      },
      ({ n, sig }) => {
        const dc = new DcRemover(1);
        const hum = new DeHummer(48_000, 1);
        const ess = new DeEsser(48_000, 1);
        return (
          assertCleanFloat64(dc.process(0, sig), n) &&
          assertCleanFloat64(hum.process(0, sig), n) &&
          assertCleanFloat64(ess.process(0, sig), n)
        );
      },
    );
    assert.equal(verdict.status, "pass");
  });
});
