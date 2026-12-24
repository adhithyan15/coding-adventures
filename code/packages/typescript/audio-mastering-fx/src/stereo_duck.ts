/**
 * Mid-Side Stereo Imager and Sidechain Auto-Duck (`AUD05`).
 *
 * - `MidSideImager`: Exact `M = (L + R) * 0.5`, `S = (L - R) * 0.5`, bounded
 *   `width in [0.0, 2.0]`, optional LR4 mono-bass crossover below `monoBelowHz`
 *   (with matched all-pass phase compensation on `M`), and bit-clean identity
 *   reconstruction when `width === 1.0` and `monoBelowHz === null`.
 * - `AutoDuck`: Sidechain envelope follower (`thresholdDb`, `duckDb in [0.0, 48.0]`,
 *   `attackMs`, `releaseMs`, `holdMs`) ducking a multi-channel target bed
 *   smoothly from an external control signal.
 */

import {
  BiquadCoeffs,
  BiquadState,
  MasteringError,
  MutableAudioChannel,
  ReadonlyAudioChannel,
  SUBNORMAL_THRESHOLD,
  WorkBudget,
  assertPlainRecord,
  assertWorkBudget,
  canonicalizeSample,
  checkAndChargeBlockBudget,
  dbToLinear,
  flushDenormalUnchecked,
  linearToDbFloored,
  msToSamples,
  readOwnProp,
  snapshotMutableBlock,
  snapshotReadonlyBlock,
  timeConstantCoeff,
  validateChannels,
  validateFinite,
  validateMutableBlockShape,
  validatePositiveNonzero,
  validateRange,
  validateReadonlyBlockShape,
  validateSample,
  validateSampleRate,
  writeBackBlockInplace,
} from "./error.js";
import {
  MAX_ATTACK_MS,
  MAX_CROSSOVER_NYQUIST_RATIO,
  MAX_RELEASE_MS,
  MAX_THRESHOLD_DB,
  MIN_CROSSOVER_HZ,
  MIN_THRESHOLD_DB,
  designButterworthTrio,
} from "./multiband.js";

export const MIN_MS_WIDTH = 0.0;
export const MAX_MS_WIDTH = 2.0;
export const MIN_DUCK_DB = 0.0;
export const MAX_DUCK_DB = 48.0;
export const MAX_HOLD_MS = 10_000.0;

/** Exact Mid-Side encode: `M = (L + R) * 0.5`, `S = (L - R) * 0.5`. */
export function encodeMidSide(
  left: number,
  right: number,
): readonly [number, number] {
  const lVal = validateSample(left);
  const rVal = validateSample(right);
  const m = canonicalizeSample((lVal + rVal) * 0.5);
  const s = canonicalizeSample((lVal - rVal) * 0.5);
  return Object.freeze([m, s] as const);
}

/** Exact Mid-Side decode: `L = M + S`, `R = M - S`. */
export function decodeMidSide(
  mid: number,
  side: number,
): readonly [number, number] {
  const m = validateSample(mid);
  const s = validateSample(side);
  const lVal = canonicalizeSample(m + s);
  const rVal = canonicalizeSample(m - s);
  return Object.freeze([lVal, rVal] as const);
}

/** Partial or full options for `MidSideImagerConfig`. */
export interface MidSideImagerConfigOptions {
  readonly width?: number;
  readonly monoBelowHz?: number | null;
}

const validMidSideImagerConfigs = new WeakSet<MidSideImagerConfig>();

/** Validated, frozen configuration for `MidSideImager`. */
export class MidSideImagerConfig {
  readonly width: number;
  readonly monoBelowHz: number | null;

  constructor(options: MidSideImagerConfigOptions = {}) {
    const rec = assertPlainRecord(
      options,
      "config",
      "must be a MidSideImagerConfig",
      (v) =>
        v instanceof MidSideImagerConfig && validMidSideImagerConfigs.has(v),
    );
    const rawWidth = readOwnProp(rec, "width");
    const rawMono = readOwnProp(rec, "monoBelowHz");
    this.width = validateRange(
      "width",
      rawWidth === undefined ? 1.0 : rawWidth,
      MIN_MS_WIDTH,
      MAX_MS_WIDTH,
    );
    if (rawMono === undefined || rawMono === null) {
      this.monoBelowHz = null;
    } else {
      this.monoBelowHz = validateFinite("mono_below_hz", rawMono);
    }
    Object.freeze(this);
    validMidSideImagerConfigs.add(this);
  }
}

function validateMsConfig(
  sr: number,
  config: unknown,
): {
  readonly cleanCfg: MidSideImagerConfig;
  readonly xover: readonly [BiquadCoeffs, BiquadCoeffs] | null;
} {
  const rawCfg =
    config instanceof MidSideImagerConfig &&
    validMidSideImagerConfigs.has(config)
      ? config
      : new MidSideImagerConfig(config as MidSideImagerConfigOptions);
  if (rawCfg.monoBelowHz === null) {
    return { cleanCfg: rawCfg, xover: null };
  }
  const maxHz = MAX_CROSSOVER_NYQUIST_RATIO * sr;
  const f = validateRange(
    "mono_below_hz",
    rawCfg.monoBelowHz,
    MIN_CROSSOVER_HZ,
    maxHz,
  );
  const trio = designButterworthTrio(sr, f);
  return {
    cleanCfg: new MidSideImagerConfig({
      width: rawCfg.width,
      monoBelowHz: f,
    }),
    xover: Object.freeze([trio[1], trio[2]] as const),
  };
}

const validMidSideImagers = new WeakSet<MidSideImager>();

/** Stereo Mid-Side Imager with optional LR4 mono-bass crossover (`AUD05`). */
export class MidSideImager {
  private readonly _sampleRateHz: number;
  private _config: MidSideImagerConfig;
  private _monoXover: readonly [BiquadCoeffs, BiquadCoeffs] | null;
  private _sideHpState: [BiquadState, BiquadState] = [
    new BiquadState(),
    new BiquadState(),
  ];
  private _midApState: BiquadState = new BiquadState();

  constructor(
    sampleRateHz: number,
    config: MidSideImagerConfig | MidSideImagerConfigOptions = {},
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const validated = validateMsConfig(sr, config);
    this._sampleRateHz = sr;
    this._config = validated.cleanCfg;
    this._monoXover = validated.xover;
    validMidSideImagers.add(this);
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this._sampleRateHz;
  }

  /** Current validated, frozen configuration. */
  config(): MidSideImagerConfig {
    return this._config;
  }

  /** Return an independent deep copy of this imager. */
  clone(): MidSideImager {
    const copy = new MidSideImager(this._sampleRateHz, this._config);
    copy._sideHpState = [
      this._sideHpState[0].clone(),
      this._sideHpState[1].clone(),
    ];
    copy._midApState = this._midApState.clone();
    return copy;
  }

  /** Structural equality comparison. */
  equals(other: unknown): boolean {
    if (
      !(this instanceof MidSideImager) ||
      !validMidSideImagers.has(this) ||
      !(other instanceof MidSideImager) ||
      !validMidSideImagers.has(other)
    ) {
      return false;
    }
    return (
      this._sampleRateHz === other._sampleRateHz &&
      this._config.width === other._config.width &&
      this._config.monoBelowHz === other._config.monoBelowHz &&
      this._sideHpState[0].equals(other._sideHpState[0]) &&
      this._sideHpState[1].equals(other._sideHpState[1]) &&
      this._midApState.equals(other._midApState)
    );
  }

  /** Atomically update configuration (leaving filter state untouched on error). */
  setConfig(config: MidSideImagerConfig | MidSideImagerConfigOptions): void {
    const validated = validateMsConfig(this._sampleRateHz, config);
    if (validated.cleanCfg.monoBelowHz !== this._config.monoBelowHz) {
      this._sideHpState = [new BiquadState(), new BiquadState()];
      this._midApState = new BiquadState();
    }
    this._config = validated.cleanCfg;
    this._monoXover = validated.xover;
    validMidSideImagers.add(this);
  }

  /** Reset internal mono-bass filter memory. */
  reset(): void {
    this._sideHpState[0].reset();
    this._sideHpState[1].reset();
    this._midApState.reset();
  }

  /** Process a stereo `[L, R]` block in-place. */
  processBlock(channels: readonly MutableAudioChannel[]): void {
    this.processBlockWithBudget(channels, WorkBudget.defaultMax());
  }

  /** Process a stereo `[L, R]` block in-place against `WorkBudget`. */
  processBlockWithBudget(
    channels: readonly MutableAudioChannel[],
    budget: WorkBudget,
  ): void {
    assertWorkBudget(budget);
    const shape = validateMutableBlockShape(2, channels);
    const frames = shape.frames;
    checkAndChargeBlockBudget(budget, 2, frames, BigInt(frames));

    const { staged, originals } = snapshotMutableBlock(
      shape.rawChannels,
      frames,
    );
    if (this._config.width === 1.0 && this._monoXover === null) {
      budget.charge(frames);
      writeBackBlockInplace(shape.rawChannels, staged, originals);
      return;
    }

    const trial = this.clone();
    const stagedL = staged[0];
    const stagedR = staged[1];
    const width = trial._config.width;

    for (let f = 0; f < frames; f++) {
      budget.charge(1);
      const lVal = stagedL[f];
      const rVal = stagedR[f];
      const mRaw = (lVal + rVal) * 0.5;
      const sRaw = (lVal - rVal) * 0.5;
      let m: number;
      let sFiltered: number;
      if (trial._monoXover !== null) {
        const hp = trial._monoXover[0];
        const ap = trial._monoXover[1];
        m = trial._midApState.processTrusted(ap, mRaw);
        const s1 = trial._sideHpState[0].processTrusted(hp, sRaw);
        sFiltered = trial._sideHpState[1].processTrusted(hp, s1);
      } else {
        m = mRaw;
        sFiltered = sRaw;
      }
      const sScaled = sFiltered * width;
      stagedL[f] = canonicalizeSample(m + sScaled);
      stagedR[f] = canonicalizeSample(m - sScaled);
    }

    writeBackBlockInplace(shape.rawChannels, [stagedL, stagedR], originals);
    this._sideHpState = trial._sideHpState;
    this._midApState = trial._midApState;
  }
}

/** Partial or full options for `AutoDuckConfig`. */
export interface AutoDuckConfigOptions {
  readonly thresholdDb?: number;
  readonly duckDb?: number;
  readonly attackMs?: number;
  readonly releaseMs?: number;
  readonly holdMs?: number;
}

const validAutoDuckConfigs = new WeakSet<AutoDuckConfig>();

/** Validated, frozen configuration for `AutoDuck`. */
export class AutoDuckConfig {
  readonly thresholdDb: number;
  readonly duckDb: number;
  readonly attackMs: number;
  readonly releaseMs: number;
  readonly holdMs: number;

  constructor(options: AutoDuckConfigOptions = {}) {
    const rec = assertPlainRecord(
      options,
      "config",
      "must be an AutoDuckConfig",
      (v) => v instanceof AutoDuckConfig && validAutoDuckConfigs.has(v),
    );
    const rawThresh = readOwnProp(rec, "thresholdDb");
    const rawDuck = readOwnProp(rec, "duckDb");
    const rawAtk = readOwnProp(rec, "attackMs");
    const rawRel = readOwnProp(rec, "releaseMs");
    const rawHold = readOwnProp(rec, "holdMs");

    this.thresholdDb = validateRange(
      "threshold_db",
      rawThresh === undefined ? -24.0 : rawThresh,
      MIN_THRESHOLD_DB,
      MAX_THRESHOLD_DB,
    );
    this.duckDb = validateRange(
      "duck_db",
      rawDuck === undefined ? 12.0 : rawDuck,
      MIN_DUCK_DB,
      MAX_DUCK_DB,
    );
    this.attackMs = validatePositiveNonzero(
      "attack_ms",
      rawAtk === undefined ? 5.0 : rawAtk,
      SUBNORMAL_THRESHOLD,
      MAX_ATTACK_MS,
    );
    this.releaseMs = validatePositiveNonzero(
      "release_ms",
      rawRel === undefined ? 150.0 : rawRel,
      SUBNORMAL_THRESHOLD,
      MAX_RELEASE_MS,
    );
    this.holdMs = validateRange(
      "hold_ms",
      rawHold === undefined ? 20.0 : rawHold,
      0.0,
      MAX_HOLD_MS,
    );
    Object.freeze(this);
    validAutoDuckConfigs.add(this);
  }
}

/** Frozen telemetry returned by `AutoDuck.processBlock`. */
export class AutoDuckTelemetry {
  readonly maxAttenuationDb: number;
  readonly sidechainPeak: number;

  constructor(maxAttenuationDb: number, sidechainPeak: number) {
    this.maxAttenuationDb = validateFinite(
      "max_attenuation_db",
      maxAttenuationDb,
    );
    this.sidechainPeak = validateFinite("sidechain_peak", sidechainPeak);
    Object.freeze(this);
  }
}

function validateDuckConfig(
  sr: number,
  config: unknown,
): {
  readonly cleanCfg: AutoDuckConfig;
  readonly attackCoeff: number;
  readonly releaseCoeff: number;
  readonly holdFrames: number;
} {
  const cleanCfg =
    config instanceof AutoDuckConfig && validAutoDuckConfigs.has(config)
      ? config
      : new AutoDuckConfig(config as AutoDuckConfigOptions);
  const holdFrames = msToSamples(
    "hold_ms",
    cleanCfg.holdMs,
    MAX_HOLD_MS,
    sr,
  );
  return {
    cleanCfg,
    attackCoeff: timeConstantCoeff(cleanCfg.attackMs, sr),
    releaseCoeff: timeConstantCoeff(cleanCfg.releaseMs, sr),
    holdFrames,
  };
}

const validAutoDucks = new WeakSet<AutoDuck>();

/** Sidechain-triggered Auto-Duck envelope follower (`AUD05`). */
export class AutoDuck {
  private readonly _sampleRateHz: number;
  private readonly _channels: number;
  private _config: AutoDuckConfig;
  private _attackCoeff: number;
  private _releaseCoeff: number;
  private _holdFrames: number;
  private _holdRemaining = 0;
  private _envelopeDb = 0.0;

  constructor(
    sampleRateHz: number,
    channels: number,
    config: AutoDuckConfig | AutoDuckConfigOptions = {},
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const validated = validateDuckConfig(sr, config);
    this._sampleRateHz = sr;
    this._channels = ch;
    this._config = validated.cleanCfg;
    this._attackCoeff = validated.attackCoeff;
    this._releaseCoeff = validated.releaseCoeff;
    this._holdFrames = validated.holdFrames;
    validAutoDucks.add(this);
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this._sampleRateHz;
  }

  /** Configured target bed channel count. */
  channels(): number {
    return this._channels;
  }

  /** Current validated, frozen configuration. */
  config(): AutoDuckConfig {
    return this._config;
  }

  /** Hold duration converted to discrete frames. */
  holdFrames(): number {
    return this._holdFrames;
  }

  /** Return an independent deep copy of this processor. */
  clone(): AutoDuck {
    const copy = new AutoDuck(this._sampleRateHz, this._channels, this._config);
    copy._holdRemaining = this._holdRemaining;
    copy._envelopeDb = this._envelopeDb;
    return copy;
  }

  /** Structural equality comparison. */
  equals(other: unknown): boolean {
    if (
      !(this instanceof AutoDuck) ||
      !validAutoDucks.has(this) ||
      !(other instanceof AutoDuck) ||
      !validAutoDucks.has(other)
    ) {
      return false;
    }
    return (
      this._sampleRateHz === other._sampleRateHz &&
      this._channels === other._channels &&
      this._config.thresholdDb === other._config.thresholdDb &&
      this._config.duckDb === other._config.duckDb &&
      this._config.attackMs === other._config.attackMs &&
      this._config.releaseMs === other._config.releaseMs &&
      this._config.holdMs === other._config.holdMs &&
      this._holdFrames === other._holdFrames &&
      this._holdRemaining === other._holdRemaining &&
      this._envelopeDb === other._envelopeDb
    );
  }

  /** Atomically update configuration. */
  setConfig(config: AutoDuckConfig | AutoDuckConfigOptions): void {
    const validated = validateDuckConfig(this._sampleRateHz, config);
    this._config = validated.cleanCfg;
    this._attackCoeff = validated.attackCoeff;
    this._releaseCoeff = validated.releaseCoeff;
    this._holdFrames = validated.holdFrames;
    this._holdRemaining = Math.min(this._holdRemaining, validated.holdFrames);
  }

  /** Reset hold timer and attenuation envelope to idle `0.0 dB`. */
  reset(): void {
    this._holdRemaining = 0;
    this._envelopeDb = 0.0;
  }

  /** Process `target` bed in-place driven by external `sidechain`. */
  processBlock(
    target: readonly MutableAudioChannel[],
    sidechain: readonly ReadonlyAudioChannel[],
  ): AutoDuckTelemetry {
    return this.processBlockWithBudget(
      target,
      sidechain,
      WorkBudget.defaultMax(),
    );
  }

  /** Process `target` bed in-place against a shared `WorkBudget`. */
  processBlockWithBudget(
    target: readonly MutableAudioChannel[],
    sidechain: readonly ReadonlyAudioChannel[],
    budget: WorkBudget,
  ): AutoDuckTelemetry {
    assertWorkBudget(budget);
    const targetShape = validateMutableBlockShape(this._channels, target);
    const frames = targetShape.frames;
    const scShape = validateReadonlyBlockShape(null, frames, sidechain);
    const scCh = scShape.channels;

    const totalCh = this._channels + scCh;
    const innerEst = BigInt(totalCh) * BigInt(frames);
    checkAndChargeBlockBudget(budget, this._channels, frames, innerEst);

    const { staged, originals } = snapshotMutableBlock(
      targetShape.rawChannels,
      frames,
    );
    const scClean = snapshotReadonlyBlock(scShape.rawChannels, frames);

    const trial = this.clone();
    let maxAttenuationDb = 0.0;
    let sidechainPeak = 0.0;

    for (let f = 0; f < frames; f++) {
      budget.charge(totalCh);
      let scFramePeak = 0.0;
      for (let s = 0; s < scCh; s++) {
        const a = Math.abs(scClean[s][f]);
        if (a > scFramePeak) scFramePeak = a;
      }
      if (scFramePeak > sidechainPeak) sidechainPeak = scFramePeak;

      const scDb = linearToDbFloored(scFramePeak);
      let targetAttenDb: number;
      if (scDb > trial._config.thresholdDb) {
        trial._holdRemaining = trial._holdFrames;
        targetAttenDb = -trial._config.duckDb;
      } else if (trial._holdRemaining > 0) {
        trial._holdRemaining -= 1;
        targetAttenDb = -trial._config.duckDb;
      } else {
        targetAttenDb = 0.0;
      }

      const coeff =
        targetAttenDb < trial._envelopeDb
          ? trial._attackCoeff
          : trial._releaseCoeff;
      trial._envelopeDb = flushDenormalUnchecked(
        coeff * trial._envelopeDb + (1.0 - coeff) * targetAttenDb,
      );
      if (trial._envelopeDb < maxAttenuationDb) {
        maxAttenuationDb = trial._envelopeDb;
      }

      const linGain = dbToLinear(trial._envelopeDb);
      for (let c = 0; c < this._channels; c++) {
        staged[c][f] = canonicalizeSample(staged[c][f] * linGain);
      }
    }

    writeBackBlockInplace(targetShape.rawChannels, staged, originals);
    this._holdRemaining = trial._holdRemaining;
    this._envelopeDb = trial._envelopeDb;

    return new AutoDuckTelemetry(
      flushDenormalUnchecked(maxAttenuationDb),
      flushDenormalUnchecked(sidechainPeak),
    );
  }
}
