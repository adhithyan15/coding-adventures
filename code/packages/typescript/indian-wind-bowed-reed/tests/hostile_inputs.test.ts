import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { parseWarrant } from "@coding-adventures/test-bootstrap";
import {
  Bansuri,
  DcBlocker,
  FormantBank,
  FormantFilter,
  Harmonium,
  InstrumentError,
  InvalidConfigurationError,
  InvalidInputError,
  InvalidVoiceIndexError,
  LimitExceededError,
  MAX_BLOCK_SAMPLES,
  MAX_BRIDGE_COUPLING,
  MAX_DELAY_SAMPLES,
  MAX_DETUNE_CENTS,
  MAX_DRONE_STOPS,
  MAX_FORMANTS,
  MAX_FREQ_HZ,
  MAX_GLIDE_SECONDS,
  MAX_MAIN_STRINGS,
  MAX_MEEND_CENTS,
  MAX_ORNAMENT_CENTS,
  MAX_POLE_RADIUS,
  MAX_SAMPLE_RATE_HZ,
  MAX_TARAF_STRINGS,
  MAX_VOICES,
  MIN_FREQ_HZ,
  MIN_SAMPLE_RATE_HZ,
  NonFiniteInputError,
  NonFiniteOutputError,
  OnePoleLoss,
  OutOfRangeError,
  PitchExpression,
  ReedBankMode,
  SHRUTI_22_RATIOS,
  SUBNORMAL_THRESHOLD,
  Sarangi,
  ShapeMismatchError,
  Shehnai,
  SplitMix64,
  SubnormalInputError,
  TuningSystem,
  WaveguideDelay,
  ZeroDivisionError,
  centsToRatio,
  clampDerivedFreqHz,
  defaultBansuriConfig,
  defaultHarmoniumConfig,
  defaultSarangiConfig,
  defaultShehnaiConfig,
  flushDenormal,
  isFloat64Array,
  maxDerivedFreqHz,
  safeFormatValue,
  safeSoftClip,
  safeText,
  validateAudioBlockNoAlias,
  validateBansuriConfig,
  validateBlockLen,
  validateBridgeCoupling,
  validateDroneStop,
  validateFinite,
  validateFormantSpec,
  validateFrequencyHz,
  validateHarmoniumConfig,
  validateOutputBuffer,
  validatePoleRadius,
  validatePositiveFinite,
  validatePositiveRangeFinite,
  validateRangeFinite,
  validateSampleRate,
  validateSarangiConfig,
  validateShehnaiConfig,
  validateTarafStringConfig,
} from "../src/index.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const NON_FINITES = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY];
const TINY_SUBNORMAL = 1.0e-35;

describe("Hostile Inputs & Zero-CVE Security Hardening (IND03)", () => {
  it("Exported constants match IND03 contract", () => {
    assert.equal(MIN_SAMPLE_RATE_HZ, 8_000.0);
    assert.equal(MAX_SAMPLE_RATE_HZ, 384_000.0);
    assert.equal(MIN_FREQ_HZ, 20.0);
    assert.equal(MAX_FREQ_HZ, 20_000.0);
    assert.equal(MAX_TARAF_STRINGS, 36);
    assert.equal(MAX_VOICES, 32);
    assert.equal(MAX_BLOCK_SAMPLES, 4_096);
    assert.equal(MAX_FORMANTS, 16);
    assert.equal(MAX_MAIN_STRINGS, 3);
    assert.equal(MAX_DRONE_STOPS, 4);
    assert.equal(MAX_DELAY_SAMPLES, 24_576);
    assert.equal(SUBNORMAL_THRESHOLD, 1.0e-30);
    assert.equal(MAX_POLE_RADIUS, 0.9999);
    assert.equal(MAX_BRIDGE_COUPLING, 0.98);
    assert.equal(MAX_MEEND_CENTS, 2_400.0);
    assert.equal(MAX_ORNAMENT_CENTS, 600.0);
    assert.equal(MAX_GLIDE_SECONDS, 10.0);
    assert.equal(MAX_DETUNE_CENTS, 50.0);
    assert.equal(SHRUTI_22_RATIOS.length, 22);
  });

  it("CWE-20: rejects non-finite inputs before saturation and state mutation", () => {
    for (const bad of NON_FINITES) {
      assert.throws(() => flushDenormal(bad), NonFiniteOutputError);
      assert.throws(() => safeSoftClip(bad), NonFiniteOutputError);
      assert.throws(
        () => clampDerivedFreqHz(bad, 48_000.0),
        (err) => err instanceof NonFiniteInputError && err.field === "freq_hz",
      );
      assert.throws(
        () => clampDerivedFreqHz(440.0, bad),
        (err) => err instanceof NonFiniteInputError && err.field === "sample_rate_hz",
      );
      assert.throws(
        () => validateSampleRate(bad),
        (err) => err instanceof NonFiniteInputError && err.field === "sample_rate_hz",
      );
      assert.throws(
        () => validatePoleRadius("p", bad),
        (err) => err instanceof NonFiniteInputError && err.field === "p",
      );
      assert.throws(
        () => validateBridgeCoupling("k", bad),
        (err) => err instanceof NonFiniteInputError && err.field === "k",
      );

      const bCfg = defaultBansuriConfig(48_000.0);
      bCfg.breathPressure = bad;
      assert.throws(
        () => new Bansuri(bCfg),
        (err) => err instanceof NonFiniteInputError && err.field === "breath_pressure",
      );

      const sCfg = defaultShehnaiConfig(48_000.0);
      sCfg.reedStiffness = bad;
      assert.throws(
        () => new Shehnai(sCfg),
        (err) => err instanceof NonFiniteInputError && err.field === "reed_stiffness",
      );

      const hCfg = defaultHarmoniumConfig(48_000.0);
      hCfg.bellowsCapacity = bad;
      assert.throws(
        () => new Harmonium(hCfg),
        (err) => err instanceof NonFiniteInputError && err.field === "bellows_capacity",
      );

      const sarCfg = defaultSarangiConfig(48_000.0);
      sarCfg.bowForce = bad;
      assert.throws(
        () => new Sarangi(sarCfg),
        (err) => err instanceof NonFiniteInputError && err.field === "bow_force",
      );
    }
  });

  it("CWE-20 / CWE-369: rejects zero divisors, subnormals, and pre-FTZ raw bounds", () => {
    assert.throws(
      () => validateSampleRate(0.0),
      (err) => err instanceof ZeroDivisionError && err.field === "sample_rate_hz",
    );
    assert.throws(
      () => validateSampleRate(-0.0),
      (err) => err instanceof ZeroDivisionError && err.field === "sample_rate_hz",
    );
    assert.throws(
      () => validateSampleRate(TINY_SUBNORMAL),
      (err) => err instanceof SubnormalInputError && err.field === "sample_rate_hz",
    );
    assert.throws(() => validatePositiveFinite("x", 0.0), OutOfRangeError);
    assert.throws(() => validatePositiveFinite("x", -1.0), OutOfRangeError);
    assert.throws(() => validatePositiveFinite("x", TINY_SUBNORMAL), SubnormalInputError);

    const bCfg = defaultBansuriConfig(48_000.0);
    bCfg.baseFreqHz = TINY_SUBNORMAL;
    assert.throws(
      () => validateBansuriConfig(bCfg),
      (err) => err instanceof SubnormalInputError && err.field === "base_freq_hz",
    );

    const sCfg = defaultShehnaiConfig(48_000.0);
    sCfg.reedStiffness = TINY_SUBNORMAL;
    assert.throws(
      () => validateShehnaiConfig(sCfg),
      (err) => err instanceof SubnormalInputError && err.field === "reed_stiffness",
    );

    assert.throws(
      () => validateFormantSpec({ freqHz: TINY_SUBNORMAL, bandwidthHz: 100.0, gain: 1.0 }, 48_000.0),
      (err) => err instanceof SubnormalInputError && err.field === "formant.freq_hz",
    );

    // Pre-FTZ raw numeric bounds: -5e-324 must be rejected on [0.0, ...] BEFORE FTZ flushing
    const negSub = -5e-324;
    assert.throws(() => validateRangeFinite("x", negSub, 0.0, 1.0), OutOfRangeError);
    assert.throws(() => validateRangeFinite("x", 0.5, Number.NaN, 1.0), NonFiniteInputError);
    assert.throws(() => validateRangeFinite("x", 0.5, 0.0, Number.POSITIVE_INFINITY), NonFiniteInputError);
    assert.throws(() => validateRangeFinite("x", 0.5, 2.0, 1.0), OutOfRangeError);
    assert.throws(() => validatePositiveRangeFinite("x", 0.5, 2.0, 1.0), OutOfRangeError);
    assert.throws(() => validateRangeFinite("x", 5e-324, 0.1, 1.0), OutOfRangeError);
    assert.ok(Object.is(validateRangeFinite("x", 5e-324, -1.0, 1.0), 0.0));

    // Canonicalize -0.0 and < 1e-30 to +0.0 on [0.0, ...] domains
    const canonB = defaultBansuriConfig(48_000.0);
    canonB.breathPressure = -0.0;
    canonB.breathNoiseLevel = TINY_SUBNORMAL;
    canonB.boreDamping = -0.0;
    canonB.meendGlideSeconds = TINY_SUBNORMAL;
    canonB.gamakaRateHz = -0.0;
    canonB.gamakaDepthCents = TINY_SUBNORMAL;
    const outB = validateBansuriConfig(canonB);
    assert.ok(Object.is(outB.breathPressure, 0.0));
    assert.ok(Object.is(outB.breathNoiseLevel, 0.0));
    assert.ok(Object.is(outB.boreDamping, 0.0));
    assert.ok(Object.is(outB.meendGlideSeconds, 0.0));
    assert.ok(Object.is(outB.gamakaRateHz, 0.0));
    assert.ok(Object.is(outB.gamakaDepthCents, 0.0));

    const canonSar = defaultSarangiConfig(48_000.0);
    canonSar.bowVelocity = -0.0;
    canonSar.bridgeCoupling = TINY_SUBNORMAL;
    canonSar.tarafStrings[0].coupling = -TINY_SUBNORMAL;
    const outSar = validateSarangiConfig(canonSar);
    assert.ok(Object.is(outSar.bowVelocity, 0.0));
    assert.ok(Object.is(outSar.bridgeCoupling, 0.0));
    assert.ok(Object.is(outSar.tarafStrings[0].coupling, 0.0));
  });

  it("CWE-400 / CWE-119: enforces resource caps, passive poles/bridges, and index bounds", () => {
    assert.throws(() => validateSampleRate(7_999.99), OutOfRangeError);
    assert.throws(() => validateSampleRate(384_000.01), OutOfRangeError);
    assert.equal(validateSampleRate(8_000.0), 8_000.0);
    assert.equal(validateSampleRate(384_000.0), 384_000.0);
    assert.equal(maxDerivedFreqHz(8_000.0), 3_600.0);

    assert.throws(() => validatePoleRadius("p", 1.0), OutOfRangeError);
    assert.throws(() => validatePoleRadius("p", -1.0), OutOfRangeError);
    assert.throws(() => validatePoleRadius("p", MAX_POLE_RADIUS + 0.00005), OutOfRangeError);
    assert.throws(() => new OnePoleLoss(-0.1), OutOfRangeError);
    assert.throws(() => validateBridgeCoupling("k", 1.0), OutOfRangeError);
    assert.throws(() => validateBridgeCoupling("k", -1.0), OutOfRangeError);
    assert.throws(() => validateBridgeCoupling("k", MAX_BRIDGE_COUPLING + 0.001), OutOfRangeError);
    assert.throws(() => new DcBlocker(0.9), OutOfRangeError);
    assert.throws(() => new WaveguideDelay(0), OutOfRangeError);
    assert.throws(() => new WaveguideDelay(MAX_DELAY_SAMPLES + 1), LimitExceededError);

    const tooManyFormants = Array.from({ length: MAX_FORMANTS + 1 }, () => ({
      freqHz: 400.0,
      bandwidthHz: 100.0,
      gain: 1.0,
    }));
    assert.throws(
      () => new FormantBank(tooManyFormants, 48_000.0),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_FORMANTS",
    );

    const sarCfg = defaultSarangiConfig(48_000.0);
    sarCfg.tarafStrings = Array.from({ length: MAX_TARAF_STRINGS + 1 }, () => ({
      freqHz: 261.63,
      damping: 0.1,
      coupling: 0.5,
    }));
    assert.throws(
      () => new Sarangi(sarCfg),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_TARAF_STRINGS",
    );

    const tooBig = new Float64Array(MAX_BLOCK_SAMPLES + 1);
    const bansuri = new Bansuri(defaultBansuriConfig(48_000.0));
    const shehnai = new Shehnai(defaultShehnaiConfig(48_000.0));
    const harmonium = new Harmonium(defaultHarmoniumConfig(48_000.0));
    const sarangi = new Sarangi(defaultSarangiConfig(48_000.0));

    for (const inst of [bansuri, shehnai, harmonium, sarangi]) {
      assert.throws(
        () => inst.renderBlock(tooBig),
        (err) =>
          err instanceof LimitExceededError &&
          err.limit === "MAX_BLOCK_SAMPLES" &&
          err.actual === 4097 &&
          err.max === 4096,
      );
    }

    assert.throws(() => validateBlockLen(1.5), OutOfRangeError);
    assert.throws(() => validateBlockLen(Number.NaN), NonFiniteInputError);
    assert.throws(() => validateBlockLen("bad"), InvalidInputError);
    const normalizedZeroLen = validateBlockLen(-0.0);
    assert.equal(normalizedZeroLen, 0);
    assert.equal(Object.is(normalizedZeroLen, -0), false);
    assert.ok(Object.is(normalizedZeroLen, 0));
    assert.throws(() => harmonium.droneStop(MAX_DRONE_STOPS), InvalidVoiceIndexError);
    assert.throws(() => sarangi.selectMainString(MAX_MAIN_STRINGS), InvalidVoiceIndexError);
    assert.throws(() => sarangi.tarafWaveAmplitude(sarangi.tarafCount), InvalidVoiceIndexError);
  });

  it("Float64Array genuine checks, aliasing rejection, safeText, and prototype-spoofing defense", () => {
    const dv = new DataView(new ArrayBuffer(32));
    const f32 = new Float32Array(4);
    const bi64 = new BigInt64Array(4);
    const plain = [0, 0, 0, 0];
    const spoofedArray = Object.setPrototypeOf(
      [0, 0, 0, 0],
      Float64Array.prototype,
    ) as unknown as Float64Array;
    const spoofedU8 = Object.setPrototypeOf(
      new Uint8Array(32),
      Float64Array.prototype,
    ) as unknown as Float64Array;

    const bansuri = new Bansuri(defaultBansuriConfig(48_000.0));
    const shehnai = new Shehnai(defaultShehnaiConfig(48_000.0));
    const harmonium = new Harmonium(defaultHarmoniumConfig(48_000.0));
    const sarangi = new Sarangi(defaultSarangiConfig(48_000.0));

    for (const badBuf of [null, undefined, dv, f32, bi64, plain, spoofedArray, spoofedU8]) {
      assert.equal(isFloat64Array(badBuf), false);
      assert.throws(() => validateOutputBuffer(badBuf), InvalidInputError);
      assert.throws(() => bansuri.renderBlock(badBuf as unknown as Float64Array), InvalidInputError);
      assert.throws(() => shehnai.renderBlock(badBuf as unknown as Float64Array), InvalidInputError);
      assert.throws(() => harmonium.renderBlock(badBuf as unknown as Float64Array), InvalidInputError);
      assert.throws(() => sarangi.renderBlock(badBuf as unknown as Float64Array), InvalidInputError);
    }
    assert.equal(isFloat64Array(new Float64Array(4)), true);

    // Reject Float64Array views with own shadowing properties (length/byteLength/byteOffset/buffer)
    for (const shadowProp of ["length", "byteLength", "byteOffset", "buffer"] as const) {
      const shadowed = new Float64Array(4);
      Object.defineProperty(shadowed, shadowProp, { value: 1, configurable: true });
      assert.equal(isFloat64Array(shadowed), false);
      assert.throws(() => validateOutputBuffer(shadowed), InvalidInputError);
      assert.throws(() => validateAudioBlockNoAlias([shadowed]), InvalidInputError);
      assert.throws(() => bansuri.renderBlock(shadowed), InvalidInputError);
      assert.throws(() => shehnai.renderBlock(shadowed), InvalidInputError);
      assert.throws(() => harmonium.renderBlock(shadowed), InvalidInputError);
      assert.throws(() => sarangi.renderBlock(shadowed), InvalidInputError);
    }

    // Aliased and overlapping ArrayBuffer views rejected (frames > 0), non-overlapping & 0-len allowed
    const shared = new Float64Array(16);
    assert.throws(() => validateAudioBlockNoAlias([shared, shared]), ShapeMismatchError);
    assert.throws(
      () => validateAudioBlockNoAlias([shared.subarray(0, 8), shared.subarray(4, 12)]),
      ShapeMismatchError,
    );
    validateAudioBlockNoAlias([shared.subarray(0, 8), shared.subarray(8, 16)]);
    validateAudioBlockNoAlias([new Float64Array(0), new Float64Array(0)]);
    assert.throws(() => validateAudioBlockNoAlias("bad"), InvalidInputError);
    assert.throws(() => validateAudioBlockNoAlias([spoofedArray]), InvalidInputError);

    // safeText & safeFormatValue on all error constructors with Symbol, null, Object.create(null), throwing toString
    const sym = Symbol("hostile_sym");
    const nullProto = Object.create(null);
    const throwingObj = {
      toString() {
        throw new Error("boom");
      },
    };
    assert.equal(safeText("ok"), "ok");
    assert.equal(safeText(sym), "Symbol(hostile_sym)");
    assert.equal(safeText(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.equal(safeFormatValue(123n), "123");
    assert.ok(safeFormatValue("x".repeat(200)).endsWith("..."));
    assert.ok(safeFormatValue({ toString: () => "y".repeat(200) }).endsWith("..."));

    for (const hostile of [sym, null, nullProto, throwingObj] as unknown[]) {
      const e0 = new InstrumentError(hostile as string, hostile as string);
      assert.equal(typeof e0.variant, "string");
      assert.equal(typeof e0.message, "string");
      const e1 = new NonFiniteInputError(hostile as string);
      assert.equal(typeof e1.field, "string");
      const e2 = new SubnormalInputError(hostile as string);
      assert.equal(typeof e2.field, "string");
      const e3 = new ZeroDivisionError(hostile as string);
      assert.equal(typeof e3.field, "string");
      const e4 = new OutOfRangeError(hostile as string, hostile as string);
      assert.equal(typeof e4.field, "string");
      const e5 = new LimitExceededError(hostile as string, hostile as number, hostile as number);
      assert.equal(typeof e5.limit, "string");
      const e6 = new InvalidVoiceIndexError(hostile as number, hostile as number);
      assert.equal(typeof e6.message, "string");
      const e7 = new InvalidConfigurationError(hostile as string);
      assert.equal(typeof e7.detail, "string");
      const e8 = new InvalidInputError(hostile as string);
      assert.equal(typeof e8.message, "string");
      const e9 = new ShapeMismatchError(hostile as string);
      assert.equal(typeof e9.detail, "string");

      assert.throws(() => validateFinite(hostile as string, "bad"), InvalidInputError);
      assert.throws(() => new SplitMix64(hostile as bigint), InstrumentError);
    }
  });

  it("ES2022 #private encapsulation, frozen enums/snapshots, and CWE-1321 Object.prototype pollution", () => {
    const bansuri = new Bansuri(defaultBansuriConfig(48_000.0));
    const shehnai = new Shehnai(defaultShehnaiConfig(48_000.0));
    const harmonium = new Harmonium(defaultHarmoniumConfig(48_000.0));
    const sarangi = new Sarangi(defaultSarangiConfig(48_000.0));
    const rng = new SplitMix64(1n);
    const delay = new WaveguideDelay(16);
    const loss = new OnePoleLoss(0.5);
    const dc = new DcBlocker(0.98);
    const formant = new FormantFilter({ freqHz: 500, bandwidthHz: 100, gain: 1.0 }, 48_000);
    const bank = new FormantBank([], 48_000);
    const expr = new PitchExpression(48_000, 440, 0.05, 5.0, 10.0);

    for (const inst of [
      bansuri,
      shehnai,
      harmonium,
      sarangi,
      rng,
      delay,
      loss,
      dc,
      formant,
      bank,
      expr,
    ]) {
      assert.deepEqual(Object.keys(inst), []);
      assert.deepEqual(Object.getOwnPropertyNames(inst), []);
    }

    assert.ok(Object.isFrozen(TuningSystem));
    assert.ok(Object.isFrozen(ReedBankMode));
    assert.ok(Object.isFrozen(SHRUTI_22_RATIOS));
    assert.ok(Object.isFrozen(harmonium.droneStop(0)));

    // CWE-1321 prototype pollution defense
    const proto = Object.prototype as Record<string, unknown>;
    const keys = [
      "sampleRateHz",
      "baseFreqHz",
      "breathPressure",
      "breathNoiseLevel",
      "jetRatio",
      "boreDamping",
      "meendGlideSeconds",
      "gamakaRateHz",
      "gamakaDepthCents",
      "seed",
      "saFreqHz",
      "tuning",
      "reedMode",
      "reedDetuneCents",
      "octaveCoupler",
      "bellowsCapacity",
      "bellowsLeakRate",
      "boxFormants",
      "boxMix",
      "0",
    ];
    try {
      proto.sampleRateHz = 48_000;
      proto.baseFreqHz = 440;
      proto.breathPressure = 0.5;
      proto.breathNoiseLevel = 0.05;
      proto.jetRatio = 0.5;
      proto.boreDamping = 0.3;
      proto.meendGlideSeconds = 0.05;
      proto.gamakaRateHz = 5.0;
      proto.gamakaDepthCents = 10.0;
      proto.seed = 1n;
      proto.saFreqHz = 261.63;
      proto.tuning = TuningSystem.Shruti22;
      proto.reedMode = ReedBankMode.Dual;
      proto.reedDetuneCents = 4.0;
      proto.octaveCoupler = false;
      proto.bellowsCapacity = 1.0;
      proto.bellowsLeakRate = 0.5;
      proto.boxFormants = [];
      proto.boxMix = 0.5;
      proto["0"] = { freqHz: 400, bandwidthHz: 100, gain: 1.0 };

      assert.throws(() => validateBansuriConfig({}), InstrumentError);
      assert.throws(() => validateShehnaiConfig({}), InstrumentError);
      assert.throws(() => validateHarmoniumConfig({}), InstrumentError);
      assert.throws(() => validateSarangiConfig({}), InstrumentError);
      assert.throws(() => validateDroneStop({}, TuningSystem.Shruti22), InstrumentError);
      assert.throws(() => validateTarafStringConfig({}, 48_000), InstrumentError);
      const sparseFormants = new Array(1) as { freqHz: number; bandwidthHz: number; gain: number }[];
      assert.throws(() => new FormantBank(sparseFormants, 48_000), InstrumentError);
    } finally {
      for (const k of keys) {
        delete proto[k];
      }
    }
  });

  it("Transactional fail-closed setters preserve state on error", () => {
    const b1 = new Bansuri(defaultBansuriConfig(48_000.0));
    const b2 = new Bansuri(defaultBansuriConfig(48_000.0));
    assert.throws(() => b1.setBreathPressure(Number.NaN), NonFiniteInputError);
    assert.throws(() => b1.setTargetFrequency(50_000.0), OutOfRangeError);
    assert.throws(() => b1.setMeendCents(10_000.0), OutOfRangeError);
    assert.throws(() => b1.setGamaka(-1.0, 10.0), OutOfRangeError);
    assert.throws(() => b1.triggerMurki(10.0, TINY_SUBNORMAL), SubnormalInputError);
    const out1 = new Float64Array(256);
    const out2 = new Float64Array(256);
    b1.renderBlock(out1);
    b2.renderBlock(out2);
    assert.deepEqual(out1, out2);

    const h1 = new Harmonium(defaultHarmoniumConfig(48_000.0));
    const h2 = new Harmonium(defaultHarmoniumConfig(48_000.0));
    h1.pumpBellows(0.9);
    h2.pumpBellows(0.9);
    assert.throws(() => h1.noteOn(22, 0, 0.8), OutOfRangeError);
    assert.throws(() => h1.noteOn(0, 0, Number.POSITIVE_INFINITY), NonFiniteInputError);
    assert.throws(() => h1.setReedBank(ReedBankMode.Triple, 100.0, true), OutOfRangeError);
    assert.throws(() => h1.setTuning("BadTuning" as TuningSystem), InvalidInputError);
    assert.throws(
      () =>
        h1.setDroneStop(MAX_DRONE_STOPS, {
          enabled: true,
          degree: 0,
          octaveOffset: 0,
          gain: 0.5,
        }),
      InvalidVoiceIndexError,
    );
    h1.renderBlock(out1);
    h2.renderBlock(out2);
    assert.deepEqual(out1, out2);

    const s1 = new Sarangi(defaultSarangiConfig(48_000.0));
    const s2 = new Sarangi(defaultSarangiConfig(48_000.0));
    assert.throws(() => s1.selectMainString(3), InvalidVoiceIndexError);
    assert.throws(() => s1.setBow(0.5, Number.NaN), NonFiniteInputError);
    assert.throws(() => s1.setBridgeCoupling(1.0), OutOfRangeError);
    assert.throws(
      () =>
        s1.setTarafStrings(
          Array.from({ length: MAX_TARAF_STRINGS + 1 }, () => ({
            freqHz: 220.0,
            damping: 0.1,
            coupling: 0.5,
          })),
        ),
      LimitExceededError,
    );
    s1.renderBlock(out1);
    s2.renderBlock(out2);
    assert.deepEqual(out1, out2);

    assert.throws(() => centsToRatio(Number.NaN), NonFiniteInputError);
    assert.throws(() => new Harmonium({ ...defaultHarmoniumConfig(48_000), boxFormants: "bad" as unknown as [] }), InvalidInputError);
    assert.throws(() => new Shehnai({ ...defaultShehnaiConfig(48_000), formants: "bad" as unknown as [] }), InvalidInputError);
    assert.throws(() => new Sarangi({ ...defaultSarangiConfig(48_000), mainStringFreqsHz: [220, 330] as unknown as [number, number, number] }), ShapeMismatchError);

    // Additional branch & guard coverage across _validate, bore, harmonium, sarangi, bansuri, shehnai
    class NonPlainConfig {}
    assert.throws(() => validateBansuriConfig(null), InvalidInputError);
    assert.throws(() => validateBansuriConfig(new NonPlainConfig()), InvalidInputError);
    assert.throws(() => validateBansuriConfig({ ...defaultBansuriConfig(48_000), boreDamping: -0.1 }), OutOfRangeError);
    assert.throws(() => validateBansuriConfig({ ...defaultBansuriConfig(48_000), seed: 1.5 }), OutOfRangeError);
    assert.throws(() => validateBansuriConfig({ ...defaultBansuriConfig(48_000), seed: Number.NaN }), NonFiniteInputError);
    assert.throws(() => validateBansuriConfig({ ...defaultBansuriConfig(48_000), seed: -1n }), OutOfRangeError);
    assert.throws(() => validateBansuriConfig({ ...defaultBansuriConfig(48_000), seed: 10n ** 30n }), OutOfRangeError);
    assert.throws(() => validateBansuriConfig({ ...defaultBansuriConfig(48_000), seed: -5 }), OutOfRangeError);

    // SplitMix64 rejects negative and > 2^64-1 seeds instead of silently wrapping
    assert.throws(() => new SplitMix64(-1n), OutOfRangeError);
    assert.throws(() => new SplitMix64(10n ** 30n), OutOfRangeError);
    assert.throws(() => new SplitMix64(0xffff_ffff_ffff_ffffn + 1n), OutOfRangeError);
    assert.throws(() => new SplitMix64(-5), OutOfRangeError);
    const seedCheckRng = new SplitMix64(0xffff_ffff_ffff_ffffn);
    assert.throws(() => seedCheckRng.reset(-1n), OutOfRangeError);
    assert.throws(() => seedCheckRng.reset(10n ** 30n), OutOfRangeError);
    assert.throws(() => seedCheckRng.reset(-5), OutOfRangeError);
    const negZeroRng = new SplitMix64(-0.0);
    assert.equal(negZeroRng.nextU64(), new SplitMix64(0n).nextU64());

    assert.throws(() => validateShehnaiConfig({ ...defaultShehnaiConfig(48_000), reedDamping: -0.1 }), OutOfRangeError);
    assert.throws(
      () =>
        validateShehnaiConfig({
          ...defaultShehnaiConfig(48_000),
          formants: Array.from({ length: MAX_FORMANTS + 1 }, () => ({ freqHz: 400, bandwidthHz: 50, gain: 1 })),
        }),
      LimitExceededError,
    );

    assert.throws(() => validateHarmoniumConfig({ ...defaultHarmoniumConfig(48_000), reedMode: "Bad" as ReedBankMode }), InvalidInputError);
    assert.throws(() => validateHarmoniumConfig({ ...defaultHarmoniumConfig(48_000), octaveCoupler: "yes" as unknown as boolean }), InvalidInputError);
    assert.throws(
      () =>
        validateHarmoniumConfig({
          ...defaultHarmoniumConfig(48_000),
          boxFormants: Array.from({ length: MAX_FORMANTS + 1 }, () => ({ freqHz: 400, bandwidthHz: 50, gain: 1 })),
        }),
      LimitExceededError,
    );
    assert.throws(() => validateDroneStop({ enabled: true, degree: "0" as unknown as number, octaveOffset: 0, gain: 0.5 }, TuningSystem.Shruti22), InvalidInputError);
    assert.throws(() => validateDroneStop({ enabled: true, degree: Number.NaN, octaveOffset: 0, gain: 0.5 }, TuningSystem.Shruti22), NonFiniteInputError);
    assert.throws(() => validateDroneStop({ enabled: true, degree: 1.5, octaveOffset: 0, gain: 0.5 }, TuningSystem.Shruti22), OutOfRangeError);
    assert.throws(() => validateDroneStop({ enabled: true, degree: 0, octaveOffset: 9, gain: 0.5 }, TuningSystem.Shruti22), OutOfRangeError);

    assert.throws(() => h1.droneStop("bad" as unknown as number), InvalidInputError);
    assert.throws(() => h1.droneStop(Number.NaN), NonFiniteInputError);
    assert.throws(() => h1.droneStop(-1), OutOfRangeError);
    assert.throws(() => h1.droneStop(1.5), OutOfRangeError);

    // Harmonium setTuning prunes out-of-domain voices and drone stops
    const hPrune = new Harmonium(defaultHarmoniumConfig(48_000));
    hPrune.pumpBellows(1.0);
    hPrune.noteOn(7, 0, 0.8);
    hPrune.noteOn(21, 0, 0.9);
    hPrune.setDroneStop(0, { enabled: true, degree: 21, octaveOffset: 0, gain: 0.8 });
    hPrune.setDroneStop(1, { enabled: true, degree: 7, octaveOffset: 0, gain: 0.6 });
    hPrune.setTuning(TuningSystem.TwelveTet);
    assert.equal(hPrune.activeVoiceCount, 1);
    assert.equal(hPrune.droneStop(0).enabled, false);
    assert.equal(hPrune.droneStop(1).enabled, true);

    // Zero-length renderBlock across all 4 instruments
    const empty = new Float64Array(0);
    b1.renderBlock(empty);
    new Shehnai(defaultShehnaiConfig(48_000)).renderBlock(empty);
    hPrune.renderBlock(empty);
    s1.renderBlock(empty);

    // Bore error paths & Sarangi config guards
    assert.throws(() => new WaveguideDelay(Number.NaN), InvalidInputError);
    assert.throws(() => new WaveguideDelay(1.5), OutOfRangeError);
    const wd = new WaveguideDelay(16);
    assert.throws(() => wd.readFractional(Number.NaN), NonFiniteOutputError);
    assert.throws(() => wd.push(Number.NaN), NonFiniteOutputError);
    const opl = new OnePoleLoss(0.5);
    assert.throws(() => opl.setDamping(-0.1), OutOfRangeError);
    assert.throws(() => opl.process(Number.NaN), NonFiniteOutputError);
    const dcb = new DcBlocker(0.98);
    assert.throws(() => dcb.process(Number.NaN), NonFiniteOutputError);
    const ff = new FormantFilter({ freqHz: 500, bandwidthHz: 100, gain: 1.0 }, 48_000);
    assert.throws(() => ff.process(Number.NaN), NonFiniteOutputError);
    const fb = new FormantBank([], 48_000);
    assert.throws(() => fb.process(Number.NaN), NonFiniteOutputError);
    assert.throws(() => new FormantBank("bad" as unknown as [], 48_000), InvalidInputError);

    assert.throws(() => validateTarafStringConfig({ freqHz: 220, damping: -0.1, coupling: 0.5 }, 48_000), OutOfRangeError);
    assert.throws(() => validateSarangiConfig({ ...defaultSarangiConfig(48_000), mainStringFreqsHz: "bad" as unknown as [number, number, number] }), InvalidInputError);
    assert.throws(() => validateSarangiConfig({ ...defaultSarangiConfig(48_000), stringDamping: -0.1 }), OutOfRangeError);
    assert.throws(() => validateSarangiConfig({ ...defaultSarangiConfig(48_000), bridgeCoupling: -0.1 }), OutOfRangeError);
    assert.throws(() => validateSarangiConfig({ ...defaultSarangiConfig(48_000), tarafStrings: "bad" as unknown as [] }), InvalidInputError);
    assert.throws(() => validateSarangiConfig({ ...defaultSarangiConfig(48_000), bodyFormants: "bad" as unknown as [] }), InvalidInputError);
    assert.throws(
      () =>
        validateSarangiConfig({
          ...defaultSarangiConfig(48_000),
          bodyFormants: Array.from({ length: MAX_FORMANTS + 1 }, () => ({ freqHz: 400, bandwidthHz: 50, gain: 1 })),
        }),
      LimitExceededError,
    );
    assert.throws(() => s1.setBridgeCoupling(-0.1), OutOfRangeError);
    assert.throws(() => s1.setTarafStrings("bad" as unknown as []), InvalidInputError);
  });

  it("Package invariants: pure capabilities, zero Node/regex/TS-private/CRLF in src, valid warrant", () => {
    const pkgRoot = path.resolve(__dirname, "../..");
    const capJson = JSON.parse(
      fs.readFileSync(path.join(pkgRoot, "required_capabilities.json"), "utf-8"),
    );
    assert.equal(capJson.package, "typescript/indian-wind-bowed-reed");
    assert.deepEqual(capJson.capabilities, []);

    const pkgJson = JSON.parse(fs.readFileSync(path.join(pkgRoot, "package.json"), "utf-8"));
    assert.deepEqual(pkgJson.dependencies, {});
    assert.equal(pkgJson.exports["./_internal"], undefined);

    const srcDir = path.join(pkgRoot, "src");
    const files = fs.readdirSync(srcDir).filter((f) => f.endsWith(".ts"));
    for (const f of files) {
      const code = fs.readFileSync(path.join(srcDir, f), "utf-8");
      assert.ok(!code.includes("node:"), `${f} must not reference node:`);
      assert.ok(!code.includes("eval("), `${f} must not call eval`);
      assert.ok(!code.includes("Function("), `${f} must not construct Function`);
      assert.ok(!code.includes("RegExp"), `${f} must not use RegExp`);
      assert.ok(!code.includes("export *"), `${f} must not use export *`);
      assert.ok(!code.includes("private "), `${f} must use #private, not TS private`);
      assert.ok(!code.includes("protected "), `${f} must not use TS protected`);
      assert.ok(!code.includes("\r\n"), `${f} must use LF line endings`);
    }

    const warrantSource = fs.readFileSync(
      path.join(pkgRoot, "indian-wind-bowed-reed.warrant"),
      "utf-8",
    );
    const parsed = parseWarrant(warrantSource);
    assert.equal(parsed.name, "indian_wind_bowed_reed");
    assert.ok(parsed.operations.size > 0);
  });
});
