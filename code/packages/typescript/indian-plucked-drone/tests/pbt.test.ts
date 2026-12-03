import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  CoverageBitmap,
  SplitMix64,
  checkProperty,
  fuzzTarget,
  type FuzzOutcome,
} from "@coding-adventures/test-bootstrap";
import {
  IndianInstrumentError,
  JawariBridge,
  MAX_BLOCK_SAMPLES,
  PluckedString,
  SUBNORMAL_THRESHOLD,
  SantoorSynth,
  SarodSynth,
  SitarSynth,
  TanpuraSynth,
  TanpuraTunings,
  TarafBank,
  VeenaSynth,
  VeenaVariant,
  defaultSarodConfig,
  defaultTanpuraConfig,
  defaultVeenaConfig,
  melodyStringParams,
  standard10CoursesSantoorConfig,
  yaman11SitarConfig,
} from "../src/index.js";

function rngUnit(rng: SplitMix64): number {
  return Number(rng.nextU64() >> 11n) / Number(1n << 53n);
}

function rngBipolar(rng: SplitMix64): number {
  return rngUnit(rng) * 2.0 - 1.0;
}

function assertHygienic(v: number): void {
  assert.ok(Number.isFinite(v), `non-finite sample ${v}`);
  assert.ok(v >= -1.0 && v <= 1.0, `sample ${v} outside [-1.0, 1.0]`);
  assert.ok(v === 0.0 || Math.abs(v) >= SUBNORMAL_THRESHOLD, `subnormal sample ${v}`);
  assert.ok(!Object.is(v, -0.0), "negative zero emitted");
}

describe("Property-Based Tests (SplitMix64) & Fuzzing for indian-plucked-drone (IND02)", () => {
  it("PBT: JawariBridge is strictly passive and energy-bounded", () => {
    const verdict = checkProperty(
      0x14d0_2001_0001n,
      { numTests: 100 },
      (rng) => ({
        cfg: {
          curvature: rngUnit(rng),
          grazingThreshold: 0.01 + rngUnit(rng) * 0.99,
          jivaThread: rngUnit(rng),
          brightness: rngUnit(rng),
          formantSweepDepth: rngUnit(rng),
        },
        inputs: Array.from({ length: 64 }, () => rngBipolar(rng) * 0.9),
      }),
      ({ cfg, inputs }) => {
        const bridge = new JawariBridge(cfg);
        let inEnergy = 0.0;
        let reflEnergy = 0.0;
        for (let step = 0; step < 256; step++) {
          const x = step < 64 ? inputs[step] : 0.0;
          const gain = bridge.effectiveReflectionGain(x);
          if (gain < 0.0 || gain > 1.0) return false;
          const [refl, out] = bridge.reflect(x);
          if (!Number.isFinite(refl) || !Number.isFinite(out)) return false;
          if (Object.is(refl, -0.0) || Object.is(out, -0.0)) return false;
          inEnergy += x * x;
          reflEnergy += refl * refl;
        }
        return reflEnergy <= inEnergy + 1e-10;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: All five instruments are deterministic, bounded, and FTZ-hygienic", () => {
    const rng = new SplitMix64(0x14d0_2002_5555n);
    const rates = [8_000.0, 22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0, 384_000.0];
    const tunings = [
      TanpuraTunings.PaSaSaSa,
      TanpuraTunings.MaSaSaSa,
      TanpuraTunings.NiSaSaSa,
      TanpuraTunings.FiveStringPaSaSaSa,
    ];

    for (let iter = 0; iter < 14; iter++) {
      const sr = rates[iter % rates.length];
      const sa = 110.0 + rngUnit(rng) * 180.0;
      const seed = rng.nextU64();
      const blockLen = 128 + rng.bounded(MAX_BLOCK_SAMPLES - 128);
      const tuning = tunings[iter % tunings.length];

      const t1 = new TanpuraSynth(sr, { ...defaultTanpuraConfig(sa, tuning), seed });
      const t2 = new TanpuraSynth(sr, { ...defaultTanpuraConfig(sa, tuning), seed });
      const b1 = new Float64Array(blockLen);
      const b2 = new Float64Array(blockLen);
      t1.renderBlock(b1);
      t2.renderBlock(b2);
      assert.deepEqual(b1, b2);
      for (let i = 0; i < b1.length; i++) assertHygienic(b1[i]);

      const sitar = new SitarSynth(sr, yaman11SitarConfig(sa));
      sitar.pluckBaj(sa * (1.0 + rngUnit(rng) * 0.5), 0.4 + rngUnit(rng) * 0.6, 0.12);
      sitar.setMeendCents(rngUnit(rng) * 700.0);
      sitar.strumChikari(0.6);
      sitar.renderBlock(b1);
      for (let i = 0; i < b1.length; i++) assertHygienic(b1[i]);

      const sarod = new SarodSynth(sr, defaultSarodConfig(sa));
      sarod.pluckBaj(sa * 1.25, 0.8, 0.02);
      sarod.setMeendCents(rngBipolar(rng) * 700.0);
      sarod.renderBlock(b1);
      for (let i = 0; i < b1.length; i++) assertHygienic(b1[i]);

      const variant = iter % 2 === 0 ? VeenaVariant.Rudra : VeenaVariant.Saraswati;
      const veena = new VeenaSynth(sr, defaultVeenaConfig(variant, sa));
      veena.setGamaka(rngUnit(rng) * 12.0, rngUnit(rng) * 300.0);
      veena.pluckMelody(sa, 0.85);
      veena.renderBlock(b1);
      for (let i = 0; i < b1.length; i++) assertHygienic(b1[i]);

      const santoor = new SantoorSynth(sr, standard10CoursesSantoorConfig(sa));
      const courseIdx = rng.bounded(santoor.courseCount);
      santoor.strikeCourse(courseIdx, 0.85);
      santoor.renderBlock(b1);
      for (let i = 0; i < b1.length; i++) assertHygienic(b1[i]);
    }
  });

  it("PBT: TarafBank resonates selectively at random tonics", () => {
    const rng = new SplitMix64(0x14d0_3003_7777n);
    const sr = 48_000.0;
    for (let iter = 0; iter < 12; iter++) {
      const sa = 180.0 + rngUnit(rng) * 140.0;
      const off = sa * Math.SQRT2;
      const bank = new TarafBank(
        sr,
        {
          frequenciesHz: [sa, off],
          bridgeAdmittance: 0.08,
          decay: 0.9985,
          damping: 0.10,
          outputGain: 0.45,
        },
        rng.nextU64(),
      );
      const samples = Math.floor(sr * 0.25);
      for (let n = 0; n < samples; n++) {
        const drive = 0.20 * Math.sin((2.0 * Math.PI * sa * n) / sr);
        const out = bank.processSample(drive);
        assertHygienic(out);
      }
      const eSa = bank.delayLineEnergy(0)!;
      const eOff = bank.delayLineEnergy(1)!;
      assert.ok(eSa > eOff * 8.0, `expected eSa=${eSa} >> eOff=${eOff} at sa=${sa}`);
    }
  });

  it("PBT: PluckedString continuous meend changes delay smoothly", () => {
    const verdict = checkProperty(
      0x14d0_4004_9999n,
      { numTests: 40 },
      (rng) => ({
        freq: 80.0 + rngUnit(rng) * 400.0,
        centsStart: rngUnit(rng) * 350.0,
        centsDelta: 1.0 + rngUnit(rng) * 349.0,
      }),
      ({ freq, centsStart, centsDelta }) => {
        const s = new PluckedString(48_000.0, melodyStringParams(freq), 7);
        s.setPitchBendImmediateBounded(centsStart, 0.0, 700.0);
        const d0 = s.currentDelaySamples();
        s.setPitchBendImmediateBounded(centsStart + centsDelta, 0.0, 700.0);
        const d1 = s.currentDelaySamples();
        return d1 <= d0 && Number.isFinite(d1);
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("Fuzz: CWE-20/369/400/1321 hostile fuzzing fails closed with IndianInstrumentError", () => {
    const report = fuzzTarget(
      [new Uint8Array([0, 1, 2, 3]), new Uint8Array([255, 254, 128, 7])],
      { maxIterations: 150, seed: 0x14d0_f022n, maxInputLen: 32 },
      (input: Uint8Array, cov: CoverageBitmap): FuzzOutcome => {
        const b0 = input[0] ?? 0;
        const b1 = input[1] ?? 0;
        const b2 = input[2] ?? 0;
        const srProbe =
          b0 === 255
            ? Number.NaN
            : b0 === 254
              ? Number.POSITIVE_INFINITY
              : b0 === 253
                ? 0.0
                : b0 === 252
                  ? -5e-324
                  : b0 === 251
                    ? 7_999.0
                    : 48_000.0;
        const freqProbe = b1 === 255 ? 0.0 : b1 === 254 ? 25_000.0 : b1 === 253 ? Number.NaN : 220.0;
        const meendProbe = b2 === 255 ? -1.0 : b2 === 254 ? 701.0 : (b2 / 255.0) * 700.0;

        try {
          cov.recordEdge(1);
          const sitar = new SitarSynth(srProbe, yaman11SitarConfig(freqProbe));
          sitar.pluckBaj(freqProbe, 0.8, 0.14);
          sitar.setMeendCents(meendProbe);
          const out = new Float64Array(64);
          sitar.renderBlock(out);
          cov.recordEdge(2);
          return { status: "pass" };
        } catch (err) {
          if (err instanceof IndianInstrumentError) {
            cov.recordEdge(3);
            return { status: "pass" };
          }
          return {
            status: "crash",
            kind: err instanceof Error ? err.name : "UnknownError",
            frames: ["fuzzInd02"],
          };
        }
      },
    );
    assert.equal(report.clean, true);
    assert.equal(report.crashes.length, 0);
  });
});
