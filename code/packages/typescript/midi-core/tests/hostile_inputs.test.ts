import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import * as midiCore from "../src/index.js";
import {
  ArithmeticOverflowError,
  ChannelMessage,
  InvalidDataByteError,
  InvalidHeaderError,
  InvalidParameterError,
  InvalidStatusByteError,
  InvalidTrackHeaderError,
  LimitExceededError,
  MAX_EVENTS,
  MAX_META_BYTES,
  MAX_MIDI_BYTES,
  MAX_SYSEX_BYTES,
  MAX_TEMPO_CHANGES,
  MAX_TRACKS,
  MAX_VLQ_VALUE,
  MetaEvent,
  MidiError,
  MidiEvent,
  MidiEventKind,
  MidiFile,
  MidiTrack,
  MissingStatusByteError,
  MpeConfiguration,
  MpeProcessor,
  MpeZoneConfig,
  MpeZoneKind,
  SmfFormat,
  SmpteFps,
  SysExKind,
  TempoMap,
  TimeDivision,
  TrackLengthMismatchError,
  U64_MAX,
  UnexpectedEofError,
  VlqOverflowError,
  VlqTooLongError,
  bpmToUsPerQuarter,
  copyBoundedUint8Array,
  decodeVlq,
  decodeVlqChecked,
  encodeMeendGlide,
  encodeSmf,
  encodeVlq,
  encodeVlqInto,
  flushSubnormal,
  inspectUint8Array,
  microsToTicksChecked,
  mpeNoteFrequencyHz,
  mpePitchBendCentsX1000,
  parseSmf,
  requireFiniteFloat,
  requireSafeIntInRange,
  requireU64BigInt,
  safeFormatValue,
  safeText,
  samplesToTicksChecked,
  semitonesToPitchBend14,
  ticksToMicrosChecked,
  ticksToSamplesChecked,
  validateMidiFile,
} from "../src/index.js";
import { decodeChannelMessageWithStatus } from "../src/midi.js";
import { decodeVlqSlice } from "../src/vlq.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

function buildSmf(
  format: number,
  tracks: number,
  division: number,
  trackChunks: readonly number[][]
): Uint8Array {
  const out: number[] = [
    0x4d, 0x54, 0x68, 0x64,
    0x00, 0x00, 0x00, 0x06,
    (format >>> 8) & 0xff, format & 0xff,
    (tracks >>> 8) & 0xff, tracks & 0xff,
    (division >>> 8) & 0xff, division & 0xff,
  ];
  for (const chunk of trackChunks) {
    const len = chunk.length >>> 0;
    out.push(
      0x4d, 0x54, 0x72, 0x6b,
      (len >>> 24) & 0xff, (len >>> 16) & 0xff, (len >>> 8) & 0xff, len & 0xff
    );
    for (const b of chunk) {
      out.push(b);
    }
  }
  return new Uint8Array(out);
}

describe("Hostile inputs & VER15 Zero-CVE security hardening", () => {
  it("hostile VLQ rejects empty, truncated, overlong, and overflow (CWE-835/125/190)", () => {
    assert.throws(() => decodeVlq(new Uint8Array(0)), UnexpectedEofError);
    assert.throws(() => decodeVlqChecked(new Uint8Array([0x80])), UnexpectedEofError);
    assert.throws(() => decodeVlqChecked(new Uint8Array([0x81, 0x80, 0x80])), UnexpectedEofError);
    assert.throws(
      () => decodeVlqChecked(new Uint8Array([0x80, 0x80, 0x80, 0x80, 0x00])),
      VlqTooLongError
    );
    assert.throws(() => decodeVlq(new Uint8Array([0xff, 0xff, 0xff, 0xff])), VlqTooLongError);

    assert.throws(
      () => encodeVlq(MAX_VLQ_VALUE + 1),
      (err: unknown) => err instanceof VlqOverflowError && err.value === MAX_VLQ_VALUE + 1
    );
    assert.throws(() => encodeVlq(0xffff_ffff), VlqOverflowError);
    assert.throws(() => encodeVlq(-1), InvalidParameterError);
    assert.throws(() => encodeVlq(1.5), InvalidParameterError);
    assert.throws(() => encodeVlq(1e100), InvalidParameterError);
  });

  it("hostile SMF headers and allocation bombs rejected without allocation (CWE-20/400/125)", () => {
    // Truncated header
    assert.throws(
      () => parseSmf(new Uint8Array([0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0])),
      UnexpectedEofError
    );
    // Bad magic
    assert.throws(
      () => parseSmf(new Uint8Array([0x52, 0x49, 0x46, 0x46, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0])),
      InvalidHeaderError
    );
    // MThd length != 6
    const badLen = buildSmf(0, 1, 480, [[0x00, 0xff, 0x2f, 0x00]]);
    badLen[7] = 7;
    assert.throws(() => parseSmf(badLen), InvalidHeaderError);

    // Unsupported format 3
    assert.throws(() => parseSmf(buildSmf(3, 1, 480, [[0x00, 0xff, 0x2f, 0x00]])), InvalidHeaderError);
    // Format 0 with 2 tracks
    assert.throws(
      () => parseSmf(buildSmf(0, 2, 480, [[0x00, 0xff, 0x2f, 0x00], [0x00, 0xff, 0x2f, 0x00]])),
      InvalidHeaderError
    );
    // Zero tracks
    assert.throws(() => parseSmf(buildSmf(1, 0, 480, [])), InvalidHeaderError);
    // > MAX_TRACKS
    assert.throws(() => parseSmf(buildSmf(1, MAX_TRACKS + 1, 480, [])), LimitExceededError);
    // Zero PPQN (CWE-369)
    assert.throws(() => parseSmf(buildSmf(0, 1, 0, [[0x00, 0xff, 0x2f, 0x00]])), InvalidHeaderError);
    // Invalid SMPTE fps & 0 subframes
    assert.throws(
      () => parseSmf(buildSmf(0, 1, 0x9010, [[0x00, 0xff, 0x2f, 0x00]])),
      InvalidHeaderError
    );
    assert.throws(
      () => parseSmf(buildSmf(0, 1, 0xe800, [[0x00, 0xff, 0x2f, 0x00]])),
      InvalidHeaderError
    );

    // Allocation bomb: MTrk declared length 0xFFFF_FFFF on tiny buffer
    const bomb = new Uint8Array([
      0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0,
      0x4d, 0x54, 0x72, 0x6b, 0xff, 0xff, 0xff, 0xff, 0x00, 0xff, 0x2f, 0x00,
    ]);
    assert.throws(() => parseSmf(bomb), TrackLengthMismatchError);

    // Exceeds MAX_MIDI_BYTES upfront
    const oversized = new Uint8Array(MAX_MIDI_BYTES + 1);
    assert.throws(
      () => parseSmf(oversized),
      (err: unknown) =>
        err instanceof LimitExceededError &&
        err.limit === "MAX_MIDI_BYTES" &&
        err.actual === MAX_MIDI_BYTES + 1
    );
  });

  it("hostile running status, SysEx/Meta bombs, and track boundaries rejected", () => {
    // Missing initial running status
    assert.throws(
      () => parseSmf(buildSmf(0, 1, 480, [[0x00, 0x3c, 0x40, 0x00, 0xff, 0x2f, 0x00]])),
      MissingStatusByteError
    );
    // Running status cleared by Meta event
    assert.throws(
      () =>
        parseSmf(
          buildSmf(0, 1, 480, [
            [0x00, 0x90, 0x3c, 0x40, 0x00, 0xff, 0x03, 0x00, 0x00, 0x3e, 0x40, 0x00, 0xff, 0x2f, 0x00],
          ])
        ),
      MissingStatusByteError
    );
    // Running status cleared by SysEx F0 and F7
    for (const tag of [0xf0, 0xf7]) {
      assert.throws(
        () =>
          parseSmf(
            buildSmf(0, 1, 480, [
              [0x00, 0x90, 0x3c, 0x40, 0x00, tag, 0x01, 0x7f, 0x00, 0x3e, 0x40, 0x00, 0xff, 0x2f, 0x00],
            ])
          ),
        MissingStatusByteError
      );
    }

    // Truncated channel message
    assert.throws(() => parseSmf(buildSmf(0, 1, 480, [[0x00, 0x90, 0x3c]])), UnexpectedEofError);
    // High bit set inside data byte
    assert.throws(
      () => parseSmf(buildSmf(0, 1, 480, [[0x00, 0x90, 0x80, 0x40, 0x00, 0xff, 0x2f, 0x00]])),
      InvalidDataByteError
    );
    // Disallowed realtime byte 0xF8
    assert.throws(
      () => parseSmf(buildSmf(0, 1, 480, [[0x00, 0xf8, 0x00, 0xff, 0x2f, 0x00]])),
      InvalidStatusByteError
    );

    // SysEx bomb: declared length = MAX_SYSEX_BYTES + 1
    const sysexLenVlq = Array.from(encodeVlq(MAX_SYSEX_BYTES + 1));
    assert.throws(
      () =>
        parseSmf(
          buildSmf(0, 1, 480, [[0x00, 0xf0, ...sysexLenVlq, 0x00, 0xff, 0x2f, 0x00]])
        ),
      (err: unknown) => err instanceof LimitExceededError && err.limit === "MAX_SYSEX_BYTES"
    );

    // Meta bomb: declared length = MAX_META_BYTES + 1
    const metaLenVlq = Array.from(encodeVlq(MAX_META_BYTES + 1));
    assert.throws(
      () =>
        parseSmf(
          buildSmf(0, 1, 480, [[0x00, 0xff, 0x01, ...metaLenVlq, 0x00, 0xff, 0x2f, 0x00]])
        ),
      (err: unknown) => err instanceof LimitExceededError && err.limit === "MAX_META_BYTES"
    );

    // Missing EndOfTrack
    assert.throws(
      () => parseSmf(buildSmf(0, 1, 480, [[0x00, 0x90, 0x3c, 0x40]])),
      TrackLengthMismatchError
    );
    // Trailing bytes after EndOfTrack inside MTrk
    assert.throws(
      () => parseSmf(buildSmf(0, 1, 480, [[0x00, 0xff, 0x2f, 0x00, 0x00, 0x90, 0x3c, 0x40]])),
      TrackLengthMismatchError
    );
    // Trailing bytes after final MTrk
    const base = buildSmf(0, 1, 480, [[0x00, 0xff, 0x2f, 0x00]]);
    const trailing = new Uint8Array(base.length + 2);
    trailing.set(base);
    trailing[base.length] = 0x01;
    trailing[base.length + 1] = 0x02;
    assert.throws(() => parseSmf(trailing), InvalidTrackHeaderError);
  });

  it("enforces MAX_EVENTS (500,000) cap on SMF parsing", () => {
    const trk = new Uint8Array(MAX_EVENTS * 4 + 4);
    for (let i = 0; i < MAX_EVENTS; i++) {
      const off = i * 4;
      trk[off] = 0x00;
      trk[off + 1] = 0x90;
      trk[off + 2] = 0x3c;
      trk[off + 3] = 0x40;
    }
    const eotOff = MAX_EVENTS * 4;
    trk[eotOff] = 0x00;
    trk[eotOff + 1] = 0xff;
    trk[eotOff + 2] = 0x2f;
    trk[eotOff + 3] = 0x00;

    const totalLen = 14 + 8 + trk.length;
    const smf = new Uint8Array(totalLen);
    smf.set([0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xe0], 0);
    const tlen = trk.length >>> 0;
    smf.set(
      [
        0x4d, 0x54, 0x72, 0x6b,
        (tlen >>> 24) & 0xff, (tlen >>> 16) & 0xff, (tlen >>> 8) & 0xff, tlen & 0xff,
      ],
      14
    );
    smf.set(trk, 22);

    assert.throws(
      () => parseSmf(smf),
      (err: unknown) => err instanceof LimitExceededError && err.limit === "MAX_EVENTS"
    );
  });

  it("hostile Tempo, MPE, meend, NRPN, and Meta guards", () => {
    assert.throws(() => ticksToSamplesChecked(U64_MAX, 1, 16_777_215, 384_000), ArithmeticOverflowError);
    assert.throws(() => ticksToMicrosChecked(U64_MAX, 1, 16_777_215), ArithmeticOverflowError);
    assert.throws(() => microsToTicksChecked(U64_MAX, 32_767, 1), ArithmeticOverflowError);
    assert.throws(() => samplesToTicksChecked(U64_MAX, 32_767, 1, 1), ArithmeticOverflowError);

    // BigInt bounds
    assert.throws(() => ticksToMicrosChecked(-1n, 480, 500_000), InvalidParameterError);
    assert.throws(() => ticksToMicrosChecked(U64_MAX + 1n, 480, 500_000), InvalidParameterError);
    assert.throws(() => ticksToMicrosChecked(1e100, 480, 500_000), InvalidParameterError);
    assert.throws(() => ticksToMicrosChecked(1.5, 480, 500_000), InvalidParameterError);

    for (const bad of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, 0, -120, -5e-324, 5e-324]) {
      assert.throws(() => bpmToUsPerQuarter(bad), InvalidParameterError);
      assert.throws(() => mpeNoteFrequencyHz(69, 8192, 48, bad), InvalidParameterError);
    }
    for (const bad of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
      assert.throws(() => semitonesToPitchBend14(bad, 48), InvalidParameterError);
      assert.throws(() => encodeMeendGlide(1, bad, 0, 48, 8, 10), InvalidParameterError);
      assert.throws(() => encodeMeendGlide(1, 0, bad, 48, 8, 10), InvalidParameterError);
    }
    // Negative/positive subnormals on signed semitonesOffset flush cleanly to 0 -> 8192
    assert.equal(semitonesToPitchBend14(-5e-324, 48), 8192);
    assert.equal(semitonesToPitchBend14(5e-324, 48), 8192);

    assert.throws(() => semitonesToPitchBend14(0, 0), InvalidParameterError);
    assert.throws(() => mpePitchBendCentsX1000(16_384, 48), InvalidParameterError);
    assert.throws(() => mpePitchBendCentsX1000(8_192, 97), InvalidParameterError);

    // Extreme finite meend endpoints must not overflow (end - start) to NaN/Inf
    const extreme = encodeMeendGlide(1, -Number.MAX_VALUE, Number.MAX_VALUE, 48, 3, 10);
    assert.equal(extreme.length, 3);
    assert.deepEqual(extreme[0].kind, MidiEventKind.channel(ChannelMessage.pitchBend(1, 0)));
    assert.deepEqual(extreme[1].kind, MidiEventKind.channel(ChannelMessage.pitchBend(1, 8192)));
    assert.deepEqual(extreme[2].kind, MidiEventKind.channel(ChannelMessage.pitchBend(1, 16383)));
    assert.throws(() => encodeMeendGlide(1, 0, 2, 48, 0, 10), InvalidParameterError);
    assert.throws(() => encodeMeendGlide(1, 0, 2, 48, MAX_EVENTS + 1, 10), LimitExceededError);

    // Overlapping MPE zones rejected
    const lower = MpeZoneConfig.create(MpeZoneKind.Lower, 8);
    const upper = MpeZoneConfig.create(MpeZoneKind.Upper, 7);
    assert.throws(() => MpeConfiguration.create(lower, upper), InvalidParameterError);

    // NRPN clears active RPN; zone shrink preserves opposite zone custom bend ranges
    const proc = new MpeProcessor();
    for (const [cc, val] of [[101, 0], [100, 6], [6, 15]]) {
      proc.processMessage(ChannelMessage.controlChange(0, cc, val));
    }
    assert.equal(proc.config().lower?.memberChannels, 15);
    for (const [cc, val] of [[99, 1], [98, 20], [6, 0]]) {
      proc.processMessage(ChannelMessage.controlChange(0, cc, val));
    }
    assert.equal(proc.config().lower?.memberChannels, 15);

    const customUpper = MpeZoneConfig.create(MpeZoneKind.Upper, 7).withBendRanges(24, 12);
    const customLower = MpeZoneConfig.create(MpeZoneKind.Lower, 5).withBendRanges(36, 7);
    const dual = new MpeProcessor(MpeConfiguration.create(customLower, customUpper));
    for (const [cc, val] of [[101, 0], [100, 6], [6, 10]]) {
      dual.processMessage(ChannelMessage.controlChange(0, cc, val));
    }
    assert.equal(dual.config().upper?.memberChannels, 4);
    assert.equal(dual.config().upper?.memberPitchBendRangeSemitones, 24);
    assert.equal(dual.config().upper?.masterPitchBendRangeSemitones, 12);

    // Non-monotonic & over-limit TempoMap rejected
    assert.throws(
      () =>
        TempoMap.create(480, [
          { tick: 100n, microsecondsPerQuarter: 500_000 },
          { tick: 50n, microsecondsPerQuarter: 400_000 },
        ]),
      InvalidParameterError
    );
    const tooMany = Array.from({ length: MAX_TEMPO_CHANGES + 1 }, (_, i) => ({
      tick: i,
      microsecondsPerQuarter: 500_000,
    }));
    assert.throws(() => TempoMap.create(480, tooMany), LimitExceededError);

    // TempoMap.fromMidiFile runs file.validate() upfront (rejects missing EOT & SMPTE)
    const badUnvalidatedShape = {
      format: SmfFormat.SingleTrack,
      division: TimeDivision.ticksPerQuarter(480),
      tracks: [
        {
          events: [new MidiEvent(0, MidiEventKind.channel(ChannelMessage.noteOn(0, 60, 100)))],
        },
      ],
    } as unknown as MidiFile;
    assert.throws(() => TempoMap.fromMidiFile(badUnvalidatedShape), TrackLengthMismatchError);

    const smpteFile = new MidiFile(SmfFormat.SingleTrack, TimeDivision.smpte(SmpteFps.Fps24, 24), [
      new MidiTrack([new MidiEvent(0, MidiEventKind.meta(0x2f, new Uint8Array(0)))]),
    ]);
    assert.throws(() => TempoMap.fromMidiFile(smpteFile), InvalidParameterError);

    // MetaEvent invalid lengths & types
    assert.throws(() => MetaEvent.fromRaw(0x80, new Uint8Array(0)), InvalidParameterError);
    assert.throws(() => MetaEvent.fromRaw(0x2f, new Uint8Array([1])), InvalidParameterError);
    assert.throws(() => MetaEvent.fromRaw(0x51, new Uint8Array([0, 0, 0])), InvalidParameterError);
    assert.throws(() => MetaEvent.fromRaw(0x51, new Uint8Array([1, 2])), InvalidParameterError);
    assert.throws(() => MetaEvent.fromRaw(0x58, new Uint8Array([4, 2, 24])), InvalidParameterError);
    assert.throws(() => MetaEvent.fromRaw(0x59, new Uint8Array([0x10, 0x00])), InvalidParameterError);
    assert.throws(() => MetaEvent.fromRaw(0x59, new Uint8Array([0x00, 0x02])), InvalidParameterError);
    assert.throws(() => MetaEvent.fromRaw(0x59, new Uint8Array([0x00])), InvalidParameterError);
  });

  it("VER15: rejects null, undefined, DataView, Float64Array, Symbol, Object.create(null), and fake Uint8Arrays", () => {
    const dv = new DataView(new ArrayBuffer(16));
    const f64 = new Float64Array([1, 2, 3]);
    const bi64 = new BigInt64Array([1n, 2n]);
    const fakeU8 = Object.setPrototypeOf({ length: 16, byteLength: 16 }, Uint8Array.prototype);
    const sym = Symbol("hostile");
    const nullProto = Object.create(null);
    const throwingObj = {
      toString() {
        throw new Error("boom");
      },
    };

    for (const badBuf of [null, undefined, dv, f64, bi64, [1, 2, 3], fakeU8, sym, nullProto, throwingObj]) {
      assert.throws(() => parseSmf(badBuf as Uint8Array), InvalidParameterError);
      assert.throws(() => decodeVlq(badBuf as Uint8Array), InvalidParameterError);
      assert.throws(() => decodeVlqChecked(badBuf as Uint8Array), InvalidParameterError);
      assert.throws(() => MetaEvent.trackName(badBuf as Uint8Array), InvalidParameterError);
      assert.throws(() => MidiEventKind.sysex(SysExKind.F0, badBuf as Uint8Array), InvalidParameterError);
      if (!Array.isArray(badBuf)) {
        assert.throws(() => encodeVlqInto(1, badBuf as Uint8Array), InvalidParameterError);
      }
    }
    assert.throws(() => encodeVlqInto(128, new Uint8Array(1), 0), UnexpectedEofError);
    assert.throws(() => encodeVlqInto(1, new Uint8Array(4), 5), InvalidParameterError);

    // Long string & object truncation in safeFormatValue
    const longStr = "x".repeat(200);
    assert.ok(safeFormatValue(longStr).endsWith("..."));
    assert.ok(safeFormatValue({ toString: () => longStr }).endsWith("..."));

    // Out-of-range BPM (too slow & too fast)
    assert.throws(() => bpmToUsPerQuarter(1), InvalidParameterError);
    assert.throws(() => bpmToUsPerQuarter(1e9), InvalidParameterError);

    // Invalid ChannelMessage / MetaEvent / MidiEvent / MidiTrack / MidiFile / TimeDivision shapes
    assert.throws(() => ChannelMessage.validate(null as unknown as ChannelMessage), InvalidParameterError);
    assert.throws(() => ChannelMessage.validate({ kind: "Bogus" } as unknown as ChannelMessage), InvalidParameterError);
    assert.throws(() => ChannelMessage.encodeInto(ChannelMessage.noteOn(0, 60, 100), {} as unknown as number[]), InvalidParameterError);
    assert.throws(() => MetaEvent.toRaw({ kind: "Bogus" } as unknown as MetaEvent), InvalidParameterError);
    assert.throws(() => MetaEvent.toRaw({ kind: "KeySignature", sharpsFlats: 0, isMinor: "yes" as unknown as boolean }), InvalidParameterError);
    assert.throws(() => MidiEventKind.validate({ kind: "Bogus" } as unknown as MidiEventKind), InvalidParameterError);
    assert.throws(() => MidiEventKind.validate({ kind: "SysEx", sysexKind: "F1" as SysExKind, data: new Uint8Array(0) }), InvalidParameterError);
    assert.throws(() => MidiEventKind.validate({ kind: "Meta", metaType: 0x2f, data: new Uint8Array([1]) }), InvalidParameterError);
    assert.throws(() => new MidiEvent(-1, MidiEventKind.meta(0x2f, new Uint8Array(0))), InvalidParameterError);
    assert.throws(() => new MidiEvent(MAX_VLQ_VALUE + 1, MidiEventKind.meta(0x2f, new Uint8Array(0))), VlqOverflowError);
    assert.throws(() => new MidiTrack("bad" as unknown as MidiEvent[]), InvalidParameterError);
    assert.throws(() => new MidiTrack([null as unknown as MidiEvent]), InvalidParameterError);
    assert.throws(() => new MidiTrack(new Array(MAX_EVENTS + 1)), LimitExceededError);

    assert.throws(() => new MidiFile(SmfFormat.SingleTrack, TimeDivision.ticksPerQuarter(0), []), InvalidHeaderError);
    assert.throws(() => new MidiFile(SmfFormat.SingleTrack, TimeDivision.smpte(99 as never, 24), []), InvalidHeaderError);
    assert.throws(() => new MidiFile(SmfFormat.SingleTrack, TimeDivision.smpte(24, 0), []), InvalidHeaderError);
    assert.throws(() => TimeDivision.fromU16(0), InvalidHeaderError);
    assert.throws(() => TimeDivision.toU16(null as unknown as TimeDivision), InvalidHeaderError);
    assert.throws(() => TimeDivision.toU16({ kind: "Bad" } as unknown as TimeDivision), InvalidHeaderError);
    assert.throws(() => new MidiFile(SmfFormat.SingleTrack, TimeDivision.ticksPerQuarter(480), "bad" as unknown as MidiTrack[]), InvalidHeaderError);
    assert.throws(() => new MidiFile(SmfFormat.SingleTrack, TimeDivision.ticksPerQuarter(480), []), InvalidHeaderError);
    assert.throws(() => new MidiFile(SmfFormat.SingleTrack, TimeDivision.ticksPerQuarter(480), [null as unknown as MidiTrack]), InvalidTrackHeaderError);
    assert.throws(
      () =>
        new MidiFile(SmfFormat.SingleTrack, TimeDivision.ticksPerQuarter(480), [
          new MidiTrack([]),
        ]),
      TrackLengthMismatchError
    );
    assert.throws(
      () =>
        new MidiFile(SmfFormat.SingleTrack, TimeDivision.ticksPerQuarter(480), [
          new MidiTrack([new MidiEvent(0, MidiEventKind.channel(ChannelMessage.noteOn(0, 60, 100)))]),
        ]),
      TrackLengthMismatchError
    );
    assert.throws(
      () =>
        new MidiFile(SmfFormat.SingleTrack, TimeDivision.ticksPerQuarter(480), [
          new MidiTrack([
            new MidiEvent(0, MidiEventKind.meta(0x2f, new Uint8Array(0))),
            new MidiEvent(0, MidiEventKind.meta(0x2f, new Uint8Array(0))),
          ]),
        ]),
      TrackLengthMismatchError
    );
    assert.throws(
      () =>
        new MidiFile(
          SmfFormat.SingleTrack,
          TimeDivision.ticksPerQuarter(480),
          [
            new MidiTrack([new MidiEvent(0, MidiEventKind.meta(0x2f, new Uint8Array(0)))]),
            new MidiTrack([new MidiEvent(0, MidiEventKind.meta(0x2f, new Uint8Array(0)))]),
          ]
        ),
      InvalidHeaderError
    );
    assert.throws(
      () =>
        new MidiFile(
          SmfFormat.MultiTrackSync,
          TimeDivision.ticksPerQuarter(480),
          new Array(MAX_TRACKS + 1)
        ),
      LimitExceededError
    );
    assert.throws(() => encodeSmf(null as unknown as MidiFile), InvalidHeaderError);

    // MPE validation edge cases
    assert.throws(() => MpeZoneConfig.create("Bad" as MpeZoneKind, 5), InvalidParameterError);
    assert.throws(() => MpeConfiguration.create("bad" as unknown as MpeZoneConfig, null), InvalidParameterError);
    assert.throws(() => MpeConfiguration.create(MpeZoneConfig.create(MpeZoneKind.Upper, 5) as unknown as MpeZoneConfig, null), InvalidParameterError);
    assert.throws(() => MpeConfiguration.encodeMcmMessages(null as unknown as MpeZoneConfig), InvalidParameterError);
    assert.throws(() => MpeConfiguration.encodeMcmMessages({ kind: "Bad" } as unknown as MpeZoneConfig), InvalidParameterError);
    assert.throws(() => new MpeProcessor(null as unknown as MpeConfiguration), InvalidParameterError);
    assert.throws(() => encodeMeendGlide(1, 0, 2, 48, 2, -1), InvalidParameterError);
    assert.throws(() => encodeMeendGlide(1, 0, 2, 48, 2, MAX_VLQ_VALUE + 1), VlqOverflowError);

    // TempoMap validation edge cases
    assert.throws(() => TempoMap.create(480, "bad" as unknown as []), InvalidParameterError);
    assert.throws(() => TempoMap.create(480, [null as unknown as { tick: number; microsecondsPerQuarter: number }]), InvalidParameterError);
    assert.throws(() => TempoMap.fromMidiFile(null as unknown as MidiFile), InvalidHeaderError);

    for (const hostile of [sym, nullProto, throwingObj, null, undefined]) {
      assert.throws(() => encodeVlq(hostile as number), InvalidParameterError);
      assert.throws(() => bpmToUsPerQuarter(hostile as number), InvalidParameterError);
      assert.throws(() => mpePitchBendCentsX1000(hostile as number, 48), InvalidParameterError);
      assert.throws(() => ticksToMicrosChecked(hostile as bigint, 480, 500_000), InvalidParameterError);
      assert.equal(typeof safeFormatValue(hostile), "string");
    }

    // Defensive copying protects stored MidiEvent & MetaEvent state from caller mutation
    const callerPayload = new Uint8Array([0x11, 0x22, 0x33]);
    const sysexEv = new MidiEvent(0, MidiEventKind.sysex(SysExKind.F0, callerPayload));
    callerPayload[0] = 0xff;
    assert.equal(sysexEv.kind.kind === "SysEx" ? sysexEv.kind.data[0] : -1, 0x11);

    // Transactional atomicity: failing encodeVlqInto does not mutate output buffer
    const outArr: number[] = [0xaa];
    assert.throws(() => encodeVlqInto(MAX_VLQ_VALUE + 1, outArr), VlqOverflowError);
    assert.deepEqual(outArr, [0xaa]);

    // Transactional atomicity: failing MpeProcessor.processMessage does not mutate state
    const proc = new MpeProcessor();
    assert.throws(
      () => proc.processMessage({ kind: "NoteOn", channel: 16, note: 60, velocity: 100 }),
      InvalidParameterError
    );
    assert.equal(proc.activeChannels().length, 0);

    // CWE-1321 prototype pollution resistance
    const pollutedMsg = JSON.parse(
      '{"kind":"NoteOn","channel":0,"note":60,"velocity":100,"__proto__":{"pollutedMidi":true}}'
    );
    proc.processMessage(pollutedMsg);
    assert.equal(({} as { pollutedMidi?: boolean }).pollutedMidi, undefined);
    assert.equal(proc.channelState(0).note, 60);
  });

  it("verifies required_capabilities.json and static src hygiene (zero Node APIs, zero RegExp)", () => {
    const capPath = path.resolve(__dirname, "../../required_capabilities.json");
    const capJson = JSON.parse(fs.readFileSync(capPath, "utf-8"));
    assert.equal(capJson.package, "typescript/midi-core");
    assert.deepEqual(capJson.capabilities, []);

    const srcDir = path.resolve(__dirname, "../../src");
    const files = fs.readdirSync(srcDir).filter((f) => f.endsWith(".ts"));
    assert.ok(files.length >= 6);
    for (const f of files) {
      const code = fs.readFileSync(path.join(srcDir, f), "utf-8");
      assert.ok(!code.includes('from "node:'), `${f} must not import node:*`);
      assert.ok(!code.includes("eval("), `${f} must not call eval`);
      assert.ok(!code.includes("Function("), `${f} must not call Function`);
      assert.ok(!code.includes("RegExp"), `${f} must not use RegExp`);
    }
    assert.ok(MidiError.prototype instanceof Error);
  });

  it("Round-2 Zero-CVE: runtime encapsulation (#private, Object.freeze, defensive copies)", () => {
    const zone = MpeZoneConfig.create(MpeZoneKind.Lower, 7);
    const cfg = MpeConfiguration.create(zone, null);
    const proc = new MpeProcessor(cfg);
    const ev = new MidiEvent(0, MidiEventKind.meta(0x2f, new Uint8Array(0)));
    const track = new MidiTrack([ev]);
    const file = new MidiFile(SmfFormat.SingleTrack, TimeDivision.ticksPerQuarter(480), [track]);
    const map = TempoMap.create(480, [{ tick: 0n, microsecondsPerQuarter: 500_000 }]);

    for (const obj of [zone, cfg, proc, ev, track, file, map]) {
      assert.equal(Object.isFrozen(obj), true);
    }
    assert.equal(Object.isFrozen(new MidiError("INVALID_PARAMETER", "msg")), true);

    // #private slots are invisible to reflection & prototype inspection
    assert.deepEqual(Object.getOwnPropertyNames(proc), []);
    assert.equal("applyRpnDataMsb" in proc, false);
    assert.equal("integratedTickUsNum" in map, false);
    assert.deepEqual(Object.getOwnPropertyNames(map), ["ticksPerQuarter"]);

    // Defensive copies on getters
    const chCopy = map.changes() as unknown[];
    chCopy.push({ tick: 999n, microsecondsPerQuarter: 100_000 });
    assert.equal(map.changes().length, 1);

    proc.processMessage(ChannelMessage.noteOn(1, 60, 100));
    const activeCopy = proc.activeChannels();
    activeCopy.pop();
    assert.equal(proc.activeChannels().length, 1);
  });

  it("Round-2 Zero-CVE: CWE-1321 Object.prototype pollution blocked on all object readers", () => {
    const pollutedKeys = [
      "kind",
      "ppqn",
      "fps",
      "ticksPerFrame",
      "channel",
      "note",
      "velocity",
      "microsecondsPerQuarter",
      "memberChannels",
      "memberPitchBendRangeSemitones",
      "masterPitchBendRangeSemitones",
      "lower",
      "upper",
      "tick",
      "format",
      "division",
      "tracks",
      "events",
      "deltaTicks",
      "validate",
    ] as const;

    const proto = Object.prototype as Record<string, unknown>;
    try {
      proto.kind = "TicksPerQuarter";
      proto.ppqn = 480;
      assert.throws(() => TimeDivision.toU16({} as unknown as TimeDivision), InvalidHeaderError);

      proto.kind = "NoteOn";
      proto.channel = 0;
      proto.note = 60;
      proto.velocity = 100;
      assert.throws(() => ChannelMessage.validate({} as unknown as ChannelMessage), InvalidParameterError);

      proto.kind = "SetTempo";
      proto.microsecondsPerQuarter = 500_000;
      assert.throws(() => MetaEvent.toRaw({} as unknown as MetaEvent), InvalidParameterError);

      proto.kind = "Channel";
      assert.throws(() => MidiEventKind.validate({} as unknown as MidiEventKind), InvalidParameterError);

      proto.kind = "Lower";
      proto.memberChannels = 5;
      proto.memberPitchBendRangeSemitones = 48;
      proto.masterPitchBendRangeSemitones = 2;
      assert.throws(
        () => MpeConfiguration.encodeMcmMessages({} as unknown as MpeZoneConfig),
        InvalidParameterError
      );
      assert.throws(
        () => MpeConfiguration.create({} as unknown as MpeZoneConfig, null),
        InvalidParameterError
      );

      proto.lower = MpeZoneConfig.create(MpeZoneKind.Lower, 5);
      const procFromEmpty = new MpeProcessor({} as unknown as MpeConfiguration);
      assert.equal(procFromEmpty.config().lower, null);

      proto.tick = 0;
      proto.microsecondsPerQuarter = 500_000;
      assert.throws(() => TempoMap.create(480, [{} as never]), InvalidParameterError);

      proto.format = SmfFormat.SingleTrack;
      proto.division = TimeDivision.ticksPerQuarter(480);
      proto.tracks = [new MidiTrack([new MidiEvent(0, MidiEventKind.meta(0x2f, new Uint8Array(0)))])];
      proto.validate = () => {};
      assert.throws(() => validateMidiFile({}), InvalidHeaderError);
      assert.throws(() => TempoMap.fromMidiFile({} as unknown as MidiFile), InvalidHeaderError);
    } finally {
      for (const k of pollutedKeys) {
        delete proto[k];
      }
    }
  });

  it("Round-2 Zero-CVE: safeText, error constructor sanitization, NaN bounds, flushSubnormal, spoofed Uint8Array, explicit exports", () => {
    const sym = Symbol("hostile");
    const nullProto = Object.create(null);
    const spoofedArr = Object.setPrototypeOf([1, 2, 3], Uint8Array.prototype);

    assert.equal(safeText("ok"), "ok");
    assert.equal(typeof safeText(sym), "string");
    assert.equal(typeof safeText(nullProto), "string");

    // Error constructors never throw raw TypeError on hostile inputs
    const errCases: MidiError[] = [
      new InvalidStatusByteError(null as unknown as number, null as unknown as number),
      new InvalidDataByteError(null as unknown as number, null as unknown as number),
      new InvalidStatusByteError(sym as unknown as number, nullProto as unknown as number),
      new InvalidDataByteError(sym as unknown as number, nullProto as unknown as number),
      new InvalidHeaderError(sym as unknown as string),
      new InvalidTrackHeaderError(sym as unknown as number, nullProto as unknown as string),
      new UnexpectedEofError(null as unknown as string),
      new MissingStatusByteError(null as unknown as number, sym as unknown as number),
      new LimitExceededError(sym as unknown as string, null as unknown as number, undefined as unknown as number),
      new InvalidParameterError(sym as unknown as string, nullProto as unknown as string),
      new ArithmeticOverflowError(null as unknown as string),
      new TrackLengthMismatchError(sym as unknown as number, null as unknown as string),
    ];
    for (const e of errCases) {
      assert.ok(e instanceof MidiError);
      assert.equal(typeof e.message, "string");
      assert.equal(Object.isFrozen(e), true);
    }

    // Spoofed Array -> Uint8Array.prototype rejected
    for (const bad of [spoofedArr, sym, nullProto]) {
      assert.throws(() => parseSmf(bad as unknown as Uint8Array), InvalidParameterError);
      assert.throws(() => decodeVlq(bad as unknown as Uint8Array), InvalidParameterError);
      assert.throws(() => inspectUint8Array(sym as unknown as string, bad), InvalidParameterError);
      assert.throws(
        () => copyBoundedUint8Array(nullProto as unknown as string, bad, sym as unknown as string, 16),
        InvalidParameterError
      );
    }

    // requireSafeIntInRange rejects NaN / non-integer / inverted bounds
    assert.throws(() => requireSafeIntInRange("x", 5, Number.NaN, Number.NaN), InvalidParameterError);
    assert.throws(() => requireSafeIntInRange("x", 5, 10, 5), InvalidParameterError);
    assert.throws(() => requireSafeIntInRange("x", 5, 0, Number.POSITIVE_INFINITY), InvalidParameterError);
    assert.throws(() => requireSafeIntInRange(sym as unknown as string, "bad", 0, 10), InvalidParameterError);
    assert.throws(() => requireFiniteFloat(nullProto as unknown as string, Number.NaN), InvalidParameterError);
    assert.throws(() => requireU64BigInt(sym as unknown as string, -1), InvalidParameterError);

    // flushSubnormal rejects non-numbers, NaN, ±Infinity
    for (const bad of ["bad", Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, null, sym]) {
      assert.throws(() => flushSubnormal(bad as unknown as number), InvalidParameterError);
    }
    assert.equal(flushSubnormal(-5e-324), 0);
    assert.equal(flushSubnormal(1.5), 1.5);

    // Explicit exports omit internal helpers, and internal helpers still validate args
    assert.equal("decodeVlqSlice" in midiCore, false);
    assert.equal("decodeChannelMessageWithStatus" in midiCore, false);
    assert.equal("readOwn" in midiCore, false);
    assert.equal("validateEventKindInPlace" in midiCore, false);

    assert.throws(() => decodeVlqSlice(null as unknown as Uint8Array, 0, 4), InvalidParameterError);
    assert.throws(() => decodeVlqSlice(new Uint8Array(4), 3, 1), InvalidParameterError);
    assert.throws(() => decodeVlqSlice(new Uint8Array(4), Number.NaN, 4), InvalidParameterError);
    assert.throws(
      () => decodeChannelMessageWithStatus(0x90, null as unknown as Uint8Array, 0, 4, 0),
      InvalidParameterError
    );
    assert.throws(
      () => decodeChannelMessageWithStatus(0xf8, new Uint8Array([0x00, 0x00]), 0, 2, 0),
      InvalidStatusByteError
    );
  });

  it("Round-2 Zero-CVE: validateMidiFile & encodeSmf defend against TOCTOU and shadowed .length getters", () => {
    const sysexPayload = new Uint8Array([0x7e, 0x7f, 0x06, 0x01]);
    let lengthReads = 0;
    Object.defineProperty(sysexPayload, "length", {
      configurable: true,
      get() {
        lengthReads += 1;
        if (lengthReads > 1) {
          throw new TypeError("TOCTOU shadowed length getter!");
        }
        return 4;
      },
    });

    const candidate = {
      format: SmfFormat.SingleTrack,
      division: TimeDivision.ticksPerQuarter(480),
      tracks: [
        {
          events: [
            { deltaTicks: 0, kind: { kind: "SysEx", sysexKind: SysExKind.F0, data: sysexPayload } },
            { deltaTicks: 0, kind: { kind: "Meta", metaType: 0x2f, data: new Uint8Array(0) } },
          ],
        },
      ],
    };

    const validated = validateMidiFile(candidate);
    assert.ok(validated instanceof MidiFile);
    assert.notEqual(validated, candidate);
    assert.equal(Object.isFrozen(validated), true);
    assert.equal(lengthReads, 0);

    // Mutating caller's original payload after validateMidiFile does not affect validated
    sysexPayload[0] = 0x00;
    const encoded = encodeSmf(candidate as unknown as MidiFile);
    const reparsed = parseSmf(encoded);
    assert.equal(
      reparsed.tracks[0].events[0].kind.kind === "SysEx"
        ? reparsed.tracks[0].events[0].kind.data[0]
        : -1,
      0x00
    );
    assert.equal(
      validated.tracks[0].events[0].kind.kind === "SysEx"
        ? validated.tracks[0].events[0].kind.data[0]
        : -1,
      0x7e
    );

    // Lying .length getter on EndOfTrack Meta(0x2F, [1]) returning 0 is still caught via internal [[ByteLength]]
    const badEot = new Uint8Array([0x01]);
    Object.defineProperty(badEot, "length", { get: () => 0 });
    const badCandidate = {
      format: SmfFormat.SingleTrack,
      division: TimeDivision.ticksPerQuarter(480),
      tracks: [{ events: [{ deltaTicks: 0, kind: { kind: "Meta", metaType: 0x2f, data: badEot } }] }],
    };
    assert.throws(() => validateMidiFile(badCandidate), InvalidParameterError);
    assert.throws(() => encodeSmf(badCandidate as unknown as MidiFile), InvalidParameterError);
  });
});
