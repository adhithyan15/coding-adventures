/**
 * # MIDI 1.0, MPE, Standard MIDI File (SMF), and Exact Tempo-Map Core (DAW03)
 *
 * `@coding-adventures/midi-core` provides pure, deterministic, zero-dependency
 * TypeScript primitives for parsing, validating, transforming, and encoding
 * Standard MIDI Files (SMF Type 0 / 1 / 2), MIDI 1.0 Channel Voice / SysEx /
 * Meta messages, MPE (MIDI Polyphonic Expression) zones and per-note continuous
 * trajectories (such as Indian *meend* and *gamaka*), and exact `BigInt`
 * (`u64` / `u128`) tempo-map timing conversions.
 *
 * ## Security & Assurance Guarantees (DAW03 / VER15 / Zero-CVE)
 *
 * - **Pure Computation**: Zero runtime dependencies (`dependencies: {}`), zero
 *   Node APIs in `src/`, zero regular expressions (CWE-1333), zero recursion (CWE-674).
 * - **CWE-400 (Allocation Bombs)**: Upfront caps on total SMF size (`MAX_MIDI_BYTES`),
 *   track count (`MAX_TRACKS`), total events (`MAX_EVENTS`), SysEx payload
 *   (`MAX_SYSEX_BYTES`), Meta payload (`MAX_META_BYTES`), and tempo changes
 *   (`MAX_TEMPO_CHANGES`), checked before slicing/copying.
 * - **CWE-835 (Infinite Loops)**: Iterative-only parsing with strict monotonic
 *   cursor advancement and bounded 4-byte VLQ decoding (`MAX_VLQ_BYTES = 4`).
 * - **CWE-190 / CWE-369 (Overflow / Divide-by-Zero)**: Exact `BigInt` (`u64`/`u128`)
 *   checked integer arithmetic across tick accumulation and tempo-map conversions.
 * - **CWE-20 / CWE-125 / CWE-1321**: Trusted `%TypedArray%` intrinsic checks,
 *   defensive `Uint8Array` copying, strict running-status clearing on SysEx/Meta,
 *   finite float checks before subnormal FTZ (`1e-30`), and prototype-pollution safety.
 */

export {
  ArithmeticOverflowError,
  DEFAULT_MPE_BEND_RANGE_SEMITONES,
  DEFAULT_TEMPO_US_PER_QUARTER,
  FTZ_THRESHOLD,
  InvalidDataByteError,
  InvalidHeaderError,
  InvalidParameterError,
  InvalidStatusByteError,
  InvalidTrackHeaderError,
  LimitExceededError,
  MAX_EVENTS,
  MAX_META_BYTES,
  MAX_MIDI_BYTES,
  MAX_MPE_BEND_RANGE_SEMITONES,
  MAX_PPQN,
  MAX_SAMPLE_RATE_HZ,
  MAX_SYSEX_BYTES,
  MAX_TEMPO_CHANGES,
  MAX_TEMPO_US_PER_QUARTER,
  MAX_TRACKS,
  MAX_VLQ_BYTES,
  MAX_VLQ_VALUE,
  MIN_PPQN,
  MIN_SAMPLE_RATE_HZ,
  MIN_TEMPO_US_PER_QUARTER,
  MidiError,
  type MidiErrorCode,
  MissingStatusByteError,
  PITCH_BEND_CENTER,
  PITCH_BEND_MAX,
  TrackLengthMismatchError,
  U128_MAX,
  U64_MAX,
  UnexpectedEofError,
  VlqOverflowError,
  VlqTooLongError,
  copyBoundedUint8Array,
  flushSubnormal,
  inspectUint8Array,
  requireFiniteFloat,
  requireSafeIntInRange,
  requireU64BigInt,
  safeFormatValue,
  safeText,
} from "./error.js";

export {
  type VlqDecoded,
  decodeVlq,
  decodeVlqChecked,
  encodeVlq,
  encodeVlqInto,
} from "./vlq.js";

export {
  ChannelMessage,
  MetaEvent,
  MidiEvent,
  MidiEventKind,
  SysExKind,
  validateChannel,
  validateData7,
  validatePitchBend14,
} from "./midi.js";

export {
  type Millicents,
  MpeConfiguration,
  type MpeMemberState,
  MpeProcessor,
  MpeZoneConfig,
  MpeZoneKind,
  encodeMeendGlide,
  mpeNoteFrequencyHz,
  mpePitchBendCentsX1000,
  mpePitchBendMillicents,
  mpePitchBendSemitones,
  semitonesToPitchBend14,
  validateBendRange,
} from "./mpe.js";

export {
  MidiFile,
  MidiTrack,
  SmfFormat,
  SmpteFps,
  TimeDivision,
  encodeSmf,
  parseSmf,
  smfFormatFromU16,
  validateMidiFile,
} from "./smf.js";

export {
  type MicrosCount,
  type SampleCount,
  type TempoChange,
  type TempoChangeInput,
  TempoMap,
  bpmToUsPerQuarter,
  microsToTicksChecked,
  samplesToTicksChecked,
  ticksToMicrosChecked,
  ticksToMicrosCount,
  ticksToSampleCount,
  ticksToSamplesChecked,
  validatePpqn,
  validateSampleRate,
  validateTempoUs,
} from "./tempo.js";
