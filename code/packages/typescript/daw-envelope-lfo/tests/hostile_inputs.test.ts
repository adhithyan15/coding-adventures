import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { parseWarrant } from "@coding-adventures/test-bootstrap";
import * as dawPkg from "../src/index.js";
import {
  CurveShape,
  CycleDetectedError,
  DahdsrEnvelope,
  EnvelopeLfoError,
  InvalidBufferError,
  InvalidLoopOrSustainError,
  LfoEngine,
  LfoPolarity,
  LfoRate,
  LfoWaveform,
  LimitExceededError,
  LinearRampSmoother,
  MAX_BLOCK_FRAMES,
  MAX_BPM,
  MAX_MOD_NODES,
  MAX_MOD_ROUTES,
  MAX_SAMPLE_RATE_HZ,
  MAX_STAGES,
  MAX_STAGE_SECONDS,
  ModulationMatrix,
  MsegEnvelope,
  NonFiniteInputError,
  NonFiniteOutputError,
  NonMonotonicTimeError,
  OnePoleSmoother,
  OutOfRangeError,
  SUBNORMAL_THRESHOLD,
  SplitMix64,
  TempoDivision,
  TriggerMode,
  ZeroDivisionError,
  checkedSumSamples,
  durationToSamples,
  flushDenormal,
  safeFormatValue,
  safeText,
  validateCurveShape,
  validateDisjointFloat64Buffers,
  validateFinite,
  validateFloat64Buffer,
  validateSafeInt,
  validateStageDuration,
  validateUnitInterval,
} from "../src/index.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const NON_FINITES = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY];

describe("Hostile Inputs & VER15 Zero-CVE Security Hardening", () => {
  it("CWE-20: rejects non-finite and out-of-range inputs across all primitives", () => {
    for (const bad of NON_FINITES) {
      assert.throws(() => flushDenormal(bad), NonFiniteOutputError);
      assert.throws(() => new DahdsrEnvelope(bad), NonFiniteInputError);
      assert.throws(
        () => new DahdsrEnvelope(48_000.0, { sustainLevel: bad }),
        (err: unknown) => err instanceof NonFiniteInputError && err.field === "sustain_level",
      );
      assert.throws(
        () => new DahdsrEnvelope(48_000.0, { attackSeconds: bad }),
        (err: unknown) => err instanceof NonFiniteInputError && err.field === "attack_seconds",
      );
      assert.throws(
        () => new LfoEngine(48_000.0, { rate: LfoRate.hz(bad) }),
        (err: unknown) => err instanceof NonFiniteInputError && err.field === "frequency_hz",
      );
      assert.throws(
        () => new LfoEngine(48_000.0, { phaseOffset: bad }),
        (err: unknown) => err instanceof NonFiniteInputError && err.field === "phase_offset",
      );
      assert.throws(
        () => new OnePoleSmoother(48_000.0, 0.01, bad),
        (err: unknown) => err instanceof NonFiniteInputError && err.field === "initial_value",
      );
      assert.throws(
        () => new LinearRampSmoother(48_000.0, bad, 0.0),
        (err: unknown) => err instanceof NonFiniteInputError && err.field === "time_seconds",
      );
    }

    for (const badSustain of [-0.01, -1.0, 1.0001, 100.0]) {
      assert.throws(
        () => new DahdsrEnvelope(48_000.0, { sustainLevel: badSustain }),
        (err: unknown) => err instanceof OutOfRangeError && err.field === "sustain_level",
      );
    }

    assert.throws(
      () => new DahdsrEnvelope(48_000.0, { releaseSeconds: -0.001 }),
      (err: unknown) => err instanceof OutOfRangeError && err.field === "release_seconds",
    );
    assert.throws(
      () => new LfoEngine(48_000.0, { rate: LfoRate.hz(-1.0) }),
      (err: unknown) => err instanceof OutOfRangeError && err.field === "frequency_hz",
    );
    assert.throws(
      () => new LfoEngine(48_000.0, { rate: LfoRate.hz(24_001.0) }),
      (err: unknown) => err instanceof OutOfRangeError && err.field === "frequency_hz",
    );
    assert.throws(
      () =>
        new LfoEngine(48_000.0, {
          rate: LfoRate.tempoSync(MAX_BPM + 1.0, TempoDivision.Quarter),
        }),
      (err: unknown) => err instanceof OutOfRangeError && err.field === "bpm",
    );
    // Nyquist rejection via TempoSync
    assert.throws(
      () =>
        new LfoEngine(2.0, {
          rate: LfoRate.tempoSync(120.0, TempoDivision.Quarter),
        }),
      OutOfRangeError,
    );

    assert.throws(
      () =>
        new MsegEnvelope(48_000.0, {
          points: [
            { timeSeconds: 0.0, level: 0.0, curve: CurveShape.Linear },
            { timeSeconds: 0.5, level: 1.0, curve: CurveShape.Linear },
            { timeSeconds: 0.25, level: 0.0, curve: CurveShape.Linear },
          ],
        }),
      (err: unknown) => err instanceof NonMonotonicTimeError && err.index === 2,
    );

    const mat = new ModulationMatrix(2);
    for (const bad of NON_FINITES) {
      assert.throws(
        () => mat.addRoute({ source: 0, target: 1, depth: bad, bipolar: true }),
        (err: unknown) => err instanceof NonFiniteInputError && err.field === "depth",
      );
      const out = new Float64Array([0.25, -0.75]);
      assert.throws(
        () => mat.evaluate(new Float64Array([0.5, bad]), out),
        (err: unknown) => err instanceof NonFiniteInputError && err.field === "base_values",
      );
      assert.deepEqual(Array.from(out), [0.25, -0.75]);
    }
  });

  it("CWE-20: checks raw bounds BEFORE FTZ flushing (-5e-324 and sub-threshold monotonicity)", () => {
    const negTiny = -5e-324;
    const posTiny = 5e-324;
    assert.throws(() => new DahdsrEnvelope(48_000.0, { sustainLevel: negTiny }), OutOfRangeError);
    assert.throws(() => new DahdsrEnvelope(48_000.0, { delaySeconds: negTiny }), OutOfRangeError);
    assert.throws(() => new LfoEngine(48_000.0, { phaseOffset: negTiny }), OutOfRangeError);
    assert.throws(
      () => new LfoEngine(48_000.0, { rate: LfoRate.hz(negTiny) }),
      OutOfRangeError,
    );
    assert.throws(() => new OnePoleSmoother(48_000.0, negTiny, 0.0), OutOfRangeError);
    assert.throws(() => new LinearRampSmoother(48_000.0, negTiny, 0.0), OutOfRangeError);

    // MSEG point 0 with +5e-324 must be rejected (raw t !== 0.0 before FTZ)
    assert.throws(
      () =>
        new MsegEnvelope(48_000.0, {
          points: [
            { timeSeconds: posTiny, level: 0.0, curve: CurveShape.Linear },
            { timeSeconds: 0.1, level: 1.0, curve: CurveShape.Linear },
          ],
        }),
      OutOfRangeError,
    );
    // MSEG sub-threshold decreasing timestamps (1e-35 -> 5e-36) must be caught BEFORE FTZ
    assert.throws(
      () =>
        new MsegEnvelope(48_000.0, {
          points: [
            { timeSeconds: 0.0, level: 0.0, curve: CurveShape.Linear },
            { timeSeconds: 1e-35, level: 0.5, curve: CurveShape.Linear },
            { timeSeconds: 5e-36, level: 1.0, curve: CurveShape.Linear },
          ],
        }),
      (err: unknown) => err instanceof NonMonotonicTimeError && err.index === 2,
    );
  });

  it("CWE-20: validates Float64Array buffers and rejects aliased or foreign buffers", () => {
    const env = new DahdsrEnvelope(48_000.0);
    const mseg = new MsegEnvelope(48_000.0, {
      points: [
        { timeSeconds: 0.0, level: 0.0, curve: CurveShape.Linear },
        { timeSeconds: 0.1, level: 1.0, curve: CurveShape.Linear },
      ],
    });
    const lfo = new LfoEngine(48_000.0);
    const op = new OnePoleSmoother(48_000.0, 0.01, 0.0);
    const lr = new LinearRampSmoother(48_000.0, 0.01, 0.0);
    const mat = new ModulationMatrix(2);

    const badBuffers: unknown[] = [
      null,
      undefined,
      [0, 0],
      new Float32Array(2),
      new Int32Array(2),
      new DataView(new ArrayBuffer(16)),
      new ArrayBuffer(16),
      { length: 2, 0: 0, 1: 0 },
    ];
    for (const bad of badBuffers) {
      assert.throws(() => env.processBlock(bad as Float64Array), InvalidBufferError);
      assert.throws(() => mseg.processBlock(bad as Float64Array), InvalidBufferError);
      assert.throws(() => lfo.processBlock(bad as Float64Array), InvalidBufferError);
      assert.throws(() => op.processBlock(bad as Float64Array), InvalidBufferError);
      assert.throws(() => lr.processBlock(bad as Float64Array), InvalidBufferError);
      assert.throws(
        () => mat.evaluate(bad as Float64Array, new Float64Array(2)),
        InvalidBufferError,
      );
      assert.throws(
        () => mat.evaluate(new Float64Array(2), bad as Float64Array),
        InvalidBufferError,
      );
    }

    // Aliased buffers rejected when len > 0
    const shared = new Float64Array([0.5, -0.25]);
    assert.throws(() => mat.evaluate(shared, shared), InvalidBufferError);

    // Overlapping subarrays rejected; disjoint subarrays allowed
    const backing = new Float64Array(4);
    backing[0] = 0.5;
    backing[1] = -0.25;
    assert.throws(
      () => mat.evaluate(backing.subarray(0, 2), backing.subarray(1, 3)),
      InvalidBufferError,
    );
    mat.evaluate(backing.subarray(0, 2), backing.subarray(2, 4));
    assert.deepEqual(Array.from(backing.subarray(2, 4)), [0.5, -0.25]);

    // Wrong length rejected
    assert.throws(
      () => mat.evaluate(new Float64Array(3), new Float64Array(2)),
      OutOfRangeError,
    );
    assert.throws(
      () => mat.evaluate(new Float64Array(2), new Float64Array(3)),
      OutOfRangeError,
    );
  });

  it("CWE-20 / CWE-190: rejects unsafe integers, non-integers, and extreme opposite-sign smoothers", () => {
    for (const badInt of [1e100, 1.5, -1, Number.MAX_SAFE_INTEGER + 1]) {
      assert.throws(() => new ModulationMatrix(badInt), OutOfRangeError);
    }
    assert.throws(() => new ModulationMatrix(0), OutOfRangeError);
    assert.throws(() => new ModulationMatrix(Number.NaN), NonFiniteInputError);
    assert.throws(() => checkedSumSamples([Number.MAX_SAFE_INTEGER, 1]), OutOfRangeError);
    assert.throws(() => checkedSumSamples([-1]), OutOfRangeError);

    const op = new OnePoleSmoother(48_000.0, 0.01, -Number.MAX_VALUE);
    op.setTarget(Number.MAX_VALUE);
    const s1 = op.nextSample();
    assert.ok(Number.isFinite(s1) && s1 < 0.0);

    const lr = new LinearRampSmoother(10.0, 0.4, -Number.MAX_VALUE);
    lr.setTarget(Number.MAX_VALUE);
    assert.equal(lr.isSettled(), false);
    const l1 = lr.nextSample();
    const l2 = lr.nextSample();
    const l3 = lr.nextSample();
    const l4 = lr.nextSample();
    assert.ok(Number.isFinite(l1) && l1 > -Number.MAX_VALUE && l1 < 0.0);
    assert.ok(Number.isFinite(l2) && Math.abs(l2) <= Number.MAX_VALUE * 1e-12);
    assert.ok(Number.isFinite(l3) && l3 > 0.0 && l3 < Number.MAX_VALUE);
    assert.equal(l4, Number.MAX_VALUE);
    assert.equal(lr.isSettled(), true);
  });

  it("CWE-20: flushes subnormals and -0.0 to canonical +0.0", () => {
    for (const tiny of [-0.0, 1.0e-310, -1.0e-310, 1.0e-40, -1.0e-40]) {
      const flushed = flushDenormal(tiny);
      assert.equal(Object.is(flushed, 0), true);
    }
    const smoother = new OnePoleSmoother(48_000.0, 0.001, 1.0e-25);
    smoother.setTarget(0.0);
    for (let i = 0; i < 500; i++) {
      const v = smoother.nextSample();
      assert.ok(v === 0.0 || Math.abs(v) >= SUBNORMAL_THRESHOLD);
      assert.equal(Object.is(v, -0), false);
    }
    assert.equal(Object.is(smoother.nextSample(), 0), true);
  });

  it("CWE-190 / CWE-369: zero divisors and duration overflow guarded", () => {
    assert.throws(() => new DahdsrEnvelope(0.0), ZeroDivisionError);
    assert.throws(() => new DahdsrEnvelope(-0.0), ZeroDivisionError);
    assert.throws(
      () =>
        new MsegEnvelope(0.0, {
          points: [
            { timeSeconds: 0.0, level: 0.0, curve: CurveShape.Linear },
            { timeSeconds: 0.1, level: 1.0, curve: CurveShape.Linear },
          ],
        }),
      ZeroDivisionError,
    );
    assert.throws(
      () =>
        new LfoEngine(48_000.0, {
          rate: LfoRate.tempoSync(0.0, TempoDivision.Quarter),
        }),
      ZeroDivisionError,
    );
    assert.throws(() => new OnePoleSmoother(1.0e-310, 0.1, 0.0), OutOfRangeError);
    assert.throws(
      () =>
        new DahdsrEnvelope(MAX_SAMPLE_RATE_HZ, {
          attackSeconds: MAX_STAGE_SECONDS + 1.0,
        }),
      OutOfRangeError,
    );

    const lr = new LinearRampSmoother(48_000.0, 0.0, 0.0);
    lr.setTarget(0.75);
    assert.equal(lr.nextSample(), 0.75);
  });

  it("CWE-400: enforces MAX_* resource limits", () => {
    assert.throws(() => new DahdsrEnvelope(MAX_SAMPLE_RATE_HZ + 1.0), OutOfRangeError);

    const tooManyPoints = Array.from({ length: MAX_STAGES + 1 }, (_, i) => ({
      timeSeconds: i * 0.01,
      level: 0.5,
      curve: CurveShape.Linear,
    }));
    assert.throws(
      () => new MsegEnvelope(48_000.0, { points: tooManyPoints }),
      (err: unknown) => err instanceof LimitExceededError && err.limit === "MAX_STAGES",
    );
    assert.throws(
      () =>
        new MsegEnvelope(48_000.0, {
          points: [{ timeSeconds: 0.0, level: 0.0, curve: CurveShape.Linear }],
        }),
      OutOfRangeError,
    );

    assert.throws(
      () => new ModulationMatrix(MAX_MOD_NODES + 1),
      (err: unknown) => err instanceof LimitExceededError && err.limit === "MAX_MOD_NODES",
    );

    const mat = new ModulationMatrix(MAX_MOD_NODES);
    for (let i = 0; i < MAX_MOD_ROUTES; i++) {
      const src = Math.floor(i / 2);
      const dst = Math.min(MAX_MOD_NODES - 1, Math.floor(i / 2) + 1 + (i % 2));
      mat.addRoute({ source: src, target: dst, depth: 0.25, bipolar: true });
    }
    assert.throws(
      () => mat.addRoute({ source: 0, target: 100, depth: 0.1, bipolar: true }),
      (err: unknown) => err instanceof LimitExceededError && err.limit === "MAX_MOD_ROUTES",
    );

    const bigBlock = new Float64Array(MAX_BLOCK_FRAMES + 1);
    const env = new DahdsrEnvelope(48_000.0);
    assert.throws(
      () => env.processBlock(bigBlock),
      (err: unknown) => err instanceof LimitExceededError && err.limit === "MAX_BLOCK_FRAMES",
    );
    const lfo = new LfoEngine(48_000.0);
    assert.throws(
      () => lfo.processBlock(bigBlock),
      (err: unknown) => err instanceof LimitExceededError && err.limit === "MAX_BLOCK_FRAMES",
    );
  });

  it("CWE-674 / CWE-835: rejects cycles transactionally and zero-length MSEG loops", () => {
    const mat = new ModulationMatrix(8);
    assert.throws(
      () => mat.addRoute({ source: 2, target: 2, depth: 0.5, bipolar: true }),
      (err: unknown) => err instanceof CycleDetectedError && err.source === 2 && err.target === 2,
    );

    mat.addRoute({ source: 0, target: 1, depth: 0.5, bipolar: true });
    mat.addRoute({ source: 1, target: 2, depth: 0.5, bipolar: true });
    mat.addRoute({ source: 2, target: 3, depth: 0.5, bipolar: true });
    assert.throws(
      () => mat.addRoute({ source: 3, target: 0, depth: 0.5, bipolar: true }),
      (err: unknown) => err instanceof CycleDetectedError && err.source === 3 && err.target === 0,
    );
    assert.equal(mat.routes().length, 3);

    assert.throws(
      () =>
        new MsegEnvelope(48_000.0, {
          points: [
            { timeSeconds: 0.0, level: 0.0, curve: CurveShape.Linear },
            { timeSeconds: 0.1, level: 1.0, curve: CurveShape.Linear },
            { timeSeconds: 0.1, level: 0.5, curve: CurveShape.Linear },
            { timeSeconds: 0.5, level: 0.0, curve: CurveShape.Linear },
          ],
          loopRange: [1, 2],
        }),
      InvalidLoopOrSustainError,
    );
    assert.throws(
      () =>
        new MsegEnvelope(48_000.0, {
          points: [
            { timeSeconds: 0.0, level: 0.0, curve: CurveShape.Linear },
            { timeSeconds: 0.1, level: 1.0, curve: CurveShape.Linear },
            { timeSeconds: 0.2, level: 0.0, curve: CurveShape.Linear },
          ],
          sustainIndex: 1,
          loopRange: [0, 2],
        }),
      InvalidLoopOrSustainError,
    );
    assert.throws(
      () =>
        new MsegEnvelope(48_000.0, {
          points: [
            { timeSeconds: 0.0, level: 0.0, curve: CurveShape.Linear },
            { timeSeconds: 0.1, level: 1.0, curve: CurveShape.Linear },
          ],
          sustainIndex: 5,
        }),
      InvalidLoopOrSustainError,
    );
  });

  it("CWE-1321 & safeFormatValue: resists prototype pollution, Symbols, null-proto objects, and invalid enums", () => {
    const poisoned = JSON.parse('{"__proto__":{"pollutedDaw":true},"attackSeconds":0.02}');
    const env = new DahdsrEnvelope(48_000.0, poisoned);
    assert.equal(env.config().attackSeconds, 0.02);
    assert.equal(({} as { pollutedDaw?: boolean }).pollutedDaw, undefined);

    // Transactional atomicity on failed setter
    assert.throws(() => env.setConfig({ sustainLevel: 2.0 }), OutOfRangeError);
    assert.equal(env.config().attackSeconds, 0.02);
    assert.throws(() => env.setSampleRate(0), ZeroDivisionError);
    assert.equal(env.sampleRateHz(), 48_000.0);

    const lfo = new LfoEngine(48_000.0);
    assert.throws(() => lfo.setRate(LfoRate.hz(30_000)), OutOfRangeError);
    assert.equal(lfo.frequencyHz(), 1.0);

    // Invalid enum strings & hostile types rejected
    assert.throws(
      () => new DahdsrEnvelope(48_000.0, { attackCurve: "__proto__" as CurveShape }),
      OutOfRangeError,
    );
    assert.throws(
      () => new DahdsrEnvelope(48_000.0, { triggerMode: "Bogus" as TriggerMode }),
      OutOfRangeError,
    );
    assert.throws(
      () => new LfoEngine(48_000.0, { waveform: "Bogus" as LfoWaveform }),
      OutOfRangeError,
    );
    assert.throws(
      () => new LfoEngine(48_000.0, { polarity: "Bogus" as LfoPolarity }),
      OutOfRangeError,
    );
    assert.throws(
      () =>
        new LfoEngine(48_000.0, {
          rate: { kind: "TempoSync", bpm: 120, division: "Bogus" as TempoDivision },
        }),
      OutOfRangeError,
    );
    assert.throws(() => new LfoEngine(48_000.0, { seed: -1 }), OutOfRangeError);

    // safeFormatValue never throws on hostile values
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.equal(safeFormatValue(Symbol("sym")), "Symbol(sym)");
    assert.equal(safeFormatValue(-0), "-0");
    assert.equal(safeFormatValue(Object.create(null)), "[object Object]");
    const throwingObj = {
      toString(): string {
        throw new Error("boom");
      },
    };
    assert.equal(safeFormatValue(throwingObj), "[object Object]");
    assert.ok(safeFormatValue("a".repeat(300)).endsWith("..."));
  });

  it("VER08a & Warrant compliance: pure empty capabilities, clean src/, valid warrant", () => {
    const capPath = path.resolve(__dirname, "../../required_capabilities.json");
    const capJson = JSON.parse(fs.readFileSync(capPath, "utf-8"));
    assert.equal(capJson.package, "typescript/daw-envelope-lfo");
    assert.deepEqual(capJson.capabilities, []);

    const warrantPath = path.resolve(__dirname, "../../daw-envelope-lfo.warrant");
    const warrantText = fs.readFileSync(warrantPath, "utf-8");
    const parsed = parseWarrant(warrantText);
    assert.equal(parsed.name, "daw_envelope_lfo");

    const srcDir = path.resolve(__dirname, "../../src");
    const files = fs.readdirSync(srcDir).filter((f) => f.endsWith(".ts"));
    assert.ok(files.length >= 8);
    for (const f of files) {
      const code = fs.readFileSync(path.join(srcDir, f), "utf-8");
      assert.equal(code.includes("node:"), false, `${f} must not import node: modules`);
      assert.equal(code.includes("Math.random"), false, `${f} must not use Math.random`);
      assert.equal(code.includes("Date.now"), false, `${f} must not use Date.now`);
      assert.equal(code.includes("new RegExp"), false, `${f} must not use RegExp`);
      assert.equal(code.includes("eval("), false, `${f} must not use eval`);
    }
  });

  it("A1: enforces ES2022 #private runtime encapsulation and immutable value types", () => {
    assert.equal((ModulationMatrix as unknown as Record<string, unknown>).kahnToposort, undefined);
    assert.equal((LinearRampSmoother as unknown as Record<string, unknown>).computeStep, undefined);
    assert.equal((OnePoleSmoother as unknown as Record<string, unknown>).computeCoeff, undefined);
    assert.equal((DahdsrEnvelope as unknown as Record<string, unknown>).validateConfig, undefined);
    assert.equal(
      (DahdsrEnvelope.prototype as unknown as Record<string, unknown>).enterStage,
      undefined,
    );
    assert.equal(
      (MsegEnvelope.prototype as unknown as Record<string, unknown>).advanceZeroSegments,
      undefined,
    );
    assert.equal((LfoEngine as unknown as Record<string, unknown>).resolveFrequency, undefined);

    assert.equal(Object.isFrozen(LfoRate), true);
    const hzRate = LfoRate.hz(2.5);
    const syncRate = LfoRate.tempoSync(120, TempoDivision.Quarter);
    assert.equal(Object.isFrozen(hzRate), true);
    assert.equal(Object.isFrozen(syncRate), true);
    assert.throws(() => {
      (hzRate as { hz: number }).hz = 99;
    }, TypeError);
    assert.throws(() => {
      (LfoRate as unknown as { hz: unknown }).hz = () => null;
    }, TypeError);
    assert.throws(() => LfoRate.hz(Number.NaN), NonFiniteInputError);
    assert.throws(() => LfoRate.hz(-1), OutOfRangeError);
    assert.throws(() => LfoRate.tempoSync(0), ZeroDivisionError);
    assert.throws(() => LfoRate.tempoSync(120, "Bogus" as TempoDivision), OutOfRangeError);

    const rng = new SplitMix64(7n);
    const env = new DahdsrEnvelope(48_000.0);
    const mseg = new MsegEnvelope(48_000.0, {
      points: [
        { timeSeconds: 0.0, level: 0.0, curve: CurveShape.Linear },
        { timeSeconds: 0.1, level: 1.0, curve: CurveShape.Linear },
      ],
    });
    const lfo = new LfoEngine(48_000.0);
    const op = new OnePoleSmoother(48_000.0, 0.01, 0.25);
    const lr = new LinearRampSmoother(48_000.0, 0.01, 0.25);
    const mat = new ModulationMatrix(2);
    mat.addRoute({ source: 0, target: 1, depth: 0.5, bipolar: true });

    for (const inst of [rng, env, mseg, lfo, op, lr, mat]) {
      assert.deepEqual(Object.getOwnPropertyNames(inst), []);
    }

    // Mutating legacy private property names on instances cannot alter #private state
    const expectedU64 = new SplitMix64(7n).nextU64();
    (rng as unknown as Record<string, unknown>).state = 999n;
    assert.equal(rng.nextU64(), expectedU64);

    (env as unknown as Record<string, unknown>)._level = 999;
    assert.equal(env.level(), 0.0);

    (op as unknown as Record<string, unknown>)._current = 999;
    assert.equal(op.current(), 0.25);

    (lr as unknown as Record<string, unknown>)._current = 999;
    assert.equal(lr.current(), 0.25);

    (mat as unknown as Record<string, unknown>)._routes = [];
    assert.equal(mat.routes().length, 1);
    assert.equal(Object.isFrozen(mat.routes()), true);
    assert.equal(Object.isFrozen(mat.routes()[0]), true);
    assert.equal(Object.isFrozen(mat.topologicalOrder()), true);
  });

  it("A3: sanitizes Symbol/null/null-proto/throwing values via safeText and rejects prototype-spoofed Float64Array", () => {
    const sym = Symbol("hostile");
    const nullProto = Object.create(null);
    const throwingObj = {
      toString(): string {
        throw new Error("boom");
      },
    };
    const hostileValues: unknown[] = [sym, null, undefined, nullProto, throwingObj];

    assert.equal(safeText("ok"), "ok");
    for (const h of hostileValues) {
      assert.equal(typeof safeText(h), "string");
      assert.ok(new EnvelopeLfoError("OutOfRange", h as string).message.length > 0);
      assert.ok(new NonFiniteInputError(h as string).message.length > 0);
      assert.ok(new OutOfRangeError(h as string, h as string).message.length > 0);
      assert.ok(new ZeroDivisionError(h as string).message.length > 0);
      assert.ok(new NonMonotonicTimeError(h as number).message.length > 0);
      assert.ok(new InvalidLoopOrSustainError(h as string).message.length > 0);
      assert.ok(new LimitExceededError(h as string, h as number, h as number).message.length > 0);
      assert.ok(new CycleDetectedError(h as number, h as number).message.length > 0);
      assert.ok(new InvalidBufferError(h as string, h as string).message.length > 0);

      assert.throws(() => validateFinite(h as string, Number.NaN), NonFiniteInputError);
      assert.throws(() => validateSafeInt(h as string, 1.5), OutOfRangeError);
      assert.throws(() => validateUnitInterval(h as string, 2.0), OutOfRangeError);
      assert.throws(() => validateStageDuration(h as string, -1.0), OutOfRangeError);
      assert.throws(() => validateCurveShape(h as string, "Bogus"), OutOfRangeError);
      assert.throws(() => validateFloat64Buffer(null, h as string), InvalidBufferError);
      assert.throws(() => durationToSamples(h as string, -1.0, 48_000.0), OutOfRangeError);
    }

    const spoofed = Object.setPrototypeOf([0, 0], Float64Array.prototype) as unknown as Float64Array;
    assert.throws(() => validateFloat64Buffer(spoofed, "buf"), InvalidBufferError);
    assert.throws(
      () => validateDisjointFloat64Buffers(spoofed, new Float64Array(2), 2),
      InvalidBufferError,
    );
    assert.throws(
      () => validateDisjointFloat64Buffers(new Float64Array(2), spoofed, 2),
      InvalidBufferError,
    );
    const mat = new ModulationMatrix(2);
    assert.throws(() => mat.evaluate(spoofed, new Float64Array(2)), InvalidBufferError);
    assert.throws(() => new DahdsrEnvelope(48_000.0).processBlock(spoofed), InvalidBufferError);
  });

  it("B1: validates checkedSumSamples, validateDisjointFloat64Buffers expectedLen, and omits flushDenormalUnchecked", () => {
    assert.throws(() => checkedSumSamples(null as unknown as number[]), OutOfRangeError);
    assert.throws(() => checkedSumSamples({ length: 1e9 } as unknown as number[]), OutOfRangeError);
    assert.throws(() => checkedSumSamples(["1", "2"] as unknown as number[]), EnvelopeLfoError);
    assert.throws(
      () => checkedSumSamples(new Array(MAX_BLOCK_FRAMES + 1).fill(1)),
      LimitExceededError,
    );
    const sparse = new Array<number>(3);
    sparse[0] = 1;
    assert.throws(() => checkedSumSamples(sparse), OutOfRangeError);

    assert.throws(
      () => validateDisjointFloat64Buffers(null, null, Number.NaN),
      NonFiniteInputError,
    );
    assert.throws(() => validateDisjointFloat64Buffers(null, null, -1), OutOfRangeError);
    assert.throws(
      () => validateDisjointFloat64Buffers(new Float64Array(4), new Float64Array(4), Number.NaN),
      NonFiniteInputError,
    );
    assert.throws(
      () => validateDisjointFloat64Buffers(new Float64Array(4), new Float64Array(4), -1),
      OutOfRangeError,
    );
    assert.throws(
      () =>
        validateDisjointFloat64Buffers(
          new Float64Array(4),
          new Float64Array(4),
          MAX_BLOCK_FRAMES + 1,
        ),
      LimitExceededError,
    );

    assert.equal(Object.prototype.hasOwnProperty.call(dawPkg, "flushDenormalUnchecked"), false);
    assert.equal((dawPkg as Record<string, unknown>).flushDenormalUnchecked, undefined);
  });
});
