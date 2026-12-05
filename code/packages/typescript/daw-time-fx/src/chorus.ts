/**
 * Multi-Voice Stereo/Multichannel Chorus (`Chorus`, `ChorusConfig`).
 *
 * Literate Design Notes:
 * - Runs `1..=MAX_VOICES` (8) LFO-modulated cubic-Hermite fractional delay taps
 *   per channel with configurable phase spread across voices and channels.
 * - Uses pre-scaled voice averaging (`averageTaps`) when sample magnitudes exceed
 *   `1.0e290` so extreme finite inputs (`±Number.MAX_VALUE`) do not spuriously
 *   overflow to `±Inf` during summation (CWE-681).
 */

import {
  advancePhase,
  assertOptionalConfigObject,
  clampScalar,
  convexMix,
  flushDenormal,
  MAX_CHORUS_BASE_DELAY_MS,
  MAX_LFO_RATE_HZ,
  MAX_MOD_DEPTH_MS,
  MAX_VOICES,
  readOwnProp,
  RingDelayLine,
  secondsToSamplesChecked,
  StagedDelayView,
  TAU,
  validateBoundedIntDimension,
  validateChannelBuffers,
  validateChannels,
  validateFeedback,
  validateRange,
  validateSampleRate,
} from "./errors.js";

/** Configuration for `Chorus`. */
export interface ChorusConfig {
  /** Active chorus voices (`1..=MAX_VOICES`). */
  voices: number;
  /** LFO modulation rate in Hz (`0.0..=MAX_LFO_RATE_HZ`). */
  rateHz: number;
  /** Base delay offset in milliseconds (`0.0..=MAX_CHORUS_BASE_DELAY_MS`). */
  baseDelayMs: number;
  /** Peak-to-peak modulation depth in milliseconds (`0.0..=MAX_MOD_DEPTH_MS`). */
  depthMs: number;
  /** Normalized phase spread across voices and channels in `[0.0, 1.0]`. */
  phaseSpread: number;
  /** Optional delay feedback in `[-MAX_FEEDBACK, MAX_FEEDBACK]`. */
  feedback: number;
  /** Dry/wet mix in `[0.0, 1.0]`. */
  mix: number;
}

/** Returns a fresh default `ChorusConfig`. */
export function defaultChorusConfig(): ChorusConfig {
  return {
    voices: 4,
    rateHz: 0.8,
    baseDelayMs: 7.0,
    depthMs: 3.5,
    phaseSpread: 1.0,
    feedback: 0.0,
    mix: 0.5,
  };
}

/** Validates `Partial<ChorusConfig>` and returns `[resolved, maxDelaySamples]`. */
function validateChorusConfig(
  sampleRateHz: number,
  partial?: Partial<ChorusConfig>
): [ChorusConfig, number] {
  assertOptionalConfigObject(partial, "ChorusConfig");
  const defaults = defaultChorusConfig();

  const voices = validateBoundedIntDimension(
    "voices",
    readOwnProp(partial, "voices", defaults.voices),
    "MAX_VOICES",
    MAX_VOICES
  );
  const rateHz = validateRange(
    "rateHz",
    readOwnProp(partial, "rateHz", defaults.rateHz),
    0.0,
    MAX_LFO_RATE_HZ
  );
  const baseDelayMs = validateRange(
    "baseDelayMs",
    readOwnProp(partial, "baseDelayMs", defaults.baseDelayMs),
    0.0,
    MAX_CHORUS_BASE_DELAY_MS
  );
  const depthMs = validateRange(
    "depthMs",
    readOwnProp(partial, "depthMs", defaults.depthMs),
    0.0,
    MAX_MOD_DEPTH_MS
  );
  const phaseSpread = validateRange(
    "phaseSpread",
    readOwnProp(partial, "phaseSpread", defaults.phaseSpread),
    0.0,
    1.0
  );
  const feedback = validateFeedback(
    "feedback",
    readOwnProp(partial, "feedback", defaults.feedback)
  );
  const mix = validateRange(
    "mix",
    readOwnProp(partial, "mix", defaults.mix),
    0.0,
    1.0
  );

  const totalS = (baseDelayMs + depthMs) * 0.001;
  const maxSamples = Math.max(
    secondsToSamplesChecked("chorusDelaySeconds", totalS, sampleRateHz),
    2
  );

  return [
    Object.freeze({ voices, rateHz, baseDelayMs, depthMs, phaseSpread, feedback, mix }),
    maxSamples,
  ];
}

/** Overflow-safe arithmetic mean across active voices (CWE-681). */
function averageTaps(
  taps: Float64Array,
  count: number,
  invCount: number,
  maxAbs: number
): number {
  let acc = 0.0;
  if (maxAbs > 1.0e290) {
    for (let v = 0; v < count; v++) {
      acc += taps[v] * invCount;
    }
  } else {
    for (let v = 0; v < count; v++) {
      acc += taps[v];
    }
    acc *= invCount;
  }
  return flushDenormal(acc);
}

const INTERNAL_TOKEN = Symbol("Chorus.internal");

interface ChorusInternalInit {
  sampleRateHz: number;
  channels: number;
  config: ChorusConfig;
  lines: RingDelayLine[];
  lfoPhase: number;
}

/** Multi-Voice Chorus processor (DAW06). */
export class Chorus {
  readonly #sampleRateHz: number;
  readonly #channels: number;
  readonly #config: ChorusConfig;
  readonly #lines: RingDelayLine[];
  #lfoPhase: number;

  /** Creates a new `Chorus` processor. */
  constructor(
    sampleRateHz: number,
    channels: number,
    config?: Partial<ChorusConfig>
  ) {
    if ((sampleRateHz as unknown) === INTERNAL_TOKEN) {
      const init = channels as unknown as ChorusInternalInit;
      this.#sampleRateHz = init.sampleRateHz;
      this.#channels = init.channels;
      this.#config = init.config;
      this.#lines = init.lines;
      this.#lfoPhase = init.lfoPhase;
      return;
    }

    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const [resolved, maxDelaySamples] = validateChorusConfig(sr, config);

    this.#sampleRateHz = sr;
    this.#channels = ch;
    this.#config = resolved;
    this.#lines = [];
    for (let c = 0; c < ch; c++) {
      this.#lines.push(new RingDelayLine(maxDelaySamples));
    }
    this.#lfoPhase = 0.0;
  }

  /** Resets all chorus delay lines and LFO phase to zero. */
  reset(): void {
    for (const line of this.#lines) {
      line.reset();
    }
    this.#lfoPhase = 0.0;
  }

  /** Deep-clones the processor state. */
  clone(): Chorus {
    const init: ChorusInternalInit = {
      sampleRateHz: this.#sampleRateHz,
      channels: this.#channels,
      config: Object.freeze({ ...this.#config }),
      lines: this.#lines.map((l) => l.clone()),
      lfoPhase: this.#lfoPhase,
    };
    return new Chorus(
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
  config(): ChorusConfig {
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

    const views: StagedDelayView[] = this.#lines.map((line) => line.stagedView(frames));
    let phase = this.#lfoPhase;
    const stagedOut: Float64Array[] = [];
    for (let c = 0; c < this.#channels; c++) {
      stagedOut.push(new Float64Array(frames));
    }

    const voices = this.#config.voices;
    const invVoices = 1.0 / voices;
    const baseSamples = this.#config.baseDelayMs * 0.001 * this.#sampleRateHz;
    const depthSamples = this.#config.depthMs * 0.001 * this.#sampleRateHz;
    const maxD = this.#lines[0].maxDelaySamples;
    const spreadRad = this.#config.phaseSpread * TAU;
    const fb = this.#config.feedback;
    const mix = this.#config.mix;

    const taps = new Float64Array(MAX_VOICES);
    const fbTaps = new Float64Array(MAX_VOICES);

    for (let f = 0; f < frames; f++) {
      for (let c = 0; c < this.#channels; c++) {
        const dry = channels[c][f];
        const chOffset = this.#channels > 1 ? (c * 0.5) / this.#channels : 0.0;
        let maxAbs = 0.0;
        let maxFbAbs = 0.0;

        for (let v = 0; v < voices; v++) {
          const voicePhase = phase + spreadRad * (v * invVoices + chOffset);
          const lfoU = 0.5 * (1.0 + Math.sin(voicePhase));
          const d = clampScalar(baseSamples + depthSamples * lfoU, 0.0, maxD);
          const tap = views[c].readFractional(d, dry);
          const fbTap = d < 1.0 ? views[c].readFractional(1.0, null) : tap;
          taps[v] = tap;
          fbTaps[v] = fbTap;
          maxAbs = Math.max(maxAbs, Math.abs(tap));
          maxFbAbs = Math.max(maxFbAbs, Math.abs(fbTap));
        }

        const wet = averageTaps(taps, voices, invVoices, maxAbs);
        const fbAvg = averageTaps(fbTaps, voices, invVoices, maxFbAbs);
        const writeSample = flushDenormal(dry + fb * fbAvg);
        views[c].push(writeSample);
        stagedOut[c][f] = convexMix(dry, wet, mix);
      }

      phase = advancePhase(phase, this.#config.rateHz, this.#sampleRateHz);
    }

    const outTarget = output === undefined ? channels : output;
    for (let c = 0; c < this.#channels; c++) {
      this.#lines[c].commitStaged(views[c], frames);
      outTarget[c].set(stagedOut[c]);
    }
    this.#lfoPhase = phase;
  }
}
