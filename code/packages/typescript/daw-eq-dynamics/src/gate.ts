/**
 * Noise Gate / Downward Expander with hysteresis, attack/hold/release state
 * machine, attenuation floor/range dB, and optional external sidechain (`DAW05`).
 *
 * ## Literate Design Overview
 *
 * ```
 *   Closed ──(level >= thresholdDb)──────────────────► Open
 *     ▲                                                 │
 *     │ (holdRemaining == 0)                            │ (level < closeThresholdDb)
 *     │                                                 ▼
 *   Hold ◄──────────────────────────────────────────────┘
 *     │
 *     └──(level >= closeThresholdDb)───────────────────► Open
 * ```
 *
 * Where `closeThresholdDb = thresholdDb - hysteresisDb`. When `Closed`,
 * downward expansion applies `(ratio - 1) * (levelDb - refThresholdDb)` clamped
 * inside `[floorDb, 0.0]`.
 */

import {
  MAX_ATTACK_MS,
  MAX_GATE_FLOOR_DB,
  MAX_HOLD_MS,
  MAX_HYSTERESIS_DB,
  MAX_RATIO,
  MAX_RELEASE_MS,
  MIN_GAIN_DB,
  MIN_GATE_FLOOR_DB,
  MIN_HYSTERESIS_DB,
  MIN_RATIO,
  MIN_THRESHOLD_DB,
  NonFiniteOutputError,
  dbToLinear,
  flushDenormalUnchecked,
  linearToDbFloored,
  msToSamples,
  readOwn,
  timeConstantCoeff,
  validateBoolean,
  validateChannels,
  validateConfigObject,
  validateMutableAudioBlock,
  validatePositiveNonzero,
  validateRange,
  validateSampleRate,
  validateSidechainBlock,
} from "./error.js";

/** Operational phase of a `NoiseGate` detector channel. */
export const GateState = Object.freeze({
  /** Gate is attenuated according to the downward expansion ratio and floor. */
  Closed: "Closed",
  /** Signal exceeded `thresholdDb`; gate is open with hold counter refreshed. */
  Open: "Open",
  /** Signal dropped below `thresholdDb - hysteresisDb`; holding open until `holdMs` elapses. */
  Hold: "Hold",
} as const);

export type GateState = (typeof GateState)[keyof typeof GateState];

/** Configuration for `NoiseGate`. */
export interface NoiseGateConfig {
  /** Open threshold in dBFS (`[-120.0, 0.0]`). */
  thresholdDb: number;
  /** Downward expansion ratio below threshold (`1.0..=100.0`; `0.0` rejected as `ZeroDivisionError`). */
  ratio: number;
  /** Hysteresis in dB (`0.0..=24.0`): close threshold is `thresholdDb - hysteresisDb`. */
  hysteresisDb: number;
  /** Attack time in ms (`0.0..=5000.0`) when opening. */
  attackMs: number;
  /** Minimum hold duration in ms (`0.0..=10000.0`) before closing. */
  holdMs: number;
  /** Release time in ms (`0.0..=10000.0`) when closing. */
  releaseMs: number;
  /** Maximum attenuation floor / range in dB (`[-120.0, 0.0]`). */
  floorDb: number;
  /** Link detector across all channels (`true` = shared max-linked gate). */
  linkChannels: boolean;
}

/** Return a fresh default `NoiseGateConfig`. */
export function defaultNoiseGateConfig(): NoiseGateConfig {
  return {
    thresholdDb: -40.0,
    ratio: 10.0,
    hysteresisDb: 4.0,
    attackMs: 1.0,
    holdMs: 50.0,
    releaseMs: 100.0,
    floorDb: -80.0,
    linkChannels: true,
  };
}

/** Telemetry emitted by `NoiseGate.processBlock` / `NoiseGate.processBlockWithSidechain`. */
export interface GateTelemetry {
  /** Final gate state (channel 0 when unlinked, shared detector when linked). */
  readonly state: GateState;
  /** Minimum gain applied during the block in dB (`[floorDb, 0.0]`). */
  readonly minGainDb: number;
  /** Peak detector level observed during the block in dBFS. */
  readonly peakDetectorDb: number;
}

interface GateChannel {
  state: GateState;
  holdRemaining: number;
  gainDb: number;
}

interface ValidatedGate {
  config: NoiseGateConfig;
  closeThresholdDb: number;
  attackCoeff: number;
  releaseCoeff: number;
  holdSamples: number;
}

function clampRange(x: number, lo: number, hi: number): number {
  if (x <= lo) return lo;
  if (x >= hi) return hi;
  return x;
}

function expanderGainDb(
  levelDb: number,
  thresholdDb: number,
  ratio: number,
  floorDb: number,
): number {
  const diff = levelDb - thresholdDb;
  if (diff >= 0.0) {
    return 0.0;
  }
  return clampRange((ratio - 1.0) * diff, floorDb, 0.0);
}

function validateGateConfig(sampleRateHz: number, rawConfig: unknown): ValidatedGate {
  validateConfigObject("NoiseGateConfig", rawConfig);
  const cfg = rawConfig as object;

  const thresholdDb = validateRange(
    "threshold_db",
    readOwn(cfg, "thresholdDb"),
    MIN_THRESHOLD_DB,
    0.0,
  );
  const ratio = validatePositiveNonzero("ratio", readOwn(cfg, "ratio"), MIN_RATIO, MAX_RATIO);
  const hysteresisDb = validateRange(
    "hysteresis_db",
    readOwn(cfg, "hysteresisDb"),
    MIN_HYSTERESIS_DB,
    MAX_HYSTERESIS_DB,
  );
  const attackMs = validateRange("attack_ms", readOwn(cfg, "attackMs"), 0.0, MAX_ATTACK_MS);
  const holdMs = validateRange("hold_ms", readOwn(cfg, "holdMs"), 0.0, MAX_HOLD_MS);
  const releaseMs = validateRange("release_ms", readOwn(cfg, "releaseMs"), 0.0, MAX_RELEASE_MS);
  const floorDb = validateRange(
    "floor_db",
    readOwn(cfg, "floorDb"),
    MIN_GATE_FLOOR_DB,
    MAX_GATE_FLOOR_DB,
  );
  const linkChannels = validateBoolean("link_channels", readOwn(cfg, "linkChannels"));

  const closeThresholdDb = thresholdDb - hysteresisDb;
  const attackCoeff = timeConstantCoeff(attackMs, sampleRateHz);
  const releaseCoeff = timeConstantCoeff(releaseMs, sampleRateHz);
  const holdSamples = msToSamples("hold_ms", holdMs, MAX_HOLD_MS, sampleRateHz);

  return {
    config: {
      thresholdDb,
      ratio,
      hysteresisDb,
      attackMs,
      holdMs,
      releaseMs,
      floorDb,
      linkChannels,
    },
    closeThresholdDb,
    attackCoeff,
    releaseCoeff,
    holdSamples,
  };
}

/**
 * Noise Gate / Downward Expander (`DAW05`).
 */
export class NoiseGate {
  readonly #sampleRateHz: number;
  readonly #channels: number;
  #config: NoiseGateConfig;
  #closeThresholdDb: number;
  #attackCoeff: number;
  #releaseCoeff: number;
  #holdSamples: number;
  #detectors: GateChannel[];

  /**
   * Construct a validated `NoiseGate` for `channels` at `sampleRateHz`.
   */
  constructor(
    sampleRateHz: number,
    channels: number,
    config: NoiseGateConfig = defaultNoiseGateConfig(),
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const validated = validateGateConfig(sr, config);

    this.#sampleRateHz = sr;
    this.#channels = ch;
    this.#config = validated.config;
    this.#closeThresholdDb = validated.closeThresholdDb;
    this.#attackCoeff = validated.attackCoeff;
    this.#releaseCoeff = validated.releaseCoeff;
    this.#holdSamples = validated.holdSamples;
    this.#detectors = Array.from({ length: ch }, () => ({
      state: GateState.Closed,
      holdRemaining: 0,
      gainDb: validated.config.floorDb,
    }));
  }

  /** Configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Configured channel count. */
  get channels(): number {
    return this.#channels;
  }

  /** Current validated configuration copy. */
  get config(): NoiseGateConfig {
    return { ...this.#config };
  }

  /** Close threshold (`thresholdDb - hysteresisDb`). */
  get closeThresholdDb(): number {
    return this.#closeThresholdDb;
  }

  /** Current gate state for channel `0` (or shared detector when `linkChannels` is true). */
  get state(): GateState {
    return this.#detectors[0].state;
  }

  /**
   * Atomically update gate configuration (leaves state untouched on error).
   */
  setConfig(config: NoiseGateConfig): void {
    const validated = validateGateConfig(this.#sampleRateHz, config);
    this.#config = validated.config;
    this.#closeThresholdDb = validated.closeThresholdDb;
    this.#attackCoeff = validated.attackCoeff;
    this.#releaseCoeff = validated.releaseCoeff;
    this.#holdSamples = validated.holdSamples;
    for (let i = 0; i < this.#detectors.length; i++) {
      const det = this.#detectors[i];
      det.gainDb = clampRange(det.gainDb, this.#config.floorDb, 0.0);
      det.holdRemaining = Math.min(det.holdRemaining, this.#holdSamples);
    }
  }

  /** Reset gate detectors to closed state at `floorDb`. */
  reset(): void {
    for (let i = 0; i < this.#detectors.length; i++) {
      const det = this.#detectors[i];
      det.state = GateState.Closed;
      det.holdRemaining = 0;
      det.gainDb = this.#config.floorDb;
    }
  }

  /** Deep-clone this `NoiseGate` including all detector states and hold counters. */
  clone(): NoiseGate {
    const copy = new NoiseGate(this.#sampleRateHz, this.#channels, this.#config);
    copy.#detectors = this.#detectors.map((det) => ({
      state: det.state,
      holdRemaining: det.holdRemaining,
      gainDb: det.gainDb,
    }));
    return copy;
  }

  /** Process `channels` in-place using self-keyed detection. */
  processBlock(channels: Float64Array[]): GateTelemetry {
    return this.processBlockWithSidechain(channels, undefined);
  }

  /**
   * Process `channels` in-place with optional external `sidechain` (transactional).
   */
  processBlockWithSidechain(
    channels: Float64Array[],
    sidechain?: readonly Float64Array[],
  ): GateTelemetry {
    const frames = validateMutableAudioBlock(this.#channels, channels);
    if (sidechain !== undefined) {
      validateSidechainBlock(this.#channels, frames, channels, sidechain);
    }

    const trial = this.clone();
    const stagedOut: Float64Array[] = [];
    for (let c = 0; c < this.#channels; c++) {
      stagedOut.push(new Float64Array(channels[c]));
    }
    const tel = trial.#processBlockStaged(stagedOut, frames, sidechain);
    this.#detectors = trial.#detectors;
    for (let c = 0; c < this.#channels; c++) {
      channels[c].set(stagedOut[c]);
    }
    return tel;
  }

  #processBlockStaged(
    channels: Float64Array[],
    frames: number,
    sidechain: readonly Float64Array[] | undefined,
  ): GateTelemetry {
    let minGainDb = 0.0;
    let peakDetectorAmp = 0.0;
    const scCount = sidechain !== undefined ? sidechain.length : this.#channels;

    for (let f = 0; f < frames; f++) {
      if (this.#config.linkChannels) {
        let amp = 0.0;
        for (let c = 0; c < scCount; c++) {
          const s =
            sidechain !== undefined
              ? flushDenormalUnchecked(sidechain[c][f])
              : flushDenormalUnchecked(channels[c][f]);
          const a = Math.abs(s);
          if (a > amp) {
            amp = a;
          }
        }
        if (amp > peakDetectorAmp) {
          peakDetectorAmp = amp;
        }

        const gainDb = this.#stepDetector(0, amp);
        if (gainDb < minGainDb) {
          minGainDb = gainDb;
        }
        const linGain = dbToLinear(gainDb);
        for (let ch = 0; ch < this.#channels; ch++) {
          const inS = flushDenormalUnchecked(channels[ch][f]);
          const out = inS * linGain;
          if (!Number.isFinite(out)) {
            throw new NonFiniteOutputError();
          }
          channels[ch][f] = flushDenormalUnchecked(out);
        }
      } else {
        for (let ch = 0; ch < this.#channels; ch++) {
          const inS = flushDenormalUnchecked(channels[ch][f]);
          let scS: number;
          if (sidechain !== undefined) {
            const idx = sidechain.length === 1 ? 0 : ch;
            scS = flushDenormalUnchecked(sidechain[idx][f]);
          } else {
            scS = inS;
          }
          const amp = Math.abs(scS);
          if (amp > peakDetectorAmp) {
            peakDetectorAmp = amp;
          }

          const gainDb = this.#stepDetector(ch, amp);
          if (gainDb < minGainDb) {
            minGainDb = gainDb;
          }
          const linGain = dbToLinear(gainDb);
          const out = inS * linGain;
          if (!Number.isFinite(out)) {
            throw new NonFiniteOutputError();
          }
          channels[ch][f] = flushDenormalUnchecked(out);
        }
      }
    }

    return Object.freeze({
      state: this.#detectors[0].state,
      minGainDb: flushDenormalUnchecked(minGainDb),
      peakDetectorDb: linearToDbFloored(peakDetectorAmp, MIN_GAIN_DB),
    });
  }

  #stepDetector(ch: number, amp: number): number {
    const levelDb = amp <= 0.0 ? -240.0 : Math.max(20.0 * Math.log10(amp), -240.0);
    if (!Number.isFinite(levelDb)) {
      throw new NonFiniteOutputError();
    }

    const det = this.#detectors[ch];
    let targetGainDb: number;

    switch (det.state) {
      case GateState.Open:
        if (levelDb >= this.#closeThresholdDb) {
          det.holdRemaining = this.#holdSamples;
          targetGainDb = 0.0;
        } else if (det.holdRemaining > 0) {
          det.state = GateState.Hold;
          det.holdRemaining -= 1;
          targetGainDb = 0.0;
        } else {
          det.state = GateState.Closed;
          targetGainDb = expanderGainDb(
            levelDb,
            this.#closeThresholdDb,
            this.#config.ratio,
            this.#config.floorDb,
          );
        }
        break;
      case GateState.Hold:
        if (levelDb >= this.#closeThresholdDb) {
          det.state = GateState.Open;
          det.holdRemaining = this.#holdSamples;
          targetGainDb = 0.0;
        } else if (det.holdRemaining > 0) {
          det.holdRemaining -= 1;
          targetGainDb = 0.0;
        } else {
          det.state = GateState.Closed;
          targetGainDb = expanderGainDb(
            levelDb,
            this.#closeThresholdDb,
            this.#config.ratio,
            this.#config.floorDb,
          );
        }
        break;
      case GateState.Closed:
        if (levelDb >= this.#config.thresholdDb) {
          det.state = GateState.Open;
          det.holdRemaining = this.#holdSamples;
          targetGainDb = 0.0;
        } else {
          targetGainDb = expanderGainDb(
            levelDb,
            this.#config.thresholdDb,
            this.#config.ratio,
            this.#config.floorDb,
          );
        }
        break;
    }

    const coeff = targetGainDb > det.gainDb ? this.#attackCoeff : this.#releaseCoeff;
    const nextGain = clampRange(
      flushDenormalUnchecked(coeff * det.gainDb + (1.0 - coeff) * targetGainDb),
      this.#config.floorDb,
      0.0,
    );
    det.gainDb = nextGain;
    return nextGain;
  }
}
