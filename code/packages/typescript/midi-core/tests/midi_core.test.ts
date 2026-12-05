import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  ArithmeticOverflowError,
  ChannelMessage,
  DEFAULT_MPE_BEND_RANGE_SEMITONES,
  DEFAULT_TEMPO_US_PER_QUARTER,
  InvalidParameterError,
  MAX_VLQ_BYTES,
  MAX_VLQ_VALUE,
  MetaEvent,
  MidiEvent,
  MidiEventKind,
  MidiFile,
  MidiTrack,
  MpeConfiguration,
  MpeProcessor,
  MpeZoneConfig,
  MpeZoneKind,
  PITCH_BEND_CENTER,
  PITCH_BEND_MAX,
  SmfFormat,
  SmpteFps,
  SysExKind,
  TempoMap,
  TimeDivision,
  UnexpectedEofError,
  VlqOverflowError,
  VlqTooLongError,
  bpmToUsPerQuarter,
  decodeVlq,
  decodeVlqChecked,
  encodeMeendGlide,
  encodeSmf,
  encodeVlq,
  encodeVlqInto,
  microsToTicksChecked,
  mpeNoteFrequencyHz,
  mpePitchBendCentsX1000,
  mpePitchBendMillicents,
  mpePitchBendSemitones,
  parseSmf,
  samplesToTicksChecked,
  semitonesToPitchBend14,
  smfFormatFromU16,
  ticksToMicrosChecked,
  ticksToMicrosCount,
  ticksToSampleCount,
  ticksToSamplesChecked,
  validateBendRange,
  validateChannel,
  validateData7,
  validatePitchBend14,
  validatePpqn,
  validateSampleRate,
  validateTempoUs,
} from "../src/index.js";

describe("DAW03 midi-core unit & warrant example tests", () => {
  it("VLQ codec matches all midi-core.warrant examples and encodeVlqInto targets", () => {
    assert.equal(MAX_VLQ_BYTES, 4);
    assert.equal(MAX_VLQ_VALUE, 0x0fff_ffff);

    assert.throws(() => decodeVlqChecked(new Uint8Array(0)), UnexpectedEofError);
    assert.deepEqual(decodeVlqChecked(new Uint8Array([0x00])), { value: 0, consumed: 1 });
    assert.deepEqual(decodeVlqChecked(new Uint8Array([0x7f])), { value: 127, consumed: 1 });
    assert.deepEqual(decodeVlqChecked(new Uint8Array([0x81, 0x00])), { value: 128, consumed: 2 });
    assert.deepEqual(decodeVlqChecked(new Uint8Array([0xff, 0xff, 0xff, 0x7f])), {
      value: 268_435_455,
      consumed: 4,
    });
    assert.throws(
      () => decodeVlqChecked(new Uint8Array([0x81, 0x80, 0x80, 0x80, 0x00])),
      VlqTooLongError
    );
    assert.throws(() => decodeVlqChecked(new Uint8Array([0x81])), UnexpectedEofError);
    assert.deepEqual(decodeVlq(new Uint8Array([0x81, 0x80, 0x01]), 0), [16_385, 3]);
    assert.deepEqual(decodeVlq(new Uint8Array([0xaa, 0x81, 0x00]), 1), [128, 2]);

    assert.deepEqual(encodeVlq(0), new Uint8Array([0x00]));
    assert.deepEqual(encodeVlq(127), new Uint8Array([0x7f]));
    assert.deepEqual(encodeVlq(128), new Uint8Array([0x81, 0x00]));
    assert.deepEqual(encodeVlq(268_435_455), new Uint8Array([0xff, 0xff, 0xff, 0x7f]));
    assert.throws(() => encodeVlq(268_435_456), VlqOverflowError);

    const vec: number[] = [0x99];
    assert.equal(encodeVlqInto(16_384, vec), 3);
    assert.deepEqual(vec, [0x99, 0x81, 0x80, 0x00]);

    const u8Out = new Uint8Array(6);
    assert.equal(encodeVlqInto(128, u8Out, 2), 2);
    assert.deepEqual(u8Out, new Uint8Array([0, 0, 0x81, 0x00, 0, 0]));
  });

  it("ChannelMessage, MetaEvent, and MidiEvent validation and roundtrip", () => {
    assert.equal(validateChannel(0), 0);
    assert.equal(validateChannel(15), 15);
    assert.equal(validateData7("note", 127), 127);
    assert.equal(validatePitchBend14(PITCH_BEND_CENTER), 8192);

    const msgs: ChannelMessage[] = [
      ChannelMessage.noteOff(0, 60, 64),
      ChannelMessage.noteOn(1, 64, 0),
      ChannelMessage.polyAftertouch(2, 67, 55),
      ChannelMessage.controlChange(3, 74, 100),
      ChannelMessage.programChange(4, 12),
      ChannelMessage.channelPressure(5, 88),
      ChannelMessage.pitchBend(6, PITCH_BEND_MAX),
    ];
    const expectedStatuses = [0x80, 0x91, 0xa2, 0xb3, 0xc4, 0xd5, 0xe6];
    for (let i = 0; i < msgs.length; i++) {
      assert.equal(ChannelMessage.statusByte(msgs[i]), expectedStatuses[i]);
      assert.equal(ChannelMessage.channel(msgs[i]), i);
      const buf: number[] = [];
      ChannelMessage.encodeInto(msgs[i], buf);
      assert.equal(buf[0], expectedStatuses[i]);
    }

    const metaCases: MetaEvent[] = [
      MetaEvent.endOfTrack(),
      MetaEvent.setTempo(500_000),
      MetaEvent.timeSignature(4, 2, 24, 8),
      MetaEvent.keySignature(-3, true),
      MetaEvent.keySignature(4, false),
      MetaEvent.trackName(new Uint8Array([0x54, 0x72, 0x6b])),
      MetaEvent.other(0x01, new Uint8Array([0x41, 0x42])),
    ];
    for (const m of metaCases) {
      const raw = MetaEvent.toRaw(m);
      const back = MetaEvent.fromRaw(raw.metaType, raw.data);
      assert.deepEqual(back, m);
    }

    const ev = MidiEvent.create(120, MidiEventKind.sysex(SysExKind.F0, new Uint8Array([0x7e, 0x7f])));
    ev.validate();
    assert.equal(MidiEventKind.asMeta(ev.kind), null);
  });

  it("MPE pitch-bend math, configuration, meend glide, and processor", () => {
    assert.equal(DEFAULT_MPE_BEND_RANGE_SEMITONES, 48);
    assert.equal(validateBendRange(96), 96);

    assert.equal(mpePitchBendCentsX1000(8192, 48), 0);
    assert.equal(mpePitchBendCentsX1000(0, 48), -4_800_000);
    assert.equal(mpePitchBendCentsX1000(16_383, 48), 4_799_414);
    assert.deepEqual(mpePitchBendMillicents(16_383, 48), { centsX1000: 4_799_414 });
    assert.equal(mpePitchBendSemitones(8192, 48), 0);
    assert.equal(mpePitchBendSemitones(0, 48), -48);

    const a4 = mpeNoteFrequencyHz(69, PITCH_BEND_CENTER, 48, 440);
    assert.ok(Math.abs(a4 - 440) < 1e-12);
    const a5 = mpeNoteFrequencyHz(69, PITCH_BEND_CENTER + 4096, 24, 440);
    assert.ok(Math.abs(a5 - 880) < 1e-9);

    assert.equal(semitonesToPitchBend14(0, 48), PITCH_BEND_CENTER);
    assert.equal(semitonesToPitchBend14(48, 48), PITCH_BEND_MAX);
    assert.equal(semitonesToPitchBend14(-48, 48), 0);

    const singleStepGlide = encodeMeendGlide(1, 0, 2, 48, 1, 10);
    assert.equal(singleStepGlide.length, 1);
    assert.equal(singleStepGlide[0].deltaTicks, 0);

    const glide = encodeMeendGlide(2, 0, 12, 48, 5, 24);
    assert.equal(glide.length, 5);
    assert.equal(glide[0].deltaTicks, 0);
    assert.equal(glide[1].deltaTicks, 24);

    const lower = MpeZoneConfig.create(MpeZoneKind.Lower, 7).withBendRanges(48, 2);
    const upper = MpeZoneConfig.create(MpeZoneKind.Upper, 7).withBendRanges(24, 12);
    assert.equal(lower.masterChannel(), 0);
    assert.equal(upper.masterChannel(), 15);
    assert.equal(lower.containsMember(1), true);
    assert.equal(lower.containsMember(8), false);
    assert.equal(upper.containsMember(8), true);
    assert.equal(upper.containsMember(7), false);

    const cfg = MpeConfiguration.create(lower, upper);
    assert.equal(cfg.bendRangeForChannel(0), 2);
    assert.equal(cfg.bendRangeForChannel(3), 48);
    assert.equal(cfg.bendRangeForChannel(10), 24);
    assert.equal(cfg.bendRangeForChannel(15), 12);

    const zeroLower = MpeZoneConfig.create(MpeZoneKind.Lower, 0);
    const filtered = MpeConfiguration.create(zeroLower, null);
    assert.equal(filtered.lower, null);
    assert.equal(filtered.bendRangeForChannel(1), 2);

    const mcm = MpeConfiguration.encodeMcmMessages(lower);
    assert.equal(mcm.length, 3);

    const proc = new MpeProcessor(MpeConfiguration.defaultLower15());
    assert.equal(proc.config().lower?.memberChannels, 15);
    proc.processMessage(ChannelMessage.noteOn(1, 60, 100));
    proc.processMessage(ChannelMessage.controlChange(1, 74, 99));
    proc.processMessage(ChannelMessage.channelPressure(1, 50));
    proc.processMessage(ChannelMessage.pitchBend(1, 12_000));
    proc.processMessage(ChannelMessage.polyAftertouch(1, 60, 30));
    proc.processMessage(ChannelMessage.programChange(1, 5));
    assert.equal(proc.activeChannels().length, 1);
    const st1 = proc.channelState(1);
    assert.equal(st1.active, true);
    assert.equal(st1.note, 60);
    assert.equal(st1.slideCc74, 99);
    assert.equal(st1.pressure, 50);
    assert.equal(st1.pitchBend14, 12_000);

    // RPN 0x0000 sets bend sensitivity on member & master
    proc.processMessage(ChannelMessage.controlChange(1, 101, 0));
    proc.processMessage(ChannelMessage.controlChange(1, 100, 0));
    proc.processMessage(ChannelMessage.controlChange(1, 6, 24));
    assert.equal(proc.config().bendRangeForChannel(1), 24);
    proc.processMessage(ChannelMessage.controlChange(0, 101, 0));
    proc.processMessage(ChannelMessage.controlChange(0, 100, 0));
    proc.processMessage(ChannelMessage.controlChange(0, 6, 12));
    assert.equal(proc.config().bendRangeForChannel(0), 12);

    // Upper zone RPN 0x0006 shrinking lower zone & RPN 0x0000 on Upper master & member
    const dualProc = new MpeProcessor(
      MpeConfiguration.create(
        MpeZoneConfig.create(MpeZoneKind.Lower, 10),
        MpeZoneConfig.create(MpeZoneKind.Upper, 2)
      )
    );
    dualProc.processMessage(ChannelMessage.controlChange(15, 101, 0));
    dualProc.processMessage(ChannelMessage.controlChange(15, 100, 6));
    dualProc.processMessage(ChannelMessage.controlChange(15, 6, 8));
    assert.equal(dualProc.config().upper?.memberChannels, 8);
    assert.equal(dualProc.config().lower?.memberChannels, 6);
    dualProc.processMessage(ChannelMessage.controlChange(15, 101, 0));
    dualProc.processMessage(ChannelMessage.controlChange(15, 100, 0));
    dualProc.processMessage(ChannelMessage.controlChange(15, 6, 6));
    dualProc.processMessage(ChannelMessage.controlChange(14, 101, 0));
    dualProc.processMessage(ChannelMessage.controlChange(14, 100, 0));
    dualProc.processMessage(ChannelMessage.controlChange(14, 6, 36));
    assert.equal(dualProc.config().bendRangeForChannel(15), 6);
    assert.equal(dualProc.config().bendRangeForChannel(14), 36);
    assert.equal(lower.containsMember(-1), false);
    assert.equal(lower.containsMember(16), false);

    // NoteOn velocity 0 and All Notes Off (CC 123) clear active
    proc.processMessage(ChannelMessage.noteOn(1, 60, 0));
    assert.equal(proc.channelState(1).active, false);
    proc.processMessage(ChannelMessage.noteOn(2, 62, 80));
    proc.processMessage(ChannelMessage.controlChange(2, 123, 0));
    assert.equal(proc.channelState(2).active, false);
    proc.processMessage(ChannelMessage.noteOff(2, 62, 0));
    assert.equal(proc.channelState(2).velocity, 0);
  });

  it("SMF Type 0/1/2 encode & parse, running status, and SMPTE division", () => {
    assert.equal(smfFormatFromU16(0), SmfFormat.SingleTrack);
    assert.equal(smfFormatFromU16(1), SmfFormat.MultiTrackSync);
    assert.equal(smfFormatFromU16(2), SmfFormat.MultiTrackAsync);

    for (const fps of [SmpteFps.Fps24, SmpteFps.Fps25, SmpteFps.Fps29Drop, SmpteFps.Fps30]) {
      const div = TimeDivision.smpte(fps, 40);
      const word = TimeDivision.toU16(div);
      assert.deepEqual(TimeDivision.fromU16(word), div);
    }

    // Running status byte stream (two NoteOn messages sharing 0x90)
    const rawRunning = new Uint8Array([
      0x4d, 0x54, 0x68, 0x64, 0x00, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00, 0x01, 0x01, 0xe0,
      0x4d, 0x54, 0x72, 0x6b, 0x00, 0x00, 0x00, 0x0b,
      0x00, 0x90, 0x3c, 0x40,
      0x10, 0x3e, 0x50,
      0x00, 0xff, 0x2f, 0x00,
    ]);
    const parsedRunning = parseSmf(rawRunning);
    assert.equal(parsedRunning.tracks[0].events.length, 3);
    assert.deepEqual(
      parsedRunning.tracks[0].events[1].kind,
      MidiEventKind.channel(ChannelMessage.noteOn(0, 0x3e, 0x50))
    );

    const track0 = new MidiTrack([
      new MidiEvent(0, MidiEventKind.meta(0x51, new Uint8Array([0x07, 0xa1, 0x20]))),
      new MidiEvent(0, MidiEventKind.channel(ChannelMessage.noteOn(0, 60, 100))),
      new MidiEvent(480, MidiEventKind.channel(ChannelMessage.noteOff(0, 60, 0))),
      new MidiEvent(0, MidiEventKind.meta(0x2f, new Uint8Array(0))),
    ]);
    const track1 = new MidiTrack([
      new MidiEvent(0, MidiEventKind.sysex(SysExKind.F7, new Uint8Array([0x01, 0x02]))),
      new MidiEvent(960, MidiEventKind.meta(0x51, new Uint8Array([0x03, 0xd0, 0x90]))), // 250,000 us = 240 BPM
      new MidiEvent(0, MidiEventKind.meta(0x2f, new Uint8Array(0))),
    ]);
    const file = MidiFile.create(SmfFormat.MultiTrackSync, TimeDivision.ticksPerQuarter(480), [
      track0,
      track1,
    ]);
    const encoded = encodeSmf(file);
    const reparsed = parseSmf(encoded);
    assert.equal(reparsed.format, SmfFormat.MultiTrackSync);
    assert.equal(reparsed.tracks.length, 2);

    const map = TempoMap.fromMidiFile(reparsed);
    assert.equal(map.ticksPerQuarter, 480);
    assert.equal(map.changes().length, 2);
    // First 960 ticks at 500,000 us/q = 1,000,000 us; next 480 ticks at 250,000 us/q = 250,000 us
    assert.equal(map.tickToMicros(1440n), 1_250_000n);
    assert.equal(map.tickToSamples(1440n, 48_000), 60_000n);
    assert.equal(map.microsToTick(1_250_000n), 1440n);
    assert.equal(map.samplesToTick(60_000n, 48_000), 1440n);
  });

  it("Tempo helpers match midi-core.warrant examples and exact BigInt boundaries", () => {
    assert.equal(validatePpqn(480), 480);
    assert.equal(validateTempoUs(DEFAULT_TEMPO_US_PER_QUARTER), 500_000);
    assert.equal(validateSampleRate(48_000), 48_000);
    assert.equal(bpmToUsPerQuarter(120), 500_000);

    assert.equal(ticksToSamplesChecked(480n, 480, 500_000, 48_000), 24_000n);
    assert.deepEqual(ticksToSampleCount(480, 480, 500_000, 48_000), { samples: 24_000n });
    assert.equal(ticksToMicrosChecked(480n, 480, 500_000), 500_000n);
    assert.deepEqual(ticksToMicrosCount(480, 480, 500_000), { micros: 500_000n });

    assert.equal(microsToTicksChecked(500_000n, 480, 500_000), 480n);
    assert.equal(samplesToTicksChecked(24_000n, 480, 500_000, 48_000), 480n);

    // Warrant overflow example
    assert.throws(
      () => ticksToSamplesChecked(18_446_744_073_709_551_615n, 1, 16_777_215, 384_000),
      ArithmeticOverflowError
    );
    assert.throws(() => ticksToSamplesChecked(480, 0, 500_000, 48_000), InvalidParameterError);
    assert.throws(() => ticksToSamplesChecked(480, 480, 0, 48_000), InvalidParameterError);
    assert.throws(() => ticksToSamplesChecked(480, 480, 500_000, 0), InvalidParameterError);
    assert.throws(() => ticksToMicrosChecked(480, 0, 500_000), InvalidParameterError);

    // Empty TempoMap defaults to tick 0 @ 500,000 us/quarter
    const defaultMap = TempoMap.create(480, []);
    assert.deepEqual(defaultMap.changes(), [{ tick: 0n, microsecondsPerQuarter: 500_000 }]);
    // Coalescing & late first change inserts tick 0 default
    const coalesced = TempoMap.create(480, [
      { tick: 480, microsecondsPerQuarter: 400_000 },
      { tick: 480, microsecondsPerQuarter: 300_000 },
    ]);
    assert.deepEqual(coalesced.changes(), [
      { tick: 0n, microsecondsPerQuarter: 500_000 },
      { tick: 480n, microsecondsPerQuarter: 300_000 },
    ]);
    assert.equal(coalesced.tickToMicros(0), 0n);
  });
});
