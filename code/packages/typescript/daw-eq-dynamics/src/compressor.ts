/**
 * VCA / RMS Compressor with C1-continuous soft knee, optional external sidechain,
 * bounded lookahead (`0.0..=50.0 ms`), and multichannel linked/unlinked detection (`DAW05`).
 *
 * ## Literate Design Overview
 *
 * ```
 *   sidechain (or main) ─► [ Peak |x| or Scaled EMA RMS ] ─► soft-knee GR (dB <= 0)
 *                                                                   │
 *   main ─► [ lookahead delay (0..=50 ms) ] ─────────────► * 10^((gr + makeup) / 20)
 * ```
 *
 * - **Detection**: `DetectionMode.Peak` takes instantaneous `|x|`; `DetectionMode.Rms`
 *   maintains an overflow-safe `ScaledPower` exponential moving average over
 *   `rmsWindowMs` (`[0.1, 500.0] ms`), so huge finite inputs (`1e250`) never
 *   overflow `x^2` or wedge the detector.
 * - **Soft Knee**: C1-continuous quadratic transition over `[T - W/2, T + W/2]`.
 * - **Atomicity**: `processBlock` validates shapes, aliasing, and all audio/sidechain
 *   samples, then executes on staged copies so any error leaves state and buffers untouched.
 */

import {
  InvalidInputError,
  MAX_ATTACK_MS,
  MAX_KNEE_DB,
  MAX_LOOKAHEAD_MS,
  MAX_MAKEUP_DB,
  MAX_RATIO,
  MAX_RELEASE_MS,
  MAX_RMS_WINDOW_MS,
  MAX_THRESHOLD_DB,
  MIN_GAIN_DB,
  MIN_KNEE_DB,
  MIN_MAKEUP_DB,
  MIN_RATIO,
  MIN_RMS_WINDOW_MS,
  MIN_THRESHOLD_DB,
  NonFiniteOutputError,
  OutOfRangeError,
  ScaledPower,
  ScaledSqAccum,
  dbToLinear,
  flushDenormalUnchecked,
  linearToDbFloored,
  msToSamples,
  readOwn,
  safeFormatValue,
  timeConstantCoeff,
  validateBoolean,
  validateChannels,
  validateConfigObject,
  validateFinite,
  validateMutableAudioBlock,
  validatePositiveNonzero,
  validateRange,
  validateSampleRate,
  validateSidechainBlock,
} from "./error.js";

/** Level-detection mode for `Compressor`. */
export const DetectionMode = Object.freeze({
  /** Instantaneous peak (`|x|`) detection (classic VCA peak). */
  Peak: "Peak",
  /** Exponential root-mean-square (`sqrt(mean(x^2))`) power detection. */
  Rms: "Rms",
} as const);

export type DetectionMode = (typeof DetectionMode)[keyof typeof DetectionMode];

const VALID_DETECTION_MODES = new Set<string>(Object.values(DetectionMode));

/** Configuration for `Compressor`. */
export interface CompressorConfig {
  /** Peak or RMS detector mode. */
  mode: DetectionMode;
  /** Compression threshold in dBFS (`[-120.0, 24.0]`). */
  thresholdDb: number;
  /** Compression ratio (`1.0..=100.0`; `0.0` rejected as `ZeroDivisionError`). */
  ratio: number;
  /** C1-continuous soft-knee width in dB (`0.0..=48.0`; `0.0` = hard knee). */
  kneeDb: number;
  /** Envelope attack time in ms (`0.0..=5000.0`). */
  attackMs: number;
  /** Envelope release time in ms (`0.0..=10000.0`). */
  releaseMs: number;
  /** Output makeup gain in dB (`-36.0..=36.0`). */
  makeupDb: number;
  /** Lookahead audio delay in ms (`0.0..=50.0`). */
  lookaheadMs: number;
  /** RMS power integration window in ms (`0.1..=500.0`, used in `DetectionMode.Rms`). */
  rmsWindowMs: number;
  /** Stereo/multichannel linked detection (`true` = shared max-linked detector). */
  linkChannels: boolean;
}

/** Return a fresh default `CompressorConfig`. */
export function defaultCompressorConfig(): CompressorConfig {
  return {
    mode: DetectionMode.Peak,
    thresholdDb: -18.0,
    ratio: 4.0,
    kneeDb: 6.0,
    attackMs: 10.0,
    releaseMs: 100.0,
    makeupDb: 0.0,
    lookaheadMs: 0.0,
    rmsWindowMs: 10.0,
    linkChannels: true,
  };
}

/** Telemetry emitted by `Compressor.processBlock`. */
export interface CompressorTelemetry {
  /** Maximum gain reduction applied during the block in dB (`<= 0.0`). */
  readonly maxGainReductionDb: number;
  /** Peak detector level observed during the block in dBFS. */
  readonly peakDetectorDb: number;
}

interface ValidatedCompressor {
  config: CompressorConfig;
  attackCoeff: number;
  releaseCoeff: number;
  rmsCoeff: number;
  makeupLinear: number;
  lookaheadFrames: number;
}

function validateCompressorConfig(
  sampleRateHz: number,
  rawConfig: unknown,
): ValidatedCompressor {
  validateConfigObject("CompressorConfig", rawConfig);
  const cfg = rawConfig as object;

  const rawMode = readOwn(cfg, "mode");
  if (typeof rawMode !== "string" || !VALID_DETECTION_MODES.has(rawMode)) {
    throw new InvalidInputError(`invalid DetectionMode: ${safeFormatValue(rawMode)}`);
  }
  const mode = rawMode as DetectionMode;

  const thresholdDb = validateRange(
    "threshold_db",
    readOwn(cfg, "thresholdDb"),
    MIN_THRESHOLD_DB,
    MAX_THRESHOLD_DB,
  );
  const ratio = validatePositiveNonzero("ratio", readOwn(cfg, "ratio"), MIN_RATIO, MAX_RATIO);
  const kneeDb = validateRange("knee_db", readOwn(cfg, "kneeDb"), MIN_KNEE_DB, MAX_KNEE_DB);
  const attackMs = validateRange("attack_ms", readOwn(cfg, "attackMs"), 0.0, MAX_ATTACK_MS);
  const releaseMs = validateRange("release_ms", readOwn(cfg, "releaseMs"), 0.0, MAX_RELEASE_MS);
  const makeupDb = validateRange("makeup_db", readOwn(cfg, "makeupDb"), MIN_MAKEUP_DB, MAX_MAKEUP_DB);
  const lookaheadMs = validateRange(
    "lookahead_ms",
    readOwn(cfg, "lookaheadMs"),
    0.0,
    MAX_LOOKAHEAD_MS,
  );
  const rmsWindowMs = validatePositiveNonzero(
    "rms_window_ms",
    readOwn(cfg, "rmsWindowMs"),
    MIN_RMS_WINDOW_MS,
    MAX_RMS_WINDOW_MS,
  );
  const linkChannels = validateBoolean("link_channels", readOwn(cfg, "linkChannels"));

  const lookaheadFrames = msToSamples("lookahead_ms", lookaheadMs, MAX_LOOKAHEAD_MS, sampleRateHz);
  const attackCoeff = timeConstantCoeff(attackMs, sampleRateHz);
  const releaseCoeff = timeConstantCoeff(releaseMs, sampleRateHz);
  const rmsCoeff = timeConstantCoeff(rmsWindowMs, sampleRateHz);
  const makeupLinear = dbToLinear(makeupDb);

  return {
    config: {
      mode,
      thresholdDb,
      ratio,
      kneeDb,
      attackMs,
      releaseMs,
      makeupDb,
      lookaheadMs,
      rmsWindowMs,
      linkChannels,
    },
    attackCoeff,
    releaseCoeff,
    rmsCoeff,
    makeupLinear,
    lookaheadFrames,
  };
}

/**
 * C1-continuous soft-knee gain reduction computation (returns `<= 0.0` dB).
 */
export function softKneeGainReductionDb(
  levelLinear: number,
  thresholdDb: number,
  ratio: number,
  kneeDb: number,
): number {
  const level = validateFinite("level_linear", levelLinear);
  if (level < 0.0) {
    throw new OutOfRangeError("level_linear", `must be >= 0, got ${level}`);
  }
  const thresh = validateRange("threshold_db", thresholdDb, MIN_THRESHOLD_DB, MAX_THRESHOLD_DB);
  const r = validatePositiveNonzero("ratio", ratio, MIN_RATIO, MAX_RATIO);
  const knee = validateRange("knee_db", kneeDb, MIN_KNEE_DB, MAX_KNEE_DB);

  if (level === 0.0) {
    return 0.0;
  }
  const xDb = Math.max(20.0 * Math.log10(level), -240.0);
  const diff = xDb - thresh;
  const invRatioMinusOne = 1.0 / r - 1.0;

  let gr: number;
  if (knee <= 0.0) {
    gr = diff > 0.0 ? invRatioMinusOne * diff : 0.0;
  } else {
    const halfKnee = 0.5 * knee;
    if (diff <= -halfKnee) {
      gr = 0.0;
    } else if (diff >= halfKnee) {
      gr = invRatioMinusOne * diff;
    } else {
      const d = diff + halfKnee;
      gr = (invRatioMinusOne * (d * d)) / (2.0 * knee);
    }
  }

  if (!Number.isFinite(gr)) {
    throw new NonFiniteOutputError();
  }
  return flushDenormalUnchecked(Math.min(gr, 0.0));
}

/**
 * VCA / RMS Compressor (`DAW05`).
 */
export class Compressor {
  readonly #sampleRateHz: number;
  readonly #channels: number;
  #config: CompressorConfig;
  #attackCoeff: number;
  #releaseCoeff: number;
  #rmsCoeff: number;
  #makeupLinear: number;
  #lookaheadFrames: number;
  #delayLines: Float64Array[];
  #delayPos: number;
  #grDb: Float64Array;
  #rmsPower: ScaledPower[];

  /**
   * Construct a validated `Compressor` for `channels` at `sampleRateHz`.
   */
  constructor(
    sampleRateHz: number,
    channels: number,
    config: CompressorConfig = defaultCompressorConfig(),
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const validated = validateCompressorConfig(sr, config);

    this.#sampleRateHz = sr;
    this.#channels = ch;
    this.#config = validated.config;
    this.#attackCoeff = validated.attackCoeff;
    this.#releaseCoeff = validated.releaseCoeff;
    this.#rmsCoeff = validated.rmsCoeff;
    this.#makeupLinear = validated.makeupLinear;
    this.#lookaheadFrames = validated.lookaheadFrames;
    this.#delayLines =
      validated.lookaheadFrames > 0
        ? Array.from({ length: ch }, () => new Float64Array(validated.lookaheadFrames))
        : [];
    this.#delayPos = 0;
    this.#grDb = new Float64Array(ch);
    this.#rmsPower = Array.from({ length: ch }, () => new ScaledPower());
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
  get config(): CompressorConfig {
    return { ...this.#config };
  }

  /** Lookahead delay in discrete sample frames. */
  get lookaheadFrames(): number {
    return this.#lookaheadFrames;
  }

  /**
   * Atomically update configuration (leaves internal state unchanged if invalid).
   */
  setConfig(config: CompressorConfig): void {
    const validated = validateCompressorConfig(this.#sampleRateHz, config);
    if (validated.lookaheadFrames !== this.#lookaheadFrames) {
      this.#delayLines =
        validated.lookaheadFrames > 0
          ? Array.from({ length: this.#channels }, () => new Float64Array(validated.lookaheadFrames))
          : [];
      this.#delayPos = 0;
    }
    this.#config = validated.config;
    this.#attackCoeff = validated.attackCoeff;
    this.#releaseCoeff = validated.releaseCoeff;
    this.#rmsCoeff = validated.rmsCoeff;
    this.#makeupLinear = validated.makeupLinear;
    this.#lookaheadFrames = validated.lookaheadFrames;
  }

  /** Reset delay lines and envelope followers to idle zero state. */
  reset(): void {
    for (let c = 0; c < this.#delayLines.length; c++) {
      this.#delayLines[c].fill(0.0);
    }
    this.#delayPos = 0;
    this.#grDb.fill(0.0);
    for (let c = 0; c < this.#rmsPower.length; c++) {
      this.#rmsPower[c].reset();
    }
  }

  /** Deep-clone this `Compressor` including delay lines and envelope state. */
  clone(): Compressor {
    const copy = new Compressor(this.#sampleRateHz, this.#channels, this.#config);
    copy.#delayLines = this.#delayLines.map((line) => new Float64Array(line));
    copy.#delayPos = this.#delayPos;
    copy.#grDb.set(this.#grDb);
    copy.#rmsPower = this.#rmsPower.map((p) => p.clone());
    return copy;
  }

  /**
   * Process `channels` in-place with optional external `sidechain`.
   *
   * Transactional on error: validates channel counts, aliasing, frame lengths
   * (`<= MAX_BLOCK_FRAMES`), sidechain shapes, and finiteness of every audio/sidechain
   * sample, and only commits state and outputs if all frames succeed without non-finite output.
   */
  processBlock(
    channels: Float64Array[],
    sidechain?: readonly Float64Array[],
  ): CompressorTelemetry {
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
    this.#delayLines = trial.#delayLines;
    this.#delayPos = trial.#delayPos;
    this.#grDb.set(trial.#grDb);
    this.#rmsPower = trial.#rmsPower;
    for (let c = 0; c < this.#channels; c++) {
      channels[c].set(stagedOut[c]);
    }
    return tel;
  }

  #pushPopDelay(ch: number, sample: number): number {
    if (this.#lookaheadFrames === 0) {
      return sample;
    }
    const line = this.#delayLines[ch];
    const pos = this.#delayPos | 0;
    const delayed = line[pos];
    line[this.#delayPos | 0] = sample;
    return delayed;
  }

  #processBlockStaged(
    channels: Float64Array[],
    frames: number,
    sidechain: readonly Float64Array[] | undefined,
  ): CompressorTelemetry {
    let maxGrDb = 0.0;
    let peakDetectorAmp = 0.0;
    const scCount = sidechain !== undefined ? sidechain.length : this.#channels;

    for (let f = 0; f < frames; f++) {
      if (this.#config.linkChannels) {
        let scAmp = 0.0;
        const frameSq = new ScaledSqAccum();
        for (let c = 0; c < scCount; c++) {
          const s =
            sidechain !== undefined
              ? flushDenormalUnchecked(sidechain[c][f])
              : flushDenormalUnchecked(channels[c][f]);
          const a = Math.abs(s);
          if (a > scAmp) {
            scAmp = a;
          }
          frameSq.addSample(s);
        }

        const detLevel =
          this.#config.mode === DetectionMode.Peak
            ? scAmp
            : this.#rmsPower[0].emaStep(this.#rmsCoeff, frameSq.meanPower(scCount));

        if (detLevel > peakDetectorAmp) {
          peakDetectorAmp = detLevel;
        }

        const targetGr = softKneeGainReductionDb(
          detLevel,
          this.#config.thresholdDb,
          this.#config.ratio,
          this.#config.kneeDb,
        );
        const coeff = targetGr < this.#grDb[0] ? this.#attackCoeff : this.#releaseCoeff;
        const gr = Math.min(
          flushDenormalUnchecked(coeff * this.#grDb[0] + (1.0 - coeff) * targetGr),
          0.0,
        );
        this.#grDb[0] = gr;
        if (gr < maxGrDb) {
          maxGrDb = gr;
        }

        const linGain = dbToLinear(gr) * this.#makeupLinear;
        if (!Number.isFinite(linGain)) {
          throw new NonFiniteOutputError();
        }

        for (let ch = 0; ch < this.#channels; ch++) {
          const inS = flushDenormalUnchecked(channels[ch][f]);
          const dry = this.#pushPopDelay(ch, inS);
          const out = dry * linGain;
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
          const scAbs = Math.abs(scS);
          let detLevel: number;
          if (this.#config.mode === DetectionMode.Peak) {
            detLevel = scAbs;
          } else {
            const frameSq = new ScaledSqAccum();
            frameSq.addSample(scS);
            detLevel = this.#rmsPower[ch].emaStep(this.#rmsCoeff, frameSq.meanPower(1));
          }

          if (detLevel > peakDetectorAmp) {
            peakDetectorAmp = detLevel;
          }

          const targetGr = softKneeGainReductionDb(
            detLevel,
            this.#config.thresholdDb,
            this.#config.ratio,
            this.#config.kneeDb,
          );
          const coeff = targetGr < this.#grDb[ch] ? this.#attackCoeff : this.#releaseCoeff;
          const gr = Math.min(
            flushDenormalUnchecked(coeff * this.#grDb[ch] + (1.0 - coeff) * targetGr),
            0.0,
          );
          this.#grDb[ch] = gr;
          if (gr < maxGrDb) {
            maxGrDb = gr;
          }

          const linGain = dbToLinear(gr) * this.#makeupLinear;
          if (!Number.isFinite(linGain)) {
            throw new NonFiniteOutputError();
          }
          const dry = this.#pushPopDelay(ch, inS);
          const out = dry * linGain;
          if (!Number.isFinite(out)) {
            throw new NonFiniteOutputError();
          }
          channels[ch][f] = flushDenormalUnchecked(out);
        }
      }

      if (this.#lookaheadFrames > 0) {
        this.#delayPos = (this.#delayPos + 1) % this.#lookaheadFrames;
      }
    }

    return Object.freeze({
      maxGainReductionDb: flushDenormalUnchecked(maxGrDb),
      peakDetectorDb: linearToDbFloored(peakDetectorAmp, MIN_GAIN_DB),
    });
  }
}
