import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  checkProperty,
  CoverageBitmap,
  fuzzTarget,
  SplitMix64,
  type FuzzOutcome,
} from "@coding-adventures/test-bootstrap";
import {
  InvalidParameterError,
  MAX_GRID_TICKS,
  MidiClip,
  NoteEvent,
  PlacementPolicy,
  TalaGrid,
  TalaPreset,
  TempoCurve,
  TempoMap,
  TempoPoint,
  TimeSignature,
  Timeline,
  TrackKind,
  TransportState,
  midiSource,
  quantizeTickSwungChecked,
  splitClipBounds,
  talaPositionAtTick,
  tickToBarBeatTick,
  ticksToSampleCount,
} from "../src/index.js";

describe("Property-Based Tests (SplitMix64) & Fuzzing for daw-timeline", () => {
  it("PBT: ticksToSampleCount is monotone and matches exact BigInt formula", () => {
    const verdict = checkProperty(
      0x4441_5730_3450_4254n,
      { numTests: 500 },
      (rng) => {
        const ppqn = 1 + rng.bounded(32_767);
        const bpmX100 = 2_000 + rng.bounded(38_001);
        const sr = 8_000 + rng.bounded(376_001);
        const t1 = BigInt(rng.bounded(10_000_000));
        const t2 = t1 + BigInt(rng.bounded(10_000_000));
        return { ppqn, bpmX100, sr, t1, t2 };
      },
      ({ ppqn, bpmX100, sr, t1, t2 }) => {
        const s1 = ticksToSampleCount(t1, ppqn, bpmX100, sr);
        const s2 = ticksToSampleCount(t2, ppqn, bpmX100, sr);
        if (s2.samples < s1.samples) return false;
        const exact1 = (t1 * 6_000n * BigInt(sr)) / (BigInt(ppqn) * BigInt(bpmX100));
        return s1.samples === exact1;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: tickToBarBeatTick bijection holds across all valid time signatures", () => {
    const dens = [1, 2, 4, 8, 16, 32];
    const verdict = checkProperty(
      0x4242_545f_5042_5431n,
      { numTests: 500 },
      (rng) => {
        const ppqn = 16 + rng.bounded(1_920);
        const num = 1 + rng.bounded(64);
        const den = dens[rng.bounded(dens.length)];
        const tick = BigInt(rng.bounded(100_000_000));
        return { ppqn, num, den, tick };
      },
      ({ ppqn, num, den, tick }) => {
        const sig = new TimeSignature(num, den);
        const tpb = sig.ticksPerBeat(ppqn);
        const tpbar = sig.ticksPerBar(ppqn);
        const bbt = tickToBarBeatTick(tick, ppqn, num, den);
        if (bbt.bar < 1n || bbt.beat < 1n || bbt.beat > BigInt(num) || bbt.tick >= tpb) {
          return false;
        }
        const reconstructed = (bbt.bar - 1n) * tpbar + (bbt.beat - 1n) * tpb + bbt.tick;
        return reconstructed === tick;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: Tala cycle reconstruction and Sam invariant hold across all presets", () => {
    const presets: TalaPreset[] = [
      TalaPreset.Teental,
      TalaPreset.Jhaptaal,
      TalaPreset.Rupak,
      TalaPreset.Adi,
      TalaPreset.Ektaal,
      TalaPreset.Dadra,
      TalaPreset.Keherwa,
    ];
    const verdict = checkProperty(
      0x5441_4c41_5f50_4254n,
      { numTests: 500 },
      (rng) => {
        const preset = presets[rng.bounded(presets.length)];
        const matraTicks = BigInt(1 + rng.bounded(2_000));
        const tick = BigInt(rng.bounded(1_000_000));
        return { preset, matraTicks, tick };
      },
      ({ preset, matraTicks, tick }) => {
        const grid = TalaGrid.fromPreset(preset, matraTicks);
        const step = talaPositionAtTick(tick, matraTicks, grid.totalMatras);
        const pos = grid.positionAtTick(tick);
        if (
          step.avartan !== pos.avartan ||
          step.matra !== pos.matra ||
          step.tickInMatra !== pos.tickInMatra
        ) {
          return false;
        }
        const cycle = matraTicks * BigInt(grid.totalMatras);
        const reconstructed =
          (pos.avartan - 1n) * cycle +
          BigInt(pos.matra - 1) * matraTicks +
          pos.tickInMatra;
        return (
          reconstructed === tick &&
          pos.isSam === (pos.matra === 1 && pos.tickInMatra === 0n)
        );
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: quantizeTickSwungChecked is monotone and idempotent", () => {
    const maxG = Number(MAX_GRID_TICKS < 10_000n ? MAX_GRID_TICKS : 10_000n);
    const verdict = checkProperty(
      0x5155_414e_545f_5357n,
      { numTests: 500 },
      (rng) => {
        const grid = BigInt(1 + rng.bounded(maxG));
        const swingMilli = rng.bounded(751);
        const t1 = BigInt(rng.bounded(50_000));
        const t2 = t1 + BigInt(rng.bounded(50_000));
        return { grid, swingMilli, t1, t2 };
      },
      ({ grid, swingMilli, t1, t2 }) => {
        const [q1] = quantizeTickSwungChecked(t1, grid, 1_000, swingMilli);
        const [q1Again] = quantizeTickSwungChecked(q1, grid, 1_000, swingMilli);
        const [q2] = quantizeTickSwungChecked(t2, grid, 1_000, swingMilli);
        return q1 === q1Again && q1 <= q2;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: non-destructive splitClip preserves source buffer and total duration", () => {
    const rng = new SplitMix64(0x5350_4c49_545f_4e44n);
    for (let trial = 0; trial < 200; trial++) {
      const tl = new Timeline(480, 48_000.0, 120.0);
      const track = tl.addTrack("M", TrackKind.Midi, PlacementPolicy.NonOverlapping);
      const srcLenNum = 100 + rng.bounded(2_000);
      const srcLen = BigInt(srcLenNum);
      const note = new NoteEvent(0n, 50n, 0, 60, 100, 0.0, 0.5, 0.5);
      const srcId = tl.registerSource(midiSource(new MidiClip(srcLen, [note])));

      const start = BigInt(rng.bounded(5_000));
      const srcOffNum = rng.bounded(srcLenNum - 1);
      const srcOff = BigInt(srcOffNum);
      const maxValidDur = srcLenNum - srcOffNum;
      const durNum = 2 + rng.bounded(Math.max(1, maxValidDur - 2));
      const dur = BigInt(durNum);
      const clipId = tl.placeClip(track, srcId, start, dur, srcOff, 1.0);

      const splitTick = start + 1n + BigInt(rng.bounded(durNum - 1));
      const [expectedLeft, expectedRightOff] = splitClipBounds(
        start,
        dur,
        srcOff,
        splitTick,
      );
      if (expectedRightOff >= srcLen) {
        const snapClips = tl.tracks()[0].clips();
        assert.throws(() => tl.splitClip(track, clipId, splitTick), InvalidParameterError);
        assert.deepEqual(tl.tracks()[0].clips(), snapClips);
        continue;
      }

      const [leftId, rightId] = tl.splitClip(track, clipId, splitTick);
      const clips = tl.tracks()[0].clips();
      assert.equal(clips.length, 2);
      assert.equal(clips[0].clipId, leftId);
      assert.equal(clips[0].timelineDurationTicks, expectedLeft);
      assert.equal(clips[1].clipId, rightId);
      assert.equal(clips[1].sourceOffsetTicks, expectedRightOff);
      assert.equal(
        clips[0].timelineDurationTicks + clips[1].timelineDurationTicks,
        dur,
      );
    }
  });

  it("PBT: block scheduler across LinearRamp tempo map is invariant under chunk partitioning", () => {
    const rng = new SplitMix64(0x5343_4845_445f_424cn);
    for (let trial = 0; trial < 50; trial++) {
      const bpm0 = 60.0 + rng.bounded(120);
      const bpm1 = 60.0 + rng.bounded(120);
      const tm = TempoMap.fromPoints([
        new TempoPoint(0n, bpm0, TempoCurve.LinearRamp),
        new TempoPoint(960n, bpm1, TempoCurve.Constant),
      ]);

      const tlSingle = new Timeline(480, 48_000.0, bpm0);
      tlSingle.transport.setTempoMap(tm);
      const trk = tlSingle.addTrack("Lead", TrackKind.Midi, PlacementPolicy.NonOverlapping);
      const n1 = new NoteEvent(0n, 120n, 0, 60, 100, 0.0, 0.25, 0.5);
      const n2 = new NoteEvent(240n, 120n, 0, 64, 110, 0.0, 0.5, 0.75);
      const srcId = tlSingle.registerSource(midiSource(new MidiClip(960n, [n1, n2])));
      tlSingle.placeClip(trk, srcId, 0n, 960n, 0n, 1.0);

      const tlChunked = tlSingle.clone();
      tlSingle.transport.setState(TransportState.Playing);
      tlChunked.transport.setState(TransportState.Playing);

      const totalFrames = 8_000;
      const singleEvents = tlSingle.scheduleBlock(totalFrames);

      let chunkTotal = 0;
      let rem = totalFrames;
      while (rem > 0) {
        const step = Math.min(rem, 1 + rng.bounded(512));
        const evs = tlChunked.scheduleBlock(step);
        chunkTotal += evs.length;
        rem -= step;
      }

      assert.equal(singleEvents.length, chunkTotal);
      assert.equal(tlSingle.transport.positionSamples, tlChunked.transport.positionSamples);
      assert.equal(tlSingle.transport.positionTicks, tlChunked.transport.positionTicks);
    }
  });

  it("Fuzz: CWE-20/190/400/1321 fuzzing of daw-timeline APIs fails closed cleanly", () => {
    const report = fuzzTarget(
      [new Uint8Array([0, 1, 2, 3]), new Uint8Array([255, 254, 128, 7])],
      { maxIterations: 150, seed: 0xd404_0001n, maxInputLen: 32 },
      (input: Uint8Array, cov: CoverageBitmap): FuzzOutcome => {
        const b0 = input[0] ?? 0;
        const b1 = input[1] ?? 0;
        const probeFloat =
          b0 === 255
            ? Number.NaN
            : b0 === 254
              ? Number.POSITIVE_INFINITY
              : b0 === 253
                ? -5.0e-324
                : b0 === 252
                  ? -0.0
                  : (b0 - 128) / 100.0;

        try {
          cov.recordEdge(1);
          const note = new NoteEvent(
            BigInt(b1),
            BigInt((b1 % 16) + 1),
            b1 % 20,
            b1 % 140,
            b1 % 140,
            probeFloat * 10_000,
            probeFloat,
            probeFloat,
          );
          assert.ok(note.endTick() >= note.startTick);
          cov.recordEdge(2);
        } catch (err) {
          if (err instanceof InvalidParameterError) {
            cov.recordEdge(3);
            return { status: "pass" };
          }
          return {
            status: "crash",
            kind: err instanceof Error ? err.name : "UnknownError",
            frames: ["fuzzNoteEvent"],
          };
        }

        const tl = new Timeline(480, 48_000.0, 120.0);
        try {
          tl.addTrack(
            b0 === 250 ? "" : `trk_${b0}`,
            TrackKind.Midi,
            PlacementPolicy.NonOverlapping,
          );
          cov.recordEdge(4);
        } catch (err) {
          if (!(err instanceof InvalidParameterError)) {
            return { status: "crash", kind: "UnexpectedTrackErr", frames: ["addTrack"] };
          }
        }
        return { status: "pass" };
      },
    );

    assert.equal(report.clean, true);
    assert.equal(report.crashes.length, 0);
  });
});
