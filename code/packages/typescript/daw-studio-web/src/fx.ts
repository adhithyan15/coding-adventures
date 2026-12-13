/**
 * Per-track stereo FX chain composing:
 * - `daw-eq-dynamics`: 3-band `ParametricEq` + `Compressor`
 * - `daw-time-fx`: `TapeDelay` + `FdnReverb`
 * - `daw-envelope-lfo`: `OnePoleSmoother` for zipper-free gain transitions
 */

import { OnePoleSmoother } from "@coding-adventures/daw-envelope-lfo";
import {
  Compressor,
  DetectionMode,
  EqBandType,
  EqTopology,
  ParametricEq,
  defaultCompressorConfig,
  type EqBand,
} from "@coding-adventures/daw-eq-dynamics";
import {
  DelayMode,
  FdnMatrix,
  FdnReverb,
  TapeDelay,
  defaultFdnReverbConfig,
  defaultTapeDelayConfig,
} from "@coding-adventures/daw-time-fx";

import { validateSessionSampleRate } from "./errors.js";
import { validateTrackFxConfig, type TrackFxConfig } from "./types.js";

function buildEqBands(sampleRateHz: number, fx: TrackFxConfig): EqBand[] {
  const maxSafeFreq = sampleRateHz * 0.42;
  return [
    {
      enabled: fx.eqLowGainDb !== 0.0,
      bandType: EqBandType.LowShelf,
      topology: EqTopology.ZdfSvf,
      freqHz: Math.min(120.0, maxSafeFreq * 0.25),
      q: Math.SQRT1_2,
      gainDb: fx.eqLowGainDb,
    },
    {
      enabled: fx.eqMidGainDb !== 0.0,
      bandType: EqBandType.Peaking,
      topology: EqTopology.ZdfSvf,
      freqHz: Math.min(1000.0, maxSafeFreq * 0.6),
      q: 1.0,
      gainDb: fx.eqMidGainDb,
    },
    {
      enabled: fx.eqHighGainDb !== 0.0,
      bandType: EqBandType.HighShelf,
      topology: EqTopology.ZdfSvf,
      freqHz: Math.min(6000.0, maxSafeFreq),
      q: Math.SQRT1_2,
      gainDb: fx.eqHighGainDb,
    },
  ];
}

/** Stereo per-track insert FX processor (`EQ -> Compressor -> TapeDelay -> FdnReverb`). */
export class TrackFxChain {
  readonly sampleRateHz: number;
  #config: TrackFxConfig;
  readonly #eq: ParametricEq;
  readonly #compressor: Compressor;
  readonly #delay: TapeDelay;
  readonly #reverb: FdnReverb;
  readonly #delayMixSmoother: OnePoleSmoother;

  constructor(sampleRateHz: number, config: TrackFxConfig) {
    const sr = validateSessionSampleRate(sampleRateHz);
    const fx = validateTrackFxConfig(config);
    this.sampleRateHz = sr;
    this.#config = fx;

    this.#eq = new ParametricEq(sr, 2, buildEqBands(sr, fx));
    this.#compressor = new Compressor(sr, 2, {
      ...defaultCompressorConfig(),
      mode: DetectionMode.Peak,
      thresholdDb: fx.compThresholdDb,
      ratio: fx.compRatio,
    });
    this.#delay = TapeDelay.withMaxDelay(sr, 2, 2.0, {
      ...defaultTapeDelayConfig(),
      mode: DelayMode.Stereo,
      delaySeconds: fx.delaySeconds,
      feedback: fx.delayFeedback,
      mix: fx.delayMix,
    });
    this.#reverb = new FdnReverb(sr, 2, {
      ...defaultFdnReverbConfig(),
      matrix: FdnMatrix.Hadamard,
      rt60Seconds: fx.reverbRt60,
      mix: fx.reverbMix,
    });
    this.#delayMixSmoother = new OnePoleSmoother(sr, 0.01, fx.delayMix);
  }

  /** Current validated FX configuration. */
  get config(): TrackFxConfig {
    return this.#config;
  }

  /** Update FX parameters without losing valid state on error. */
  updateConfig(config: TrackFxConfig): void {
    const fx = validateTrackFxConfig(config);
    this.#eq.setBands(buildEqBands(this.sampleRateHz, fx));
    this.#compressor.setConfig({
      ...defaultCompressorConfig(),
      mode: DetectionMode.Peak,
      thresholdDb: fx.compThresholdDb,
      ratio: fx.compRatio,
    });
    this.#delayMixSmoother.setTarget(fx.delayMix);
    this.#delay.setConfig({
      ...defaultTapeDelayConfig(),
      mode: DelayMode.Stereo,
      delaySeconds: fx.delaySeconds,
      feedback: fx.delayFeedback,
      mix: fx.delayMix,
    });
    this.#config = fx;
  }

  /** Reset all FX delay lines, filters, and dynamics followers. */
  reset(): void {
    this.#eq.reset();
    this.#compressor.reset();
    this.#delay.reset();
    this.#reverb.reset();
    this.#delayMixSmoother.reset(this.#config.delayMix);
  }

  /** Process stereo `channels = [left, right]` in-place (`frames <= SUB_BLOCK_FRAMES`). */
  processStereo(channels: [Float64Array, Float64Array]): void {
    this.#eq.processBlock(channels);
    this.#compressor.processBlock(channels);
    if (this.#config.delayMix > 0.0) {
      this.#delay.processBlock(channels);
    }
    if (this.#config.reverbMix > 0.0) {
      this.#reverb.processBlock(channels);
    }
  }
}
