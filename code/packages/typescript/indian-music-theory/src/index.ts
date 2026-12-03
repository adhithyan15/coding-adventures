/**
 * `@coding-adventures/indian-music-theory` (`IND01`)
 *
 * Pure, deterministic, zero-dependency Indian classical music theory and
 * microtonal synthesis control in TypeScript:
 * - 22-Shruti exact-rational (`bigint`) tuning & checked arithmetic
 * - Bounded, zero-regex Scala (`.scl`) parser & exporter
 * - 10 Hindustani *Thaats*, 72 Carnatic *Melakartas*, and 17 canonical *Ragas*
 * - 12 canonical *Talas* & deterministic *Tihai* solver
 * - Continuous *Meend*, *Gamaka*, *Andolan*, and *Kan-Swar* ornament curves
 * - Self-contained MIDI 1.0 / MPE `Uint8Array` byte-stream exporter
 */

export {
  CapacityExceededError,
  I64_MAX,
  I64_MIN,
  InvalidInputError,
  MAX_ERROR_MESSAGE_BYTES,
  MalformedScaleError,
  MusicTheoryError,
  MusicTheoryErrorVariant,
  OverflowError,
  U128_MAX,
  U64_MAX,
  boundErrorMessage,
  isFloat64Array,
  isUint8Array,
  readOwn,
  safeFormatValue,
  safeText,
  truncateUtf8Bytes,
  utf8ByteLength,
  validateBoolean,
  validateFinite,
  validateI64,
  validatePlainObject,
  validateRange,
  validateSafeIntRange,
  validateU128,
  validateU64,
} from "./error.js";

export {
  DEFAULT_SA_HZ,
  MAX_OCTAVE_SHIFT,
  MAX_SA_HZ,
  MIN_OCTAVE_SHIFT,
  MIN_SA_HZ,
  RationalRatio,
  SHRUTI_COUNT,
  SHRUTI_TABLE,
  ShrutiInfo,
  assertRationalRatio,
  gcdU128,
  gcdU64,
  shrutiFrequencyHz,
  shrutiInfo,
  shrutiRatio,
  validateSaHz,
} from "./shruti.js";

export {
  MAX_SCL_BYTES,
  MAX_SCL_CENTS,
  MAX_SCL_DEGREES,
  MAX_SCL_DESCRIPTION_BYTES,
  ScalaScale,
  SclPitch,
  SclPitchKind,
  export22ShrutiScl,
  parseScl,
} from "./scl.js";

export {
  CANONICAL_RAGAS,
  CHAKRA_COUNT,
  CHAKRA_NAMES,
  MELAKARTA_COUNT,
  MELAKARTA_NAMES,
  MelakartaInfo,
  MelakartaSwaras,
  Raga,
  RagaId,
  Swara,
  SwaraStep,
  THAAT_COUNT,
  THAAT_TABLE,
  Thaat,
  ThaatInfo,
  Tradition,
  findRagaByName,
  getRaga,
  melakartaInfo,
  melakartaSwaras,
  swaraDefaultShrutiIndex,
  swaraSymbol,
  thaatInfo,
} from "./raga.js";

export {
  AngaKind,
  AngaKindType,
  BeatMarker,
  BeatMarkerKind,
  CANONICAL_TALAS,
  Layakari,
  Laya,
  MAX_TALA_BEATS,
  MAX_TIHAI_BEATS,
  MAX_TIHAI_RESULTS,
  Tala,
  TalaDivision,
  TalaId,
  TihaiPlan,
  findTihaiCandidates,
  getTala,
  layaDefaultBpm,
  layakariRatio,
  tihaiSolve,
  type TihaiCandidate,
} from "./tala.js";

export {
  CurvePoint,
  MAX_CURVE_POINTS,
  MAX_MODULATION_RATE_HZ,
  MAX_ORNAMENT_CENTS,
  MAX_ORNAMENT_DURATION_SECONDS,
  MeendKind,
  curvePitchCentsToFloat64,
  generateAndolanCurve,
  generateGamakaCurve,
  generateKanSwarCurve,
  generateMeendCurve,
} from "./ornament.js";

export {
  DEFAULT_MPE_BEND_RANGE_SEMITONES,
  MAX_MPE_BEND_RANGE_SEMITONES,
  MAX_MPE_BYTES,
  MAX_MPE_EVENTS,
  MIDI_PITCH_BEND_CENTER,
  MIDI_PITCH_BEND_MAX,
  MpeEvent,
  MpeEventKind,
  PitchBend14,
  configureLowerZone,
  encodeMidiMessages,
  exportOrnamentNote,
  mpePitchBend14bit,
  mpePitchBend14bitF64,
  mpePitchBend14bitRecord,
} from "./mpe.js";
