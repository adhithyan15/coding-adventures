import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import {
  ArithmeticOverflowError,
  AudioClip,
  AutomationClip,
  AutomationPoint,
  BufferTooSmallError,
  ClipInstance,
  GridDivision,
  GridModifier,
  InvalidParameterError,
  LimitExceededError,
  MAX_AUDIO_SAMPLES,
  MAX_BLOCK_FRAMES,
  MAX_CLIPS,
  MAX_EVENTS_PER_CLIP,
  MAX_GRID_TICKS,
  MAX_SCHEDULED_EVENTS,
  MAX_TEMPO_POINTS,
  MAX_TRACKS,
  MidiClip,
  NotFoundError,
  NoteEvent,
  OverlapError,
  PlacementPolicy,
  QuantizeConfig,
  SUBNORMAL_THRESHOLD,
  ScheduledEvent,
  TalaGrid,
  TalaPreset,
  TempoCurve,
  TempoMap,
  TempoPoint,
  TimeSignature,
  Timeline,
  Track,
  TrackKind,
  Transport,
  TransportState,
  U64_MAX,
  VibhagMarker,
  canonicalizeFloat,
  checkedAddU64,
  clipSourceLengthTicks,
  gridTicksChecked,
  midiSource,
  quantizeMidiClip,
  quantizeTickSwungChecked,
  safeFormatValue,
  safeText,
  splitClipBounds,
  talaPositionAtTick,
  tickToBarBeatTick,
  ticksToSampleCount,
  validateBlockFrames,
  validateFiniteRange,
  validateFloat64Array,
  validatePositiveFinite,
  validatePpqn,
  validateSafeIntRange,
  validateSampleRate,
  validateTempoBpm,
  checkedMulU64,
  checkedSubU64,
  validateBoolean,
  validateI64,
  utf8ByteLength,
  audioSource,
  automationSource,
  quantizeTick,
  TimelineError,
} from "../src/index.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

describe("Hostile Inputs & VER15 Zero-CVE Security Hardening", () => {
  it("rejects subnormals, -0.0, non-finite floats, and raw-bounds-before-FTZ violations (CWE-20)", () => {
    for (const bad of [
      0.0,
      -0.0,
      1.0e-31,
      5.0e-324,
      -1.0e-31,
      -1.0,
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
    ]) {
      assert.throws(() => validatePositiveFinite("x", bad), InvalidParameterError);
    }
    assert.equal(validatePositiveFinite("x", SUBNORMAL_THRESHOLD), SUBNORMAL_THRESHOLD);

    // Raw numeric bounds MUST be checked BEFORE FTZ canonicalization:
    // -5e-324 on [0.0, 1.0] MUST fail closed!
    for (const negTiny of [-5.0e-324, -1.0e-35]) {
      assert.throws(() => validateFiniteRange("v", negTiny, 0.0, 1.0), InvalidParameterError);
      assert.throws(() => new AutomationPoint(0n, negTiny), InvalidParameterError);
      assert.throws(() => new NoteEvent(0n, 10n, 0, 60, 100, 0.0, negTiny, 0.0), InvalidParameterError);
      assert.throws(() => new NoteEvent(0n, 10n, 0, 60, 100, 0.0, 0.0, negTiny), InvalidParameterError);
      assert.throws(
        () => new QuantizeConfig(GridDivision.Quarter, GridModifier.Straight, negTiny, 0.0),
        InvalidParameterError,
      );
      assert.throws(
        () => new QuantizeConfig(GridDivision.Quarter, GridModifier.Straight, 0.0, negTiny),
        InvalidParameterError,
      );
      assert.throws(() => ClipInstance.validateGain(negTiny), InvalidParameterError);
    }

    // -0.0 and positive subnormals inside [0.0, 1.0] canonicalize to +0.0
    for (const tiny of [-0.0, 1.0e-35, 5.0e-324]) {
      const clean = canonicalizeFloat("f", tiny);
      assert.ok(Object.is(clean, 0));

      const q = new QuantizeConfig(GridDivision.Quarter, GridModifier.Straight, tiny, tiny);
      assert.ok(Object.is(q.strength, 0));
      assert.ok(Object.is(q.swing, 0));

      const note = new NoteEvent(0n, 120n, 0, 60, 100, tiny, tiny, tiny);
      assert.ok(Object.is(note.pitchBendCents, 0));
      assert.ok(Object.is(note.timbre, 0));
      assert.ok(Object.is(note.pressure, 0));

      const pt = new AutomationPoint(0n, tiny);
      assert.ok(Object.is(pt.value, 0));
    }

    // Negative subnormals inside symmetric [-9600, 9600] canonicalize to +0.0
    const symNote = new NoteEvent(0n, 10n, 0, 60, 100, -5.0e-324, 0.0, 0.0);
    assert.ok(Object.is(symNote.pitchBendCents, 0));

    // Hostile sample rates & tempos rejected
    for (const badSr of [0.0, -0.0, 1.0e-35, 7_999.99, 384_000.01, Number.NaN, Number.POSITIVE_INFINITY]) {
      assert.throws(() => validateSampleRate(badSr), InvalidParameterError);
    }
    for (const badBpm of [0.0, -0.0, 1.0e-35, 19.99, 400.01, Number.NaN, Number.NEGATIVE_INFINITY]) {
      assert.throws(() => validateTempoBpm(badBpm), InvalidParameterError);
    }
  });

  it("rejects hostile AudioClip buffers (null, undefined, Array, DataView, BigInt64Array, non-finite, oversized)", () => {
    assert.throws(
      () => new AudioClip(480n, null as unknown as Float64Array, 48_000.0, 1),
      InvalidParameterError,
    );
    assert.throws(
      () => new AudioClip(480n, undefined as unknown as Float64Array, 48_000.0, 1),
      InvalidParameterError,
    );
    assert.throws(
      () => new AudioClip(480n, [0.1, 0.2] as unknown as Float64Array, 48_000.0, 1),
      InvalidParameterError,
    );
    assert.throws(
      () => new AudioClip(480n, new DataView(new ArrayBuffer(16)) as unknown as Float64Array, 48_000.0, 1),
      InvalidParameterError,
    );
    assert.throws(
      () => new AudioClip(480n, new BigInt64Array([1n, 2n]) as unknown as Float64Array, 48_000.0, 1),
      InvalidParameterError,
    );
    assert.throws(
      () => new AudioClip(480n, new Float64Array(0), 48_000.0, 1),
      InvalidParameterError,
    );
    assert.throws(
      () => new AudioClip(480n, new Float64Array([0.1, 0.2, 0.3]), 48_000.0, 2),
      InvalidParameterError,
    );
    assert.throws(
      () => new AudioClip(480n, new Float64Array([0.1, Number.NaN]), 48_000.0, 1),
      InvalidParameterError,
    );
    assert.throws(
      () => AudioClip.silence(480n, BigInt(MAX_AUDIO_SAMPLES) + 1n, 48_000.0, 1),
      LimitExceededError,
    );
    assert.throws(
      () => new AudioClip(480n, new Float64Array([0.1]), 48_000.0, 0),
      InvalidParameterError,
    );
    assert.throws(
      () => new AudioClip(480n, new Float64Array([0.1]), 48_000.0, 9),
      InvalidParameterError,
    );
  });

  it("enforces NoteEvent, MidiClip, and AutomationClip guards + transactional addNote", () => {
    assert.throws(
      () => new NoteEvent(0n, 0n, 0, 60, 100, 0, 0, 0),
      InvalidParameterError,
    );
    assert.throws(
      () => new NoteEvent(U64_MAX, 1n, 0, 60, 100, 0, 0, 0),
      ArithmeticOverflowError,
    );
    assert.throws(() => new NoteEvent(0n, 10n, 16, 60, 100, 0, 0, 0), InvalidParameterError);
    assert.throws(() => new NoteEvent(0n, 10n, 0, 128, 100, 0, 0, 0), InvalidParameterError);
    assert.throws(() => new NoteEvent(0n, 10n, 0, 60, 128, 0, 0, 0), InvalidParameterError);
    assert.throws(() => new NoteEvent(0n, 10n, 0, 60, 100, 9600.1, 0, 0), InvalidParameterError);
    assert.throws(() => new NoteEvent(0n, 10n, 0, 60, 100, -9600.1, 0, 0), InvalidParameterError);
    assert.throws(() => new NoteEvent(0n, 10n, 0, 60, 100, 0, 1.01, 0), InvalidParameterError);
    assert.throws(() => new NoteEvent(0n, 10n, 0, 60, 100, 0, 0, -0.01), InvalidParameterError);

    const a = new NoteEvent(100n, 200n, 0, 60, 100, 0, 0, 0);
    const bOverlap = new NoteEvent(250n, 100n, 0, 60, 100, 0, 0, 0);
    const cAdjacent = new NoteEvent(300n, 100n, 0, 60, 100, 0, 0, 0);
    const dOtherNote = new NoteEvent(150n, 100n, 0, 61, 100, 0, 0, 0);

    assert.throws(() => new MidiClip(500n, [a, bOverlap]), OverlapError);
    const validClip = new MidiClip(500n, [a, cAdjacent, dOtherNote]);
    const before = validClip.events();
    assert.throws(() => validClip.addNote(bOverlap), OverlapError);
    assert.deepEqual(validClip.events(), before);

    assert.throws(() => new MidiClip(0n, []), InvalidParameterError);
    assert.throws(() => new AutomationClip(0n, []), InvalidParameterError);

    const tooMany: NoteEvent[] = [];
    const baseNote = new NoteEvent(0n, 1n, 0, 60, 100, 0, 0, 0);
    for (let i = 0; i < MAX_EVENTS_PER_CLIP + 1; i++) {
      tooMany.push(baseNote);
    }
    assert.throws(() => new MidiClip(100n, tooMany), LimitExceededError);

    const p0 = new AutomationPoint(10n, 0.5);
    const p1 = new AutomationPoint(10n, 0.6);
    assert.throws(() => new AutomationClip(100n, [p0, p1]), InvalidParameterError);
  });

  it("enforces Number.isSafeInteger, BigInt u64 bounds, Symbol, Object.create(null), and safeFormatValue", () => {
    const sym = Symbol("hostile");
    const nullProto = Object.create(null);
    const throwingObj = {
      toString() {
        throw new Error("boom");
      },
    };
    assert.equal(safeFormatValue(sym), "Symbol(hostile)");
    assert.equal(safeFormatValue(nullProto), "[object Object]");
    assert.equal(safeFormatValue(throwingObj), "[object Object]");
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");

    for (const hostile of [sym, nullProto, throwingObj, 1e100, Number.MAX_SAFE_INTEGER + 1, 1.5]) {
      assert.throws(() => validatePpqn(hostile), InvalidParameterError);
      assert.throws(() => validateBlockFrames(hostile), InvalidParameterError);
    }

    assert.throws(() => tickToBarBeatTick(-1n, 480, 4, 4), InvalidParameterError);
    assert.throws(() => tickToBarBeatTick(U64_MAX + 1n, 480, 4, 4), InvalidParameterError);
    assert.throws(() => tickToBarBeatTick(100 as unknown as bigint, 480, 4, 4), InvalidParameterError);

    // CWE-1321 prototype pollution resistance
    const protoPayload = JSON.parse('{"startTick":0,"__proto__":{"pollutedTimeline":true}}');
    assert.throws(() => NoteEvent.from(protoPayload), InvalidParameterError);
    assert.equal(({} as { pollutedTimeline?: boolean }).pollutedTimeline, undefined);
  });

  it("rejects hostile quantize, transport, tala, and time-signature inputs transactionally", () => {
    assert.throws(() => validatePpqn(0), InvalidParameterError);
    assert.throws(() => validatePpqn(32_768), InvalidParameterError);
    assert.throws(() => validateBlockFrames(0), InvalidParameterError);
    assert.throws(() => validateBlockFrames(MAX_BLOCK_FRAMES + 1), LimitExceededError);

    assert.throws(
      () => gridTicksChecked(1, GridDivision.SixtyFourth, GridModifier.Straight),
      InvalidParameterError,
    );
    assert.throws(() => quantizeTickSwungChecked(100n, 0n, 1_000, 0), InvalidParameterError);
    assert.throws(
      () => quantizeTickSwungChecked(100n, MAX_GRID_TICKS + 1n, 1_000, 0),
      InvalidParameterError,
    );
    assert.throws(() => quantizeTickSwungChecked(100n, 120n, 1_001, 0), InvalidParameterError);
    assert.throws(() => quantizeTickSwungChecked(100n, 120n, 1_000, 751), InvalidParameterError);

    const n1 = new NoteEvent(10n, 200n, 0, 60, 100, 0, 0, 0);
    const n2 = new NoteEvent(220n, 100n, 0, 60, 100, 0, 0, 0);
    const clip = new MidiClip(480n, [n1, n2]);
    const qCfg = new QuantizeConfig(GridDivision.Quarter, GridModifier.Straight, 1.0, 0.0);
    assert.throws(() => quantizeMidiClip(clip, 480, qCfg), OverlapError);

    assert.throws(() => new TimeSignature(0, 4), InvalidParameterError);
    assert.throws(() => new TimeSignature(65, 4), InvalidParameterError);
    for (const badDen of [0, 3, 5, 6, 7, 12, 64]) {
      assert.throws(() => new TimeSignature(4, badDen), InvalidParameterError);
    }
    assert.throws(() => tickToBarBeatTick(0n, 1, 4, 8), InvalidParameterError);
    assert.throws(() => ticksToSampleCount(U64_MAX, 1, 2_000, 384_000), ArithmeticOverflowError);

    assert.throws(() => talaPositionAtTick(0n, 0n, 16), InvalidParameterError);
    assert.throws(() => talaPositionAtTick(0n, 480n, 0), InvalidParameterError);
    assert.throws(() => talaPositionAtTick(0n, 480n, 129), InvalidParameterError);
    assert.throws(() => TalaGrid.custom(480n, []), InvalidParameterError);
    assert.throws(() => TalaGrid.custom(480n, [[0, VibhagMarker.Sam]]), InvalidParameterError);
    assert.throws(() => TalaGrid.custom(480n, [[17, VibhagMarker.Sam]]), InvalidParameterError);

    assert.throws(() => TempoMap.fromPoints([]), InvalidParameterError);
    assert.throws(
      () => TempoMap.fromPoints([new TempoPoint(10n, 120.0, TempoCurve.Constant)]),
      InvalidParameterError,
    );
    const tm = TempoMap.constant(120.0);
    const tmSnap = tm.points();
    assert.throws(() => tm.setPoint(new TempoPoint(480n, 19.0, TempoCurve.Constant)), InvalidParameterError);
    assert.deepEqual(tm.points(), tmSnap);
    assert.equal(MAX_TEMPO_POINTS, 65_536);

    const tr = new Transport(480, 48_000.0, 120.0);
    assert.throws(() => tr.setLoopRegion(480n, 480n), InvalidParameterError);
    assert.throws(() => tr.setLoopRegion(960n, 480n), InvalidParameterError);
    assert.throws(
      () => tr.setTimeSignature({ numerator: 4, denominator: 3 } as unknown as TimeSignature),
      InvalidParameterError,
    );
    assert.equal(tr.loopStartTick, 0n);
    assert.equal(tr.timeSignature.denominator, 4);
  });

  it("enforces timeline caps, transactional scheduler BufferTooSmall, and MAX_SCHEDULED_EVENTS", () => {
    const tl = new Timeline(480, 48_000.0, 120.0);
    for (let i = 0; i < MAX_TRACKS; i++) {
      tl.addTrack(`T${i}`, TrackKind.Midi, PlacementPolicy.NonOverlapping);
    }
    assert.throws(
      () => tl.addTrack("Overflow", TrackKind.Midi, PlacementPolicy.NonOverlapping),
      LimitExceededError,
    );
    assert.equal(tl.tracks().length, MAX_TRACKS);

    const tl2 = new Timeline(480, 48_000.0, 120.0);
    assert.throws(() => tl2.addTrack("", TrackKind.Midi, PlacementPolicy.Layered), InvalidParameterError);
    assert.throws(
      () => tl2.addTrack("a".repeat(129), TrackKind.Midi, PlacementPolicy.Layered),
      InvalidParameterError,
    );
    // Multi-byte UTF-8 boundary: 43 * 3 bytes = 129 bytes > 128
    assert.throws(
      () => tl2.addTrack("\u20ac".repeat(43), TrackKind.Midi, PlacementPolicy.Layered),
      InvalidParameterError,
    );

    const tId = tl2.addTrack("Main", TrackKind.Midi, PlacementPolicy.NonOverlapping);
    const n1 = new NoteEvent(0n, 120n, 0, 60, 100, 0, 0, 0);
    const srcId = tl2.registerSource(midiSource(new MidiClip(480n, [n1])));
    const c1 = tl2.placeClip(tId, srcId, 0n, 480n, 0n, 1.0);

    assert.throws(() => tl2.placeClip(tId, srcId, 240n, 480n, 0n, 1.0), OverlapError);
    const c2 = tl2.placeClip(tId, srcId, 480n, 480n, 0n, 1.0);
    assert.throws(() => tl2.trimClip(tId, c2, 240n, 480n), InvalidParameterError);
    assert.throws(() => tl2.trimClip(tId, c1, 0n, 600n), OverlapError);

    assert.throws(() => splitClipBounds(U64_MAX, 1n, 0n, U64_MAX), ArithmeticOverflowError);
    assert.throws(() => tl2.splitClip(tId, c1, 0n), InvalidParameterError);
    assert.throws(() => tl2.splitClip(tId, c1, 480n), InvalidParameterError);
    assert.throws(() => tl2.slipClip(tId, c1, -1n), InvalidParameterError);
    assert.throws(() => tl2.slipClip(tId, c1, 480n), InvalidParameterError);
    assert.throws(() => tl2.setClipLoop(tId, c1, true, 0n, 481n), InvalidParameterError);
    assert.throws(() => tl2.setTrackMute(999n, true), NotFoundError);

    // Transactional scheduleBlock: BufferTooSmall must NOT mutate transport!
    tl2.transport.setState(TransportState.Playing);
    const posBefore = tl2.transport.positionTicks;
    const phaseBefore = tl2.transport.subTickPhase;
    const sampBefore = tl2.transport.positionSamples;
    const tinyBuf: ScheduledEvent[] = new Array(1);
    assert.throws(() => tl2.scheduleBlock(24_000, tinyBuf), BufferTooSmallError);
    assert.equal(tl2.transport.positionTicks, posBefore);
    assert.equal(tl2.transport.subTickPhase, phaseBefore);
    assert.equal(tl2.transport.positionSamples, sampBefore);

    assert.equal(MAX_CLIPS, 8_192);
    assert.equal(MAX_SCHEDULED_EVENTS, 65_536);
  });

  it("handles u64::MAX scheduler boundaries and large-tick precision without DoS or overflow", () => {
    const tlTala = new Timeline(32_767, 8_000.0, 20.0);
    tlTala.setEmitTalaMarkers(true);
    tlTala.transport.locateTick(U64_MAX - 10n);
    tlTala.transport.setState(TransportState.Playing);
    assert.equal(tlTala.scheduleBlock(5).length, 0);

    const tlMidi = new Timeline(32_767, 8_000.0, 20.0);
    const trk = tlMidi.addTrack("M", TrackKind.Midi, PlacementPolicy.NonOverlapping);
    const nLong = new NoteEvent(0n, 10_000n, 0, 60, 100, 0, 0, 0);
    const nPastTrim = new NoteEvent(8_000n, 1_000n, 0, 64, 100, 0, 0, 0);
    const src = tlMidi.registerSource(midiSource(new MidiClip(10_000n, [nLong, nPastTrim])));
    tlMidi.placeClip(trk, src, U64_MAX - 5_000n, 4_000n, 0n, 1.0);
    tlMidi.transport.locateTick(U64_MAX - 5_000n);
    tlMidi.transport.setState(TransportState.Playing);
    const evs = tlMidi.scheduleBlock(1);
    assert.equal(evs.length, 1);
    assert.equal(evs[0].kind.type, "NoteOn");

    const tlHi = new Timeline(480, 48_000.0, 120.0);
    const bigTick = (1n << 53n) + 1n;
    tlHi.transport.locateTick(bigTick);
    assert.equal(tlHi.transport.positionTicks, bigTick);
    tlHi.transport.setState(TransportState.Playing);
    assert.equal(tlHi.scheduleBlock(1).length, 0);
    assert.ok(tlHi.transport.positionTicks >= bigTick);

    const tr = new Transport(480, 48_000.0, 120.0);
    assert.throws(() => tr.locateTick(1n << 63n), ArithmeticOverflowError);
    assert.equal(tr.positionTicks, 0n);
  });

  it("covers remaining validation error paths across errors, clip, quantize, transport, and timeline", () => {
    // errors.ts helpers
    assert.throws(() => checkedSubU64(1n, 2n, "sub"), ArithmeticOverflowError);
    assert.throws(() => checkedMulU64(U64_MAX, 2n, "mul"), ArithmeticOverflowError);
    assert.throws(() => validateI64("d", 1 as unknown as bigint), InvalidParameterError);
    assert.throws(() => validateI64("d", -(1n << 64n)), InvalidParameterError);
    assert.throws(() => validateBoolean("b", "true"), InvalidParameterError);
    assert.equal(utf8ByteLength("a\u00e9\u20ac\ud83d\ude00\ud800"), 1 + 2 + 3 + 4 + 3);
    assert.equal(safeFormatValue("x".repeat(200)).endsWith("..."), true);

    // clip.ts hostile paths
    assert.throws(() => NoteEvent.from(null), InvalidParameterError);
    assert.throws(() => new MidiClip(100n, null as unknown as NoteEvent[]), InvalidParameterError);
    const clip = new MidiClip(100n, []);
    assert.throws(() => clip.addNote(new NoteEvent(90n, 20n, 0, 60, 100)), InvalidParameterError);
    assert.throws(() => AutomationPoint.from(null), InvalidParameterError);
    assert.throws(() => new AutomationClip(100n, null as unknown as AutomationPoint[]), InvalidParameterError);
    assert.throws(() => new AutomationClip(100n, [new AutomationPoint(100n, 0.5)]), InvalidParameterError);
    assert.throws(() => midiSource(null as unknown as MidiClip), InvalidParameterError);
    assert.throws(() => audioSource(null as unknown as AudioClip), InvalidParameterError);
    assert.throws(() => automationSource(null as unknown as AutomationClip), InvalidParameterError);
    assert.throws(
      () =>
        new ClipInstance({
          clipId: 1n,
          sourceId: 1n,
          timelineStartTick: 0n,
          timelineDurationTicks: 100n,
          sourceOffsetTicks: 0n,
          loopEnabled: true,
          loopStartTick: 0n,
          loopLengthTicks: 0n,
          gain: 1.0,
          muted: false,
        }),
      InvalidParameterError,
    );
    const instLoopOverflow = new ClipInstance({
      clipId: 1n,
      sourceId: 1n,
      timelineStartTick: 0n,
      timelineDurationTicks: 100n,
      sourceOffsetTicks: 0n,
      loopEnabled: true,
      loopStartTick: 0n,
      loopLengthTicks: 200n,
      gain: 1.0,
      muted: false,
    });
    assert.throws(() => instLoopOverflow.mapTimelineTickToSource(0n, 100n), InvalidParameterError);

    // quantize.ts hostile paths
    assert.throws(
      () => new QuantizeConfig("Bad" as GridDivision, GridModifier.Straight, 1, 0),
      InvalidParameterError,
    );
    assert.throws(
      () => new QuantizeConfig(GridDivision.Quarter, "Bad" as GridModifier, 1, 0),
      InvalidParameterError,
    );
    assert.throws(() => QuantizeConfig.from(null), InvalidParameterError);
    assert.throws(() => quantizeTick(0n, 480, null as unknown as QuantizeConfig), InvalidParameterError);
    assert.throws(
      () => quantizeMidiClip(null as unknown as MidiClip, 480, new QuantizeConfig(GridDivision.Quarter, GridModifier.Straight, 1, 0)),
      InvalidParameterError,
    );

    // transport.ts hostile paths
    assert.throws(() => TimeSignature.from(null), InvalidParameterError);
    assert.throws(() => TalaGrid.fromPreset("Bad" as never, 480n), InvalidParameterError);
    assert.throws(() => TalaGrid.custom(480n, null as unknown as []), InvalidParameterError);
    assert.throws(() => TalaGrid.custom(480n, [[4]] as unknown as []), InvalidParameterError);
    assert.throws(() => TalaGrid.custom(480n, [[4, "Bad" as VibhagMarker]]), InvalidParameterError);
    const tooManyVibhags = new Array(33).fill([1, VibhagMarker.Tali]) as [number, VibhagMarker][];
    assert.throws(() => TalaGrid.custom(480n, tooManyVibhags), LimitExceededError);
    const tooManyMatras = new Array(9).fill([16, VibhagMarker.Tali]) as [number, VibhagMarker][];
    assert.throws(() => TalaGrid.custom(480n, tooManyMatras), LimitExceededError);
    assert.throws(() => TempoPoint.from(null), InvalidParameterError);
    assert.throws(() => new TempoPoint(0n, 120, "Bad" as TempoCurve), InvalidParameterError);
    assert.throws(() => TempoMap.fromPoints(null as unknown as TempoPoint[]), InvalidParameterError);
    assert.throws(
      () =>
        TempoMap.fromPoints([
          new TempoPoint(0n, 120, TempoCurve.Constant),
          new TempoPoint(100n, 120, TempoCurve.Constant),
          new TempoPoint(100n, 130, TempoCurve.Constant),
        ]),
      InvalidParameterError,
    );
    const tr2 = new Transport(480, 48_000.0, 120.0);
    assert.throws(() => tr2.setState("Bad" as TransportState), InvalidParameterError);
    assert.throws(() => tr2.setTempoMap(null as unknown as TempoMap), InvalidParameterError);
    assert.throws(() => tr2.setTala(null as unknown as TalaGrid), InvalidParameterError);
    assert.throws(() => tr2.setLoopEnabled("yes" as unknown as boolean), InvalidParameterError);

    // timeline.ts hostile paths
    const tl = new Timeline(480, 48_000.0, 120.0);
    assert.throws(() => tl.addTrack(123 as unknown as string, TrackKind.Midi, PlacementPolicy.Layered), InvalidParameterError);
    assert.throws(() => tl.addTrack("Ok", "Bad" as TrackKind, PlacementPolicy.Layered), InvalidParameterError);
    assert.throws(() => tl.addTrack("Ok", TrackKind.Midi, "Bad" as PlacementPolicy), InvalidParameterError);
    assert.throws(() => tl.setTrackSolo(99n, true), NotFoundError);
    assert.throws(() => tl.isTrackAudible(99n), NotFoundError);
    assert.throws(() => tl.registerSource(null as unknown as never), InvalidParameterError);
    assert.throws(() => tl.registerSource({ kind: "unknown" } as unknown as never), InvalidParameterError);
    const mTrk = tl.addTrack("Midi", TrackKind.Midi, PlacementPolicy.NonOverlapping);
    const aSrc = tl.registerSource(audioSource(AudioClip.silence(480n, 100n, 48_000.0, 1)));
    assert.throws(() => tl.placeClip(mTrk, 999n, 0n, 100n, 0n, 1.0), NotFoundError);
    assert.throws(() => tl.placeClip(999n, aSrc, 0n, 100n, 0n, 1.0), NotFoundError);
    assert.throws(() => tl.placeClip(mTrk, aSrc, 0n, 100n, 0n, 1.0), InvalidParameterError);
    assert.throws(() => tl.placeClip(mTrk, aSrc, 0n, 100n, 480n, 1.0), InvalidParameterError);
    assert.throws(() => tl.splitClip(999n, 1n, 10n), NotFoundError);
    assert.throws(() => tl.splitClip(mTrk, 999n, 10n), NotFoundError);
    assert.throws(() => tl.trimClip(999n, 1n, 0n, 10n), NotFoundError);
    assert.throws(() => tl.trimClip(mTrk, 999n, 0n, 10n), NotFoundError);
    assert.throws(() => tl.slipClip(999n, 1n, 0n), NotFoundError);
    assert.throws(() => tl.slipClip(mTrk, 999n, 0n), NotFoundError);
    assert.throws(() => tl.setClipLoop(999n, 1n, false, 0n, 0n), NotFoundError);
    assert.throws(() => tl.setClipLoop(mTrk, 999n, false, 0n, 0n), NotFoundError);
    const mSrc = tl.registerSource(midiSource(new MidiClip(480n, [])));
    const mcId = tl.placeClip(mTrk, mSrc, 0n, 480n, 0n, 1.0);
    assert.throws(() => tl.trimClip(mTrk, mcId, 500n, 100n), InvalidParameterError);
    assert.throws(() => tl.setClipLoop(mTrk, mcId, true, 0n, 0n), InvalidParameterError);
    assert.throws(() => tl.scheduleBlock(10, null as unknown as ScheduledEvent[]), InvalidParameterError);
  });

  it("verifies Round-2 Zero-CVE encapsulation (#private, Object.freeze, no internal* surface, CWE-1321, safeText, B4)", () => {
    const note = new NoteEvent(0n, 10n, 0, 60, 100);
    const mc = new MidiClip(480n, [note]);
    const ac = AudioClip.silence(480n, 4n, 48_000.0, 1);
    const ap = new AutomationPoint(0n, 0.5);
    const auc = new AutomationClip(480n, [ap]);
    const ci = new ClipInstance({
      clipId: 1n,
      sourceId: 1n,
      timelineStartTick: 0n,
      timelineDurationTicks: 100n,
      sourceOffsetTicks: 0n,
      loopEnabled: false,
      loopStartTick: 0n,
      loopLengthTicks: 100n,
      gain: 1.0,
      muted: false,
    });
    const qc = new QuantizeConfig(GridDivision.Quarter, GridModifier.Straight, 1.0, 0.0);
    const ts = new TimeSignature(4, 4);
    const tg = TalaGrid.fromPreset(TalaPreset.Teental, 480n);
    const tp = new TempoPoint(0n, 120.0);
    const tm = TempoMap.constant(120.0);
    const tr = new Transport(480, 48_000.0, 120.0);
    const trk = new Track(1n, "T", TrackKind.Midi, PlacementPolicy.NonOverlapping);
    const tl = new Timeline(480, 48_000.0, 120.0);

    for (const obj of [note, mc, ac, ap, auc, ci, qc, ts, tg, tp, tm, tr, trk, tl]) {
      assert.equal(Object.isFrozen(obj), true);
      for (const prop of Object.getOwnPropertyNames(obj)) {
        assert.equal(prop.startsWith("_"), false, `unexpected private-named own prop ${prop}`);
      }
    }

    assert.throws(() => {
      (note as unknown as { startTick: bigint }).startTick = 999n;
    }, TypeError);
    assert.throws(() => {
      (ci as unknown as { loopLengthTicks: bigint }).loopLengthTicks = 0n;
    }, TypeError);
    assert.throws(() => {
      (tl as unknown as { transport: unknown }).transport = null;
    }, TypeError);

    // Removed internal / mutable-exposure methods must not exist anywhere on objects, prototypes, or constructors
    assert.equal("internalTempoMap" in tr, false);
    assert.equal("internalTala" in tr, false);
    assert.equal("commitCursor" in tr, false);
    assert.equal("internalEvents" in mc, false);
    assert.equal("internalClips" in trk, false);
    assert.equal("pushClip" in trk, false);
    assert.equal("insertClipAfter" in trk, false);
    assert.equal("clone" in trk, false);
    assert.equal("internalTickAt" in auc, false);
    assert.equal("internalValueAt" in auc, false);
    assert.equal("lowerBound" in auc, false);
    assert.equal("findIndexAtTick" in auc, false);
    assert.equal("emitTickRange" in tl, false);
    assert.equal("emitLoopWrapNoteOffs" in tl, false);
    assert.equal("emitAudioSlicesAtTick" in tl, false);
    for (const staticName of [
      "trackAudibleFlag",
      "cursorUnemitted",
      "advanceFramePhase",
      "sortEpoch",
      "pushEvent",
    ]) {
      assert.equal(staticName in Timeline, false);
    }

    // Private constructors fail closed if invoked via JS bypass
    assert.throws(() => new (TalaGrid as unknown as new (...a: unknown[]) => unknown)(null, 1n, 1, []), InvalidParameterError);
    assert.throws(() => new (TempoMap as unknown as new (...a: unknown[]) => unknown)(null, []), InvalidParameterError);

    // CWE-1321 Object.prototype pollution resistance on .from({}) and config readers
    const proto = Object.prototype as Record<string, unknown>;
    const pollutedKeys = [
      "startTick",
      "durationTicks",
      "channel",
      "note",
      "velocity",
      "tick",
      "value",
      "division",
      "modifier",
      "strength",
      "swing",
      "numerator",
      "denominator",
      "bpm",
      "curve",
      "clipId",
      "sourceId",
      "timelineStartTick",
      "timelineDurationTicks",
      "sourceOffsetTicks",
      "loopEnabled",
      "loopStartTick",
      "loopLengthTicks",
      "gain",
      "muted",
      "kind",
      "clip",
    ];
    try {
      proto.startTick = 0n;
      proto.durationTicks = 10n;
      proto.channel = 0;
      proto.note = 60;
      proto.velocity = 100;
      proto.tick = 0n;
      proto.value = 0.5;
      proto.division = GridDivision.Quarter;
      proto.modifier = GridModifier.Straight;
      proto.strength = 1.0;
      proto.swing = 0.0;
      proto.numerator = 4;
      proto.denominator = 4;
      proto.bpm = 120.0;
      proto.curve = TempoCurve.Constant;
      proto.clipId = 1n;
      proto.sourceId = 1n;
      proto.timelineStartTick = 0n;
      proto.timelineDurationTicks = 100n;
      proto.sourceOffsetTicks = 0n;
      proto.loopEnabled = false;
      proto.loopStartTick = 0n;
      proto.loopLengthTicks = 100n;
      proto.gain = 1.0;
      proto.muted = false;
      proto.kind = "midi";
      proto.clip = mc;

      assert.throws(() => NoteEvent.from({}), InvalidParameterError);
      assert.throws(() => AutomationPoint.from({}), InvalidParameterError);
      assert.throws(() => QuantizeConfig.from({}), InvalidParameterError);
      assert.throws(() => TimeSignature.from({}), InvalidParameterError);
      assert.throws(() => TempoPoint.from({}), InvalidParameterError);
      assert.throws(() => new ClipInstance({} as never), InvalidParameterError);
      assert.throws(() => clipSourceLengthTicks({} as never), InvalidParameterError);
    } finally {
      for (const k of pollutedKeys) {
        delete proto[k];
      }
    }

    // A3: safeText & error constructors on null / Symbol / throwing toString
    const sym = Symbol("err");
    assert.equal(safeText("ok"), "ok");
    assert.equal(safeText(null), "null");
    assert.equal(safeText(sym), "Symbol(err)");
    const nfNull = new NotFoundError(null as unknown as string, null as unknown as bigint);
    assert.equal(nfNull.entity, "null");
    assert.ok(nfNull.message.includes("null"));
    const nfSym = new NotFoundError(sym as unknown as string, sym as unknown as bigint);
    assert.equal(nfSym.entity, "Symbol(err)");
    const ipSym = new InvalidParameterError(sym as unknown as string, null as unknown as string);
    assert.equal(ipSym.field, "Symbol(err)");
    const aoNull = new ArithmeticOverflowError(null as unknown as string);
    assert.equal(aoNull.context, "null");
    const leNull = new LimitExceededError(null as unknown as string, Number.NaN, Number.POSITIVE_INFINITY);
    assert.equal(leNull.limit, "null");
    const ovSym = new OverlapError(sym as unknown as string);
    assert.equal(ovSym.context, "Symbol(err)");
    const btsNull = new BufferTooSmallError(null as unknown as number, undefined as unknown as number);
    assert.ok(btsNull.message.includes("null"));
    const baseErr = new TimelineError(null as unknown as "INVALID_PARAMETER", sym as unknown as string);
    assert.equal(baseErr.message, "Symbol(err)");

    // A3: prototype-spoofed Float64Array rejection
    const spoofedArr = Object.setPrototypeOf([1.0, 2.0], Float64Array.prototype);
    assert.throws(() => validateFloat64Array(spoofedArr, "samples"), InvalidParameterError);
    const spoofedU8 = Object.setPrototypeOf(new Uint8Array(8), Float64Array.prototype);
    assert.throws(() => validateFloat64Array(spoofedU8, "samples"), InvalidParameterError);
    assert.throws(() => new AudioClip(480n, spoofedArr as unknown as Float64Array, 48_000.0, 1), InvalidParameterError);

    // B4: ClipInstance hostile construction
    assert.throws(() => new ClipInstance(null as never), InvalidParameterError);
    assert.throws(() => new ClipInstance([] as never), InvalidParameterError);
    assert.throws(() => new ClipInstance(new Float64Array(1) as never), InvalidParameterError);
    assert.throws(
      () =>
        new ClipInstance({
          clipId: 1n,
          sourceId: 1n,
          timelineStartTick: U64_MAX,
          timelineDurationTicks: 1n,
          sourceOffsetTicks: 0n,
          loopEnabled: false,
          loopStartTick: 0n,
          loopLengthTicks: 0n,
          gain: 1.0,
          muted: false,
        }),
      ArithmeticOverflowError,
    );
    assert.throws(
      () =>
        new ClipInstance({
          clipId: 1n,
          sourceId: 1n,
          timelineStartTick: 0n,
          timelineDurationTicks: 10n,
          sourceOffsetTicks: 0n,
          loopEnabled: true,
          loopStartTick: U64_MAX,
          loopLengthTicks: 1n,
          gain: 1.0,
          muted: false,
        }),
      ArithmeticOverflowError,
    );

    // B4: Track constructor hostile validation
    assert.throws(() => new Track(0n, "Ok", TrackKind.Midi, PlacementPolicy.NonOverlapping), InvalidParameterError);
    assert.throws(() => new Track(1n, 123 as unknown as string, TrackKind.Midi, PlacementPolicy.NonOverlapping), InvalidParameterError);
    assert.throws(() => new Track(1n, "", TrackKind.Midi, PlacementPolicy.NonOverlapping), InvalidParameterError);
    assert.throws(() => new Track(1n, "a".repeat(129), TrackKind.Midi, PlacementPolicy.NonOverlapping), InvalidParameterError);
    assert.throws(() => new Track(1n, "Ok", "Bad" as TrackKind, PlacementPolicy.NonOverlapping), InvalidParameterError);
    assert.throws(() => new Track(1n, "Ok", TrackKind.Midi, "Bad" as PlacementPolicy), InvalidParameterError);
    assert.throws(() => new Track(1n, "Ok", TrackKind.Midi, PlacementPolicy.NonOverlapping, "no" as unknown as boolean), InvalidParameterError);
    assert.throws(() => new Track(1n, "Ok", TrackKind.Midi, PlacementPolicy.NonOverlapping, false, "no" as unknown as boolean), InvalidParameterError);
    assert.throws(() => new Track(1n, "Ok", TrackKind.Midi, PlacementPolicy.NonOverlapping, false, false, null as unknown as ClipInstance[]), InvalidParameterError);
    assert.throws(() => new Track(1n, "Ok", TrackKind.Midi, PlacementPolicy.NonOverlapping, false, false, [null as unknown as ClipInstance]), InvalidParameterError);
    assert.throws(
      () => new Track(1n, "Ok", TrackKind.Midi, PlacementPolicy.NonOverlapping, false, false, new Array(MAX_CLIPS + 1).fill(ci)),
      LimitExceededError,
    );
    const ci2 = new ClipInstance({
      clipId: 2n,
      sourceId: 1n,
      timelineStartTick: 50n,
      timelineDurationTicks: 100n,
      sourceOffsetTicks: 0n,
      loopEnabled: false,
      loopStartTick: 0n,
      loopLengthTicks: 100n,
      gain: 1.0,
      muted: false,
    });
    assert.throws(
      () => new Track(1n, "Ok", TrackKind.Midi, PlacementPolicy.NonOverlapping, false, false, [ci, ci]),
      InvalidParameterError,
    );
    assert.throws(
      () => new Track(1n, "Ok", TrackKind.Midi, PlacementPolicy.NonOverlapping, false, false, [ci, ci2]),
      OverlapError,
    );
    const layeredTrack = new Track(1n, "Ok", TrackKind.Midi, PlacementPolicy.Layered, false, false, [ci, ci2]);
    assert.equal(layeredTrack.clipCount, 2);
    assert.equal(layeredTrack.findClipIndex(2n), 1);
    assert.throws(() => layeredTrack.findClipIndex(null as unknown as bigint), InvalidParameterError);

    // B4: clipSourceLengthTicks hostile inputs
    assert.throws(() => clipSourceLengthTicks(null as never), InvalidParameterError);
    assert.throws(() => clipSourceLengthTicks({ kind: "bogus" } as never), InvalidParameterError);
    assert.throws(() => clipSourceLengthTicks({ kind: "midi", clip: null } as never), InvalidParameterError);
    assert.throws(() => clipSourceLengthTicks({ kind: "audio", clip: {} } as never), InvalidParameterError);
    assert.throws(() => clipSourceLengthTicks({ kind: "automation", clip: null } as never), InvalidParameterError);
    assert.equal(clipSourceLengthTicks(audioSource(ac)), 480n);
    assert.equal(clipSourceLengthTicks(automationSource(auc)), 480n);

    // B4: errors.ts checked*U64, utf8ByteLength, and NaN/inverted bounds
    assert.throws(() => checkedAddU64(null as unknown as bigint, 1n, "add"), InvalidParameterError);
    assert.throws(() => checkedSubU64(null as unknown as bigint, 1n, "sub"), InvalidParameterError);
    assert.throws(() => checkedMulU64(1n, undefined as unknown as bigint, "mul"), InvalidParameterError);
    assert.throws(() => utf8ByteLength(null as unknown as string), InvalidParameterError);
    assert.throws(() => validateFiniteRange("x", 0.5, Number.NaN, 1.0), InvalidParameterError);
    assert.throws(() => validateFiniteRange("x", 0.5, 2.0, 1.0), InvalidParameterError);
    assert.throws(() => validateSafeIntRange("x", 5, Number.NaN, 10), InvalidParameterError);
    assert.throws(() => validateSafeIntRange("x", 5, 10, 5), InvalidParameterError);
  });

  it("verifies required_capabilities.json is pure [], src has zero forbidden patterns (VER08a), and warrant is LF", () => {
    const capPath = path.resolve(__dirname, "../../required_capabilities.json");
    const cap = JSON.parse(fs.readFileSync(capPath, "utf-8"));
    assert.equal(cap.package, "typescript/daw-timeline");
    assert.deepEqual(cap.capabilities, []);

    const warrantPath = path.resolve(__dirname, "../../daw-timeline.warrant");
    const warrantBytes = fs.readFileSync(warrantPath);
    assert.ok(warrantBytes.length > 0);
    assert.equal(warrantBytes.includes("\r"), false);

    const srcDir = path.resolve(__dirname, "../../src");
    const files = fs.readdirSync(srcDir).filter((f) => f.endsWith(".ts"));
    assert.ok(files.length >= 5);
    for (const f of files) {
      const code = fs.readFileSync(path.join(srcDir, f), "utf-8");
      assert.ok(!code.includes('from "node:'));
      assert.ok(!code.includes("eval("));
      assert.ok(!code.includes("Function("));
      assert.ok(!code.includes("RegExp"));
    }
  });
});
