/**
 * Through-Zero Flanger (`ThroughZeroFlanger`, `ThroughZeroFlangerConfig`).
 *
 * Literate Design Notes:
 * - Maintains dual delay lines per channel: a fixed reference line (`D_ref`)
 *   and an LFO-modulated line (`D_mod(t) = D_ref + D_depth * sin(phi(t))`).
 * - Because `depthMs <= centerDelayMs`, `D_mod(t) >= 0` holds everywhere while
 *   `D_mod(t) - D_ref` crosses smoothly through `0.0` (`< 0`, `== 0`, `> 0`),
 *   producing true through-zero comb sweeps and exact cancellation when
 *   `invert === true` at the zero-crossing instant.
 */

import {
  advancePhase,
  assertOptionalConfigObject,
  clampScalar,
  convexMix,
  flushDenormal,
  MAX_FLANGER_DELAY_MS,
  MAX_LFO_RATE_HZ,
  readOwnProp,
  RingDelayLine,
  safeFormatValue,
  secondsToSamplesChecked,
  ShapeMismatchError,
  StagedDelayView,
  TAU,
  validateChannelBuffers,
  validateChannels,
  validateFeedback,
  validateRange,
  validateSampleRate,
} from "./errors.js";

/** Configuration for `ThroughZeroFlanger`. */
export interface ThroughZeroFlangerConfig {
  /** Fixed reference delay `D_ref` in milliseconds (`0.0..=MAX_FLANGER_DELAY_MS`). */
  centerDelayMs: number;
  /** Modulation excursion around `D_ref` in milliseconds (`0.0..=centerDelayMs`). */
  depthMs: number;
  /** LFO sweep rate in Hz (`0.0..=MAX_LFO_RATE_HZ`). */
  rateHz: number;
  /** Feedback gain `g` in `[-MAX_FEEDBACK, MAX_FEEDBACK]` (`|g| <= 0.995`). */
  feedback: number;
  /** Stereo LFO phase spread across channels in `[0.0, 1.0]`. */
  phaseSpread: number;
  /** When `true`, subtracts modulated tap from reference tap for zero-crossing cancellation. */
  invert: boolean;
  /** Dry/wet mix in `[0.0, 1.0]`. */
  mix: number;
}

/** Returns a fresh default `ThroughZeroFlangerConfig`. */
export function defaultThroughZeroFlangerConfig(): ThroughZeroFlangerConfig {
  return {
    centerDelayMs: 3.0,
    depthMs: 2.5,
    rateHz: 0.35,
    feedback: 0.25,
    phaseSpread: 0.25,
    invert: true,
    mix: 0.7,
  };
}

/** Validates `Partial<ThroughZeroFlangerConfig>` and returns `[resolved, maxDelaySamples]`. */
function validateFlangerConfig(
  sampleRateHz: number,
  partial?: Partial<ThroughZeroFlangerConfig>
): [ThroughZeroFlangerConfig, number] {
  assertOptionalConfigObject(partial, "ThroughZeroFlangerConfig");
  const defaults = defaultThroughZeroFlangerConfig();

  const centerDelayMs = validateRange(
    "centerDelayMs",
    readOwnProp(partial, "centerDelayMs", defaults.centerDelayMs),
    0.0,
    MAX_FLANGER_DELAY_MS
  );
  const depthMs = validateRange(
    "depthMs",
    readOwnProp(partial, "depthMs", defaults.depthMs),
    0.0,
    centerDelayMs
  );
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
  const invert = readOwnProp(partial, "invert", defaults.invert);
  if (typeof invert !== "boolean") {
    throw new ShapeMismatchError(
      `ThroughZeroFlangerConfig.invert must be boolean; got ${safeFormatValue(invert)}`
    );
  }
  const mix = validateRange(
    "mix",
    readOwnProp(partial, "mix", defaults.mix),
    0.0,
    1.0
  );

  const totalS = (centerDelayMs + depthMs) * 0.001;
  const maxSamples = Math.max(
    secondsToSamplesChecked("flangerDelaySeconds", totalS, sampleRateHz),
    2
  );

  return [
    Object.freeze({ centerDelayMs, depthMs, rateHz, feedback, phaseSpread, invert, mix }),
    maxSamples,
  ];
}

function computeChannelPhase(
  channels: number,
  phaseSpread: number,
  basePhase: number,
  channel: number
): number {
  if (channels > 1) {
    return basePhase + (phaseSpread * TAU * channel) / channels;
  }
  return basePhase;
}

const INTERNAL_TOKEN = Symbol("ThroughZeroFlanger.internal");

interface FlangerInternalInit {
  sampleRateHz: number;
  channels: number;
  config: ThroughZeroFlangerConfig;
  refLines: RingDelayLine[];
  modLines: RingDelayLine[];
  lfoPhase: number;
}

/** Dual-delay Through-Zero Flanger processor (DAW06). */
export class ThroughZeroFlanger {
  readonly #sampleRateHz: number;
  readonly #channels: number;
  readonly #config: ThroughZeroFlangerConfig;
  readonly #refLines: RingDelayLine[];
  readonly #modLines: RingDelayLine[];
  #lfoPhase: number;

  /** Creates a new `ThroughZeroFlanger`. */
  constructor(
    sampleRateHz: number,
    channels: number,
    config?: Partial<ThroughZeroFlangerConfig>
  ) {
    if ((sampleRateHz as unknown) === INTERNAL_TOKEN) {
      const init = channels as unknown as FlangerInternalInit;
      this.#sampleRateHz = init.sampleRateHz;
      this.#channels = init.channels;
      this.#config = init.config;
      this.#refLines = init.refLines;
      this.#modLines = init.modLines;
      this.#lfoPhase = init.lfoPhase;
      return;
    }

    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const [resolved, maxDelaySamples] = validateFlangerConfig(sr, config);

    this.#sampleRateHz = sr;
    this.#channels = ch;
    this.#config = resolved;
    this.#refLines = [];
    this.#modLines = [];
    for (let c = 0; c < ch; c++) {
      this.#refLines.push(new RingDelayLine(maxDelaySamples));
      this.#modLines.push(new RingDelayLine(maxDelaySamples));
    }
    this.#lfoPhase = 0.0;
  }

  /** Resets both reference and modulated delay lines and LFO phase to zero. */
  reset(): void {
    for (const line of this.#refLines) {
      line.reset();
    }
    for (const line of this.#modLines) {
      line.reset();
    }
    this.#lfoPhase = 0.0;
  }

  /** Deep-clones the processor state. */
  clone(): ThroughZeroFlanger {
    const init: FlangerInternalInit = {
      sampleRateHz: this.#sampleRateHz,
      channels: this.#channels,
      config: Object.freeze({ ...this.#config }),
      refLines: this.#refLines.map((l) => l.clone()),
      modLines: this.#modLines.map((l) => l.clone()),
      lfoPhase: this.#lfoPhase,
    };
    return new ThroughZeroFlanger(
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
  config(): ThroughZeroFlangerConfig {
    return { ...this.#config };
  }

  /** Returns the instantaneous relative delay `D_mod - D_ref` in samples for `channel`. */
  currentRelativeDelaySamples(channel: number): number {
    if (
      typeof channel !== "number" ||
      !Number.isSafeInteger(channel) ||
      channel < 0 ||
      channel >= this.#channels
    ) {
      throw new ShapeMismatchError(
        `channel ${safeFormatValue(channel)} out of range [0, ${this.#channels})`
      );
    }
    const chPhase = computeChannelPhase(
      this.#channels,
      this.#config.phaseSpread,
      this.#lfoPhase,
      channel
    );
    const depthSamples = this.#config.depthMs * 0.001 * this.#sampleRateHz;
    return depthSamples * Math.sin(chPhase);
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

    const refViews: StagedDelayView[] = this.#refLines.map((l) => l.stagedView(frames));
    const modViews: StagedDelayView[] = this.#modLines.map((l) => l.stagedView(frames));
    let phase = this.#lfoPhase;
    const stagedOut: Float64Array[] = [];
    for (let c = 0; c < this.#channels; c++) {
      stagedOut.push(new Float64Array(frames));
    }

    const dRef = this.#config.centerDelayMs * 0.001 * this.#sampleRateHz;
    const depthSamples = this.#config.depthMs * 0.001 * this.#sampleRateHz;
    const maxD = this.#modLines[0].maxDelaySamples;
    const fb = this.#config.feedback;
    const mix = this.#config.mix;
    const sign = this.#config.invert ? -1.0 : 1.0;

    for (let f = 0; f < frames; f++) {
      for (let c = 0; c < this.#channels; c++) {
        const dry = channels[c][f];
        const chPhase = computeChannelPhase(
          this.#channels,
          this.#config.phaseSpread,
          phase,
          c
        );
        const dMod = clampScalar(dRef + depthSamples * Math.sin(chPhase), 0.0, maxD);

        const refTap = refViews[c].readFractional(dRef, dry);
        const modTap = modViews[c].readFractional(dMod, dry);
        const modFbTap = dMod < 1.0 ? modViews[c].readFractional(1.0, null) : modTap;

        refViews[c].push(dry);
        const modWrite = flushDenormal(dry + fb * modFbTap);
        modViews[c].push(modWrite);

        const wet = convexMix(refTap, sign * modTap, 0.5);
        stagedOut[c][f] = convexMix(dry, wet, mix);
      }

      phase = advancePhase(phase, this.#config.rateHz, this.#sampleRateHz);
    }

    const outTarget = output === undefined ? channels : output;
    for (let c = 0; c < this.#channels; c++) {
      this.#refLines[c].commitStaged(refViews[c], frames);
      this.#modLines[c].commitStaged(modViews[c], frames);
      outTarget[c].set(stagedOut[c]);
    }
    this.#lfoPhase = phase;
  }
}
