/**
 * All-Pass Phaser (`Phaser`, `PhaserConfig`).
 *
 * Literate Design Notes:
 * - Cascades `1..=MAX_STAGES` (16) 1st-order bilinear all-pass sections per
 *   channel with Direct-Form-II-like state:
 *     `t = tan(pi * fc / fs)`, `a = (t - 1) / (t + 1)`, `|a| < 1`,
 *     `y = a * x + s_prev`, `s_next = x - a * y`.
 * - Each all-pass stage has unit magnitude response `|H(e^{jw})| == 1` at all
 *   frequencies; combined with `|feedback| <= 0.995`, the closed loop is
 *   provably BIBO stable by the small-gain theorem.
 */

import {
  advancePhase,
  assertOptionalConfigObject,
  convexMix,
  flushDenormal,
  MAX_LFO_RATE_HZ,
  MAX_STAGES,
  OutOfRangeError,
  readOwnProp,
  TAU,
  validateBoundedIntDimension,
  validateChannelBuffers,
  validateChannels,
  validateFeedback,
  validateNyquistFreq,
  validateRange,
  validateSampleRate,
} from "./errors.js";

/** Configuration for `Phaser`. */
export interface PhaserConfig {
  /** Number of cascaded 1st-order all-pass stages (`1..=MAX_STAGES`). */
  stages: number;
  /** Lower LFO sweep break frequency in Hz (`> 0.0`). */
  minFreqHz: number;
  /** Upper LFO sweep break frequency in Hz (`>= minFreqHz`, `< 0.495 * sampleRateHz`). */
  maxFreqHz: number;
  /** LFO sweep rate in Hz (`0.0..=MAX_LFO_RATE_HZ`). */
  rateHz: number;
  /** Outer feedback gain `g` in `[-MAX_FEEDBACK, MAX_FEEDBACK]` (`|g| <= 0.995`). */
  feedback: number;
  /** Stereo LFO phase spread across channels in `[0.0, 1.0]`. */
  phaseSpread: number;
  /** Dry/wet mix in `[0.0, 1.0]` (`0.5` yields classic deep notch cancellation). */
  mix: number;
}

/** Returns a fresh default `PhaserConfig`. */
export function defaultPhaserConfig(): PhaserConfig {
  return {
    stages: 6,
    minFreqHz: 250.0,
    maxFreqHz: 2_400.0,
    rateHz: 0.5,
    feedback: 0.5,
    phaseSpread: 0.25,
    mix: 0.5,
  };
}

interface PhaserChannelState {
  stages: Float64Array;
  prevOut: number;
}

/** Validates `Partial<PhaserConfig>` and returns the resolved configuration. */
function validatePhaserConfig(
  sampleRateHz: number,
  partial?: Partial<PhaserConfig>
): PhaserConfig {
  assertOptionalConfigObject(partial, "PhaserConfig");
  const defaults = defaultPhaserConfig();

  const stages = validateBoundedIntDimension(
    "stages",
    readOwnProp(partial, "stages", defaults.stages),
    "MAX_STAGES",
    MAX_STAGES
  );
  const minFreqHz = validateNyquistFreq(
    "minFreqHz",
    readOwnProp(partial, "minFreqHz", defaults.minFreqHz),
    sampleRateHz
  );
  const maxFreqHz = validateNyquistFreq(
    "maxFreqHz",
    readOwnProp(partial, "maxFreqHz", defaults.maxFreqHz),
    sampleRateHz
  );
  if (minFreqHz > maxFreqHz) {
    throw new OutOfRangeError("minFreqHz", `minFreqHz (${minFreqHz}) > maxFreqHz (${maxFreqHz})`);
  }
  const rateHz = validateRange(
    "rateHz",
    readOwnProp(partial, "rateHz", defaults.rateHz),
    0.0,
    MAX_LFO_RATE_HZ
  );
  const feedback = validateFeedback(
    "feedback",
    readOwnProp(partial, "feedback", defaults.feedback)
  );
  const phaseSpread = validateRange(
    "phaseSpread",
    readOwnProp(partial, "phaseSpread", defaults.phaseSpread),
    0.0,
    1.0
  );
  const mix = validateRange(
    "mix",
    readOwnProp(partial, "mix", defaults.mix),
    0.0,
    1.0
  );

  return Object.freeze({ stages, minFreqHz, maxFreqHz, rateHz, feedback, phaseSpread, mix });
}

const INTERNAL_TOKEN = Symbol("Phaser.internal");

interface PhaserInternalInit {
  sampleRateHz: number;
  channels: number;
  config: PhaserConfig;
  state: PhaserChannelState[];
  lfoPhase: number;
}

/** Cascaded 1st-order All-Pass Phaser processor (DAW06). */
export class Phaser {
  readonly #sampleRateHz: number;
  readonly #channels: number;
  readonly #config: PhaserConfig;
  #state: PhaserChannelState[];
  #lfoPhase: number;

  /** Creates a new `Phaser` processor. */
  constructor(
    sampleRateHz: number,
    channels: number,
    config?: Partial<PhaserConfig>
  ) {
    if ((sampleRateHz as unknown) === INTERNAL_TOKEN) {
      const init = channels as unknown as PhaserInternalInit;
      this.#sampleRateHz = init.sampleRateHz;
      this.#channels = init.channels;
      this.#config = init.config;
      this.#state = init.state;
      this.#lfoPhase = init.lfoPhase;
      return;
    }

    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const resolved = validatePhaserConfig(sr, config);

    this.#sampleRateHz = sr;
    this.#channels = ch;
    this.#config = resolved;
    this.#state = [];
    for (let c = 0; c < ch; c++) {
      this.#state.push({
        stages: new Float64Array(resolved.stages),
        prevOut: 0.0,
      });
    }
    this.#lfoPhase = 0.0;
  }

  /** Resets all all-pass filter states and LFO phase to zero. */
  reset(): void {
    for (const ch of this.#state) {
      ch.stages.fill(0.0);
      ch.prevOut = 0.0;
    }
    this.#lfoPhase = 0.0;
  }

  /** Deep-clones the processor state. */
  clone(): Phaser {
    const init: PhaserInternalInit = {
      sampleRateHz: this.#sampleRateHz,
      channels: this.#channels,
      config: Object.freeze({ ...this.#config }),
      state: this.#state.map((ch) => ({
        stages: new Float64Array(ch.stages),
        prevOut: ch.prevOut,
      })),
      lfoPhase: this.#lfoPhase,
    };
    return new Phaser(
      INTERNAL_TOKEN as unknown as number,
      init as unknown as number
    );
  }

  /** Returns the configured sample rate in Hz. */
  sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Returns the channel count. */
  channels(): number {
    return this.#channels;
  }

  /** Returns a shallow copy of the active configuration. */
  config(): PhaserConfig {
    return { ...this.#config };
  }

  /**
   * Processes a multichannel planar `Float64Array` block in-place (or out-of-place
   * when `output` is provided) with strict transactional error atomicity.
   */
  processBlock(channels: readonly Float64Array[], output?: readonly Float64Array[]): void {
    const frames = validateChannelBuffers(channels, this.#channels, output);
    if (frames === 0) {
      return;
    }

    const nextState: PhaserChannelState[] = this.#state.map((ch) => ({
      stages: new Float64Array(ch.stages),
      prevOut: ch.prevOut,
    }));
    let phase = this.#lfoPhase;
    const stagedOut: Float64Array[] = [];
    for (let c = 0; c < this.#channels; c++) {
      stagedOut.push(new Float64Array(frames));
    }

    const minHz = this.#config.minFreqHz;
    const ratio = this.#config.maxFreqHz / minHz;
    const fb = this.#config.feedback;
    const mix = this.#config.mix;
    const stages = this.#config.stages;

    for (let f = 0; f < frames; f++) {
      for (let c = 0; c < this.#channels; c++) {
        const chState = nextState[c];
        const dry = channels[c][f];
        const chPhase =
          this.#channels > 1
            ? phase + (this.#config.phaseSpread * TAU * c) / this.#channels
            : phase;
        const lfoU = 0.5 * (1.0 + Math.sin(chPhase));
        const fc = minHz * Math.pow(ratio, lfoU);
        const t = Math.tan((Math.PI * fc) / this.#sampleRateHz);
        const a = (t - 1.0) / (t + 1.0);

        let sig = flushDenormal(dry + fb * chState.prevOut);
        for (let s = 0; s < stages; s++) {
          const y = flushDenormal(a * sig + chState.stages[s]);
          chState.stages[s] = flushDenormal(sig - a * y);
          sig = y;
        }
        chState.prevOut = sig;
        stagedOut[c][f] = convexMix(dry, sig, mix);
      }

      phase = advancePhase(phase, this.#config.rateHz, this.#sampleRateHz);
    }

    const outTarget = output === undefined ? channels : output;
    for (let c = 0; c < this.#channels; c++) {
      outTarget[c].set(stagedOut[c]);
    }
    this.#state = nextState;
    this.#lfoPhase = phase;
  }
}
