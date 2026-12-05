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
  Bayan,
  BayanStroke,
  Dayan,
  DayanStroke,
  Dholak,
  DholakStroke,
  Ghatam,
  GhatamStroke,
  Kanjira,
  KanjiraStroke,
  MAX_BOL_TOKENS,
  MAX_TEMPO_BPM,
  MIN_TEMPO_BPM,
  Mridangam,
  MridangamStroke,
  Pakhawaj,
  PakhawajStroke,
  PercussionError,
  PercussionInstrument,
  SUBNORMAL_THRESHOLD,
  Tabla,
  TablaStroke,
  TalaRenderer,
  defaultBayanConfig,
  defaultDayanConfig,
  defaultDholakConfig,
  defaultGhatamConfig,
  defaultKanjiraConfig,
  defaultMridangamConfig,
  defaultPakhawajConfig,
  parseBols,
} from "../src/index.js";

function rngUnit(rng: SplitMix64): number {
  return Number(rng.nextU64() >> 11n) / Number(1n << 53n);
}

function assertAudioHygienic(buf: Float64Array): void {
  for (let i = 0; i < buf.length; i++) {
    const s = buf[i];
    assert.ok(Number.isFinite(s), `non-finite sample ${s}`);
    assert.ok(s >= -1.0 && s <= 1.0, `sample ${s} out of [-1, 1]`);
    assert.ok(s === 0.0 || Math.abs(s) >= SUBNORMAL_THRESHOLD, `subnormal sample ${s}`);
    assert.ok(!Object.is(s, -0.0), "negative zero emitted");
  }
}

describe("Property-Based Tests (SplitMix64) & Fuzzing for indian-percussion (IND04)", () => {
  it("PBT: All 6 percussion families remain pole-stable, hygienic, and deterministic", () => {
    const tablaStrokes = [
      TablaStroke.Dha,
      TablaStroke.Dhin,
      TablaStroke.Tit,
      TablaStroke.Tirakit,
    ];
    const mridStrokes = Object.values(MridangamStroke);
    const pakStrokes = Object.values(PakhawajStroke);
    const ghStrokes = Object.values(GhatamStroke);
    const kanStrokes = Object.values(KanjiraStroke);
    const dhStrokes = Object.values(DholakStroke);

    const verdict = checkProperty(
      0x1d04_beef_cafe_0001n,
      { numTests: 48 },
      (rng) => {
        const sr = 8_000.0 + rngUnit(rng) * 184_000.0;
        const fTreble = 140.0 + rngUnit(rng) * 380.0;
        const fBass = 55.0 + rngUnit(rng) * 120.0;
        const vel = 0.05 + rngUnit(rng) * 0.95;
        const seed = rng.nextU64();
        return {
          sr,
          fTreble,
          fBass,
          vel,
          seed,
          u1: rngUnit(rng),
          u2: rngUnit(rng),
          u3: rngUnit(rng),
          u4: rngUnit(rng),
          tsIdx: rng.bounded(tablaStrokes.length),
          msIdx: rng.bounded(mridStrokes.length),
          psIdx: rng.bounded(pakStrokes.length),
          gsIdx: rng.bounded(ghStrokes.length),
          ksIdx: rng.bounded(kanStrokes.length),
          dsIdx: rng.bounded(dhStrokes.length),
        };
      },
      (p) => {
        // Tabla determinism & stability
        const tCfg = {
          dayan: {
            ...defaultDayanConfig(),
            fundamentalHz: p.fTreble,
            syahiHarmonics: p.u1,
            damping: p.u2,
            seed: p.seed,
          },
          bayan: {
            ...defaultBayanConfig(),
            fundamentalHz: p.fBass,
            cavityHz: p.fBass * 1.35,
            cavityCoupling: p.u3 * 0.9,
            heelPressure: p.u4,
            damping: p.u2,
            seed: p.seed ^ 1n,
          },
          dayanLevel: 0.9,
          bayanLevel: 0.95,
        };
        const t1 = new Tabla(p.sr, tCfg);
        const t2 = new Tabla(p.sr, tCfg);
        t1.trigger(tablaStrokes[p.tsIdx], p.vel);
        t2.trigger(tablaStrokes[p.tsIdx], p.vel);
        const b1 = new Float64Array(512);
        const b2 = new Float64Array(512);
        t1.renderBlock(b1);
        t2.renderBlock(b2);
        assert.deepEqual(b1, b2);
        assertAudioHygienic(b1);
        if (t1.maxPoleRadius() >= 1.0) return false;

        // Dayan & Bayan direct checks
        const dDirect = new Dayan(p.sr, tCfg.dayan);
        dDirect.trigger(DayanStroke.Na, p.vel);
        dDirect.renderBlock(b1);
        assertAudioHygienic(b1);
        const bDirect = new Bayan(p.sr, tCfg.bayan);
        bDirect.trigger(BayanStroke.Ge, p.vel);
        bDirect.renderBlock(b1);
        assertAudioHygienic(b1);

        // Mridangam
        const m = new Mridangam(p.sr, {
          ...defaultMridangamConfig(),
          trebleHz: p.fTreble,
          bassHz: p.fBass,
          cavityHz: p.fBass * 1.3,
          cavityCoupling: p.u1 * 0.85,
          gumkiPressure: p.u2,
          damping: p.u3,
          seed: p.seed,
        });
        m.trigger(mridStrokes[p.msIdx], p.vel);
        m.renderBlock(b1);
        assertAudioHygienic(b1);
        if (m.maxPoleRadius() >= 1.0) return false;

        // Pakhawaj
        const pk = new Pakhawaj(p.sr, {
          ...defaultPakhawajConfig(),
          dayanHz: p.fTreble * 0.7,
          bayanHz: p.fBass,
          cavityHz: p.fBass * 1.3,
          cavityCoupling: p.u1 * 0.85,
          gumkiPressure: p.u2,
          damping: p.u3,
          seed: p.seed,
        });
        pk.trigger(pakStrokes[p.psIdx], p.vel);
        pk.renderBlock(b1);
        assertAudioHygienic(b1);
        if (pk.maxPoleRadius() >= 1.0) return false;

        // Ghatam
        const g = new Ghatam(p.sr, {
          ...defaultGhatamConfig(),
          shellHz: p.fTreble,
          cavityHz: p.fBass,
          cavityCoupling: p.u1 * 0.85,
          gumkiPressure: p.u2,
          damping: p.u3,
          seed: p.seed,
        });
        g.trigger(ghStrokes[p.gsIdx], p.vel);
        g.renderBlock(b1);
        assertAudioHygienic(b1);
        if (g.maxPoleRadius() >= 1.0) return false;

        // Kanjira
        const k = new Kanjira(p.sr, {
          ...defaultKanjiraConfig(),
          fundamentalHz: p.fBass,
          pitchBend: p.u1,
          jingleMix: p.u2,
          damping: p.u3,
          seed: p.seed,
        });
        k.trigger(kanStrokes[p.ksIdx], p.vel);
        k.renderBlock(b1);
        assertAudioHygienic(b1);
        if (k.maxPoleRadius() >= 1.0) return false;

        // Dholak
        const dh = new Dholak(p.sr, {
          ...defaultDholakConfig(),
          chaatiHz: p.fTreble,
          duggaHz: p.fBass,
          cavityHz: p.fBass * 1.3,
          cavityCoupling: p.u1 * 0.85,
          bassBend: p.u2,
          damping: p.u3,
          seed: p.seed,
        });
        dh.trigger(dhStrokes[p.dsIdx], p.vel);
        dh.renderBlock(b1);
        assertAudioHygienic(b1);
        if (dh.maxPoleRadius() >= 1.0) return false;

        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: Bol parser & TalaRenderer invariants across random sequences and instruments", () => {
    const rng = new SplitMix64(0x1d04_1234_5678_9abcn);
    const syllables = [
      "Dha",
      "Dhin",
      "Tin",
      "Ta",
      "Na",
      "Tun",
      "Te",
      "Ti",
      "Re",
      "Ge",
      "Ke",
      "Kat",
      "Tit",
      "Tirakit",
      "Tha",
      "Thom",
      "Nam",
      "Chapu",
      "Gumki",
      "Ki",
      "Ra",
      "-",
    ];

    for (let iter = 0; iter < 30; iter++) {
      let expr = "";
      const beats = 4 + rng.bounded(12);
      for (let b = 0; b < beats; b++) {
        if (b > 0 && b % 4 === 0) {
          expr += " | ";
        } else if (b > 0) {
          expr += " ";
        }
        if (rng.bounded(4) === 0) {
          const sub = 2 + rng.bounded(4);
          expr += "[";
          for (let s = 0; s < sub; s++) {
            if (s > 0) expr += " ";
            expr += syllables[rng.bounded(syllables.length)];
          }
          expr += "]";
        } else {
          expr += syllables[rng.bounded(syllables.length)];
        }
      }

      const seq = parseBols(expr);
      assert.ok(seq.events.length <= MAX_BOL_TOKENS);
      assert.ok(Math.abs(seq.totalBeats - beats) < 1e-9);
      for (let i = 1; i < seq.events.length; i++) {
        assert.ok(seq.events[i].beatOffset >= seq.events[i - 1].beatOffset);
      }

      const sr = 24_000.0 + rngUnit(rng) * 24_000.0;
      const tempo = MIN_TEMPO_BPM + rngUnit(rng) * (MAX_TEMPO_BPM - MIN_TEMPO_BPM);
      const fam = iter % 6;
      const inst =
        fam === 0
          ? PercussionInstrument.tablaDefault(sr)
          : fam === 1
            ? PercussionInstrument.mridangamDefault(sr)
            : fam === 2
              ? PercussionInstrument.pakhawajDefault(sr)
              : fam === 3
                ? PercussionInstrument.ghatamDefault(sr)
                : fam === 4
                  ? PercussionInstrument.kanjiraDefault(sr)
                  : PercussionInstrument.dholakDefault(sr);
      const renderer = new TalaRenderer(sr, tempo, expr, true, inst);
      const block = new Float64Array(1_024);
      for (let k = 0; k < 6; k++) {
        renderer.renderBlock(block);
        assertAudioHygienic(block);
      }
      assert.ok(renderer.maxPoleRadius() < 1.0);
    }
  });

  it("Fuzz: CWE-20/369/400/674/1333 fuzzing over parameters and Bol bytes fails closed", () => {
    const report = fuzzTarget(
      [
        new Uint8Array([0x44, 0x68, 0x61]),
        new Uint8Array([0x5b, 0x54, 0x61, 0x5d]),
        new Uint8Array([255, 254, 128, 7]),
      ],
      { maxIterations: 200, seed: 0x1d04_f022n, maxInputLen: 64 },
      (input: Uint8Array, cov: CoverageBitmap): FuzzOutcome => {
        const b0 = input[0] ?? 0;
        const b1 = input[1] ?? 0;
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
                    ? 1e-35
                    : 48_000.0;
        const tempoProbe = b1 === 255 ? 0.0 : b1 === 254 ? 900.0 : 120.0;

        try {
          cov.recordEdge(1);
          const inst = PercussionInstrument.tablaDefault(srProbe);
          const renderer = new TalaRenderer(srProbe, tempoProbe, input, false, inst);
          const block = new Float64Array(64);
          renderer.renderBlock(block);
          assertAudioHygienic(block);
          cov.recordEdge(2);
          return { status: "pass" };
        } catch (err) {
          if (err instanceof PercussionError) {
            cov.recordEdge(3);
            return { status: "pass" };
          }
          return {
            status: "crash",
            kind: err instanceof Error ? err.name : "UnknownError",
            frames: ["fuzzInd04"],
          };
        }
      },
    );
    assert.equal(report.clean, true);
    assert.equal(report.crashes.length, 0);
  });
});
