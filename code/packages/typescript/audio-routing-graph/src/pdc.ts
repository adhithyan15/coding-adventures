/**
 * §5. Automatic Plugin Delay Compensation (PDC), Bounded Delay Lines &
 * Dry/Wet Phase Alignment
 *
 * ```text
 *   Dry branch (latency = D_dry) ──► DelayLine(max - D_dry) ──┐
 *                                                             ├──► (1 - mix)*dry + mix*wet
 *   Wet branch (latency = D_wet) ──► DelayLine(max - D_wet) ──┘
 *                                      all branches arrive at max(D_dry, D_wet)
 * ```
 *
 * Every buffer capacity is checked in `bigint` / safe integer arithmetic,
 * enforced against `MAX_LATENCY_SAMPLES` and `MAX_ALLOC_BYTES`, and every
 * block call checks `WorkBudget` upfront, validates all samples before mutating
 * internal ring state or caller output buffers, and rejects aliased or
 * overlapping output buffers.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  AllocTracker,
  MAX_CHANNELS,
  MAX_GAIN,
  MAX_LATENCY_SAMPLES,
  MAX_RENDER_BLOCK_FRAMES,
  MAX_SAMPLE_AMPLITUDE,
  RoutingError,
  U64_MAX,
  assertAllocTracker,
  assertDisjointOutputBuffers,
  canonicalizeF64,
  checkedAllocBytes,
  copyDenseArray,
  safeFormatValue,
  snapshotSampleSequence,
  validateChannelCount,
  validateFiniteF64,
  validateMutableSampleBuffer,
  validateMutableSampleBufferHeader,
  validateNonNegSafeInt,
  validateSampleSequenceHeader,
} from "./error.js";
import { computeBranchDelayU64 } from "./warrant_ops.js";

const validDelayLines = new WeakSet<DelayLine>();
const validDryWetAlignments = new WeakSet<DryWetAlignment>();
const validDryWetAligners = new WeakSet<DryWetAligner>();

function validateLatencyCap(field: string, value: unknown): number {
  const v = validateNonNegSafeInt(field, value);
  if (v > MAX_LATENCY_SAMPLES) {
    throw RoutingError.limitExceeded(
      "MAX_LATENCY_SAMPLES",
      v,
      MAX_LATENCY_SAMPLES,
    );
  }
  return v;
}

/**
 * Compute safe staging/ring buffer capacity `delaySamples + blockFrames`
 * with checked integer bounds (**CWE-190 / CWE-400**).
 */
export function computeDelayBufferFrames(
  delaySamples: number,
  blockFrames: number,
): number {
  const delay = validateLatencyCap("delay_samples", delaySamples);
  const frames = validateNonNegSafeInt("block_frames", blockFrames);
  if (frames > MAX_RENDER_BLOCK_FRAMES) {
    throw RoutingError.limitExceeded(
      "MAX_RENDER_BLOCK_FRAMES",
      frames,
      MAX_RENDER_BLOCK_FRAMES,
    );
  }
  const totalBig = BigInt(delay) + BigInt(frames);
  if (totalBig > U64_MAX || totalBig > BigInt(Number.MAX_SAFE_INTEGER)) {
    throw RoutingError.arithmeticOverflow("delay buffer frames");
  }
  return delay + frames;
}

/**
 * Multichannel sample-accurate delay compensation ring buffer.
 *
 * When `delaySamples === 0`, the delay line allocates zero sample memory and
 * acts as an exact pass-through while still validating and FTZ-canonicalizing
 * every sample.
 */
export class DelayLine {
  readonly #channels: number;
  #delaySamples: number;
  #writePos = 0;
  #buffer: Float64Array;
  #allocatedBytes: number;

  constructor(channels: number, delaySamples: number, alloc?: AllocTracker) {
    const ch = validateChannelCount(channels);
    const delay = validateLatencyCap("delay_samples", delaySamples);
    if (alloc !== undefined) {
      assertAllocTracker(alloc);
    }
    const elemCount = ch * delay;
    const byteCount = checkedAllocBytes(elemCount, 8, "delay line buffer");
    if (alloc !== undefined) {
      alloc.reserve(byteCount);
    }

    this.#channels = ch;
    this.#delaySamples = delay;
    this.#buffer = new Float64Array(elemCount);
    this.#allocatedBytes = byteCount;
    validDelayLines.add(this);
  }

  /** Construct a `DelayLine` without an external `AllocTracker`. */
  static new(channels: number, delaySamples: number): DelayLine {
    return new DelayLine(channels, delaySamples);
  }

  /** Construct a `DelayLine`, reserving its buffer bytes in `alloc`. */
  static newTracked(
    channels: number,
    delaySamples: number,
    alloc: AllocTracker,
  ): DelayLine {
    assertAllocTracker(alloc);
    return new DelayLine(channels, delaySamples, alloc);
  }

  /** Configured audio channel count (`1..=MAX_CHANNELS`). */
  channels(): number {
    return this.#channels;
  }

  /** Configured delay compensation length in samples. */
  delaySamples(): number {
    return this.#delaySamples;
  }

  /** Tracked buffer bytes owned by this delay line. */
  allocatedBytes(): number {
    return this.#allocatedBytes;
  }

  /** Release tracked allocation bytes when discarding a tracked line. */
  releaseTracked(alloc: AllocTracker): void {
    assertAllocTracker(alloc);
    alloc.release(this.#allocatedBytes);
    this.#allocatedBytes = 0;
    this.#delaySamples = 0;
    this.#writePos = 0;
    this.#buffer = new Float64Array(0);
  }

  /** Zero the delay buffer and reset the ring cursor to `0`. */
  reset(): void {
    this.#buffer.fill(0.0);
    this.#writePos = 0;
  }

  /**
   * Process a multichannel block through the delay line atomically.
   *
   * - Validates channel counts, frame bounds, and disjoint output buffers upfront.
   * - Checks upfront `WorkBudget` availability.
   * - Validates & FTZ-canonicalizes every input sample into staging buffers
   *   before mutating ring state or caller `outputBlocks`, while permanently
   *   deducting spent `WorkBudget`.
   */
  processBlock(
    inputBlocks: readonly (readonly number[] | Float64Array)[],
    outputBlocks: (number[] | Float64Array)[],
    budget?: WorkBudget,
  ): void {
    const b = resolveWorkBudget(budget);
    const inSeq = copyDenseArray(
      inputBlocks,
      "channels",
      MAX_CHANNELS,
      "MAX_CHANNELS",
    );
    const outSeq = copyDenseArray(
      outputBlocks,
      "channels",
      MAX_CHANNELS,
      "MAX_CHANNELS",
    );
    if (inSeq.length !== this.#channels || outSeq.length !== this.#channels) {
      throw RoutingError.invalidParameter(
        "channels",
        `expected ${this.#channels} channels, got input=${inSeq.length} output=${outSeq.length}`,
      );
    }

    const inLens = new Array<number>(this.#channels);
    const outLens = new Array<number>(this.#channels);
    for (let ch = 0; ch < this.#channels; ch++) {
      inLens[ch] = validateSampleSequenceHeader(
        inSeq[ch],
        "frames",
        MAX_RENDER_BLOCK_FRAMES,
        "MAX_RENDER_BLOCK_FRAMES",
      );
      outLens[ch] = validateMutableSampleBufferHeader(
        outSeq[ch],
        "frames",
        MAX_RENDER_BLOCK_FRAMES,
        "MAX_RENDER_BLOCK_FRAMES",
      );
    }

    assertDisjointOutputBuffers(
      outSeq as (number[] | Float64Array)[],
      "output_blocks",
    );

    const frames = inLens[0];
    for (let ch = 0; ch < this.#channels; ch++) {
      if (inLens[ch] !== frames || outLens[ch] !== frames) {
        throw RoutingError.invalidParameter(
          "frames",
          `channel ${ch} slice length mismatch (expected ${frames})`,
        );
      }
    }

    const workUnits = Math.max(frames * this.#channels, 1);
    b.checkAvailable(workUnits);

    if (frames === 0) {
      b.charge(1);
      return;
    }

    const inChannels: (unknown[] | Float64Array)[] = new Array(this.#channels);
    const outChannels: (number[] | Float64Array)[] = new Array(this.#channels);
    for (let ch = 0; ch < this.#channels; ch++) {
      inChannels[ch] = snapshotSampleSequence(
        inSeq[ch],
        "frames",
        MAX_RENDER_BLOCK_FRAMES,
        "MAX_RENDER_BLOCK_FRAMES",
      );
      outChannels[ch] = validateMutableSampleBuffer(
        outSeq[ch],
        "frames",
        MAX_RENDER_BLOCK_FRAMES,
        "MAX_RENDER_BLOCK_FRAMES",
      );
      if (
        inChannels[ch].length !== frames ||
        outChannels[ch].length !== frames
      ) {
        throw RoutingError.invalidParameter(
          "frames",
          `channel ${ch} slice length changed during validation`,
        );
      }
    }

    // Pass 1: validate every sample and charge WorkBudget permanently before
    // mutating ring state or caller output buffers.
    const cleanChannels: Float64Array[] = new Array(this.#channels);
    for (let ch = 0; ch < this.#channels; ch++) {
      const src = inChannels[ch];
      const row = new Float64Array(frames);
      for (let f = 0; f < frames; f++) {
        b.charge(1);
        row[f] = canonicalizeF64("sample", src[f], MAX_SAMPLE_AMPLITUDE);
      }
      cleanChannels[ch] = row;
    }

    // Pass 2: all samples are verified finite and bounded; apply delay.
    if (this.#delaySamples === 0) {
      for (let ch = 0; ch < this.#channels; ch++) {
        const outCh = outChannels[ch];
        const srcCh = cleanChannels[ch];
        for (let f = 0; f < frames; f++) {
          outCh[f] = srcCh[f];
        }
      }
      return;
    }

    const d = this.#delaySamples;
    let pos = this.#writePos;
    const buf = this.#buffer;
    for (let f = 0; f < frames; f++) {
      for (let ch = 0; ch < this.#channels; ch++) {
        const idx = ch * d + pos;
        const delayed = buf[idx];
        buf[idx] = cleanChannels[ch][f];
        outChannels[ch][f] = delayed;
      }
      pos += 1;
      if (pos === d) {
        pos = 0;
      }
    }
    this.#writePos = pos;
  }
}

/** Validate that `value` is a genuine `DelayLine` via `instanceof` + `WeakSet`. */
export function assertDelayLine(value: unknown): DelayLine {
  if (!(value instanceof DelayLine) || !validDelayLines.has(value)) {
    throw RoutingError.invalidParameter(
      "delay_line",
      `expected DelayLine, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Exact dry/wet latency compensation parameters in samples. */
export class DryWetAlignment {
  readonly dryDelaySamples: number;
  readonly wetDelaySamples: number;
  readonly alignedLatencySamples: number;

  constructor(
    dryDelaySamples: number,
    wetDelaySamples: number,
    alignedLatencySamples: number,
  ) {
    this.dryDelaySamples = validateLatencyCap(
      "dry_delay_samples",
      dryDelaySamples,
    );
    this.wetDelaySamples = validateLatencyCap(
      "wet_delay_samples",
      wetDelaySamples,
    );
    this.alignedLatencySamples = validateLatencyCap(
      "aligned_latency_samples",
      alignedLatencySamples,
    );
    validDryWetAlignments.add(this);
    Object.freeze(this);
  }
}

/** Validate that `value` is a genuine `DryWetAlignment` via `instanceof` + `WeakSet`. */
export function assertDryWetAlignment(value: unknown): DryWetAlignment {
  if (!(value instanceof DryWetAlignment) || !validDryWetAlignments.has(value)) {
    throw RoutingError.invalidParameter(
      "alignment",
      `expected DryWetAlignment, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Compute exact phase-alignment delay lengths for parallel dry & wet paths. */
export function computeDryWetAlignment(
  dryLatencySamples: number,
  wetLatencySamples: number,
): DryWetAlignment {
  const dryLat = validateLatencyCap("dry_latency_samples", dryLatencySamples);
  const wetLat = validateLatencyCap("wet_latency_samples", wetLatencySamples);
  const aligned = Math.max(dryLat, wetLat);
  const dryComp = computeBranchDelayU64(
    BigInt(aligned),
    BigInt(dryLat),
    0n,
  );
  const wetComp = computeBranchDelayU64(
    BigInt(aligned),
    BigInt(wetLat),
    0n,
  );
  return new DryWetAlignment(
    Number(dryComp.branchDelay),
    Number(wetComp.branchDelay),
    aligned,
  );
}

/** Stateful phase-aligned dry/wet parallel mixer using bounded `DelayLine`s. */
export class DryWetAligner {
  readonly #alignment: DryWetAlignment;
  readonly #dryLine: DelayLine;
  readonly #wetLine: DelayLine;

  constructor(
    channels: number,
    dryLatencySamples: number,
    wetLatencySamples: number,
    alloc?: AllocTracker,
  ) {
    if (alloc !== undefined) {
      assertAllocTracker(alloc);
    }
    const alignment = computeDryWetAlignment(
      dryLatencySamples,
      wetLatencySamples,
    );
    let dryLine: DelayLine;
    let wetLine: DelayLine;
    if (alloc === undefined) {
      dryLine = DelayLine.new(channels, alignment.dryDelaySamples);
      wetLine = DelayLine.new(channels, alignment.wetDelaySamples);
    } else {
      dryLine = DelayLine.newTracked(channels, alignment.dryDelaySamples, alloc);
      try {
        wetLine = DelayLine.newTracked(
          channels,
          alignment.wetDelaySamples,
          alloc,
        );
      } catch (err) {
        dryLine.releaseTracked(alloc);
        throw err;
      }
    }
    this.#alignment = alignment;
    this.#dryLine = dryLine;
    this.#wetLine = wetLine;
    validDryWetAligners.add(this);
  }

  /** Construct a `DryWetAligner` without an external `AllocTracker`. */
  static new(
    channels: number,
    dryLatencySamples: number,
    wetLatencySamples: number,
  ): DryWetAligner {
    return new DryWetAligner(channels, dryLatencySamples, wetLatencySamples);
  }

  /** Construct a `DryWetAligner` whose delay buffers track in `alloc`. */
  static newTracked(
    channels: number,
    dryLatencySamples: number,
    wetLatencySamples: number,
    alloc: AllocTracker,
  ): DryWetAligner {
    assertAllocTracker(alloc);
    return new DryWetAligner(
      channels,
      dryLatencySamples,
      wetLatencySamples,
      alloc,
    );
  }

  /** Computed `DryWetAlignment` parameters. */
  alignment(): DryWetAlignment {
    return this.#alignment;
  }

  /** Reset both internal delay lines to silence. */
  reset(): void {
    this.#dryLine.reset();
    this.#wetLine.reset();
  }

  /**
   * Align `dry` and `wet` multichannel blocks and blend with `wetMix` in `[0.0, 1.0]`.
   *
   * Rejects aliased/overlapping output buffers and applies a 1-ULP clamp to
   * `[-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE]` with FTZ canonicalization.
   */
  mixBlocks(
    dry: readonly (readonly number[] | Float64Array)[],
    wet: readonly (readonly number[] | Float64Array)[],
    wetMix: number,
    output: (number[] | Float64Array)[],
    budget?: WorkBudget,
  ): void {
    const b = resolveWorkBudget(budget);
    const rawMix = validateFiniteF64("wet_mix", wetMix);
    if (rawMix < 0.0 || rawMix > 1.0) {
      throw RoutingError.invalidParameter(
        "wet_mix",
        `wet_mix must lie in [0.0, 1.0], got ${wetMix}`,
      );
    }
    const mix = canonicalizeF64("wet_mix", rawMix, MAX_GAIN);

    const channels = this.#dryLine.channels();
    const drySeq = copyDenseArray(dry, "channels", MAX_CHANNELS, "MAX_CHANNELS");
    const wetSeq = copyDenseArray(wet, "channels", MAX_CHANNELS, "MAX_CHANNELS");
    const outSeq = copyDenseArray(
      output,
      "channels",
      MAX_CHANNELS,
      "MAX_CHANNELS",
    );
    if (
      drySeq.length !== channels ||
      wetSeq.length !== channels ||
      outSeq.length !== channels
    ) {
      throw RoutingError.invalidParameter(
        "channels",
        `expected ${channels} channels across dry/wet/output`,
      );
    }

    const dryLens = new Array<number>(channels);
    const wetLens = new Array<number>(channels);
    const outLens = new Array<number>(channels);
    for (let ch = 0; ch < channels; ch++) {
      dryLens[ch] = validateSampleSequenceHeader(
        drySeq[ch],
        "frames",
        MAX_RENDER_BLOCK_FRAMES,
        "MAX_RENDER_BLOCK_FRAMES",
      );
      wetLens[ch] = validateSampleSequenceHeader(
        wetSeq[ch],
        "frames",
        MAX_RENDER_BLOCK_FRAMES,
        "MAX_RENDER_BLOCK_FRAMES",
      );
      outLens[ch] = validateMutableSampleBufferHeader(
        outSeq[ch],
        "frames",
        MAX_RENDER_BLOCK_FRAMES,
        "MAX_RENDER_BLOCK_FRAMES",
      );
    }

    assertDisjointOutputBuffers(
      outSeq as (number[] | Float64Array)[],
      "output_blocks",
    );

    const frames = dryLens[0];
    for (let ch = 0; ch < channels; ch++) {
      if (
        dryLens[ch] !== frames ||
        wetLens[ch] !== frames ||
        outLens[ch] !== frames
      ) {
        throw RoutingError.invalidParameter(
          "frames",
          `channel ${ch} slice length mismatch (expected ${frames})`,
        );
      }
    }

    const perPassWork = Math.max(frames * channels, 1);
    const totalWork = perPassWork * 3;
    b.checkAvailable(totalWork);

    if (frames === 0) {
      b.charge(totalWork);
      return;
    }

    const dryChs: (unknown[] | Float64Array)[] = new Array(channels);
    const wetChs: (unknown[] | Float64Array)[] = new Array(channels);
    const outChs: (number[] | Float64Array)[] = new Array(channels);
    for (let ch = 0; ch < channels; ch++) {
      dryChs[ch] = snapshotSampleSequence(
        drySeq[ch],
        "frames",
        MAX_RENDER_BLOCK_FRAMES,
        "MAX_RENDER_BLOCK_FRAMES",
      );
      wetChs[ch] = snapshotSampleSequence(
        wetSeq[ch],
        "frames",
        MAX_RENDER_BLOCK_FRAMES,
        "MAX_RENDER_BLOCK_FRAMES",
      );
      outChs[ch] = validateMutableSampleBuffer(
        outSeq[ch],
        "frames",
        MAX_RENDER_BLOCK_FRAMES,
        "MAX_RENDER_BLOCK_FRAMES",
      );
      if (
        dryChs[ch].length !== frames ||
        wetChs[ch].length !== frames ||
        outChs[ch].length !== frames
      ) {
        throw RoutingError.invalidParameter(
          "frames",
          `channel ${ch} slice length changed during validation`,
        );
      }
    }

    // Pass 1: validate all dry & wet samples upfront so errors leave ring state
    // and caller output buffers completely untouched.
    const cleanDry: Float64Array[] = new Array(channels);
    const cleanWet: Float64Array[] = new Array(channels);
    for (let ch = 0; ch < channels; ch++) {
      const dSrc = dryChs[ch];
      const wSrc = wetChs[ch];
      const dRow = new Float64Array(frames);
      const wRow = new Float64Array(frames);
      for (let f = 0; f < frames; f++) {
        b.charge(1);
        dRow[f] = canonicalizeF64("dry_sample", dSrc[f], MAX_SAMPLE_AMPLITUDE);
        wRow[f] = canonicalizeF64("wet_sample", wSrc[f], MAX_SAMPLE_AMPLITUDE);
      }
      cleanDry[ch] = dRow;
      cleanWet[ch] = wRow;
    }

    const dryTmp: Float64Array[] = new Array(channels);
    const wetTmp: Float64Array[] = new Array(channels);
    for (let ch = 0; ch < channels; ch++) {
      dryTmp[ch] = new Float64Array(frames);
      wetTmp[ch] = new Float64Array(frames);
    }

    this.#dryLine.processBlock(cleanDry, dryTmp, b);
    this.#wetLine.processBlock(cleanWet, wetTmp, b);

    const dryMix = 1.0 - mix;
    for (let ch = 0; ch < channels; ch++) {
      const outCh = outChs[ch];
      const dtCh = dryTmp[ch];
      const wtCh = wetTmp[ch];
      for (let f = 0; f < frames; f++) {
        const mixed = dryMix * dtCh[f] + mix * wtCh[f];
        if (!Number.isFinite(mixed)) {
          throw RoutingError.invalidParameter(
            "mixed_sample",
            `non-finite mixed output: ${mixed}`,
          );
        }
        const clamped = Math.max(
          -MAX_SAMPLE_AMPLITUDE,
          Math.min(MAX_SAMPLE_AMPLITUDE, mixed),
        );
        outCh[f] = canonicalizeF64("mixed_sample", clamped, MAX_SAMPLE_AMPLITUDE);
      }
    }
  }
}

/** Validate that `value` is a genuine `DryWetAligner` via `instanceof` + `WeakSet`. */
export function assertDryWetAligner(value: unknown): DryWetAligner {
  if (!(value instanceof DryWetAligner) || !validDryWetAligners.has(value)) {
    throw RoutingError.invalidParameter(
      "aligner",
      `expected DryWetAligner, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}
