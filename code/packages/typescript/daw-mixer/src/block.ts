/**
 * Multichannel planar `AudioBlock` with checked sizing, anti-aliasing guards,
 * and atomic interleaved conversions (`DAW02`).
 *
 * Layout is **planar channel-major** (`Float64Array[]`, one `Float64Array` of
 * length `frames` per channel):
 *
 * ```text
 *   channel 0: Float64Array [ f_0, f_1, ..., f_{N-1} ]
 *   channel 1: Float64Array [ f_0, f_1, ..., f_{N-1} ]
 *   ...
 *   channel C-1: Float64Array [ f_0, f_1, ..., f_{N-1} ]
 * ```
 *
 * Storing each channel in its own non-aliased `Float64Array` avoids shared-buffer
 * aliasing hazards while bounding total sample count via `checkedSampleCount`
 * (**CWE-190 / CWE-400**).
 */

import {
  assertBlocksDisjoint,
  hasAudioBlockChannels,
  registerAudioBlockChannels,
  typedArraysAlias,
} from "./_internal.js";
import {
  checkedSampleCount,
  DimensionMismatchError,
  f64ToF32Audio,
  f64ToF32Finite,
  f64ToI16Pcm,
  flushDenormalUnchecked,
  InvalidInputError,
  NonFiniteInputError,
  NonFiniteOutputError,
  OutOfRangeError,
  safeFormatValue,
  safeText,
  validateFinite,
  validateRawFinite,
  validateSafeNonNegInt,
  validateSampleRate,
} from "./error.js";

const typedArrayTagGetter = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Float64Array.prototype),
  Symbol.toStringTag
)?.get;

function isGenuineTypedArray(
  buf: unknown,
  ctor: abstract new (...args: never[]) => ArrayBufferView,
  expectedTag: string
): boolean {
  if (!(ArrayBuffer.isView(buf) && buf instanceof ctor)) {
    return false;
  }
  return typedArrayTagGetter === undefined || typedArrayTagGetter.call(buf) === expectedTag;
}

/** Validate that `buf` is a genuine `Float64Array` (rejecting spoofed prototypes, `DataView`, other typed arrays, plain arrays, `null`). */
export function assertFloat64Array(buf: unknown, name: string): asserts buf is Float64Array {
  if (!isGenuineTypedArray(buf, Float64Array, "Float64Array")) {
    throw new InvalidInputError(
      `${safeText(name)} must be a Float64Array; got ${safeFormatValue(buf)}`
    );
  }
}

/** Validate that `buf` is a genuine `Float32Array`. */
function assertFloat32Array(buf: unknown, name: string): asserts buf is Float32Array {
  if (!isGenuineTypedArray(buf, Float32Array, "Float32Array")) {
    throw new InvalidInputError(
      `${safeText(name)} must be a Float32Array; got ${safeFormatValue(buf)}`
    );
  }
}

/** Validate that `buf` is a genuine `Int16Array`. */
function assertInt16Array(buf: unknown, name: string): asserts buf is Int16Array {
  if (!isGenuineTypedArray(buf, Int16Array, "Int16Array")) {
    throw new InvalidInputError(
      `${safeText(name)} must be an Int16Array; got ${safeFormatValue(buf)}`
    );
  }
}

/** Validate that `block` is a genuine `AudioBlock` instance. */
export function assertAudioBlock(block: unknown, name: string): asserts block is AudioBlock {
  if (!(block instanceof AudioBlock) || !hasAudioBlockChannels(block)) {
    throw new InvalidInputError(
      `${safeText(name)} must be an AudioBlock; got ${safeFormatValue(block)}`
    );
  }
}

/** Bounded multichannel planar `Float64Array[]` audio block (`1..=MAX_CHANNELS`, `1..=MAX_BLOCK_FRAMES`). */
export class AudioBlock {
  readonly #channels: number;
  readonly #frames: number;
  readonly #sampleRateHz: number;
  readonly #channelData: Float64Array[];

  /** Allocate a zero-initialized `AudioBlock` after validating bounds (CWE-190 / CWE-369 / CWE-400). */
  constructor(channels: number, frames: number, sampleRateHz: number) {
    checkedSampleCount(channels, frames);
    const sr = validateSampleRate(sampleRateHz);

    const buffers: Float64Array[] = new Array<Float64Array>(channels);
    for (let ch = 0; ch < channels; ch++) {
      buffers[ch] = new Float64Array(frames);
    }

    this.#channels = channels;
    this.#frames = frames;
    this.#sampleRateHz = sr;
    this.#channelData = buffers;
    registerAudioBlockChannels(this, buffers);
  }

  /**
   * Construct an `AudioBlock` from planar `Float64Array` channel buffers.
   *
   * Enforces:
   * - `channelData` is a non-empty array (`1..=MAX_CHANNELS`).
   * - Every element is a distinct non-aliased `Float64Array` of identical non-zero
   *   length `<= MAX_BLOCK_FRAMES` (`ch[i] !== ch[j]` and non-overlapping `ArrayBuffer` slices).
   * - Every sample is finite (`!NaN`, `!±Inf`); subnormals and `-0.0` are flushed to `+0.0`.
   * - Defensive copy so external mutations cannot corrupt internal state.
   */
  static fromChannels(sampleRateHz: number, channelData: readonly Float64Array[]): AudioBlock {
    if (!Array.isArray(channelData)) {
      throw new InvalidInputError(
        `channelData must be an array of Float64Array; got ${safeFormatValue(channelData)}`
      );
    }
    const channels = channelData.length;
    if (channels === 0) {
      checkedSampleCount(0, 1);
    }
    assertFloat64Array(channelData[0], "channelData[0]");
    const frames = channelData[0].length;
    checkedSampleCount(channels, frames);
    const sr = validateSampleRate(sampleRateHz);

    for (let chIdx = 0; chIdx < channels; chIdx++) {
      const ch = channelData[chIdx];
      assertFloat64Array(ch, `channelData[${chIdx}]`);
      if (ch.length !== frames) {
        throw new DimensionMismatchError(
          `${frames} frames in channel ${chIdx}`,
          `${ch.length} frames`
        );
      }
      for (let prev = 0; prev < chIdx; prev++) {
        if (typedArraysAlias(ch, channelData[prev])) {
          throw new InvalidInputError(
            `aliased channel buffers at indices ${prev} and ${chIdx} are not permitted`
          );
        }
      }
      for (let f = 0; f < frames; f++) {
        validateRawFinite("sample", ch[f]);
      }
    }

    const block = new AudioBlock(channels, frames, sr);
    for (let chIdx = 0; chIdx < channels; chIdx++) {
      const src = channelData[chIdx];
      const dst = block.#channelData[chIdx];
      for (let f = 0; f < frames; f++) {
        dst[f] = flushDenormalUnchecked(src[f]);
      }
    }
    return block;
  }

  /** Construct an `AudioBlock` from interleaved `Float64Array` samples (`frame * channels + ch`). */
  static fromInterleavedF64(
    channels: number,
    frames: number,
    sampleRateHz: number,
    interleaved: Float64Array
  ): AudioBlock {
    const total = checkedSampleCount(channels, frames);
    const sr = validateSampleRate(sampleRateHz);
    assertFloat64Array(interleaved, "interleaved");
    if (interleaved.length !== total) {
      throw new DimensionMismatchError(
        `${total} interleaved samples`,
        `${interleaved.length} samples`
      );
    }
    for (let i = 0; i < total; i++) {
      validateRawFinite("sample", interleaved[i]);
    }

    const block = new AudioBlock(channels, frames, sr);
    for (let f = 0; f < frames; f++) {
      const base = f * channels;
      for (let ch = 0; ch < channels; ch++) {
        block.#channelData[ch][f] = flushDenormalUnchecked(interleaved[base + ch]);
      }
    }
    return block;
  }

  /** Construct an `AudioBlock` from interleaved `Float32Array` samples (`frame * channels + ch`). */
  static fromInterleavedF32(
    channels: number,
    frames: number,
    sampleRateHz: number,
    interleaved: Float32Array
  ): AudioBlock {
    const total = checkedSampleCount(channels, frames);
    const sr = validateSampleRate(sampleRateHz);
    assertFloat32Array(interleaved, "interleaved");
    if (interleaved.length !== total) {
      throw new DimensionMismatchError(
        `${total} interleaved samples`,
        `${interleaved.length} samples`
      );
    }
    for (let i = 0; i < total; i++) {
      validateRawFinite("sample", interleaved[i]);
    }

    const block = new AudioBlock(channels, frames, sr);
    for (let f = 0; f < frames; f++) {
      const base = f * channels;
      for (let ch = 0; ch < channels; ch++) {
        block.#channelData[ch][f] = flushDenormalUnchecked(interleaved[base + ch]);
      }
    }
    return block;
  }

  /** Number of channels (`1..=MAX_CHANNELS`). */
  get channels(): number {
    return this.#channels;
  }

  /** Number of frames per channel (`1..=MAX_BLOCK_FRAMES`). */
  get frames(): number {
    return this.#frames;
  }

  /** Sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Total sample count (`channels * frames`). */
  get sampleCount(): number {
    return this.#channels * this.#frames;
  }

  /** Return a fresh channel-major `Float64Array` snapshot of all samples. */
  samples(): Float64Array {
    const out = new Float64Array(this.sampleCount);
    for (let ch = 0; ch < this.#channels; ch++) {
      out.set(this.#channelData[ch], ch * this.#frames);
    }
    return out;
  }

  /** Return a fresh planar `Float64Array[]` deep copy of all channels. */
  toChannels(): Float64Array[] {
    const out: Float64Array[] = new Array<Float64Array>(this.#channels);
    for (let ch = 0; ch < this.#channels; ch++) {
      out[ch] = new Float64Array(this.#channelData[ch]);
    }
    return out;
  }

  /** Deep-clone this `AudioBlock`. */
  clone(): AudioBlock {
    const copy = new AudioBlock(this.#channels, this.#frames, this.#sampleRateHz);
    for (let ch = 0; ch < this.#channels; ch++) {
      copy.#channelData[ch].set(this.#channelData[ch]);
    }
    return copy;
  }

  /** Structural equality check across geometry and all channel samples. */
  equals(other: unknown): boolean {
    if (!(other instanceof AudioBlock) || !hasAudioBlockChannels(other)) return false;
    if (
      this.#channels !== other.#channels ||
      this.#frames !== other.#frames ||
      this.#sampleRateHz !== other.#sampleRateHz
    ) {
      return false;
    }
    for (let ch = 0; ch < this.#channels; ch++) {
      const a = this.#channelData[ch];
      const b = other.#channelData[ch];
      for (let f = 0; f < this.#frames; f++) {
        if (!Object.is(a[f], b[f])) {
          return false;
        }
      }
    }
    return true;
  }

  /** Zero all samples across all channels to `+0.0`. */
  clear(): void {
    for (let ch = 0; ch < this.#channels; ch++) {
      this.#channelData[ch].fill(0.0);
    }
  }

  /** Flush all subnormals and `-0.0` in-place to `+0.0`, failing if any sample is non-finite. */
  sanitize(): void {
    for (let ch = 0; ch < this.#channels; ch++) {
      const buf = this.#channelData[ch];
      for (let f = 0; f < this.#frames; f++) {
        if (!Number.isFinite(buf[f])) {
          throw new NonFiniteOutputError();
        }
      }
    }
    for (let ch = 0; ch < this.#channels; ch++) {
      const buf = this.#channelData[ch];
      for (let f = 0; f < this.#frames; f++) {
        buf[f] = flushDenormalUnchecked(buf[f]);
      }
    }
  }

  /** Return a defensive `Float64Array` copy for channel `ch`. */
  channel(ch: number): Float64Array {
    const idx = validateSafeNonNegInt("channel", ch);
    if (idx >= this.#channels) {
      throw new OutOfRangeError("channel", `channel ${idx} >= ${this.#channels}`);
    }
    return new Float64Array(this.#channelData[idx]);
  }

  /** Return the underlying mutable `Float64Array` for channel `ch`. */
  channelMut(ch: number): Float64Array {
    const idx = validateSafeNonNegInt("channel", ch);
    if (idx >= this.#channels) {
      throw new OutOfRangeError("channel", `channel ${idx} >= ${this.#channels}`);
    }
    return this.#channelData[idx];
  }

  /** Verify matching geometry `(channels, frames, sampleRateHz)` with `other`. */
  checkCompatible(other: AudioBlock): void {
    assertAudioBlock(other, "other");
    if (this.#channels !== other.#channels || this.#frames !== other.#frames) {
      throw new DimensionMismatchError(
        `${this.#channels}ch x ${this.#frames}fr`,
        `${other.#channels}ch x ${other.#frames}fr`
      );
    }
    if (Math.abs(this.#sampleRateHz - other.#sampleRateHz) > Number.EPSILON) {
      throw new DimensionMismatchError(
        `${this.#sampleRateHz} Hz`,
        `${other.#sampleRateHz} Hz`
      );
    }
  }

  /** Atomically copy `src` into `this` (validates aliasing, geometry, and all samples first). */
  copyFrom(src: AudioBlock): void {
    assertAudioBlock(src, "src");
    assertBlocksDisjoint(this, src);
    this.checkCompatible(src);

    for (let ch = 0; ch < this.#channels; ch++) {
      const sBuf = src.#channelData[ch];
      for (let f = 0; f < this.#frames; f++) {
        validateRawFinite("sample", sBuf[f]);
      }
    }

    for (let ch = 0; ch < this.#channels; ch++) {
      const sBuf = src.#channelData[ch];
      const dBuf = this.#channelData[ch];
      for (let f = 0; f < this.#frames; f++) {
        dBuf[f] = flushDenormalUnchecked(sBuf[f]);
      }
    }
  }

  /**
   * Atomically accumulate `src * gain` into `this`.
   *
   * Validates aliasing, geometry, `gain`, every sample in `src` and `this`,
   * and every resulting sum before mutating `this` so errors never leave
   * partial sums in `this`.
   */
  accumulateFrom(src: AudioBlock, gain: number): void {
    assertAudioBlock(src, "src");
    assertBlocksDisjoint(this, src);
    this.checkCompatible(src);
    const g = validateFinite("gain", gain);

    for (let ch = 0; ch < this.#channels; ch++) {
      const dBuf = this.#channelData[ch];
      const sBuf = src.#channelData[ch];
      for (let f = 0; f < this.#frames; f++) {
        const dstS = dBuf[f];
        const srcS = sBuf[f];
        if (!Number.isFinite(dstS) || !Number.isFinite(srcS)) {
          throw new NonFiniteInputError("sample");
        }
        const sum = dstS + srcS * g;
        if (!Number.isFinite(sum)) {
          throw new NonFiniteOutputError();
        }
      }
    }

    for (let ch = 0; ch < this.#channels; ch++) {
      const dBuf = this.#channelData[ch];
      const sBuf = src.#channelData[ch];
      for (let f = 0; f < this.#frames; f++) {
        dBuf[f] = flushDenormalUnchecked(dBuf[f] + sBuf[f] * g);
      }
    }
  }

  /** Export samples atomically to interleaved `Float64Array` (`frame * channels + ch`). */
  toInterleavedF64(out: Float64Array): void {
    assertFloat64Array(out, "out");
    this.#assertDisjointOutput(out);
    const total = this.sampleCount;
    if (out.length !== total) {
      throw new DimensionMismatchError(`${total} samples`, `${out.length} samples`);
    }
    for (let ch = 0; ch < this.#channels; ch++) {
      const buf = this.#channelData[ch];
      for (let f = 0; f < this.#frames; f++) {
        if (!Number.isFinite(buf[f])) {
          throw new NonFiniteOutputError();
        }
      }
    }
    for (let f = 0; f < this.#frames; f++) {
      const base = f * this.#channels;
      for (let ch = 0; ch < this.#channels; ch++) {
        out[base + ch] = flushDenormalUnchecked(this.#channelData[ch][f]);
      }
    }
  }

  /** Export samples atomically to interleaved `Float32Array` clamped to `[-1.0, 1.0]` (CWE-681). */
  toInterleavedF32(out: Float32Array): void {
    assertFloat32Array(out, "out");
    this.#assertDisjointOutput(out);
    const total = this.sampleCount;
    if (out.length !== total) {
      throw new DimensionMismatchError(`${total} samples`, `${out.length} samples`);
    }
    for (let ch = 0; ch < this.#channels; ch++) {
      const buf = this.#channelData[ch];
      for (let f = 0; f < this.#frames; f++) {
        f64ToF32Audio(buf[f]);
      }
    }
    for (let f = 0; f < this.#frames; f++) {
      const base = f * this.#channels;
      for (let ch = 0; ch < this.#channels; ch++) {
        out[base + ch] = f64ToF32Audio(this.#channelData[ch][f]);
      }
    }
  }

  /** Export samples atomically to interleaved `Float32Array` clamped to finite `f32` bounds (CWE-681). */
  toInterleavedF32Finite(out: Float32Array): void {
    assertFloat32Array(out, "out");
    this.#assertDisjointOutput(out);
    const total = this.sampleCount;
    if (out.length !== total) {
      throw new DimensionMismatchError(`${total} samples`, `${out.length} samples`);
    }
    for (let ch = 0; ch < this.#channels; ch++) {
      const buf = this.#channelData[ch];
      for (let f = 0; f < this.#frames; f++) {
        f64ToF32Finite(buf[f]);
      }
    }
    for (let f = 0; f < this.#frames; f++) {
      const base = f * this.#channels;
      for (let ch = 0; ch < this.#channels; ch++) {
        out[base + ch] = f64ToF32Finite(this.#channelData[ch][f]);
      }
    }
  }

  /** Export samples atomically to interleaved `Int16Array` PCM clamped to `[-1.0, 1.0]` (CWE-681). */
  toInterleavedI16(out: Int16Array): void {
    assertInt16Array(out, "out");
    this.#assertDisjointOutput(out);
    const total = this.sampleCount;
    if (out.length !== total) {
      throw new DimensionMismatchError(`${total} samples`, `${out.length} samples`);
    }
    for (let ch = 0; ch < this.#channels; ch++) {
      const buf = this.#channelData[ch];
      for (let f = 0; f < this.#frames; f++) {
        f64ToI16Pcm(buf[f]);
      }
    }
    for (let f = 0; f < this.#frames; f++) {
      const base = f * this.#channels;
      for (let ch = 0; ch < this.#channels; ch++) {
        out[base + ch] = f64ToI16Pcm(this.#channelData[ch][f]);
      }
    }
  }

  #assertDisjointOutput(out: ArrayBufferView): void {
    if (this.#frames > 0) {
      for (let ch = 0; ch < this.#channels; ch++) {
        if (typedArraysAlias(out, this.#channelData[ch])) {
          throw new InvalidInputError("output buffer must not alias AudioBlock channel buffers");
        }
      }
    }
  }
}
