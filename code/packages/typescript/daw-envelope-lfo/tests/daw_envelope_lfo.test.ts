import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  CurveShape,
  DahdsrEnvelope,
  DahdsrStage,
  DEFAULT_DAHDSR_CONFIG,
  DEFAULT_LFO_CONFIG,
  LfoEngine,
  LfoPolarity,
  LfoRate,
  LfoWaveform,
  LinearRampSmoother,
  ModulationMatrix,
  MsegEnvelope,
  OnePoleSmoother,
  SplitMix64,
  TempoDivision,
  TriggerMode,
  beatsPerCycle,
  checkedSumSamples,
  durationToSamples,
  flushDenormal,
  shapeUnit,
} from "../src/index.js";

describe("DAW01 Unit Tests", () => {
  it("DAHDSR full stage progression is sample-accurate", () => {
    const env = new DahdsrEnvelope(10.0, {
      delaySeconds: 0.2,
      attackSeconds: 0.4,
      holdSeconds: 0.2,
      decaySeconds: 0.4,
      sustainLevel: 0.5,
      releaseSeconds: 0.4,
      attackCurve: CurveShape.Linear,
      decayCurve: CurveShape.Linear,
      releaseCurve: CurveShape.Linear,
      triggerMode: TriggerMode.Retrigger,
    });

    assert.equal(env.sampleRateHz(), 10.0);
    assert.equal(env.config().sustainLevel, 0.5);
    assert.equal(env.stage(), DahdsrStage.Idle);
    assert.equal(env.nextSample(), 0.0);

    env.noteOn();
    assert.equal(env.stage(), DahdsrStage.Delay);
    assert.equal(env.nextSample(), 0.0);
    assert.equal(env.nextSample(), 0.0);
    assert.equal(env.stage(), DahdsrStage.Attack);

    assert.ok(Math.abs(env.nextSample() - 0.25) < 1e-12);
    assert.ok(Math.abs(env.nextSample() - 0.50) < 1e-12);
    assert.ok(Math.abs(env.nextSample() - 0.75) < 1e-12);
    assert.ok(Math.abs(env.nextSample() - 1.00) < 1e-12);
    assert.equal(env.stage(), DahdsrStage.Hold);

    assert.equal(env.nextSample(), 1.0);
    assert.equal(env.nextSample(), 1.0);
    assert.equal(env.stage(), DahdsrStage.Decay);

    assert.ok(Math.abs(env.nextSample() - 0.875) < 1e-12);
    assert.ok(Math.abs(env.nextSample() - 0.750) < 1e-12);
    assert.ok(Math.abs(env.nextSample() - 0.625) < 1e-12);
    assert.ok(Math.abs(env.nextSample() - 0.500) < 1e-12);
    assert.equal(env.stage(), DahdsrStage.Sustain);
    assert.equal(env.nextSample(), 0.5);

    env.noteOff();
    assert.equal(env.stage(), DahdsrStage.Release);
    assert.ok(Math.abs(env.nextSample() - 0.375) < 1e-12);
    assert.ok(Math.abs(env.nextSample() - 0.250) < 1e-12);
    assert.ok(Math.abs(env.nextSample() - 0.125) < 1e-12);
    assert.equal(env.nextSample(), 0.0);
    assert.equal(env.stage(), DahdsrStage.Idle);
  });

  it("DAHDSR trigger modes: Retrigger, Legato, Steal and reconfiguration", () => {
    const base = {
      delaySeconds: 0.0,
      attackSeconds: 0.4,
      holdSeconds: 0.0,
      decaySeconds: 0.2,
      sustainLevel: 0.6,
      releaseSeconds: 0.4,
      attackCurve: CurveShape.Linear,
      decayCurve: CurveShape.Linear,
      releaseCurve: CurveShape.Linear,
    };

    const r = new DahdsrEnvelope(10.0, { ...base, triggerMode: TriggerMode.Retrigger });
    r.noteOn();
    r.nextSample();
    r.nextSample();
    assert.ok(Math.abs(r.level() - 0.5) < 1e-12);
    r.noteOn();
    assert.equal(r.level(), 0.0);
    r.reset();
    assert.equal(r.stage(), DahdsrStage.Idle);
    assert.equal(r.level(), 0.0);

    const l = new DahdsrEnvelope(10.0, { ...base, triggerMode: TriggerMode.Legato });
    l.noteOn();
    l.nextSample();
    l.nextSample();
    l.noteOn();
    assert.ok(Math.abs(l.level() - 0.5) < 1e-12);
    assert.ok(Math.abs(l.nextSample() - 0.75) < 1e-12);
    l.noteOff();
    l.noteOff(); // duplicate noteOff is a no-op
    const rel1 = l.nextSample();
    assert.ok(rel1 < 0.75);
    l.noteOn();
    assert.equal(l.stage(), DahdsrStage.Attack);
    assert.ok(l.nextSample() > rel1);

    const s = new DahdsrEnvelope(10.0, { ...base, triggerMode: TriggerMode.Steal });
    s.noteOn();
    s.nextSample();
    s.nextSample();
    s.noteOn();
    const afterSteal = s.nextSample();
    assert.ok(afterSteal > 0.5 && afterSteal < 1.0);

    s.setConfig({ sustainLevel: 0.4 });
    assert.equal(s.config().sustainLevel, 0.4);
    s.setSampleRate(20.0);
    assert.equal(s.sampleRateHz(), 20.0);

    const defEnv = new DahdsrEnvelope(48_000.0);
    assert.equal(defEnv.config().sustainLevel, DEFAULT_DAHDSR_CONFIG.sustainLevel);
  });

  it("DAHDSR zero durations and CurveShape endpoints/monotonicity", () => {
    const env = new DahdsrEnvelope(48_000.0, {
      delaySeconds: 0.0,
      attackSeconds: 0.0,
      holdSeconds: 0.0,
      decaySeconds: 0.0,
      sustainLevel: 0.4,
      releaseSeconds: 0.0,
    });
    env.noteOn();
    assert.equal(env.stage(), DahdsrStage.Sustain);
    assert.equal(env.nextSample(), 0.4);
    env.noteOff();
    assert.equal(env.stage(), DahdsrStage.Idle);
    assert.equal(env.nextSample(), 0.0);

    const blk = new Float64Array(4);
    env.processBlock(blk);
    assert.deepEqual(Array.from(blk), [0, 0, 0, 0]);

    const expMid = shapeUnit(0.5, CurveShape.Exponential);
    const linMid = shapeUnit(0.5, CurveShape.Linear);
    const logMid = shapeUnit(0.5, CurveShape.Logarithmic);
    assert.ok(expMid < linMid && linMid < logMid);
    assert.equal(shapeUnit(0.0, CurveShape.Exponential), 0.0);
    assert.equal(shapeUnit(1.0, CurveShape.Exponential), 1.0);
    assert.equal(shapeUnit(0.0, CurveShape.Logarithmic), 0.0);
    assert.equal(shapeUnit(1.0, CurveShape.Logarithmic), 1.0);
    assert.equal(shapeUnit(Number.NaN, CurveShape.Linear), 0.0);
    assert.equal(shapeUnit(-1.0, CurveShape.Linear), 0.0);
    assert.equal(shapeUnit(2.0, CurveShape.Linear), 1.0);
  });

  it("MSEG sustain, loop, release, early noteOff, and zero-sample segments", () => {
    const mseg = new MsegEnvelope(10.0, {
      points: [
        { timeSeconds: 0.0, level: 0.0, curve: CurveShape.Linear },
        { timeSeconds: 0.2, level: 1.0, curve: CurveShape.Linear },
        { timeSeconds: 0.4, level: 0.5, curve: CurveShape.Linear },
        { timeSeconds: 0.6, level: 0.0, curve: CurveShape.Linear },
      ],
      sustainIndex: 2,
      loopRange: [1, 2],
    });
    assert.equal(mseg.sampleRateHz(), 10.0);
    assert.equal(mseg.nextSample(), 0.0);

    mseg.noteOn();
    assert.equal(mseg.isActive(), true);
    assert.ok(Math.abs(mseg.nextSample() - 0.5) < 1e-12);
    assert.ok(Math.abs(mseg.nextSample() - 1.0) < 1e-12);
    assert.ok(Math.abs(mseg.nextSample() - 0.75) < 1e-12);
    assert.ok(Math.abs(mseg.nextSample() - 0.5) < 1e-12);
    assert.ok(Math.abs(mseg.level() - 0.5) < 1e-12);
    assert.ok(Math.abs(mseg.nextSample() - 0.75) < 1e-12);
    assert.ok(Math.abs(mseg.nextSample() - 0.5) < 1e-12);

    mseg.noteOff();
    const block = new Float64Array(6);
    mseg.processBlock(block);
    assert.equal(mseg.isActive(), false);
    assert.equal(mseg.level(), 0.0);

    // Early noteOff & duplicate noteOff continuity
    const early = new MsegEnvelope(10.0, {
      points: [
        { timeSeconds: 0.0, level: 0.0, curve: CurveShape.Linear },
        { timeSeconds: 0.4, level: 1.0, curve: CurveShape.Linear },
        { timeSeconds: 0.8, level: 0.0, curve: CurveShape.Linear },
      ],
      sustainIndex: 1,
      loopRange: null,
    });
    early.noteOn();
    assert.ok(Math.abs(early.nextSample() - 0.25) < 1e-12);
    early.noteOff();
    early.noteOff();
    assert.ok(Math.abs(early.nextSample() - 0.50) < 1e-12);
    assert.ok(Math.abs(early.nextSample() - 0.75) < 1e-12);
    assert.ok(Math.abs(early.nextSample() - 1.00) < 1e-12);
    assert.ok(Math.abs(early.nextSample() - 0.75) < 1e-12);
    assert.ok(Math.abs(early.nextSample() - 0.50) < 1e-12);
    assert.ok(Math.abs(early.nextSample() - 0.25) < 1e-12);
    assert.equal(early.nextSample(), 0.0);
    assert.equal(early.isActive(), false);

    // Sustain hold without loop & sustain at last point + reset
    const hold = new MsegEnvelope(10.0, {
      points: [
        { timeSeconds: 0.0, level: 0.0, curve: CurveShape.Linear },
        { timeSeconds: 0.2, level: 0.8, curve: CurveShape.Linear },
        { timeSeconds: 0.2, level: 0.9, curve: CurveShape.Linear },
        { timeSeconds: 0.4, level: 0.0, curve: CurveShape.Linear },
      ],
      sustainIndex: 1,
    });
    hold.noteOn();
    assert.ok(Math.abs(hold.nextSample() - 0.4) < 1e-12);
    assert.ok(Math.abs(hold.nextSample() - 0.8) < 1e-12);
    assert.ok(Math.abs(hold.nextSample() - 0.8) < 1e-12);
    hold.noteOff();
    assert.ok(Math.abs(hold.nextSample() - 0.45) < 1e-12);
    assert.equal(hold.nextSample(), 0.0);
    assert.equal(hold.isActive(), false);

    const endSustain = new MsegEnvelope(10.0, {
      points: [
        { timeSeconds: 0.0, level: 0.0, curve: CurveShape.Linear },
        { timeSeconds: 0.1, level: 0.6, curve: CurveShape.Linear },
      ],
      sustainIndex: 1,
    });
    endSustain.noteOn();
    assert.ok(Math.abs(endSustain.nextSample() - 0.6) < 1e-12);
    endSustain.noteOff();
    assert.equal(endSustain.isActive(), false);
    endSustain.reset();
    assert.equal(endSustain.level(), 0.0);
  });

  it("LFO waveforms, tempo sync divisions, phase offset, and reset", () => {
    const lfo = new LfoEngine(100.0, {
      waveform: LfoWaveform.SampleAndHold,
      rate: LfoRate.tempoSync(120.0, TempoDivision.Quarter),
      phaseOffset: 0.25,
      polarity: LfoPolarity.Unipolar,
      seed: 42n,
    });
    assert.ok(Math.abs(lfo.frequencyHz() - 2.0) < 1e-12);
    assert.equal(lfo.sampleRateHz(), 100.0);
    assert.equal(lfo.phase(), 0.25);

    const run1 = new Float64Array(120);
    lfo.processBlock(run1);
    for (const v of run1) {
      assert.ok(v >= 0.0 && v <= 1.0);
    }
    lfo.resetPhase();
    const run2 = new Float64Array(120);
    lfo.processBlock(run2);
    assert.deepEqual(run1, run2);

    lfo.setRate(LfoRate.hz(4.0));
    assert.equal(lfo.frequencyHz(), 4.0);
    lfo.setSampleRate(200.0);
    assert.equal(lfo.sampleRateHz(), 200.0);

    const waveforms = [
      LfoWaveform.Sine,
      LfoWaveform.Triangle,
      LfoWaveform.SawUp,
      LfoWaveform.SawDown,
      LfoWaveform.Square,
    ];
    for (const waveform of waveforms) {
      const w = new LfoEngine(48_000.0, {
        waveform,
        rate: LfoRate.hz(5.0),
        phaseOffset: 0.0,
        polarity: LfoPolarity.Bipolar,
        seed: 1,
      });
      const buf = new Float64Array(512);
      w.processBlock(buf);
      for (const v of buf) {
        assert.ok(v >= -1.0 && v <= 1.0);
      }
    }

    // phaseOffset = 1.0 wraps to 0.0
    const wrapped = new LfoEngine(100.0, { ...DEFAULT_LFO_CONFIG, phaseOffset: 1.0 });
    assert.equal(wrapped.phase(), 0.0);
    wrapped.resetPhase();
    assert.equal(wrapped.phase(), 0.0);

    // Every TempoDivision resolves cleanly
    assert.equal(beatsPerCycle(TempoDivision.Whole), 4.0);
    assert.equal(beatsPerCycle(TempoDivision.Half), 2.0);
    assert.equal(beatsPerCycle(TempoDivision.Quarter), 1.0);
    assert.equal(beatsPerCycle(TempoDivision.Eighth), 0.5);
    assert.equal(beatsPerCycle(TempoDivision.Sixteenth), 0.25);
    assert.equal(beatsPerCycle(TempoDivision.ThirtySecond), 0.125);
    assert.equal(beatsPerCycle(TempoDivision.DottedHalf), 3.0);
    assert.equal(beatsPerCycle(TempoDivision.DottedQuarter), 1.5);
    assert.equal(beatsPerCycle(TempoDivision.DottedEighth), 0.75);
    assert.ok(Math.abs(beatsPerCycle(TempoDivision.TripletQuarter) - 2.0 / 3.0) < 1e-15);
    assert.ok(Math.abs(beatsPerCycle(TempoDivision.TripletEighth) - 1.0 / 3.0) < 1e-15);
  });

  it("OnePoleSmoother and LinearRampSmoother converge, re-time, and flush denormals", () => {
    const op = new OnePoleSmoother(1000.0, 0.01, 0.0);
    assert.equal(op.sampleRateHz(), 1000.0);
    assert.equal(op.timeSeconds(), 0.01);
    op.setTarget(1.0);
    assert.equal(op.target(), 1.0);
    assert.equal(op.isSettled(), false);
    const opBuf = new Float64Array(200);
    op.processBlock(opBuf);
    let prev = 0.0;
    for (const v of opBuf) {
      assert.ok(v >= prev && v <= 1.0);
      prev = v;
    }
    assert.ok(prev > 0.99);
    op.setTime(0.0);
    assert.equal(op.current(), 1.0);
    assert.equal(op.isSettled(), true);
    op.setTarget(0.25);
    assert.equal(op.current(), 0.25);
    op.reset(1e-35);
    assert.ok(Object.is(op.current(), 0));

    const lr = new LinearRampSmoother(10.0, 1.0, 0.0);
    assert.equal(lr.sampleRateHz(), 10.0);
    assert.equal(lr.timeSeconds(), 1.0);
    lr.setTarget(1.0);
    assert.equal(lr.target(), 1.0);
    assert.ok(Math.abs(lr.nextSample() - 0.1) < 1e-12);
    assert.ok(Math.abs(lr.nextSample() - 0.2) < 1e-12);
    lr.setTime(0.4);
    const rampBuf = new Float64Array(4);
    lr.processBlock(rampBuf);
    assert.ok(Math.abs(rampBuf[0] - 0.4) < 1e-12);
    assert.ok(Math.abs(rampBuf[1] - 0.6) < 1e-12);
    assert.ok(Math.abs(rampBuf[2] - 0.8) < 1e-12);
    assert.ok(Math.abs(rampBuf[3] - 1.0) < 1e-12);
    assert.equal(lr.isSettled(), true);
    assert.equal(lr.nextSample(), 1.0);
    lr.setTime(0.0);
    assert.equal(lr.current(), 1.0);
    lr.reset(0.3);
    assert.equal(lr.current(), 0.3);
  });

  it("ModulationMatrix DAG propagation, clamping, and clear", () => {
    const mat = new ModulationMatrix(4);
    assert.equal(mat.nodeCount(), 4);
    mat.addRoute({ source: 0, target: 1, depth: 2.0, bipolar: true });
    mat.addRoute({ source: 1, target: 3, depth: 0.5, bipolar: false });
    mat.addRoute({ source: 2, target: 3, depth: -0.5, bipolar: true });
    assert.equal(mat.routes().length, 3);
    assert.equal(mat.topologicalOrder().length, 4);

    const base = new Float64Array([0.6, 0.2, -0.4, 0.1]);
    const out = new Float64Array(4);
    mat.evaluate(base, out);
    assert.ok(Math.abs(out[0] - 0.6) < 1e-12);
    assert.ok(Math.abs(out[1] - 0.8) < 1e-12);
    assert.ok(Math.abs(out[2] + 0.4) < 1e-12);
    assert.ok(Math.abs(out[3] - 0.7) < 1e-12);

    // Negative unipolar source clamps to 0.0 before depth multiplication
    const negBase = new Float64Array([0.0, -0.5, 0.0, 0.2]);
    mat.evaluate(negBase, out);
    assert.ok(Math.abs(out[3] - 0.2) < 1e-12);

    mat.clear();
    assert.equal(mat.routes().length, 0);
    assert.deepEqual(mat.topologicalOrder(), [0, 1, 2, 3]);
  });

  it("Helper utilities: SplitMix64, flushDenormal, durationToSamples, checkedSumSamples", () => {
    const rng1 = new SplitMix64(42n);
    const rng2 = new SplitMix64(42);
    assert.equal(rng1.nextU64(), rng2.nextU64());
    assert.equal(rng1.nextBipolarF64(), rng2.nextBipolarF64());

    assert.ok(Object.is(flushDenormal(-0.0), 0));
    assert.ok(Object.is(flushDenormal(1e-35), 0));
    assert.equal(flushDenormal(0.5), 0.5);
    assert.equal(durationToSamples("test", 0.5, 100.0), 50);
    assert.equal(checkedSumSamples([10, 20, 30]), 60);
  });
});
