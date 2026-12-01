import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  ArithmeticOverflowError,
  AudioClip,
  AutomationClip,
  AutomationPoint,
  ClipInstance,
  GridDivision,
  GridModifier,
  InvalidParameterError,
  MidiClip,
  NoteEvent,
  PlacementPolicy,
  QuantizeConfig,
  TalaGrid,
  TalaPreset,
  TempoCurve,
  TempoMap,
  TempoPoint,
  TimeSignature,
  Timeline,
  TrackKind,
  TransportState,
  U64_MAX,
  VibhagMarker,
  audioSource,
  automationSource,
  gridTicksChecked,
  midiSource,
  quantizeMidiClip,
  quantizeTick,
  quantizeTickSwungChecked,
  splitClipBounds,
  talaPositionAtTick,
  tickToBarBeatTick,
  ticksToSampleCount,
} from "../src/index.js";

describe("DAW04 Unit Tests & Warrant Examples", () => {
  it("satisfies all Warrant v1 ticksToSampleCount examples", () => {
    assert.deepEqual(ticksToSampleCount(480n, 480, 12_000, 48_000), {
      samples: 24_000n,
    });
    assert.throws(
      () => ticksToSampleCount(480n, 0, 12_000, 48_000),
      InvalidParameterError,
    );
    assert.throws(
      () => ticksToSampleCount(480n, 480, 1_999, 48_000),
      InvalidParameterError,
    );
    assert.throws(
      () => ticksToSampleCount(480n, 480, 40_001, 48_000),
      InvalidParameterError,
    );
    assert.throws(
      () => ticksToSampleCount(480n, 480, 12_000, 7_999),
      InvalidParameterError,
    );
    assert.throws(
      () => ticksToSampleCount(U64_MAX, 1, 2_000, 384_000),
      ArithmeticOverflowError,
    );
  });

  it("satisfies all Warrant v1 tickToBarBeatTick examples", () => {
    assert.deepEqual(tickToBarBeatTick(0n, 480, 4, 4), {
      bar: 1n,
      beat: 1n,
      tick: 0n,
    });
    assert.deepEqual(tickToBarBeatTick(2_880n, 480, 4, 4), {
      bar: 2n,
      beat: 3n,
      tick: 0n,
    });
    assert.deepEqual(tickToBarBeatTick(1_680n, 480, 7, 8), {
      bar: 2n,
      beat: 1n,
      tick: 0n,
    });
    assert.throws(
      () => tickToBarBeatTick(0n, 480, 4, 3),
      InvalidParameterError,
    );
    assert.throws(
      () => tickToBarBeatTick(0n, 1, 4, 8),
      InvalidParameterError,
    );
    assert.throws(
      () => tickToBarBeatTick(U64_MAX, 8, 1, 32),
      ArithmeticOverflowError,
    );
  });

  it("satisfies all Warrant v1 talaPositionAtTick & TalaGrid preset examples", () => {
    assert.deepEqual(talaPositionAtTick(0n, 480n, 16), {
      avartan: 1n,
      matra: 1,
      tickInMatra: 0n,
    });
    assert.deepEqual(talaPositionAtTick(3_840n, 480n, 16), {
      avartan: 1n,
      matra: 9,
      tickInMatra: 0n,
    });
    assert.deepEqual(talaPositionAtTick(4_800n, 480n, 10), {
      avartan: 2n,
      matra: 1,
      tickInMatra: 0n,
    });
    assert.throws(
      () => talaPositionAtTick(0n, 0n, 16),
      InvalidParameterError,
    );
    assert.throws(
      () => talaPositionAtTick(U64_MAX, 1n, 1),
      ArithmeticOverflowError,
    );

    const teental = TalaGrid.fromPreset(TalaPreset.Teental, 480n);
    const sam = teental.positionAtTick(0n);
    assert.equal(sam.isSam, true);
    assert.equal(sam.marker, VibhagMarker.Sam);
    assert.equal(sam.matra, 1);

    const khali = teental.positionAtTick(8n * 480n);
    assert.equal(khali.matra, 9);
    assert.equal(khali.marker, VibhagMarker.Khali);
    assert.equal(khali.isVibhagStart, true);

    const rupak = TalaGrid.fromPreset(TalaPreset.Rupak, 480n);
    assert.equal(rupak.totalMatras, 7);
    assert.equal(rupak.positionAtTick(0n).marker, VibhagMarker.Khali);

    const jhaptaal = TalaGrid.fromPreset(TalaPreset.Jhaptaal, 480n);
    assert.equal(jhaptaal.totalMatras, 10);
    assert.equal(jhaptaal.positionAtTick(5n * 480n).marker, VibhagMarker.Khali);

    assert.equal(TalaGrid.fromPreset(TalaPreset.Adi, 480n).totalMatras, 8);
    assert.equal(TalaGrid.fromPreset(TalaPreset.Ektaal, 480n).totalMatras, 12);
    assert.equal(TalaGrid.fromPreset(TalaPreset.Dadra, 480n).totalMatras, 6);
    assert.equal(TalaGrid.fromPreset(TalaPreset.Keherwa, 480n).totalMatras, 8);
  });

  it("satisfies all Warrant v1 quantizeTickSwungChecked examples & Grid divisions", () => {
    assert.deepEqual(quantizeTickSwungChecked(130n, 120n, 1_000, 0), [120n, 1n]);
    assert.deepEqual(quantizeTickSwungChecked(170n, 120n, 1_000, 500), [180n, 1n]);
    assert.deepEqual(quantizeTickSwungChecked(140n, 120n, 500, 0), [130n, 1n]);
    assert.throws(
      () => quantizeTickSwungChecked(120n, 120n, 1_000, 751),
      InvalidParameterError,
    );
    assert.throws(
      () => quantizeTickSwungChecked(U64_MAX, 1n, 0, 750),
      ArithmeticOverflowError,
    );

    assert.equal(gridTicksChecked(480, GridDivision.Whole, GridModifier.Straight), 1920n);
    assert.equal(gridTicksChecked(480, GridDivision.Half, GridModifier.Straight), 960n);
    assert.equal(gridTicksChecked(480, GridDivision.Quarter, GridModifier.Straight), 480n);
    assert.equal(gridTicksChecked(480, GridDivision.Eighth, GridModifier.Triplet), 160n);
    assert.equal(gridTicksChecked(480, GridDivision.Sixteenth, GridModifier.Dotted), 180n);
    assert.equal(gridTicksChecked(480, GridDivision.ThirtySecond, GridModifier.Straight), 60n);
    assert.equal(gridTicksChecked(480, GridDivision.SixtyFourth, GridModifier.Straight), 30n);

    const cfg = new QuantizeConfig(
      GridDivision.Sixteenth,
      GridModifier.Straight,
      1.0,
      0.5,
    );
    let prev = 0n;
    for (let t = 0n; t <= 960n; t++) {
      const q1 = quantizeTick(t, 480, cfg);
      const q2 = quantizeTick(q1, 480, cfg);
      assert.equal(q1, q2);
      assert.ok(q1 >= prev);
      prev = q1;
    }

    const n1 = new NoteEvent(15n, 100n, 0, 60, 100, 0, 0.2, 0.3);
    const n2 = new NoteEvent(950n, 10n, 0, 62, 110, 0, 0.4, 0.5);
    const clip = new MidiClip(960n, [n1, n2]);
    const qClip = quantizeMidiClip(
      clip,
      480,
      new QuantizeConfig(GridDivision.Sixteenth, GridModifier.Straight, 1.0, 0.0),
    );
    assert.equal(qClip.events()[0].startTick, 0n);
    assert.equal(qClip.events()[1].startTick, 960n);
    assert.equal(qClip.lengthTicks, 970n);
    // Original clip untouched
    assert.equal(clip.events()[0].startTick, 15n);
  });

  it("satisfies all Warrant v1 splitClipBounds & non-destructive editing examples", () => {
    assert.deepEqual(splitClipBounds(480n, 960n, 120n, 720n), [240n, 360n]);
    assert.throws(() => splitClipBounds(480n, 960n, 0n, 480n), InvalidParameterError);
    assert.throws(() => splitClipBounds(480n, 960n, 0n, 1440n), InvalidParameterError);
    assert.throws(() => splitClipBounds(480n, 0n, 0n, 500n), InvalidParameterError);

    const tl = new Timeline(480, 48_000.0, 120.0);
    const track = tl.addTrack("Lead", TrackKind.Midi, PlacementPolicy.NonOverlapping);
    const note = new NoteEvent(0n, 240n, 0, 60, 100, 0.0, 0.5, 0.25);
    const note2 = new NoteEvent(480n, 240n, 0, 64, 96, 12.5, 0.75, 0.5);
    const srcClip = new MidiClip(960n, [note, note2]);
    const srcId = tl.registerSource(midiSource(srcClip));

    const clipId = tl.placeClip(track, srcId, 480n, 960n, 0n, 1.0);
    const [leftId, rightId] = tl.splitClip(track, clipId, 960n);
    assert.equal(leftId, clipId);
    assert.notEqual(rightId, clipId);

    tl.trimClip(track, rightId, 1080n, 240n);
    tl.slipClip(track, leftId, 120n);
    tl.setClipLoop(track, leftId, true, 0n, 480n);

    // Source buffer remains completely unmutated
    const stored = tl.getSource(srcId);
    assert.ok(stored && stored.source.kind === "midi");
    assert.equal(stored.source.clip.events()[0].startTick, 0n);
    assert.equal(stored.source.clip.events()[1].startTick, 480n);
  });

  it("enforces defensive Float64Array copies on AudioClip & AutomationClip", () => {
    const inputAudio = new Float64Array([0.25, -0.5, 0.75, -0.25]);
    const audioClip = new AudioClip(480n, inputAudio, 48_000.0, 2);
    assert.equal(audioClip.sourceFrames, 2n);
    assert.equal(audioClip.channels, 2);
    assert.equal(audioClip.sampleRateHz, 48_000.0);

    // Mutating caller's input buffer must not affect AudioClip
    inputAudio[0] = 99.0;
    const outAudio = audioClip.samples();
    assert.equal(outAudio[0], 0.25);

    // Mutating returned buffer must not affect AudioClip
    outAudio[1] = -99.0;
    assert.equal(audioClip.samples()[1], -0.5);

    const silent = AudioClip.silence(480n, 4n, 44_100.0, 1);
    assert.equal(silent.sourceFrames, 4n);
    assert.equal(silent.samples().length, 4);

    const pts = [new AutomationPoint(0n, 0.2), new AutomationPoint(240n, 0.8)];
    const autoClip = new AutomationClip(480n, pts);
    const vals = autoClip.values();
    assert.ok(vals instanceof Float64Array);
    vals[0] = 1.0;
    assert.equal(autoClip.points()[0].value, 0.2);
    assert.equal(autoClip.points()[1].tick, 240n);
    assert.equal(autoClip.pointCount, 2);
  });

  it("handles track mute/solo-in-place, Transport queries, and TempoMap ramps", () => {
    const tl = new Timeline(480, 48_000.0, 120.0);
    const t1 = tl.addTrack("Lead", TrackKind.Instrument, PlacementPolicy.Layered);
    const t2 = tl.addTrack("Pad", TrackKind.Midi, PlacementPolicy.NonOverlapping);
    assert.equal(tl.isTrackAudible(t1), true);
    assert.equal(tl.isTrackAudible(t2), true);

    tl.setTrackSolo(t1, true);
    assert.equal(tl.isTrackAudible(t1), true);
    assert.equal(tl.isTrackAudible(t2), false);

    tl.setTrackMute(t1, true);
    assert.equal(tl.isTrackAudible(t1), false);
    tl.setTrackMute(t1, false);
    tl.setTrackSolo(t1, false);
    assert.equal(tl.isTrackAudible(t2), true);

    const tm = TempoMap.fromPoints([
      new TempoPoint(0n, 120.0, TempoCurve.LinearRamp),
      new TempoPoint(480n, 180.0, TempoCurve.Constant),
    ]);
    assert.equal(tm.tempoAtTick(240n), 150.0);
    tm.setPoint(new TempoPoint(480n, 180.0, TempoCurve.Constant));
    tm.setPoint(new TempoPoint(960n, 140.0, TempoCurve.Constant));
    assert.equal(tm.points().length, 3);
    assert.ok(tm.tickToSeconds(480n, 480) > 0);

    tl.transport.setTempoMap(tm);
    tl.transport.setTimeSignature(new TimeSignature(3, 4));
    tl.transport.setTala(TalaGrid.fromPreset(TalaPreset.Dadra, 480n));
    tl.transport.locateTick(960n);
    assert.deepEqual(tl.transport.currentBarBeatTick(), {
      bar: 1n,
      beat: 3n,
      tick: 0n,
    });
    assert.equal(tl.transport.currentTalaPosition().matra, 3);

    tl.transport.setState(TransportState.Paused);
    assert.equal(tl.scheduleBlock(64).length, 0);
    tl.transport.setState(TransportState.Stopped);
    assert.equal(tl.transport.positionTicks, 0n);
    assert.equal(tl.transport.positionSamples, 0n);
  });

  it("schedules MIDI, Audio, Automation, TalaMarker, and LoopWrap events accurately", () => {
    const tl = new Timeline(480, 48_000.0, 120.0);
    const midiTrk = tl.addTrack("Piano", TrackKind.Midi, PlacementPolicy.NonOverlapping);
    const audTrk = tl.addTrack("Audio", TrackKind.Audio, PlacementPolicy.NonOverlapping);
    const autoTrk = tl.addTrack("Auto", TrackKind.Automation, PlacementPolicy.NonOverlapping);

    const n1 = new NoteEvent(0n, 120n, 0, 60, 100, 0.0, 0.0, 0.0);
    const mSrc = tl.registerSource(midiSource(new MidiClip(480n, [n1])));
    tl.placeClip(midiTrk, mSrc, 0n, 480n, 0n, 1.0);

    const aSrc = tl.registerSource(
      audioSource(AudioClip.silence(480n, 24_000n, 48_000.0, 2)),
    );
    tl.placeClip(audTrk, aSrc, 0n, 480n, 0n, 0.8);

    const autoSrc = tl.registerSource(
      automationSource(
        new AutomationClip(480n, [
          new AutomationPoint(0n, 0.1),
          new AutomationPoint(240n, 0.9),
        ]),
      ),
    );
    tl.placeClip(autoTrk, autoSrc, 0n, 480n, 0n, 1.0);

    tl.setEmitTalaMarkers(true);
    tl.transport.setLoopRegion(0n, 480n);
    tl.transport.setLoopEnabled(true);
    tl.transport.setState(TransportState.Playing);

    // 24050 frames @ 120 BPM, 480 PPQN, 48kHz => 481 ticks (wraps at 24000!)
    const events = tl.advanceBlock(24_050);
    assert.ok(events.some((e) => e.kind.type === "NoteOn" && e.sampleOffset === 0));
    assert.ok(events.some((e) => e.kind.type === "NoteOff" && e.tick === 120n));
    assert.ok(events.some((e) => e.kind.type === "AudioSlice" && e.sampleOffset === 0));
    assert.ok(events.some((e) => e.kind.type === "AutomationValue" && e.tick === 240n));
    assert.ok(events.some((e) => e.kind.type === "TalaMarker" && e.tick === 0n));
    assert.ok(
      events.some(
        (e) =>
          e.kind.type === "LoopWrap" &&
          e.sampleOffset === 24_000 &&
          e.kind.fromTick === 480n &&
          e.kind.toTick === 0n,
      ),
    );
    assert.ok(
      events.some(
        (e) => e.sampleOffset === 24_000 && e.kind.type === "NoteOn" && e.tick === 0n,
      ),
    );
  });

  it("handles looped MIDI, Audio, and Automation clips plus clipNextTick exhaustion across 65,536 frames", () => {
    const tl = new Timeline(480, 48_000.0, 120.0);
    const mTrk = tl.addTrack("LoopedMidi", TrackKind.Midi, PlacementPolicy.NonOverlapping);
    const aTrk = tl.addTrack("LoopedAudio", TrackKind.Audio, PlacementPolicy.NonOverlapping);
    const auTrk = tl.addTrack("LoopedAuto", TrackKind.Automation, PlacementPolicy.NonOverlapping);

    const n1 = new NoteEvent(0n, 120n, 0, 60, 100, 0, 0, 0);
    const nSpan = new NoteEvent(120n, 120n, 0, 62, 100, 0, 0, 0);
    const mSrc = tl.registerSource(midiSource(new MidiClip(240n, [n1, nSpan])));
    const mClip = tl.placeClip(mTrk, mSrc, 0n, 480n, 0n, 1.0);
    tl.setClipLoop(mTrk, mClip, true, 0n, 240n);

    const aSrc = tl.registerSource(
      audioSource(AudioClip.silence(240n, 12_000n, 48_000.0, 1)),
    );
    const aClip = tl.placeClip(aTrk, aSrc, 0n, 480n, 0n, 1.0);
    tl.setClipLoop(aTrk, aClip, true, 0n, 240n);

    const auSrc = tl.registerSource(
      automationSource(new AutomationClip(240n, [new AutomationPoint(60n, 0.75)])),
    );
    const auClip = tl.placeClip(auTrk, auSrc, 0n, 480n, 0n, 1.0);
    tl.setClipLoop(auTrk, auClip, true, 0n, 240n);

    tl.transport.setState(TransportState.Recording);
    // 65,536 frames > 480 ticks (clip finishes at 24,000 frames, remaining 41,536 frames skip in O(1))
    const events = tl.scheduleBlock(65_536);
    const noteOns = events.filter((e) => e.kind.type === "NoteOn");
    const noteOffs = events.filter((e) => e.kind.type === "NoteOff");
    const audioSlices = events.filter((e) => e.kind.type === "AudioSlice");
    const autoVals = events.filter((e) => e.kind.type === "AutomationValue");

    assert.equal(noteOns.length, 4);
    assert.equal(noteOffs.length, 4);
    assert.equal(audioSlices.length, 2);
    assert.equal(autoVals.length, 2);

    // Caller-supplied buffer via advanceBlock(frames, outBuf)
    tl.transport.setState(TransportState.Stopped);
    tl.transport.setState(TransportState.Playing);
    const outBuf = new Array(64);
    const count = tl.advanceBlock(24_000, outBuf);
    assert.equal(count, 11);
    assert.ok(outBuf[0] !== undefined);
    // Frame 24,001 crosses tick 480 and emits the final NoteOff at clipEnd
    const tailCount = tl.advanceBlock(1, outBuf);
    assert.equal(tailCount, 1);
    assert.equal(outBuf[0].kind.type, "NoteOff");
    assert.equal(outBuf[0].tick, 480n);
  });

  it("exercises ClipInstance mapping, MidiClip.addNote insertion, Track accessors, and loop-wrap edge cases", () => {
    // MidiClip.addNote insertion at front/middle/end
    const mc = new MidiClip(480n, [new NoteEvent(200n, 50n, 0, 64, 100)]);
    mc.addNote(new NoteEvent(0n, 50n, 0, 60, 100));
    mc.addNote(new NoteEvent(100n, 50n, 0, 62, 100));
    mc.addNote(new NoteEvent(300n, 50n, 0, 65, 100));
    assert.equal(mc.eventCount, 4);
    assert.deepEqual(
      mc.events().map((e) => e.note),
      [60, 62, 64, 65],
    );

    // ClipInstance.mapTimelineTickToSource looped & unlooped paths
    const inst = new ClipInstance({
      clipId: 1n,
      sourceId: 1n,
      timelineStartTick: 100n,
      timelineDurationTicks: 400n,
      sourceOffsetTicks: 0n,
      loopEnabled: true,
      loopStartTick: 50n,
      loopLengthTicks: 100n,
      gain: 1.0,
      muted: false,
    });
    assert.equal(inst.mapTimelineTickToSource(50n, 200n), null);
    assert.equal(inst.mapTimelineTickToSource(120n, 200n), 20n);
    assert.equal(inst.mapTimelineTickToSource(250n, 200n), 50n);
    const instUnlooped = new ClipInstance({
      clipId: 1n,
      sourceId: 1n,
      timelineStartTick: 100n,
      timelineDurationTicks: 400n,
      sourceOffsetTicks: 0n,
      loopEnabled: false,
      loopStartTick: 50n,
      loopLengthTicks: 100n,
      gain: 1.0,
      muted: false,
    });
    assert.equal(instUnlooped.mapTimelineTickToSource(350n, 200n), null);

    // Timeline getTrack, sources, looped split/trim, and slipClip positive delta
    const tl = new Timeline(480, 48_000.0, 120.0);
    const trk = tl.addTrack("M", TrackKind.Midi, PlacementPolicy.Layered);
    const sId = tl.registerSource(midiSource(new MidiClip(480n, [new NoteEvent(0n, 480n, 0, 60, 100)])));
    assert.equal(tl.sources().length, 1);
    assert.equal(tl.getTrack(trk)?.name, "M");
    assert.equal(tl.getTrack(999n), undefined);
    assert.equal(tl.getSource(999n), undefined);

    const cId = tl.placeClip(trk, sId, 0n, 480n, 0n, 1.0);
    tl.setClipLoop(trk, cId, true, 0n, 240n);
    const [lId, rId] = tl.splitClip(trk, cId, 300n);
    tl.trimClip(trk, rId, 360n, 120n);
    tl.slipClip(trk, lId, 60n);
    assert.equal(tl.totalClips(), 2);

    // Transport locateTick before LoopWrap at f===0 and multi-wrap fullWraps > 0
    const tlWrap = new Timeline(32_767, 8_000.0, 400.0);
    const wTrk = tlWrap.addTrack("Wrap", TrackKind.Midi, PlacementPolicy.NonOverlapping);
    const wAud = tlWrap.addTrack("WrapAud", TrackKind.Audio, PlacementPolicy.NonOverlapping);
    const wSrc = tlWrap.registerSource(
      midiSource(new MidiClip(200n, [new NoteEvent(0n, 200n, 0, 60, 100)])),
    );
    const waSrc = tlWrap.registerSource(
      audioSource(AudioClip.silence(200n, 1_000n, 8_000.0, 1)),
    );
    const wc = tlWrap.placeClip(wTrk, wSrc, 0n, 200n, 0n, 1.0);
    tlWrap.setClipLoop(wTrk, wc, true, 0n, 100n);
    tlWrap.placeClip(wAud, waSrc, 0n, 200n, 0n, 1.0);
    tlWrap.transport.setLoopRegion(0n, 50n);
    tlWrap.transport.setLoopEnabled(true);
    // Locate past loopEnd to trigger f === 0 exact wrap branch, plus fullWraps in single frame!
    tlWrap.transport.locateTick(75n);
    tlWrap.transport.setState(TransportState.Playing);
    const wrapEvents = tlWrap.scheduleBlock(4);
    assert.ok(wrapEvents.some((e) => e.kind.type === "LoopWrap" && e.sampleOffset === 0));
    assert.ok(wrapEvents.some((e) => e.kind.type === "NoteOff"));

    // Mid-note locateTick + muted clip + muted track + near-constant LinearRamp TempoMap
    const tmNearConst = TempoMap.fromPoints([
      new TempoPoint(0n, 120.0, TempoCurve.LinearRamp),
      new TempoPoint(960n, 120.0000001, TempoCurve.Constant),
    ]);
    assert.ok(tmNearConst.tickToSeconds(480n, 480) > 0);
    assert.equal(tmNearConst.tickToSeconds(0n, 480), 0);

    const tlMid = new Timeline(480, 48_000.0, 120.0);
    const mTrk1 = tlMid.addTrack("Mid", TrackKind.Midi, PlacementPolicy.NonOverlapping);
    const mTrk2 = tlMid.addTrack("Muted", TrackKind.Midi, PlacementPolicy.NonOverlapping);
    const ms = tlMid.registerSource(
      midiSource(new MidiClip(480n, [new NoteEvent(0n, 200n, 0, 60, 100)])),
    );
    tlMid.placeClip(mTrk1, ms, 0n, 480n, 0n, 1.0);
    tlMid.placeClip(mTrk2, ms, 0n, 480n, 0n, 1.0);
    tlMid.setTrackMute(mTrk2, true);
    tlMid.transport.locateTick(50n);
    tlMid.transport.setState(TransportState.Playing);
    const midEvs = tlMid.scheduleBlock(12_000);
    assert.equal(midEvs.length, 1);
    assert.equal(midEvs[0].kind.type, "NoteOff");
    assert.equal(midEvs[0].tick, 200n);
  });
});
