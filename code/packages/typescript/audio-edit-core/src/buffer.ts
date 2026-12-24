/**
 * Immutable backing audio buffer pool (`BufferId` and `AudioSource`) (`AUD01`).
 *
 * Backing audio buffers are write-once immutable assets stored in an
 * `AudioDocument`. Editing operations manipulate lightweight piece-table
 * descriptors rather than copying or mutating backing sample arrays.
 *
 * Both construction and public channel access perform defensive `Float64Array`
 * copies so external mutations can never alias or corrupt a registered buffer.
 */

import { copyDenseArray, registerSourceChannels } from "./_internal.js";
import {
  InvalidParameterError,
  LimitExceededError,
  MAX_CHANNELS,
  MAX_SAMPLE_AMPLITUDE,
  MAX_TOTAL_FRAMES,
  OutOfBoundsError,
  U32_MAX,
  safeFormatValue,
  validateChannelCount,
  validateFiniteRange,
  validateFloat64Channel,
  validateNonNegSafeInt,
  validateSampleRate,
} from "./error.js";

/**
 * Opaque handle identifying an immutable `AudioSource` inside an `AudioDocument`.
 */
export class BufferId {
  readonly #raw: number;

  constructor(raw: number) {
    if (typeof raw !== "number" || !Number.isSafeInteger(raw) || raw < 0 || raw > U32_MAX) {
      throw new InvalidParameterError(
        "buffer_id",
        `must be a u32 safe integer in [0, ${U32_MAX}], got ${safeFormatValue(raw)}`,
      );
    }
    this.#raw = raw === 0 ? 0 : raw;
    Object.freeze(this);
  }

  /** Return the raw unsigned 32-bit identifier. */
  asU32(): number {
    return this.#raw;
  }

  /** Raw unsigned 32-bit identifier. */
  get raw(): number {
    return this.#raw;
  }

  /** Structural equality comparison with another `BufferId`. */
  equals(other: unknown): boolean {
    return other instanceof BufferId && this.#raw === other.#raw;
  }

  toString(): string {
    return `BufferId(${this.#raw})`;
  }
}

/**
 * Validated, immutable multi-channel `Float64Array` audio buffer.
 *
 * Enforces:
 * - `sampleRateHz` in `[8000, 384000]`
 * - `1 <= channelCount <= MAX_CHANNELS` (`16`)
 * - Uniform channel frame length `1 <= lenFrames <= MAX_TOTAL_FRAMES`
 * - Genuine `Float64Array` buffers with native `Symbol.toStringTag` brand check
 * - Every sample finite, `|sample| <= MAX_SAMPLE_AMPLITUDE` (`1.0e6`), and
 *   FTZ-canonicalized (`-0.0` and `|x| < 1.0e-30` flushed to `+0.0`).
 */
export class AudioSource {
  readonly #sampleRateHz: number;
  readonly #channels: readonly Float64Array[];
  readonly #lenFrames: number;

  constructor(sampleRateHz: number, channels: readonly Float64Array[]) {
    const sr = validateSampleRate(sampleRateHz);
    const rawChannels = copyDenseArray(channels, "channels", MAX_CHANNELS, "MAX_CHANNELS");
    const chCount = validateChannelCount(rawChannels.length);

    const cleanChannels: Float64Array[] = new Array(chCount);
    let expectedLen = 0;

    for (let chIdx = 0; chIdx < chCount; chIdx++) {
      const clean = validateFloat64Channel(
        rawChannels[chIdx],
        `channels[${chIdx}]`,
        MAX_TOTAL_FRAMES,
      );
      if (chIdx === 0) {
        expectedLen = clean.length;
      } else if (clean.length !== expectedLen) {
        throw new InvalidParameterError(
          "channels",
          `channel ${chIdx} length ${clean.length} does not match channel 0 length ${expectedLen}`,
        );
      }
      cleanChannels[chIdx] = clean;
    }

    this.#sampleRateHz = sr;
    this.#channels = Object.freeze(cleanChannels);
    this.#lenFrames = expectedLen;
    registerSourceChannels(this, this.#channels);
    Object.freeze(this);
  }

  /**
   * Convenience constructor converting plain `number[][]` channels into
   * validated `Float64Array[]` backing buffers with identical bounds checking.
   */
  static fromArrays(
    sampleRateHz: number,
    channels: readonly (readonly number[])[],
  ): AudioSource {
    const sr = validateSampleRate(sampleRateHz);
    const rawChannels = copyDenseArray(channels, "channels", MAX_CHANNELS, "MAX_CHANNELS");
    const chCount = validateChannelCount(rawChannels.length);
    const f64Channels: Float64Array[] = new Array(chCount);
    let expectedLen = 0;

    for (let chIdx = 0; chIdx < chCount; chIdx++) {
      const rawSamples = copyDenseArray(
        rawChannels[chIdx],
        `channels[${chIdx}]`,
        MAX_TOTAL_FRAMES,
        "MAX_TOTAL_FRAMES",
      );
      if (rawSamples.length === 0) {
        throw new InvalidParameterError(
          "channels",
          "audio source must contain at least 1 frame",
        );
      }
      if (rawSamples.length > MAX_TOTAL_FRAMES) {
        throw new LimitExceededError(
          "MAX_TOTAL_FRAMES",
          rawSamples.length,
          MAX_TOTAL_FRAMES,
        );
      }
      if (chIdx === 0) {
        expectedLen = rawSamples.length;
      } else if (rawSamples.length !== expectedLen) {
        throw new InvalidParameterError(
          "channels",
          `channel ${chIdx} length ${rawSamples.length} does not match channel 0 length ${expectedLen}`,
        );
      }
      const f64 = new Float64Array(rawSamples.length);
      for (let i = 0; i < rawSamples.length; i++) {
        f64[i] = validateFiniteRange(
          "sample",
          rawSamples[i],
          -MAX_SAMPLE_AMPLITUDE,
          MAX_SAMPLE_AMPLITUDE,
        );
      }
      f64Channels[chIdx] = f64;
    }

    return new AudioSource(sr, f64Channels);
  }

  /** Return the audio sample rate in Hertz. */
  sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Return the number of channels (`1..=MAX_CHANNELS`). */
  channelCount(): number {
    return this.#channels.length;
  }

  /** Return the uniform frame count across every channel. */
  lenFrames(): number {
    return this.#lenFrames;
  }

  /** Return defensive copies of all per-channel `Float64Array` buffers. */
  channels(): Float64Array[] {
    const out: Float64Array[] = new Array(this.#channels.length);
    for (let i = 0; i < this.#channels.length; i++) {
      out[i] = this.#channels[i].slice();
    }
    return out;
  }

  /** Return a defensive copy of one channel's `Float64Array` buffer. */
  channel(index: number): Float64Array {
    if (
      typeof index !== "number" ||
      !Number.isSafeInteger(index) ||
      index < 0 ||
      index >= this.#channels.length
    ) {
      throw new OutOfBoundsError("source channel index");
    }
    return this.#channels[index].slice();
  }

  /** Read one sample at `(channel, frame)` with strict bounds checking. */
  sampleAt(channel: number, frame: number): number {
    if (
      typeof channel !== "number" ||
      !Number.isSafeInteger(channel) ||
      channel < 0 ||
      channel >= this.#channels.length
    ) {
      throw new OutOfBoundsError("source channel index");
    }
    const idx = validateNonNegSafeInt("frame", frame);
    if (idx >= this.#lenFrames) {
      throw new OutOfBoundsError("source frame index");
    }
    return this.#channels[channel][idx];
  }

  /** Structural equality comparison with another `AudioSource`. */
  equals(other: unknown): boolean {
    if (!(other instanceof AudioSource)) {
      return false;
    }
    if (
      this.#sampleRateHz !== other.#sampleRateHz ||
      this.#channels.length !== other.#channels.length ||
      this.#lenFrames !== other.#lenFrames
    ) {
      return false;
    }
    for (let ch = 0; ch < this.#channels.length; ch++) {
      const a = this.#channels[ch];
      const b = other.#channels[ch];
      for (let i = 0; i < this.#lenFrames; i++) {
        if (!Object.is(a[i], b[i])) {
          return false;
        }
      }
    }
    return true;
  }

  toString(): string {
    return `AudioSource(sampleRateHz=${this.#sampleRateHz}, channels=${this.#channels.length}, lenFrames=${this.#lenFrames})`;
  }
}
