import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  AudioBlock,
  AutomationCurve,
  AutomationLane,
  AuxSend,
  ChannelStrip,
  channelPanGain,
  constantPowerGains,
  dbToLinear,
  defaultSafetyLimiterConfig,
  linearToDb,
  MeterDetector,
  SafetyLimiter,
  SoloMode,
  StudioMixer,
} from "../src/index.js";

describe("daw-mixer unit tests", () => {
  it("AudioBlock interleaved roundtrips, clone, equals, sanitize, and constant-power pan energy", () => {
    const blk = AudioBlock.fromChannels(48_000.0, [
      new Float64Array([0.5, -0.5]),
      new Float64Array([0.25, -0.25]),
    ]);
    assert.equal(blk.channels, 2);
    assert.equal(blk.frames, 2);
    assert.equal(blk.sampleRateHz, 48_000.0);
    assert.equal(blk.sampleCount, 4);

    const f32 = new Float32Array(4);
    blk.toInterleavedF32(f32);
    assert.deepEqual(Array.from(f32), [0.5, 0.25, -0.5, -0.25]);

    const recovered = AudioBlock.fromInterleavedF32(2, 2, 48_000.0, f32);
    assert.equal(recovered.equals(blk), true);

    const f64 = new Float64Array(4);
    blk.toInterleavedF64(f64);
    assert.deepEqual(Array.from(f64), [0.5, 0.25, -0.5, -0.25]);
    const rec64 = AudioBlock.fromInterleavedF64(2, 2, 48_000.0, f64);
    assert.equal(rec64.equals(blk), true);

    const f32Finite = new Float32Array(4);
    blk.toInterleavedF32Finite(f32Finite);
    assert.deepEqual(Array.from(f32Finite), [0.5, 0.25, -0.5, -0.25]);

    const i16 = new Int16Array(4);
    blk.toInterleavedI16(i16);
    assert.equal(i16[0], 16384);
    assert.equal(i16[2], -16384);

    const cloned = blk.clone();
    assert.equal(cloned.equals(blk), true);
    cloned.channelMut(0)[0] = -0.0;
    cloned.sanitize();
    assert.equal(Object.is(cloned.channel(0)[0], 0.0), true);
    assert.equal(cloned.toChannels().length, 2);
    assert.equal(cloned.samples().length, 4);

    for (const p of [-1.0, -0.5, 0.0, 0.35, 1.0]) {
      const [l, r] = constantPowerGains(p);
      const energy = l * l + r * r;
      assert.ok(Math.abs(energy - 1.0) < 1e-12, `pan ${p} energy=${energy}`);
    }

    assert.equal(channelPanGain([0.8, 0.6], 0, 1), 1.0);
    assert.equal(channelPanGain([0.8, 0.6], 2, 3), Math.SQRT1_2);
  });

  it("ChannelStrip solo exclusive/multi with pre/post-fader sends and polarity invert", () => {
    const mixer = new StudioMixer(2, 4, 48_000.0, 3);
    assert.equal(mixer.channels, 2);
    assert.equal(mixer.frames, 4);
    assert.equal(mixer.sampleRateHz, 48_000.0);

    const s0 = new ChannelStrip(2);
    s0.setGainLinear(0.5);
    s0.setPan(-1.0); // hard left -> (1.0, 0.0)
    s0.addSend(new AuxSend(1, 0.25, true)); // pre-fader send

    const s1 = new ChannelStrip(2);
    s1.setGainLinear(1.0);
    s1.setPan(1.0); // hard right -> (0.0, 1.0)
    s1.addSend(AuxSend.fromDb(1, -6.020599913279624, false)); // ~0.5 post-fader send

    assert.equal(mixer.addStrip(s0), 0);
    assert.equal(mixer.addStrip(s1), 1);

    mixer.setStripSolo(0, true, SoloMode.Multi);
    const in0 = AudioBlock.fromChannels(48_000.0, [
      new Float64Array([1.0, 1.0, 1.0, 1.0]),
      new Float64Array([1.0, 1.0, 1.0, 1.0]),
    ]);
    const in1 = AudioBlock.fromChannels(48_000.0, [
      new Float64Array([1.0, 1.0, 1.0, 1.0]),
      new Float64Array([1.0, 1.0, 1.0, 1.0]),
    ]);

    const buses = mixer.processWithBusOutputs([in0, in1]);
    // Strip 0 soloed -> submix bus 2 receives s0 post-fader: 0.5 on L, 0.0 on R
    assert.ok(Math.abs(buses[2].channel(0)[0] - 0.5) < 1e-12);
    assert.equal(buses[2].channel(1)[0], 0.0);
    // Aux bus 1 gets s0 pre-fader (0.25 on both L & R), s1 post-fader silenced by solo
    assert.ok(Math.abs(buses[1].channel(0)[0] - 0.25) < 1e-12);
    assert.ok(Math.abs(buses[1].channel(1)[0] - 0.25) < 1e-12);

    // Exclusive solo on strip 1 automatically un-solos strip 0
    mixer.setStripSolo(1, true, SoloMode.Exclusive);
    assert.equal(mixer.strips[0].isSoloed, false);
    assert.equal(mixer.strips[1].isSoloed, true);

    // Multi-solo allows both strips
    mixer.setStripSolo(0, true, SoloMode.Multi);
    assert.equal(mixer.strips[0].isSoloed, true);
    assert.equal(mixer.strips[1].isSoloed, true);

    // Polarity invert and dB gain roundtrip
    const lin = dbToLinear(-6.0);
    const db = linearToDb(lin);
    assert.ok(Math.abs(db - -6.0) < 1e-12);

    const monoStrip = new ChannelStrip(0);
    monoStrip.setPolarityInvert(true);
    monoStrip.setPan(-1.0);
    const monoIn = AudioBlock.fromChannels(48_000.0, [new Float64Array([0.5, -0.25])]);
    const monoOut = new AudioBlock(1, 2, 48_000.0);
    monoStrip.processInto(monoIn, false, monoOut);
    assert.deepEqual(Array.from(monoOut.channel(0)), [-0.5, 0.25]);
  });

  it("AutomationLane supports Step, Linear, and Exponential curves and atomic renderBlock", () => {
    const emptyLane = new AutomationLane(0.25);
    assert.equal(emptyLane.defaultValue, 0.25);
    assert.equal(emptyLane.valueAtTime(1.0), 0.25);
    assert.equal(emptyLane.points.length, 0);

    const lane = new AutomationLane(0.0);
    lane.addPoint({ timeSeconds: 0.0, value: 0.0, curve: AutomationCurve.Linear });
    lane.addPoint({ timeSeconds: 0.5, value: 1.0, curve: AutomationCurve.Step });
    lane.addPoint({ timeSeconds: 1.0, value: 2.0, curve: AutomationCurve.Exponential });
    lane.addPoint({ timeSeconds: 2.0, value: 4.0, curve: AutomationCurve.Linear });

    assert.ok(Math.abs(lane.valueAtTime(0.25) - 0.5) < 1e-12);
    assert.ok(Math.abs(lane.valueAtTime(0.75) - 1.0) < 1e-12);
    const expMid = lane.valueAtTime(1.5);
    assert.ok(expMid > 2.0 && expMid < 3.0);
    assert.equal(lane.valueAtTime(5.0), 4.0);

    const block = new Float64Array(4);
    lane.renderBlock(0.0, 4.0, block);
    assert.ok(Math.abs(block[0] - 0.0) < 1e-12);
    assert.ok(Math.abs(block[1] - 0.5) < 1e-12);
    assert.ok(Math.abs(block[2] - 1.0) < 1e-12);
    assert.ok(Math.abs(block[3] - 1.0) < 1e-12);
  });

  it("MeterDetector detects inter-sample true peak and SafetyLimiter enforces ceiling", () => {
    const blk = AudioBlock.fromChannels(48_000.0, [
      new Float64Array([0.0, 0.95, 0.95, 0.0]),
      new Float64Array([0.0, 0.95, 0.95, 0.0]),
    ]);
    const snap = MeterDetector.measureBlock(blk);
    assert.ok(Math.abs(snap.samplePeak - 0.95) < 1e-12);
    assert.ok(snap.truePeak > 1.0, `expected truePeak > 1.0, got ${snap.truePeak}`);
    assert.ok(snap.truePeak >= snap.samplePeak);
    assert.ok(snap.truePeakDbfs > snap.samplePeakDbfs);

    const ceiling = dbToLinear(-1.0);
    const limiter = new SafetyLimiter(2, 48_000.0, {
      ceilingLinear: ceiling,
      lookaheadSeconds: 0.0,
      releaseSeconds: 0.05,
    });
    assert.equal(limiter.channels, 2);
    assert.equal(limiter.sampleRateHz, 48_000.0);
    assert.equal(limiter.ceilingLinear, ceiling);
    assert.equal(limiter.lookaheadFrames, 0);

    const tel = limiter.processBlock(blk);
    assert.ok(tel.outputPeak <= ceiling + 1e-12);
    const post = MeterDetector.measureBlock(blk);
    assert.ok(post.truePeak <= ceiling + 1e-9);

    limiter.reset();
    const defCfg = defaultSafetyLimiterConfig();
    const laLimiter = new SafetyLimiter(2, 48_000.0, defCfg);
    assert.ok(laLimiter.lookaheadFrames > 0);
  });

  it("StudioMixer handles diamond DAG, bus controls, bus limiters, and atomic cycle rejection", () => {
    const mixer = new StudioMixer(2, 4, 48_000.0, 4);
    mixer.setBusParent(3, 1);
    mixer.addBusSend(3, new AuxSend(2, 0.5, false));
    mixer.addBusSend(3, new AuxSend(2, 0.25, true));
    mixer.setBusGainDb(1, -3.0);
    mixer.setBusGainLinear(2, 0.8);
    mixer.setBusPan(1, -0.5);
    mixer.setBusPan(2, 0.5);
    mixer.setBusPolarityInvert(2, true);
    mixer.setBusMute(2, false);
    mixer.setBusLimiter(0, {
      ceilingLinear: 1.0,
      lookaheadSeconds: 0.0,
      releaseSeconds: 0.05,
    });
    assert.equal(mixer.topoOrder.length, 4);
    assert.ok(mixer.buses[0].limiter !== null);

    // Exercise Bus getters & equality
    const bus1 = mixer.buses[1];
    assert.ok(Math.abs(bus1.gainLinear - dbToLinear(-3.0)) < 1e-12);
    assert.equal(bus1.isMuted, false);
    assert.equal(bus1.isPolarityInverted, false);
    assert.equal(bus1.pan, -0.5);
    assert.equal(bus1.parentBus, 0);
    assert.equal(bus1.sends.length, 0);
    assert.equal(mixer.buses[3].sends.length, 2);
    assert.equal(bus1.equals(bus1.clone()), true);
    assert.equal(bus1.equals(mixer.buses[2]), false);
    assert.equal(bus1.equals(null), false);

    // Exercise ChannelStrip getters & StudioMixer strip/bus mutators
    const strip = new ChannelStrip(3);
    assert.equal(strip.gainLinear, 1.0);
    assert.equal(strip.isMuted, false);
    assert.equal(strip.isSoloed, false);
    assert.equal(strip.isPolarityInverted, false);
    assert.equal(strip.pan, 0.0);
    assert.equal(strip.targetBus, 3);
    assert.equal(strip.sends.length, 0);

    const idx = mixer.addStrip(strip);
    mixer.setStripGainLinear(idx, 0.9);
    mixer.setStripGainDb(idx, 0.0);
    mixer.setStripMute(idx, false);
    mixer.setStripPolarityInvert(idx, false);
    mixer.setStripPan(idx, 0.0);
    assert.equal(mixer.strip(idx).gainLinear, 1.0);

    const prevBuses = mixer.buses;
    const prevOrder = mixer.topoOrder;
    assert.throws(() => mixer.setBusParent(0, 3), { name: "CycleDetectedError" });
    assert.equal(mixer.buses.length, prevBuses.length);
    for (let i = 0; i < prevBuses.length; i++) {
      assert.equal(mixer.buses[i].equals(prevBuses[i]), true);
    }
    assert.deepEqual(mixer.topoOrder, prevOrder);

    const input = AudioBlock.fromChannels(48_000.0, [
      new Float64Array([0.5, 0.5, 0.5, 0.5]),
      new Float64Array([0.5, 0.5, 0.5, 0.5]),
    ]);
    const out = new AudioBlock(2, 4, 48_000.0);
    mixer.process([input], out);
    assert.ok(out.channel(0)[0] !== 0.0);

    // Detaching a bus parent, muting, and zeroing gain
    mixer.setBusParent(3, null);
    assert.equal(mixer.buses[3].parentBus, null);

    // Removing limiter & muting bus
    mixer.setBusLimiter(0, null);
    assert.equal(mixer.buses[0].limiter, null);
    mixer.setBusMute(0, true);
    mixer.process([input], out);
    assert.deepEqual(Array.from(out.channel(0)), [0, 0, 0, 0]);
  });

  it("covers AutomationLane boundary clamping, equal-value segments, and AuxSend equality", () => {
    const lane = AutomationLane.fromPoints(0.5, [
      { timeSeconds: 1.0, value: 2.0, curve: AutomationCurve.Step },
      { timeSeconds: 2.0, value: 2.0, curve: AutomationCurve.Linear },
      { timeSeconds: 3.0, value: 4.0, curve: AutomationCurve.Exponential },
    ]);
    // Before first point clamps to first point's value
    assert.equal(lane.valueAtTime(0.25), 2.0);
    // Equal-value segment returns v0 cleanly
    assert.equal(lane.valueAtTime(1.5), 2.0);
    // Exponential endpoints
    assert.equal(lane.valueAtTime(2.0), 2.0);
    assert.equal(lane.valueAtTime(3.0), 4.0);

    const a1 = new AuxSend(1, 0.5, true);
    const a2 = new AuxSend(1, 0.5, true);
    const a3 = new AuxSend(2, 0.5, false);
    assert.equal(a1.equals(a2), true);
    assert.equal(a1.equals(a3), false);
    assert.equal(a1.equals(null), false);

    // AudioBlock equals & channel strip silence path
    const b1 = new AudioBlock(2, 3, 48_000.0);
    const b2 = new AudioBlock(2, 3, 48_000.0);
    const b3 = new AudioBlock(1, 3, 48_000.0);
    const b4 = new AudioBlock(2, 3, 44_100.0);
    b1.channelMut(0)[0] = 0.25;
    assert.equal(b1.equals(b2), false);
    assert.equal(b1.equals(b3), false);
    assert.equal(b1.equals(b4), false);
    assert.equal(b1.equals(null), false);

    const silentStrip = new ChannelStrip(0);
    silentStrip.setMute(true);
    silentStrip.processInto(b1, false, b2);
    assert.deepEqual(Array.from(b2.channel(0)), [0, 0, 0]);
  });
});
