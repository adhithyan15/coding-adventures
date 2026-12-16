import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { parseWarrant } from "@coding-adventures/test-bootstrap";
import {
  Bayan,
  BayanStroke,
  Bol,
  BolSyntaxError,
  Dayan,
  DayanStroke,
  Dholak,
  DholakStroke,
  Ghatam,
  GhatamStroke,
  HelmholtzCavity,
  InvalidConfigurationError,
  InvalidInputError,
  Kanjira,
  KanjiraStroke,
  LimitExceededError,
  MAX_BLOCK_SAMPLES,
  MAX_BOL_BYTES,
  MAX_BOL_TOKENS,
  MAX_GROUP_DEPTH,
  MAX_MODES,
  MAX_SAMPLE_RATE_HZ,
  MAX_SUBDIV,
  MAX_TEMPO_BPM,
  MIN_FREQ_HZ,
  MIN_SAMPLE_RATE_HZ,
  MIN_TEMPO_BPM,
  ModalBank,
  ModalResonator,
  Mridangam,
  MridangamStroke,
  NonFiniteInputError,
  NonFiniteOutputError,
  OutOfRangeError,
  Pakhawaj,
  PakhawajStroke,
  PercussionError,
  PercussionInstrument,
  SUBNORMAL_THRESHOLD,
  ShapeMismatchError,
  SplitMix64,
  StrikeExcitation,
  SubnormalInputError,
  Tabla,
  TablaStroke,
  TalaRenderer,
  ZeroDivisionError,
  centsToRatio,
  clampDerivedFreqHz,
  defaultBayanConfig,
  defaultDayanConfig,
  defaultDholakConfig,
  defaultGhatamConfig,
  defaultKanjiraConfig,
  defaultMridangamConfig,
  defaultPakhawajConfig,
  defaultTablaConfig,
  flushDenormal,
  parseBolToken,
  parseBols,
  safeFormatValue,
  safeSoftClip,
  safeText,
  validateBlockLen,
  validateBoolean,
  validateConfigObject,
  validateCoupling,
  validateFinite,
  validateFloat64Buffer,
  validateFloat64BufferPair,
  validateModeSpec,
  validatePoleRadius,
  validatePositiveRangeFinite,
  validateRangeFinite,
  validateSafeNonNegInt,
  validateSeed,
  type ModeSpec,
} from "../src/index.js";
import * as rootExports from "../src/index.js";
import * as errorExports from "../src/error.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const NON_FINITES = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY];

describe("Hostile Inputs & Zero-CVE Security Hardening (IND04)", () => {
  it("CWE-20: rejects non-finite scalars and positive subnormals across all instruments and helpers", () => {
    for (const bad of NON_FINITES) {
      assert.throws(() => flushDenormal(bad), NonFiniteOutputError);
      assert.throws(() => safeSoftClip(bad), NonFiniteOutputError);
      assert.throws(
        () => new Dayan(bad, defaultDayanConfig()),
        (err) => err instanceof NonFiniteInputError && err.field === "sample_rate_hz",
      );
      assert.throws(
        () => new Dayan(48_000, { ...defaultDayanConfig(), fundamentalHz: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "dayan.fundamental_hz",
      );
      assert.throws(
        () => new Bayan(48_000, { ...defaultBayanConfig(), heelPressure: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "bayan.heel_pressure",
      );
      assert.throws(
        () => new Mridangam(48_000, { ...defaultMridangamConfig(), gumkiPressure: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "mridangam.gumki_pressure",
      );
      assert.throws(
        () => new Pakhawaj(48_000, { ...defaultPakhawajConfig(), cavityCoupling: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "pakhawaj.cavity_coupling",
      );
      assert.throws(
        () => new Ghatam(48_000, { ...defaultGhatamConfig(), shellHz: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "ghatam.shell_hz",
      );
      assert.throws(
        () => new Kanjira(48_000, { ...defaultKanjiraConfig(), jingleMix: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "kanjira.jingle_mix",
      );
      assert.throws(
        () => new Dholak(48_000, { ...defaultDholakConfig(), bassBend: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "dholak.bass_bend",
      );
    }

    const sub = 1.0e-35;
    assert.ok(sub > 0.0 && sub < SUBNORMAL_THRESHOLD);
    assert.throws(
      () => new Dayan(sub, defaultDayanConfig()),
      (err) => err instanceof SubnormalInputError && err.field === "sample_rate_hz",
    );
    assert.throws(
      () => new Dayan(48_000, { ...defaultDayanConfig(), fundamentalHz: sub }),
      (err) => err instanceof SubnormalInputError && err.field === "dayan.fundamental_hz",
    );
    assert.throws(
      () => new ModalResonator(48_000, 220, sub, 1.0),
      (err) => err instanceof SubnormalInputError && err.field === "decay_seconds",
    );
    assert.throws(
      () =>
        new TalaRenderer(
          48_000,
          sub,
          "Dha",
          false,
          PercussionInstrument.tablaDefault(48_000),
        ),
      (err) => err instanceof SubnormalInputError && err.field === "tempo_bpm",
    );
  });

  it("CWE-20: rejects -5e-324 BEFORE FTZ flushing and inverted/NaN range bounds", () => {
    const negSub = -5e-324;
    assert.throws(() => new Bayan(48_000, { ...defaultBayanConfig(), heelPressure: negSub }), OutOfRangeError);
    assert.throws(() => new Dayan(48_000, { ...defaultDayanConfig(), damping: negSub }), OutOfRangeError);
    assert.throws(() => new Dayan(48_000, { ...defaultDayanConfig(), fundamentalHz: negSub }), OutOfRangeError);
    assert.throws(() => validateRangeFinite("x", negSub, 0.0, 1.0), OutOfRangeError);
    assert.throws(() => validatePositiveRangeFinite("x", negSub, 0.1, 1.0), OutOfRangeError);
    assert.throws(() => validateRangeFinite("x", 0.5, Number.NaN, 1.0), NonFiniteInputError);
    assert.throws(() => validateRangeFinite("x", 0.5, 0.0, Number.POSITIVE_INFINITY), NonFiniteInputError);
    assert.throws(() => validateRangeFinite("x", 0.5, 2.0, 1.0), OutOfRangeError);
    assert.throws(() => validatePositiveRangeFinite("x", 0.5, Number.NaN, 1.0), NonFiniteInputError);
    assert.throws(() => validatePositiveRangeFinite("x", 0.5, 2.0, 1.0), OutOfRangeError);
    assert.throws(() => validateRangeFinite("x", 1e-35, 1e-20, 1.0), OutOfRangeError);

    // Positive subnormals on [0.0, 1.0] canonicalize to +0.0, and -0.0 flushes to +0.0
    const d = new Dayan(48_000, { ...defaultDayanConfig(), syahiHarmonics: -0.0, damping: 1e-35 });
    assert.ok(Object.is(d.config.syahiHarmonics, 0.0));
    assert.ok(Object.is(d.config.damping, 0.0));
    assert.ok(Object.is(flushDenormal(-0.0), 0.0));
    assert.ok(Object.is(flushDenormal(-1e-35), 0.0));
    assert.ok(Object.is(flushDenormal(1e-35), 0.0));
    assert.equal(flushDenormal(SUBNORMAL_THRESHOLD), SUBNORMAL_THRESHOLD);
  });

  it("CWE-369: rejects zero divisors and out-of-range sample rates, tempos, and decays", () => {
    assert.throws(
      () => new Dayan(0.0, defaultDayanConfig()),
      (err) => err instanceof ZeroDivisionError && err.field === "sample_rate_hz",
    );
    assert.throws(
      () => new Dayan(-0.0, defaultDayanConfig()),
      (err) => err instanceof ZeroDivisionError && err.field === "sample_rate_hz",
    );
    assert.throws(
      () => new Dayan(MIN_SAMPLE_RATE_HZ - 1.0, defaultDayanConfig()),
      (err) => err instanceof OutOfRangeError && err.field === "sample_rate_hz",
    );
    assert.throws(
      () => new Dayan(MAX_SAMPLE_RATE_HZ + 1.0, defaultDayanConfig()),
      (err) => err instanceof OutOfRangeError && err.field === "sample_rate_hz",
    );
    assert.throws(
      () => new TalaRenderer(48_000, 0.0, "Dha", false, PercussionInstrument.tablaDefault(48_000)),
      (err) => err instanceof ZeroDivisionError && err.field === "tempo_bpm",
    );
    assert.throws(
      () =>
        new TalaRenderer(
          48_000,
          MIN_TEMPO_BPM - 0.5,
          "Dha",
          false,
          PercussionInstrument.tablaDefault(48_000),
        ),
      (err) => err instanceof OutOfRangeError && err.field === "tempo_bpm",
    );
    assert.throws(
      () =>
        new TalaRenderer(
          48_000,
          MAX_TEMPO_BPM + 0.5,
          "Dha",
          false,
          PercussionInstrument.tablaDefault(48_000),
        ),
      (err) => err instanceof OutOfRangeError && err.field === "tempo_bpm",
    );
    assert.throws(
      () => new ModalResonator(48_000, 220, 0.0, 1.0),
      (err) => err instanceof ZeroDivisionError && err.field === "decay_seconds",
    );
  });

  it("Pole stability, coupling bounds, explicit frequency checks, and derived frequency clamping", () => {
    for (const badPole of [1.0, -1.0, 0.99995, -0.99995, 2.0, Number.NaN]) {
      assert.throws(() => validatePoleRadius("p", badPole), PercussionError);
    }
    for (const badK of [0.99, -0.99, 1.0, -1.0, Number.POSITIVE_INFINITY]) {
      assert.throws(() => validateCoupling("k", badK), PercussionError);
    }
    assert.throws(() => new HelmholtzCavity(48_000, 120, 0.3, 0.99, 0.5), OutOfRangeError);
    assert.throws(() => centsToRatio(13_000), OutOfRangeError);

    assert.equal(clampDerivedFreqHz(5.0, 48_000), MIN_FREQ_HZ);
    assert.equal(clampDerivedFreqHz(9_000, 8_000), 3_600);
    assert.equal(clampDerivedFreqHz(25_000, 192_000), 20_000);

    const bank = ModalBank.fromSpecs(8_000, 1_000, [{ ratio: 50.0, gain: 1.0, decaySeconds: 10.0 }]);
    assert.equal(bank.modes()[0].currentFreqHz, 3_600);
    assert.ok(bank.modes()[0].poleRadius < 1.0);

    for (const badFreq of [0.0, -500.0, 1e-35, 19.9, 22_000, Number.NaN, Number.POSITIVE_INFINITY]) {
      assert.throws(() => new ModalResonator(48_000, badFreq, 0.2, 1.0), PercussionError);
      assert.throws(
        () => ModalBank.fromSpecs(48_000, badFreq, [{ ratio: 1.0, gain: 1.0, decaySeconds: 0.2 }]),
        PercussionError,
      );
      assert.throws(() => new HelmholtzCavity(48_000, badFreq, 0.2, 0.5, 0.5), PercussionError);
    }
    assert.throws(() => new ModalResonator(8_000, 4_000, 0.2, 1.0), OutOfRangeError);

    const exc = new StrikeExcitation(48_000, 1n);
    const lowSrExc = new StrikeExcitation(8_000, 1n);
    for (const badCutoff of [0.0, -0.0, -500.0, -5e-324, 1e-35, 19.9, 22_000, Number.NaN, Number.POSITIVE_INFINITY]) {
      assert.throws(
        () => exc.setNoiseCutoffHz(badCutoff),
        (err) => err instanceof PercussionError,
      );
    }
    assert.throws(
      () => lowSrExc.setNoiseCutoffHz(4_000),
      (err) => err instanceof OutOfRangeError && err.field === "noise_cutoff_hz",
    );
  });

  it("CWE-400 / CWE-674 / CWE-1333: resource caps and Bol syntax errors fail closed", () => {
    const bigBlock = new Float64Array(MAX_BLOCK_SAMPLES + 1);
    const tabla = new Tabla(48_000, defaultTablaConfig());
    assert.throws(
      () => tabla.renderBlock(bigBlock),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_BLOCK_SAMPLES",
    );

    const renderer = new TalaRenderer(
      48_000,
      120.0,
      "Dha Dhin",
      true,
      PercussionInstrument.tablaDefault(48_000),
    );
    assert.throws(
      () => renderer.renderBlock(bigBlock),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_BLOCK_SAMPLES",
    );

    const tooManyModes = Array.from({ length: MAX_MODES + 1 }, () => ({
      ratio: 1.0,
      gain: 0.5,
      decaySeconds: 0.2,
    }));
    assert.throws(
      () => ModalBank.fromSpecs(48_000, 200, tooManyModes),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_MODES",
    );
    assert.throws(() => ModalBank.fromSpecs(48_000, 200, []), OutOfRangeError);

    const hugeBol = "Dha ".repeat(MAX_BOL_BYTES / 4 + 10);
    assert.throws(
      () => parseBols(hugeBol),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_BOL_BYTES",
    );
    // Huge string fast-path (> 262_144 chars)
    assert.throws(
      () => parseBols("Dha ".repeat(80_000)),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_BOL_BYTES",
    );
    // Huge Uint8Array
    assert.throws(
      () => parseBols(new Uint8Array(MAX_BOL_BYTES + 1).fill(0x2d)),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_BOL_BYTES",
    );
    // UTF-8 multibyte exceeding MAX_BOL_BYTES
    assert.throws(
      () => parseBols("ध".repeat(6_000)),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_BOL_BYTES",
    );

    const tooManyTokens = "- ".repeat(MAX_BOL_TOKENS + 1);
    assert.throws(
      () => parseBols(tooManyTokens),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_BOL_TOKENS",
    );

    const overSubdiv = `[${"Ta ".repeat(MAX_SUBDIV + 1)}]`;
    assert.throws(
      () => parseBols(overSubdiv),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_SUBDIV",
    );

    const deep = `${"[".repeat(MAX_GROUP_DEPTH + 1)}Dha${"]".repeat(MAX_GROUP_DEPTH + 1)}`;
    assert.throws(
      () => parseBols(deep),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_GROUP_DEPTH",
    );

    for (const badBol of [
      "[Dha Dhin",
      "Dha ]",
      "[]",
      "Dha | []",
      "Dha UnknownSyllable",
      "Dha \x07",
      "Dha धिन",
    ]) {
      assert.throws(() => parseBols(badBol), BolSyntaxError, `expected BolSyntaxError for ${badBol}`);
    }
    assert.throws(() => parseBolToken(""), BolSyntaxError);
    assert.throws(() => parseBolToken("ध"), BolSyntaxError);
    assert.throws(() => parseBolToken("unknown"), BolSyntaxError);
    assert.throws(() => parseBolToken(123 as unknown as string), InvalidInputError);
    assert.throws(() => parseBols(123 as unknown as string), InvalidInputError);

    // Finding 6.1: parseBolToken validates bytePos via validateSafeNonNegInt
    for (const badPos of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
      assert.throws(
        () => parseBolToken("Dha", badPos),
        (err) => err instanceof NonFiniteInputError && err.field === "byte_pos",
      );
    }
    for (const badPos of [-5, 1.5, Number.MAX_SAFE_INTEGER + 1]) {
      assert.throws(
        () => parseBolToken("Dha", badPos),
        (err) => err instanceof OutOfRangeError && err.field === "byte_pos",
      );
    }
    for (const badPos of ["bad", null, {}] as unknown[]) {
      assert.throws(
        () => parseBolToken("Dha", badPos as number),
        InvalidInputError,
      );
    }
    assert.equal(parseBolToken("Dha", -0.0), Bol.Dha);
    assert.throws(
      () => parseBolToken("", -0.0),
      (err) => err instanceof BolSyntaxError && Object.is(err.position, 0),
    );
    const negZeroSyntaxErr = new BolSyntaxError(-0.0, "bad");
    assert.ok(Object.is(negZeroSyntaxErr.position, 0));
    for (const nonSafePos of [-5, 1.5, Number.NaN, Number.POSITIVE_INFINITY]) {
      const err = new BolSyntaxError(nonSafePos, "bad");
      assert.ok(Object.is(err.position, 0));
      assert.ok(err.message.includes(String(nonSafePos)));
    }
  });

  it("Float64Array & Uint8Array genuine checks, buffer aliasing, CWE-190/681 integers, and safeText", () => {
    const tabla = new Tabla(48_000);
    const dv = new DataView(new ArrayBuffer(32));
    const f32 = new Float32Array(8);
    const bi64 = new BigInt64Array(8);
    const plain = [0, 0, 0, 0];
    const spoofedArr = Object.setPrototypeOf([0, 0, 0, 0], Float64Array.prototype) as unknown as Float64Array;
    const spoofedU8 = Object.setPrototypeOf(new Uint8Array(32), Float64Array.prototype) as unknown as Float64Array;

    for (const badBuf of [null, undefined, dv, f32, bi64, plain, spoofedArr, spoofedU8]) {
      assert.throws(() => tabla.renderBlock(badBuf as unknown as Float64Array), InvalidInputError);
      assert.throws(() => validateFloat64Buffer(badBuf), InvalidInputError);
    }

    // Prototype-spoofed Uint8Array rejected by parseBols
    const spoofedBytes = Object.setPrototypeOf([0x44, 0x68, 0x61], Uint8Array.prototype) as unknown as Uint8Array;
    const spoofedF64AsU8 = Object.setPrototypeOf(new Float64Array(4), Uint8Array.prototype) as unknown as Uint8Array;
    assert.throws(() => parseBols(spoofedBytes), InvalidInputError);
    assert.throws(() => parseBols(spoofedF64AsU8), InvalidInputError);

    // A1: Reject Float64Array / Uint8Array views with own shadowing length/byteLength/byteOffset/buffer
    const shadowKeys = ["length", "byteLength", "byteOffset", "buffer"] as const;
    for (const key of shadowKeys) {
      const shadowedF64Value = Object.defineProperty(new Float64Array(2), key, {
        value: key === "buffer" ? new ArrayBuffer(8) : 4096,
      });
      const shadowedF64Getter = Object.defineProperty(new Float64Array(4), key, {
        get() {
          throw new TypeError(`shadowed ${key}`);
        },
      });
      assert.throws(() => validateFloat64Buffer(shadowedF64Value), InvalidInputError);
      assert.throws(() => tabla.renderBlock(shadowedF64Value), InvalidInputError);
      assert.throws(() => validateFloat64Buffer(shadowedF64Getter), InvalidInputError);
      assert.throws(() => tabla.renderBlock(shadowedF64Getter), InvalidInputError);

      const shadowedU8Value = Object.defineProperty(new Uint8Array([68, 104, 97]), key, {
        value: key === "buffer" ? new ArrayBuffer(3) : 100_000,
      });
      const shadowedU8Getter = Object.defineProperty(new Uint8Array([68, 104, 97]), key, {
        get() {
          throw new TypeError(`shadowed ${key}`);
        },
      });
      assert.throws(() => parseBols(shadowedU8Value), InvalidInputError);
      assert.throws(() => parseBols(shadowedU8Getter), InvalidInputError);
    }

    // A2: -0.0 normalization in validateSafeNonNegInt and validateBlockLen
    const normInt = validateSafeNonNegInt("n", -0.0);
    assert.ok(Object.is(normInt, 0));
    assert.ok(!Object.is(normInt, -0));
    const normBlockLen = validateBlockLen(-0.0);
    assert.ok(Object.is(normBlockLen, 0));
    assert.ok(!Object.is(normBlockLen, -0));

    // Overlapping / aliased Float64Array views rejected when frames > 0
    const shared = new Float64Array(16);
    assert.throws(() => validateFloat64BufferPair(shared, shared), ShapeMismatchError);
    assert.throws(
      () => validateFloat64BufferPair(shared.subarray(0, 8), shared.subarray(4, 12)),
      ShapeMismatchError,
    );
    // Disjoint views and zero-length views are allowed
    validateFloat64BufferPair(shared.subarray(0, 8), shared.subarray(8, 16));
    validateFloat64BufferPair(new Float64Array(0), new Float64Array(0));

    // Seed / integer CWE-190 / CWE-681 validation
    assert.throws(() => new SplitMix64(-1n), OutOfRangeError);
    assert.throws(() => new SplitMix64(1n << 64n), OutOfRangeError);
    assert.throws(() => new SplitMix64(1.5), OutOfRangeError);
    assert.throws(() => new SplitMix64(Number.MAX_SAFE_INTEGER + 1), OutOfRangeError);
    assert.throws(() => new SplitMix64("bad" as unknown as number), InvalidInputError);
    assert.throws(() => validateSafeNonNegInt("n", -1), OutOfRangeError);
    assert.throws(() => validateSafeNonNegInt("n", Number.NaN), NonFiniteInputError);
    assert.throws(() => validateSeed("s", Symbol("x")), InvalidInputError);
    assert.throws(() => validateBoolean("looping", "true"), InvalidInputError);
    assert.throws(() => validateConfigObject("cfg", [1, 2]), InvalidInputError);

    // safeText / safeFormatValue / all error constructors with hostile values
    const sym = Symbol("hostile");
    const nullProto = Object.create(null);
    const throwingObj = {
      toString() {
        throw new Error("boom");
      },
    };
    assert.equal(safeText("ok"), "ok");
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.equal(safeFormatValue(42n), "42");
    assert.ok(safeFormatValue("x".repeat(200)).endsWith("..."));
    assert.ok(safeFormatValue({ toString: () => "y".repeat(200) }).endsWith("..."));

    for (const bad of [sym, null, nullProto, throwingObj] as unknown[]) {
      assert.equal(typeof safeFormatValue(bad), "string");
      assert.equal(typeof safeText(bad), "string");
      assert.equal(typeof new PercussionError(bad as string, bad as string).variant, "string");
      assert.equal(typeof new NonFiniteInputError(bad as string).field, "string");
      assert.equal(typeof new SubnormalInputError(bad as string).field, "string");
      assert.equal(typeof new ZeroDivisionError(bad as string).field, "string");
      assert.equal(typeof new OutOfRangeError(bad as string, bad as string).detail, "string");
      assert.equal(
        typeof new LimitExceededError(bad as string, bad as number, bad as number).limit,
        "string",
      );
      assert.equal(typeof new BolSyntaxError(bad as number, bad as string).detail, "string");
      assert.equal(typeof new InvalidConfigurationError(bad as string).detail, "string");
      assert.equal(typeof new NonFiniteOutputError().message, "string");
      assert.equal(typeof new InvalidInputError(bad as string).message, "string");
      assert.equal(typeof new ShapeMismatchError(bad as string).detail, "string");
      assert.throws(() => validateFinite(bad as string, bad), InvalidInputError);
    }
  });

  it("CWE-1321: prototype pollution resistance and sparse array rejection", () => {
    const pollutedKeys = [
      "fundamentalHz",
      "syahiHarmonics",
      "damping",
      "seed",
      "ratio",
      "gain",
      "decaySeconds",
      "0",
    ];
    const proto = Object.prototype as Record<string, unknown>;
    try {
      proto.fundamentalHz = 293.66;
      proto.syahiHarmonics = 0.85;
      proto.damping = 0.25;
      proto.seed = 1n;
      proto.ratio = 1.0;
      proto.gain = 1.0;
      proto.decaySeconds = 0.25;
      proto["0"] = { ratio: 1.0, gain: 1.0, decaySeconds: 0.25 };

      assert.throws(() => new Dayan(48_000, {} as ReturnType<typeof defaultDayanConfig>), InvalidInputError);
      assert.throws(() => validateModeSpec({}), InvalidInputError);
      const sparseSpecs = new Array(1) as ModeSpec[];
      assert.throws(() => ModalBank.fromSpecs(48_000, 200, sparseSpecs), InvalidInputError);
    } finally {
      for (const k of pollutedKeys) {
        delete proto[k];
      }
    }

    const pollutedJson = JSON.parse(
      '{"fundamentalHz":293.66,"syahiHarmonics":0.85,"damping":0.25,"seed":7,"__proto__":{"pollutedInd04":true}}',
    );
    const d = new Dayan(48_000, pollutedJson);
    assert.equal(d.config.fundamentalHz, 293.66);
    assert.equal(({} as { pollutedInd04?: boolean }).pollutedInd04, undefined);
  });

  it("Transactional atomicity on rejected triggers, setters, and renderBlock", () => {
    const sr = 48_000.0;
    const tabla = new Tabla(sr, defaultTablaConfig());
    tabla.trigger(TablaStroke.Dha, 0.8);
    const snap = tabla.clone();

    assert.throws(() => tabla.trigger(TablaStroke.Dhin, Number.NaN), NonFiniteInputError);
    assert.throws(() => tabla.trigger(TablaStroke.Dhin, 1.5), OutOfRangeError);
    assert.throws(() => tabla.setHeelPressure(-0.1), OutOfRangeError);
    assert.throws(() => tabla.renderBlock(new Float64Array(MAX_BLOCK_SAMPLES + 1)), LimitExceededError);

    const outA = new Float64Array(256);
    const outB = new Float64Array(256);
    tabla.renderBlock(outA);
    snap.renderBlock(outB);
    assert.deepEqual(outA, outB);

    const bayan = new Bayan(sr);
    bayan.trigger(BayanStroke.Ge, 0.7);
    const bSnap = bayan.clone();
    assert.throws(() => bayan.setHeelPressure(Number.POSITIVE_INFINITY), NonFiniteInputError);
    assert.throws(() => bayan.trigger(BayanStroke.Kat, -0.5), OutOfRangeError);
    bayan.renderBlock(outA);
    bSnap.renderBlock(outB);
    assert.deepEqual(outA, outB);

    const mrid = new Mridangam(sr);
    mrid.trigger(MridangamStroke.Thom, 0.8);
    const mSnap = mrid.clone();
    assert.throws(() => mrid.setGumkiPressure(1.2), OutOfRangeError);
    assert.throws(() => mrid.trigger(MridangamStroke.Chapu, Number.NaN), NonFiniteInputError);
    mrid.renderBlock(outA);
    mSnap.renderBlock(outB);
    assert.deepEqual(outA, outB);

    const pak = new Pakhawaj(sr);
    pak.trigger(PakhawajStroke.Dha, 0.8);
    const pSnap = pak.clone();
    assert.throws(() => pak.setGumkiPressure(-0.01), OutOfRangeError);
    assert.throws(() => pak.trigger(PakhawajStroke.Kat, Number.NEGATIVE_INFINITY), NonFiniteInputError);
    pak.renderBlock(outA);
    pSnap.renderBlock(outB);
    assert.deepEqual(outA, outB);

    const gh = new Ghatam(sr);
    gh.trigger(GhatamStroke.Gumki, 0.8);
    const gSnap = gh.clone();
    assert.throws(() => gh.setGumkiPressure(Number.NaN), NonFiniteInputError);
    assert.throws(() => gh.trigger(GhatamStroke.Ki, 1.1), OutOfRangeError);
    gh.renderBlock(outA);
    gSnap.renderBlock(outB);
    assert.deepEqual(outA, outB);

    const kan = new Kanjira(sr);
    kan.trigger(KanjiraStroke.Tha, 0.8);
    const kSnap = kan.clone();
    assert.throws(() => kan.setPitchBend(2.0), OutOfRangeError);
    assert.throws(() => kan.trigger(KanjiraStroke.Nam, -1.0), OutOfRangeError);
    kan.renderBlock(outA);
    kSnap.renderBlock(outB);
    assert.deepEqual(outA, outB);

    const dh = new Dholak(sr);
    dh.trigger(DholakStroke.Dha, 0.8);
    const dSnap = dh.clone();
    assert.throws(() => dh.setBassBend(-0.5), OutOfRangeError);
    assert.throws(() => dh.trigger(DholakStroke.Ge, Number.NaN), NonFiniteInputError);
    dh.renderBlock(outA);
    dSnap.renderBlock(outB);
    assert.deepEqual(outA, outB);

    const tala = new TalaRenderer(
      sr,
      120,
      "Dha Dhin Dhin Dha",
      true,
      PercussionInstrument.tablaDefault(sr),
    );
    tala.renderBlock(outA);
    const tSnap = tala.clone();
    assert.throws(() => tala.loadBols("Dha [Unclosed"), BolSyntaxError);
    assert.throws(() => tala.setTempoBpm(900), OutOfRangeError);
    assert.throws(() => tala.renderBlock(new Float64Array(MAX_BLOCK_SAMPLES + 1)), LimitExceededError);
    tala.renderBlock(outA);
    tSnap.renderBlock(outB);
    assert.deepEqual(outA, outB);

    // Sample-rate mismatch between TalaRenderer and instrument
    assert.throws(
      () => new TalaRenderer(384_000, 120, "Dha", true, PercussionInstrument.tablaDefault(8_000)),
      InvalidConfigurationError,
    );
  });

  it("ES2022 #private encapsulation, frozen enums/values, and omitted unchecked helpers", () => {
    const sr = 48_000.0;
    const instances = [
      new SplitMix64(1n),
      new ModalResonator(sr, 220, 0.2, 1.0),
      ModalBank.fromSpecs(sr, 220, [{ ratio: 1.0, gain: 1.0, decaySeconds: 0.2 }]),
      new HelmholtzCavity(sr, 120, 0.2, 0.5, 0.5),
      new StrikeExcitation(sr, 1n),
      new Dayan(sr),
      new Bayan(sr),
      new Tabla(sr),
      new Mridangam(sr),
      new Pakhawaj(sr),
      new Ghatam(sr),
      new Kanjira(sr),
      new Dholak(sr),
      PercussionInstrument.tablaDefault(sr),
      new TalaRenderer(sr, 120, "Dha", true, PercussionInstrument.tablaDefault(sr)),
    ];
    for (const inst of instances) {
      assert.deepEqual(Object.keys(inst), []);
      assert.deepEqual(Object.getOwnPropertyNames(inst), []);
    }

    assert.throws(
      () => new ModalBank(Symbol("fake"), 48_000, []),
      InvalidInputError,
    );
    assert.throws(
      () =>
        new PercussionInstrument(
          Symbol("fake"),
          null as unknown as ConstructorParameters<typeof PercussionInstrument>[1],
        ),
      InvalidInputError,
    );

    assert.equal((rootExports as Record<string, unknown>).flushDenormalUnchecked, undefined);
    assert.equal((errorExports as Record<string, unknown>).flushDenormalUnchecked, undefined);

    for (const enumObj of [
      DayanStroke,
      BayanStroke,
      TablaStroke,
      MridangamStroke,
      PakhawajStroke,
      GhatamStroke,
      KanjiraStroke,
      DholakStroke,
      Bol,
    ]) {
      assert.ok(Object.isFrozen(enumObj));
    }

    const seq = parseBols("Dha Dhin");
    assert.ok(Object.isFrozen(seq));
    assert.ok(Object.isFrozen(seq.events));
    assert.ok(Object.isFrozen(seq.events[0]));
  });

  it("Package invariants: zero capabilities, zero Node/regex/CRLF in src, valid warrant", () => {
    const pkgRoot = path.resolve(__dirname, "../..");
    const capJson = JSON.parse(
      fs.readFileSync(path.join(pkgRoot, "required_capabilities.json"), "utf-8"),
    );
    assert.equal(capJson.package, "typescript/indian-percussion");
    assert.deepEqual(capJson.capabilities, []);

    const pkgJson = JSON.parse(fs.readFileSync(path.join(pkgRoot, "package.json"), "utf-8"));
    assert.equal(pkgJson.name, "@coding-adventures/indian-percussion");
    assert.deepEqual(pkgJson.dependencies, {});
    assert.equal(pkgJson.exports["./_internal"], undefined);

    const srcDir = path.join(pkgRoot, "src");
    const files = fs.readdirSync(srcDir).filter((f) => f.endsWith(".ts"));
    for (const f of files) {
      const buf = fs.readFileSync(path.join(srcDir, f));
      assert.ok(!(buf[0] === 0xef && buf[1] === 0xbb && buf[2] === 0xbf), `${f} must not have BOM`);
      const code = buf.toString("utf-8");
      assert.ok(!code.includes("node:"));
      assert.ok(!code.includes("eval("));
      assert.ok(!code.includes("Function("));
      assert.ok(!code.includes("RegExp"));
      assert.ok(!code.includes("private "));
      assert.ok(!code.includes("protected "));
      assert.ok(!code.includes("\r\n"), `${f} must use LF line endings`);
    }

    const warrantSource = fs.readFileSync(path.join(pkgRoot, "indian-percussion.warrant"), "utf-8");
    const parsed = parseWarrant(warrantSource);
    assert.equal(parsed.name, "indian_percussion");
    assert.ok(parsed.operations.size >= 10);
  });
});
