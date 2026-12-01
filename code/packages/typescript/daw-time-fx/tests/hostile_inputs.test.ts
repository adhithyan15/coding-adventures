import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import {
  advancePhase,
  CheckedOverflowError,
  Chorus,
  clampScalar,
  convexMix,
  DelayMode,
  FdnMatrix,
  FdnReverb,
  finalizeEnergySq,
  flushDenormal,
  hermiteInterp,
  LimitExceededError,
  lowpassPole,
  MAX_BLOCK_FRAMES,
  MAX_CHANNELS,
  MAX_DELAY_SECONDS,
  MAX_FEEDBACK,
  MAX_LFO_RATE_HZ,
  MAX_PRE_DELAY_MS,
  MAX_ROOM_SIZE,
  MAX_RT60_SECONDS,
  MAX_SAMPLE_RATE_HZ,
  MAX_STAGES,
  MAX_VOICES,
  NonFiniteInputError,
  NonFiniteOutputError,
  NYQUIST_GUARD_RATIO,
  OutOfRangeError,
  Phaser,
  safeFormatValue,
  safeText,
  secondsToSamplesChecked,
  ShapeMismatchError,
  SUBNORMAL_THRESHOLD,
  TapeDelay,
  TAU,
  ThroughZeroFlanger,
  TimeFxError,
  validateBoundedIntDimension,
  validateChannelBuffers,
  validateNyquistFreq,
  validatePositiveBounded,
  validateRange,
  ZeroDimensionError,
  ZeroDivisionError,
} from "../src/index.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const NON_FINITES: readonly number[] = [
  Number.NaN,
  Number.POSITIVE_INFINITY,
  Number.NEGATIVE_INFINITY,
];

describe("Hostile inputs & Zero-CVE Security Hardening (DAW06)", () => {
  it("CWE-20: rejects NaN, ±Infinity, Symbol, Object.create(null), and throwing objects", () => {
    const throwingObj = {
      toString() {
        throw new Error("boom");
      },
    };
    const hostileScalars: unknown[] = [
      ...NON_FINITES,
      null,
      Symbol("bad"),
      Object.create(null),
      throwingObj,
      "48000",
    ];

    for (const bad of hostileScalars) {
      assert.throws(() => flushDenormal(bad as number), NonFiniteOutputError);
      assert.throws(
        () => secondsToSamplesChecked("delay", bad, 48_000.0),
        NonFiniteInputError
      );
      assert.throws(() => new TapeDelay(bad as number, 2), NonFiniteInputError);
      assert.throws(
        () => new TapeDelay(48_000.0, 2, { delaySeconds: bad as number }),
        NonFiniteInputError
      );
      assert.throws(
        () => new TapeDelay(48_000.0, 2, { feedback: bad as number }),
        NonFiniteInputError
      );
      assert.throws(
        () => new Chorus(48_000.0, 2, { depthMs: bad as number }),
        NonFiniteInputError
      );
      assert.throws(
        () => new ThroughZeroFlanger(48_000.0, 2, { centerDelayMs: bad as number }),
        NonFiniteInputError
      );
      assert.throws(
        () => new Phaser(48_000.0, 2, { minFreqHz: bad as number }),
        NonFiniteInputError
      );
      assert.throws(
        () => new FdnReverb(48_000.0, 2, { rt60Seconds: bad as number }),
        NonFiniteInputError
      );
    }

    assert.throws(() => convexMix(Number.NaN, 0, 0.5), NonFiniteOutputError);
    assert.throws(() => hermiteInterp(0, Number.NaN, 0, 0, 0.5), NonFiniteOutputError);

    // Hostile config objects & invalid enum / boolean values
    for (const badCfg of [null, 42, "cfg", [], new Float64Array(2), new DataView(new ArrayBuffer(8))]) {
      const hostileCfg = badCfg as unknown as Record<string, never>;
      assert.throws(() => new TapeDelay(48_000.0, 2, hostileCfg), ShapeMismatchError);
      assert.throws(() => new Chorus(48_000.0, 2, hostileCfg), ShapeMismatchError);
      assert.throws(
        () => new ThroughZeroFlanger(48_000.0, 2, hostileCfg),
        ShapeMismatchError
      );
      assert.throws(() => new Phaser(48_000.0, 2, hostileCfg), ShapeMismatchError);
      assert.throws(() => new FdnReverb(48_000.0, 2, hostileCfg), ShapeMismatchError);
    }

    assert.throws(
      () => new TapeDelay(48_000.0, 2, { mode: "BadMode" as DelayMode }),
      ShapeMismatchError
    );
    assert.throws(
      () => new ThroughZeroFlanger(48_000.0, 2, { invert: "yes" as unknown as boolean }),
      ShapeMismatchError
    );
    assert.throws(
      () => new FdnReverb(48_000.0, 2, { matrix: "BadMatrix" as FdnMatrix }),
      ShapeMismatchError
    );
  });

  it("Pre-FTZ bounds: rejects -5e-324 (-Number.MIN_VALUE) BEFORE FTZ flushing on [0, max] and positive domains", () => {
    const negSub = -5e-324;
    assert.throws(() => secondsToSamplesChecked("neg", negSub, 48_000.0), OutOfRangeError);
    assert.throws(() => new TapeDelay(negSub, 2), OutOfRangeError);
    assert.throws(
      () => new TapeDelay(48_000.0, 2, { delaySeconds: negSub }),
      OutOfRangeError
    );
    assert.throws(
      () => new TapeDelay(48_000.0, 2, { rightDelaySeconds: negSub }),
      OutOfRangeError
    );
    assert.throws(
      () => new TapeDelay(48_000.0, 2, { dampingHz: negSub }),
      OutOfRangeError
    );
    assert.throws(
      () => new TapeDelay(48_000.0, 2, { wowFlutterRateHz: negSub }),
      OutOfRangeError
    );
    assert.throws(
      () => new TapeDelay(48_000.0, 2, { wowFlutterDepthMs: negSub }),
      OutOfRangeError
    );
    assert.throws(
      () => new TapeDelay(48_000.0, 2, { saturationDrive: negSub }),
      OutOfRangeError
    );
    assert.throws(() => new TapeDelay(48_000.0, 2, { mix: negSub }), OutOfRangeError);
    assert.throws(() => new Chorus(48_000.0, 2, { baseDelayMs: negSub }), OutOfRangeError);
    assert.throws(
      () => new ThroughZeroFlanger(48_000.0, 2, { centerDelayMs: negSub }),
      OutOfRangeError
    );
    assert.throws(() => new Phaser(48_000.0, 2, { minFreqHz: negSub }), OutOfRangeError);
    assert.throws(() => new FdnReverb(48_000.0, 2, { rt60Seconds: negSub }), OutOfRangeError);
    assert.throws(() => new FdnReverb(48_000.0, 2, { roomSize: negSub }), OutOfRangeError);
    assert.throws(() => new FdnReverb(48_000.0, 2, { preDelayMs: negSub }), OutOfRangeError);
  });

  it("CWE-369: zero division and zero dimension rejected cleanly", () => {
    assert.throws(() => new TapeDelay(0.0, 2), ZeroDivisionError);
    assert.throws(() => new TapeDelay(-0.0, 2), ZeroDivisionError);
    assert.throws(() => new TapeDelay(48_000.0, 0), ZeroDimensionError);
    assert.throws(
      () => new TapeDelay(48_000.0, 2, { dampingHz: 0.0 }),
      ZeroDivisionError
    );
    assert.throws(() => new Chorus(48_000.0, 2, { voices: 0 }), ZeroDimensionError);
    assert.throws(() => new Phaser(48_000.0, 2, { stages: 0 }), ZeroDimensionError);
    assert.throws(() => new Phaser(48_000.0, 2, { minFreqHz: 0.0 }), ZeroDivisionError);
    assert.throws(
      () => new Phaser(48_000.0, 2, { minFreqHz: 1.0e-309, maxFreqHz: 1_000.0 }),
      OutOfRangeError
    );
    assert.throws(() => new FdnReverb(48_000.0, 2, { rt60Seconds: 0.0 }), ZeroDivisionError);
  });

  it("CWE-400 / CWE-681: structural caps, safe integers, and range bounds enforced", () => {
    assert.throws(() => new TapeDelay(MAX_SAMPLE_RATE_HZ + 1.0, 2), OutOfRangeError);
    assert.throws(() => new TapeDelay(48_000.0, MAX_CHANNELS + 1), LimitExceededError);
    assert.throws(() => new TapeDelay(48_000.0, 1.5), OutOfRangeError);
    assert.throws(() => new TapeDelay(48_000.0, -1), OutOfRangeError);
    assert.throws(() => new TapeDelay(48_000.0, 1e100), OutOfRangeError);
    assert.throws(
      () => new TapeDelay(48_000.0, Number.MAX_SAFE_INTEGER + 1),
      OutOfRangeError
    );
    assert.throws(
      () => new TapeDelay(48_000.0, 1, { mode: DelayMode.PingPong }),
      ShapeMismatchError
    );
    assert.throws(
      () => new TapeDelay(48_000.0, 2, { delaySeconds: MAX_DELAY_SECONDS + 0.01 }),
      OutOfRangeError
    );
    assert.throws(
      () => TapeDelay.withMaxDelay(48_000.0, 2, MAX_DELAY_SECONDS + 0.1),
      OutOfRangeError
    );
    for (const badFb of [MAX_FEEDBACK + 0.001, -MAX_FEEDBACK - 0.001]) {
      assert.throws(
        () => new TapeDelay(48_000.0, 2, { feedback: badFb }),
        OutOfRangeError
      );
    }

    assert.throws(
      () => new Chorus(48_000.0, 2, { voices: MAX_VOICES + 1 }),
      LimitExceededError
    );
    assert.throws(() => new Chorus(48_000.0, 2, { voices: 1.5 }), OutOfRangeError);
    assert.throws(
      () => new ThroughZeroFlanger(48_000.0, 2, { centerDelayMs: 2.0, depthMs: 2.5 }),
      OutOfRangeError
    );
    const fl = new ThroughZeroFlanger(48_000.0, 2);
    assert.throws(() => fl.currentRelativeDelaySamples(2), ShapeMismatchError);
    assert.throws(() => fl.currentRelativeDelaySamples(-1), ShapeMismatchError);
    assert.throws(() => fl.currentRelativeDelaySamples(0.5), ShapeMismatchError);

    assert.throws(
      () => new Phaser(48_000.0, 2, { stages: MAX_STAGES + 1 }),
      LimitExceededError
    );
    assert.throws(
      () => new Phaser(48_000.0, 2, { maxFreqHz: 48_000.0 * NYQUIST_GUARD_RATIO }),
      OutOfRangeError
    );
    assert.throws(
      () => new Phaser(48_000.0, 2, { minFreqHz: 3_000.0, maxFreqHz: 1_000.0 }),
      OutOfRangeError
    );
    assert.throws(
      () => new FdnReverb(48_000.0, 2, { rt60Seconds: MAX_RT60_SECONDS + 1.0 }),
      OutOfRangeError
    );
    assert.throws(
      () => new FdnReverb(48_000.0, 2, { roomSize: MAX_ROOM_SIZE + 0.1 }),
      OutOfRangeError
    );
    assert.throws(
      () => new FdnReverb(48_000.0, 2, { preDelayMs: MAX_PRE_DELAY_MS + 1.0 }),
      OutOfRangeError
    );

    const phaser = new Phaser(48_000.0, 1);
    const huge = new Float64Array(MAX_BLOCK_FRAMES + 1);
    assert.throws(() => phaser.processBlock([huge]), LimitExceededError);

    assert.throws(
      () => secondsToSamplesChecked("huge", 1.0e305, 384_000.0),
      CheckedOverflowError
    );
    assert.throws(
      () => secondsToSamplesChecked("over", MAX_DELAY_SECONDS + 1.0, MAX_SAMPLE_RATE_HZ),
      LimitExceededError
    );
  });

  it("Planar Float64Array validation: rejects null, undefined, DataView, non-Float64Array, and aliasing", () => {
    const delay = new TapeDelay(48_000.0, 2);

    // Non-array containers
    for (const badList of [
      null,
      undefined,
      new DataView(new ArrayBuffer(16)),
      new Float64Array(4),
      { length: 2, 0: new Float64Array(4), 1: new Float64Array(4) },
    ]) {
      assert.throws(
        () => delay.processBlock(badList as unknown as Float64Array[]),
        ShapeMismatchError
      );
    }

    // Wrong channel count
    assert.throws(() => delay.processBlock([new Float64Array(4)]), ShapeMismatchError);

    // Non-Float64Array channel items (including prototype-spoofed Float64Array)
    const dv = new DataView(new ArrayBuffer(32));
    const f32 = new Float32Array(4);
    const bi = new BigInt64Array(4);
    const plain = [0, 0, 0, 0];
    const spoofArr = Object.setPrototypeOf([0, 0, 0, 0], Float64Array.prototype);
    const spoofObj = Object.create(Float64Array.prototype);
    for (const badCh of [null, undefined, dv, f32, bi, plain, spoofArr, spoofObj]) {
      assert.throws(
        () => delay.processBlock([new Float64Array(4), badCh as unknown as Float64Array]),
        ShapeMismatchError
      );
    }

    // Aliased channels when frames > 0 (same Float64Array OR overlapping ArrayBuffer views)
    const shared = new Float64Array(4);
    assert.throws(() => delay.processBlock([shared, shared]), ShapeMismatchError);

    const rawBuf = new ArrayBuffer(8 * 6);
    const viewA = new Float64Array(rawBuf, 0, 4);
    const viewB = new Float64Array(rawBuf, 16, 4); // overlaps bytes 16..32
    assert.throws(() => delay.processBlock([viewA, viewB]), ShapeMismatchError);

    // Non-overlapping views on same ArrayBuffer ARE permitted
    const viewC = new Float64Array(rawBuf, 0, 3);
    const viewD = new Float64Array(rawBuf, 24, 3);
    delay.processBlock([viewC, viewD]);

    // Input/output aliasing rejected when frames > 0
    const in0 = new Float64Array(4);
    const in1 = new Float64Array(4);
    const out0 = new Float64Array(4);
    const out1 = new Float64Array(4);
    assert.throws(() => delay.processBlock([in0, in1], [in0, in1]), ShapeMismatchError);
    assert.throws(() => delay.processBlock([in0, in1], [out0, in0]), ShapeMismatchError);
    assert.throws(() => delay.processBlock([in0, in1], [out0, out0]), ShapeMismatchError);
    assert.throws(
      () => delay.processBlock([in0, in1], null as unknown as Float64Array[]),
      ShapeMismatchError
    );
    assert.throws(
      () => delay.processBlock([in0, in1], [out0, new Float64Array(2)]),
      ShapeMismatchError
    );

    // Zero-frame empty buffers succeed as no-op
    delay.processBlock([new Float64Array(0), new Float64Array(0)]);
    delay.processBlock(
      [new Float64Array(0), new Float64Array(0)],
      [new Float64Array(0), new Float64Array(0)]
    );
    assert.deepEqual(out0, new Float64Array(4));
    assert.deepEqual(out1, new Float64Array(4));
  });

  it("CWE-190 / CWE-681: extreme finite samples and strict FTZ (+0.0 canonicalization)", () => {
    const sr = 48_000.0;
    const delay = new TapeDelay(sr, 2);
    const dl = new Float64Array([-0.0, 1.0e-35, -1.0e-320, 0.0]);
    const dr = new Float64Array([1.0e-31, -1.0e-40, -0.0, 0.0]);
    delay.processBlock([dl, dr]);
    for (const s of [...dl, ...dr]) {
      assert.ok(Object.is(s, 0.0), `expected +0.0, got ${s}`);
      assert.ok(s === 0.0 || Math.abs(s) >= SUBNORMAL_THRESHOLD);
    }

    const delaySat = new TapeDelay(sr, 2, {
      mode: DelayMode.PingPong,
      delaySeconds: 0.001,
      feedback: 0.995,
      saturationDrive: 1.0,
      mix: 0.5,
    });
    const tl = new Float64Array([Number.MAX_VALUE, -Number.MAX_VALUE, 1.0e250, -1.0e155]);
    const tr = new Float64Array([-Number.MAX_VALUE, Number.MAX_VALUE, -1.0e250, 1.0e155]);
    delaySat.processBlock([tl, tr]);
    assert.ok(tl.every((s) => Number.isFinite(s)));
    assert.ok(tr.every((s) => Number.isFinite(s)));

    const chorus = new Chorus(sr, 2, { voices: MAX_VOICES, feedback: 0.0, mix: 0.5 });
    const cl = new Float64Array([Number.MAX_VALUE, -Number.MAX_VALUE, 1.0e250, 0.0]);
    const cr = new Float64Array([-Number.MAX_VALUE, Number.MAX_VALUE, -1.0e250, 0.0]);
    chorus.processBlock([cl, cr]);
    assert.ok(cl.every((s) => Number.isFinite(s)));
    assert.ok(cr.every((s) => Number.isFinite(s)));

    const flanger = new ThroughZeroFlanger(sr, 2, { feedback: 0.0, mix: 0.7 });
    const fl = new Float64Array([Number.MAX_VALUE, -Number.MAX_VALUE, 1.0e250, 0.0]);
    const fr = new Float64Array([-Number.MAX_VALUE, Number.MAX_VALUE, -1.0e250, 0.0]);
    flanger.processBlock([fl, fr]);
    assert.ok(fl.every((s) => Number.isFinite(s)));
    assert.ok(fr.every((s) => Number.isFinite(s)));

    const phaser = new Phaser(sr, 2, { stages: MAX_STAGES, feedback: 0.995 });
    const pl = new Float64Array([1.0e155, -1.0e155, 1.0e250, -1.0e250]);
    const pr = new Float64Array([-1.0e155, 1.0e155, -1.0e250, 1.0e250]);
    phaser.processBlock([pl, pr]);
    assert.ok(pl.every((s) => Number.isFinite(s)));
    assert.ok(pr.every((s) => Number.isFinite(s)));

    const reverb = new FdnReverb(sr, 2, { matrix: FdnMatrix.Householder });
    const rl = new Float64Array([1.0e155, -1.0e155, 1.0e250, -1.0e250]);
    const rr = new Float64Array([-1.0e155, 1.0e155, -1.0e250, 1.0e250]);
    reverb.processBlock([rl, rr]);
    assert.ok(rl.every((s) => Number.isFinite(s)));
    assert.ok(rr.every((s) => Number.isFinite(s)));

    // Energy queries clamp +Inf to Number.MAX_VALUE and flush sub-FTZ to +0.0.
    const dHuge = new TapeDelay(48_000.0, 1);
    dHuge.processBlock([new Float64Array([1.0e200])]);
    assert.ok(Number.isFinite(dHuge.totalEnergySq()) && dHuge.totalEnergySq() <= Number.MAX_VALUE);

    const dTiny = new TapeDelay(48_000.0, 1);
    dTiny.processBlock([new Float64Array([1.0e-20])]);
    assert.ok(Object.is(dTiny.totalEnergySq(), 0.0));

    const rHuge = new FdnReverb(48_000.0, 1, { preDelayMs: 0.0 });
    rHuge.processBlock([new Float64Array([1.0e200])]);
    assert.ok(Number.isFinite(rHuge.tankEnergy()) && rHuge.tankEnergy() <= Number.MAX_VALUE);

    const rTiny = new FdnReverb(48_000.0, 1, { preDelayMs: 0.0 });
    rTiny.processBlock([new Float64Array([1.0e-20])]);
    assert.ok(Object.is(rTiny.tankEnergy(), 0.0));
  });

  it("Strict transactional error atomicity across all 5 processors (NaN & mid-block NonFiniteOutput)", () => {
    const sr = 48_000.0;
    const l = new Float64Array([0.25, 0.5, 0.75, 1.0]);
    const r = new Float64Array([0.25, 0.5, 0.75, Number.NaN]);

    const processors = [
      new TapeDelay(sr, 2),
      new Chorus(sr, 2),
      new ThroughZeroFlanger(sr, 2),
      new Phaser(sr, 2),
      new FdnReverb(sr, 2),
    ];
    for (const proc of processors) {
      const snap = proc.clone();
      assert.throws(() => proc.processBlock([l, r]), NonFiniteInputError);
      assert.deepEqual(l, new Float64Array([0.25, 0.5, 0.75, 1.0]));
      assert.ok(Number.isNaN(r[3]));
      // Verify clone and proc remain identical on valid input
      const a1 = new Float64Array([0.1, 0.2, 0.3, 0.4]);
      const a2 = new Float64Array([-0.1, -0.2, -0.3, -0.4]);
      const b1 = new Float64Array(a1);
      const b2 = new Float64Array(a2);
      proc.processBlock([a1, a2]);
      snap.processBlock([b1, b2]);
      assert.deepEqual(a1, b1);
      assert.deepEqual(a2, b2);
    }

    // Mid-block NonFiniteOutput rollback on TapeDelay
    const linDelay = new TapeDelay(1_000.0, 1, {
      delaySeconds: 0.002,
      feedback: 0.995,
      dampingHz: 450.0,
      wowFlutterDepthMs: 0.0,
      saturationDrive: 0.0,
      mix: 1.0,
    });
    linDelay.processBlock([new Float64Array([0.1, 0.2, 0.3, 0.4])]);
    const snapDelay = linDelay.clone();
    const overflowBlock = new Float64Array([
      0.25,
      Number.MAX_VALUE,
      Number.MAX_VALUE,
      Number.MAX_VALUE,
      Number.MAX_VALUE,
      Number.MAX_VALUE,
    ]);
    const origOverflow = new Float64Array(overflowBlock);
    assert.throws(() => linDelay.processBlock([overflowBlock]), NonFiniteOutputError);
    assert.deepEqual(overflowBlock, origOverflow);

    const tA = new Float64Array([0.1, -0.2, 0.3, -0.4]);
    const tB = new Float64Array(tA);
    linDelay.processBlock([tA]);
    snapDelay.processBlock([tB]);
    assert.deepEqual(tA, tB);

    // Mid-block NonFiniteOutput rollback on Phaser & FdnReverb
    const phaserOv = new Phaser(48_000.0, 1, {
      stages: 1,
      minFreqHz: 20_000.0,
      maxFreqHz: 22_000.0,
      feedback: 0.995,
    });
    const phaserSnap = phaserOv.clone();
    const pOv = new Float64Array([0.5, Number.MAX_VALUE, Number.MAX_VALUE, Number.MAX_VALUE]);
    assert.throws(() => phaserOv.processBlock([pOv]), NonFiniteOutputError);
    assert.equal(pOv[0], 0.5);
    const p1 = new Float64Array([0.2, -0.1]);
    const p2 = new Float64Array(p1);
    phaserOv.processBlock([p1]);
    phaserSnap.processBlock([p2]);
    assert.deepEqual(p1, p2);

    const revOv = new FdnReverb(48_000.0, 16, { preDelayMs: 0.0 });
    const revSnap = revOv.clone();
    const revOvChs = Array.from(
      { length: 16 },
      () => new Float64Array([0.25, Number.MAX_VALUE, Number.MAX_VALUE])
    );
    assert.throws(() => revOv.processBlock(revOvChs), NonFiniteOutputError);
    assert.equal(revOvChs[0][0], 0.25);
    const r1 = Array.from({ length: 16 }, () => new Float64Array([0.2, -0.1]));
    const r2 = r1.map((ch) => new Float64Array(ch));
    revOv.processBlock(r1);
    revSnap.processBlock(r2);
    assert.deepEqual(r1, r2);
  });

  it("safeFormatValue, CWE-1321 prototype pollution, and VER08a static hygiene", () => {
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.equal(safeFormatValue(Symbol("x")), "Symbol(x)");
    assert.equal(safeFormatValue(123n), "123");
    assert.equal(safeFormatValue("a".repeat(200)).length, 131);
    assert.equal(safeFormatValue(Object.create(null)), "[object Object]");
    assert.equal(
      safeFormatValue({
        toString() {
          throw new Error("boom");
        },
      }),
      "[object Object]"
    );

    // CWE-1321: JSON __proto__ payload must not pollute Object.prototype
    const protoCfg = JSON.parse('{"mix":0.5,"__proto__":{"pollutedTimeFx":true}}');
    const delay = new TapeDelay(48_000.0, 2, protoCfg);
    assert.equal(delay.config().mix, 0.5);
    assert.equal(({} as { pollutedTimeFx?: boolean }).pollutedTimeFx, undefined);

    // Verify required_capabilities.json & package.json & src/*.ts
    const capPath = path.resolve(__dirname, "../../required_capabilities.json");
    const cap = JSON.parse(fs.readFileSync(capPath, "utf-8"));
    assert.equal(cap.package, "typescript/daw-time-fx");
    assert.deepEqual(cap.capabilities, []);

    const pkgPath = path.resolve(__dirname, "../../package.json");
    const pkg = JSON.parse(fs.readFileSync(pkgPath, "utf-8"));
    assert.deepEqual(pkg.dependencies, {});

    const srcDir = path.resolve(__dirname, "../../src");
    const files = fs.readdirSync(srcDir).filter((f) => f.endsWith(".ts"));
    for (const f of files) {
      const code = fs.readFileSync(path.join(srcDir, f), "utf-8");
      assert.ok(!code.includes("node:"));
      assert.ok(!code.includes("eval("));
      assert.ok(!code.includes("Function("));
      assert.ok(!code.includes("RegExp"));
    }
  });

  it("A1 Runtime Encapsulation: ES2022 #private fields and no leaked prototype helpers", () => {
    assert.equal(
      (ThroughZeroFlanger.prototype as unknown as Record<string, unknown>).channelPhase,
      undefined
    );

    const processors = [
      new TapeDelay(48_000.0, 2),
      TapeDelay.withMaxDelay(48_000.0, 2, 0.5),
      new Chorus(48_000.0, 2),
      new ThroughZeroFlanger(48_000.0, 2),
      new Phaser(48_000.0, 2),
      new FdnReverb(48_000.0, 2),
    ];

    for (const proc of processors) {
      assert.deepEqual(Object.getOwnPropertyNames(proc), []);
      assert.deepEqual(Object.keys(proc), []);
      const rec = proc as unknown as Record<string, unknown>;
      for (const leaked of [
        "_sampleRateHz",
        "_channels",
        "_config",
        "_lines",
        "_lpState",
        "_lfoPhase",
        "_refLines",
        "_modLines",
        "_state",
        "_tankLines",
        "_preDelayLines",
        "_delayLengths",
        "_lineGains",
      ]) {
        assert.equal(rec[leaked], undefined);
      }
      const cloned = proc.clone();
      assert.deepEqual(Object.getOwnPropertyNames(cloned), []);
    }

    // Mutating returned config() copy does not affect internal frozen config.
    const delay = new TapeDelay(48_000.0, 2);
    const leakedCfg = delay.config();
    leakedCfg.feedback = 999.0;
    assert.equal(delay.config().feedback, 0.4);
  });

  it("A2 CWE-1321: Object.prototype pollution ignored on all 5 processors", () => {
    const proto = Object.prototype as Record<string, unknown>;
    const pollutedKeys: Array<[string, unknown]> = [
      ["mode", "BadMode"],
      ["delaySeconds", 999],
      ["rightDelaySeconds", 999],
      ["feedback", 999],
      ["dampingHz", -1],
      ["wowFlutterRateHz", 999],
      ["wowFlutterDepthMs", 999],
      ["saturationDrive", 999],
      ["mix", Number.NaN],
      ["voices", 999],
      ["rateHz", 999],
      ["baseDelayMs", 999],
      ["depthMs", 999],
      ["phaseSpread", 999],
      ["centerDelayMs", 999],
      ["invert", "bad"],
      ["stages", 999],
      ["minFreqHz", -1],
      ["maxFreqHz", 999999],
      ["matrix", "BadMatrix"],
      ["rt60Seconds", -1],
      ["roomSize", 999],
      ["preDelayMs", 999],
    ];

    for (const [k, v] of pollutedKeys) {
      proto[k] = v;
    }
    try {
      const delay = new TapeDelay(48_000.0, 2, {});
      assert.equal(delay.config().mix, 0.35);
      assert.equal(delay.config().feedback, 0.4);
      delay.setConfig({});
      assert.equal(delay.config().mode, DelayMode.Stereo);

      const delayMax = TapeDelay.withMaxDelay(48_000.0, 2, 0.5, {});
      assert.equal(delayMax.config().mix, 0.35);

      const chorus = new Chorus(48_000.0, 2, {});
      assert.equal(chorus.config().voices, 4);
      assert.equal(chorus.config().mix, 0.5);

      const flanger = new ThroughZeroFlanger(48_000.0, 2, {});
      assert.equal(flanger.config().invert, true);
      assert.equal(flanger.config().mix, 0.7);

      const phaser = new Phaser(48_000.0, 2, {});
      assert.equal(phaser.config().stages, 6);
      assert.equal(phaser.config().mix, 0.5);

      const reverb = new FdnReverb(48_000.0, 2, {});
      assert.equal(reverb.config().matrix, FdnMatrix.Hadamard);
      assert.equal(reverb.config().rt60Seconds, 1.8);

      // Object.create(null) empty config also works cleanly
      const nullProtoDelay = new TapeDelay(48_000.0, 2, Object.create(null));
      assert.equal(nullProtoDelay.config().mix, 0.35);
    } finally {
      for (const [k] of pollutedKeys) {
        delete proto[k];
      }
    }
  });

  it("A3 safeText & error constructors handle Symbol, null, Object.create(null), and throwing objects", () => {
    const badText: unknown[] = [
      Symbol("sym"),
      null,
      undefined,
      Object.create(null),
      {
        toString() {
          throw new Error("boom");
        },
      },
    ];

    assert.equal(safeText("plain"), "plain");
    assert.equal(safeText(Symbol("s")), "Symbol(s)");
    assert.equal(safeText(null), "null");

    for (const bad of badText) {
      const s = bad as string;
      assert.equal(new TimeFxError("NON_FINITE", s).code, "NON_FINITE");
      assert.equal(new NonFiniteInputError(s).code, "NON_FINITE");
      assert.equal(new OutOfRangeError(s, s).code, "OUT_OF_RANGE");
      assert.equal(new ZeroDivisionError(s).code, "ZERO_DIVISION");
      assert.equal(new ZeroDimensionError(s).code, "ZERO_DIMENSION");
      assert.equal(new LimitExceededError(s, 5, 2).code, "LIMIT_EXCEEDED");
      assert.equal(new CheckedOverflowError(s).code, "CHECKED_OVERFLOW");
      assert.equal(new ShapeMismatchError(s).code, "SHAPE_MISMATCH");
    }
  });

  it("B6: validate* helpers and exported math helpers fail closed on NaN bounds and hostile args", () => {
    // validateRange / validatePositiveBounded / validateBoundedIntDimension
    assert.throws(() => validateRange("x", 0.5, Number.NaN, 1.0), NonFiniteInputError);
    assert.throws(
      () => validateRange("x", 0.5, 0.0, Number.POSITIVE_INFINITY),
      NonFiniteInputError
    );
    assert.throws(() => validateRange("x", 0.5, 2.0, 1.0), OutOfRangeError);

    assert.throws(() => validatePositiveBounded("x", 0.5, Number.NaN, 1.0), NonFiniteInputError);
    assert.throws(() => validatePositiveBounded("x", 0.5, 0.0, 1.0), OutOfRangeError);
    assert.throws(() => validatePositiveBounded("x", 0.5, 2.0, 1.0), OutOfRangeError);

    assert.throws(
      () => validateBoundedIntDimension("x", 1, "MAX", Number.NaN),
      NonFiniteInputError
    );
    assert.throws(() => validateBoundedIntDimension("x", 1, "MAX", 0), OutOfRangeError);
    assert.throws(() => validateBoundedIntDimension("x", 1, "MAX", 1.5), OutOfRangeError);

    // validateNyquistFreq validates sampleRateHz first
    assert.throws(() => validateNyquistFreq("f", 440.0, Number.NaN), NonFiniteInputError);
    assert.throws(() => validateNyquistFreq("f", 440.0, 0.0), ZeroDivisionError);
    assert.throws(() => validateNyquistFreq("f", 440.0, -10.0), OutOfRangeError);

    // validateChannelBuffers validates expectedChannels first
    assert.throws(() => validateChannelBuffers([], Number.NaN), NonFiniteInputError);
    assert.throws(() => validateChannelBuffers([], 0), ZeroDimensionError);
    assert.throws(() => validateChannelBuffers([], MAX_CHANNELS + 1), LimitExceededError);

    // lowpassPole hostile inputs
    assert.throws(() => lowpassPole("bad" as unknown as number, 0), ZeroDivisionError);
    assert.throws(
      () => lowpassPole(null as unknown as number, null as unknown as number),
      NonFiniteInputError
    );
    assert.throws(() => lowpassPole("bad" as unknown as number, 48_000.0), NonFiniteInputError);
    assert.throws(() => lowpassPole(-1.0, 48_000.0), OutOfRangeError);
    assert.throws(() => lowpassPole(24_000.0, 48_000.0), OutOfRangeError);
    assert.ok(Math.abs(lowpassPole(1_000.0, 48_000.0) - Math.exp((-TAU * 1_000.0) / 48_000.0)) < 1e-15);

    // advancePhase hostile inputs and wrapping
    assert.throws(
      () => advancePhase("bad" as unknown as number, 0, 48_000.0),
      NonFiniteInputError
    );
    assert.throws(() => advancePhase(0.5, 10.0, 0.0), ZeroDivisionError);
    assert.throws(
      () => advancePhase(Number.NEGATIVE_INFINITY, 1.0, 48_000.0),
      NonFiniteInputError
    );
    assert.throws(() => advancePhase(0.5, -1.0, 48_000.0), OutOfRangeError);
    assert.throws(() => advancePhase(0.5, MAX_LFO_RATE_HZ + 1.0, 48_000.0), OutOfRangeError);
    assert.throws(() => advancePhase(0.5, Number.NaN, 48_000.0), NonFiniteInputError);
    const wrappedNegZeroRate = advancePhase(-0.1, 0.0, 48_000.0);
    assert.ok(wrappedNegZeroRate >= 0.0 && wrappedNegZeroRate < TAU);
    assert.equal(advancePhase(TAU, 0.0, 48_000.0), 0.0);

    // clampScalar hostile inputs
    assert.throws(() => clampScalar("bad" as unknown as number, 0, 1), NonFiniteInputError);
    assert.throws(() => clampScalar(0.5, Number.NaN, Number.NaN), NonFiniteInputError);
    assert.throws(() => clampScalar(0.5, 2.0, 1.0), OutOfRangeError);
    assert.equal(clampScalar(-1.0, 0.0, 1.0), 0.0);
    assert.equal(clampScalar(2.0, 0.0, 1.0), 1.0);
    assert.equal(clampScalar(0.5, 0.0, 1.0), 0.5);

    // finalizeEnergySq hostile inputs
    for (const badEnergy of ["bad", null, undefined, Symbol("e"), Number.NaN, Number.NEGATIVE_INFINITY]) {
      assert.throws(() => finalizeEnergySq(badEnergy as number), NonFiniteInputError);
    }
    assert.throws(() => finalizeEnergySq(-1.0), OutOfRangeError);
    assert.equal(finalizeEnergySq(Number.POSITIVE_INFINITY), Number.MAX_VALUE);
    assert.equal(finalizeEnergySq(1.0), 1.0);

    // convexMix & hermiteInterp hostile inputs
    assert.throws(() => convexMix("bad" as unknown as number, 0, 0.5), NonFiniteOutputError);
    assert.throws(() => convexMix(0, 1, Number.POSITIVE_INFINITY), NonFiniteOutputError);
    assert.throws(
      () => hermiteInterp("bad" as unknown as number, 0, 0, 0, 0.5),
      NonFiniteOutputError
    );
    assert.throws(() => hermiteInterp(0, 0, 0, 0, Number.POSITIVE_INFINITY), NonFiniteOutputError);
    assert.throws(() => hermiteInterp(0, 0, 0, 0, -0.1), OutOfRangeError);
    assert.throws(() => hermiteInterp(0, 0, 0, 0, 1.1), OutOfRangeError);
    assert.ok(TimeFxError.prototype.isPrototypeOf(new NonFiniteInputError("x")));
  });
});
