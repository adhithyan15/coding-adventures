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
  DEFAULT_MPE_BEND_RANGE_SEMITONES,
  MIDI_PITCH_BEND_MAX,
  MeendKind,
  MusicTheoryError,
  RationalRatio,
  configureLowerZone,
  encodeMidiMessages,
  exportOrnamentNote,
  gcdU64,
  generateAndolanCurve,
  generateGamakaCurve,
  generateMeendCurve,
  melakartaSwaras,
  mpePitchBend14bit,
  parseScl,
  shrutiRatio,
  tihaiSolve,
} from "../src/index.js";

describe("Property-Based Tests (SplitMix64) & Fuzzing for indian-music-theory (IND01)", () => {
  it("PBT: RationalRatio arithmetic and octave folding preserve exact invariants", () => {
    const verdict = checkProperty(
      0x1d01_2254_5241_5449n,
      { numTests: 250 },
      (rng) => {
        const a = 1 + rng.bounded(10_000);
        const b = 1 + rng.bounded(10_000);
        const c = 1 + rng.bounded(10_000);
        const d = 1 + rng.bounded(10_000);
        return { a, b, c, d };
      },
      ({ a, b, c, d }) => {
        const r1 = new RationalRatio(a, b);
        const r2 = new RationalRatio(c, d);
        if (gcdU64(r1.num, r1.den) !== 1n || gcdU64(r2.num, r2.den) !== 1n) {
          return false;
        }
        const prod = r1.checkedMul(r2);
        const back = prod.checkedDiv(r2);
        if (!back.equals(r1)) {
          return false;
        }
        const folded = prod.normalizeToOctave();
        return folded.num >= folded.den && folded.num < 2n * folded.den;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: Shruti and Melakarta domains and swara ordering hold across 0..255", () => {
    const rng = new SplitMix64(0x1d01_4d45_4c41_4b41n);
    for (let i = 0; i < 300; i++) {
      const idx = rng.bounded(256);
      if (idx < 22) {
        const r = shrutiRatio(idx);
        assert.equal(gcdU64(r.num, r.den), 1n);
        assert.ok(r.num >= r.den && r.num < 2n * r.den);
      } else {
        assert.throws(() => shrutiRatio(idx), MusicTheoryError);
      }

      const m = rng.bounded(256);
      if (m >= 1 && m <= 72) {
        const sw = melakartaSwaras(m);
        assert.ok(sw.r >= 1 && sw.r <= sw.g && sw.g <= 3);
        assert.ok(sw.m === 1 || sw.m === 2);
        assert.ok(sw.d >= 1 && sw.d <= sw.n && sw.n <= 3);
      } else {
        assert.throws(() => melakartaSwaras(m), MusicTheoryError);
      }
    }
  });

  it("PBT: Tihai solver always lands cleanly on Sam (beat 0)", () => {
    const verdict = checkProperty(
      0x1d01_5449_4841_4953n,
      { numTests: 250 },
      (rng) => ({
        total: 1 + rng.bounded(100),
        phrase: 1 + rng.bounded(200),
        gap: rng.bounded(50),
      }),
      ({ total, phrase, gap }) => {
        const plan = tihaiSolve(total, phrase, gap);
        return (
          plan.totalSpan === 3 * phrase + 2 * gap &&
          plan.cyclesSpanned >= 1 &&
          plan.startBeat >= 0 &&
          plan.startBeat < total &&
          (plan.startBeat + plan.totalSpan) % total === 0
        );
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: MPE 14-bit pitch bend is monotonic and MIDI framing is valid", () => {
    const rng = new SplitMix64(0x1d01_4d50_4542_454en);
    for (let i = 0; i < 200; i++) {
      const range = 1 + rng.bounded(96);
      const maxC = range * 100;
      const c1 = -maxC + rng.bounded(2 * maxC + 1);
      const c2 = -maxC + rng.bounded(2 * maxC + 1);
      const b1 = mpePitchBend14bit(c1, range);
      const b2 = mpePitchBend14bit(c2, range);
      assert.ok(b1 >= 0 && b1 <= MIDI_PITCH_BEND_MAX);
      assert.ok(b2 >= 0 && b2 <= MIDI_PITCH_BEND_MAX);
      if (c1 <= c2) {
        assert.ok(b1 <= b2);
      } else {
        assert.ok(b1 >= b2);
      }
    }

    for (let i = 0; i < 40; i++) {
      const start = rng.bounded(2400) - 1200;
      const end = rng.bounded(2400) - 1200;
      const pts = 4 + rng.bounded(64);
      const meend = generateMeendCurve(start, end, 0.5, pts, MeendKind.SmoothCosine);
      const gamaka = generateGamakaCurve(0.0, 100.0, 6.0, 0.5, pts);
      const andolan = generateAndolanCurve(0.0, 40.0, 2.0, 0.5, pts);
      const zone = configureLowerZone(4, DEFAULT_MPE_BEND_RANGE_SEMITONES);
      for (const curve of [meend, gamaka, andolan]) {
        const ch = 1 + rng.bounded(15);
        const events = [
          ...zone,
          ...exportOrnamentNote(ch, 60, 100, curve, DEFAULT_MPE_BEND_RANGE_SEMITONES),
        ];
        const bytes = encodeMidiMessages(events);
        assert.ok(bytes.length > 0);
        let pos = 0;
        while (pos < bytes.length) {
          const status = bytes[pos];
          assert.ok(status >= 0x80);
          const dataLen = (status & 0xf0) === 0xd0 ? 1 : 2;
          for (let d = 1; d <= dataLen; d++) {
            assert.ok(bytes[pos + d] < 0x80);
          }
          pos += 1 + dataLen;
        }
      }
    }
  });

  it("Fuzz: parseScl fuzzing never crashes or leaks non-MusicTheoryError exceptions", () => {
    const alphabet = "0123456789/.\n! +-abcdefghijklmnopqrstuvwxyzINFTYnan\r\t";
    const encoder = new TextEncoder();
    const report = fuzzTarget(
      [
        encoder.encode("! 5-limit\nPent\n2\n9/8\n2/1\n"),
        encoder.encode("Cents\n1\n100.0\n"),
      ],
      { maxIterations: 250, seed: 0x1d01_5343_4c46_555an, maxInputLen: 128 },
      (input: Uint8Array, cov: CoverageBitmap): FuzzOutcome => {
        let s = "";
        for (let i = 0; i < input.length; i++) {
          s += alphabet[input[i] % alphabet.length];
        }
        try {
          cov.recordEdge(1);
          const scale = parseScl(s);
          cov.recordEdge(2);
          if (scale.degreeCount > 0) {
            scale.frequencyForDegree(240.0, 1);
          }
          return { status: "pass" };
        } catch (err) {
          if (err instanceof MusicTheoryError) {
            cov.recordEdge(3);
            return { status: "pass" };
          }
          return {
            status: "crash",
            kind: err instanceof Error ? err.name : "UnknownError",
            frames: ["fuzzParseScl"],
          };
        }
      },
    );
    assert.equal(report.clean, true);
    assert.equal(report.crashes.length, 0);
  });
});
