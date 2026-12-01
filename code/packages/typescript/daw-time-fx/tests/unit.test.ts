import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { parseWarrant } from "@coding-adventures/test-bootstrap";
import {
  advancePhase,
  Chorus,
  convexMix,
  DelayMode,
  FDN_CHANNELS,
  FdnMatrix,
  FdnReverb,
  flushDenormal,
  hermiteInterp,
  MAX_DELAY_SECONDS,
  Phaser,
  SUBNORMAL_THRESHOLD,
  TapeDelay,
  TAU,
  ThroughZeroFlanger,
} from "../src/index.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

function gcd(aStart: number, bStart: number): number {
  let a = aStart;
  let b = bStart;
  while (b !== 0) {
    const t = a % b;
    a = b;
    b = t;
  }
  return a;
}

describe("DAW06 Unit Tests (TapeDelay, Chorus, ThroughZeroFlanger, Phaser, FdnReverb)", () => {
  it("TapeDelay: stereo and ping-pong impulse echo and monotonic ringdown decay", () => {
    const sr = 1_000.0;
    const stereo = new TapeDelay(sr, 2, {
      mode: DelayMode.Stereo,
      delaySeconds: 0.01,
      rightDelaySeconds: 0.02,
      feedback: 0.5,
      dampingHz: 450.0,
      wowFlutterRateHz: 0.0,
      wowFlutterDepthMs: 0.0,
      saturationDrive: 0.0,
      mix: 1.0,
    });
    assert.equal(stereo.sampleRateHz(), sr);
    assert.equal(stereo.channels(), 2);
    assert.equal(stereo.config().mode, DelayMode.Stereo);

    const l = new Float64Array(64);
    const r = new Float64Array(64);
    l[0] = 1.0;
    stereo.processBlock([l, r]);
    assert.ok(Math.abs(l[10] - 1.0) < 1e-12);
    assert.deepEqual(r, new Float64Array(64));

    // Out-of-place processing leaves input untouched and matches clone.
    const stereoClone = stereo.clone();
    const inL = new Float64Array([0.25, -0.5, 0.75, 0.0]);
    const inR = new Float64Array([0.1, 0.2, -0.3, 0.4]);
    const outL = new Float64Array(4);
    const outR = new Float64Array(4);
    stereo.processBlock([inL, inR], [outL, outR]);
    assert.deepEqual(inL, new Float64Array([0.25, -0.5, 0.75, 0.0]));
    const cmpL = new Float64Array(inL);
    const cmpR = new Float64Array(inR);
    stereoClone.processBlock([cmpL, cmpR]);
    assert.deepEqual(outL, cmpL);
    assert.deepEqual(outR, cmpR);

    stereo.reset();
    assert.equal(stereo.totalEnergySq(), 0.0);

    const ping = new TapeDelay(sr, 2, {
      mode: DelayMode.PingPong,
      delaySeconds: 0.01,
      rightDelaySeconds: null,
      feedback: 0.5,
      dampingHz: 450.0,
      wowFlutterRateHz: 0.0,
      wowFlutterDepthMs: 0.0,
      saturationDrive: 0.0,
      mix: 1.0,
    });
    const pl = new Float64Array(64);
    const pr = new Float64Array(64);
    pl[0] = 1.0;
    ping.processBlock([pl, pr]);
    assert.ok(Math.abs(pl[10] - 1.0) < 1e-12);
    assert.ok(Math.abs(pr[20]) > 0.1);

    // Monotonic Lyapunov energy decay with saturation and PingPong.
    const delay = new TapeDelay(48_000.0, 2, {
      mode: DelayMode.PingPong,
      delaySeconds: 0.01,
      feedback: 0.995,
      wowFlutterDepthMs: 0.0,
      saturationDrive: 1.0,
      mix: 1.0,
    });
    const dl = new Float64Array(512);
    const dr = new Float64Array(512);
    dl[0] = 0.9;
    dr[0] = -0.7;
    delay.processBlock([dl, dr]);
    let prevEnergy = delay.totalEnergySq();
    assert.ok(prevEnergy > 0.0);

    for (let block = 0; block < 8; block++) {
      const zl = new Float64Array(512);
      const zr = new Float64Array(512);
      delay.processBlock([zl, zr]);
      const nextEnergy = delay.totalEnergySq();
      assert.ok(nextEnergy <= prevEnergy, `energy grew from ${prevEnergy} to ${nextEnergy}`);
      prevEnergy = nextEnergy;
    }
  });

  it("TapeDelay: withMaxDelay, setConfig buffer growth, and fractional interpolation paths", () => {
    const delay = TapeDelay.withMaxDelay(1_000.0, 1, 0.004, {
      delaySeconds: 0.0005, // 0.5 samples (< 1.0 -> feedforward linear branch)
      wowFlutterRateHz: 0.0,
      wowFlutterDepthMs: 0.0,
      saturationDrive: 0.0,
      mix: 1.0,
    });
    const sig1 = new Float64Array([1.0, 0.0, 0.0, 0.0]);
    delay.processBlock([sig1]);
    assert.ok(Math.abs(sig1[0] - 0.5) < 1e-12);

    // setConfig without growing and with growing preserves prior history.
    delay.setConfig({
      delaySeconds: 0.0015,
      wowFlutterDepthMs: 0.0,
      feedback: 0.0,
      saturationDrive: 0.0,
      mix: 1.0,
    });
    const sig2 = new Float64Array([0.0, 0.0]);
    delay.processBlock([sig2]);
    assert.ok(sig2.every((v) => Number.isFinite(v)));

    delay.setConfig({
      delaySeconds: 0.02,
      wowFlutterDepthMs: 0.0,
      feedback: 0.0,
      saturationDrive: 0.0,
      mix: 1.0,
    });
    assert.equal(delay.config().delaySeconds, 0.02);
    delay.reset();
    const sig3 = new Float64Array(32);
    sig3[0] = 1.0;
    delay.processBlock([sig3]);
    assert.ok(Math.abs(sig3[20] - 1.0) < 1e-12);

    // Wraparound commit when frames >= ring buffer capacity.
    const small = new TapeDelay(1_000.0, 1, { delaySeconds: 0.002, wowFlutterDepthMs: 0.0 });
    const longSig = new Float64Array(64);
    longSig.fill(0.25);
    small.processBlock([longSig]);
    assert.ok(small.totalEnergySq() > 0.0);

    // Full MAX_DELAY_SECONDS allocation succeeds.
    const full = TapeDelay.withMaxDelay(48_000.0, 2, MAX_DELAY_SECONDS);
    assert.equal(full.channels(), 2);
  });

  it("ThroughZeroFlanger: crosses zero relative delay and cancels when invert=true", () => {
    const sr = 48_000.0;
    const flanger = new ThroughZeroFlanger(sr, 2, {
      centerDelayMs: 2.0,
      depthMs: 1.5,
      rateHz: 10.0,
      feedback: 0.0,
      phaseSpread: 0.0,
      invert: true,
      mix: 1.0,
    });
    assert.equal(flanger.sampleRateHz(), sr);
    assert.equal(flanger.channels(), 2);
    assert.equal(flanger.config().invert, true);

    let sawNeg = false;
    let sawPos = false;
    const bufL = new Float64Array(256).fill(0.5);
    const bufR = new Float64Array(256).fill(0.5);
    for (let i = 0; i < 30; i++) {
      flanger.processBlock([bufL, bufR]);
      const rel = flanger.currentRelativeDelaySamples(0);
      if (rel < -1.0) sawNeg = true;
      if (rel > 1.0) sawPos = true;
    }
    assert.ok(sawNeg && sawPos, "must cross both sides of zero delay");

    const clone = flanger.clone();
    assert.equal(clone.currentRelativeDelaySamples(1), flanger.currentRelativeDelaySamples(1));
    flanger.reset();
    assert.equal(flanger.currentRelativeDelaySamples(0), 0.0);

    // Exact cancellation at depth = 0, feedback = 0, invert = true, mix = 1.0.
    const cancel = new ThroughZeroFlanger(sr, 1, {
      centerDelayMs: 2.0,
      depthMs: 0.0,
      rateHz: 0.0,
      feedback: 0.0,
      phaseSpread: 0.0,
      invert: true,
      mix: 1.0,
    });
    const sig = new Float64Array(512);
    for (let n = 0; n < sig.length; n++) {
      sig[n] = Math.sin((2.0 * Math.PI * 440.0 * n) / sr);
    }
    cancel.processBlock([sig]);
    assert.ok(sig.every((s) => s === 0.0));

    // invert = false doubles constructively (averaged by 0.5 -> equals delayed signal).
    const add = new ThroughZeroFlanger(sr, 1, {
      centerDelayMs: 0.01, // < 1 sample
      depthMs: 0.0,
      rateHz: 0.0,
      invert: false,
      mix: 1.0,
    });
    const outMono = new Float64Array(8);
    add.processBlock([new Float64Array([1, 0, 0, 0, 0, 0, 0, 0])], [outMono]);
    assert.ok(outMono.every((v) => Number.isFinite(v)));
  });

  it("Chorus & Phaser: clean output, getters, clone, reset, and out-of-place processing", () => {
    const sr = 48_000.0;
    const chorus = new Chorus(sr, 2);
    const phaser = new Phaser(sr, 2);
    assert.equal(chorus.sampleRateHz(), sr);
    assert.equal(chorus.channels(), 2);
    assert.equal(chorus.config().voices, 4);
    assert.equal(phaser.sampleRateHz(), sr);
    assert.equal(phaser.channels(), 2);
    assert.equal(phaser.config().stages, 6);

    const l = new Float64Array(512);
    for (let n = 0; n < l.length; n++) {
      l[n] = 0.5 * Math.sin((2.0 * Math.PI * 330.0 * n) / sr);
    }
    const r = new Float64Array(l);
    chorus.processBlock([l, r]);
    phaser.processBlock([l, r]);
    assert.ok(l.every((s) => Number.isFinite(s)));
    assert.ok(r.every((s) => Number.isFinite(s)));

    // Mono + < 1 sample delay path in Chorus
    const monoChorus = new Chorus(1_000.0, 1, {
      voices: 2,
      baseDelayMs: 0.2,
      depthMs: 0.1,
      feedback: 0.3,
      mix: 0.5,
    });
    const monoOut = new Float64Array(16);
    monoChorus.processBlock([new Float64Array(16).fill(0.4)], [monoOut]);
    assert.ok(monoOut.every((s) => Number.isFinite(s)));
    const chorusClone = monoChorus.clone();
    assert.equal(chorusClone.config().voices, 2);
    monoChorus.reset();

    // Mono Phaser out-of-place + clone/reset
    const monoPhaser = new Phaser(sr, 1, { stages: 4 });
    const pOut = new Float64Array(16);
    monoPhaser.processBlock([new Float64Array(16).fill(0.25)], [pOut]);
    const phaserClone = monoPhaser.clone();
    assert.equal(phaserClone.config().stages, 4);
    monoPhaser.reset();
  });

  it("FdnReverb: coprime prime delay lengths, Hadamard/Householder Lyapunov decay, and 10ch tap", () => {
    for (const matrix of [FdnMatrix.Hadamard, FdnMatrix.Householder]) {
      const rev = new FdnReverb(48_000.0, 2, {
        matrix,
        rt60Seconds: 1.5,
        roomSize: 1.0,
        preDelayMs: 0.0,
        mix: 1.0,
      });
      assert.equal(rev.sampleRateHz(), 48_000.0);
      assert.equal(rev.channels(), 2);
      assert.equal(rev.config().matrix, matrix);

      const lens = rev.delayLengths();
      assert.equal(lens.length, FDN_CHANNELS);
      for (let i = 0; i < FDN_CHANNELS; i++) {
        for (let j = i + 1; j < FDN_CHANNELS; j++) {
          assert.notEqual(lens[i], lens[j]);
          assert.equal(gcd(lens[i], lens[j]), 1);
        }
      }
      assert.ok(
        rev.lineGains().every((g) => g < 1.0 && (g === 0.0 || g >= SUBNORMAL_THRESHOLD))
      );

      const l = new Float64Array(256);
      const r = new Float64Array(256);
      l[0] = 1.0;
      r[0] = -0.5;
      rev.processBlock([l, r]);

      let prevV = rev.tankEnergy();
      assert.ok(prevV > 0.0);
      for (let step = 0; step < 32; step++) {
        const zl = new Float64Array(128);
        const zr = new Float64Array(128);
        rev.processBlock([zl, zr]);
        const nextV = rev.tankEnergy();
        assert.ok(
          nextV <= prevV + 1e-12,
          `Lyapunov tank energy increased: ${prevV} -> ${nextV}`
        );
        prevV = nextV;
      }
      assert.ok(prevV < 1.0);

      const revClone = rev.clone();
      assert.equal(revClone.tankEnergy(), rev.tankEnergy());
      rev.reset();
      assert.equal(rev.tankEnergy(), 0.0);
    }

    // Exercise low sample rate prime snapping (n <= 2, even, multiples of 3, >= 5) and >= 9 channel tap.
    const rev10 = new FdnReverb(1.0, 10, {
      roomSize: 0.1,
      rt60Seconds: 2.0,
      preDelayMs: 0.0,
    });
    const lens10 = rev10.delayLengths();
    assert.deepEqual(lens10, [2, 3, 5, 7, 11, 13, 17, 19]);
    const in10 = Array.from({ length: 10 }, (_, i) => new Float64Array([i === 0 ? 1.0 : 0.0, 0.0]));
    const out10 = Array.from({ length: 10 }, () => new Float64Array(2));
    rev10.processBlock(in10, out10);
    assert.ok(out10.every((ch) => Number.isFinite(ch[0]) && Number.isFinite(ch[1])));

    // Exercise overflow-safe > 1e290 scaling in FdnReverb unitary matrix & tap output.
    const revBig = new FdnReverb(1.0, 1, {
      matrix: FdnMatrix.Hadamard,
      roomSize: 0.1,
      rt60Seconds: 10.0,
      preDelayMs: 0.0,
      mix: 1.0,
    });
    const bigBuf = new Float64Array([Number.MAX_VALUE, -Number.MAX_VALUE, Number.MAX_VALUE, -Number.MAX_VALUE]);
    revBig.processBlock([bigBuf]);
    assert.ok(bigBuf.every((v) => Number.isFinite(v)));
  });

  it("Math helpers: hermiteInterp, convexMix, advancePhase, and flushDenormal edge cases", () => {
    assert.equal(convexMix(10.0, 20.0, 0.0), 10.0);
    assert.equal(convexMix(10.0, 20.0, 1.0), 20.0);
    assert.ok(convexMix(Number.MAX_VALUE, Number.MAX_VALUE, 0.5) >= Number.MAX_VALUE * 0.999999999);
    assert.ok(convexMix(-Number.MAX_VALUE, -Number.MAX_VALUE, 0.5) <= -Number.MAX_VALUE * 0.999999999);
    assert.equal(convexMix(Number.MAX_VALUE, 0.0, 0.25), 0.75 * Number.MAX_VALUE);

    assert.ok(
      hermiteInterp(Number.MAX_VALUE, Number.MAX_VALUE, Number.MAX_VALUE, Number.MAX_VALUE, 0.5) >=
        Number.MAX_VALUE * 0.999999999
    );
    assert.ok(
      hermiteInterp(
        -Number.MAX_VALUE,
        -Number.MAX_VALUE,
        -Number.MAX_VALUE,
        -Number.MAX_VALUE,
        0.5
      ) <=
        -Number.MAX_VALUE * 0.999999999
    );
    assert.ok(Number.isFinite(hermiteInterp(1.5e291, -1.5e291, 1.5e291, -1.5e291, 0.3)));

    const wrapped = advancePhase(TAU - 0.1, 10.0, 100.0);
    assert.ok(wrapped >= 0.0 && wrapped < TAU);
    assert.equal(advancePhase(1.23, 0.0, 48_000.0), 1.23);
    assert.ok(Object.is(flushDenormal(-0.0), 0.0));
  });

  it("Warrant: daw-time-fx.warrant matches code/specs/daw-time-fx.warrant and parses cleanly", () => {
    const pkgWarrantPath = path.resolve(__dirname, "../../daw-time-fx.warrant");
    const specWarrantPath = path.resolve(__dirname, "../../../../../specs/daw-time-fx.warrant");
    const pkgBytes = fs.readFileSync(pkgWarrantPath);
    const specBytes = fs.readFileSync(specWarrantPath);
    assert.equal(Buffer.compare(pkgBytes, specBytes), 0);

    const parsed = parseWarrant(pkgBytes.toString("utf-8"));
    assert.equal(parsed.name, "daw_time_fx");
    assert.ok(parsed.operations.size >= 12);
    assert.ok(parsed.claims.length >= 2);
  });
});
