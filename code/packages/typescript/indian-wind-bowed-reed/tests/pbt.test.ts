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
  Bansuri,
  Harmonium,
  InstrumentError,
  MAX_TARAF_STRINGS,
  MAX_VOICES,
  ReedBankMode,
  SUBNORMAL_THRESHOLD,
  Sarangi,
  Shehnai,
  TuningSystem,
  defaultBansuriConfig,
  defaultHarmoniumConfig,
  defaultSarangiConfig,
  defaultShehnaiConfig,
} from "../src/index.js";

function rngUnit(rng: SplitMix64): number {
  return Number(rng.nextU64() >> 11n) / Number(1n << 53n);
}

function assertHygienic(buf: Float64Array): void {
  for (let i = 0; i < buf.length; i++) {
    const s = buf[i];
    assert.ok(Number.isFinite(s), `non-finite sample ${s}`);
    assert.ok(s >= -1.0 && s <= 1.0, `sample out of bounds: ${s}`);
    assert.ok(s === 0.0 || Math.abs(s) >= SUBNORMAL_THRESHOLD, `subnormal sample ${s}`);
    assert.ok(!Object.is(s, -0.0), "negative zero emitted");
  }
}

describe("Property-Based Tests (SplitMix64) & Fuzzing for indian-wind-bowed-reed (IND03)", () => {
  it("PBT: Bansuri and Shehnai remain deterministic and audio-hygienic", () => {
    const sampleRates = [8_000.0, 22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0];
    const verdict = checkProperty(
      0x13d0_0001_0002_0003n,
      { numTests: 40 },
      (rng) => {
        const sr = sampleRates[rng.bounded(sampleRates.length)];
        const maxF = Math.min(sr * 0.35, 2_000.0);
        const freq = 110.0 + rngUnit(rng) * (maxF - 110.0);

        const bCfg = defaultBansuriConfig(sr);
        bCfg.baseFreqHz = freq;
        bCfg.breathPressure = 0.2 + rngUnit(rng) * 1.1;
        bCfg.breathNoiseLevel = rngUnit(rng) * 0.25;
        bCfg.boreDamping = rngUnit(rng) * 0.9;
        bCfg.meendGlideSeconds = rngUnit(rng) * 0.25;
        bCfg.gamakaRateHz = rngUnit(rng) * 12.0;
        bCfg.gamakaDepthCents = rngUnit(rng) * 60.0;
        bCfg.seed = rng.nextU64();

        const sCfg = defaultShehnaiConfig(sr);
        sCfg.baseFreqHz = freq;
        sCfg.breathPressure = 0.3 + rngUnit(rng) * 1.0;
        sCfg.reedStiffness = 0.1 + rngUnit(rng) * 0.8;
        sCfg.nasalMix = rngUnit(rng);
        sCfg.seed = rng.nextU64();

        const bansuriBend = (rngUnit(rng) - 0.5) * 800.0;
        const shehnaiBend = (rngUnit(rng) - 0.5) * 600.0;
        return { bCfg, sCfg, bansuriBend, shehnaiBend };
      },
      ({ bCfg, sCfg, bansuriBend, shehnaiBend }) => {
        const b1 = new Bansuri(bCfg);
        const b2 = new Bansuri(bCfg);
        b1.setMeendCents(bansuriBend);
        b2.setMeendCents(bansuriBend);
        const buf1 = new Float64Array(256);
        const buf2 = new Float64Array(256);
        b1.renderBlock(buf1);
        b2.renderBlock(buf2);
        assert.deepEqual(buf1, buf2);
        assertHygienic(buf1);

        const s1 = new Shehnai(sCfg);
        const s2 = new Shehnai(sCfg);
        s1.setMeendCents(shehnaiBend);
        s2.setMeendCents(shehnaiBend);
        s1.renderBlock(buf1);
        s2.renderBlock(buf2);
        assert.deepEqual(buf1, buf2);
        assertHygienic(buf1);
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: Harmonium tunings, bellows reservoir, and 32-voice cap hold", () => {
    const modes: ReedBankMode[] = [
      ReedBankMode.Single,
      ReedBankMode.Dual,
      ReedBankMode.Triple,
    ];
    const verdict = checkProperty(
      0x13d0_4444_5555_6666n,
      { numTests: 35 },
      (rng) => {
        const sr = 16_000.0 + rngUnit(rng) * 80_000.0;
        const cfg = defaultHarmoniumConfig(sr);
        cfg.tuning = rng.bounded(2) === 0 ? TuningSystem.Shruti22 : TuningSystem.TwelveTet;
        cfg.reedMode = modes[rng.bounded(3)];
        cfg.reedDetuneCents = rngUnit(rng) * 15.0;
        cfg.octaveCoupler = rng.bounded(2) === 1;
        const pumpRate = rngUnit(rng) * 2.5;
        const impulse = 0.3 + rngUnit(rng) * 0.9;
        const maxDeg = cfg.tuning === TuningSystem.Shruti22 ? 22 : 12;
        const noteCount = 1 + rng.bounded(40);
        const notes = Array.from({ length: noteCount }, () => ({
          deg: rng.bounded(maxDeg),
          oct: rng.bounded(3) - 1,
          vel: 0.1 + rngUnit(rng) * 0.9,
        }));
        const drone = {
          enabled: rng.bounded(2) === 1,
          degree: 0,
          octaveOffset: -1,
          gain: rngUnit(rng),
        };
        return { cfg, pumpRate, impulse, notes, drone };
      },
      ({ cfg, pumpRate, impulse, notes, drone }) => {
        const h = new Harmonium(cfg);
        h.setPumpRate(pumpRate);
        h.pumpBellows(impulse);
        for (const n of notes) {
          h.noteOn(n.deg, n.oct, n.vel);
          if (h.activeVoiceCount > MAX_VOICES) return false;
        }
        h.setDroneStop(0, drone);
        const block = new Float64Array(512);
        h.renderBlock(block);
        assertHygienic(block);
        return h.bellowsPressure >= 0.0 && h.bellowsPressure <= 1.5;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: Sarangi sympathetic taraf strings and passive decay when unbowed", () => {
    const verdict = checkProperty(
      0x13d0_7777_8888_9999n,
      { numTests: 30 },
      (rng) => {
        const sr = 16_000.0 + rngUnit(rng) * 80_000.0;
        const cfg = defaultSarangiConfig(sr);
        const nTaraf = rng.bounded(MAX_TARAF_STRINGS + 1);
        const maxF = Math.min(sr * 0.4, 4_000.0);
        cfg.tarafStrings = Array.from({ length: nTaraf }, () => ({
          freqHz: 80.0 + rngUnit(rng) * (maxF - 80.0),
          damping: 0.02 + rngUnit(rng) * 0.5,
          coupling: (rngUnit(rng) * 2.0 - 1.0) * 0.95,
        }));
        cfg.bowForce = 0.2 + rngUnit(rng) * 1.4;
        cfg.bowVelocity = (rngUnit(rng) * 2.0 - 1.0) * 1.2;
        cfg.bridgeCoupling = rngUnit(rng) * 0.95;
        return { cfg, nTaraf };
      },
      ({ cfg, nTaraf }) => {
        const sarangi = new Sarangi(cfg);
        if (sarangi.tarafCount !== nTaraf) return false;
        const block = new Float64Array(256);
        sarangi.renderBlock(block);
        assertHygienic(block);

        sarangi.setBow(0.0, 0.0);
        const settle = new Float64Array(256);
        sarangi.renderBlock(settle);
        const early = new Float64Array(2048);
        const late = new Float64Array(2048);
        sarangi.renderBlock(early);
        assertHygienic(early);
        for (let i = 0; i < 16; i++) {
          sarangi.renderBlock(late);
          assertHygienic(late);
        }
        let eEarly = 0.0;
        let eLate = 0.0;
        for (let i = 0; i < 2048; i++) {
          eEarly += early[i] * early[i];
          eLate += late[i] * late[i];
        }
        return eLate <= eEarly + 1e-12;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("Fuzz: CWE-20/119/190/369/400/1321 fuzzing fails closed with InstrumentError", () => {
    const report = fuzzTarget(
      [new Uint8Array([0, 1, 2, 3]), new Uint8Array([255, 254, 128, 7])],
      { maxIterations: 150, seed: 0x13d0_f022n, maxInputLen: 32 },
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
        const degProbe = b1 === 255 ? 25 : b1 === 254 ? -1 : b1 % 12;
        const dampProbe = b2 === 255 ? 1.0 : b2 === 254 ? -0.1 : 0.25;

        try {
          cov.recordEdge(1);
          const bCfg = defaultBansuriConfig(srProbe);
          bCfg.boreDamping = dampProbe;
          const bansuri = new Bansuri(bCfg);

          const sCfg = defaultShehnaiConfig(srProbe);
          sCfg.reedDamping = dampProbe;
          const shehnai = new Shehnai(sCfg);

          const hCfg = defaultHarmoniumConfig(srProbe);
          const harmonium = new Harmonium(hCfg);
          harmonium.pumpBellows(0.8);
          harmonium.noteOn(degProbe, 0, 0.8);

          const sarCfg = defaultSarangiConfig(srProbe);
          sarCfg.stringDamping = dampProbe;
          const sarangi = new Sarangi(sarCfg);

          const out = new Float64Array(64);
          bansuri.renderBlock(out);
          shehnai.renderBlock(out);
          harmonium.renderBlock(out);
          sarangi.renderBlock(out);
          cov.recordEdge(2);
          return { status: "pass" };
        } catch (err) {
          if (err instanceof InstrumentError) {
            cov.recordEdge(3);
            return { status: "pass" };
          }
          return {
            status: "crash",
            kind: err instanceof Error ? err.name : "UnknownError",
            frames: ["fuzzInd03"],
          };
        }
      },
    );
    assert.equal(report.clean, true);
    assert.equal(report.crashes.length, 0);
  });
});
