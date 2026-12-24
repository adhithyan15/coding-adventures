import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  AnalysisFrame,
  ArpConfig,
  ArpDirection,
  AudioTranscriptionConfig,
  ChannelMessage,
  ChordQuality,
  CurveInterpolation,
  CurvePoint,
  DEFAULT_A4_HZ,
  DEFAULT_SA_HZ,
  FrameTranscriptionConfig,
  GridDivision,
  GrooveStep,
  GrooveTemplate,
  HumanizeConfig,
  MAX_ALLOC_BYTES,
  MAX_AUDIO_SAMPLES,
  MAX_BPM,
  MAX_CHORD_VOICES,
  MAX_CURVE_POINTS,
  MAX_CURVE_VALUE,
  MAX_EVENTS,
  MAX_GRID_TICKS,
  MAX_GROOVE_OFFSET_TICKS,
  MAX_GROOVE_STEPS,
  MAX_HUMANIZE_DURATION_TICKS,
  MAX_HUMANIZE_TIMING_TICKS,
  MAX_HUMANIZE_VELOCITY,
  MAX_INTERP_POINTS,
  MAX_MPE_BEND_RANGE_SEMITONES,
  MAX_PITCH_BEND_CENTS,
  MAX_PPQN,
  MAX_SAMPLE_RATE_HZ,
  MAX_TICK,
  MAX_TRACKS,
  MAX_VLQ_VALUE,
  MAX_WORK_BUDGET,
  MIN_BPM,
  MIN_SAMPLE_RATE_HZ,
  MidiEditError,
  MidiEvent,
  MidiFile,
  MidiTrack,
  MpeConfiguration,
  MpeProcessor,
  MpeZoneConfig,
  MpeZoneKind,
  PianoRollNote,
  RagaDirection,
  RagaId,
  ScaleSnapMode,
  SmfFormat,
  SplitMix64,
  Thaat,
  TimeDivision,
  TuningOutputMode,
  TupletRatio,
  U128_MAX,
  U64_MAX,
  WesternScale,
  WorkBudget,
  arpeggiate,
  assertPlainRecord,
  assertSplitMix64,
  assertWorkBudget,
  bpmToUsPerQuarter,
  canonicalizeF64,
  chargeWorkAndAllocNat,
  checkedAllocBytes,
  computeTupletGridTicksNat,
  copyDenseArray,
  decodeVlq,
  detectOnsets,
  encodeSmf,
  encodeVlq,
  frequencyToNote,
  generateChord,
  getFftCacheStats,
  gridTicksChecked,
  hpsPitch,
  humanizeNotes,
  interpolateCurve,
  isRealFloat64Array,
  isRealUint8Array,
  melakartaShrutiIndices,
  midiTrackToNotes,
  mpeBend14SignedNat,
  mpePitchBendCentsX1000,
  notesToMidiFile,
  parseSmf,
  quantizeAndApplyGroove,
  quantizeTickSwungChecked,
  quantizeTickSwungNat,
  rdpStepBudgetNat,
  readOwnProp,
  resampleCurveUniform,
  rmsEnergy,
  safeFormatValue,
  safeText,
  semitonesToPitchBend14,
  shrutiCents,
  snapNotesToScale,
  thinCurveRdp,
  transcribeAudioToNotes,
  transcribeFramesToNotes,
  validateBytesInput,
  validateEventBudgetNat,
  validateFiniteRange,
  validateMidiNoteNat,
  validatePpqnNat,
  validateSaHz,
  yinPitch,
} from "../src/index.js";

describe("AUD09 Hostile Inputs & Zero-CVE Security Hardening", () => {
  it("enforces hardened WorkBudget (WeakSet brand, limits, zeroed on exhaustion, no rollback)", () => {
    assert.throws(() => new WorkBudget(-1), MidiEditError);
    assert.throws(() => new WorkBudget(MAX_WORK_BUDGET + 1), MidiEditError);
    assert.throws(() => new WorkBudget(10, -1), MidiEditError);
    assert.throws(() => new WorkBudget(10, MAX_ALLOC_BYTES + 1), MidiEditError);
    assert.throws(() => new WorkBudget(1.5), MidiEditError);

    const wb = new WorkBudget(5, 1_000);
    wb.charge(3);
    assert.equal(wb.remaining(), 2);
    assert.throws(() => wb.charge(4), MidiEditError);
    assert.equal(wb.remaining(), 0);
    assert.throws(() => wb.charge(1), MidiEditError);

    const wb2 = new WorkBudget(100, 64);
    assert.throws(() => wb2.checkAlloc(65), MidiEditError);
    assert.throws(() => wb2.chargeAlloc(65), MidiEditError);
    wb2.chargeAlloc(32);
    assert.throws(() => wb2.chargeAlloc(33), MidiEditError);
    assert.equal(wb2.allocUsed(), 32);

    const wb3 = new WorkBudget(10, 10_000);
    assert.throws(() => wb3.checkAvailable(11), MidiEditError);
    assert.equal(wb3.remaining(), 0);

    // Prototype-spoofed WorkBudget must be rejected
    const fakeBudget = {
      remaining: () => 999,
      limit: () => 999,
      charge: () => {},
    };
    Object.setPrototypeOf(fakeBudget, WorkBudget.prototype);
    assert.throws(() => assertWorkBudget(fakeBudget), MidiEditError);
    assert.throws(() => assertWorkBudget(null), MidiEditError);
    assert.throws(() => assertWorkBudget(undefined), MidiEditError);
  });

  it("enforces CWE-1321 prototype-pollution, sparse-array, and single-snapshot getter TOCTOU guards", () => {
    const jsonProto = JSON.parse('{"__proto__": {"polluted": true}}') as unknown;
    assert.throws(() => assertPlainRecord(jsonProto, "opt"), MidiEditError);
    assert.throws(() => assertPlainRecord({ constructor: {} }, "opt"), MidiEditError);
    assert.throws(() => assertPlainRecord({ prototype: {} }, "opt"), MidiEditError);
    assert.throws(() => assertPlainRecord([], "opt"), MidiEditError);
    assert.throws(() => assertPlainRecord(null, "opt"), MidiEditError);
    assert.throws(() => assertPlainRecord(new Map(), "opt"), MidiEditError);

    const inherited = Object.create({ bpm: 120 }) as object;
    assert.equal(readOwnProp(inherited, "bpm"), undefined);
    assert.equal(readOwnProp({}, "__proto__"), undefined);
    assert.equal(readOwnProp({}, "constructor"), undefined);
    assert.equal(readOwnProp({}, "prototype"), undefined);

    // Sparse array length bomb must fail BEFORE allocating or iterating
    const bomb: number[] = [];
    bomb.length = 1_000_000_000;
    assert.throws(
      () => copyDenseArray(bomb, "arr", 16, "MAX_EVENTS"),
      MidiEditError,
    );
    const holey: number[] = [];
    holey.length = 2;
    holey[0] = 1;
    assert.throws(
      () => copyDenseArray(holey, "arr", 16, "MAX_EVENTS"),
      MidiEditError,
    );
    class SubArray extends Array<number> {}
    assert.throws(
      () => copyDenseArray(new SubArray(1, 2), "arr", 16, "MAX_EVENTS"),
      MidiEditError,
    );

    // Single-snapshot TOCTOU on AudioTranscriptionConfig getter
    let bpmReads = 0;
    const toctouCfg = {
      get bpm(): number {
        bpmReads++;
        return bpmReads === 1 ? 120.0 : -1.0;
      },
    };
    const cfg = new AudioTranscriptionConfig(toctouCfg);
    assert.equal(bpmReads, 1);
    assert.equal(cfg.bpm, 120.0);
    assert.ok(Object.isFrozen(cfg));

    // Single-snapshot TOCTOU on PianoRollNote.fromRecord
    let noteReads = 0;
    const toctouNote = {
      startTick: 0,
      durationTicks: 120,
      channel: 0,
      get note(): number {
        noteReads++;
        return noteReads === 1 ? 60 : 999;
      },
      velocity: 100,
    };
    const pn = PianoRollNote.fromRecord(toctouNote);
    assert.equal(noteReads, 1);
    assert.equal(pn.note, 60);
    assert.ok(Object.isFrozen(pn));
  });

  it("rejects prototype-spoofed/detached TypedArrays and handles safe error formatting", () => {
    const fakeU8: unknown = [];
    Object.setPrototypeOf(fakeU8, Uint8Array.prototype);
    assert.equal(isRealUint8Array(fakeU8), false);

    const realU8WithLen = new Uint8Array(4);
    Object.defineProperty(realU8WithLen, "length", { value: 4 });
    assert.equal(isRealUint8Array(realU8WithLen), false);

    const realF64WithByteLen = new Float64Array(2);
    Object.defineProperty(realF64WithByteLen, "byteLength", { value: 16 });
    assert.equal(isRealFloat64Array(realF64WithByteLen), false);

    const buf = new ArrayBuffer(8);
    const u8 = new Uint8Array(buf);
    structuredClone(buf, { transfer: [buf] });
    assert.equal(isRealUint8Array(u8), false);

    const fbuf = new ArrayBuffer(16);
    const f64 = new Float64Array(fbuf);
    structuredClone(fbuf, { transfer: [fbuf] });
    assert.equal(isRealFloat64Array(f64), false);

    assert.throws(() => parseSmf(fakeU8 as Uint8Array), MidiEditError);
    assert.throws(() => decodeVlq(fakeU8 as Uint8Array, 0), MidiEditError);

    // safeFormatValue must never invoke malicious toString/valueOf traps
    const trap = {
      toString() {
        throw new Error("boom");
      },
      valueOf() {
        throw new Error("boom");
      },
    };
    assert.equal(safeFormatValue(trap), "[object Object]");
    assert.equal(safeFormatValue(Symbol("sym")), "Symbol(sym)");
    assert.equal(safeFormatValue(() => {}), "[Function]");
    assert.equal(safeFormatValue([1, 2]), "[Array(2)]");
    assert.equal(safeFormatValue(new Uint8Array(3)), "[Uint8Array(3)]");
    assert.equal(safeText("", "fallback"), "fallback");
    assert.ok(safeText("x".repeat(200)).length <= 128);
  });

  it("rejects NaN, +/-Inf, booleans, and canonicalizes -0.0 and subnormals < 1e-30", () => {
    for (const bad of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
      assert.throws(() => canonicalizeF64("x", bad), MidiEditError);
      assert.throws(() => PianoRollNote.withMpe(0, 10, 0, 60, 100, bad, 64, 0), MidiEditError);
      assert.throws(() => CurvePoint.new(0, bad), MidiEditError);
      assert.throws(() => rmsEnergy([bad]), MidiEditError);
    }

    assert.equal(Object.is(canonicalizeF64("negZero", -0.0), 0.0), true);
    assert.equal(Object.is(canonicalizeF64("sub", 1.0e-35), 0.0), true);
    assert.equal(Object.is(canonicalizeF64("subNeg", -1.0e-35), 0.0), true);
    assert.equal(canonicalizeF64("normal", 1.0e-20), 1.0e-20);

    // Booleans rejected where ints/numbers expected
    assert.throws(() => PianoRollNote.new(true as unknown as number, 10, 0, 60, 100), MidiEditError);
    assert.throws(() => new SplitMix64(true as unknown as number), MidiEditError);
    assert.throws(() => encodeVlq(false as unknown as number), MidiEditError);
    assert.throws(() => checkedAllocBytes(-1, 8), MidiEditError);
    assert.throws(() => checkedAllocBytes(Number.MAX_SAFE_INTEGER, 8), MidiEditError);
  });

  it("enforces all AUD09 caps and zero-division guards", () => {
    const tooManyNotes = { length: MAX_EVENTS + 1 };
    assert.throws(() => notesToMidiFile(tooManyNotes as unknown as PianoRollNote[], 480, 120), MidiEditError);

    for (const fn of [
      () => PianoRollNote.new(0, 0, 0, 60, 100),
      () => PianoRollNote.new(MAX_TICK, 1, 0, 60, 100),
      () => PianoRollNote.new(0, 120, 16, 60, 100),
      () => PianoRollNote.new(0, 120, 0, 128, 100),
      () => PianoRollNote.new(0, 120, 0, 60, 128),
      () => PianoRollNote.withMpe(0, 120, 0, 60, 100, MAX_PITCH_BEND_CENTS + 1, 64, 0),
      () => PianoRollNote.new(0, 120, 0, 60, 100).pitchBend14(0),
      () => PianoRollNote.withMpe(0, 120, 0, 60, 100, 1300, 64, 0).pitchBend14(12),
      () => encodeVlq(-1),
      () => encodeVlq(MAX_VLQ_VALUE + 1),
      () => decodeVlq(new Uint8Array([0x80, 0x80, 0x80, 0x80, 0x00]), 0),
      () => decodeVlq(new Uint8Array([0x80]), 0),
      () => bpmToUsPerQuarter(0),
      () => bpmToUsPerQuarter(MIN_BPM - 0.1),
      () => bpmToUsPerQuarter(MAX_BPM + 1),
      () => TimeDivision.ticksPerQuarter(0),
      () => TimeDivision.ticksPerQuarter(MAX_PPQN + 1),
      () => TimeDivision.smpte(-23, 1),
      () => TimeDivision.smpte(-24, 0),
      () => TimeDivision.fromU16(0),
      () => TimeDivision.fromU16(70_000),
      () => ChannelMessage.decodeWithStatus(0x70, new Uint8Array([0, 0]), 0),
      () => ChannelMessage.decodeWithStatus(0x90, new Uint8Array([0]), 0),
      () => ChannelMessage.decodeWithStatus(0x90, new Uint8Array([0x80, 0]), 0),
      () => ChannelMessage.decodeWithStatus(0xc0, new Uint8Array([]), 0),
      () => ChannelMessage.decodeWithStatus(0xc0, new Uint8Array([0x80]), 0),
      () => MidiEvent.meta(0, 0x2f, new Uint8Array([1])),
      () => MidiEvent.sysex(0, 0xf1, new Uint8Array([])),
      () => MidiEvent.setTempo(0, 0),
      () => new MidiFile(SmfFormat.SingleTrack, TimeDivision.ticksPerQuarter(480), []),
      () =>
        new MidiFile(SmfFormat.SingleTrack, TimeDivision.ticksPerQuarter(480), [
          new MidiTrack([MidiEvent.endOfTrack()]),
          new MidiTrack([MidiEvent.endOfTrack()]),
        ]),
      () =>
        new MidiFile(SmfFormat.SingleTrack, TimeDivision.ticksPerQuarter(480), [
          new MidiTrack([]),
        ]),
      () =>
        new MidiFile(SmfFormat.SingleTrack, TimeDivision.ticksPerQuarter(480), [
          new MidiTrack([MidiEvent.channel(0, ChannelMessage.noteOn(0, 60, 100))]),
        ]),
      () =>
        new MidiFile(SmfFormat.SingleTrack, TimeDivision.ticksPerQuarter(480), [
          new MidiTrack([
            MidiEvent.endOfTrack(),
            MidiEvent.channel(0, ChannelMessage.noteOn(0, 60, 100)),
          ]),
        ]),
      () => mpePitchBendCentsX1000(16_384, 48),
      () => semitonesToPitchBend14(0.0, 0),
      () => new MpeZoneConfig(99 as MpeZoneKind, 7),
      () => new MpeZoneConfig(MpeZoneKind.Lower, 16),
      () =>
        new MpeConfiguration(
          new MpeZoneConfig(MpeZoneKind.Lower, 8),
          new MpeZoneConfig(MpeZoneKind.Upper, 7),
        ),
      () => new TupletRatio(0, 2),
      () => new TupletRatio(65, 2),
      () => new TupletRatio(2, 65),
      () => gridTicksChecked(480, "bad" as GridDivision),
      () => quantizeTickSwungChecked(10, 0, 100, 0),
      () => quantizeTickSwungChecked(10, MAX_GRID_TICKS + 1, 100, 0),
      () => quantizeTickSwungChecked(10, 120, 1001, 0),
      () => quantizeTickSwungChecked(10, 120, 100, 751),
      () => new GrooveStep(MAX_GROOVE_OFFSET_TICKS + 1, 1.0, 1.0),
      () => new GrooveTemplate(0, 0.0, 1.0, [GrooveStep.identity()]),
      () => new GrooveTemplate(MAX_GRID_TICKS + 1, 0.0, 1.0, [GrooveStep.identity()]),
      () => new GrooveTemplate(120, 0.0, 1.0, []),
      () => new GrooveTemplate(120, 0.0, 1.0, new Array(MAX_GROOVE_STEPS + 1).fill(GrooveStep.identity())),
      () => quantizeAndApplyGroove([], 0, GrooveTemplate.straight(120)),
      () => new HumanizeConfig(0n, MAX_HUMANIZE_TIMING_TICKS + 1, 0, 0),
      () => new HumanizeConfig(0n, 0, MAX_HUMANIZE_VELOCITY + 1, 0),
      () => new HumanizeConfig(0n, 0, 0, MAX_HUMANIZE_DURATION_TICKS + 1),
      () => ChordQuality.custom([]),
      () => ChordQuality.custom(new Array(MAX_CHORD_VOICES + 1).fill(0)),
      () => ChordQuality.custom([49]),
      () => generateChord(60, ChordQuality.Major, 3, 0, 120, 0, 100),
      () => generateChord(127, ChordQuality.Major, 0, 0, 120, 0, 100),
      () => generateChord(60, ChordQuality.Major, 0, 0, 0, 0, 100),
      () => generateChord(60, ChordQuality.Major, 0, 0, 120, 0, 100, MAX_HUMANIZE_DURATION_TICKS + 1),
      () => new ArpConfig(ArpDirection.Up, 0, 120, 1.0, 4),
      () => new ArpConfig(ArpDirection.Up, 1, 0, 1.0, 4),
      () => new ArpConfig(ArpDirection.Up, 1, 120, 1.0, 0),
      () => new ArpConfig(ArpDirection.Up, 1, 120, 1.0, MAX_EVENTS + 1),
      () => arpeggiate([], new ArpConfig(ArpDirection.Up, 1, 120, 1.0, 4)),
      () => shrutiCents(22),
      () => validateSaHz(19.0),
      () => melakartaShrutiIndices(73),
      () => ScaleSnapMode.western(12, WesternScale.Major),
      () => ScaleSnapMode.customShrutis(60, []),
      () => ScaleSnapMode.customShrutis(60, [22]),
      () => TuningOutputMode.mpeShrutiMicrotonal(DEFAULT_SA_HZ, 0),
      () => CurvePoint.new(0, MAX_CURVE_VALUE + 1),
      () => thinCurveRdp([], 0.1),
      () => thinCurveRdp([CurvePoint.new(10, 0), CurvePoint.new(5, 0)], 0.1),
      () => interpolateCurve([CurvePoint.new(10, 0), CurvePoint.new(10, 1)], [10], CurveInterpolation.Linear),
      () => resampleCurveUniform([CurvePoint.new(0, 0), CurvePoint.new(100, 1)], 0, CurveInterpolation.Linear),
      () => resampleCurveUniform([CurvePoint.new(0, 0), CurvePoint.new(MAX_INTERP_POINTS + 1, 1)], 1, CurveInterpolation.Linear),
      () => rmsEnergy([]),
      () => frequencyToNote(0.0, DEFAULT_A4_HZ),
      () => new AudioTranscriptionConfig({ bpm: 0.0 }),
      () => new AudioTranscriptionConfig({ quantizeGridTicks: 0 }),
      () => new AudioTranscriptionConfig({ mpeBendRangeSemitones: 0 }),
      () => transcribeAudioToNotes([], 16_000.0),
      () => transcribeAudioToNotes([2.0e6], 16_000.0),
      () => transcribeAudioToNotes([0.0], MIN_SAMPLE_RATE_HZ - 1.0),
      () => transcribeAudioToNotes([0.0], MAX_SAMPLE_RATE_HZ + 1.0),
      () =>
        transcribeFramesToNotes([
          new AnalysisFrame(1.0, true, 440, 0.5),
          new AnalysisFrame(0.5, true, 440, 0.5),
        ]),
      // Additional branch & error-path guards
      () => MidiEvent.channel(MAX_VLQ_VALUE + 1, ChannelMessage.noteOn(0, 60, 100)),
      () => MidiEvent.meta(0, 0x80, new Uint8Array([])),
      () => ChannelMessage.noteOn(0, 60, 100).statusByte() && new ChannelMessage("Bad" as never, 0),
      () => new MpeZoneConfig(MpeZoneKind.Lower, -1),
      () => new MpeConfiguration(new MpeZoneConfig(MpeZoneKind.Upper, 2) as never),
      () => new MpeConfiguration(undefined, new MpeZoneConfig(MpeZoneKind.Lower, 2) as never),
      () => new MpeProcessor("bad" as never),
      () => new MpeProcessor().processMessage("bad" as never),
      () => new TupletRatio(-1, 2),
      () => new GrooveTemplate(-1, 0.0, 1.0, [GrooveStep.identity()]),
      () => quantizeAndApplyGroove([], -1, GrooveTemplate.straight(120)),
      () => new HumanizeConfig(-1, 0, 0, 0),
      () => new HumanizeConfig(0n, -1, 0, 0),
      () => new HumanizeConfig(0n, 0, -1, 0),
      () => new HumanizeConfig(0n, 0, 0, -1),
      () => humanizeNotes([], "bad" as never),
      () => generateChord(60, "bad" as never, 0, 0, 120, 0, 100),
      () => generateChord(60, ChordQuality.Major, -1, 0, 120, 0, 100),
      () => generateChord(60, ChordQuality.Major, 0, 0, 120, 0, 100, -1),
      () => generateChord(60, ChordQuality.Major, 0, MAX_TICK - 10, 20, 0, 100),
      () => ArpDirection.random(-1),
      () => new ArpConfig("bad" as never, 1, 120, 1.0, 4),
      () => new ArpConfig(ArpDirection.Up, 1, -1, 1.0, 4),
      () => arpeggiate([PianoRollNote.new(0, 120, 0, 60, 100)], new ArpConfig(ArpDirection.Up, 1, MAX_TICK, 1.0, 2)),
      () => shrutiCents(-1),
      () => ScaleSnapMode.thaat(60, "Bad" as never),
      () => ScaleSnapMode.raga(60, "Bad" as never),
      () => ScaleSnapMode.raga(60, RagaId.Yaman, "Bad" as never),
      () => interpolateCurve([CurvePoint.new(0, 0)], [0], "Bad" as never),
      () => validateMidiNoteNat(-1n, 0n, 0n),
      () => validateMidiNoteNat(U64_MAX + 1n, 0n, 0n),
      () => computeTupletGridTicksNat(0n, 1n, 2n, 2n, 3n),
      () => computeTupletGridTicksNat(480n, 1n, 0n, 2n, 3n),
      () => computeTupletGridTicksNat(480n, 5n, 2n, 2n, 3n),
      () => computeTupletGridTicksNat(480n, 1n, 17n, 2n, 3n),
      () => computeTupletGridTicksNat(480n, 1n, 2n, 0n, 3n),
      () => computeTupletGridTicksNat(480n, 1n, 2n, 2n, 65n),
      () => computeTupletGridTicksNat(1n, 1n, 16n, 1n, 64n),
      () => mpeBend14SignedNat(0n, 0n, 0n),
      () => mpeBend14SignedNat(2n, 0n, 48n),
      () => rdpStepBudgetNat(100n, 0n, 101n),
      () => chargeWorkAndAllocNat(MAX_WORK_BUDGET + 1 > 0 ? BigInt(MAX_WORK_BUDGET + 1) : 0n, 0n, 0n, 0n),
      () => chargeWorkAndAllocNat(100n, 0n, BigInt(MAX_ALLOC_BYTES + 1), 0n),
      () => new SplitMix64(-1),
      () => new SplitMix64(0).bounded(-1),
      () => new SplitMix64(0).boundedU64(-1n),
      () => new SplitMix64(0).signedRange(-1),
      () => new SplitMix64(0).signedRangeNumber(-1),
      () => new SplitMix64(0).boundedU64("bad" as never),
      () => new SplitMix64(0).boundedU64((1n << 64n) + 1n),
      () => new SplitMix64(0).signedRange(U64_MAX + 1n),
      () => validateMidiNoteNat("bad" as never, 0n, 0n),
      () => validatePpqnNat(-1n),
      () => validateEventBudgetNat(-1n, 0n),
      () => quantizeTickSwungNat("bad" as never, 120n, 1000n, 0n),
      () => quantizeTickSwungNat(0n, 0n, 1000n, 0n),
      () => quantizeTickSwungNat(0n, BigInt(MAX_GRID_TICKS) + 1n, 1000n, 0n),
      () => quantizeTickSwungNat(0n, 120n, 1001n, 0n),
      () => quantizeTickSwungNat(0n, 120n, 1000n, 751n),
      () => mpeBend14SignedNat(0n, 0n, 97n),
      () => rdpStepBudgetNat(BigInt(MAX_EVENTS) + 1n, 0n, 0n),
      () => rdpStepBudgetNat("bad" as never, 0n, 0n),
      () => decodeVlq(new Uint8Array([0]), -1),
      () => ChannelMessage.decodeWithStatus(0x90, new Uint8Array([0, 0]), -1),
      () => TimeDivision.smpte(-24, 256),
      () => MidiEvent.sysex(0, 0xf0, new Uint8Array(65_537)),
      () => MidiEvent.meta(0, 0x01, new Uint8Array(65_537)),
      () => new MidiFile(99 as SmfFormat, TimeDivision.ticksPerQuarter(480), [new MidiTrack([MidiEvent.endOfTrack()])]),
      () => encodeSmf("bad" as never),
      () => midiTrackToNotes("bad" as never),
      () => notesToMidiFile([PianoRollNote.new(0, 120, 0, 60, 100)], 480, 120, 0),
      () =>
        parseSmf(
          new Uint8Array([
            0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0,
            0x42, 0x41, 0x44, 0x21, 0, 0, 0, 4,
          ]),
        ),
      () =>
        parseSmf(
          new Uint8Array([
            0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0,
            0x4d, 0x54, 0x72, 0x6b, 0, 0, 0, 99, 0, 0xff, 0x2f, 0,
          ]),
        ),
      () =>
        parseSmf(
          new Uint8Array([
            0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0,
            0x4d, 0x54, 0x72, 0x6b, 0, 0, 0, 4, 0x00, 0x90, 60, 100,
          ]),
        ),
      () =>
        parseSmf(
          new Uint8Array([
            0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0,
            0x4d, 0x54, 0x72, 0x6b, 0, 0, 0, 6, 0x00, 0xff, 0x2f, 0x00, 0x00, 0x00,
          ]),
        ),
      () =>
        parseSmf(
          new Uint8Array([
            0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0,
            0x4d, 0x54, 0x72, 0x6b, 0, 0, 0, 5, 0x00, 0xff, 0x2f, 0x01, 0x00,
          ]),
        ),
      () =>
        parseSmf(
          new Uint8Array([
            0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0,
            0x4d, 0x54, 0x72, 0x6b, 0, 0, 0, 4, 0x00, 0xf1, 0x00, 0x00,
          ]),
        ),
      () => CurvePoint.new(0, 0) && interpolateCurve([CurvePoint.new(0, 0)], [0], CurveInterpolation.Linear, "bad" as never),
      () => AudioTranscriptionConfig.default() && new AudioTranscriptionConfig({ scaleSnap: "bad" as never }),
      () => new FrameTranscriptionConfig({ a4Hz: 50 }),
      () => transcribeFramesToNotes([], "bad" as never),
      () => transcribeAudioToNotes([0.1], 16_000, "bad" as never),
      () => snapNotesToScale([], "bad" as never, TuningOutputMode.TwelveTetMidi),
      () => snapNotesToScale([], ScaleSnapMode.western(0, WesternScale.Major), "bad" as never),
      () => arpeggiate([PianoRollNote.new(0, 120, 0, 60, 100)], new ArpConfig(ArpDirection.Up, 8, 120, 1.0, 4) && "bad" as never),
      () => gridTicksChecked(480, GridDivision.Quarter, "bad" as never),
      () => new GrooveTemplate(120, 0.0, 1.0, ["bad" as never]),
      () => quantizeTickSwungChecked(10, -1, 100, 0),
      () => new GrooveTemplate(120, 0.0, 1.0, [GrooveStep.identity()]) && quantizeAndApplyGroove([], 120, "bad" as never),
      () => validateBytesInput("bad"),
      () => {
        throw MidiEditError.nonFiniteInput("f");
      },
      () => assertSplitMix64("bad" as never),
    ]) {
      assert.throws(fn, MidiEditError);
    }

    // Caps on dense array lengths
    assert.throws(
      () => copyDenseArray({ length: MAX_CURVE_POINTS + 1 }, "pts", MAX_CURVE_POINTS),
      MidiEditError,
    );
    assert.throws(
      () => copyDenseArray({ length: MAX_TRACKS + 1 }, "trks", MAX_TRACKS),
      MidiEditError,
    );
    assert.throws(
      () => copyDenseArray({ length: MAX_AUDIO_SAMPLES + 1 }, "smp", MAX_AUDIO_SAMPLES),
      MidiEditError,
    );
  });

  it("rejects malformed SMF payloads cleanly", () => {
    for (const bad of [
      new Uint8Array([1, 2, 3]), // truncated MThd
      new TextEncoder().encode("BAD!0000000000"), // bad magic
      new Uint8Array([0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 5, 0, 0, 0, 1, 1, 0xe0]), // headerLen != 6
      new Uint8Array([0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 3, 0, 1, 1, 0xe0]), // bad fmt 3
      new Uint8Array([0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 1, 0, 0, 1, 0xe0]), // 0 tracks
      new Uint8Array([0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 2, 1, 0xe0]), // fmt0 w/ 2 tracks
      new Uint8Array([0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0, 0x42, 0x41]), // truncated MTrk
      new Uint8Array([
        0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0,
        0x4d, 0x54, 0x72, 0x6b, 0, 0, 0, 5, 0x00, 0xff, 0x2f, 0x00, 0x00,
      ]), // trailing byte after EOT
      new Uint8Array([
        0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0,
        0x4d, 0x54, 0x72, 0x6b, 0, 0, 0, 2, 0x00, 0x40,
      ]), // running status without prior status
    ]) {
      assert.throws(() => parseSmf(bad), MidiEditError);
    }
  });

  it("handles degenerate/adversarial RDP curves and iterative stack depth safely (CWE-674/835)", () => {
    // Coincident and collinear endpoints (dx == 0, CWE-369)
    const vertical = [
      CurvePoint.new(10, 0.0),
      CurvePoint.new(10, 5.0),
      CurvePoint.new(10, 10.0),
    ];
    const vOut = thinCurveRdp(vertical, 0.1);
    assert.equal(vOut.length, 2);

    // 5,000-point curve without recursion overflow
    const deep: CurvePoint[] = [];
    for (let i = 0; i < 5_000; i++) {
      deep.push(CurvePoint.new(i, Math.sin(i * 0.05) * 100.0));
    }
    const dOut = thinCurveRdp(deep, 0.5);
    assert.equal(dOut[0].tick, 0);
    assert.equal(dOut[dOut.length - 1].tick, 4_999);

    // Adversarial staircase curve fails closed on tight WorkBudget
    const staircase: CurvePoint[] = [];
    for (let i = 0; i < 500; i++) {
      staircase.push(CurvePoint.new(i, i % 2 === 0 ? 0.0 : 100.0));
    }
    const tightWb = new WorkBudget(2_000, MAX_ALLOC_BYTES);
    assert.throws(() => thinCurveRdp(staircase, 0.01, tightWb), MidiEditError);
    assert.equal(tightWb.remaining(), 0);
  });

  it("enforces transcribe budgets, capped FFT caches, and Nyquist bounds", () => {
    const sig = new Float64Array(256);
    for (let i = 0; i < sig.length; i++) {
      sig[i] = i % 2 === 0 ? 0.25 : -0.25;
    }

    for (const fn of [
      () => detectOnsets(sig, 48_000.0, 0),
      () => detectOnsets(sig, 48_000.0, -1),
      () => detectOnsets(sig, 48_000.0, 512, 0),
      () => detectOnsets(sig, 48_000.0, 512, 3),
      () => detectOnsets(sig, 48_000.0, 512, 1024, 1.5, Number.NaN),
      () => yinPitch(sig, 48_000.0, 0.0),
      () => yinPitch(sig, 48_000.0, 40.0, 0.0),
      () => yinPitch(sig, 48_000.0, 40.0, 2000.0, 1.0),
      () => hpsPitch(sig, 48_000.0, 0),
      () => hpsPitch(sig, 48_000.0, 5, 40.0, 2000.0, 0),
      // Nyquist upper bound
      () => yinPitch(new Float64Array(2048).fill(0.5), 8_000.0, 5_000.0, 90_000.0),
      () => hpsPitch(new Float64Array(2048).fill(0.5), 8_000.0, 5, 5_000.0, 90_000.0),
      () => yinPitch(new Float64Array(2048).fill(0.5), 8_000.0, 100.0, 4_001.0),
      () => hpsPitch(new Float64Array(2048).fill(0.5), 8_000.0, 5, 100.0, 4_001.0),
    ]) {
      assert.throws(fn, MidiEditError);
    }

    // Dense-hop STFT budget rejection upfront
    const bigSig = new Float64Array(65_536).fill(0.5);
    assert.throws(
      () => detectOnsets(bigSig, 48_000.0, 1, 1024),
      MidiEditError,
    );

    // YIN budget exhaustion zeroes remaining and never leaks > 32768 into cache
    const wbYin = WorkBudget.withLimits(70_000, 600_000);
    const yinSig = new Float64Array(65_536);
    for (let i = 0; i < yinSig.length; i++) yinSig[i] = i % 2 === 0 ? 0.25 : -0.25;
    assert.throws(
      () => yinPitch(yinSig, 48_000.0, 0.1, 2_000.0, 0.15, wbYin),
      MidiEditError,
    );
    assert.equal(wbYin.remaining(), 0);

    const wbYinBig = WorkBudget.withLimits(20_000_000, 16_000_000);
    yinPitch(yinSig.subarray(0, 22_000), 48_000.0, 4.0, 2_000.0, 0.15, wbYinBig);
    assert.ok(getFftCacheStats().maxCachedLength <= 32_768);

    const wbHps = WorkBudget.withLimits(1_100, 16_000);
    assert.throws(
      () => hpsPitch(yinSig.subarray(0, 1024), 48_000.0, 5, 40.0, 2000.0, 32_768, wbHps),
      MidiEditError,
    );
    assert.equal(wbHps.remaining(), 0);
  });

  it("enforces Warrant v1 U64/Nat boundary rejections", () => {
    assert.throws(() => validateMidiNoteNat(128n, 100n, 0n), MidiEditError);
    assert.throws(() => validateMidiNoteNat(60n, 100n, 16n), MidiEditError);
    assert.throws(() => validatePpqnNat(0n), MidiEditError);
    assert.throws(() => validatePpqnNat(32768n), MidiEditError);
    assert.throws(() => validateEventBudgetNat(500000n, 1n), MidiEditError);
    assert.throws(() => validateEventBudgetNat(U64_MAX, 1n), MidiEditError);
    assert.throws(() => computeTupletGridTicksNat(480n, 1n, 2n, 2n, 0n), MidiEditError);
    assert.throws(() => quantizeTickSwungNat(-1n, 120n, 1000n, 0n), MidiEditError);
    assert.throws(() => mpeBend14SignedNat(0n, 4801n, 48n), MidiEditError);
    assert.throws(() => rdpStepBudgetNat(100n, 200n, 4n), MidiEditError);
    assert.throws(() => chargeWorkAndAllocNat(100n, 101n, 0n, 0n), MidiEditError);
    assert.throws(() => chargeWorkAndAllocNat(1000n, 10n, 67108800n, 65n), MidiEditError);
    assert.throws(() => chargeWorkAndAllocNat(U128_MAX + 1n, 0n, 0n, 0n), MidiEditError);
  });

  it("F4: safeFormatValue guards Array Proxy traps and TypedArray/DataView own byteLength getters", () => {
    const proxyArr = new Proxy([], {
      get() {
        throw new Error("PROXY_TRAP");
      },
    });
    const proxyFmt = safeFormatValue(proxyArr);
    assert.ok(proxyFmt.startsWith("[Array"));
    assert.throws(
      () => assertPlainRecord(proxyArr, "opt"),
      (err: unknown) =>
        err instanceof MidiEditError && err.kind === "InvalidParameter",
    );

    const proxyThrowDesc = new Proxy([], {
      getOwnPropertyDescriptor() {
        throw new Error("DESC_TRAP");
      },
    });
    assert.equal(safeFormatValue(proxyThrowDesc), "[Array]");

    class TrapSubArray extends Array<number> {
      override get length(): number {
        throw new Error("SUB_LENGTH_TRAP");
      }
    }
    const sub = new TrapSubArray();
    assert.equal(safeFormatValue(sub), "[Array]");

    const revoked = Proxy.revocable([], {});
    revoked.revoke();
    assert.equal(safeFormatValue(revoked.proxy), "[Array]");

    const u8Trap = new Uint8Array(8);
    Object.defineProperty(u8Trap, "byteLength", {
      get() {
        throw new Error("TRAP_BYTELENGTH");
      },
    });
    assert.equal(safeFormatValue(u8Trap), "[ArrayBufferView]");
    assert.throws(() => parseSmf(u8Trap), MidiEditError);

    const dv = new DataView(new ArrayBuffer(5));
    assert.equal(safeFormatValue(dv), "[DataView(5)]");
    const dvTrap = new DataView(new ArrayBuffer(5));
    Object.defineProperty(dvTrap, "byteLength", {
      get() {
        throw new Error("TRAP_DV");
      },
    });
    assert.equal(safeFormatValue(dvTrap), "[ArrayBufferView]");
  });

  it("F5: transcribeAudioToNotes charges exact YIN/HPS budgets and clamps Nyquist for low sr", () => {
    // 20_000 samples at 48 kHz enters yinDifferenceFft (fftLen = 32_768 -> 1,198,872 B)
    const sr = 48_000.0;
    const n = 20_000;
    const sig = new Float64Array(n);
    for (let i = 0; i < n; i++) {
      sig[i] = 0.25 * Math.sin((2.0 * Math.PI * 440.0 * i) / sr);
    }
    const tightAlloc = WorkBudget.withLimits(MAX_WORK_BUDGET, 850_000);
    assert.throws(
      () => transcribeAudioToNotes(sig, sr, undefined, tightAlloc),
      (err: unknown) =>
        err instanceof MidiEditError && err.kind === "LimitExceeded",
    );

    // Low sample rate sr in [1000.0, 4000.0): fMax clamped to sr * 0.5 so Nyquist is never violated
    const lowSr = 2_000.0;
    const lowSig = new Float64Array(4_000);
    for (let i = 0; i < lowSig.length; i++) {
      lowSig[i] = 0.25 * Math.sin((2.0 * Math.PI * 440.0 * i) / lowSr);
    }
    const lowRes = transcribeAudioToNotes(lowSig, lowSr);
    assert.ok(lowRes.notes.length >= 1);
  });

  it("F6: validateFiniteRange rejects negative subnormals before FTZ canonicalization", () => {
    assert.throws(
      () => validateFiniteRange("x", -1.0e-31, 0.0, 1.0),
      (err: unknown) =>
        err instanceof MidiEditError && err.kind === "InvalidParameter",
    );
    assert.throws(() => new GrooveStep(0, -1.0e-31, 1.0), MidiEditError);
    assert.throws(
      () => new GrooveTemplate(120, -1.0e-31, 1.0, [GrooveStep.identity()]),
      MidiEditError,
    );
    assert.throws(
      () => new GrooveTemplate(120, 0.0, -1.0e-31, [GrooveStep.identity()]),
      MidiEditError,
    );
    assert.throws(
      () => thinCurveRdp([CurvePoint.new(0, 0), CurvePoint.new(10, 1)], -1.0e-31),
      MidiEditError,
    );
    assert.throws(() => new AnalysisFrame(-1.0e-31, true, 440.0, 0.5), MidiEditError);
    assert.throws(() => new AnalysisFrame(0.0, true, -1.0e-31, 0.5), MidiEditError);
    assert.throws(() => new AnalysisFrame(0.0, true, 440.0, -1.0e-31), MidiEditError);
    assert.throws(
      () => new AudioTranscriptionConfig({ quantizeStrength: -1.0e-31 }),
      MidiEditError,
    );
    assert.throws(
      () => new FrameTranscriptionConfig({ minRmsThreshold: -1.0e-31 }),
      MidiEditError,
    );
    // -0.0 and +1e-31 within [0.0, 1.0] canonicalize to +0.0
    assert.equal(Object.is(validateFiniteRange("x", -0.0, 0.0, 1.0), 0.0), true);
    assert.equal(Object.is(validateFiniteRange("x", 1.0e-31, 0.0, 1.0), 0.0), true);
  });

  it("F7: checks WorkBudget upfront before copying or reading element getters on large arrays", () => {
    const trapWithIndex50 = <T>(len: number, fillVal: T): T[] => {
      const arr = new Array<T>(len).fill(fillVal);
      Object.defineProperty(arr, 50, {
        configurable: true,
        get() {
          throw new Error("COPIED_BEFORE_BUDGET_CHECK");
        },
      });
      return arr;
    };

    const bigLen = 100_000;
    const trapSamples = trapWithIndex50<number>(bigLen, 0.1);
    const trapNotes = trapWithIndex50<PianoRollNote>(
      bigLen,
      PianoRollNote.new(0, 120, 0, 60, 100),
    );
    const trapFrames = trapWithIndex50<AnalysisFrame>(
      bigLen,
      new AnalysisFrame(0.0, true, 440.0, 0.5),
    );
    const trapCurve = trapWithIndex50<CurvePoint>(bigLen, CurvePoint.new(0, 0));
    const trapTicks = trapWithIndex50<number>(bigLen, 0);

    const isBudgetErr = (err: unknown): boolean =>
      err instanceof MidiEditError &&
      (err.kind === "WorkBudgetExhausted" || err.kind === "LimitExceeded");

    const tightBudgets = (): WorkBudget[] => [
      WorkBudget.withLimits(2, MAX_ALLOC_BYTES),
      WorkBudget.withLimits(MAX_WORK_BUDGET, 100),
    ];

    for (const wb of tightBudgets()) {
      assert.throws(() => rmsEnergy(trapSamples, wb), isBudgetErr);
    }
    for (const wb of tightBudgets()) {
      assert.throws(() => detectOnsets(trapSamples, 48_000.0, 512, 1024, 1.5, 0.08, wb), isBudgetErr);
    }
    for (const wb of tightBudgets()) {
      assert.throws(() => yinPitch(trapSamples, 48_000.0, 40.0, 2000.0, 0.15, wb), isBudgetErr);
    }
    for (const wb of tightBudgets()) {
      assert.throws(() => hpsPitch(trapSamples, 48_000.0, 5, 40.0, 2000.0, undefined, wb), isBudgetErr);
    }
    for (const wb of tightBudgets()) {
      assert.throws(() => transcribeAudioToNotes(trapSamples, 48_000.0, undefined, wb), isBudgetErr);
    }
    for (const wb of tightBudgets()) {
      assert.throws(() => transcribeFramesToNotes(trapFrames, undefined, wb), isBudgetErr);
    }
    for (const wb of tightBudgets()) {
      assert.throws(() => notesToMidiFile(trapNotes, 480, 120, undefined, wb), isBudgetErr);
    }
    for (const wb of tightBudgets()) {
      assert.throws(
        () => quantizeAndApplyGroove(trapNotes, 120, GrooveTemplate.straight(120), false, wb),
        isBudgetErr,
      );
    }
    for (const wb of tightBudgets()) {
      assert.throws(() => humanizeNotes(trapNotes, new HumanizeConfig(0n, 10, 10, 10), wb), isBudgetErr);
    }
    for (const wb of tightBudgets()) {
      assert.throws(() => arpeggiate(trapNotes, new ArpConfig(ArpDirection.Up, 1, 120, 1.0, 4), wb), isBudgetErr);
    }
    for (const wb of tightBudgets()) {
      assert.throws(
        () =>
          snapNotesToScale(
            trapNotes,
            ScaleSnapMode.western(0, WesternScale.Major),
            TuningOutputMode.TwelveTetMidi,
            wb,
          ),
        isBudgetErr,
      );
    }
    for (const wb of tightBudgets()) {
      assert.throws(() => thinCurveRdp(trapCurve, 0.1, wb), isBudgetErr);
    }
    for (const wb of tightBudgets()) {
      assert.throws(
        () => interpolateCurve(trapCurve, [0, 1], CurveInterpolation.Linear, wb),
        isBudgetErr,
      );
    }
    for (const wb of [
      WorkBudget.withLimits(5, MAX_ALLOC_BYTES),
      WorkBudget.withLimits(MAX_WORK_BUDGET, 100),
    ]) {
      assert.throws(
        () =>
          interpolateCurve(
            [CurvePoint.new(0, 0), CurvePoint.new(100_000, 1)],
            trapTicks,
            CurveInterpolation.Linear,
            wb,
          ),
        isBudgetErr,
      );
    }
    for (const wb of tightBudgets()) {
      assert.throws(
        () => resampleCurveUniform(trapCurve, 10, CurveInterpolation.Linear, wb),
        isBudgetErr,
      );
    }
  });
});
