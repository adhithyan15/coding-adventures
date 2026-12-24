/**
 * TPDF and Error-Feedback Noise-Shaped Dithering (16-bit & 24-bit, `AUD05`).
 *
 * Uses a self-contained deterministic 64-bit `BigInt` SplitMix64 PRNG (zero
 * ambient PRNG, zero ambient entropy) to synthesize triangular probability
 * density function (TPDF) dither and 1st-order error-feedback noise shaping
 * for 16-bit and 24-bit PCM quantization targets.
 */

import {
  MasteringError,
  MutableAudioChannel,
  WorkBudget,
  assertPlainRecord,
  assertWorkBudget,
  canonicalizeSample,
  checkAndChargeBlockBudget,
  flushDenormalUnchecked,
  readOwnProp,
  snapshotMutableBlock,
  validateChannels,
  validateMutableBlockShape,
  validateRange,
  validateSafeInt,
  validateSignedSafeInt,
  writeBackBlockInplace,
} from "./error.js";

const GOLDEN_GAMMA = 0x9e37_79b9_7f4a_7c15n;
const SCRAMBLE_1 = 0xbf58_476d_1ce4_e5b9n;
const SCRAMBLE_2 = 0x94d0_49bb_1331_11ebn;

export const DEFAULT_DITHER_SEED = 0xa0d5_d174_0000_0001n;
export const SUPPORTED_DITHER_BIT_DEPTHS: readonly [16, 24] = Object.freeze([
  16, 24,
] as const);

/** Dithering algorithm mode. */
export const DitherMode = Object.freeze({
  NONE: "none",
  TPDF: "tpdf",
  NOISE_SHAPED: "noise_shaped",
} as const);

export type DitherMode = (typeof DitherMode)[keyof typeof DitherMode];

const VALID_DITHER_MODES = new Set<string>(Object.values(DitherMode));

class SplitMix64Rng {
  state: bigint;

  constructor(seed: bigint) {
    this.state = BigInt.asUintN(64, seed);
  }

  clone(): SplitMix64Rng {
    return new SplitMix64Rng(this.state);
  }

  nextU64(): bigint {
    this.state = BigInt.asUintN(64, this.state + GOLDEN_GAMMA);
    let z = this.state;
    z = BigInt.asUintN(64, (z ^ (z >> 30n)) * SCRAMBLE_1);
    z = BigInt.asUintN(64, (z ^ (z >> 27n)) * SCRAMBLE_2);
    return BigInt.asUintN(64, z ^ (z >> 31n));
  }

  unit(): number {
    return Number(this.nextU64() >> 11n) / 9007199254740992.0;
  }
}

/** Partial or full options for `DitherConfig`. */
export interface DitherConfigOptions {
  readonly bitDepth?: number;
  readonly mode?: DitherMode;
  readonly noiseShapingGain?: number;
  readonly seed?: bigint | number;
}

const validDitherConfigs = new WeakSet<DitherConfig>();

/** Validated, frozen configuration for `DitherProcessor`. */
export class DitherConfig {
  readonly bitDepth: 16 | 24;
  readonly mode: DitherMode;
  readonly noiseShapingGain: number;
  readonly seed: bigint;

  constructor(options: DitherConfigOptions = {}) {
    const rec = assertPlainRecord(
      options,
      "config",
      "must be a DitherConfig",
      (v) => v instanceof DitherConfig && validDitherConfigs.has(v),
    );
    const rawBits = readOwnProp(rec, "bitDepth");
    const rawMode = readOwnProp(rec, "mode");
    const rawGain = readOwnProp(rec, "noiseShapingGain");
    const rawSeed = readOwnProp(rec, "seed");

    const bits = validateSignedSafeInt(
      "bit_depth",
      rawBits === undefined ? 16 : rawBits,
    );
    if (bits !== 16 && bits !== 24) {
      throw MasteringError.outOfRange(
        "bit_depth",
        `must be 16 or 24, got ${bits}`,
      );
    }
    const mode = rawMode === undefined ? DitherMode.TPDF : rawMode;
    if (typeof mode !== "string" || !VALID_DITHER_MODES.has(mode)) {
      throw MasteringError.outOfRange("mode", "must be a DitherMode");
    }
    const noiseShapingGain = validateRange(
      "noise_shaping_gain",
      rawGain === undefined ? 0.5 : rawGain,
      0.0,
      0.9,
    );

    let seedU64: bigint;
    if (rawSeed === undefined) {
      seedU64 = DEFAULT_DITHER_SEED;
    } else if (typeof rawSeed === "bigint") {
      seedU64 = BigInt.asUintN(64, rawSeed);
    } else {
      const sInt = validateSafeInt("seed", rawSeed);
      seedU64 = BigInt.asUintN(64, BigInt(sInt));
    }

    this.bitDepth = bits;
    this.mode = mode as DitherMode;
    this.noiseShapingGain = noiseShapingGain;
    this.seed = seedU64;
    Object.freeze(this);
    validDitherConfigs.add(this);
  }
}

/** Deterministic 16/24-bit TPDF and Noise-Shaped Dithering processor (`AUD05`). */
export class DitherProcessor {
  private readonly _channels: number;
  private readonly _config: DitherConfig;
  private readonly _lsb: number;
  private readonly _maxPos: number;
  private _rngs: SplitMix64Rng[];
  private _errHist: Float64Array;

  constructor(
    channels: number,
    config: DitherConfig | DitherConfigOptions = {},
  ) {
    const ch = validateChannels(channels);
    const cleanCfg =
      config instanceof DitherConfig && validDitherConfigs.has(config)
        ? config
        : new DitherConfig(config as DitherConfigOptions);
    const fullScale = Number(1 << (cleanCfg.bitDepth - 1));
    this._channels = ch;
    this._config = cleanCfg;
    this._lsb = 1.0 / fullScale;
    this._maxPos = 1.0 - this._lsb;
    this._rngs = [];
    for (let idx = 0; idx < ch; idx++) {
      this._rngs.push(
        new SplitMix64Rng(cleanCfg.seed + BigInt(idx) * GOLDEN_GAMMA),
      );
    }
    this._errHist = new Float64Array(ch);
  }

  /** Configured channel count. */
  channels(): number {
    return this._channels;
  }

  /** Current validated, frozen dither configuration. */
  config(): DitherConfig {
    return this._config;
  }

  /** Quantization step size `2^-(bitDepth - 1)`. */
  lsbStep(): number {
    return this._lsb;
  }

  /** Return an independent deep copy. */
  clone(): DitherProcessor {
    const copy = new DitherProcessor(this._channels, this._config);
    copy._rngs = this._rngs.map((r) => r.clone());
    copy._errHist = new Float64Array(this._errHist);
    return copy;
  }

  /** Reset PRNG streams and error-feedback history. */
  reset(): void {
    for (let idx = 0; idx < this._channels; idx++) {
      this._rngs[idx] = new SplitMix64Rng(
        this._config.seed + BigInt(idx) * GOLDEN_GAMMA,
      );
      this._errHist[idx] = 0.0;
    }
  }

  /** Dither and quantize planar audio slices in-place. */
  processBlock(channels: readonly MutableAudioChannel[]): void {
    this.processBlockWithBudget(channels, WorkBudget.defaultMax());
  }

  /** Dither and quantize planar audio slices against a `WorkBudget`. */
  processBlockWithBudget(
    channels: readonly MutableAudioChannel[],
    budget: WorkBudget,
  ): void {
    assertWorkBudget(budget);
    const shape = validateMutableBlockShape(this._channels, channels);
    const frames = shape.frames;
    const upfront = BigInt(this._channels) * BigInt(frames);
    checkAndChargeBlockBudget(budget, this._channels, frames, upfront);

    const { staged, originals } = snapshotMutableBlock(
      shape.rawChannels,
      frames,
    );
    const trial = this.clone();
    const fullScale = Number(1 << (trial._config.bitDepth - 1));
    const lsb = trial._lsb;
    const maxPos = trial._maxPos;
    const mode = trial._config.mode;
    const shapeGain = trial._config.noiseShapingGain;

    for (let chIdx = 0; chIdx < this._channels; chIdx++) {
      const chBuf = staged[chIdx];
      const rng = trial._rngs[chIdx];
      let errPrev = trial._errHist[chIdx];
      for (let f = 0; f < frames; f++) {
        budget.charge(1);
        const x = Math.max(-1.0, Math.min(maxPos, chBuf[f]));
        let q: number;
        if (mode === DitherMode.NONE) {
          q = Math.floor(x * fullScale + 0.5) * lsb;
          errPrev = 0.0;
        } else if (mode === DitherMode.TPDF) {
          const dither = (rng.unit() - rng.unit()) * lsb;
          q = Math.floor((x + dither) * fullScale + 0.5) * lsb;
          errPrev = 0.0;
        } else {
          const dither = (rng.unit() - rng.unit()) * lsb;
          const shapedIn = x - shapeGain * errPrev;
          q = Math.floor((shapedIn + dither) * fullScale + 0.5) * lsb;
          q = Math.max(-1.0, Math.min(maxPos, q));
          errPrev = flushDenormalUnchecked(q - shapedIn);
        }
        q = Math.max(-1.0, Math.min(maxPos, q));
        chBuf[f] = canonicalizeSample(q);
      }
      trial._errHist[chIdx] = errPrev;
    }

    writeBackBlockInplace(shape.rawChannels, staged, originals);
    this._rngs = trial._rngs;
    this._errHist = trial._errHist;
  }
}
