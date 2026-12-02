import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import * as dawMixer from "../src/index.js";
import {
  assertAudioBlock,
  assertFloat64Array,
  AudioBlock,
  AutomationCurve,
  AutomationLane,
  AuxSend,
  Bus,
  ChannelStrip,
  channelPanGain,
  checkedSampleCount,
  CheckedOverflowError,
  clampNumber,
  constantPowerGains,
  CycleDetectedError,
  dbToLinear,
  defaultSafetyLimiterConfig,
  DimensionMismatchError,
  F32_MAX,
  f64ToF32Audio,
  f64ToF32Finite,
  f64ToI16Pcm,
  flushDenormal,
  I16_MAX,
  I16_MIN,
  InvalidInputError,
  InvalidRoutingError,
  LimitExceededError,
  linearToDb,
  MAX_AUTOMATION_POINTS,
  MAX_AUTOMATION_SECONDS,
  MAX_BLOCK_FRAMES,
  MAX_BUSES,
  MAX_CHANNELS,
  MAX_GAIN_DB,
  MAX_GAIN_LINEAR,
  MAX_LOOKAHEAD_SECONDS,
  MAX_SAMPLE_RATE_HZ,
  MAX_SENDS,
  MAX_STRIPS,
  MeterDetector,
  MIN_GAIN_DB,
  MIN_RELEASE_SECONDS,
  MixerError,
  NonFiniteInputError,
  NonFiniteOutputError,
  NonMonotonicTimeError,
  OutOfRangeError,
  safeFormatValue,
  safeText,
  SafetyLimiter,
  SoloMode,
  StudioMixer,
  validateBoolean,
  validateRawFinite,
  ZeroDimensionError,
  ZeroDivisionError,
} from "../src/index.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const NON_FINITES = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY];

describe("Hostile inputs & DAW02 Zero-CVE security hardening", () => {
  it("CWE-20: rejects non-finite floats, out-of-range domains, and raw negative subnormals before FTZ", () => {
    for (const bad of NON_FINITES) {
      assert.throws(() => flushDenormal(bad), NonFiniteOutputError);
      assert.throws(() => new AudioBlock(2, 16, bad), NonFiniteInputError);
      assert.throws(
        () => AudioBlock.fromChannels(48_000.0, [new Float64Array([0.0, bad])]),
        NonFiniteInputError
      );
      assert.throws(
        () => AudioBlock.fromInterleavedF64(1, 2, 48_000.0, new Float64Array([0.1, bad])),
        NonFiniteInputError
      );
      assert.throws(
        () => AudioBlock.fromInterleavedF32(1, 2, 48_000.0, new Float32Array([0.0, bad])),
        NonFiniteInputError
      );
      assert.throws(() => dbToLinear(bad), NonFiniteInputError);
      assert.throws(() => linearToDb(bad), NonFiniteInputError);
      assert.throws(() => constantPowerGains(bad), NonFiniteInputError);
      assert.throws(() => new AutomationLane(bad), NonFiniteInputError);
      assert.throws(
        () =>
          new SafetyLimiter(2, 48_000.0, {
            ceilingLinear: bad,
            lookaheadSeconds: 0.0,
            releaseSeconds: 0.05,
          }),
        NonFiniteInputError
      );
      assert.throws(() => f64ToF32Audio(bad), NonFiniteInputError);
      assert.throws(() => f64ToF32Finite(bad), NonFiniteInputError);
      assert.throws(() => f64ToI16Pcm(bad), NonFiniteInputError);
    }

    // Subnormals and -0.0 flush to canonical +0.0
    const subnormals = new Float64Array([-0.0, 1.0e-310, -1.0e-310, 1.0e-35, -1.0e-35]);
    for (const s of subnormals) {
      assert.equal(Object.is(flushDenormal(s), 0.0), true);
    }
    const blk = AudioBlock.fromChannels(48_000.0, [subnormals]);
    for (const v of blk.samples()) {
      assert.equal(Object.is(v, 0.0), true);
    }

    // CRITICAL: raw numeric bounds checked BEFORE FTZ flushing (-5e-324 rejected on [0.0, ...] & (0.0, ...])
    const negTiny = -5e-324;
    assert.throws(() => new ChannelStrip(0).setGainLinear(negTiny), OutOfRangeError);
    assert.throws(() => linearToDb(negTiny), OutOfRangeError);
    assert.throws(() => new AuxSend(0, negTiny, false), OutOfRangeError);
    assert.throws(
      () =>
        AutomationLane.fromPoints(0.0, [
          { timeSeconds: negTiny, value: 1.0, curve: AutomationCurve.Linear },
        ]),
      OutOfRangeError
    );
    assert.throws(() => new AutomationLane(0.0).valueAtTime(negTiny), OutOfRangeError);
    assert.throws(
      () => new AutomationLane(0.0).renderBlock(negTiny, 48_000.0, new Float64Array(4)),
      OutOfRangeError
    );
    assert.throws(
      () =>
        new SafetyLimiter(2, 48_000.0, {
          ceilingLinear: negTiny,
          lookaheadSeconds: 0.0,
          releaseSeconds: 0.05,
        }),
      OutOfRangeError
    );
    assert.throws(
      () =>
        new SafetyLimiter(2, 48_000.0, {
          ceilingLinear: 5e-324,
          lookaheadSeconds: 0.0,
          releaseSeconds: 0.05,
        }),
      OutOfRangeError
    );
    assert.throws(
      () =>
        new SafetyLimiter(2, 48_000.0, {
          ceilingLinear: 1.0,
          lookaheadSeconds: negTiny,
          releaseSeconds: 0.05,
        }),
      OutOfRangeError
    );
    assert.throws(() => new AudioBlock(1, 1, negTiny), OutOfRangeError);

    // Decreasing subnormal timestamps (1e-32 -> 5e-324) rejected before FTZ canonicalization
    assert.throws(
      () =>
        AutomationLane.fromPoints(0.0, [
          { timeSeconds: 1e-32, value: 0.0, curve: AutomationCurve.Linear },
          { timeSeconds: 5e-324, value: 1.0, curve: AutomationCurve.Linear },
        ]),
      NonMonotonicTimeError
    );

    // Out-of-range domain parameters
    assert.throws(() => dbToLinear(MIN_GAIN_DB - 0.1), OutOfRangeError);
    assert.throws(() => dbToLinear(MAX_GAIN_DB + 0.1), OutOfRangeError);
    assert.throws(() => constantPowerGains(-1.001), OutOfRangeError);
    assert.throws(() => constantPowerGains(1.001), OutOfRangeError);
    assert.throws(
      () =>
        new SafetyLimiter(2, 48_000.0, {
          ceilingLinear: 0.0,
          lookaheadSeconds: 0.0,
          releaseSeconds: 0.05,
        }),
      OutOfRangeError
    );
    assert.throws(
      () =>
        new SafetyLimiter(2, 48_000.0, {
          ceilingLinear: 1.0,
          lookaheadSeconds: 0.0,
          releaseSeconds: MIN_RELEASE_SECONDS * 0.5,
        }),
      OutOfRangeError
    );
    assert.throws(
      () =>
        AutomationLane.fromPoints(0.0, [
          { timeSeconds: 1.0, value: 0.0, curve: AutomationCurve.Linear },
          { timeSeconds: 0.999, value: 1.0, curve: AutomationCurve.Linear },
        ]),
      (err: unknown) => err instanceof NonMonotonicTimeError && err.index === 1
    );
    assert.throws(
      () => new AutomationLane(0.0).valueAtTime(MAX_AUTOMATION_SECONDS + 1.0),
      OutOfRangeError
    );
  });

  it("CWE-369: rejects zero divisors and zero dimensions cleanly", () => {
    assert.throws(() => new AudioBlock(2, 16, 0.0), ZeroDivisionError);
    assert.throws(() => new AudioBlock(0, 16, 48_000.0), ZeroDimensionError);
    assert.throws(() => new AudioBlock(2, 0, 48_000.0), ZeroDimensionError);
    assert.throws(() => linearToDb(0.0), ZeroDivisionError);
    assert.throws(() => linearToDb(5e-324), ZeroDivisionError);

    // Equal timestamps in AutomationLane (dt == 0.0) must not divide by zero or emit NaN
    const lane = AutomationLane.fromPoints(0.0, [
      { timeSeconds: 0.5, value: 0.2, curve: AutomationCurve.Linear },
      { timeSeconds: 0.5, value: 0.8, curve: AutomationCurve.Exponential },
      { timeSeconds: 1.0, value: 1.0, curve: AutomationCurve.Linear },
    ]);
    assert.ok(Math.abs(lane.valueAtTime(0.5) - 0.8) < 1e-12);
  });

  it("CWE-190: enforces Number.isSafeInteger and overflow-safe automation & RMS", () => {
    assert.equal(checkedSampleCount(MAX_CHANNELS, MAX_BLOCK_FRAMES), 1_048_576);
    assert.throws(() => checkedSampleCount(1e100, 2), OutOfRangeError);
    assert.throws(() => checkedSampleCount(Number.MAX_SAFE_INTEGER + 1, 2), OutOfRangeError);
    assert.throws(() => checkedSampleCount(1.5, 2), OutOfRangeError);
    assert.throws(() => checkedSampleCount(-1, 2), OutOfRangeError);

    // Opposite extreme finite automation endpoints must not overflow (v1 - v0)
    const lane = AutomationLane.fromPoints(0.0, [
      { timeSeconds: 0.0, value: -Number.MAX_VALUE, curve: AutomationCurve.Linear },
      { timeSeconds: 1.0, value: Number.MAX_VALUE, curve: AutomationCurve.Linear },
    ]);
    const mid = lane.valueAtTime(0.5);
    assert.equal(Number.isFinite(mid), true);

    // Overflow-safe RMS on large finite samples (1e200 * 1e200 would overflow raw f64)
    const big = AudioBlock.fromChannels(48_000.0, [new Float64Array([1.0e200, -1.0e200])]);
    const snap = MeterDetector.measureBlock(big);
    assert.equal(Number.isFinite(snap.rms), true);
    assert.ok(Math.abs(snap.rms - 1.0e200) / 1.0e200 < 1e-12);
  });

  it("CWE-400: enforces all resource limits", () => {
    assert.throws(() => new AudioBlock(MAX_CHANNELS + 1, 16, 48_000.0), LimitExceededError);
    assert.throws(() => new AudioBlock(2, MAX_BLOCK_FRAMES + 1, 48_000.0), LimitExceededError);
    assert.throws(() => new AudioBlock(2, 16, MAX_SAMPLE_RATE_HZ + 1.0), OutOfRangeError);
    assert.throws(() => new StudioMixer(2, 16, 48_000.0, MAX_BUSES + 1), LimitExceededError);
    assert.throws(() => new StudioMixer(2, 16, 48_000.0, 0), OutOfRangeError);
    assert.throws(
      () =>
        new SafetyLimiter(2, 48_000.0, {
          ceilingLinear: 1.0,
          lookaheadSeconds: MAX_LOOKAHEAD_SECONDS + 0.001,
          releaseSeconds: 0.05,
        }),
      OutOfRangeError
    );

    const mixer = new StudioMixer(1, 4, 48_000.0, 2);
    for (let i = 0; i < MAX_STRIPS; i++) {
      mixer.addStrip(new ChannelStrip(0));
    }
    assert.throws(() => mixer.addStrip(new ChannelStrip(0)), LimitExceededError);

    const mixer2 = new StudioMixer(1, 4, 48_000.0, 2);
    mixer2.addStrip(new ChannelStrip(0));
    for (let i = 0; i < MAX_SENDS; i++) {
      mixer2.addStripSend(0, new AuxSend(1, 0.1, false));
    }
    assert.throws(() => mixer2.addStripSend(0, new AuxSend(1, 0.1, false)), LimitExceededError);

    const pts = [];
    for (let i = 0; i < MAX_AUTOMATION_POINTS; i++) {
      pts.push({
        timeSeconds: i * 0.001,
        value: 0.5,
        curve: AutomationCurve.Linear,
      });
    }
    const lane = AutomationLane.fromPoints(0.0, pts);
    assert.throws(
      () =>
        lane.addPoint({
          timeSeconds: 100.0,
          value: 1.0,
          curve: AutomationCurve.Linear,
        }),
      LimitExceededError
    );
  });

  it("CWE-674 / CWE-835: rejects routing cycles atomically and processes 32-bus chain iteratively", () => {
    const mixer = new StudioMixer(2, 4, 48_000.0, MAX_BUSES);
    for (let b = 1; b < MAX_BUSES; b++) {
      mixer.setBusParent(b, b - 1);
    }
    assert.equal(mixer.topoOrder.length, MAX_BUSES);

    assert.throws(() => mixer.setBusParent(5, 5), CycleDetectedError);
    assert.throws(() => mixer.addBusSend(5, new AuxSend(5, 0.5, false)), CycleDetectedError);

    const prevBuses = mixer.buses;
    const prevOrder = mixer.topoOrder;
    assert.throws(() => mixer.setBusParent(0, MAX_BUSES - 1), CycleDetectedError);
    assert.throws(() => mixer.addBusSend(1, new AuxSend(10, 0.5, true)), CycleDetectedError);
    for (let i = 0; i < prevBuses.length; i++) {
      assert.equal(mixer.buses[i].equals(prevBuses[i]), true);
    }
    assert.deepEqual(mixer.topoOrder, prevOrder);

    const strip = new ChannelStrip(MAX_BUSES - 1);
    strip.setGainLinear(1.0);
    strip.setPan(-1.0);
    mixer.addStrip(strip);
    const input = AudioBlock.fromChannels(48_000.0, [
      new Float64Array([0.5, 0.5, 0.5, 0.5]),
      new Float64Array([0.5, 0.5, 0.5, 0.5]),
    ]);
    const out = new AudioBlock(2, 4, 48_000.0);
    mixer.process([input], out);
    assert.ok(out.channel(0)[0] > 0.0);
    assert.equal(Number.isFinite(out.channel(0)[0]), true);
  });

  it("CWE-681: safe narrowing clamps f32/i16 and canonicalizes -0", () => {
    const fPos = f64ToF32Finite(1.0e300);
    assert.equal(Number.isFinite(fPos), true);
    assert.equal(fPos, F32_MAX);
    const fNeg = f64ToF32Finite(-1.0e300);
    assert.equal(Number.isFinite(fNeg), true);
    assert.equal(fNeg, -F32_MAX);

    assert.equal(f64ToF32Audio(10.0), 1.0);
    assert.equal(f64ToF32Audio(-10.0), -1.0);
    assert.equal(Object.is(f64ToF32Audio(-0.0), 0.0), true);

    assert.equal(f64ToI16Pcm(100.0), I16_MAX);
    assert.equal(f64ToI16Pcm(-100.0), I16_MIN);
    assert.equal(f64ToI16Pcm(1.0), 32_767);
    assert.equal(f64ToI16Pcm(-1.0), -32_768);
    assert.equal(Object.is(f64ToI16Pcm(-0.0), 0), true);
    assert.equal(Object.is(f64ToI16Pcm(-1e-10), 0), true);
  });

  it("rejects aliased channel buffers, input===output aliasing, DataView, Symbol, null-proto, and throwing toString", () => {
    // Aliased channel buffers in fromChannels (same Float64Array and overlapping subarray)
    const chShared = new Float64Array([0.1, 0.2, 0.3, 0.4]);
    assert.throws(() => AudioBlock.fromChannels(48_000.0, [chShared, chShared]), InvalidInputError);
    const arena = new Float64Array(6);
    const viewA = arena.subarray(0, 4);
    const viewB = arena.subarray(2, 6);
    assert.throws(() => AudioBlock.fromChannels(48_000.0, [viewA, viewB]), InvalidInputError);

    // input === output aliasing rejected
    const blk = new AudioBlock(2, 4, 48_000.0);
    assert.throws(() => blk.copyFrom(blk), InvalidInputError);
    assert.throws(() => blk.accumulateFrom(blk, 1.0), InvalidInputError);
    assert.throws(() => new ChannelStrip(0).processInto(blk, false, blk), InvalidInputError);

    const mixer = new StudioMixer(2, 4, 48_000.0, 2);
    mixer.addStrip(new ChannelStrip(0));
    assert.throws(() => mixer.process([blk], blk), InvalidInputError);

    // DataView, BigInt64Array, plain arrays, null/undefined rejected
    const dv = new DataView(new ArrayBuffer(16));
    assert.throws(
      () => AudioBlock.fromInterleavedF64(1, 2, 48_000.0, dv as unknown as Float64Array),
      InvalidInputError
    );
    assert.throws(
      () => AudioBlock.fromInterleavedF32(1, 2, 48_000.0, dv as unknown as Float32Array),
      InvalidInputError
    );
    assert.throws(
      () => blk.toInterleavedF64(dv as unknown as Float64Array),
      InvalidInputError
    );
    assert.throws(
      () => blk.toInterleavedI16(new BigInt64Array(8) as unknown as Int16Array),
      InvalidInputError
    );
    assert.throws(
      () => new AutomationLane(0.0).renderBlock(0.0, 48_000.0, [0, 0, 0, 0] as unknown as Float64Array),
      InvalidInputError
    );

    // Hostile value formatting (Symbol, Object.create(null), throwing toString)
    const sym = Symbol("bad");
    const nullProto = Object.create(null);
    const throwingObj = {
      toString() {
        throw new Error("boom");
      },
    };
    for (const hostile of [sym, nullProto, throwingObj]) {
      assert.equal(typeof safeFormatValue(hostile), "string");
      assert.throws(() => new AudioBlock(hostile as number, 4, 48_000.0), MixerError);
      assert.throws(() => AudioBlock.fromChannels(48_000.0, hostile as Float64Array[]), InvalidInputError);
      assert.throws(() => mixer.setStripSolo(0, true, hostile as SoloMode), InvalidInputError);
    }

    // CWE-1321: prototype pollution payload in config/point objects does not pollute Object.prototype
    const payload = JSON.parse('{"timeSeconds":0.5,"value":1.0,"curve":"Linear","__proto__":{"pollutedMixer":true}}');
    const lane = AutomationLane.fromPoints(0.0, [payload]);
    assert.equal(lane.valueAtTime(0.5), 1.0);
    assert.equal(({} as { pollutedMixer?: boolean }).pollutedMixer, undefined);
  });

  it("atomic error paths never partially mutate caller buffers or mixer state", () => {
    const dst = AudioBlock.fromChannels(48_000.0, [new Float64Array([1.0, 2.0])]);
    const overflowSrc = AudioBlock.fromChannels(48_000.0, [new Float64Array([1.0, Number.MAX_VALUE])]);
    assert.throws(() => dst.accumulateFrom(overflowSrc, 2.0), NonFiniteOutputError);
    assert.deepEqual(Array.from(dst.channel(0)), [1.0, 2.0]);

    const blk = AudioBlock.fromChannels(48_000.0, [new Float64Array([0.5, -0.5])]);
    const f32Out = new Float32Array([0.75, 0.75, 0.75]);
    assert.throws(() => blk.toInterleavedF32(f32Out), DimensionMismatchError);
    assert.deepEqual(Array.from(f32Out), [0.75, 0.75, 0.75]);

    const i16Out = new Int16Array([1234, 1234, 1234]);
    assert.throws(() => blk.toInterleavedI16(i16Out), DimensionMismatchError);
    assert.deepEqual(Array.from(i16Out), [1234, 1234, 1234]);

    const lane = new AutomationLane(0.5);
    const autoOut = new Float64Array([99.0, 99.0, 99.0, 99.0]);
    assert.throws(() => lane.renderBlock(Number.NaN, 48_000.0, autoOut), NonFiniteInputError);
    assert.deepEqual(Array.from(autoOut), [99.0, 99.0, 99.0, 99.0]);

    const mixer = new StudioMixer(2, 4, 48_000.0, 2);
    const s0 = new ChannelStrip(0);
    s0.setGainLinear(MAX_GAIN_LINEAR);
    mixer.addStrip(s0);
    const badInput = AudioBlock.fromChannels(48_000.0, [
      new Float64Array([Number.MAX_VALUE, Number.MAX_VALUE, Number.MAX_VALUE, Number.MAX_VALUE]),
      new Float64Array([0, 0, 0, 0]),
    ]);
    const masterOut = AudioBlock.fromChannels(48_000.0, [
      new Float64Array([0.42, 0.42, 0.42, 0.42]),
      new Float64Array([-0.42, -0.42, -0.42, -0.42]),
    ]);
    const snapshot = masterOut.clone();
    assert.throws(() => mixer.process([badInput], masterOut), NonFiniteOutputError);
    assert.equal(masterOut.equals(snapshot), true);

    assert.throws(() => mixer.setStripTargetBus(0, 2), InvalidRoutingError);
    assert.throws(() => mixer.addStripSend(0, new AuxSend(2, 0.5, false)), InvalidRoutingError);

    // Additional dimension/routing/structural error paths
    assert.throws(() => new AuxSend(MAX_BUSES, 0.5, false), InvalidRoutingError);
    assert.throws(() => new ChannelStrip(MAX_BUSES), InvalidRoutingError);
    assert.throws(() => new ChannelStrip(0).setTargetBus(MAX_BUSES), InvalidRoutingError);
    assert.throws(() => new ChannelStrip(0).addSend(null as unknown as AuxSend), InvalidInputError);
    const fullStrip = new ChannelStrip(0);
    for (let i = 0; i < MAX_SENDS; i++) {
      fullStrip.addSend(new AuxSend(0, 0.1, false));
    }
    assert.throws(() => fullStrip.addSend(new AuxSend(0, 0.1, false)), LimitExceededError);

    assert.throws(() => AudioBlock.fromChannels(48_000.0, []), ZeroDimensionError);
    assert.throws(
      () => AudioBlock.fromChannels(48_000.0, [new Float64Array([1, 2]), new Float64Array([1])]),
      DimensionMismatchError
    );
    assert.throws(
      () => AudioBlock.fromInterleavedF64(2, 2, 48_000.0, new Float64Array(3)),
      DimensionMismatchError
    );
    assert.throws(
      () => AudioBlock.fromInterleavedF32(2, 2, 48_000.0, new Float32Array(3)),
      DimensionMismatchError
    );
    assert.throws(() => blk.toInterleavedF64(new Float64Array(3)), DimensionMismatchError);
    assert.throws(() => blk.toInterleavedF32Finite(new Float32Array(3)), DimensionMismatchError);
    assert.throws(() => blk.channel(5), OutOfRangeError);
    assert.throws(() => blk.channelMut(5), OutOfRangeError);
    assert.throws(() => blk.checkCompatible(new AudioBlock(1, 2, 44_100.0)), DimensionMismatchError);
    assert.throws(() => blk.checkCompatible(new AudioBlock(2, 2, 48_000.0)), DimensionMismatchError);
    assert.throws(() => blk.checkCompatible(new AudioBlock(1, 3, 48_000.0)), DimensionMismatchError);
    blk.channelMut(0)[0] = Number.NaN;
    assert.throws(() => blk.sanitize(), NonFiniteOutputError);
    assert.throws(() => blk.toInterleavedF64(new Float64Array(2)), NonFiniteOutputError);

    assert.throws(() => mixer.strip(99), OutOfRangeError);
    assert.throws(() => mixer.addStrip(null as unknown as ChannelStrip), InvalidInputError);
    assert.throws(() => mixer.setBusParent(0, undefined as unknown as number), InvalidRoutingError);
    assert.throws(() => mixer.addBusSend(0, null as unknown as AuxSend), InvalidInputError);
    assert.throws(() => mixer.process(null as unknown as AudioBlock[], masterOut), InvalidInputError);
    assert.throws(() => mixer.process([], masterOut), DimensionMismatchError);
    assert.throws(() => mixer.processWithBusOutputs(null as unknown as AudioBlock[]), InvalidInputError);
    assert.throws(
      () => mixer.processWithBusOutputs([new AudioBlock(2, 4, 44_100.0)]),
      DimensionMismatchError
    );

    assert.throws(() => AutomationLane.fromPoints(0.0, null as unknown as []), InvalidInputError);
    assert.throws(
      () => AutomationLane.fromPoints(0.0, [null as unknown as { timeSeconds: number; value: number; curve: AutomationCurve }]),
      InvalidInputError
    );
    assert.throws(
      () =>
        AutomationLane.fromPoints(0.0, [
          { timeSeconds: 0.0, value: 0.0, curve: "InvalidCurve" as AutomationCurve },
        ]),
      InvalidInputError
    );
    assert.throws(
      () =>
        new SafetyLimiter(2, 48_000.0, null as unknown as {
          ceilingLinear: number;
          lookaheadSeconds: number;
          releaseSeconds: number;
        }),
      InvalidInputError
    );
    const lim = new SafetyLimiter(2, 48_000.0);
    assert.throws(() => lim.processBlock(new AudioBlock(1, 4, 48_000.0)), DimensionMismatchError);
    assert.throws(() => lim.processBlock(new AudioBlock(2, 4, 44_100.0)), DimensionMismatchError);
  });

  it("Round-1 Zero-CVE regressions: #private encapsulation, CWE-1321, safeText, spoofed typed arrays, and B2 bounds", () => {
    // 1. A1: ES2022 #private encapsulation & no exposed internal methods on class/prototype
    assert.equal("assertDisjointFrom" in AudioBlock.prototype, false);
    assert.equal("applyBusStage" in StudioMixer, false);
    assert.equal("kahnToposort" in StudioMixer, false);
    assert.equal("validateBlockGeometry" in StudioMixer.prototype, false);
    assert.equal("validateBusIndex" in StudioMixer.prototype, false);
    assert.equal("validateStripIndex" in StudioMixer.prototype, false);
    assert.equal("evaluateUnboundedUpper" in AutomationLane.prototype, false);

    const blk = new AudioBlock(2, 4, 48_000.0);
    const send = new AuxSend(0, 0.5, false);
    const strip = new ChannelStrip(0);
    const lane = AutomationLane.fromPoints(0.0, [
      { timeSeconds: 0.0, value: 0.5, curve: AutomationCurve.Linear },
    ]);
    const limiter = new SafetyLimiter(2, 48_000.0);
    const bus = new Bus(null);
    const mixer = new StudioMixer(2, 4, 48_000.0, 2);

    for (const inst of [blk, send, strip, lane, limiter, bus, mixer]) {
      const underscoreProps = Object.getOwnPropertyNames(inst).filter((k) => k.startsWith("_"));
      assert.deepEqual(underscoreProps, []);
    }

    // Immutable value types are frozen
    assert.equal(Object.isFrozen(send), true);
    assert.throws(() => {
      (send as unknown as { busIndex: number }).busIndex = 99;
    }, TypeError);
    assert.equal(Object.isFrozen(lane.points[0]), true);
    assert.equal(Object.isFrozen(defaultSafetyLimiterConfig()), true);
    const snap = MeterDetector.measureBlock(blk);
    assert.equal(Object.isFrozen(snap), true);
    const tel = limiter.processBlock(blk);
    assert.equal(Object.isFrozen(tel), true);

    // Spoofed Object.create(Class.prototype) fails closed
    const fakeBlk = Object.create(AudioBlock.prototype) as AudioBlock;
    const fakeStrip = Object.create(ChannelStrip.prototype) as ChannelStrip;
    const fakeSend = Object.create(AuxSend.prototype) as AuxSend;
    const fakeBus = Object.create(Bus.prototype) as Bus;
    assert.equal(blk.equals(fakeBlk), false);
    assert.equal(send.equals(fakeSend), false);
    assert.equal(bus.equals(fakeBus), false);
    assert.throws(() => assertAudioBlock(fakeBlk, "fake"), InvalidInputError);
    assert.throws(() => mixer.addStrip(fakeStrip), InvalidInputError);
    assert.throws(() => strip.addSend(fakeSend), InvalidInputError);
    assert.throws(() => mixer.addBusSend(0, fakeSend), InvalidInputError);

    // 2. A2: Object.prototype pollution (CWE-1321) fails closed on SafetyLimiter & AutomationLane
    const proto = Object.prototype as Record<string, unknown>;
    try {
      proto.ceilingLinear = 1.0;
      proto.lookaheadSeconds = 0.0;
      proto.releaseSeconds = 0.05;
      proto.timeSeconds = 0.0;
      proto.value = 1.0;
      proto.curve = AutomationCurve.Linear;

      assert.throws(() => new SafetyLimiter(2, 48_000.0, {} as never), NonFiniteInputError);
      assert.throws(() => AutomationLane.fromPoints(0.0, [{} as never]), NonFiniteInputError);
      assert.throws(() => new AutomationLane(0.0).addPoint({} as never), NonFiniteInputError);
    } finally {
      delete proto.ceilingLinear;
      delete proto.lookaheadSeconds;
      delete proto.releaseSeconds;
      delete proto.timeSeconds;
      delete proto.value;
      delete proto.curve;
    }

    // 3. A3: safeText, error constructors with Symbol/null/throwing toString, and prototype-spoofed typed arrays
    assert.equal(safeText("hello"), "hello");
    const sym = Symbol("bad");
    const nullProto = Object.create(null);
    const throwingObj = {
      toString() {
        throw new Error("boom");
      },
    };
    for (const hostile of [sym, nullProto, throwingObj, null, undefined]) {
      const s = safeText(hostile);
      assert.equal(typeof s, "string");
      const h = hostile as unknown as string;
      const hn = hostile as unknown as number;
      assert.equal(new MixerError("InvalidInput", h).name, "MixerError");
      assert.equal(new NonFiniteInputError(h).name, "NonFiniteInputError");
      assert.equal(new OutOfRangeError(h, h).name, "OutOfRangeError");
      assert.equal(new ZeroDivisionError(h).name, "ZeroDivisionError");
      assert.equal(new ZeroDimensionError(h).name, "ZeroDimensionError");
      assert.equal(new LimitExceededError(h, hn, hn).name, "LimitExceededError");
      assert.equal(new CheckedOverflowError(h).name, "CheckedOverflowError");
      assert.equal(new DimensionMismatchError(h, h).name, "DimensionMismatchError");
      assert.equal(new NonMonotonicTimeError(hn).name, "NonMonotonicTimeError");
      assert.equal(new CycleDetectedError(hn, hn).name, "CycleDetectedError");
      assert.equal(new InvalidRoutingError(h).name, "InvalidRoutingError");
      assert.equal(new InvalidInputError(h).name, "InvalidInputError");
      assert.throws(() => validateRawFinite(h, Number.NaN), NonFiniteInputError);
      assert.throws(() => validateBoolean(h, 123), InvalidInputError);
      assert.throws(() => assertFloat64Array(null, h), InvalidInputError);
      assert.throws(() => assertAudioBlock(null, h), InvalidInputError);
    }

    const spoofF64FromArr = Object.setPrototypeOf([0.1, 0.2], Float64Array.prototype) as Float64Array;
    const spoofF64FromF32 = Object.setPrototypeOf(
      new Float32Array(2),
      Float64Array.prototype
    ) as unknown as Float64Array;
    const spoofF32FromArr = Object.setPrototypeOf([0.1, 0.2], Float32Array.prototype) as Float32Array;
    const spoofI16FromArr = Object.setPrototypeOf([1, 2], Int16Array.prototype) as Int16Array;

    for (const spoofF64 of [spoofF64FromArr, spoofF64FromF32]) {
      assert.throws(() => assertFloat64Array(spoofF64, "spoof"), InvalidInputError);
      assert.throws(() => AudioBlock.fromChannels(48_000.0, [spoofF64]), InvalidInputError);
      assert.throws(
        () => AudioBlock.fromInterleavedF64(1, 2, 48_000.0, spoofF64),
        InvalidInputError
      );
      assert.throws(() => new AudioBlock(1, 2, 48_000.0).toInterleavedF64(spoofF64), InvalidInputError);
      assert.throws(() => lane.renderBlock(0.0, 48_000.0, spoofF64), InvalidInputError);
    }
    assert.throws(
      () => AudioBlock.fromInterleavedF32(1, 2, 48_000.0, spoofF32FromArr),
      InvalidInputError
    );
    assert.throws(
      () => new AudioBlock(1, 2, 48_000.0).toInterleavedF32(spoofF32FromArr),
      InvalidInputError
    );
    assert.throws(
      () => new AudioBlock(1, 2, 48_000.0).toInterleavedF32Finite(spoofF32FromArr),
      InvalidInputError
    );
    assert.throws(
      () => new AudioBlock(1, 2, 48_000.0).toInterleavedI16(spoofI16FromArr),
      InvalidInputError
    );

    // 4. B2: daw-mixer specific fixes
    // 4a. Self-alias in toInterleaved*
    const monoBlk = AudioBlock.fromChannels(48_000.0, [new Float64Array([0.25, -0.25, 0.5, -0.5])]);
    assert.throws(() => monoBlk.toInterleavedF64(monoBlk.channelMut(0)), InvalidInputError);
    assert.deepEqual(Array.from(monoBlk.channel(0)), [0.25, -0.25, 0.5, -0.5]);
    assert.throws(
      () => monoBlk.toInterleavedF32(new Float32Array(monoBlk.channelMut(0).buffer, 0, 4)),
      InvalidInputError
    );
    assert.throws(
      () => monoBlk.toInterleavedF32Finite(new Float32Array(monoBlk.channelMut(0).buffer, 0, 4)),
      InvalidInputError
    );
    assert.throws(
      () => monoBlk.toInterleavedI16(new Int16Array(monoBlk.channelMut(0).buffer, 0, 4)),
      InvalidInputError
    );

    // 4b. Bus constructor parentBus validation
    assert.throws(() => new Bus(-5), OutOfRangeError);
    assert.throws(() => new Bus(Number.NaN), NonFiniteInputError);
    assert.throws(() => new Bus("bad" as unknown as number), NonFiniteInputError);
    assert.throws(() => new Bus(MAX_BUSES), InvalidRoutingError);
    assert.throws(() => new Bus(1.5), OutOfRangeError);
    assert.equal(new Bus(null).parentBus, null);
    assert.equal(new Bus(3).parentBus, 3);

    // 4c. channelPanGain validation
    assert.throws(() => channelPanGain(null as unknown as [number, number], 0, 2), InvalidInputError);
    assert.throws(() => channelPanGain([1] as unknown as [number, number], 0, 2), InvalidInputError);
    assert.throws(() => channelPanGain([1, Number.NaN], 0, 2), NonFiniteInputError);
    assert.throws(() => channelPanGain([1, 1], Number.NaN, 2), NonFiniteInputError);
    assert.throws(() => channelPanGain([1, 1], 2, 2), OutOfRangeError);
    assert.throws(() => channelPanGain([1, 1], 0, 0), ZeroDimensionError);
    assert.throws(() => channelPanGain([1, 1], 0, MAX_CHANNELS + 1), LimitExceededError);

    // 4d. clampNumber validation
    assert.throws(() => clampNumber("bad" as unknown as number, 0, 1), NonFiniteInputError);
    assert.throws(() => clampNumber(0.5, Number.NaN, Number.NaN), NonFiniteInputError);
    assert.throws(() => clampNumber(0.5, 1.0, 0.0), OutOfRangeError);
    assert.equal(clampNumber(1.5, 0.0, 1.0), 1.0);
    assert.equal(clampNumber(-0.5, 0.0, 1.0), 0.0);
    assert.equal(clampNumber(0.5, 0.0, 1.0), 0.5);

    // 4e. Removal of unchecked denormal helpers from public API & setBusLimiter(undefined)
    assert.equal("flushDenormalUnchecked" in dawMixer, false);
    assert.equal("flushDenormalF32Unchecked" in dawMixer, false);
    assert.throws(() => mixer.setBusLimiter(0, undefined as never), InvalidInputError);
  });

  it("verifies required_capabilities.json is empty [] and src/ has zero Node APIs or regexes (VER08a / CWE-1333)", () => {
    const capPath = path.resolve(__dirname, "../../required_capabilities.json");
    const content = JSON.parse(fs.readFileSync(capPath, "utf-8"));
    assert.equal(content.package, "typescript/daw-mixer");
    assert.deepEqual(content.capabilities, []);

    const srcDir = path.resolve(__dirname, "../../src");
    const files = fs.readdirSync(srcDir).filter((f) => f.endsWith(".ts"));
    for (const f of files) {
      const code = fs.readFileSync(path.join(srcDir, f), "utf-8");
      assert.equal(code.includes("node:"), false, `${f} must not import node: modules`);
      assert.equal(code.includes("eval("), false, `${f} must not call eval`);
      assert.equal(code.includes("Function("), false, `${f} must not call Function`);
      assert.equal(code.includes("RegExp"), false, `${f} must not use RegExp`);
    }
  });
});
