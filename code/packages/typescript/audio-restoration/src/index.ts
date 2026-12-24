/**
 * `@coding-adventures/audio-restoration` (`AUD03`)
 *
 * Pure, deterministic, zero-dependency audio restoration suite providing:
 * - `SpectralDenoiser` (STFT Ephraim-Malah Wiener denoiser with `COLA_NORM_FLOOR`)
 * - `DeClicker` & `DeCrackle` (`O(N)` ring-buffer sliding MAD/slope + Hermite/AR)
 * - `DeClipper` (cubic Hermite and bounded Gauss-Seidel LS dome reconstruction)
 * - `DeHummer` (pole-checked 50/60 Hz harmonic notch cascade + Goertzel tracking)
 * - `DeEsser` (pole-checked LR4 crossover + RBJ bandpass + EMA RMS envelope)
 * - `DcRemover`, `removeDcMean`, `removeDcMeanInplace`, `PhaseRepair`, `repairStereoPhase`
 * - `RestorationChain` (composable multi-channel pipeline with shared `WorkBudget`)
 */

export {
  COLA_NORM_FLOOR,
  MAX_CHAIN_STAGES,
  MAX_CHANNELS,
  MAX_CLICK_RUN,
  MAX_CLICK_WINDOW,
  MAX_CLIP_RUN,
  MAX_CLIP_THRESHOLD,
  MAX_DC_POLE_R,
  MAX_DEESS_FREQ_HZ,
  MAX_DEESS_RATIO,
  MAX_FFT_SIZE,
  MAX_FREQ_SMOOTHING_BINS,
  MAX_HUM_HARMONICS,
  MAX_INPUT_FRAMES,
  MAX_NOISE_STAT_FRAMES,
  MAX_PHASE_LAG_FRAMES,
  MAX_REDUCTION_DB,
  MAX_SAMPLE_AMPLITUDE,
  MAX_SAMPLE_RATE_HZ,
  MAX_WORK_BUDGET,
  MIN_CHANNELS,
  MIN_CLIP_THRESHOLD,
  MIN_DC_POLE_R,
  MIN_DEESS_FREQ_HZ,
  MIN_DEESS_RATIO,
  MIN_FFT_SIZE,
  MIN_SAMPLE_RATE_HZ,
  NYQUIST_GUARD_RATIO,
  SUBNORMAL_THRESHOLD,
  BiquadState,
  RestorationError,
  WorkBudget,
  canonicalizeSample,
  canonicalizeScalar,
  chargeWorkBudget,
  dbToLinearClamped,
  finalizeBiquad,
  finishOutputSample,
  flushDenormalUnchecked,
  flushSubnormalAbs,
  safeFormatValue,
  validateChannels,
  validateClickRun,
  validateClipRun,
  validateClipThresholdMilli,
  validateDcPoleBps,
  validateDeessFreqHz,
  validateDeessRatioCenti,
  validateFftSize,
  validateFiniteRange,
  validateFreqSmoothing,
  validateHumHarmonics,
  validateInputFrames,
  validatePositiveNonzero,
  validateReductionCdb,
  validateSampleRate,
  validateSampleRateInt,
  verifyBiquadPoles,
  type BiquadCoeffs,
  type RestorationErrorDetails,
  type RestorationErrorKind,
} from "./error.js";

export { irfftScalar, rfftScalar } from "./fft.js";

export {
  SpectralDenoiser,
  SpectralDenoiserConfig,
  type SpectralDenoiserConfigOptions,
} from "./denoiser.js";

export {
  DeClicker,
  DeClickerConfig,
  DeCrackle,
  DeCrackleConfig,
  type DeClickerConfigOptions,
  type DeClickerInterpolationMode,
  type DeCrackleConfigOptions,
} from "./declicker.js";

export {
  DeClipper,
  DeClipperConfig,
  type DeClipperConfigOptions,
  type DeClipperMethod,
} from "./declipper.js";

export {
  DeHummer,
  DeHummerConfig,
  HumFrequency,
  type DeHummerConfigOptions,
} from "./dehummer.js";

export {
  DeEsser,
  DeEsserConfig,
  type DeEsserConfigOptions,
} from "./deesser.js";

export {
  DcRemover,
  DcRemoverConfig,
  PhaseRepair,
  PhaseRepairConfig,
  removeDcMean,
  removeDcMeanInplace,
  repairStereoPhase,
  type DcRemoverConfigOptions,
  type PhaseRepairConfigOptions,
} from "./dc_remover.js";

export { RestorationChain, type RestorationStage } from "./chain.js";
