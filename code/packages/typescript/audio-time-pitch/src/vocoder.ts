/**
 * @module vocoder
 *
 * Phase-Locked Phase Vocoder, Cepstral Formant-Preserving Pitch Shifter, and
 * 16-tap Hann-Windowed Sinc Resampler (`AUD02`).
 *
 * Implements STFT-based time-stretching and pitch-shifting using:
 * - Iterative radix-2 real-input FFT/IFFT (`rfftScalar` / `irfftScalar`)
 * - Laroche & Dolson `O(N)` two-pass identity phase-locking around spectral peaks
 * - Adaptive spectral-flux transient detection with phase reset
 * - Real-cepstrum spectral envelope pre-warping for formant preservation
 * - 16-tap Hann-windowed anti-aliased sinc resampling
 */

import {
  COLA_NORM_FLOOR,
  MAX_BUFFERED_INPUT_FRAMES,
  MAX_OUTPUT_FRAMES,
  MAX_PV_STRETCH,
  MAX_TIME_RATIO,
  RingFloat64,
  TimePitchError,
  WorkBudget,
  assertAudioSequence,
  assertPlainRecord,
  assertWorkBudget,
  canonicalizeOutputSample,
  checkedOutputFrames,
  checkedProjectedOutputFrames,
  checkedScaledFrames,
  deinterleaveAndValidate,
  interleaveCanonicalOutput,
  readOwnProp,
  validateBoolean,
  validateChannels,
  validateFrameSize,
  validateIntNoBool,
  validatePitchSemitones,
  validateSampleRate,
  validateTimeRatio,
  validateTransientThreshold,
} from "./error.js";
import { irfftScalar, rfftScalar } from "./fft.js";

export const SINC_HALF_TAPS = 8;
export const MAX_CEPSTRAL_ORDER = 128;

const TWO_PI = 2.0 * Math.PI;

/** STFT analysis/synthesis window function. */
export enum WindowType {
  Rectangular = "Rectangular",
  Hann = "Hann",
  Hamming = "Hamming",
  Blackman = "Blackman",
}

function isValidWindowType(w: unknown): w is WindowType {
  return (
    w === WindowType.Rectangular ||
    w === WindowType.Hann ||
    w === WindowType.Hamming ||
    w === WindowType.Blackman
  );
}

/** Partial configuration fields accepted by `PhaseVocoderConfig`. */
export interface PhaseVocoderConfigInit {
  sampleRateHz?: number;
  channels?: number;
  timeRatio?: number;
  pitchSemitones?: number;
  frameSize?: number;
  window?: WindowType;
  phaseLocking?: boolean;
  transientReset?: boolean;
  transientThreshold?: number;
  formantPreserving?: boolean;
  cepstralOrder?: number;
}

const validPhaseVocoderConfigs = new WeakSet<PhaseVocoderConfig>();
const validPitchShifterConfigs = new WeakSet<PitchShifterConfig>();

/** Validated immutable configuration for `PhaseVocoder`. */
export class PhaseVocoderConfig {
  readonly sampleRateHz: number;
  readonly channels: number;
  readonly timeRatio: number;
  readonly pitchSemitones: number;
  readonly frameSize: number;
  readonly window: WindowType;
  readonly phaseLocking: boolean;
  readonly transientReset: boolean;
  readonly transientThreshold: number;
  readonly formantPreserving: boolean;
  readonly cepstralOrder: number;

  constructor(init: PhaseVocoderConfigInit = {}) {
    const rec = assertPlainRecord(
      init,
      "config",
      "must be a PhaseVocoderConfig",
      (v) => validPhaseVocoderConfigs.has(v as PhaseVocoderConfig),
    );
    const rawSr = readOwnProp(rec, "sampleRateHz");
    const rawCh = readOwnProp(rec, "channels");
    const rawTr = readOwnProp(rec, "timeRatio");
    const rawPitch = readOwnProp(rec, "pitchSemitones");
    const rawFs = readOwnProp(rec, "frameSize");
    const rawWin = readOwnProp(rec, "window");
    const rawPl = readOwnProp(rec, "phaseLocking");
    const rawTrst = readOwnProp(rec, "transientReset");
    const rawTt = readOwnProp(rec, "transientThreshold");
    const rawFp = readOwnProp(rec, "formantPreserving");
    const rawCo = readOwnProp(rec, "cepstralOrder");

    const win = rawWin === undefined ? WindowType.Hann : rawWin;
    if (!isValidWindowType(win)) {
      throw TimePitchError.invalidParameter("window", "must be a WindowType");
    }
    const phaseLocking = validateBoolean(
      "phase_locking",
      rawPl === undefined ? true : rawPl,
    );
    const transientReset = validateBoolean(
      "transient_reset",
      rawTrst === undefined ? true : rawTrst,
    );
    const formantPreserving = validateBoolean(
      "formant_preserving",
      rawFp === undefined ? false : rawFp,
    );
    const co = validateIntNoBool(
      "cepstral_order",
      rawCo === undefined ? 32 : rawCo,
    );
    if (co < 4 || co > MAX_CEPSTRAL_ORDER) {
      throw TimePitchError.outOfRange(
        "cepstral_order",
        `${co} out of [4, ${MAX_CEPSTRAL_ORDER}]`,
      );
    }

    this.sampleRateHz = validateSampleRate(
      rawSr === undefined ? 48_000.0 : rawSr,
    );
    this.channels = validateChannels(rawCh === undefined ? 1 : rawCh);
    this.timeRatio = validateTimeRatio(rawTr === undefined ? 1.0 : rawTr);
    this.pitchSemitones = validatePitchSemitones(
      rawPitch === undefined ? 0.0 : rawPitch,
    );
    this.frameSize = validateFrameSize(rawFs === undefined ? 1_024 : rawFs);
    this.window = win;
    this.phaseLocking = phaseLocking;
    this.transientReset = transientReset;
    this.transientThreshold = validateTransientThreshold(
      rawTt === undefined ? 2.5 : rawTt,
    );
    this.formantPreserving = formantPreserving;
    this.cepstralOrder = co;
    Object.freeze(this);
    validPhaseVocoderConfigs.add(this);
  }

  /** Validate all configuration bounds upfront (**CWE-20 / CWE-369 / CWE-400**). */
  validate(): PhaseVocoderConfig {
    return new PhaseVocoderConfig(this);
  }
}

function normalizePhaseVocoderConfig(config: unknown): PhaseVocoderConfig {
  if (validPhaseVocoderConfigs.has(config as PhaseVocoderConfig)) {
    return config as PhaseVocoderConfig;
  }
  return new PhaseVocoderConfig(config as PhaseVocoderConfigInit);
}

class VocoderChannelState {
  inBuf: RingFloat64;
  inBase: number;
  nextAPos: number;
  prevAPos: number;
  nextSPos: number;
  prevSPos: number;
  olaBuf: Float64Array;
  olaNorm: Float64Array;
  prevPhase: Float64Array;
  prevSynthPhase: Float64Array;
  prevMag: Float64Array;
  fluxEma: number;
  initialized: boolean;
  pvOutBuf: RingFloat64;
  pvOutBase: number;
  resamplePos: number;

  constructor(frameSize: number) {
    const bins = (frameSize >> 1) + 1;
    this.inBuf = new RingFloat64(Math.max(1024, frameSize * 2));
    this.inBase = 0;
    this.nextAPos = 0.0;
    this.prevAPos = 0;
    this.nextSPos = 0.0;
    this.prevSPos = 0;
    this.olaBuf = new Float64Array(frameSize * 2);
    this.olaNorm = new Float64Array(frameSize * 2);
    this.prevPhase = new Float64Array(bins);
    this.prevSynthPhase = new Float64Array(bins);
    this.prevMag = new Float64Array(bins);
    this.fluxEma = 0.0;
    this.initialized = false;
    this.pvOutBuf = new RingFloat64(Math.max(1024, frameSize * 2));
    this.pvOutBase = 0;
    this.resamplePos = 0.0;
  }

  clone(frameSize: number, budget: WorkBudget): VocoderChannelState {
    budget.charge(this.inBuf.length + this.pvOutBuf.length + frameSize * 4);
    const st = new VocoderChannelState(frameSize);
    st.inBuf = this.inBuf.clone();
    st.inBase = this.inBase;
    st.nextAPos = this.nextAPos;
    st.prevAPos = this.prevAPos;
    st.nextSPos = this.nextSPos;
    st.prevSPos = this.prevSPos;
    st.olaBuf.set(this.olaBuf);
    st.olaNorm.set(this.olaNorm);
    st.prevPhase.set(this.prevPhase);
    st.prevSynthPhase.set(this.prevSynthPhase);
    st.prevMag.set(this.prevMag);
    st.fluxEma = this.fluxEma;
    st.initialized = this.initialized;
    st.pvOutBuf = this.pvOutBuf.clone();
    st.pvOutBase = this.pvOutBase;
    st.resamplePos = this.resamplePos;
    return st;
  }

  reset(): void {
    this.inBuf.clear();
    this.inBase = 0;
    this.nextAPos = 0.0;
    this.prevAPos = 0;
    this.nextSPos = 0.0;
    this.prevSPos = 0;
    this.olaBuf.fill(0.0);
    this.olaNorm.fill(0.0);
    this.prevPhase.fill(0.0);
    this.prevSynthPhase.fill(0.0);
    this.prevMag.fill(0.0);
    this.fluxEma = 0.0;
    this.initialized = false;
    this.pvOutBuf.clear();
    this.pvOutBase = 0;
    this.resamplePos = 0.0;
  }
}

/** Build a periodic analysis/synthesis window matching `WindowType`. */
export function buildPeriodicWindow(
  window: WindowType,
  n: number,
): Float64Array {
  if (!isValidWindowType(window)) {
    throw TimePitchError.invalidParameter("window", "must be a WindowType");
  }
  const size = validateFrameSize(n);
  const win = new Float64Array(size);
  if (window === WindowType.Rectangular) {
    win.fill(1.0);
    return win;
  }
  const nf = size;
  if (window === WindowType.Hamming) {
    for (let i = 0; i < size; i++) {
      win[i] = 0.54 - 0.46 * Math.cos((TWO_PI * i) / nf);
    }
    return win;
  }
  if (window === WindowType.Hann) {
    for (let i = 0; i < size; i++) {
      win[i] = 0.5 * (1.0 - Math.cos((TWO_PI * i) / nf));
    }
    return win;
  }
  for (let i = 0; i < size; i++) {
    win[i] =
      0.42 -
      0.5 * Math.cos((TWO_PI * i) / nf) +
      0.08 * Math.cos((4.0 * Math.PI * i) / nf);
  }
  return win;
}

/** Euclidean principal-value wrap into `(-pi, pi]`. */
function wrapPi(angle: number): number {
  const a = ((((angle + Math.PI) % TWO_PI) + TWO_PI) % TWO_PI) - Math.PI;
  return a === -Math.PI ? Math.PI : a;
}

/** Estimate smooth log-spectral envelope via real-cepstrum liftering. */
function estimateCepstralEnvelope(
  mag: Float64Array,
  frameSize: number,
  cepstralOrder: number,
  budget: WorkBudget,
): Float64Array {
  const bins = mag.length;
  const logSpec = new Float64Array(bins * 2);
  budget.charge(bins);
  for (let k = 0; k < bins; k++) {
    logSpec[2 * k] = Math.log(Math.max(mag[k], 1.0e-6));
  }
  const ceps = irfftScalar(logSpec, frameSize, budget);

  const lifter = Math.min(cepstralOrder, (frameSize >> 1) - 1);
  const liftered = new Float64Array(frameSize);
  liftered[0] = ceps[0];
  budget.charge(lifter);
  for (let q = 1; q <= lifter; q++) {
    // Symmetric Hann taper on quefrency liftering avoids spectral ringing.
    const w = 0.5 * (1.0 + Math.cos((Math.PI * q) / (lifter + 1)));
    liftered[q] = ceps[q] * w;
    liftered[frameSize - q] = ceps[frameSize - q] * w;
  }
  const envSpec = rfftScalar(liftered, budget);
  budget.charge(bins);
  const env = new Float64Array(bins);
  for (let k = 0; k < bins; k++) {
    const v = Math.max(-14.0, Math.min(14.0, envSpec[2 * k]));
    env[k] = Math.exp(v);
  }
  return env;
}

/** Pre-warp spectral envelope by `pitchFactor` to preserve formants. */
function applyFormantPrewarp(
  mag: Float64Array,
  frameSize: number,
  pitchFactor: number,
  cepstralOrder: number,
  budget: WorkBudget,
): Float64Array {
  if (Math.abs(pitchFactor - 1.0) <= 1.0e-12) {
    return mag;
  }
  const bins = mag.length;
  const env = estimateCepstralEnvelope(mag, frameSize, cepstralOrder, budget);
  const out = new Float64Array(bins);
  budget.charge(bins);
  for (let k = 0; k < bins; k++) {
    const targetK = k * pitchFactor;
    let envTarget: number;
    if (targetK >= bins - 1) {
      envTarget = env[bins - 1];
    } else {
      const lo = Math.floor(targetK);
      const hi = Math.min(bins - 1, lo + 1);
      const frac = targetK - lo;
      envTarget = env[lo] * (1.0 - frac) + env[hi] * frac;
    }
    const ratio = Math.max(
      0.05,
      Math.min(20.0, envTarget / Math.max(env[k], 1.0e-6)),
    );
    out[k] = mag[k] * ratio;
  }
  return out;
}

/** Advance a single bin's phase via standard phase-vocoder instantaneous frequency. */
function advanceBinPhase(
  k: number,
  nf: number,
  analysisPhase: number,
  prevPhase: number,
  prevSynthPhase: number,
  haActual: number,
  hsActual: number,
): number {
  const omegaK = (TWO_PI * k) / nf;
  let instFreq = omegaK;
  if (haActual > 0) {
    const expected = omegaK * haActual;
    const dphi = wrapPi(analysisPhase - prevPhase - expected);
    instFreq = omegaK + dphi / haActual;
  }
  return wrapPi(prevSynthPhase + instFreq * hsActual);
}

function runPvChannelHops(
  state: VocoderChannelState,
  window: Float64Array,
  config: PhaseVocoderConfig,
  pvStretch: number,
  pitchFactor: number,
  budget: WorkBudget,
): void {
  const frameSize = config.frameSize;
  const bins = (frameSize >> 1) + 1;
  const baseHop = Math.max(1, frameSize >> 2);
  let haF: number;
  let hsF: number;
  if (pvStretch >= 1.0) {
    haF = baseHop / pvStretch;
    hsF = baseHop;
  } else {
    haF = baseHop;
    hsF = baseHop * pvStretch;
  }

  const windowed = new Float64Array(frameSize);
  const mag = new Float64Array(bins);
  const phase = new Float64Array(bins);
  const synthPhase = new Float64Array(bins);
  const isPeak = new Uint8Array(bins);
  const nearestPeak = new Int32Array(bins);
  const specOut = new Float64Array(bins * 2);
  const nf = frameSize;

  while (true) {
    budget.charge(1);
    const aCurr = Math.max(0, Math.round(state.nextAPos));
    if (aCurr < state.inBase) {
      break;
    }
    const aLocal = aCurr - state.inBase;
    if (aLocal + frameSize > state.inBuf.length) {
      break;
    }

    const sCurr = Math.max(0, Math.round(state.nextSPos));
    let hsActual: number;
    let haActual: number;
    if (!state.initialized) {
      hsActual = 0;
      haActual = 0;
    } else {
      hsActual = Math.min(Math.max(0, sCurr - state.prevSPos), frameSize >> 1);
      haActual = Math.max(0, aCurr - state.prevAPos);
    }

    budget.charge(frameSize);
    state.inBuf.copySlice(aLocal, frameSize, windowed, 0);
    for (let i = 0; i < frameSize; i++) {
      windowed[i] *= window[i];
    }
    const spectrum = rfftScalar(windowed, budget);

    let posFlux = 0.0;
    let totalMag = 0.0;
    budget.charge(bins);
    for (let k = 0; k < bins; k++) {
      const re = spectrum[2 * k];
      const im = spectrum[2 * k + 1];
      if (!Number.isFinite(re) || !Number.isFinite(im)) {
        throw TimePitchError.nonFiniteOutput();
      }
      const m = Math.hypot(re, im);
      mag[k] = m;
      phase[k] = Math.atan2(im, re);
      totalMag += m;
      if (state.initialized && m > state.prevMag[k]) {
        posFlux += m - state.prevMag[k];
      }
    }

    let isTransient = false;
    if (!state.initialized) {
      state.fluxEma = posFlux;
    } else {
      const baseline = Math.max(state.fluxEma, 1.0e-6);
      isTransient =
        config.transientReset &&
        totalMag > 1.0e-6 &&
        posFlux > config.transientThreshold * baseline;
      state.fluxEma = 0.85 * state.fluxEma + 0.15 * posFlux;
    }

    if (!state.initialized || isTransient) {
      budget.charge(bins);
      synthPhase.set(phase);
    } else if (config.phaseLocking) {
      // Laroche & Dolson O(N) two-pass identity phase-locking.
      budget.charge(bins);
      for (let k = 0; k < bins; k++) {
        const leftOk = k === 0 || mag[k] >= mag[k - 1];
        const rightOk = k + 1 === bins || mag[k] >= mag[k + 1];
        isPeak[k] = leftOk && rightOk ? 1 : 0;
      }
      let lastPeak = 0;
      budget.charge(bins);
      for (let k = 0; k < bins; k++) {
        if (isPeak[k] !== 0) {
          lastPeak = k;
        }
        nearestPeak[k] = lastPeak;
      }
      let nextPeak = bins - 1;
      budget.charge(bins);
      for (let k = bins - 1; k >= 0; k--) {
        if (isPeak[k] !== 0) {
          nextPeak = k;
        }
        const lp = nearestPeak[k];
        if (
          isPeak[lp] === 0 ||
          (isPeak[nextPeak] !== 0 && Math.abs(nextPeak - k) < Math.abs(k - lp))
        ) {
          nearestPeak[k] = nextPeak;
        }
      }

      budget.charge(bins);
      for (let k = 0; k < bins; k++) {
        if (isPeak[k] !== 0) {
          synthPhase[k] = advanceBinPhase(
            k,
            nf,
            phase[k],
            state.prevPhase[k],
            state.prevSynthPhase[k],
            haActual,
            hsActual,
          );
        }
      }

      budget.charge(bins);
      for (let k = 0; k < bins; k++) {
        if (isPeak[k] === 0) {
          const p = nearestPeak[k];
          synthPhase[k] = wrapPi(synthPhase[p] + (phase[k] - phase[p]));
        }
      }
    } else {
      budget.charge(bins);
      for (let k = 0; k < bins; k++) {
        synthPhase[k] = advanceBinPhase(
          k,
          nf,
          phase[k],
          state.prevPhase[k],
          state.prevSynthPhase[k],
          haActual,
          hsActual,
        );
      }
    }

    const synthMag = config.formantPreserving
      ? applyFormantPrewarp(
          mag,
          frameSize,
          pitchFactor,
          config.cepstralOrder,
          budget,
        )
      : mag;

    budget.charge(bins);
    for (let k = 0; k < bins; k++) {
      const m = synthMag[k];
      if (k === 0 || ((frameSize & 1) === 0 && k + 1 === bins)) {
        specOut[2 * k] = m * Math.cos(synthPhase[k]);
        specOut[2 * k + 1] = 0.0;
      } else {
        specOut[2 * k] = m * Math.cos(synthPhase[k]);
        specOut[2 * k + 1] = m * Math.sin(synthPhase[k]);
      }
    }

    const timeFrame = irfftScalar(specOut, frameSize, budget);

    budget.charge(frameSize);
    for (let i = 0; i < frameSize; i++) {
      const s = timeFrame[i];
      if (!Number.isFinite(s)) {
        throw TimePitchError.nonFiniteOutput();
      }
      const w = window[i];
      state.olaBuf[hsActual + i] += s * w;
      state.olaNorm[hsActual + i] += w * w;
    }

    const projectedPvLen = state.pvOutBuf.length + hsActual;
    if (projectedPvLen > MAX_OUTPUT_FRAMES + 64) {
      throw TimePitchError.limitExceeded(
        "MAX_OUTPUT_FRAMES",
        projectedPvLen,
        MAX_OUTPUT_FRAMES,
      );
    }
    budget.charge(hsActual);
    for (let i = 0; i < hsActual; i++) {
      const norm = state.olaNorm[i];
      const v =
        norm > COLA_NORM_FLOOR ? state.olaBuf[i] / norm : state.olaBuf[i];
      state.pvOutBuf.push(canonicalizeOutputSample(v));
    }

    if (hsActual > 0) {
      const totalOla = state.olaBuf.length;
      const shiftLen = totalOla - hsActual;
      budget.charge(shiftLen);
      for (let i = 0; i < shiftLen; i++) {
        state.olaBuf[i] = state.olaBuf[i + hsActual];
        state.olaNorm[i] = state.olaNorm[i + hsActual];
      }
      state.olaBuf.fill(0.0, shiftLen, totalOla);
      state.olaNorm.fill(0.0, shiftLen, totalOla);
    }

    state.prevPhase.set(phase);
    state.prevSynthPhase.set(synthPhase);
    state.prevMag.set(mag);
    state.prevAPos = aCurr;
    state.prevSPos = sCurr;
    state.nextAPos += haF;
    state.nextSPos += hsF;
    state.initialized = true;

    const keepFrom = Math.max(0, Math.floor(state.nextAPos));
    if (keepFrom > state.inBase) {
      const dropCount = Math.min(keepFrom - state.inBase, state.inBuf.length);
      if (dropCount > 0) {
        budget.charge(dropCount);
        state.inBuf.dropLeft(dropCount);
        state.inBase += dropCount;
      }
    }
  }
}

function resampleChannel(
  state: VocoderChannelState,
  pitchFactor: number,
  isFlush: boolean,
  maxEmit: number | null,
  budget: WorkBudget,
): Float64Array {
  if (Math.abs(pitchFactor - 1.0) <= 1.0e-12) {
    const targetBase = Math.max(0, Math.round(state.resamplePos));
    if (targetBase > state.pvOutBase) {
      const skip = Math.min(
        targetBase - state.pvOutBase,
        state.pvOutBuf.length,
      );
      if (skip > 0) {
        budget.charge(skip);
        state.pvOutBuf.dropLeft(skip);
        state.pvOutBase += skip;
      }
    }
    if (state.pvOutBase < targetBase) {
      return new Float64Array(0);
    }
    const take =
      maxEmit !== null
        ? Math.min(state.pvOutBuf.length, maxEmit)
        : state.pvOutBuf.length;
    budget.charge(take);
    const out = new Float64Array(take);
    for (let i = 0; i < take; i++) {
      out[i] = canonicalizeOutputSample(state.pvOutBuf.popLeft());
    }
    state.pvOutBase += take;
    state.resamplePos = state.pvOutBase;
    return out;
  }

  const fc = Math.min(1.0, 1.0 / pitchFactor);
  const out: number[] = [];
  const limit = maxEmit !== null ? maxEmit : Number.MAX_SAFE_INTEGER;

  while (out.length < limit) {
    budget.charge(1);
    const pos = state.resamplePos;
    const centerGlobal = Math.max(0, Math.floor(pos));
    const frac = pos - centerGlobal;
    const rightNeeded = centerGlobal + SINC_HALF_TAPS;
    const availEnd = state.pvOutBase + state.pvOutBuf.length;
    if (rightNeeded >= availEnd && !isFlush) {
      break;
    }

    let acc = 0.0;
    let weightSum = 0.0;
    budget.charge(SINC_HALF_TAPS * 2);
    for (let k = -SINC_HALF_TAPS + 1; k <= SINC_HALF_TAPS; k++) {
      const idxI = centerGlobal + k;
      const sample =
        idxI < state.pvOutBase || idxI >= availEnd
          ? 0.0
          : state.pvOutBuf.at(idxI - state.pvOutBase);
      const x = k - frac;
      const win =
        Math.abs(x) >= SINC_HALF_TAPS
          ? 0.0
          : 0.5 * (1.0 + Math.cos((Math.PI * x) / SINC_HALF_TAPS));
      const sinc =
        Math.abs(x) < 1.0e-12
          ? fc
          : Math.sin(Math.PI * fc * x) / (Math.PI * x);
      const w = sinc * win;
      acc += sample * w;
      weightSum += w;
    }

    const val = Math.abs(weightSum) > 1.0e-12 ? acc / weightSum : 0.0;
    out.push(canonicalizeOutputSample(val));
    state.resamplePos += pitchFactor;

    const keepFrom = Math.max(
      0,
      Math.floor(state.resamplePos) - SINC_HALF_TAPS,
    );
    if (keepFrom > state.pvOutBase) {
      const dropCount = Math.min(
        keepFrom - state.pvOutBase,
        state.pvOutBuf.length,
      );
      if (dropCount > 0) {
        budget.charge(dropCount);
        state.pvOutBuf.dropLeft(dropCount);
        state.pvOutBase += dropCount;
      }
    }
  }

  return Float64Array.from(out);
}

/**
 * Streaming-safe, phase-locked Phase Vocoder (`AUD02`).
 */
export class PhaseVocoder {
  private _config: PhaseVocoderConfig;
  private readonly _window: Float64Array;
  private _channelsState: VocoderChannelState[];
  private _totalInFrames: number;
  private _totalOutFrames: number;
  private _targetOutFramesF: number;
  private _targetPvFramesF: number;

  constructor(config: PhaseVocoderConfig | PhaseVocoderConfigInit = {}) {
    const validated = normalizePhaseVocoderConfig(config);
    this._config = validated;
    this._window = buildPeriodicWindow(validated.window, validated.frameSize);
    this._channelsState = Array.from(
      { length: validated.channels },
      () => new VocoderChannelState(validated.frameSize),
    );
    this._totalInFrames = 0;
    this._totalOutFrames = 0;
    this._targetOutFramesF = 0.0;
    this._targetPvFramesF = 0.0;
  }

  /** Return active validated configuration. */
  config(): PhaseVocoderConfig {
    return this._config;
  }

  /** Total input frames accepted since construction / `reset`. */
  totalInFrames(): number {
    return this._totalInFrames;
  }

  /** Total output frames emitted since construction / `reset`. */
  totalOutFrames(): number {
    return this._totalOutFrames;
  }

  private pitchFactor(): number {
    return Math.pow(2.0, this._config.pitchSemitones / 12.0);
  }

  private repriceTargets(newRatio: number, newSemitones: number): void {
    const s0 = this._channelsState[0];
    const newPf = Math.pow(2.0, newSemitones / 12.0);
    const newPvStretch = newRatio * newPf;
    const unconsumedIn = this._totalInFrames - s0.nextAPos;
    const emittedPvEnd = s0.pvOutBase + s0.pvOutBuf.length;
    const stagedPvEnd = s0.initialized
      ? Math.max(emittedPvEnd, s0.nextSPos)
      : emittedPvEnd;
    const unconsumedPv = Math.max(0.0, stagedPvEnd - s0.resamplePos);
    this._targetPvFramesF = stagedPvEnd + unconsumedIn * newPvStretch;
    this._targetOutFramesF =
      this._totalOutFrames + unconsumedPv / newPf + unconsumedIn * newRatio;
  }

  /** Atomically update `timeRatio` and re-price buffered input. */
  setTimeRatio(ratio: number): void {
    const r = validateTimeRatio(ratio);
    this.repriceTargets(r, this._config.pitchSemitones);
    const c = this._config;
    this._config = new PhaseVocoderConfig({
      sampleRateHz: c.sampleRateHz,
      channels: c.channels,
      timeRatio: r,
      pitchSemitones: c.pitchSemitones,
      frameSize: c.frameSize,
      window: c.window,
      phaseLocking: c.phaseLocking,
      transientReset: c.transientReset,
      transientThreshold: c.transientThreshold,
      formantPreserving: c.formantPreserving,
      cepstralOrder: c.cepstralOrder,
    });
  }

  /** Atomically update `pitchSemitones` and re-price buffered input. */
  setPitchSemitones(semitones: number): void {
    const p = validatePitchSemitones(semitones);
    this.repriceTargets(this._config.timeRatio, p);
    const c = this._config;
    this._config = new PhaseVocoderConfig({
      sampleRateHz: c.sampleRateHz,
      channels: c.channels,
      timeRatio: c.timeRatio,
      pitchSemitones: p,
      frameSize: c.frameSize,
      window: c.window,
      phaseLocking: c.phaseLocking,
      transientReset: c.transientReset,
      transientThreshold: c.transientThreshold,
      formantPreserving: c.formantPreserving,
      cepstralOrder: c.cepstralOrder,
    });
  }

  /** Reset all streaming buffers and phase accumulators. */
  reset(): void {
    for (let i = 0; i < this._channelsState.length; i++) {
      this._channelsState[i].reset();
    }
    this._totalInFrames = 0;
    this._totalOutFrames = 0;
    this._targetOutFramesF = 0.0;
    this._targetPvFramesF = 0.0;
  }

  /** Process interleaved samples; state remains bit-for-bit unchanged on error. */
  process(inputSamples: Float64Array | readonly number[]): Float64Array {
    return this.processWithBudget(inputSamples, new WorkBudget());
  }

  processWithBudget(
    inputSamples: Float64Array | readonly number[],
    budget: WorkBudget,
  ): Float64Array {
    assertWorkBudget(budget);
    const chCount = this._config.channels;
    const seq = assertAudioSequence(inputSamples, chCount);
    const inputFrames = seq.length / chCount;
    checkedOutputFrames(inputFrames, this._config.timeRatio);
    const pf = this.pitchFactor();
    const pvStretch = this._config.timeRatio * pf;
    checkedScaledFrames(inputFrames, pvStretch, MAX_PV_STRETCH);
    if (inputFrames === 0) {
      return new Float64Array(0);
    }

    const bufferedBefore = this._channelsState[0].inBuf.length;
    const projectedBuf = bufferedBefore + inputFrames;
    if (projectedBuf > MAX_BUFFERED_INPUT_FRAMES) {
      throw TimePitchError.limitExceeded(
        "MAX_BUFFERED_INPUT_FRAMES",
        projectedBuf,
        MAX_BUFFERED_INPUT_FRAMES,
      );
    }
    checkedProjectedOutputFrames(
      projectedBuf,
      this._config.timeRatio,
      MAX_TIME_RATIO,
    );
    checkedProjectedOutputFrames(projectedBuf, pvStretch, MAX_PV_STRETCH);

    const planar = deinterleaveAndValidate(seq, chCount, budget);
    const nextStates = this._channelsState.map((st) =>
      st.clone(this._config.frameSize, budget),
    );
    const chOutputs: Float64Array[] = [];

    for (let c = 0; c < nextStates.length; c++) {
      budget.charge(1);
      const st = nextStates[c];
      st.inBuf.extendFrom(planar[c]);
      runPvChannelHops(
        st,
        this._window,
        this._config,
        pvStretch,
        pf,
        budget,
      );
      const resampled = resampleChannel(st, pf, false, null, budget);
      chOutputs.push(resampled);
    }

    const outFrames = chOutputs.length > 0 ? chOutputs[0].length : 0;
    for (let c = 0; c < chOutputs.length; c++) {
      if (chOutputs[c].length !== outFrames) {
        throw TimePitchError.shapeMismatch(
          "channel output frame mismatch in PhaseVocoder",
        );
      }
    }

    const out = interleaveCanonicalOutput(chOutputs, outFrames, chCount, budget);
    this._channelsState = nextStates;
    this._totalInFrames += inputFrames;
    this._targetOutFramesF += inputFrames * this._config.timeRatio;
    this._targetPvFramesF += inputFrames * pvStretch;
    this._totalOutFrames += outFrames;
    return out;
  }

  /** Flush remaining buffered audio at end of stream; atomic on error. */
  flush(): Float64Array {
    return this.flushWithBudget(new WorkBudget());
  }

  flushWithBudget(budget: WorkBudget): Float64Array {
    assertWorkBudget(budget);
    if (
      this._totalInFrames === 0 &&
      this._channelsState[0].inBuf.length === 0
    ) {
      return new Float64Array(0);
    }

    const targetTotal = Math.max(0, Math.round(this._targetOutFramesF));
    const remainingFrames = Math.max(0, targetTotal - this._totalOutFrames);
    if (remainingFrames > MAX_OUTPUT_FRAMES) {
      throw TimePitchError.limitExceeded(
        "MAX_OUTPUT_FRAMES",
        remainingFrames,
        MAX_OUTPUT_FRAMES,
      );
    }

    const pf = this.pitchFactor();
    const pvStretch = this._config.timeRatio * pf;
    const frameSize = this._config.frameSize;
    const chCount = this._config.channels;
    const neededPvTotal = Math.max(
      Math.ceil(this._targetPvFramesF) + SINC_HALF_TAPS + 4,
      Math.ceil(
        this._channelsState[0].resamplePos + remainingFrames * pf,
      ) +
        SINC_HALF_TAPS +
        4,
    );

    const nextStates = this._channelsState.map((st) =>
      st.clone(frameSize, budget),
    );
    const chOutputs: Float64Array[] = [];

    for (let c = 0; c < nextStates.length; c++) {
      budget.charge(1);
      const st = nextStates[c];
      const remainingPv = Math.max(0, neededPvTotal - st.pvOutBase);
      if (remainingPv > MAX_OUTPUT_FRAMES + 64) {
        throw TimePitchError.limitExceeded(
          "MAX_OUTPUT_FRAMES",
          remainingPv,
          MAX_OUTPUT_FRAMES,
        );
      }
      while (st.pvOutBase + st.pvOutBuf.length < neededPvTotal) {
        budget.charge(1);
        const aNomGlobal = Math.max(0, Math.round(st.nextAPos));
        const aNomLocal = Math.max(0, aNomGlobal - st.inBase);
        const minLen = aNomLocal + frameSize;
        if (st.inBuf.length < minLen) {
          const pad = minLen - st.inBuf.length;
          budget.charge(pad);
          st.inBuf.extendZeros(pad);
        }
        const before = st.pvOutBuf.length;
        runPvChannelHops(
          st,
          this._window,
          this._config,
          pvStretch,
          pf,
          budget,
        );
        if (st.pvOutBuf.length === before) {
          const missing = Math.max(
            0,
            neededPvTotal - (st.pvOutBase + st.pvOutBuf.length),
          );
          const take = Math.min(missing, frameSize);
          budget.charge(take);
          for (let i = 0; i < take; i++) {
            const norm = st.olaNorm[i];
            const v =
              norm > COLA_NORM_FLOOR ? st.olaBuf[i] / norm : st.olaBuf[i];
            st.pvOutBuf.push(canonicalizeOutputSample(v));
          }
          if (take < missing) {
            const pad = missing - take;
            budget.charge(pad);
            st.pvOutBuf.extendZeros(pad);
          }
          break;
        }
      }

      const outCh = resampleChannel(
        st,
        pf,
        true,
        remainingFrames,
        budget,
      );
      chOutputs.push(
        outCh.length === remainingFrames
          ? outCh
          : outCh.subarray(0, remainingFrames),
      );
    }

    const out = interleaveCanonicalOutput(
      chOutputs,
      remainingFrames,
      chCount,
      budget,
    );
    for (let c = 0; c < nextStates.length; c++) {
      nextStates[c].reset();
    }
    this._channelsState = nextStates;
    this._totalInFrames = 0;
    this._totalOutFrames = 0;
    this._targetOutFramesF = 0.0;
    this._targetPvFramesF = 0.0;
    return out;
  }

  /** Single-shot offline Phase Vocoder rendering helper. */
  static renderOffline(
    config: PhaseVocoderConfig | PhaseVocoderConfigInit,
    inputSamples: Float64Array | readonly number[],
  ): Float64Array {
    const validated = normalizePhaseVocoderConfig(config);
    const chCount = validated.channels;
    const seq = assertAudioSequence(inputSamples, chCount);
    const inputFrames = seq.length / chCount;
    checkedOutputFrames(inputFrames, validated.timeRatio);
    const pf = Math.pow(2.0, validated.pitchSemitones / 12.0);
    checkedScaledFrames(
      inputFrames,
      validated.timeRatio * pf,
      MAX_PV_STRETCH,
    );
    if (inputFrames === 0) {
      return new Float64Array(0);
    }
    const proc = new PhaseVocoder(validated);
    const budget = new WorkBudget();
    const head = proc.processWithBudget(seq, budget);
    const tail = proc.flushWithBudget(budget);
    const out = new Float64Array(head.length + tail.length);
    out.set(head, 0);
    out.set(tail, head.length);
    return out;
  }
}

/** Partial configuration fields accepted by `PitchShifterConfig`. */
export interface PitchShifterConfigInit {
  sampleRateHz?: number;
  channels?: number;
  pitchSemitones?: number;
  frameSize?: number;
  formantPreserving?: boolean;
  cepstralOrder?: number;
  phaseLocking?: boolean;
  transientReset?: boolean;
}

/** Validated high-level configuration for `PitchShifter`. */
export class PitchShifterConfig {
  readonly sampleRateHz: number;
  readonly channels: number;
  readonly pitchSemitones: number;
  readonly frameSize: number;
  readonly formantPreserving: boolean;
  readonly cepstralOrder: number;
  readonly phaseLocking: boolean;
  readonly transientReset: boolean;

  constructor(init: PitchShifterConfigInit = {}) {
    const rec = assertPlainRecord(
      init,
      "config",
      "must be a PitchShifterConfig",
      (v) => validPitchShifterConfigs.has(v as PitchShifterConfig),
    );
    const rawSr = readOwnProp(rec, "sampleRateHz");
    const rawCh = readOwnProp(rec, "channels");
    const rawPitch = readOwnProp(rec, "pitchSemitones");
    const rawFs = readOwnProp(rec, "frameSize");
    const rawFp = readOwnProp(rec, "formantPreserving");
    const rawCo = readOwnProp(rec, "cepstralOrder");
    const rawPl = readOwnProp(rec, "phaseLocking");
    const rawTrst = readOwnProp(rec, "transientReset");

    const pv = new PhaseVocoderConfig({
      sampleRateHz: (rawSr === undefined ? 48_000.0 : rawSr) as number,
      channels: (rawCh === undefined ? 1 : rawCh) as number,
      timeRatio: 1.0,
      pitchSemitones: (rawPitch === undefined ? 0.0 : rawPitch) as number,
      frameSize: (rawFs === undefined ? 1_024 : rawFs) as number,
      phaseLocking: (rawPl === undefined ? true : rawPl) as boolean,
      transientReset: (rawTrst === undefined ? true : rawTrst) as boolean,
      formantPreserving: (rawFp === undefined ? true : rawFp) as boolean,
      cepstralOrder: (rawCo === undefined ? 32 : rawCo) as number,
    });
    this.sampleRateHz = pv.sampleRateHz;
    this.channels = pv.channels;
    this.pitchSemitones = pv.pitchSemitones;
    this.frameSize = pv.frameSize;
    this.formantPreserving = pv.formantPreserving;
    this.cepstralOrder = pv.cepstralOrder;
    this.phaseLocking = pv.phaseLocking;
    this.transientReset = pv.transientReset;
    Object.freeze(this);
    validPitchShifterConfigs.add(this);
  }

  /** Validate all configuration bounds upfront. */
  validate(): PitchShifterConfig {
    return new PitchShifterConfig(this);
  }
}

function normalizePitchShifterConfig(config: unknown): PitchShifterConfig {
  if (validPitchShifterConfigs.has(config as PitchShifterConfig)) {
    return config as PitchShifterConfig;
  }
  return new PitchShifterConfig(config as PitchShifterConfigInit);
}

/**
 * Streaming and offline pitch shifter with optional cepstral formant preservation.
 */
export class PitchShifter {
  private readonly _vocoder: PhaseVocoder;

  constructor(config: PitchShifterConfig | PitchShifterConfigInit = {}) {
    const v = normalizePitchShifterConfig(config);
    this._vocoder = new PhaseVocoder(
      new PhaseVocoderConfig({
        sampleRateHz: v.sampleRateHz,
        channels: v.channels,
        timeRatio: 1.0,
        pitchSemitones: v.pitchSemitones,
        frameSize: v.frameSize,
        phaseLocking: v.phaseLocking,
        transientReset: v.transientReset,
        formantPreserving: v.formantPreserving,
        cepstralOrder: v.cepstralOrder,
      }),
    );
  }

  /** Process interleaved audio frames. */
  process(inputSamples: Float64Array | readonly number[]): Float64Array {
    return this._vocoder.process(inputSamples);
  }

  /** Process interleaved audio frames using a caller-supplied `WorkBudget`. */
  processWithBudget(
    inputSamples: Float64Array | readonly number[],
    budget: WorkBudget,
  ): Float64Array {
    assertWorkBudget(budget);
    return this._vocoder.processWithBudget(inputSamples, budget);
  }

  /** Flush buffered pitch-shifted tail. */
  flush(): Float64Array {
    return this._vocoder.flush();
  }

  /** Flush buffered pitch-shifted tail using a caller-supplied `WorkBudget`. */
  flushWithBudget(budget: WorkBudget): Float64Array {
    assertWorkBudget(budget);
    return this._vocoder.flushWithBudget(budget);
  }

  /** Reset streaming state. */
  reset(): void {
    this._vocoder.reset();
  }

  /** Atomically update pitch shift in semitones. */
  setPitchSemitones(semitones: number): void {
    this._vocoder.setPitchSemitones(semitones);
  }

  /** Single-shot offline pitch-shift helper. */
  static renderOffline(
    config: PitchShifterConfig | PitchShifterConfigInit,
    inputSamples: Float64Array | readonly number[],
  ): Float64Array {
    const v = normalizePitchShifterConfig(config);
    const proc = new PitchShifter(v);
    const budget = new WorkBudget();
    const head = proc.processWithBudget(inputSamples, budget);
    const tail = proc.flushWithBudget(budget);
    const out = new Float64Array(head.length + tail.length);
    out.set(head, 0);
    out.set(tail, head.length);
    return out;
  }
}
