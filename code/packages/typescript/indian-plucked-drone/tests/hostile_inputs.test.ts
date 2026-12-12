import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { parseWarrant } from "@coding-adventures/test-bootstrap";
import {
  EmptyInputError,
  IndianInstrumentError,
  InvalidInputError,
  JawariBridge,
  LengthMismatchError,
  LimitExceededError,
  MAX_BLOCK_SAMPLES,
  MAX_MODES,
  MAX_SAMPLE_RATE_HZ,
  MAX_STRINGS,
  MAX_STRING_FREQ_HZ,
  MAX_TARAF_STRINGS,
  MIN_SAMPLE_RATE_HZ,
  MIN_STRING_FREQ_HZ,
  ModalBodyResonator,
  NonFiniteInputError,
  NonFiniteOutputError,
  OutOfRangeError,
  PluckedString,
  SUBNORMAL_THRESHOLD,
  SantoorSynth,
  SarodSynth,
  SitarSynth,
  SplitMix64,
  TanpuraSynth,
  TanpuraTuningKind,
  TanpuraTunings,
  TarafBank,
  VeenaSynth,
  VeenaVariant,
  ZeroDivisionError,
  bhairav13SitarConfig,
  defaultJawariConfig,
  defaultSarodConfig,
  defaultTanpuraConfig,
  defaultVeenaConfig,
  flushDenormal,
  melodyStringParams,
  resolveTanpuraFrequencies,
  safeFormatValue,
  safeText,
  sarod15TarafConfig,
  sitarBhairav13TarafConfig,
  sitarYaman11TarafConfig,
  standard10CoursesSantoorConfig,
  tanpuraJawariConfig,
  validateBlockLen,
  validateBridgeAdmittance,
  validateFinite,
  validateFreqHz,
  validateModeCount,
  validatePositiveBounded,
  validateRange,
  validateStringCount,
  validateTarafCount,
  yaman11SitarConfig,
  type ModalSpec,
  type SantoorConfig,
  type TanpuraConfig,
  type TanpuraTuning,
} from "../src/index.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const NON_FINITES = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY];

describe("Hostile Inputs & Zero-CVE Security Hardening (IND02)", () => {
  it("CWE-20: rejects non-finite inputs across all constructors and setters", () => {
    for (const bad of NON_FINITES) {
      assert.throws(() => flushDenormal(bad), NonFiniteOutputError);
      assert.throws(() => new SplitMix64(bad), NonFiniteInputError);
      assert.throws(
        () => new PluckedString(bad, melodyStringParams(220.0), 1),
        (err) => err instanceof NonFiniteInputError && err.field === "sample_rate_hz",
      );
      assert.throws(
        () => new PluckedString(48_000.0, { ...melodyStringParams(220.0), freqHz: bad }, 1),
        (err) => err instanceof NonFiniteInputError && err.field === "freq_hz",
      );
      assert.throws(
        () => new JawariBridge({ ...defaultJawariConfig(), curvature: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "curvature",
      );
      assert.throws(
        () => new JawariBridge({ ...defaultJawariConfig(), grazingThreshold: bad }),
        (err) => err instanceof NonFiniteInputError && err.field === "grazing_threshold",
      );
      assert.throws(
        () =>
          new TarafBank(
            48_000.0,
            { ...sitarYaman11TarafConfig(261.63), bridgeAdmittance: bad },
            1,
          ),
        (err) => err instanceof NonFiniteInputError && err.field === "bridge_admittance",
      );
      assert.throws(
        () =>
          new TanpuraSynth(48_000.0, {
            ...defaultTanpuraConfig(),
            pluckIntervalSeconds: bad,
          }),
        (err) => err instanceof NonFiniteInputError && err.field === "pluck_interval_seconds",
      );
      assert.throws(
        () =>
          new VeenaSynth(48_000.0, {
            ...defaultVeenaConfig(VeenaVariant.Rudra, 130.81),
            gamakaRateHz: bad,
          }),
        (err) => err instanceof NonFiniteInputError && err.field === "gamaka_rate_hz",
      );
    }
  });

  it("CWE-369: rejects zero divisors and empty inputs", () => {
    assert.throws(
      () => new PluckedString(0.0, melodyStringParams(220.0), 1),
      (err) => err instanceof ZeroDivisionError && err.field === "sample_rate_hz",
    );
    assert.throws(
      () => new PluckedString(-0.0, melodyStringParams(220.0), 1),
      (err) => err instanceof ZeroDivisionError && err.field === "sample_rate_hz",
    );
    assert.throws(
      () => new PluckedString(48_000.0, { ...melodyStringParams(220.0), freqHz: 0.0 }, 1),
      (err) => err instanceof ZeroDivisionError && err.field === "freq_hz",
    );
    assert.throws(
      () => new JawariBridge({ ...defaultJawariConfig(), grazingThreshold: 0.0 }),
      (err) => err instanceof ZeroDivisionError && err.field === "grazing_threshold",
    );
    assert.throws(
      () => new TanpuraSynth(48_000.0, defaultTanpuraConfig(130.81, TanpuraTunings.custom([]))),
      (err) => err instanceof EmptyInputError && err.field === "tanpura_strings",
    );
    assert.throws(
      () =>
        new SantoorSynth(48_000.0, {
          ...standard10CoursesSantoorConfig(261.63),
          courses: [],
        }),
      (err) => err instanceof EmptyInputError && err.field === "courses",
    );
  });

  it("CWE-20: enforces range bounds, pre-FTZ raw checks, and passive coupling", () => {
    assert.throws(
      () => new PluckedString(MIN_SAMPLE_RATE_HZ - 1.0, melodyStringParams(220.0), 1),
      (err) => err instanceof OutOfRangeError && err.field === "sample_rate_hz",
    );
    assert.throws(
      () => new PluckedString(MAX_SAMPLE_RATE_HZ + 1.0, melodyStringParams(220.0), 1),
      (err) => err instanceof OutOfRangeError && err.field === "sample_rate_hz",
    );

    for (const badK of [-1.5, -1.0, 1.0, 1.0001, 5.0]) {
      assert.throws(
        () =>
          new TarafBank(
            48_000.0,
            { ...sitarYaman11TarafConfig(261.63), bridgeAdmittance: badK },
            1,
          ),
        (err) => err instanceof OutOfRangeError && err.field === "bridge_admittance",
      );
    }

    const sitar = new SitarSynth(48_000.0, yaman11SitarConfig(261.63));
    assert.throws(
      () => sitar.setMeendCents(-0.01),
      (err) => err instanceof OutOfRangeError && err.field === "meend_cents",
    );
    assert.throws(
      () => sitar.setMeendCents(700.01),
      (err) => err instanceof OutOfRangeError && err.field === "meend_cents",
    );
    assert.throws(
      () => sitar.pluckChikari(99, 0.5),
      (err) => err instanceof OutOfRangeError && err.field === "chikari_index",
    );
    assert.throws(
      () => sitar.pluckTaraf(99, 0.5),
      (err) => err instanceof OutOfRangeError && err.field === "taraf_index",
    );

    const santoor = new SantoorSynth(48_000.0, standard10CoursesSantoorConfig(261.63));
    assert.throws(
      () => santoor.strikeCourse(99, 0.8),
      (err) => err instanceof OutOfRangeError && err.field === "course_index",
    );
    assert.throws(
      () =>
        new SantoorSynth(48_000.0, {
          ...standard10CoursesSantoorConfig(261.63),
          courses: [{ freqHz: 261.63, stringsInCourse: 5, detuneCents: 2.0 }],
        }),
      (err) => err instanceof OutOfRangeError && err.field === "strings_in_course",
    );

    // Pre-FTZ raw checks & inverted/non-finite bounds
    assert.throws(() => validateRange("x", -5e-324, 0.0, 1.0), OutOfRangeError);
    assert.throws(() => validatePositiveBounded("grazing_threshold", 5e-324, 1.0), OutOfRangeError);
    assert.throws(() => validateRange("x", 0.5, 2.0, 1.0), OutOfRangeError);
    assert.throws(() => validatePositiveBounded("x", 0.5, 1e-35), OutOfRangeError);
    for (const badBound of NON_FINITES) {
      assert.throws(() => validateRange("x", 0.5, badBound, 1.0), NonFiniteInputError);
      assert.throws(() => validateRange("x", 0.5, 0.0, badBound), NonFiniteInputError);
      assert.throws(() => validatePositiveBounded("x", 0.5, badBound), NonFiniteInputError);
    }
    assert.throws(() => validateRange("x", 0.5, "bad" as unknown as number, 1.0), InvalidInputError);
    assert.throws(() => new JawariBridge({ ...defaultJawariConfig(), grazingThreshold: 1e-10 }), OutOfRangeError);
  });

  it("CWE-400: enforces MAX_TARAF_STRINGS, MAX_STRINGS, MAX_MODES, and MAX_BLOCK_SAMPLES", () => {
    assert.throws(
      () =>
        new TarafBank(
          48_000.0,
          {
            ...sitarYaman11TarafConfig(261.63),
            frequenciesHz: new Array(MAX_TARAF_STRINGS + 1).fill(220.0),
          },
          1,
        ),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_TARAF_STRINGS" && err.actual === 17,
    );

    assert.throws(
      () =>
        new TanpuraSynth(
          48_000.0,
          defaultTanpuraConfig(130.81, TanpuraTunings.custom(new Array(MAX_STRINGS + 1).fill(220.0))),
        ),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_STRINGS" && err.actual === 33,
    );

    assert.throws(
      () =>
        new SantoorSynth(48_000.0, {
          ...standard10CoursesSantoorConfig(261.63),
          courses: Array.from({ length: 11 }, () => ({
            freqHz: 261.63,
            stringsInCourse: 3,
            detuneCents: 2.0,
          })),
        }),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_STRINGS" && err.actual === 33,
    );

    assert.throws(
      () =>
        new ModalBodyResonator(
          48_000.0,
          Array.from({ length: MAX_MODES + 1 }, () => ({
            freqHz: 200.0,
            decayRadius: 0.98,
            gain: 0.3,
          })),
          0.5,
          0.5,
        ),
      (err) => err instanceof LimitExceededError && err.limit === "MAX_MODES" && err.actual === 33,
    );

    const huge = new Float64Array(MAX_BLOCK_SAMPLES + 1);
    const instruments = [
      new TanpuraSynth(48_000.0, defaultTanpuraConfig()),
      new SitarSynth(48_000.0, yaman11SitarConfig(261.63)),
      new SarodSynth(48_000.0, defaultSarodConfig(196.0)),
      new VeenaSynth(48_000.0, defaultVeenaConfig(VeenaVariant.Saraswati, 174.61)),
      new SantoorSynth(48_000.0, standard10CoursesSantoorConfig(261.63)),
      new PluckedString(48_000.0, melodyStringParams(220.0), 1),
    ];
    for (const inst of instruments) {
      assert.throws(
        () => inst.renderBlock(huge),
        (err) => err instanceof LimitExceededError && err.limit === "MAX_BLOCK_SAMPLES" && err.actual === 4097,
      );
    }
  });

  it("Transactionality: renderBlockWithMeend, TarafBank.renderBlock, and setters never mutate on error", () => {
    const sitarA = new SitarSynth(48_000.0, yaman11SitarConfig(261.63));
    const sitarB = new SitarSynth(48_000.0, yaman11SitarConfig(261.63));
    sitarA.pluckBaj(261.63, 0.9, 0.14);
    sitarB.pluckBaj(261.63, 0.9, 0.14);

    const huge = new Float64Array(MAX_BLOCK_SAMPLES + 1).fill(7.0);
    assert.throws(() => sitarA.renderBlock(huge), LimitExceededError);
    for (let i = 0; i < huge.length; i++) assert.equal(huge[i], 7.0);

    const poisoned = new Float64Array(128).fill(150.0);
    poisoned[99] = Number.NaN;
    const outErr = new Float64Array(128).fill(5.0);
    assert.throws(() => sitarA.renderBlockWithMeend(poisoned, outErr), NonFiniteInputError);
    for (let i = 0; i < outErr.length; i++) assert.equal(outErr[i], 5.0);

    const shortCurve = new Float64Array(64).fill(100.0);
    assert.throws(() => sitarA.renderBlockWithMeend(shortCurve, outErr), LengthMismatchError);
    for (let i = 0; i < outErr.length; i++) assert.equal(outErr[i], 5.0);

    const outOfRangeCurve = new Float64Array(128).fill(100.0);
    outOfRangeCurve[127] = 700.5;
    assert.throws(() => sitarA.renderBlockWithMeend(outOfRangeCurve, outErr), OutOfRangeError);
    for (let i = 0; i < outErr.length; i++) assert.equal(outErr[i], 5.0);

    const blockA = new Float64Array(512);
    const blockB = new Float64Array(512);
    sitarA.renderBlock(blockA);
    sitarB.renderBlock(blockB);
    assert.deepEqual(blockA, blockB);

    // pluckBaj and setGamaka transactional checks
    const origFreq = sitarA.bajEffectiveFreqHz;
    assert.throws(() => sitarA.pluckBaj(440.0, 0.8, 0.99), OutOfRangeError);
    assert.equal(sitarA.bajEffectiveFreqHz, origFreq);
    assert.throws(() => sitarA.pluckBaj(523.25, 0.8, Number.NaN), NonFiniteInputError);
    assert.equal(sitarA.bajEffectiveFreqHz, origFreq);

    const veenaA = new VeenaSynth(48_000.0, defaultVeenaConfig(VeenaVariant.Rudra, 130.81));
    const veenaB = new VeenaSynth(48_000.0, defaultVeenaConfig(VeenaVariant.Rudra, 130.81));
    veenaA.pluckMelody(130.81, 0.8);
    veenaB.pluckMelody(130.81, 0.8);
    assert.throws(() => veenaA.setGamaka(24.0, Number.NaN), NonFiniteInputError);
    const vbA = new Float64Array(256);
    const vbB = new Float64Array(256);
    veenaA.renderBlock(vbA);
    veenaB.renderBlock(vbB);
    assert.deepEqual(vbA, vbB);

    // TarafBank.renderBlock rejects mid-block NaN without mutating output
    const bank = new TarafBank(48_000.0, sitarYaman11TarafConfig(261.63), 1);
    const bv = new Float64Array(16).fill(0.1);
    bv[12] = Number.POSITIVE_INFINITY;
    const bankOut = new Float64Array(16).fill(9.0);
    assert.throws(() => bank.renderBlock(bv, bankOut), NonFiniteInputError);
    for (let i = 0; i < bankOut.length; i++) assert.equal(bankOut[i], 9.0);
  });

  it("FTZ canonicalization & regressions: DC-preserving jawari, high-SR pitch, boundary clamping", () => {
    assert.ok(Object.is(flushDenormal(-0.0), 0.0));
    assert.ok(Object.is(flushDenormal(1.0e-35), 0.0));
    assert.ok(Object.is(flushDenormal(-1.0e-35), 0.0));
    assert.equal(flushDenormal(1.0e-20), 1.0e-20);

    // TarafBank canonicalizes -0.0 and subnormals
    for (const val of [-0.0, 5e-324]) {
      const bank = new TarafBank(
        48_000.0,
        {
          frequenciesHz: [261.63],
          bridgeAdmittance: val,
          decay: 0.998,
          damping: 0.1,
          outputGain: val,
        },
        1,
      );
      assert.ok(Object.is(bank.bridgeAdmittance, 0.0));
    }

    // DC-preserving jawari H(1) = +1
    const bridge = new JawariBridge({
      curvature: 0.0,
      grazingThreshold: 0.15,
      jivaThread: 0.0,
      brightness: 1.0,
      formantSweepDepth: 0.5,
    });
    let refl = 0.0;
    for (let i = 0; i < 512; i++) {
      [refl] = bridge.reflect(0.5);
    }
    assert.ok(Math.abs(refl - 0.5) < 1e-3);

    // High sample rate low pitch accuracy (autocorrelation)
    for (const [sr, targetHz] of [
      [48_000.0, 20.0],
      [192_000.0, 55.0],
      [384_000.0, 65.41],
    ] as const) {
      const s = new PluckedString(
        sr,
        {
          freqHz: targetHz,
          decay: 0.9985,
          damping: 0.14,
          pluckPos: 0.12,
          bendSmoothingSeconds: 0.0,
          jawari: tanpuraJawariConfig(),
        },
        0x7777,
      );
      s.pluck(0.8, null, null);
      const total = Math.floor(sr * 0.5);
      const buf = new Float64Array(total);
      for (let i = 0; i < total; i++) buf[i] = s.processSample();
      const skip = Math.floor(total / 4);
      const expectedLag = Math.round(sr / targetHz);
      const minLag = Math.max(4, Math.floor(expectedLag / 2));
      const maxLag = Math.min(buf.length - skip - 1, Math.floor((expectedLag * 3) / 2));
      let bestLag = expectedLag;
      let bestCorr = Number.NEGATIVE_INFINITY;
      for (let lag = minLag; lag <= maxLag; lag++) {
        let corr = 0.0;
        const step = sr > 100_000 ? 4 : 1;
        for (let i = skip; i < buf.length - lag; i += step) {
          corr += buf[i] * buf[i + lag];
        }
        if (corr > bestCorr) {
          bestCorr = corr;
          bestLag = lag;
        }
      }
      const estHz = sr / bestLag;
      const centsErr = 1200.0 * Math.abs(Math.log2(estHz / targetHz));
      assert.ok(centsErr < 120.0, `pitch collapsed at sr=${sr}, target=${targetHz}: ${estHz} Hz`);
    }

    // Boundary frequencies with detune in Tanpura and Santoor
    const tanpura = new TanpuraSynth(
      48_000.0,
      defaultTanpuraConfig(440.0, TanpuraTunings.custom(new Array(4).fill(MAX_STRING_FREQ_HZ))),
    );
    assert.equal(tanpura.stringCount, 4);

    const santoor = new SantoorSynth(48_000.0, {
      ...standard10CoursesSantoorConfig(261.63),
      courses: [
        { freqHz: MIN_STRING_FREQ_HZ, stringsInCourse: 3, detuneCents: 15.0 },
        { freqHz: MAX_STRING_FREQ_HZ, stringsInCourse: 3, detuneCents: 15.0 },
      ],
    });
    assert.equal(santoor.totalStrings, 6);
  });

  it("Zero-CVE JS: Float64Array spoofing, aliasing, safeText, Symbol/null-proto, CWE-1321", () => {
    const sitar = new SitarSynth(48_000.0, yaman11SitarConfig(261.63));
    const bank = new TarafBank(48_000.0, sitarYaman11TarafConfig(261.63), 1);

    // Reject non-Float64Array & prototype-spoofed buffers
    const dv = new DataView(new ArrayBuffer(32));
    const f32 = new Float32Array(4);
    const bi64 = new BigInt64Array(4);
    const spoof1 = Object.setPrototypeOf([0, 0, 0, 0], Float64Array.prototype);
    const spoof2 = Object.setPrototypeOf({ length: 4 }, Float64Array.prototype);
    const spoof3 = { [Symbol.toStringTag]: "Float64Array", length: 4 };
    for (const bad of [null, undefined, dv, f32, bi64, [0, 0, 0, 0], spoof1, spoof2, spoof3]) {
      assert.throws(() => sitar.renderBlock(bad as unknown as Float64Array), InvalidInputError);
      assert.throws(
        () => sitar.renderBlockWithMeend(bad as unknown as Float64Array, new Float64Array(4)),
        InvalidInputError,
      );
      assert.throws(
        () => bank.renderBlock(bad as unknown as Float64Array, new Float64Array(4)),
        InvalidInputError,
      );
    }

    // Reject aliased / overlapping Float64Array views when length > 0
    const shared = new Float64Array(16);
    assert.throws(() => sitar.renderBlockWithMeend(shared, shared), InvalidInputError);
    assert.throws(
      () => sitar.renderBlockWithMeend(shared.subarray(0, 8), shared.subarray(4, 12)),
      InvalidInputError,
    );
    assert.throws(
      () => bank.renderBlock(shared.subarray(0, 8), shared.subarray(4, 12)),
      InvalidInputError,
    );

    // Non-overlapping views and zero-length views succeed
    sitar.renderBlockWithMeend(shared.subarray(0, 8), shared.subarray(8, 16));
    bank.renderBlock(new Float64Array(0), new Float64Array(0));

    // safeFormatValue & safeText never throw raw TypeError on hostile values
    const sym = Symbol("hostile");
    const nullProto = Object.create(null);
    const throwingObj = {
      toString() {
        throw new Error("boom");
      },
    };
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.equal(safeFormatValue(123n), "123");
    assert.equal(safeText(42), "42");
    assert.ok(safeFormatValue("x".repeat(200)).endsWith("..."));
    assert.ok(safeFormatValue({ toString: () => "y".repeat(200) }).endsWith("..."));
    for (const hostile of [sym, nullProto, throwingObj]) {
      assert.equal(typeof safeFormatValue(hostile), "string");
      assert.throws(() => new JawariBridge(hostile as unknown as ReturnType<typeof defaultJawariConfig>), InvalidInputError);
      assert.throws(() => validateFinite(hostile as unknown as string, Number.NaN), NonFiniteInputError);
      assert.throws(() => validateFinite("x", hostile), InvalidInputError);
      assert.throws(() => validateBridgeAdmittance(hostile as unknown as number), InvalidInputError);
      assert.throws(() => validateBlockLen(hostile as unknown as number), InvalidInputError);
    }
    assert.throws(() => new SplitMix64(-1), OutOfRangeError);
    assert.throws(() => new SplitMix64("bad" as unknown as number), InvalidInputError);

    // CWE-1321: JSON.parse __proto__ payload & temporary Object.prototype pollution
    const pollutedJawari = JSON.parse(
      '{"curvature":0.5,"grazingThreshold":0.15,"jivaThread":0.1,"brightness":0.7,"formantSweepDepth":0.4,"__proto__":{"pollutedInd02":true}}',
    );
    const jb = new JawariBridge(pollutedJawari);
    assert.equal(jb.config.curvature, 0.5);
    assert.equal(({} as { pollutedInd02?: boolean }).pollutedInd02, undefined);

    const proto = Object.prototype as Record<string, unknown>;
    try {
      proto.curvature = 0.5;
      proto.grazingThreshold = 0.15;
      proto.jivaThread = 0.1;
      proto.brightness = 0.7;
      proto.formantSweepDepth = 0.4;
      proto.freqHz = 220.0;
      proto.decay = 0.99;
      proto.damping = 0.2;
      proto.pluckPos = 0.15;
      proto.bendSmoothingSeconds = 0.0;
      proto.jawari = null;
      proto["0"] = 220.0;

      assert.throws(() => new JawariBridge({} as unknown as ReturnType<typeof defaultJawariConfig>), InvalidInputError);
      assert.throws(() => new PluckedString(48_000.0, {} as unknown as ReturnType<typeof melodyStringParams>, 1), InvalidInputError);
      assert.throws(
        () => new TanpuraSynth(48_000.0, defaultTanpuraConfig(130.81, TanpuraTunings.custom(new Array(2) as number[]))),
        InvalidInputError,
      );
      assert.throws(
        () => new ModalBodyResonator(48_000.0, new Array(1) as ModalSpec[], 0.5, 0.5),
        InvalidInputError,
      );
    } finally {
      for (const k of [
        "curvature",
        "grazingThreshold",
        "jivaThread",
        "brightness",
        "formantSweepDepth",
        "freqHz",
        "decay",
        "damping",
        "pluckPos",
        "bendSmoothingSeconds",
        "jawari",
        "0",
      ]) {
        delete proto[k];
      }
    }

    // Invalid enum / config containers
    assert.throws(
      () => new VeenaSynth(48_000.0, { ...defaultVeenaConfig(VeenaVariant.Rudra, 130.81), variant: "Bad" as VeenaVariant }),
      InvalidInputError,
    );
    assert.throws(
      () => new TanpuraSynth(48_000.0, { ...defaultTanpuraConfig(), tuning: { kind: "Bad" } as unknown as TanpuraTuning }),
      InvalidInputError,
    );
    assert.throws(
      () => new TanpuraSynth(48_000.0, { ...defaultTanpuraConfig(), tuning: "bad" as unknown as TanpuraTuning }),
      InvalidInputError,
    );
    assert.throws(() => new TanpuraSynth(48_000.0, defaultTanpuraConfig()).setAutoCycle("yes" as unknown as boolean), InvalidInputError);
    assert.throws(() => new SitarSynth(48_000.0, { ...yaman11SitarConfig(261.63), taraf: { ...sitarYaman11TarafConfig(261.63), frequenciesHz: "bad" as unknown as number[] } }), InvalidInputError);
    assert.throws(() => new SarodSynth(48_000.0, { ...defaultSarodConfig(196.0), taraf: { ...sitarYaman11TarafConfig(196.0), frequenciesHz: "bad" as unknown as number[] } }), InvalidInputError);
    assert.throws(() => new SantoorSynth(48_000.0, { ...standard10CoursesSantoorConfig(261.63), courses: "bad" as unknown as SantoorConfig["courses"] }), InvalidInputError);
    assert.throws(() => new ModalBodyResonator(48_000.0, "bad" as unknown as ModalSpec[], 0.5, 0.5), InvalidInputError);
    assert.throws(() => ModalBodyResonator.veenaTumbi(48_000.0, "Bad" as VeenaVariant, 0.5), InvalidInputError);
    assert.throws(() => defaultVeenaConfig("Bad" as VeenaVariant, 130.81), InvalidInputError);
    assert.throws(() => new TanpuraSynth(48_000.0, "bad" as unknown as TanpuraConfig), InvalidInputError);
    assert.ok(new IndianInstrumentError("X", "msg") instanceof Error);
  });

  it("ES2022 #private encapsulation, frozen enums, and package/warrant invariants", () => {
    const instances = [
      new JawariBridge(),
      new PluckedString(48_000.0, melodyStringParams(220.0), 1),
      new TarafBank(48_000.0, sitarYaman11TarafConfig(261.63), 1),
      new ModalBodyResonator(48_000.0, [], 1.0, 0.0),
      new TanpuraSynth(48_000.0, defaultTanpuraConfig()),
      new SitarSynth(48_000.0, yaman11SitarConfig(261.63)),
      new SarodSynth(48_000.0, defaultSarodConfig(196.0)),
      new VeenaSynth(48_000.0, defaultVeenaConfig(VeenaVariant.Rudra, 130.81)),
      new SantoorSynth(48_000.0, standard10CoursesSantoorConfig(261.63)),
      new SplitMix64(1),
    ];
    for (const inst of instances) {
      assert.deepEqual(Object.keys(inst), []);
      assert.deepEqual(Object.getOwnPropertyNames(inst), []);
    }

    assert.ok(Object.isFrozen(VeenaVariant));
    assert.ok(Object.isFrozen(TanpuraTuningKind));
    assert.ok(Object.isFrozen(TanpuraTunings));

    const pkgRoot = path.resolve(__dirname, "../..");
    const capJson = JSON.parse(fs.readFileSync(path.join(pkgRoot, "required_capabilities.json"), "utf-8"));
    assert.equal(capJson.package, "typescript/indian-plucked-drone");
    assert.deepEqual(capJson.capabilities, []);

    const pkgJson = JSON.parse(fs.readFileSync(path.join(pkgRoot, "package.json"), "utf-8"));
    assert.deepEqual(pkgJson.dependencies, {});

    const srcDir = path.join(pkgRoot, "src");
    const files = fs.readdirSync(srcDir).filter((f) => f.endsWith(".ts"));
    for (const f of files) {
      const code = fs.readFileSync(path.join(srcDir, f), "utf-8");
      assert.ok(!code.includes("node:"));
      assert.ok(!code.includes("eval("));
      assert.ok(!code.includes("Function("));
      assert.ok(!code.includes("RegExp"));
      assert.ok(!code.includes("\r\n"), `${f} must use LF line endings`);
      assert.ok(!code.includes("private "), `${f} must not use TS private keyword`);
      assert.ok(!code.includes("protected "), `${f} must not use TS protected keyword`);
    }

    const warrantSource = fs.readFileSync(path.join(pkgRoot, "indian-plucked-drone.warrant"), "utf-8");
    const parsed = parseWarrant(warrantSource);
    assert.equal(parsed.name, "indian_plucked_drone");
    assert.ok(parsed.operations.size > 0);
  });

  it("Round-1 Zero-CVE regressions: shadowed TypedArray props, -0.0 normalization, preset validateFreqHz, SplitMix64 bounds, staged renderBlock", () => {
    // 1. A1: Reject genuine Float64Array views with own shadowing properties
    const sitar = new SitarSynth(48_000.0, yaman11SitarConfig(261.63));
    const bank = new TarafBank(48_000.0, sitarYaman11TarafConfig(261.63), 1);
    const pStr = new PluckedString(48_000.0, melodyStringParams(220.0), 1);
    const tanpura = new TanpuraSynth(48_000.0, defaultTanpuraConfig());
    const sarod = new SarodSynth(48_000.0, defaultSarodConfig(196.0));
    const veena = new VeenaSynth(48_000.0, defaultVeenaConfig(VeenaVariant.Rudra, 130.81));
    const santoor = new SantoorSynth(48_000.0, standard10CoursesSantoorConfig(261.63));

    for (const prop of ["length", "byteLength", "byteOffset", "buffer"] as const) {
      const valueShadowed = new Float64Array(2);
      Object.defineProperty(valueShadowed, prop, {
        value: prop === "buffer" ? new ArrayBuffer(8) : 4096,
      });
      const getterShadowed = new Float64Array(4);
      Object.defineProperty(getterShadowed, prop, {
        get() {
          throw new Error(`shadowed ${prop} getter`);
        },
      });
      for (const badView of [valueShadowed, getterShadowed]) {
        assert.throws(() => pStr.renderBlock(badView), InvalidInputError);
        assert.throws(() => tanpura.renderBlock(badView), InvalidInputError);
        assert.throws(() => sitar.renderBlock(badView), InvalidInputError);
        assert.throws(() => sarod.renderBlock(badView), InvalidInputError);
        assert.throws(() => veena.renderBlock(badView), InvalidInputError);
        assert.throws(() => santoor.renderBlock(badView), InvalidInputError);
        assert.throws(
          () => sitar.renderBlockWithMeend(badView, new Float64Array(4)),
          InvalidInputError,
        );
        assert.throws(
          () => sitar.renderBlockWithMeend(new Float64Array(4), badView),
          InvalidInputError,
        );
        assert.throws(
          () => bank.renderBlock(badView, new Float64Array(4)),
          InvalidInputError,
        );
        assert.throws(
          () => bank.renderBlock(new Float64Array(4), badView),
          InvalidInputError,
        );
      }
    }

    // Shadowed `.set` property on output cannot break or hijack staged commit
    const shadowedSetOut = new Float64Array(16).fill(3.0);
    Object.defineProperty(shadowedSetOut, "set", {
      value() {
        throw new Error("hijacked set");
      },
    });
    pStr.pluck(0.7, null, null);
    pStr.renderBlock(shadowedSetOut);
    assert.ok(shadowedSetOut.some((v) => v !== 3.0));

    // 2. A2: -0.0 normalization in integer count validators
    for (const res of [
      validateBlockLen(-0.0),
      validateModeCount(-0.0),
      validateTarafCount(-0.0),
    ]) {
      assert.ok(Object.is(res, 0.0));
      assert.ok(!Object.is(res, -0.0));
    }
    assert.throws(() => validateStringCount("s", -0.0), EmptyInputError);
    assert.equal(bank.stringEnergy(-0.0), 0.0);
    assert.equal(bank.delayLineEnergy(-0.0), 0.0);
    sitar.pluckChikari(-0.0, 0.5);
    santoor.strikeCourse(-0.0, 0.5);

    // 3. Finding 4.1: validateFreqHz + preset frequency builders + derived harmonic bounds
    assert.throws(() => validateFreqHz("freq_hz", 0.0), ZeroDivisionError);
    assert.throws(() => validateFreqHz("freq_hz", -0.0), ZeroDivisionError);
    assert.throws(() => validateFreqHz("freq_hz", -100.0), OutOfRangeError);
    assert.throws(() => validateFreqHz("freq_hz", 5e-324), OutOfRangeError);
    assert.throws(() => validateFreqHz("freq_hz", 19.99), OutOfRangeError);
    assert.throws(() => validateFreqHz("freq_hz", 12_000.01), OutOfRangeError);
    assert.throws(() => validateFreqHz("freq_hz", 1e9), OutOfRangeError);
    assert.throws(() => validateFreqHz("freq_hz", Number.NaN), NonFiniteInputError);
    assert.throws(() => validateFreqHz("freq_hz", "bad"), InvalidInputError);

    const builders: Array<(f: number) => unknown> = [
      (f) => melodyStringParams(f),
      (f) => sitarYaman11TarafConfig(f),
      (f) => sitarBhairav13TarafConfig(f),
      (f) => sarod15TarafConfig(f),
      (f) => resolveTanpuraFrequencies(TanpuraTunings.PaSaSaSa, f),
      (f) => defaultTanpuraConfig(f),
      (f) => yaman11SitarConfig(f),
      (f) => bhairav13SitarConfig(f),
      (f) => defaultSarodConfig(f),
      (f) => defaultVeenaConfig(VeenaVariant.Rudra, f),
      (f) => standard10CoursesSantoorConfig(f),
      (f) => TanpuraTunings.custom([f]),
      (f) => resolveTanpuraFrequencies({ kind: TanpuraTuningKind.Custom, frequenciesHz: [f] }, 261.63),
    ];
    for (const build of builders) {
      assert.throws(() => build(0.0), ZeroDivisionError);
      assert.throws(() => build(-0.0), ZeroDivisionError);
      for (const badFreq of [-100.0, 5e-324, 19.5, 12_001.0, 1e9]) {
        assert.throws(() => build(badFreq), OutOfRangeError);
      }
      assert.throws(() => build(Number.NaN), NonFiniteInputError);
    }

    // Derived harmonics stay strictly within [MIN_STRING_FREQ_HZ, MAX_STRING_FREQ_HZ] at boundary saHz
    for (const saBoundary of [MIN_STRING_FREQ_HZ, MAX_STRING_FREQ_HZ]) {
      const checkFreq = (f: number) => {
        assert.ok(
          f >= MIN_STRING_FREQ_HZ && f <= MAX_STRING_FREQ_HZ,
          `derived frequency ${f} outside [${MIN_STRING_FREQ_HZ}, ${MAX_STRING_FREQ_HZ}]`,
        );
      };
      sitarYaman11TarafConfig(saBoundary).frequenciesHz.forEach(checkFreq);
      sitarBhairav13TarafConfig(saBoundary).frequenciesHz.forEach(checkFreq);
      sarod15TarafConfig(saBoundary).frequenciesHz.forEach(checkFreq);
      resolveTanpuraFrequencies(TanpuraTunings.PaSaSaSa, saBoundary).forEach(checkFreq);
      const sitarY = yaman11SitarConfig(saBoundary);
      sitarY.chikariFreqsHz.forEach(checkFreq);
      sitarY.taraf.frequenciesHz.forEach(checkFreq);
      const sitarB = bhairav13SitarConfig(saBoundary);
      sitarB.chikariFreqsHz.forEach(checkFreq);
      sitarB.taraf.frequenciesHz.forEach(checkFreq);
      const sarodC = defaultSarodConfig(saBoundary);
      sarodC.chikariFreqsHz.forEach(checkFreq);
      sarodC.taraf.frequenciesHz.forEach(checkFreq);
      defaultVeenaConfig(VeenaVariant.Saraswati, saBoundary).talaFreqsHz.forEach(checkFreq);
      standard10CoursesSantoorConfig(saBoundary).courses.forEach((c) => checkFreq(c.freqHz));
    }

    // 4. Finding 4.2: SplitMix64 & constructors reject negative / > u64::MAX seeds
    for (const badSeed of [-1n, -1000n, 0xffff_ffff_ffff_ffffn + 1n, 10n ** 30n, -5, 1.5, Number.MAX_SAFE_INTEGER + 1]) {
      assert.throws(() => new SplitMix64(badSeed), OutOfRangeError);
      assert.throws(() => new PluckedString(48_000.0, melodyStringParams(220.0), badSeed), OutOfRangeError);
      assert.throws(() => new TarafBank(48_000.0, sitarYaman11TarafConfig(261.63), badSeed), OutOfRangeError);
      assert.throws(
        () => new TanpuraSynth(48_000.0, { ...defaultTanpuraConfig(), seed: badSeed }),
        OutOfRangeError,
      );
      assert.throws(
        () => new SitarSynth(48_000.0, { ...yaman11SitarConfig(261.63), seed: badSeed }),
        OutOfRangeError,
      );
      assert.throws(
        () => new SarodSynth(48_000.0, { ...defaultSarodConfig(196.0), seed: badSeed }),
        OutOfRangeError,
      );
      assert.throws(
        () => new VeenaSynth(48_000.0, { ...defaultVeenaConfig(VeenaVariant.Rudra, 130.81), seed: badSeed }),
        OutOfRangeError,
      );
      assert.throws(
        () => new SantoorSynth(48_000.0, { ...standard10CoursesSantoorConfig(261.63), seed: badSeed }),
        OutOfRangeError,
      );
    }
    const maxSeedRng = new SplitMix64(0xffff_ffff_ffff_ffffn);
    assert.equal(typeof maxSeedRng.nextU64(), "bigint");
    const negZeroRng = new SplitMix64(-0.0);
    assert.equal(negZeroRng.nextU64(), new SplitMix64(0n).nextU64());

    // 5. Finding 4.3: Staged renderBlock preserves both output and state on error & handles length 0
    const p1 = new PluckedString(48_000.0, melodyStringParams(220.0), 7);
    const p2 = p1.clone();
    p1.pluck(0.8, null, null);
    p2.pluck(0.8, null, null);
    const shadowedLen = new Float64Array(16).fill(4.0);
    Object.defineProperty(shadowedLen, "length", { value: 4096 });
    assert.throws(() => p1.renderBlock(shadowedLen), InvalidInputError);
    p1.renderBlock(new Float64Array(0));
    const b1 = new Float64Array(64);
    const b2 = new Float64Array(64);
    p1.renderBlock(b1);
    p2.renderBlock(b2);
    assert.deepEqual(b1, b2);

    const tA = new TanpuraSynth(48_000.0, defaultTanpuraConfig());
    const tB = new TanpuraSynth(48_000.0, defaultTanpuraConfig());
    tA.renderBlock(new Float64Array(0));
    assert.throws(() => tA.renderBlock(shadowedLen), InvalidInputError);
    tA.renderBlock(b1);
    tB.renderBlock(b2);
    assert.deepEqual(b1, b2);

    const srA = new SarodSynth(48_000.0, defaultSarodConfig(196.0));
    const srB = new SarodSynth(48_000.0, defaultSarodConfig(196.0));
    srA.pluckBaj(196.0, 0.8, 0.0);
    srB.pluckBaj(196.0, 0.8, 0.0);
    srA.renderBlock(new Float64Array(0));
    assert.throws(() => srA.renderBlock(shadowedLen), InvalidInputError);
    srA.renderBlock(b1);
    srB.renderBlock(b2);
    assert.deepEqual(b1, b2);

    const vA = new VeenaSynth(48_000.0, defaultVeenaConfig(VeenaVariant.Rudra, 130.81));
    const vB = new VeenaSynth(48_000.0, defaultVeenaConfig(VeenaVariant.Rudra, 130.81));
    vA.pluckMelody(130.81, 0.8);
    vB.pluckMelody(130.81, 0.8);
    vA.renderBlock(new Float64Array(0));
    assert.throws(() => vA.renderBlock(shadowedLen), InvalidInputError);
    vA.renderBlock(b1);
    vB.renderBlock(b2);
    assert.deepEqual(b1, b2);

    const stA = new SantoorSynth(48_000.0, standard10CoursesSantoorConfig(261.63));
    const stB = new SantoorSynth(48_000.0, standard10CoursesSantoorConfig(261.63));
    stA.strikeCourse(0, 0.85);
    stB.strikeCourse(0, 0.85);
    stA.renderBlock(new Float64Array(0));
    assert.throws(() => stA.renderBlock(shadowedLen), InvalidInputError);
    stA.renderBlock(b1);
    stB.renderBlock(b2);
    assert.deepEqual(b1, b2);

    sitar.renderBlock(new Float64Array(0));
    sitar.renderBlockWithMeend(new Float64Array(0), new Float64Array(0));
  });
});
