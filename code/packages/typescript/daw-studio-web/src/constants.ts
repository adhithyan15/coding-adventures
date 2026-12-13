/**
 * Hard security and DSP bounds for `@coding-adventures/daw-studio-web` (`DAW07`).
 *
 * Every capacity cap, sample-rate bound, JSON depth/token budget, and FTZ
 * threshold matches `code/specs/DAW07-studio-session-and-host.md` and
 * `daw-studio-web.warrant` to prevent CWE-20, CWE-190, CWE-369, CWE-400,
 * CWE-674, CWE-835, and CWE-1321 failure modes.
 */

/** Maximum number of tracks in a `StudioProject` or `StudioSession` (CWE-400). */
export const MAX_TRACKS = 64;

/** Maximum number of clips across all tracks in a project (CWE-400). */
export const MAX_CLIPS = 4096;

/** Maximum number of note events inside a single clip (CWE-400). */
export const MAX_NOTES_PER_CLIP = 4096;

/** Maximum stereo frames accepted in a single `renderBlock` call (CWE-400). */
export const MAX_BLOCK_FRAMES = 65536;

/** Internal DSP chunk size respecting sibling `MAX_BLOCK_SAMPLES = 4096`. */
export const SUB_BLOCK_FRAMES = 4096;

/** Maximum offline WAV bounce duration in seconds (CWE-400). */
export const MAX_BOUNCE_SECONDS = 600;

/** Maximum serialized JSON project byte length (`4 MiB`, CWE-400). */
export const MAX_PROJECT_BYTES = 4 * 1024 * 1024;

/** Maximum iterative JSON nesting depth (CWE-674). */
export const MAX_JSON_DEPTH = 32;

/** Maximum JSON lexical tokens per document (CWE-400 / CWE-835). */
export const MAX_JSON_TOKENS = 262144;

/** Maximum UTF-8 byte length for identifiers and track/clip labels (CWE-20 / CWE-400). */
export const MAX_ID_LEN = 128;

/** Maximum UTF-8 byte length for a percussion *Bol* pattern string. */
export const MAX_BOL_STRING_BYTES = 1024;

/** Minimum supported audio sample rate in Hertz (CWE-20 / CWE-369). */
export const MIN_SAMPLE_RATE_HZ = 8000.0;

/** Maximum supported audio sample rate in Hertz (CWE-20 / CWE-400). */
export const MAX_SAMPLE_RATE_HZ = 384000.0;

/** Maximum WAV bounce sample rate in Hertz (`pcm-audio` limit). */
export const MAX_WAV_SAMPLE_RATE_HZ = 192000.0;

/** Maximum mono 16-bit samples in an offline WAV bounce (`pcm-audio` limit). */
export const MAX_WAV_TOTAL_SAMPLES = 16777216;

/** Flush-to-zero threshold for canonicalizing subnormals and `-0.0` to `+0.0` (CWE-20). */
export const SUBNORMAL_THRESHOLD = 1.0e-30;

/** Minimum supported transport tempo in BPM. */
export const MIN_TEMPO_BPM = 20.0;

/** Maximum supported transport tempo in BPM. */
export const MAX_TEMPO_BPM = 400.0;

/** Minimum supported pulses per quarter note (PPQN). */
export const MIN_PPQN = 24;

/** Maximum supported pulses per quarter note (PPQN). */
export const MAX_PPQN = 9600;

/** Minimum track fader gain in dBFS. */
export const MIN_GAIN_DB = -60.0;

/** Maximum track fader gain in dBFS. */
export const MAX_GAIN_DB = 12.0;

/** Maximum absolute MPE pitch bend in cents (`+/- 48` semitones, matching `DAW07`). */
export const MAX_PITCH_BEND_CENTS = 4800.0;

/** Maximum supported tick coordinate (`Number.MAX_SAFE_INTEGER`). */
export const MAX_TICK = Number.MAX_SAFE_INTEGER;

/** Prototype-pollution keys forbidden in JSON objects and identifiers (CWE-1321). */
export const BANNED_KEYS: ReadonlySet<string> = new Set([
  "__proto__",
  "constructor",
  "prototype",
]);
