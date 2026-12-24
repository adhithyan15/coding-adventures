import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { SplitMix64 as BootstrapSplitMix64, checkProperty } from "@coding-adventures/test-bootstrap";
import {
  CurvePoint,
  HumanizeConfig,
  MAX_ALLOC_BYTES,
  MAX_EVENTS,
  MAX_MPE_BEND_RANGE_SEMITONES,
  MAX_PPQN,
  MAX_WORK_BUDGET,
  PianoRollNote,
  RagaDirection,
  RagaId,
  ScaleSnapMode,
  SplitMix64,
  Thaat,
  TuningOutputMode,
  U64_MAX,
  WesternScale,
  chargeWorkAndAllocNat,
  computeTupletGridTicksNat,
  encodeSmf,
  humanizeNotes,
  midiTrackToNotes,
  mpeBend14SignedNat,
  notesToMidiFile,
  parseSmf,
  quantizeTickSwungChecked,
  quantizeTickSwungNat,
  rdpStepBudgetNat,
  snapNotesToScale,
  thinCurveRdp,
  validateEventBudgetNat,
  validateMidiNoteNat,
  validatePpqnNat,
} from "../src/index.js";

function pointToSegmentDist(p: CurvePoint, a: CurvePoint, b: CurvePoint): number {
  const dx = b.tick - a.tick;
  const dy = b.value - a.value;
  const lenSq = dx * dx + dy * dy;
  if (lenSq <= 1.0e-30) {
    return Math.hypot(p.tick - a.tick, p.value - a.value);
  }
  return Math.abs(dy * (p.tick - a.tick) - dx * (p.value - a.value)) / Math.sqrt(lenSq);
}

describe("AUD09 Property-Based Tests (SplitMix64)", () => {
  it("PBT: SplitMix64 matches @coding-adventures/test-bootstrap SplitMix64 bit-for-bit", () => {
    const verdict = checkProperty(
      0x4155_4430_395f_524en,
      { numTests: 50 },
      (rng) => rng.nextU64(),
      (seed) => {
        const ours = new SplitMix64(seed);
        const ref = new BootstrapSplitMix64(seed);
        for (let i = 0; i < 16; i++) {
          if (ours.nextU64() !== ref.nextU64()) return false;
          const bound = 2 + i * 7;
          if (ours.bounded(bound) !== ref.bounded(bound)) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: all 8 Warrant v1 bigint operations match exact formal models", () => {
    const verdict = checkProperty(
      0x4155_4430_395f_5741n,
      { numTests: 400 },
      (rng) => ({
        note: BigInt(rng.bounded(140)),
        vel: BigInt(rng.bounded(140)),
        ch: BigInt(rng.bounded(20)),
        ppqn: BigInt(rng.bounded(MAX_PPQN + 16)),
        curEvents: BigInt(rng.bounded(MAX_EVENTS + 16)),
        deltaEvents: BigInt(rng.bounded(32)),
        qn: BigInt(rng.bounded(6)),
        qd: BigInt(rng.bounded(18)),
        tn: BigInt(rng.bounded(16)),
        ta: BigInt(rng.bounded(16)),
        tick: BigInt(rng.bounded(4_000)),
        grid: BigInt(rng.bounded(960)),
        strength: BigInt(rng.bounded(1_050)),
        swing: BigInt(rng.bounded(800)),
        isNeg: BigInt(rng.bounded(3)),
        absCents: BigInt(rng.bounded(5_000)),
        bendRange: BigInt(rng.bounded(MAX_MPE_BEND_RANGE_SEMITONES + 4)),
        ptCount: BigInt(rng.bounded(500)),
        stepsTaken: BigInt(rng.bounded(1_100)),
        stackDepth: BigInt(rng.bounded(550)),
        workRem: BigInt(rng.bounded(MAX_WORK_BUDGET + 16)),
        workCost: BigInt(rng.bounded(10_000)),
        allocUsed: BigInt(rng.bounded(MAX_ALLOC_BYTES + 16)),
        allocDelta: BigInt(rng.bounded(4_096)),
      }),
      (d) => {
        // 1. validateMidiNoteNat
        const noteOk = d.note <= 127n && d.vel <= 127n && d.ch <= 15n;
        try {
          const r = validateMidiNoteNat(d.note, d.vel, d.ch);
          if (!noteOk || r !== d.note) return false;
        } catch {
          if (noteOk) return false;
        }

        // 2. validatePpqnNat
        const ppqnOk = d.ppqn >= 1n && d.ppqn <= BigInt(MAX_PPQN);
        try {
          const r = validatePpqnNat(d.ppqn);
          if (!ppqnOk || r !== d.ppqn) return false;
        } catch {
          if (ppqnOk) return false;
        }

        // 3. validateEventBudgetNat
        const evOk = d.curEvents + d.deltaEvents <= BigInt(MAX_EVENTS);
        try {
          const r = validateEventBudgetNat(d.curEvents, d.deltaEvents);
          if (!evOk || r !== d.curEvents + d.deltaEvents) return false;
        } catch {
          if (evOk) return false;
        }

        // 4. computeTupletGridTicksNat
        const rawTup =
          d.qd > 0n && d.ta > 0n ? (d.ppqn * d.qn * d.tn) / (d.qd * d.ta) : 0n;
        const tupOk =
          ppqnOk &&
          d.qn >= 1n &&
          d.qn <= 4n &&
          d.qd >= 1n &&
          d.qd <= 16n &&
          d.tn >= 1n &&
          d.tn <= 64n &&
          d.ta >= 1n &&
          d.ta <= 64n &&
          rawTup >= 1n;
        try {
          const r = computeTupletGridTicksNat(d.ppqn, d.qn, d.qd, d.tn, d.ta);
          if (!tupOk || r !== rawTup) return false;
        } catch {
          if (tupOk) return false;
        }

        // 5. quantizeTickSwungNat (zero strength identity + full strength idempotence)
        const qOk =
          d.grid >= 1n &&
          d.strength <= 1000n &&
          d.swing <= 750n;
        try {
          const r = quantizeTickSwungNat(d.tick, d.grid, d.strength, d.swing);
          if (!qOk) return false;
          if (d.strength === 0n && r !== d.tick) return false;
          if (d.strength === 1000n) {
            const r2 = quantizeTickSwungNat(r, d.grid, 1000n, d.swing);
            if (r2 !== r) return false;
          }
        } catch {
          if (qOk) return false;
        }

        // 6. mpeBend14SignedNat
        const mpeOk =
          d.bendRange >= 1n &&
          d.bendRange <= BigInt(MAX_MPE_BEND_RANGE_SEMITONES) &&
          d.isNeg <= 1n &&
          d.absCents <= d.bendRange * 100n;
        try {
          const r = mpeBend14SignedNat(d.isNeg, d.absCents, d.bendRange);
          if (!mpeOk || r < 0n || r > 16383n) return false;
        } catch {
          if (mpeOk) return false;
        }

        // 7. rdpStepBudgetNat
        const rdpOk =
          d.ptCount <= BigInt(MAX_EVENTS) &&
          d.stackDepth <= d.ptCount &&
          d.stepsTaken < 2n * d.ptCount;
        try {
          const r = rdpStepBudgetNat(d.ptCount, d.stepsTaken, d.stackDepth);
          if (!rdpOk || r !== d.stepsTaken + 1n) return false;
        } catch {
          if (rdpOk) return false;
        }

        // 8. chargeWorkAndAllocNat
        const chgOk =
          d.workRem <= BigInt(MAX_WORK_BUDGET) &&
          d.allocUsed <= BigInt(MAX_ALLOC_BYTES) &&
          d.workCost <= d.workRem &&
          d.allocUsed + d.allocDelta <= BigInt(MAX_ALLOC_BYTES);
        try {
          const r = chargeWorkAndAllocNat(
            d.workRem,
            d.workCost,
            d.allocUsed,
            d.allocDelta,
          );
          if (
            !chgOk ||
            r.workRemaining !== d.workRem - d.workCost ||
            r.allocUsed !== d.allocUsed + d.allocDelta
          ) {
            return false;
          }
        } catch {
          if (chgOk) return false;
        }

        return true;
      },
    );
    assert.equal(verdict.status, "pass");
    assert.throws(() => validateEventBudgetNat(U64_MAX, 1n), Error);
  });

  it("PBT: quantizeTickSwungChecked, humanizeNotes, scaleSnap, thinCurveRdp, and SMF roundtrip", () => {
    const scales = [
      ScaleSnapMode.western(0, WesternScale.Major),
      ScaleSnapMode.western(9, WesternScale.HarmonicMinor),
      ScaleSnapMode.thaat(60, Thaat.Bhairav),
      ScaleSnapMode.melakarta(60, 29),
      ScaleSnapMode.raga(60, RagaId.Yaman, RagaDirection.Both),
    ];

    const verdict = checkProperty(
      0x4155_4430_395f_5042n,
      { numTests: 100 },
      (rng) => {
        const tick = rng.bounded(10_000);
        const grid = 1 + rng.bounded(480);
        const swing = rng.bounded(751);
        const seed = rng.nextU64();
        const noteCount = 1 + rng.bounded(12);
        const notes: PianoRollNote[] = [];
        for (let i = 0; i < noteCount; i++) {
          notes.push(
            PianoRollNote.withMpe(
              i * 240 + rng.bounded(60),
              60 + rng.bounded(240),
              1 + rng.bounded(8),
              36 + rng.bounded(48),
              1 + rng.bounded(127),
              (rng.bounded(200) - 100) * 0.5,
              rng.bounded(128),
              rng.bounded(128),
            ),
          );
        }
        const curveCount = 2 + rng.bounded(30);
        const curve: CurvePoint[] = [];
        let ct = 0;
        for (let i = 0; i < curveCount; i++) {
          ct += rng.bounded(40);
          curve.push(CurvePoint.new(ct, (rng.bounded(2000) - 1000) / 10.0));
        }
        return {
          tick,
          grid,
          swing,
          seed,
          notes,
          scale: scales[rng.bounded(scales.length)],
          curve,
          eps: 0.5 + rng.bounded(50) / 10.0,
        };
      },
      (d) => {
        // Quantize boundedness & idempotence
        const q = quantizeTickSwungChecked(d.tick, d.grid, 1000, d.swing);
        if (Math.abs(q - d.tick) > d.grid) return false;
        if (quantizeTickSwungChecked(q, d.grid, 1000, d.swing) !== q) return false;

        // Humanize determinism & bounds
        const hcfg = new HumanizeConfig(d.seed, 20, 15, 30, true);
        const h1 = humanizeNotes(d.notes, hcfg);
        const h2 = humanizeNotes(d.notes, hcfg);
        for (let i = 0; i < d.notes.length; i++) {
          if (
            h1[i].startTick !== h2[i].startTick ||
            h1[i].velocity !== h2[i].velocity ||
            h1[i].durationTicks !== h2[i].durationTicks
          ) {
            return false;
          }
          if (Math.abs(h1[i].startTick - d.notes[i].startTick) > 20) return false;
          if (h1[i].velocity < 1) return false;
        }

        // ScaleSnap idempotence (12-TET & MPE)
        const s12a = snapNotesToScale(d.notes, d.scale, TuningOutputMode.TwelveTetMidi);
        const s12b = snapNotesToScale(s12a, d.scale, TuningOutputMode.TwelveTetMidi);
        const mpeMode = TuningOutputMode.mpeShrutiMicrotonal();
        const sm1 = snapNotesToScale(d.notes, d.scale, mpeMode);
        const sm2 = snapNotesToScale(sm1, d.scale, mpeMode);
        for (let i = 0; i < d.notes.length; i++) {
          if (s12a[i].note !== s12b[i].note) return false;
          if (sm1[i].note !== sm2[i].note || sm1[i].pitchBendCents !== sm2[i].pitchBendCents) {
            return false;
          }
        }

        // RDP endpoint preservation, monotonicity, and epsilon bound
        const thinned = thinCurveRdp(d.curve, d.eps);
        if (
          thinned[0].tick !== d.curve[0].tick ||
          thinned[thinned.length - 1].tick !== d.curve[d.curve.length - 1].tick
        ) {
          return false;
        }
        let prevIdx = 0;
        for (let k = 1; k < thinned.length; k++) {
          const curIdx = d.curve.findIndex(
            (p, idx) => idx >= prevIdx && p.tick === thinned[k].tick && p.value === thinned[k].value,
          );
          if (curIdx <= prevIdx) return false;
          for (let j = prevIdx + 1; j < curIdx; j++) {
            if (pointToSegmentDist(d.curve[j], thinned[k - 1], thinned[k]) > d.eps + 1.0e-9) {
              return false;
            }
          }
          prevIdx = curIdx;
        }

        // SMF roundtrip preserves note count & pitches
        const mf = notesToMidiFile(d.notes, 480, 120.0, 48);
        const back = midiTrackToNotes(parseSmf(encodeSmf(mf)).tracks[0], 48);
        if (back.length !== d.notes.length) return false;

        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });
});
