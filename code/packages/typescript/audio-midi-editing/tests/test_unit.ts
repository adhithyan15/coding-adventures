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
  DEFAULT_MPE_BEND_RANGE_SEMITONES,
  DEFAULT_SA_HZ,
  FrameTranscriptionConfig,
  GridDivision,
  GrooveStep,
  GrooveTemplate,
  HumanizeConfig,
  MAX_TICK,
  MidiEvent,
  MidiFile,
  MidiTrack,
  MpeConfiguration,
  MpeProcessor,
  MpeZoneConfig,
  MpeZoneKind,
  PITCH_BEND_CENTER,
  PITCH_BEND_MAX,
  PianoRollNote,
  RagaDirection,
  RagaId,
  ScaleSnapMode,
  SmfFormat,
  SplitMix64,
  Thaat,
  TimeDivision,
  TranscriptionResult,
  TuningOutputMode,
  TupletRatio,
  WesternScale,
  WorkBudget,
  arpeggiate,
  bpmToUsPerQuarter,
  decodeVlq,
  detectOnsets,
  encodeSmf,
  encodeVlq,
  frequencyToNote,
  generateChord,
  gridTicksChecked,
  hpsPitch,
  humanizeNotes,
  interpolateCurve,
  melakartaShrutiIndices,
  midiTrackToNotes,
  mpePitchBendCentsX1000,
  mpePitchBendSemitones,
  notesToMidiFile,
  parseSmf,
  quantizeAndApplyGroove,
  quantizeTickSwungChecked,
  resampleCurveUniform,
  rmsEnergy,
  scaleSnap,
  semitonesToPitchBend14,
  shrutiCents,
  snapNotesToScale,
  thinCurveRdp,
  transcribeAudioToNotes,
  transcribeFramesToNotes,
  validateSaHz,
  yinPitch,
} from "../src/index.js";

function synthSine(freqHz: number, sr: number, durationSec: number, amp = 0.6): Float64Array {
  const n = Math.floor(sr * durationSec);
  const out = new Float64Array(n);
  const twoPiF = 2.0 * Math.PI * freqHz;
  for (let i = 0; i < n; i++) {
    out[i] = amp * Math.sin(twoPiF * (i / sr));
  }
  return out;
}

describe("AUD09 Unit Tests", () => {
  it("roundtrips PianoRollNote -> MidiFile -> SMF bytes -> MidiTrack -> PianoRollNote", () => {
    const notes = [
      PianoRollNote.new(0, 480, 1, 60, 100),
      PianoRollNote.withMpe(480, 240, 2, 64, 90, 50.0, 96, 40),
      PianoRollNote.fromRecord({
        startTick: 720,
        durationTicks: 240,
        channel: 3,
        note: 67,
        velocity: 85,
        pitchBendCents: -25.0,
        timbreCc74: 32,
        pressure: 12,
      }),
    ];
    assert.equal(notes[0].endTick(), 480);
    assert.equal(notes[0].pitchBend14(48), PITCH_BEND_CENTER);

    const mf = notesToMidiFile(notes, 480, 120.0, 48);
    assert.equal(mf.format, SmfFormat.SingleTrack);
    assert.equal(mf.division.ppqn, 480);

    const smfBytes = encodeSmf(mf);
    const parsed = parseSmf(smfBytes);
    assert.equal(parsed.tracks.length, 1);

    const back = midiTrackToNotes(parsed.tracks[0], 48);
    assert.equal(back.length, 3);
    assert.equal(back[0].note, 60);
    assert.equal(back[0].velocity, 100);
    assert.equal(back[1].note, 64);
    assert.equal(back[1].timbreCc74, 96);
    assert.equal(back[1].pressure, 40);
    assert.ok(Math.abs(back[1].pitchBendCents - 50.0) < 0.8);
    assert.equal(back[2].note, 67);
    assert.ok(Math.abs(back[2].pitchBendCents + 25.0) < 0.8);

    // Non-MPE export path
    const plainMf = notesToMidiFile(notes, 480, 120.0);
    const plainBack = midiTrackToNotes(plainMf.tracks[0], 48);
    assert.equal(plainBack.length, 3);
  });

  it("handles SMF VLQ, running status, SysEx, poly aftertouch, program change, and SMPTE", () => {
    for (const val of [0, 127, 128, 16_383, 16_384, 2_097_151, 2_097_152, 0x0fff_ffff]) {
      const enc = encodeVlq(val);
      const [dec, used] = decodeVlq(enc, 0);
      assert.equal(dec, val);
      assert.equal(used, enc.byteLength);
    }

    assert.equal(bpmToUsPerQuarter(120.0), 500_000);
    assert.equal(mpePitchBendCentsX1000(PITCH_BEND_CENTER, 48), 0);
    assert.equal(mpePitchBendSemitones(PITCH_BEND_MAX, 48) > 47.9, true);
    assert.equal(mpePitchBendSemitones(0, 48), -48.0);
    assert.equal(semitonesToPitchBend14(48.0, 48), PITCH_BEND_MAX);
    assert.equal(semitonesToPitchBend14(-48.0, 48), 0);

    const smpteDiv = TimeDivision.smpte(-24, 40);
    const u16 = smpteDiv.toU16();
    const smpteBack = TimeDivision.fromU16(u16);
    assert.equal(smpteBack.kind, "smpte");
    assert.equal(smpteBack.fps, -24);
    assert.equal(smpteBack.ticksPerFrame, 40);

    const mf = new MidiFile(
      SmfFormat.MultiTrackSync,
      TimeDivision.ticksPerQuarter(960),
      [
        new MidiTrack([
          MidiEvent.setTempo(0, 500_000),
          MidiEvent.sysex(0, 0xf0, new Uint8Array([0x7e, 0x7f, 0x06, 0x01, 0xf7])),
          MidiEvent.channel(0, ChannelMessage.programChange(0, 5)),
          MidiEvent.channel(0, ChannelMessage.polyAftertouch(0, 60, 42)),
          MidiEvent.endOfTrack(0),
        ]),
        new MidiTrack([
          MidiEvent.channel(0, ChannelMessage.noteOn(1, 60, 100)),
          MidiEvent.channel(240, ChannelMessage.channelPressure(1, 80)),
          MidiEvent.channel(240, ChannelMessage.noteOn(1, 60, 0)), // velocity-0 NoteOff
          MidiEvent.endOfTrack(0),
        ]),
      ],
    );
    const bytes = encodeSmf(mf);
    const parsed = parseSmf(bytes);
    assert.equal(parsed.format, SmfFormat.MultiTrackSync);
    assert.equal(parsed.tracks.length, 2);
    assert.equal(parsed.tracks[0].events[1].kind, "sysex");
    assert.equal(parsed.tracks[0].events[1].data.byteLength, 5);
    assert.equal(parsed.tracks[0].events[2].channelMsg!.kind, "ProgramChange");
    assert.equal(parsed.tracks[0].events[3].channelMsg!.kind, "PolyAftertouch");

    const trk1Notes = midiTrackToNotes(parsed.tracks[1], 48);
    assert.equal(trk1Notes.length, 1);
    assert.equal(trk1Notes[0].durationTicks, 480);
    assert.equal(trk1Notes[0].pressure, 80);

    // Running status decoding test
    const runningSmf = new Uint8Array([
      0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xe0,
      0x4d, 0x54, 0x72, 0x6b, 0, 0, 0, 11,
      0x00, 0x90, 60, 100,
      0x60, 60, 0, // running status NoteOn vel=0
      0x00, 0xff, 0x2f, 0x00,
    ]);
    const rsMf = parseSmf(runningSmf);
    const rsNotes = midiTrackToNotes(rsMf.tracks[0]);
    assert.equal(rsNotes.length, 1);
    assert.equal(rsNotes[0].durationTicks, 96);
  });

  it("tracks MPE zones, RPN MCM/bend-range, and channel state in MpeProcessor", () => {
    const proc = new MpeProcessor();
    assert.equal(proc.config().bendRangeForChannel(1), DEFAULT_MPE_BEND_RANGE_SEMITONES);
    assert.equal(proc.config().bendRangeForChannel(0), 2);

    // Configure Lower=7 and Upper=7 via RPN 0,6
    for (const msg of MpeConfiguration.encodeMcmMessages(
      new MpeZoneConfig(MpeZoneKind.Lower, 7),
    )) {
      proc.processMessage(msg);
    }
    for (const msg of MpeConfiguration.encodeMcmMessages(
      new MpeZoneConfig(MpeZoneKind.Upper, 7),
    )) {
      proc.processMessage(msg);
    }
    assert.equal(proc.config().lower?.memberChannels, 7);
    assert.equal(proc.config().upper?.memberChannels, 7);
    assert.equal(proc.config().bendRangeForChannel(15), 2);
    assert.equal(proc.config().bendRangeForChannel(14), DEFAULT_MPE_BEND_RANGE_SEMITONES);

    // Expanding lower to 10 shrinks upper to 4
    proc.processMessage(ChannelMessage.controlChange(0, 101, 0));
    proc.processMessage(ChannelMessage.controlChange(0, 100, 6));
    proc.processMessage(ChannelMessage.controlChange(0, 6, 10));
    assert.equal(proc.config().lower?.memberChannels, 10);
    assert.equal(proc.config().upper?.memberChannels, 4);

    // Set bend range via RPN 0,0 on master & member
    proc.processMessage(ChannelMessage.controlChange(0, 100, 0));
    proc.processMessage(ChannelMessage.controlChange(0, 6, 12));
    proc.processMessage(ChannelMessage.controlChange(2, 101, 0));
    proc.processMessage(ChannelMessage.controlChange(2, 100, 0));
    proc.processMessage(ChannelMessage.controlChange(2, 6, 24));
    assert.equal(proc.config().bendRangeForChannel(0), 12);
    assert.equal(proc.config().bendRangeForChannel(2), 24);

    // Note lifecycle + CC74 + PitchBend + Pressure + AllNotesOff (CC123) + NRPN reset
    proc.processMessage(ChannelMessage.noteOn(2, 64, 110));
    proc.processMessage(ChannelMessage.controlChange(2, 74, 100));
    proc.processMessage(ChannelMessage.pitchBend(2, 12_000));
    proc.processMessage(ChannelMessage.channelPressure(2, 75));
    const st = proc.channelState(2);
    assert.equal(st.active, true);
    assert.equal(st.note, 64);
    assert.equal(st.slideCc74, 100);
    assert.equal(st.pitchBend14, 12_000);
    assert.equal(st.pressure, 75);

    proc.processMessage(ChannelMessage.controlChange(2, 98, 0));
    proc.processMessage(ChannelMessage.controlChange(2, 123, 0));
    assert.equal(proc.channelState(2).active, false);
    proc.processMessage(ChannelMessage.noteOn(2, 64, 90));
    proc.processMessage(ChannelMessage.noteOff(2, 64, 0));
    assert.equal(proc.channelState(2).active, false);
  });

  it("quantizes grids, tuplets, swing, and groove templates", () => {
    assert.equal(gridTicksChecked(480, GridDivision.Quarter), 480);
    assert.equal(gridTicksChecked(480, GridDivision.Eighth, TupletRatio.triplet()), 160);
    assert.equal(gridTicksChecked(480, GridDivision.Sixteenth, TupletRatio.quintuplet()), 96);
    assert.equal(gridTicksChecked(840, GridDivision.Quarter, TupletRatio.septuplet()), 480);
    assert.equal(gridTicksChecked(480, GridDivision.Eighth, TupletRatio.dotted()), 360);
    assert.equal(quantizeTickSwungChecked(175, 120, 1000, 500), 180);
    assert.equal(quantizeTickSwungChecked(137, 120, 0, 500), 137);

    const groove = new GrooveTemplate(120, 0.5, 1.0, [
      GrooveStep.identity(),
      new GrooveStep(10, 1.2, 0.8),
    ]);
    const straight = GrooveTemplate.straight(120);
    const mpc = GrooveTemplate.mpcSwing(120, 0.5, 1.0);
    assert.equal(straight.steps.length, 1);
    assert.equal(mpc.swingRatio, 0.5);

    const notes = [
      PianoRollNote.new(5, 110, 0, 60, 100),
      PianoRollNote.new(125, 130, 0, 62, 0),
      PianoRollNote.new(240, 100, 0, 64, 100),
    ];
    const qNotes = quantizeAndApplyGroove(notes, 120, groove, true);
    assert.equal(qNotes[0].startTick, 0);
    assert.equal(qNotes[1].startTick, 190); // 120 + 60 swing + 10 step offset
    assert.equal(qNotes[1].velocity, 0);
    assert.equal(qNotes[2].startTick, 240);
  });

  it("humanizes deterministically with SplitMix64", () => {
    const rng1 = new SplitMix64(12345n);
    const rng2 = new SplitMix64(12345);
    assert.equal(rng1.equals(rng2), true);
    assert.equal(rng1.nextU64(), rng2.nextU64());
    assert.equal(rng1.bounded(1), 0);
    assert.equal(rng1.signedRangeNumber(0), 0);

    const notes = [
      PianoRollNote.new(100, 120, 0, 60, 80),
      PianoRollNote.new(220, 120, 0, 64, 1),
    ];
    const cfg = new HumanizeConfig(999n, 15, 10, 20, true);
    const h1 = humanizeNotes(notes, cfg);
    const h2 = humanizeNotes(notes, cfg);
    assert.deepEqual(
      h1.map((n) => [n.startTick, n.durationTicks, n.velocity]),
      h2.map((n) => [n.startTick, n.durationTicks, n.velocity]),
    );
    assert.ok(h1[1].velocity >= 1);
  });

  it("generates chords and arpeggios across all variants", () => {
    const triad = generateChord(60, ChordQuality.Major, 1, 0, 240, 0, 100, 10);
    assert.deepEqual(triad.map((n) => n.note), [64, 67, 72]);
    assert.deepEqual(triad.map((n) => n.startTick), [0, 10, 20]);

    const custom = ChordQuality.custom([0, 7, 12, 19]);
    assert.deepEqual(custom.intervals(), [0, 7, 12, 19]);

    for (const q of [
      ChordQuality.Minor,
      ChordQuality.Diminished,
      ChordQuality.Augmented,
      ChordQuality.Sus2,
      ChordQuality.Sus4,
      ChordQuality.Dominant7,
      ChordQuality.Major7,
      ChordQuality.Minor7,
      ChordQuality.Minor7Flat5,
      ChordQuality.Diminished7,
      ChordQuality.Add9,
      ChordQuality.Power5,
    ]) {
      assert.ok(generateChord(60, q, 0, 0, 120, 0, 90).length >= 2);
    }

    const base = generateChord(60, ChordQuality.Minor, 0, 0, 120, 0, 90);
    for (const dir of [
      ArpDirection.Up,
      ArpDirection.Down,
      ArpDirection.UpDown,
      ArpDirection.DownUp,
      ArpDirection.AsPlayed,
      ArpDirection.random(42n),
    ]) {
      const out = arpeggiate(base, new ArpConfig(dir, 2, 120, 0.5, 10, 0, 110));
      assert.equal(out.length, 10);
      assert.equal(out[0].durationTicks, 60);
      assert.equal(out[0].velocity, 110);
    }

    // Single note UpDown edge case
    const single = arpeggiate(
      [PianoRollNote.new(0, 120, 0, 60, 80)],
      new ArpConfig(ArpDirection.UpDown, 1, 120, 1.0, 4),
    );
    assert.deepEqual(single.map((n) => n.note), [60, 60, 60, 60]);
  });

  it("snaps Western, Thaat, Melakarta, Raga, and CustomShrutis scales idempotently", () => {
    assert.ok(Math.abs(shrutiCents(13) - 701.955) < 0.01);
    assert.equal(validateSaHz(DEFAULT_SA_HZ), DEFAULT_SA_HZ);
    assert.deepEqual(melakartaShrutiIndices(29), [0, 4, 7, 9, 13, 16, 20]); // Shankarabharanam
    assert.deepEqual(melakartaShrutiIndices(65), [0, 4, 7, 11, 13, 16, 20]); // Kalyani

    const notes = [
      PianoRollNote.new(0, 120, 0, 61, 100), // C#4
      PianoRollNote.new(120, 120, 0, 66, 100), // F#4
      PianoRollNote.new(240, 120, 0, 70, 100), // A#4
    ];

    const wSnapped = snapNotesToScale(
      notes,
      ScaleSnapMode.western(0, WesternScale.Major),
      TuningOutputMode.TwelveTetMidi,
    );
    assert.deepEqual(wSnapped.map((n) => n.note), [60, 65, 69]);
    assert.deepEqual(
      scaleSnap(
        wSnapped,
        ScaleSnapMode.western(0, WesternScale.Major),
        TuningOutputMode.TwelveTetMidi,
      ).map((n) => n.note),
      wSnapped.map((n) => n.note),
    );

    const mpeTuning = TuningOutputMode.mpeShrutiMicrotonal(DEFAULT_SA_HZ, 48);
    for (const mode of [
      ScaleSnapMode.thaat(60, Thaat.Kalyan),
      ScaleSnapMode.melakarta(60, 22),
      ScaleSnapMode.raga(60, RagaId.Yaman, RagaDirection.Ascending),
      ScaleSnapMode.raga(60, RagaId.Bhairav, RagaDirection.Descending),
      ScaleSnapMode.raga(60, RagaId.Mohanam, RagaDirection.Both),
      ScaleSnapMode.customShrutis(60, [0, 4, 7, 13, 16]),
    ]) {
      const s1 = snapNotesToScale(notes, mode, mpeTuning);
      const s2 = snapNotesToScale(s1, mode, mpeTuning);
      assert.deepEqual(
        s1.map((n) => [n.note, n.pitchBendCents]),
        s2.map((n) => [n.note, n.pitchBendCents]),
      );
    }
  });

  it("thins and interpolates curves, and transcribes audio and analysis frames", () => {
    const linePts = [
      CurvePoint.new(0, 0.0),
      CurvePoint.new(50, 50.0),
      CurvePoint.new(100, 100.0),
      CurvePoint.new(150, 200.0),
      CurvePoint.new(200, 100.0),
    ];
    const thinned = thinCurveRdp(linePts, 1.0);
    assert.equal(thinned[0].tick, 0);
    assert.equal(thinned[thinned.length - 1].tick, 200);
    assert.equal(thinned.some((p) => p.tick === 150), true);

    const interp = interpolateCurve(
      [CurvePoint.new(0, 0.0), CurvePoint.new(100, 100.0), CurvePoint.new(200, 0.0)],
      [0, 50, 100, 150, 250],
      CurveInterpolation.CubicCatmullRom,
    );
    assert.equal(interp.length, 5);
    assert.equal(interp[0].value, 0.0);
    assert.equal(interp[4].value, 0.0);

    const smooth = resampleCurveUniform(
      [CurvePoint.new(0, 0.0), CurvePoint.new(100, 100.0)],
      25,
      CurveInterpolation.Smoothstep,
    );
    assert.equal(smooth.length, 5);
    assert.equal(smooth[2].value, 50.0);

    const linear = resampleCurveUniform(
      [CurvePoint.new(0, 0.0), CurvePoint.new(100, 100.0)],
      50,
      CurveInterpolation.Linear,
    );
    assert.equal(linear[1].value, 50.0);

    // Pitch & onset & transcription on 440 Hz A4 sine wave
    const sr = 16_000.0;
    const sineA4 = synthSine(440.0, sr, 0.35, 0.6);
    assert.ok(rmsEnergy(sineA4) > 0.4);
    const a4 = frequencyToNote(440.0, DEFAULT_A4_HZ);
    assert.equal(a4.note, "A4");
    assert.equal(a4.midi, 69);
    assert.equal(a4.cents, 0.0);

    const yinHz = yinPitch(sineA4, sr, 60.0, 1_500.0, 0.15);
    assert.ok(Math.abs(yinHz - 440.0) < 3.0);

    const harmonicTone = new Float64Array(4_096);
    for (let i = 0; i < harmonicTone.length; i++) {
      const t = i / sr;
      harmonicTone[i] =
        0.4 * Math.sin(2.0 * Math.PI * 440.0 * t) +
        0.25 * Math.sin(2.0 * Math.PI * 880.0 * t) +
        0.15 * Math.sin(2.0 * Math.PI * 1320.0 * t);
    }
    const hpsHz = hpsPitch(harmonicTone, sr, 5, 40.0, 2_000.0, 4096);
    assert.ok(Math.abs(hpsHz - 440.0) < 6.0);
    assert.ok(Math.abs(hpsPitch(harmonicTone, sr) - 440.0) < 6.0);

    const onsets = detectOnsets(sineA4, sr);
    assert.ok(onsets.length >= 1);
    assert.deepEqual(detectOnsets([], sr), []);
    assert.deepEqual(detectOnsets(new Float64Array(1024), sr), []);
    assert.deepEqual(detectOnsets(new Float64Array(200).fill(0.5), sr), [0.0]);
    assert.equal(yinPitch([], sr), 0.0);
    assert.equal(hpsPitch([], sr), 0.0);

    // Multi-onset amplitude-modulated signal exercises STFT flux + Haar DWT peak picking
    const multi = new Float64Array(16_000);
    for (let i = 0; i < multi.length; i++) {
      const env = i % 4_000 < 2_000 ? 0.8 : 0.0;
      multi[i] = env * Math.sin(2.0 * Math.PI * 440.0 * (i / sr));
    }
    const multiRes = transcribeAudioToNotes(
      multi,
      sr,
      new AudioTranscriptionConfig({
        useMpe: false,
        scaleSnap: ScaleSnapMode.western(0, WesternScale.Major),
      }),
    );
    assert.ok(multiRes.notes.length >= 2);

    const cfg = new AudioTranscriptionConfig({
      bpm: 120.0,
      ppqn: 480,
      quantizeGridTicks: 120,
      scaleSnap: ScaleSnapMode.western(0, WesternScale.Major),
    });
    const res = transcribeAudioToNotes(sineA4, sr, cfg);
    assert.equal(res instanceof TranscriptionResult, true);
    assert.ok(res.notes.length >= 1);
    assert.equal(res.notes[0].note, 69);

    const frames = [
      new AnalysisFrame(0.0, true, 440.0, 0.5),
      new AnalysisFrame(0.1, false, 440.0, 0.4),
      new AnalysisFrame(0.25, true, 523.251, 0.6),
      new AnalysisFrame(0.4, false, 0.0, 0.0),
    ];
    const fNotes = transcribeFramesToNotes(frames, FrameTranscriptionConfig.default());
    assert.equal(fNotes.length, 2);
    assert.equal(fNotes[0].note, 69);
    assert.equal(fNotes[1].note, 72);

    // Silence yields empty notes
    const silence = new Float64Array(4096);
    const silentRes = transcribeAudioToNotes(silence, sr);
    assert.equal(silentRes.notes.length, 0);
  });

  it("checks WorkBudget accounting and MAX_TICK boundaries", () => {
    const wb = WorkBudget.withLimits(1_000, 10_000);
    assert.equal(wb.limit(), 1_000);
    assert.equal(wb.allocLimit(), 10_000);
    assert.equal(wb.spent(), 0);
    assert.equal(wb.allocUsed(), 0);
    assert.equal(wb.allocRemaining(), 10_000);
    wb.reserveOutput(10, 32, 10);
    assert.equal(wb.spent(), 10);
    assert.equal(wb.allocUsed(), 320);

    const maxNote = PianoRollNote.new(MAX_TICK - 1, 1, 0, 60, 100);
    assert.equal(maxNote.endTick(), MAX_TICK);

    // Additional SplitMix64 & MPE & transcription coverage branches
    const rngExtra = new SplitMix64(0n);
    assert.equal(rngExtra.state, 0n);
    assert.equal(rngExtra.boundedU64(0n), 0n);
    assert.ok(rngExtra.boundedU64(1n << 64n) >= 0n);
    assert.equal(rngExtra.signedRange(0n), 0n);
    assert.ok(typeof rngExtra.signedRange(1n << 63n) === "bigint");
    assert.equal(rngExtra.equals("not-rng"), false);
    assert.equal(new SplitMix64(42n).equals(new SplitMix64(42n)), true);
    assert.equal(new SplitMix64(0n).bounded(100) >= 0, true);

    // MpeProcessor upper zone shrink lower + zero-member clear + RPN on upper
    const mpeProc2 = new MpeProcessor(
      new MpeConfiguration(
        new MpeZoneConfig(MpeZoneKind.Lower, 10),
        new MpeZoneConfig(MpeZoneKind.Upper, 4),
      ),
    );
    mpeProc2.processMessage(ChannelMessage.controlChange(15, 101, 0));
    mpeProc2.processMessage(ChannelMessage.controlChange(15, 100, 6));
    mpeProc2.processMessage(ChannelMessage.controlChange(15, 6, 8));
    assert.equal(mpeProc2.config().upper?.memberChannels, 8);
    assert.equal(mpeProc2.config().lower?.memberChannels, 6);
    mpeProc2.processMessage(ChannelMessage.controlChange(15, 100, 0));
    mpeProc2.processMessage(ChannelMessage.controlChange(15, 6, 12));
    mpeProc2.processMessage(ChannelMessage.controlChange(12, 101, 0));
    mpeProc2.processMessage(ChannelMessage.controlChange(12, 100, 0));
    mpeProc2.processMessage(ChannelMessage.controlChange(12, 6, 36));
    assert.equal(mpeProc2.config().bendRangeForChannel(15), 12);
    assert.equal(mpeProc2.config().bendRangeForChannel(12), 36);
    mpeProc2.processMessage(ChannelMessage.controlChange(0, 101, 0));
    mpeProc2.processMessage(ChannelMessage.controlChange(0, 100, 6));
    mpeProc2.processMessage(ChannelMessage.controlChange(0, 6, 0));
    assert.equal(mpeProc2.config().lower, undefined);
    mpeProc2.processMessage(ChannelMessage.controlChange(15, 101, 0));
    mpeProc2.processMessage(ChannelMessage.controlChange(15, 100, 6));
    mpeProc2.processMessage(ChannelMessage.controlChange(15, 6, 0));
    assert.equal(mpeProc2.config().upper, undefined);

    // ChannelPressure updating multiple active notes on the same channel
    const cpTrack = new MidiTrack([
      MidiEvent.channel(0, ChannelMessage.noteOn(1, 60, 100)),
      MidiEvent.channel(10, ChannelMessage.noteOn(1, 64, 100)),
      MidiEvent.channel(20, ChannelMessage.channelPressure(1, 95)),
      MidiEvent.channel(30, ChannelMessage.noteOff(1, 60, 0)),
      MidiEvent.channel(40, ChannelMessage.noteOff(1, 64, 0)),
      MidiEvent.endOfTrack(0),
    ]);
    const cpNotes = midiTrackToNotes(cpTrack, 48);
    assert.equal(cpNotes.length, 2);
    assert.equal(cpNotes[0].pressure, 95);
    assert.equal(cpNotes[1].pressure, 95);

    // Short / noisy / unpitched audio transcription & frame skipping branches
    assert.equal(yinPitch([0.5, -0.5, 0.5], 16_000.0), 0.0);
    assert.equal(hpsPitch([0.1, -0.1, 0.1], 16_000.0, 5, 1_500.0, 2_000.0, 64), 0.0);
    const shortClip = new Float64Array(400);
    for (let i = 0; i < 400; i++) {
      shortClip[i] = 0.5 * Math.sin(2.0 * Math.PI * 440.0 * (i / 16_000.0));
    }
    const shortRes = transcribeAudioToNotes(shortClip, 16_000.0);
    assert.equal(shortRes.notes.length, 1);

    const noisyRng = new SplitMix64(777n);
    const noisyBuf = new Array<number>(2_048);
    for (let i = 0; i < 2_048; i++) {
      noisyBuf[i] = (noisyRng.bounded(2_000) - 1_000) / 1_000.0;
    }
    transcribeAudioToNotes(noisyBuf, 16_000.0);

    // Silence at start followed by tone burst exercises peak picking with empty initial onset
    const burst = new Float64Array(8_192);
    for (let i = 4_096; i < 8_192; i++) {
      burst[i] = 0.6 * Math.sin(2.0 * Math.PI * 440.0 * (i / 16_000.0));
    }
    assert.ok(detectOnsets(burst, 16_000.0).length >= 1);
    // Flat quiet non-zero DC signal triggers detectedFrames.length === 0 fallback [0.0]
    assert.deepEqual(detectOnsets(new Float64Array(2_048).fill(0.01), 16_000.0), [0.0]);

    const skipFrames = [
      new AnalysisFrame(0.0, false, 0.0, 0.0),
      new AnalysisFrame(0.1, true, 440.0, 0.5),
      new AnalysisFrame(0.2, false, 440.0, 0.001),
    ];
    const sfNotes = transcribeFramesToNotes(
      skipFrames,
      new FrameTranscriptionConfig({ useMpe: false }),
    );
    assert.equal(sfNotes.length, 1);
    assert.equal(sfNotes[0].pitchBendCents, 0.0);

    // Single-point curve interpolation & out-of-bounds clamping
    const singleIc = interpolateCurve(
      [CurvePoint.new(50, 25.0)],
      [0, 50, 100],
      CurveInterpolation.Linear,
    );
    assert.deepEqual(singleIc.map((p) => p.value), [25.0, 25.0, 25.0]);
  });
});
