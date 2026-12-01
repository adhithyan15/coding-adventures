import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import {
  AngaKind,
  AngaKindType,
  BeatMarker,
  BeatMarkerKind,
  CANONICAL_RAGAS,
  CANONICAL_TALAS,
  CapacityExceededError,
  CurvePoint,
  I64_MAX,
  I64_MIN,
  InvalidInputError,
  Layakari,
  Laya,
  MAX_CURVE_POINTS,
  MAX_ERROR_MESSAGE_BYTES,
  MAX_MPE_BYTES,
  MAX_MPE_EVENTS,
  MAX_SA_HZ,
  MAX_SCL_BYTES,
  MAX_SCL_CENTS,
  MAX_SCL_DEGREES,
  MAX_TALA_BEATS,
  MAX_TIHAI_BEATS,
  MAX_TIHAI_RESULTS,
  MIN_SA_HZ,
  MalformedScaleError,
  MeendKind,
  MelakartaInfo,
  MelakartaSwaras,
  MpeEvent,
  MpeEventKind,
  MusicTheoryError,
  OverflowError,
  PitchBend14,
  Raga,
  RagaId,
  RationalRatio,
  SHRUTI_TABLE,
  ScalaScale,
  SclPitch,
  SclPitchKind,
  Swara,
  SwaraStep,
  THAAT_TABLE,
  Tala,
  TalaDivision,
  TalaId,
  Thaat,
  ThaatInfo,
  TihaiPlan,
  Tradition,
  U128_MAX,
  U64_MAX,
  boundErrorMessage,
  configureLowerZone,
  curvePitchCentsToFloat64,
  encodeMidiMessages,
  exportOrnamentNote,
  findRagaByName,
  findTihaiCandidates,
  gcdU128,
  gcdU64,
  generateAndolanCurve,
  generateGamakaCurve,
  generateKanSwarCurve,
  generateMeendCurve,
  getRaga,
  getTala,
  isFloat64Array,
  isUint8Array,
  layaDefaultBpm,
  layakariRatio,
  melakartaInfo,
  melakartaSwaras,
  mpePitchBend14bit,
  mpePitchBend14bitF64,
  mpePitchBend14bitRecord,
  parseScl,
  readOwn,
  safeFormatValue,
  safeText,
  shrutiFrequencyHz,
  shrutiInfo,
  shrutiRatio,
  swaraDefaultShrutiIndex,
  swaraSymbol,
  thaatInfo,
  tihaiSolve,
  truncateUtf8Bytes,
  utf8ByteLength,
  validateBoolean,
  validateFinite,
  validateI64,
  validatePlainObject,
  validateRange,
  validateSaHz,
  validateSafeIntRange,
  validateU64,
} from "../src/index.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const NON_FINITES = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY];

describe("Hostile Inputs & Zero-CVE Security Hardening (IND01)", () => {
  it("CWE-20 / CWE-369: rejects invalid shruti indices, non-finite Sa, zero rationals, and bad types", () => {
    for (const idx of [-1, 22, 255, 1.5, Number.NaN, "0" as unknown as number]) {
      assert.throws(() => shrutiRatio(idx), InvalidInputError);
      assert.throws(() => shrutiInfo(idx), InvalidInputError);
    }

    for (const badSa of [
      ...NON_FINITES,
      0.0,
      -0.0,
      -240.0,
      MIN_SA_HZ - 0.001,
      MAX_SA_HZ + 0.001,
      1e12,
      "240" as unknown as number,
    ]) {
      assert.throws(() => validateSaHz(badSa), InvalidInputError);
      assert.throws(() => shrutiFrequencyHz(0, badSa, 0), InvalidInputError);
    }

    assert.throws(() => shrutiFrequencyHz(0, 240.0, -9), InvalidInputError);
    assert.throws(() => shrutiFrequencyHz(0, 240.0, 9), InvalidInputError);
    assert.throws(() => new RationalRatio(0, 1), InvalidInputError);
    assert.throws(() => new RationalRatio(1, 0), InvalidInputError);
    assert.throws(() => new RationalRatio(0, 0), InvalidInputError);
    assert.throws(() => new RationalRatio(-1, 2), InvalidInputError);
    assert.throws(() => new RationalRatio(U64_MAX + 1n, 2n), InvalidInputError);
    assert.throws(() => gcdU64(-1, 5), InvalidInputError);
    assert.throws(() => gcdU128(U128_MAX + 1n, 5n), InvalidInputError);
  });

  it("CWE-190: detects rational arithmetic overflow, frequency underflow, and tihai/MPE bounds", () => {
    const huge = new RationalRatio(U64_MAX, 2n);
    assert.throws(() => huge.checkedMul(huge), OverflowError);

    const tiny = new RationalRatio(1n, U64_MAX);
    assert.throws(() => huge.checkedDiv(tiny), OverflowError);

    // Tihai boundary rejections
    assert.throws(() => tihaiSolve(0, 4, 0), InvalidInputError);
    assert.throws(() => tihaiSolve(MAX_TALA_BEATS + 1, 4, 0), InvalidInputError);
    assert.throws(() => tihaiSolve(16, 0, 0), InvalidInputError);
    assert.throws(() => tihaiSolve(16, MAX_TIHAI_BEATS + 1, 0), InvalidInputError);
    assert.throws(() => tihaiSolve(16, 4, MAX_TIHAI_BEATS + 1), InvalidInputError);
    assert.throws(() => tihaiSolve(U64_MAX, U64_MAX, U64_MAX), InvalidInputError);

    assert.throws(() => findTihaiCandidates(0, 2, 2, true), InvalidInputError);
    assert.throws(() => findTihaiCandidates(16, 0, 2, true), InvalidInputError);
    assert.throws(() => findTihaiCandidates(16, 65, 2, true), InvalidInputError);
    assert.throws(() => findTihaiCandidates(16, 2, 200, true), InvalidInputError);
    assert.throws(() => findTihaiCandidates(16, 2, 2, "true" as unknown as boolean), InvalidInputError);

    // Underflow check on ScalaScale degree multiplication
    const quarter = new ScalaScale("Quarter", [SclPitch.ratio(new RationalRatio(1, 4))]);
    assert.throws(() => quarter.frequencyForDegree(20.0, 512), OverflowError);
  });

  it("CWE-20 / CWE-400 / CWE-1333: bounded Scala .scl parser rejects DoS and malformed docs linearly", () => {
    assert.throws(() => parseScl(123 as unknown as string), InvalidInputError);

    const tooBig = "!".repeat(MAX_SCL_BYTES + 1);
    assert.throws(() => parseScl(tooBig), CapacityExceededError);

    const tooManyDegrees = `Too many\n${MAX_SCL_DEGREES + 1}\n`;
    assert.throws(() => parseScl(tooManyDegrees), CapacityExceededError);

    // Comment flood within budget must parse linearly without backtracking
    const flood = `${"! comment\n".repeat(4000)}Safe\n1\n2/1\n`;
    assert.ok(utf8ByteLength(flood) <= MAX_SCL_BYTES);
    const parsed = parseScl(flood);
    assert.equal(parsed.degreeCount, 1);

    const badDocs = [
      "",
      "! only comments\n! still comment\n",
      "Only description\n",
      "Bad count\n-1\n",
      "Bad count\n+3\n100.0\n200.0\n300.0\n",
      "Zero denom\n1\n3/0\n",
      "Zero num\n1\n0/3\n",
      "Zero int\n1\n0\n",
      "Unison ratio\n1\n1/1\n",
      "Unison int\n1\n1\n",
      "Sub-unison ratio\n1\n1/2\n",
      "Sub-unison extreme\n1\n1/18446744073709551615\n",
      "Double slash\n1\n3/2/1\n",
      "Mixed dot slash\n1\n1.5/2\n",
      "NaN cents\n1\nNaN.\n",
      "Inf cents\n1\ninf.\n",
      "Negative cents\n1\n-100.0\n",
      "Zero cents\n1\n0.0\n",
      "Double dot\n1\n100.0.0\n",
      "Plus cents\n1\n+100.0\n",
      `Over max cents\n1\n${(MAX_SCL_CENTS + 1.0).toFixed(1)}\n`,
      "U64 overflow\n1\n18446744073709551616/1\n",
      "Too few lines\n2\n100.0\n",
      "Extra pitch lines\n1\n100.0\n200.0\n",
      "Empty pitch line\n1\n! inline only\n",
    ];
    for (const doc of badDocs) {
      assert.throws(() => parseScl(doc), MalformedScaleError, `expected failure for ${JSON.stringify(doc)}`);
    }

    const zeroDeg = parseScl("Empty\n0\n");
    assert.throws(() => zeroDeg.frequencyForDegree(240.0, 1), InvalidInputError);
    assert.throws(() => zeroDeg.frequencyForDegree(240.0, 2000), InvalidInputError);
  });

  it("CWE-20 / CWE-400: validates Melakartas, Ragas, Talas, Ornaments, and MPE boundaries", () => {
    for (const badMel of [-1, 0, 73, 255, 1.5, Number.NaN]) {
      assert.throws(() => melakartaSwaras(badMel), InvalidInputError);
      assert.throws(() => melakartaInfo(badMel), InvalidInputError);
    }
    assert.throws(() => new MelakartaSwaras(2, 1, 1, 1, 1), InvalidInputError);
    assert.throws(() => new MelakartaSwaras(1, 1, 1, 3, 2), InvalidInputError);
    assert.throws(() => findRagaByName(""), InvalidInputError);
    assert.throws(() => findRagaByName("   "), InvalidInputError);
    assert.throws(() => findRagaByName("a".repeat(200)), InvalidInputError);
    assert.throws(() => findRagaByName(" ".repeat(50_000_000) + "Yaman"), InvalidInputError);
    assert.throws(() => findRagaByName("NotARaga"), InvalidInputError);
    assert.throws(() => findRagaByName(null as unknown as string), InvalidInputError);

    // Subnormal & -0.0 canonicalization in validateRange / validateSafeIntRange / CurvePoint
    assert.ok(Object.is(validateRange("x", 5e-324, 0.0, 1.0), 0.0));
    assert.ok(Object.is(validateRange("x", -5e-324, -1.0, 1.0), 0.0));
    assert.ok(Object.is(validateRange("x", -0.0, 0.0, 1.0), 0.0));
    assert.throws(() => validateRange("x", 5e-324, 5e-324, 1.0), InvalidInputError);
    assert.throws(() => validateRange("x", -5e-324, -1.0, -5e-324), InvalidInputError);
    assert.ok(Object.is(validateSafeIntRange("x", -0.0, 0, 10), 0));
    const subPt = new CurvePoint(5e-324, -5e-324, -0.0, 64);
    assert.ok(Object.is(subPt.timeSeconds, 0.0));
    assert.ok(Object.is(subPt.pitchCents, 0.0));
    assert.ok(Object.is(subPt.timbreCc74, 0));
    assert.throws(() => getRaga("BadRaga" as unknown as RagaId), InvalidInputError);
    assert.throws(() => thaatInfo("BadThaat" as unknown as Thaat), InvalidInputError);
    assert.throws(() => swaraSymbol("BadSwara" as unknown as Swara), InvalidInputError);
    assert.throws(() => swaraDefaultShrutiIndex("BadSwara" as unknown as Swara), InvalidInputError);

    const teental = getTala(TalaId.Teental);
    for (const badBpm of [...NON_FINITES, 0.0, -60.0, 9.9, 1000.1]) {
      assert.throws(() => teental.cycleDurationSeconds(badBpm, Layakari.Barabar), InvalidInputError);
    }
    assert.throws(() => getTala("BadTala" as unknown as TalaId), InvalidInputError);
    assert.throws(() => layaDefaultBpm("BadLaya" as unknown as Laya), InvalidInputError);
    assert.throws(() => layakariRatio("BadLayakari" as unknown as Layakari), InvalidInputError);

    for (const badF of NON_FINITES) {
      assert.throws(() => generateMeendCurve(badF, 0.0, 1.0, 8, MeendKind.Linear), InvalidInputError);
      assert.throws(() => generateMeendCurve(0.0, badF, 1.0, 8, MeendKind.Linear), InvalidInputError);
      assert.throws(() => generateMeendCurve(0.0, 100.0, badF, 8, MeendKind.Linear), InvalidInputError);
      assert.throws(() => generateGamakaCurve(0.0, badF, 5.0, 1.0, 8), InvalidInputError);
      assert.throws(() => generateGamakaCurve(0.0, 50.0, badF, 1.0, 8), InvalidInputError);
      assert.throws(() => generateAndolanCurve(0.0, badF, 2.0, 1.0, 8), InvalidInputError);
      assert.throws(() => generateKanSwarCurve(100.0, 0.0, badF, 1.0, 8), InvalidInputError);
      assert.throws(() => mpePitchBend14bitF64(badF, 48), InvalidInputError);
    }

    assert.throws(() => generateMeendCurve(0.0, 100.0, 1.0, 0, MeendKind.Linear), InvalidInputError);
    assert.throws(
      () => generateMeendCurve(0.0, 100.0, 1.0, MAX_CURVE_POINTS + 1, MeendKind.Linear),
      CapacityExceededError,
    );
    assert.throws(() => generateMeendCurve(0.0, 100.0, 1.0, 4, "BadKind" as unknown as MeendKind), InvalidInputError);

    assert.throws(() => mpePitchBend14bit(0, 0), InvalidInputError);
    assert.throws(() => mpePitchBend14bit(0, 97), InvalidInputError);
    assert.throws(() => mpePitchBend14bit(I64_MAX, 48), InvalidInputError);
    assert.throws(() => mpePitchBend14bit(I64_MIN, 48), InvalidInputError);
    assert.throws(() => mpePitchBend14bit(I64_MAX + 1n, 48), InvalidInputError);
    assert.throws(() => configureLowerZone(0, 48), InvalidInputError);
    assert.throws(() => configureLowerZone(16, 48), InvalidInputError);

    const validPt = new CurvePoint(0.0, 0.0, 64, 64);
    assert.throws(() => exportOrnamentNote(0, 60, 100, [validPt], 48), InvalidInputError);
    assert.throws(() => exportOrnamentNote(16, 60, 100, [validPt], 48), InvalidInputError);
    assert.throws(() => exportOrnamentNote(1, 128, 100, [validPt], 48), InvalidInputError);
    assert.throws(() => exportOrnamentNote(1, 60, 128, [validPt], 48), InvalidInputError);
    assert.throws(() => exportOrnamentNote(1, 60, 100, [], 48), InvalidInputError);

    const tooManyPoints = new Array<CurvePoint>(Math.floor(MAX_MPE_EVENTS / 3) + 1).fill(validPt);
    assert.throws(() => exportOrnamentNote(1, 60, 100, tooManyPoints, 48), CapacityExceededError);

    const oversizedEvents = new Array<MpeEvent>(MAX_MPE_EVENTS + 1).fill(MpeEvent.pitchBend(1, 8192));
    assert.throws(() => encodeMidiMessages(oversizedEvents), CapacityExceededError);

    // Bounded UTF-8 error message truncation (multibyte + surrogate pairs)
    const longUtf8 = "स".repeat(300);
    const err = MusicTheoryError.invalidInput(longUtf8);
    assert.ok(err instanceof InvalidInputError);
    assert.equal(err.variant, "INVALID_INPUT");
    assert.ok(utf8ByteLength(err.message) <= MAX_ERROR_MESSAGE_BYTES);
    assert.ok(err.message.endsWith("..."));

    const emojiBounded = boundErrorMessage("🎵".repeat(100));
    assert.ok(utf8ByteLength(emojiBounded) <= MAX_ERROR_MESSAGE_BYTES);
    assert.ok(emojiBounded.endsWith("..."));

    assert.ok(MAX_MPE_BYTES >= 1_048_576);
  });

  it("Zero-CVE: safeText / safeFormatValue, prototype spoofing, #private encapsulation, and defensive copies", () => {
    const nullProto = Object.create(null) as object;
    const throwingToString = {
      toString() {
        throw new Error("hostile toString");
      },
    };
    const throwingToPrimitive = {
      [Symbol.toPrimitive]() {
        throw new Error("hostile toPrimitive");
      },
    };

    for (const hostile of [
      null,
      undefined,
      Symbol("hostile"),
      nullProto,
      throwingToString,
      throwingToPrimitive,
      "x".repeat(300),
    ]) {
      const formatted = safeFormatValue(hostile);
      assert.equal(typeof formatted, "string");
      assert.equal(typeof safeText(hostile), "string");
      const err = new InvalidInputError(hostile);
      assert.ok(utf8ByteLength(err.message) <= MAX_ERROR_MESSAGE_BYTES);
    }

    // Spoofed instances & typed arrays rejected
    const fakeRatio = Object.create(RationalRatio.prototype) as RationalRatio;
    const validRatio = new RationalRatio(3, 2);
    assert.throws(() => validRatio.checkedMul(fakeRatio), InvalidInputError);
    assert.throws(() => validRatio.checkedDiv(fakeRatio), InvalidInputError);
    assert.equal(validRatio.equals(fakeRatio), false);

    const fakePitch = Object.create(SclPitch.prototype) as SclPitch;
    assert.throws(() => new ScalaScale("Fake", [fakePitch]), InvalidInputError);

    const fakeEvent = Object.create(MpeEvent.prototype) as MpeEvent;
    assert.throws(() => encodeMidiMessages([fakeEvent]), InvalidInputError);

    const fakeCurvePt = Object.create(CurvePoint.prototype) as CurvePoint;
    assert.throws(() => curvePitchCentsToFloat64([fakeCurvePt]), InvalidInputError);

    const spoofedUint8 = Object.setPrototypeOf([], Uint8Array.prototype);
    const spoofedF64 = Object.setPrototypeOf([], Float64Array.prototype);
    assert.equal(isUint8Array(spoofedUint8), false);
    assert.equal(isFloat64Array(spoofedF64), false);
    assert.equal(isUint8Array(new Uint8Array([1, 2])), true);
    assert.equal(isFloat64Array(new Float64Array([1.0, 2.0])), true);
    for (const prop of ["length", "byteLength", "byteOffset", "buffer"] as const) {
      const shadowedU8 = new Uint8Array([1, 2]);
      Object.defineProperty(shadowedU8, prop, {
        value: prop === "buffer" ? new ArrayBuffer(0) : 999,
      });
      assert.equal(isUint8Array(shadowedU8), false);

      const shadowedF64 = new Float64Array([1.0, 2.0]);
      Object.defineProperty(shadowedF64, prop, {
        get() {
          throw new Error(`hostile ${prop} getter`);
        },
      });
      assert.equal(isFloat64Array(shadowedF64), false);
    }

    // Sparse arrays and prototype-polluted plain objects
    const sparse = new Array<MpeEvent>(2);
    assert.throws(() => encodeMidiMessages(sparse), InvalidInputError);

    const polluted = JSON.parse('{"__proto__":{"polluted":true},"pitchCents":10,"timbreCc74":64,"pressure":64}') as CurvePoint;
    const okFromPlain = exportOrnamentNote(1, 60, 100, [polluted], 48);
    assert.equal(okFromPlain.length, 6);
    assert.equal(readOwn({}, "toString"), undefined);
    assert.throws(() => validatePlainObject("cfg", []), InvalidInputError);
    assert.throws(() => validatePlainObject("cfg", new Date()), InvalidInputError);
    assert.throws(() => validateFinite("x", "nan"), InvalidInputError);
    assert.throws(() => validateRange("x", 1, 5, 2), InvalidInputError);
    assert.throws(() => validateSafeIntRange("x", 1, 5, 2), InvalidInputError);
    assert.throws(() => validateBoolean("flag", 1), InvalidInputError);

    // Object.freeze + defensive copy immutability
    assert.ok(Object.isFrozen(SHRUTI_TABLE));
    assert.ok(Object.isFrozen(THAAT_TABLE));
    assert.ok(Object.isFrozen(CANONICAL_RAGAS));
    assert.ok(Object.isFrozen(CANONICAL_TALAS));
    assert.ok(Object.isFrozen(validRatio));

    const scale = parseScl("Test\n1\n2/1\n");
    const degCopy = scale.degrees;
    degCopy.pop();
    assert.equal(scale.degrees.length, 1);

    const yaman = getRaga(RagaId.Yaman);
    const arohaCopy = yaman.aroha;
    arohaCopy.pop();
    assert.ok(yaman.aroha.length > arohaCopy.length);

    const teental = getTala(TalaId.Teental);
    const divCopy = teental.divisions;
    divCopy.pop();
    assert.equal(teental.divisions.length, 4);

    // Unused helper constructor & edge-branch assertions so all exports and guards stay verified
    assert.throws(() => new PitchBend14(20_000), InvalidInputError);
    assert.equal(new PitchBend14(8192).equals(null), false);
    assert.throws(() => new TihaiPlan(0, 1, 0), InvalidInputError);
    assert.equal(new TihaiPlan(17, 2, 15).equals(null), false);
    assert.throws(() => new TalaDivision(0, BeatMarker.Sam, AngaKind.Vibhag), InvalidInputError);
    assert.throws(() => new TalaDivision(4, "bad" as unknown as BeatMarker, AngaKind.Vibhag), InvalidInputError);
    assert.throws(() => new TalaDivision(4, BeatMarker.Sam, "bad" as unknown as AngaKind), InvalidInputError);
    assert.equal(BeatMarker.Sam.equals(null), false);
    assert.equal(AngaKind.Vibhag.equals(null), false);
    assert.throws(() => new BeatMarker(Symbol("bad"), BeatMarkerKind.Sam), InvalidInputError);
    assert.throws(() => new AngaKind(Symbol("bad"), AngaKindType.Vibhag), InvalidInputError);
    assert.throws(() => new SclPitch(Symbol("bad"), SclPitchKind.Cents, undefined, 100), InvalidInputError);
    assert.throws(() => new MpeEvent(Symbol("bad"), MpeEventKind.NoteOn, 1, 60, 100), InvalidInputError);
    assert.throws(() => new Tala(TalaId.Teental, "Bad", 16, "not-array" as unknown as TalaDivision[]), InvalidInputError);
    assert.throws(() => new Tala(TalaId.Teental, "Bad", 16, ["x" as unknown as TalaDivision]), InvalidInputError);
    assert.throws(
      () =>
        new Raga({
          id: RagaId.Yaman,
          name: "",
          tradition: Tradition.Hindustani,
          thaat: Thaat.Kalyan,
          melakarta: 65,
          aroha: [],
          avaroha: [],
          vadi: Swara.Sa,
          samvadi: Swara.Pa,
          pakad: [],
          praahara: "Night",
        }),
      InvalidInputError,
    );
    assert.throws(() => new SwaraStep(Swara.Sa, 99, 0), InvalidInputError);

    // Additional edge-branch checks across error, shruti, scl, mpe, and tala
    assert.equal(utf8ByteLength("aéस🎵"), 1 + 2 + 3 + 4);
    assert.equal(truncateUtf8Bytes("abc", 0), "");
    assert.equal(truncateUtf8Bytes("aé", 10), "aé");
    assert.throws(() => utf8ByteLength(null as unknown as string), InvalidInputError);
    assert.throws(() => truncateUtf8Bytes(null as unknown as string, 10), InvalidInputError);
    assert.throws(() => truncateUtf8Bytes("abc", Number.NaN), InvalidInputError);
    assert.throws(() => readOwn(null as unknown as object, "a"), InvalidInputError);
    assert.throws(() => readOwn({}, Symbol("k") as unknown as string), InvalidInputError);
    assert.throws(() => new ThaatInfo("" as unknown as Thaat, "x", [], []), InvalidInputError);
    assert.throws(() => new ThaatInfo(Thaat.Bilawal, "", [], []), InvalidInputError);
    assert.throws(() => new ThaatInfo(Thaat.Bilawal, "x", "bad" as unknown as Swara[], []), InvalidInputError);
    assert.throws(() => new ThaatInfo(Thaat.Bilawal, "x", [], "bad" as unknown as number[]), InvalidInputError);
    assert.throws(() => new MelakartaInfo(0, "x", 1, "c", melakartaSwaras(1), []), InvalidInputError);
    assert.throws(() => new MelakartaInfo(1, "", 1, "c", melakartaSwaras(1), []), InvalidInputError);
    assert.throws(() => new MelakartaInfo(1, "x", 99, "c", melakartaSwaras(1), []), InvalidInputError);
    assert.throws(() => new MelakartaInfo(1, "x", 1, "", melakartaSwaras(1), []), InvalidInputError);
    assert.throws(() => new MelakartaInfo(1, "x", 1, "c", "bad" as unknown as MelakartaSwaras, []), InvalidInputError);
    assert.throws(() => new MelakartaInfo(1, "x", 1, "c", melakartaSwaras(1), "bad" as unknown as number[]), InvalidInputError);
    assert.throws(() => new Tala("" as unknown as TalaId, "x", 1, []), InvalidInputError);
    assert.throws(() => new Tala(TalaId.Teental, "", 1, []), InvalidInputError);
    assert.equal(MusicTheoryError.overflow("x").variant, "OVERFLOW");
    assert.equal(MusicTheoryError.malformedScale("x").variant, "MALFORMED_SCALE");
    assert.equal(MusicTheoryError.capacityExceeded("x").variant, "CAPACITY_EXCEEDED");
    assert.throws(() => validateU64("x", 1.5), InvalidInputError);
    assert.throws(() => validateI64("x", 1.5), InvalidInputError);
    assert.throws(() => validateI64("x", "str"), InvalidInputError);
    assert.throws(() => validateFinite("x", Number.NaN), InvalidInputError);

    assert.throws(() => SclPitch.cents(-1), MalformedScaleError);
    assert.equal(SclPitch.cents(100).equals(null), false);
    assert.equal(SclPitch.cents(100).equals(SclPitch.ratio(new RationalRatio(2, 1))), false);
    assert.equal(SclPitch.cents(100).equals(SclPitch.cents(200)), false);
    assert.equal(SclPitch.cents(100).equals(SclPitch.cents(100)), true);
    assert.throws(() => new ScalaScale(123 as unknown as string, []), InvalidInputError);
    assert.throws(() => new ScalaScale("Desc", "bad" as unknown as SclPitch[]), InvalidInputError);
    assert.throws(
      () => new ScalaScale("TooMany", new Array<SclPitch>(MAX_SCL_DEGREES + 1).fill(SclPitch.cents(100))),
      CapacityExceededError,
    );

    assert.throws(() => new RationalRatio(U64_MAX, 1n).checkedMul(new RationalRatio(2n, 1n)), OverflowError);
    assert.throws(() => new RationalRatio(1n, U64_MAX).checkedMul(new RationalRatio(1n, 2n)), OverflowError);
    assert.ok(Number.isFinite(new RationalRatio(U64_MAX, 1n).toFrequencyHz(2000, 8)));

    assert.throws(() => MpeEvent.mpeConfiguration(1, 4), InvalidInputError);
    assert.throws(() => exportOrnamentNote(1, 60, 100, "bad" as unknown as CurvePoint[], 48), InvalidInputError);
    assert.throws(() => encodeMidiMessages("bad" as unknown as MpeEvent[]), InvalidInputError);
    const maxRpnEvents = new Array<MpeEvent>(MAX_MPE_EVENTS).fill(MpeEvent.rpnPitchBendRange(1, 48, 0));
    // First 87381+ bytes hit MAX_MPE_BYTES (1_048_576) before MAX_MPE_EVENTS (65_536 * 12 = 786_432, wait: 12 * 65536 < 1M)
    assert.equal(encodeMidiMessages(maxRpnEvents.slice(0, 10)).length, 120);

    const cappedCandidates = findTihaiCandidates(16, 64, 128, false);
    assert.equal(cappedCandidates.length, MAX_TIHAI_RESULTS);
  });

  it("Package invariants: pure capabilities, zero Node/regex/TS-private/CRLF in src, byte-valid warrant", () => {
    const pkgRoot = path.resolve(__dirname, "../..");
    const capJson = JSON.parse(
      fs.readFileSync(path.join(pkgRoot, "required_capabilities.json"), "utf-8"),
    ) as { package: string; capabilities: unknown[] };
    assert.equal(capJson.package, "typescript/indian-music-theory");
    assert.deepEqual(capJson.capabilities, []);

    const pkgJson = JSON.parse(
      fs.readFileSync(path.join(pkgRoot, "package.json"), "utf-8"),
    ) as { dependencies: Record<string, string>; exports: Record<string, unknown> };
    assert.deepEqual(pkgJson.dependencies, {});
    assert.equal(Object.prototype.hasOwnProperty.call(pkgJson.exports, "./_internal"), false);

    const srcDir = path.join(pkgRoot, "src");
    const files = fs.readdirSync(srcDir).filter((f) => f.endsWith(".ts"));
    for (const f of files) {
      const code = fs.readFileSync(path.join(srcDir, f), "utf-8");
      assert.ok(!code.includes("node:"), `${f} must not import node: modules`);
      assert.ok(!code.includes("eval("), `${f} must not use eval(`);
      assert.ok(!code.includes("Function("), `${f} must not use Function(`);
      assert.ok(!code.includes("RegExp"), `${f} must not use RegExp`);
      assert.ok(!code.includes("private "), `${f} must use #private, not TS private`);
      assert.ok(!code.includes("protected "), `${f} must not use TS protected`);
      assert.ok(!code.includes("\r\n"), `${f} must use LF line endings`);
    }

    const warrantPath = path.join(pkgRoot, "indian-music-theory.warrant");
    const warrantSource = fs.readFileSync(warrantPath, "utf-8");
    assert.ok(warrantSource.includes("warrant indian_music_theory v1"));
    assert.ok(
      warrantSource.includes(
        "error MusicTheoryError = INVALID_INPUT | OVERFLOW | MALFORMED_SCALE | CAPACITY_EXCEEDED",
      ),
    );
    for (const opName of [
      "op shruti_ratio(",
      "op melakarta_swaras(",
      "op tihai_solve(",
      "op mpe_pitch_bend_14bit(",
    ]) {
      assert.ok(warrantSource.includes(opName), `missing ${opName} in warrant`);
    }

    // Verify all 17 warrant `example` assertions against the TS implementation
    assert.ok(shrutiRatio(0).equals(new RationalRatio(1, 1)));
    assert.ok(shrutiRatio(7).equals(new RationalRatio(5, 4)));
    assert.ok(shrutiRatio(13).equals(new RationalRatio(3, 2)));
    assert.ok(shrutiRatio(21).equals(new RationalRatio(243, 128)));
    assert.throws(() => shrutiRatio(22), InvalidInputError);

    assert.ok(melakartaSwaras(1).equals(new MelakartaSwaras(1, 1, 1, 1, 1)));
    assert.ok(melakartaSwaras(15).equals(new MelakartaSwaras(1, 3, 1, 1, 3)));
    assert.ok(melakartaSwaras(29).equals(new MelakartaSwaras(2, 3, 1, 2, 3)));
    assert.ok(melakartaSwaras(65).equals(new MelakartaSwaras(2, 3, 2, 2, 3)));
    assert.ok(melakartaSwaras(72).equals(new MelakartaSwaras(3, 3, 2, 3, 3)));
    assert.throws(() => melakartaSwaras(0), InvalidInputError);
    assert.throws(() => melakartaSwaras(73), InvalidInputError);

    assert.ok(tihaiSolve(16, 5, 1).equals(new TihaiPlan(17, 2, 15)));
    assert.ok(tihaiSolve(16, 4, 2).equals(new TihaiPlan(16, 1, 0)));
    assert.throws(() => tihaiSolve(0, 4, 0), InvalidInputError);
    assert.throws(() => tihaiSolve(16, 0, 1), InvalidInputError);

    assert.ok(mpePitchBend14bitRecord(0, 48).equals(new PitchBend14(8192)));
    assert.ok(mpePitchBend14bitRecord(4800, 48).equals(new PitchBend14(16383)));
    assert.ok(mpePitchBend14bitRecord(-4800, 48).equals(new PitchBend14(0)));
    assert.throws(() => mpePitchBend14bitRecord(0, 0), InvalidInputError);
    assert.throws(() => mpePitchBend14bitRecord(4801, 48), InvalidInputError);

    // Verify byte identity against Rust crate warrant
    const rustWarrantPath = path.resolve(
      pkgRoot,
      "../../rust/indian-music-theory/indian-music-theory.warrant",
    );
    const rustBytes = fs.readFileSync(rustWarrantPath);
    const tsBytes = fs.readFileSync(warrantPath);
    assert.ok(tsBytes.equals(rustBytes), "warrant must be byte-identical to Rust crate");
  });
});
