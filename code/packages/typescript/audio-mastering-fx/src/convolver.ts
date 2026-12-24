/**
 * Uniformly Partitioned FFT Overlap-Save Convolution Reverb (`AUD05`).
 *
 * Uses `rfftScalar` and `irfftScalar` (`N_fft = 2 * blockSize`) for
 * `O(N log N)` partitioned frequency-domain convolution with zero naive
 * `O(N^2)` inner time-domain loops:
 *
 * - `MAX_IR_SAMPLES = 960_000`
 * - `MAX_PARTITIONS = 512`
 * - `blockSize` power of two in `[64, 4096]`
 * - `wetDry in [0.0, 1.0]`
 * - `irGainNorm: boolean` (L2 energy normalization when enabled)
 *
 * Supports arbitrary frame lengths (including non-multiples of `blockSize`)
 * with zero algorithmic latency via non-destructive tail evaluation, and commits
 * channel states atomically on `processBlock`.
 */

import {
  MAX_CONVOLVER_BLOCK_SIZE,
  MAX_IR_SAMPLES,
  MAX_PARTITIONS,
  MAX_WORK_BUDGET,
  MIN_CONVOLVER_BLOCK_SIZE,
  MasteringError,
  MutableAudioChannel,
  ReadonlyAudioChannel,
  WorkBudget,
  assertPlainRecord,
  assertWorkBudget,
  canonicalizeSample,
  checkAndChargeBlockBudget,
  isPlainArray,
  isRealFloat64Array,
  readOwnProp,
  safeFormatValue,
  snapshotMutableBlock,
  validateChannels,
  validateMutableBlockShape,
  validateRange,
  validateSample,
  validateSampleRate,
  validateSignedSafeInt,
  writeBackBlockInplace,
} from "./error.js";
import { bitLengthPowerOfTwo, irfftScalar, rfftScalar } from "./fft.js";

const hasOwn = Object.prototype.hasOwnProperty;

/** Partial or full options for `ConvolutionConfig`. */
export interface ConvolutionConfigOptions {
  readonly blockSize?: number;
  readonly wetDry?: number;
  readonly irGainNorm?: boolean;
}

const validConvolutionConfigs = new WeakSet<ConvolutionConfig>();

/** Validated, frozen configuration for `ConvolutionReverb`. */
export class ConvolutionConfig {
  readonly blockSize: number;
  readonly wetDry: number;
  readonly irGainNorm: boolean;

  constructor(options: ConvolutionConfigOptions = {}) {
    const rec = assertPlainRecord(
      options,
      "config",
      "must be a ConvolutionConfig",
      (v) =>
        v instanceof ConvolutionConfig && validConvolutionConfigs.has(v),
    );
    const rawBlock = readOwnProp(rec, "blockSize");
    const rawWet = readOwnProp(rec, "wetDry");
    const rawNorm = readOwnProp(rec, "irGainNorm");

    const b = validateSignedSafeInt(
      "block_size",
      rawBlock === undefined ? 1_024 : rawBlock,
    );
    if (
      b < MIN_CONVOLVER_BLOCK_SIZE ||
      b > MAX_CONVOLVER_BLOCK_SIZE ||
      (b & (b - 1)) !== 0
    ) {
      throw MasteringError.outOfRange(
        "block_size",
        `block_size must be a power of two in [${MIN_CONVOLVER_BLOCK_SIZE}, ${MAX_CONVOLVER_BLOCK_SIZE}], got ${b}`,
      );
    }
    const irGainNorm = rawNorm === undefined ? true : rawNorm;
    if (typeof irGainNorm !== "boolean") {
      throw MasteringError.outOfRange("ir_gain_norm", "must be a boolean");
    }

    this.blockSize = b;
    this.wetDry = validateRange(
      "wet_dry",
      rawWet === undefined ? 0.35 : rawWet,
      0.0,
      1.0,
    );
    this.irGainNorm = irGainNorm;
    Object.freeze(this);
    validConvolutionConfigs.add(this);
  }
}

interface IrBank {
  readonly blockSize: number;
  readonly fftSize: number;
  readonly halfLen: number;
  readonly numPartitions: number;
  readonly irLen: number;
  readonly spectra: readonly (readonly Float64Array[])[];
  readonly scales: Float64Array;
}

class ChannelConvolverState {
  readonly inputBuf: Float64Array;
  fillPos: number;
  readonly fdl: Float64Array[];
  fdlHead: number;

  constructor(blockSize: number, halfLen: number, numPartitions: number) {
    this.inputBuf = new Float64Array(blockSize * 2);
    this.fillPos = 0;
    this.fdl = [];
    for (let p = 0; p < numPartitions; p++) {
      this.fdl.push(new Float64Array(halfLen));
    }
    this.fdlHead = 0;
  }

  reset(): void {
    this.inputBuf.fill(0.0);
    this.fillPos = 0;
    for (let p = 0; p < this.fdl.length; p++) {
      this.fdl[p].fill(0.0);
    }
    this.fdlHead = 0;
  }

  clone(): ChannelConvolverState {
    const copy = new ChannelConvolverState(
      this.inputBuf.length >> 1,
      this.fdl[0].length,
      this.fdl.length,
    );
    copy.inputBuf.set(this.inputBuf);
    copy.fillPos = this.fillPos;
    for (let p = 0; p < this.fdl.length; p++) {
      copy.fdl[p].set(this.fdl[p]);
    }
    copy.fdlHead = this.fdlHead;
    return copy;
  }

  equals(other: ChannelConvolverState): boolean {
    if (
      this.fillPos !== other.fillPos ||
      this.fdlHead !== other.fdlHead ||
      this.inputBuf.length !== other.inputBuf.length ||
      this.fdl.length !== other.fdl.length
    ) {
      return false;
    }
    for (let i = 0; i < this.inputBuf.length; i++) {
      if (this.inputBuf[i] !== other.inputBuf[i]) return false;
    }
    for (let p = 0; p < this.fdl.length; p++) {
      const a = this.fdl[p];
      const b = other.fdl[p];
      for (let i = 0; i < a.length; i++) {
        if (a[i] !== b[i]) return false;
      }
    }
    return true;
  }
}

function accumulateComplexSpectrum(
  accum: Float64Array,
  xSpec: Float64Array,
  hSpec: Float64Array,
): void {
  const bins = accum.length >> 1;
  for (let k = 0; k < bins; k++) {
    const reIdx = 2 * k;
    const imIdx = reIdx + 1;
    const xr = xSpec[reIdx];
    const xi = xSpec[imIdx];
    const hr = hSpec[reIdx];
    const hi = hSpec[imIdx];
    accum[reIdx] += xr * hr - xi * hi;
    accum[imIdx] += xr * hi + xi * hr;
  }
}

const validConvolutionReverbs = new WeakSet<ConvolutionReverb>();

/** Uniformly Partitioned FFT Overlap-Save Convolution Reverb (`AUD05`). */
export class ConvolutionReverb {
  private readonly _sampleRateHz: number;
  private readonly _channels: number;
  private _config: ConvolutionConfig;
  private readonly _irBank: IrBank;
  private _channelStates: ChannelConvolverState[];

  constructor(
    sampleRateHz: number,
    channels: number,
    impulseResponse: readonly ReadonlyAudioChannel[],
    config: ConvolutionConfig | ConvolutionConfigOptions = {},
  ) {
    const built = ConvolutionReverb.buildState(
      sampleRateHz,
      channels,
      impulseResponse,
      config,
      WorkBudget.defaultMax(),
    );
    this._sampleRateHz = built.sampleRateHz;
    this._channels = built.channels;
    this._config = built.config;
    this._irBank = built.irBank;
    this._channelStates = built.channelStates;
    validConvolutionReverbs.add(this);
  }

  /** Construct a `ConvolutionReverb` against an explicit `WorkBudget`. */
  static newWithBudget(
    sampleRateHz: number,
    channels: number,
    impulseResponse: readonly ReadonlyAudioChannel[],
    config: ConvolutionConfig | ConvolutionConfigOptions | undefined,
    budget: WorkBudget,
  ): ConvolutionReverb {
    const built = ConvolutionReverb.buildState(
      sampleRateHz,
      channels,
      impulseResponse,
      config === undefined ? {} : config,
      budget,
    );
    const obj = Object.create(ConvolutionReverb.prototype) as ConvolutionReverb;
    (obj as unknown as { _sampleRateHz: number })._sampleRateHz =
      built.sampleRateHz;
    (obj as unknown as { _channels: number })._channels = built.channels;
    obj._config = built.config;
    (obj as unknown as { _irBank: IrBank })._irBank = built.irBank;
    obj._channelStates = built.channelStates;
    validConvolutionReverbs.add(obj);
    return obj;
  }

  private static buildState(
    sampleRateHz: number,
    channels: number,
    impulseResponse: readonly ReadonlyAudioChannel[],
    config: ConvolutionConfig | ConvolutionConfigOptions,
    budget: WorkBudget,
  ): {
    readonly sampleRateHz: number;
    readonly channels: number;
    readonly config: ConvolutionConfig;
    readonly irBank: IrBank;
    readonly channelStates: ChannelConvolverState[];
  } {
    assertWorkBudget(budget);
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const validCfg =
      config instanceof ConvolutionConfig &&
      validConvolutionConfigs.has(config)
        ? config
        : new ConvolutionConfig(config as ConvolutionConfigOptions);

    if (!isPlainArray(impulseResponse)) {
      throw MasteringError.shapeMismatch(
        `impulse_response must be an Array of channel buffers, got ${safeFormatValue(impulseResponse)}`,
      );
    }
    const irChCount = impulseResponse.length;
    if (irChCount === 0) {
      throw MasteringError.zeroDimension("impulse_response");
    }
    if (irChCount !== 1 && irChCount !== ch) {
      throw MasteringError.shapeMismatch(
        `expected 1 (mono) or ${ch} IR channels, got ${irChCount}`,
      );
    }
    const rawIrChannels: Array<Float64Array | readonly number[]> = [];
    for (let idx = 0; idx < irChCount; idx++) {
      if (!hasOwn.call(impulseResponse, idx)) {
        throw MasteringError.shapeMismatch(`impulse_response[${idx}] is missing`);
      }
      const irCh = impulseResponse[idx];
      if (!isRealFloat64Array(irCh) && !isPlainArray(irCh)) {
        throw MasteringError.shapeMismatch(
          `impulse_response[${idx}] must be a Float64Array or Array`,
        );
      }
      rawIrChannels.push(irCh as Float64Array | readonly number[]);
    }

    const irLen = rawIrChannels[0].length;
    if (irLen === 0) {
      throw MasteringError.zeroDimension("ir_len");
    }
    if (irLen > MAX_IR_SAMPLES) {
      throw MasteringError.limitExceeded(
        "MAX_IR_SAMPLES",
        irLen,
        MAX_IR_SAMPLES,
      );
    }
    for (let idx = 0; idx < irChCount; idx++) {
      if (rawIrChannels[idx].length !== irLen) {
        throw MasteringError.shapeMismatch(
          `IR channel ${idx} length ${rawIrChannels[idx].length} does not match channel 0 length ${irLen}`,
        );
      }
    }

    const b = validCfg.blockSize;
    const numPartitions = Math.floor((irLen + b - 1) / b);
    if (numPartitions > MAX_PARTITIONS) {
      throw MasteringError.limitExceeded(
        "MAX_PARTITIONS",
        numPartitions,
        MAX_PARTITIONS,
      );
    }

    const fftSize = b * 2;
    const initFftPerPart = fftSize * bitLengthPowerOfTwo(fftSize);
    const initSampleScanBig = BigInt(irChCount) * BigInt(irLen);
    const initFftWorkBig =
      BigInt(irChCount) * BigInt(numPartitions) * BigInt(initFftPerPart);
    const totalInitBig = initSampleScanBig + initFftWorkBig;
    if (
      totalInitBig > BigInt(MAX_WORK_BUDGET) ||
      totalInitBig > BigInt(budget.remaining())
    ) {
      const capped =
        totalInitBig > BigInt(Number.MAX_SAFE_INTEGER)
          ? Number.MAX_SAFE_INTEGER
          : Number(totalInitBig);
      budget.failExhausted(capped);
    }
    budget.charge(Number(initSampleScanBig));

    // Single-snapshot IR sample scan (`reads === 1`)
    const cleanIrChannels: Float64Array[] = [];
    for (let c = 0; c < irChCount; c++) {
      const src = rawIrChannels[c];
      const clean = new Float64Array(irLen);
      if (isRealFloat64Array(src)) {
        for (let i = 0; i < irLen; i++) {
          clean[i] = validateSample(src[i]);
        }
      } else {
        for (let i = 0; i < irLen; i++) {
          if (!hasOwn.call(src, i)) {
            throw MasteringError.nonFiniteInput("sample");
          }
          clean[i] = validateSample(src[i]);
        }
      }
      cleanIrChannels.push(clean);
    }

    const halfBins = (fftSize >> 1) + 1;
    const halfLen = halfBins * 2;
    const spectra: Float64Array[][] = [];
    const scales = new Float64Array(irChCount);
    const timePad = new Float64Array(fftSize);

    for (let c = 0; c < irChCount; c++) {
      const irCh = cleanIrChannels[c];
      let scale: number;
      if (validCfg.irGainNorm) {
        let energy = 0.0;
        for (let i = 0; i < irLen; i++) {
          const s = irCh[i];
          energy += s * s;
        }
        scale =
          energy > 0.0 && Number.isFinite(energy) ? 1.0 / Math.sqrt(energy) : 0.0;
      } else {
        scale = 1.0;
      }
      if (!Number.isFinite(scale)) {
        throw MasteringError.nonFiniteOutput();
      }
      scales[c] = scale;

      const chParts: Float64Array[] = [];
      for (let p = 0; p < numPartitions; p++) {
        budget.charge(initFftPerPart);
        timePad.fill(0.0);
        const start = p * b;
        const end = Math.min(start + b, irLen);
        for (let srcIdx = start; srcIdx < end; srcIdx++) {
          timePad[srcIdx - start] = irCh[srcIdx] * scale;
        }
        chParts.push(rfftScalar(timePad));
      }
      spectra.push(chParts);
    }

    const irBank: IrBank = Object.freeze({
      blockSize: b,
      fftSize,
      halfLen,
      numPartitions,
      irLen,
      spectra,
      scales,
    });
    const channelStates: ChannelConvolverState[] = [];
    for (let c = 0; c < ch; c++) {
      channelStates.push(new ChannelConvolverState(b, halfLen, numPartitions));
    }
    return {
      sampleRateHz: sr,
      channels: ch,
      config: validCfg,
      irBank,
      channelStates,
    };
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this._sampleRateHz;
  }

  /** Configured channel count. */
  channels(): number {
    return this._channels;
  }

  /** Current validated, frozen configuration. */
  config(): ConvolutionConfig {
    return this._config;
  }

  /** Number of uniform FFT partitions (`1..=MAX_PARTITIONS`). */
  numPartitions(): number {
    return this._irBank.numPartitions;
  }

  /** Impulse-response length in samples (`1..=MAX_IR_SAMPLES`). */
  irLen(): number {
    return this._irBank.irLen;
  }

  /** Applied IR gain normalization factor for IR channel `idx`, or `null`. */
  irScale(idx: number): number | null {
    const i = validateSignedSafeInt("idx", idx);
    if (i < 0 || i >= this._irBank.scales.length) return null;
    return this._irBank.scales[i];
  }

  /** Atomically update `wetDry` mix (`[0.0, 1.0]`). */
  setWetDry(wetDry: number): void {
    const w = validateRange("wet_dry", wetDry, 0.0, 1.0);
    this._config = new ConvolutionConfig({
      blockSize: this._config.blockSize,
      wetDry: w,
      irGainNorm: this._config.irGainNorm,
    });
  }

  /** Reset all frequency delay lines and overlap buffers. */
  reset(): void {
    for (let c = 0; c < this._channelStates.length; c++) {
      this._channelStates[c].reset();
    }
  }

  /** Return an independent deep copy sharing the immutable IR bank. */
  clone(): ConvolutionReverb {
    const obj = Object.create(ConvolutionReverb.prototype) as ConvolutionReverb;
    (obj as unknown as { _sampleRateHz: number })._sampleRateHz =
      this._sampleRateHz;
    (obj as unknown as { _channels: number })._channels = this._channels;
    obj._config = this._config;
    (obj as unknown as { _irBank: IrBank })._irBank = this._irBank;
    obj._channelStates = this._channelStates.map((st) => st.clone());
    validConvolutionReverbs.add(obj);
    return obj;
  }

  /** Structural equality comparison. */
  equals(other: unknown): boolean {
    if (
      !(this instanceof ConvolutionReverb) ||
      !validConvolutionReverbs.has(this) ||
      !(other instanceof ConvolutionReverb) ||
      !validConvolutionReverbs.has(other)
    ) {
      return false;
    }
    if (
      this._sampleRateHz !== other._sampleRateHz ||
      this._channels !== other._channels ||
      this._config.blockSize !== other._config.blockSize ||
      this._config.wetDry !== other._config.wetDry ||
      this._config.irGainNorm !== other._config.irGainNorm ||
      this._irBank.irLen !== other._irBank.irLen ||
      this._irBank.numPartitions !== other._irBank.numPartitions ||
      this._channelStates.length !== other._channelStates.length
    ) {
      return false;
    }
    for (let c = 0; c < this._channelStates.length; c++) {
      if (!this._channelStates[c].equals(other._channelStates[c])) return false;
    }
    return true;
  }

  /** Convolve planar audio slices in-place with default `WorkBudget`. */
  processBlock(channels: readonly MutableAudioChannel[]): void {
    this.processBlockWithBudget(channels, WorkBudget.defaultMax());
  }

  /** Convolve planar audio slices in-place against a shared `WorkBudget`. */
  processBlockWithBudget(
    channels: readonly MutableAudioChannel[],
    budget: WorkBudget,
  ): void {
    assertWorkBudget(budget);
    const shape = validateMutableBlockShape(this._channels, channels);
    const frames = shape.frames;
    if (frames === 0) return;

    const b = this._irBank.blockSize;
    const fftSize = this._irBank.fftSize;
    const bins = b + 1;
    const fftWork = 2 * fftSize * bitLengthPowerOfTwo(fftSize);
    const numParts = this._irBank.numPartitions;
    const numCh = this._channels;

    let totalPasses = 0;
    for (let c = 0; c < numCh; c++) {
      const totalFill = this._channelStates[c].fillPos + frames;
      totalPasses += Math.floor((totalFill + b - 1) / b);
    }

    const perPass = BigInt(numParts) * BigInt(bins) + BigInt(fftWork);
    const innerWorkEst = BigInt(totalPasses) * perPass;
    checkAndChargeBlockBudget(budget, numCh, frames, innerWorkEst);

    const { staged, originals } = snapshotMutableBlock(
      shape.rawChannels,
      frames,
    );
    const trialStates = this._channelStates.map((st) => st.clone());
    const stagedOut: Float64Array[] = [];
    for (let c = 0; c < numCh; c++) {
      stagedOut.push(new Float64Array(frames));
    }

    this.runConvolutionStaged(trialStates, staged, stagedOut, frames, budget);
    writeBackBlockInplace(shape.rawChannels, stagedOut, originals);
    this._channelStates = trialStates;
  }

  private runConvolutionStaged(
    states: readonly ChannelConvolverState[],
    dryChannels: readonly Float64Array[],
    stagedOut: readonly Float64Array[],
    frames: number,
    budget: WorkBudget,
  ): void {
    const b = this._irBank.blockSize;
    const fftSize = this._irBank.fftSize;
    const bins = b + 1;
    const fftWork = 2 * fftSize * bitLengthPowerOfTwo(fftSize);
    const halfLen = this._irBank.halfLen;
    const numParts = this._irBank.numPartitions;
    const wetMix = this._config.wetDry;
    const dryMix = 1.0 - wetMix;
    const accumSpec = new Float64Array(halfLen);

    for (let ch = 0; ch < this._channels; ch++) {
      const irChIdx = this._irBank.spectra.length === 1 ? 0 : ch;
      const irParts = this._irBank.spectra[irChIdx];
      const st = states[ch];
      const dry = dryChannels[ch];
      const out = stagedOut[ch];

      let frameIdx = 0;
      while (frameIdx < frames) {
        const take = Math.min(b - st.fillPos, frames - frameIdx);
        for (let i = 0; i < take; i++) {
          st.inputBuf[b + st.fillPos + i] = dry[frameIdx + i];
        }
        const startInBlock = st.fillPos;
        st.fillPos += take;

        if (st.fillPos === b) {
          budget.charge(fftWork);
          const curSpec = rfftScalar(st.inputBuf);
          st.fdl[st.fdlHead] = curSpec;

          accumSpec.fill(0.0);
          for (let p = 0; p < numParts; p++) {
            budget.charge(bins);
            const slot = (st.fdlHead + numParts - p) % numParts;
            accumulateComplexSpectrum(accumSpec, st.fdl[slot], irParts[p]);
          }

          const yFull = irfftScalar(accumSpec, fftSize);
          for (let i = 0; i < take; i++) {
            const wet = yFull[b + startInBlock + i];
            const dryS = dry[frameIdx + i];
            out[frameIdx + i] = canonicalizeSample(
              dryMix * dryS + wetMix * wet,
            );
          }

          st.inputBuf.copyWithin(0, b, fftSize);
          st.fillPos = 0;
          st.fdlHead = (st.fdlHead + 1) % numParts;
        } else {
          budget.charge(fftWork);
          st.inputBuf.fill(0.0, b + st.fillPos, fftSize);
          const curSpec = rfftScalar(st.inputBuf);

          accumSpec.fill(0.0);
          budget.charge(bins);
          accumulateComplexSpectrum(accumSpec, curSpec, irParts[0]);
          for (let p = 1; p < numParts; p++) {
            budget.charge(bins);
            const slot = (st.fdlHead + numParts - p) % numParts;
            accumulateComplexSpectrum(accumSpec, st.fdl[slot], irParts[p]);
          }

          const yFull = irfftScalar(accumSpec, fftSize);
          for (let i = 0; i < take; i++) {
            const wet = yFull[b + startInBlock + i];
            const dryS = dry[frameIdx + i];
            out[frameIdx + i] = canonicalizeSample(
              dryMix * dryS + wetMix * wet,
            );
          }
        }
        frameIdx += take;
      }
    }
  }
}
