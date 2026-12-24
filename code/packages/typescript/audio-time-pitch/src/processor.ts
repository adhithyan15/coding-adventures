/**
 * @module processor
 *
 * Unified `TimePitchProcessor`, canonical 16-bit PCM RIFF/WAVE export
 * (`renderOfflineWav` returning `Uint8Array`), and STFT + parabolic peak
 * frequency diagnostic (`measurePeakFrequencyHz`) for `AUD02`.
 */

import {
  MAX_INPUT_FRAMES,
  TimePitchError,
  WorkBudget,
  assertAudioSequence,
  assertPlainRecord,
  canonicalizeInputSample,
  checkedInterleavedLen,
  checkedOutputFrames,
  readOwnProp,
  snapshotValidatedSequence,
  validateBoolean,
  validateChannels,
  validateFrameSize,
  validateIntNoBool,
  validatePitchSemitones,
  validateSampleRate,
  validateSearchWindow,
  validateTimeRatio,
  validateTransientThreshold,
} from "./error.js";
import { rfftScalar } from "./fft.js";
import {
  MAX_CEPSTRAL_ORDER,
  PhaseVocoder,
  PhaseVocoderConfig,
  WindowType,
  buildPeriodicWindow,
} from "./vocoder.js";
import { WsolaConfig, WsolaTimeStretcher } from "./wsola.js";

export const PCM_MAX_CHANNELS = 8;
export const PCM_MAX_SAMPLE_RATE_HZ = 192_000.0;
export const PCM_MAX_SAMPLES = 2_880_000;
export const PCM_MAX_DURATION_SECONDS = 60.0;
export const PCM_MAX_WAV_BYTES = 67_108_864;

const PCM16_MIN = -32_768;
const PCM16_MAX = 32_767;

/** Processing algorithm selected by `TimePitchProcessor`. */
export enum TimePitchMode {
  Wsola = "Wsola",
  PhaseVocoder = "PhaseVocoder",
}

function isValidMode(m: unknown): m is TimePitchMode {
  return m === TimePitchMode.Wsola || m === TimePitchMode.PhaseVocoder;
}

function isValidWindowType(w: unknown): w is WindowType {
  return (
    w === WindowType.Rectangular ||
    w === WindowType.Hann ||
    w === WindowType.Hamming ||
    w === WindowType.Blackman
  );
}

/** Partial configuration fields accepted by `TimePitchConfig`. */
export interface TimePitchConfigInit {
  mode?: TimePitchMode;
  sampleRateHz?: number;
  channels?: number;
  timeRatio?: number;
  pitchSemitones?: number;
  frameSize?: number;
  searchWindow?: number;
  window?: WindowType;
  phaseLocking?: boolean;
  transientReset?: boolean;
  transientThreshold?: number;
  formantPreserving?: boolean;
  cepstralOrder?: number;
}

const validTimePitchConfigs = new WeakSet<TimePitchConfig>();

/** Unified configuration for `TimePitchProcessor`. */
export class TimePitchConfig {
  readonly mode: TimePitchMode;
  readonly sampleRateHz: number;
  readonly channels: number;
  readonly timeRatio: number;
  readonly pitchSemitones: number;
  readonly frameSize: number;
  readonly searchWindow: number;
  readonly window: WindowType;
  readonly phaseLocking: boolean;
  readonly transientReset: boolean;
  readonly transientThreshold: number;
  readonly formantPreserving: boolean;
  readonly cepstralOrder: number;

  constructor(init: TimePitchConfigInit = {}) {
    const rec = assertPlainRecord(
      init,
      "config",
      "must be a TimePitchConfig",
      (v) => validTimePitchConfigs.has(v as TimePitchConfig),
    );
    const rawMode = readOwnProp(rec, "mode");
    const rawSr = readOwnProp(rec, "sampleRateHz");
    const rawCh = readOwnProp(rec, "channels");
    const rawTr = readOwnProp(rec, "timeRatio");
    const rawPitch = readOwnProp(rec, "pitchSemitones");
    const rawFs = readOwnProp(rec, "frameSize");
    const rawSw = readOwnProp(rec, "searchWindow");
    const rawWin = readOwnProp(rec, "window");
    const rawPl = readOwnProp(rec, "phaseLocking");
    const rawTrst = readOwnProp(rec, "transientReset");
    const rawTt = readOwnProp(rec, "transientThreshold");
    const rawFp = readOwnProp(rec, "formantPreserving");
    const rawCo = readOwnProp(rec, "cepstralOrder");

    const mode = rawMode === undefined ? TimePitchMode.Wsola : rawMode;
    if (!isValidMode(mode)) {
      throw TimePitchError.invalidParameter("mode", "must be a TimePitchMode");
    }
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
    const sr = validateSampleRate(rawSr === undefined ? 48_000.0 : rawSr);
    const ch = validateChannels(rawCh === undefined ? 1 : rawCh);
    const ratio = validateTimeRatio(rawTr === undefined ? 1.0 : rawTr);
    const pitch = validatePitchSemitones(
      rawPitch === undefined ? 0.0 : rawPitch,
    );
    const fs = validateFrameSize(rawFs === undefined ? 1_024 : rawFs);
    const sw = validateSearchWindow(rawSw === undefined ? 256 : rawSw);
    const tt = validateTransientThreshold(rawTt === undefined ? 2.5 : rawTt);

    if (mode === TimePitchMode.Wsola && pitch !== 0.0) {
      throw TimePitchError.invalidParameter(
        "pitch_semitones",
        "WSOLA mode does not support pitch shifting; use PhaseVocoder",
      );
    }

    this.mode = mode;
    this.sampleRateHz = sr;
    this.channels = ch;
    this.timeRatio = ratio;
    this.pitchSemitones = pitch;
    this.frameSize = fs;
    this.searchWindow = sw;
    this.window = win;
    this.phaseLocking = phaseLocking;
    this.transientReset = transientReset;
    this.transientThreshold = tt;
    this.formantPreserving = formantPreserving;
    this.cepstralOrder = co;
    Object.freeze(this);
    validTimePitchConfigs.add(this);
  }

  /** Validate all configuration bounds upfront. */
  validate(): TimePitchConfig {
    return new TimePitchConfig(this);
  }
}

function normalizeTimePitchConfig(config: unknown): TimePitchConfig {
  if (validTimePitchConfigs.has(config as TimePitchConfig)) {
    return config as TimePitchConfig;
  }
  return new TimePitchConfig(config as TimePitchConfigInit);
}

function quantizePcm16(sample: number): number {
  const bounded = Math.min(1.0, Math.max(-1.0, sample));
  const raw =
    bounded >= 0.0
      ? Math.round(bounded * PCM16_MAX)
      : Math.round(bounded * Math.abs(PCM16_MIN));
  return Math.max(PCM16_MIN, Math.min(PCM16_MAX, raw));
}

function writeAscii4(bytes: Uint8Array, offset: number, text: string): void {
  for (let i = 0; i < 4; i++) {
    bytes[offset + i] = text.charCodeAt(i);
  }
}

/** Unified streaming-safe time-stretching and pitch-shifting processor. */
export class TimePitchProcessor {
  private readonly _mode: TimePitchMode;
  private readonly _inner: WsolaTimeStretcher | PhaseVocoder;

  constructor(config: TimePitchConfig | TimePitchConfigInit = {}) {
    const v = normalizeTimePitchConfig(config);
    this._mode = v.mode;
    if (v.mode === TimePitchMode.Wsola) {
      this._inner = new WsolaTimeStretcher(
        new WsolaConfig({
          sampleRateHz: v.sampleRateHz,
          channels: v.channels,
          timeRatio: v.timeRatio,
          frameSize: v.frameSize,
          searchWindow: v.searchWindow,
        }),
      );
    } else {
      this._inner = new PhaseVocoder(
        new PhaseVocoderConfig({
          sampleRateHz: v.sampleRateHz,
          channels: v.channels,
          timeRatio: v.timeRatio,
          pitchSemitones: v.pitchSemitones,
          frameSize: v.frameSize,
          window: v.window,
          phaseLocking: v.phaseLocking,
          transientReset: v.transientReset,
          transientThreshold: v.transientThreshold,
          formantPreserving: v.formantPreserving,
          cepstralOrder: v.cepstralOrder,
        }),
      );
    }
  }

  /** Active processing mode. */
  mode(): TimePitchMode {
    return this._mode;
  }

  /** Total input frames accepted since construction / `reset`. */
  totalInFrames(): number {
    return this._inner.totalInFrames();
  }

  /** Total output frames emitted since construction / `reset`. */
  totalOutFrames(): number {
    return this._inner.totalOutFrames();
  }

  /** Process interleaved audio frames; leaves state unchanged on error. */
  process(inputSamples: Float64Array | readonly number[]): Float64Array {
    return this._inner.process(inputSamples);
  }

  /** Flush buffered audio at end of stream. */
  flush(): Float64Array {
    return this._inner.flush();
  }

  /** Reset streaming buffers and cursors. */
  reset(): void {
    this._inner.reset();
  }

  /** Single-shot offline rendering helper. */
  static renderOffline(
    config: TimePitchConfig | TimePitchConfigInit,
    inputSamples: Float64Array | readonly number[],
  ): Float64Array {
    const v = normalizeTimePitchConfig(config);
    if (v.mode === TimePitchMode.Wsola) {
      return WsolaTimeStretcher.renderOffline(
        new WsolaConfig({
          sampleRateHz: v.sampleRateHz,
          channels: v.channels,
          timeRatio: v.timeRatio,
          frameSize: v.frameSize,
          searchWindow: v.searchWindow,
        }),
        inputSamples,
      );
    }
    return PhaseVocoder.renderOffline(
      new PhaseVocoderConfig({
        sampleRateHz: v.sampleRateHz,
        channels: v.channels,
        timeRatio: v.timeRatio,
        pitchSemitones: v.pitchSemitones,
        frameSize: v.frameSize,
        window: v.window,
        phaseLocking: v.phaseLocking,
        transientReset: v.transientReset,
        transientThreshold: v.transientThreshold,
        formantPreserving: v.formantPreserving,
        cepstralOrder: v.cepstralOrder,
      }),
      inputSamples,
    );
  }

  /**
   * Render offline and serialize as canonical 16-bit PCM RIFF/WAVE bytes
   * (`Uint8Array`). Validates all PCM/WAV limits before executing DSP.
   */
  static renderOfflineWav(
    config: TimePitchConfig | TimePitchConfigInit,
    inputSamples: Float64Array | readonly number[],
  ): Uint8Array {
    const v = normalizeTimePitchConfig(config);
    const seq = assertAudioSequence(inputSamples, v.channels);
    const totalLen = seq.length;
    const inputFrames = totalLen / v.channels;
    if (inputFrames === 0) {
      throw TimePitchError.pcmExportError(
        "cannot export empty audio buffer to WAV",
      );
    }
    if (v.channels > PCM_MAX_CHANNELS) {
      throw TimePitchError.pcmExportError(
        `channels ${v.channels} exceeds MAX_CHANNELS (${PCM_MAX_CHANNELS})`,
      );
    }
    if (v.sampleRateHz > PCM_MAX_SAMPLE_RATE_HZ) {
      throw TimePitchError.pcmExportError(
        `sample rate ${v.sampleRateHz} exceeds ${PCM_MAX_SAMPLE_RATE_HZ}`,
      );
    }
    const srInt = Math.round(v.sampleRateHz);
    if (Math.abs(v.sampleRateHz - srInt) > 1.0e-9) {
      throw TimePitchError.pcmExportError(
        `sampleRateHz ${v.sampleRateHz} must be integer-valued for WAV`,
      );
    }
    const estOut = checkedOutputFrames(inputFrames, v.timeRatio);
    const estSamples = checkedInterleavedLen(estOut, v.channels);
    if (estSamples > PCM_MAX_SAMPLES) {
      throw TimePitchError.pcmExportError(
        `estimated sample count ${estSamples} exceeds ${PCM_MAX_SAMPLES}`,
      );
    }
    const estDur = estSamples / v.sampleRateHz;
    if (estDur > PCM_MAX_DURATION_SECONDS) {
      throw TimePitchError.pcmExportError(
        `estimated duration ${estDur.toFixed(3)}s exceeds ${PCM_MAX_DURATION_SECONDS}s`,
      );
    }
    const estDataBytes = estSamples * 2;
    if (44 + estDataBytes > PCM_MAX_WAV_BYTES) {
      throw TimePitchError.pcmExportError(
        `estimated WAV size exceeds ${PCM_MAX_WAV_BYTES} bytes`,
      );
    }

    const budget = new WorkBudget();
    const clean = snapshotValidatedSequence(seq, totalLen, v.channels, budget);
    const rendered = TimePitchProcessor.renderOffline(v, clean);
    const outSamples = rendered.length;
    const actualDataBytes = outSamples * 2;
    if (44 + actualDataBytes > PCM_MAX_WAV_BYTES) {
      throw TimePitchError.pcmExportError(
        `actual WAV size exceeds ${PCM_MAX_WAV_BYTES} bytes`,
      );
    }
    const blockAlign = v.channels * 2;
    const wavBytes = new Uint8Array(44 + actualDataBytes);
    const view = new DataView(wavBytes.buffer);

    writeAscii4(wavBytes, 0, "RIFF");
    view.setUint32(4, 36 + actualDataBytes, true);
    writeAscii4(wavBytes, 8, "WAVE");
    writeAscii4(wavBytes, 12, "fmt ");
    view.setUint32(16, 16, true);
    view.setUint16(20, 1, true);
    view.setUint16(22, v.channels, true);
    view.setUint32(24, srInt, true);
    view.setUint32(28, srInt * blockAlign, true);
    view.setUint16(32, blockAlign, true);
    view.setUint16(34, 16, true);
    writeAscii4(wavBytes, 36, "data");
    view.setUint32(40, actualDataBytes, true);

    for (let i = 0; i < outSamples; i++) {
      view.setInt16(44 + i * 2, quantizePcm16(rendered[i]), true);
    }
    return wavBytes;
  }
}

/**
 * Estimate dominant spectral peak frequency in Hz via STFT + parabolic bin
 * interpolation, bounded by `WorkBudget`.
 */
export function measurePeakFrequencyHz(
  signal: Float64Array | readonly number[],
  sampleRateHz: number,
  nFft: number,
): number {
  const sr = validateSampleRate(sampleRateHz);
  const nf = validateFrameSize(nFft);
  const seq = assertAudioSequence(signal, 1);
  const seqLen = seq.length;
  if (seqLen > MAX_INPUT_FRAMES) {
    throw TimePitchError.limitExceeded(
      "MAX_INPUT_FRAMES",
      seqLen,
      MAX_INPUT_FRAMES,
    );
  }
  if (seqLen < nf) {
    throw TimePitchError.invalidParameter(
      "signal",
      `signal length ${seqLen} < nFft ${nf}`,
    );
  }

  const budget = new WorkBudget();
  budget.charge(seqLen);
  const clean = new Float64Array(seqLen);
  const isArr = Array.isArray(seq);
  for (let i = 0; i < seqLen; i++) {
    if (isArr && !Object.prototype.hasOwnProperty.call(seq, i)) {
      throw TimePitchError.nonFiniteInput("sample");
    }
    clean[i] = canonicalizeInputSample(seq[i]);
  }

  const hop = Math.max(1, nf >> 1);
  const win = buildPeriodicWindow(WindowType.Hann, nf);
  const bins = (nf >> 1) + 1;
  const avgMag = new Float64Array(bins);
  const frame = new Float64Array(nf);
  let numFrames = 0;
  let pos = 0;

  while (pos + nf <= clean.length) {
    budget.charge(nf);
    for (let i = 0; i < nf; i++) {
      frame[i] = clean[pos + i] * win[i];
    }
    const spec = rfftScalar(frame, budget);
    budget.charge(bins);
    for (let k = 0; k < bins; k++) {
      avgMag[k] += Math.hypot(spec[2 * k], spec[2 * k + 1]);
    }
    numFrames += 1;
    pos += hop;
  }

  if (numFrames === 0) {
    throw TimePitchError.invalidParameter("signal", "no STFT frames produced");
  }

  let bestK = 1;
  let bestMag = -1.0;
  budget.charge(bins);
  for (let k = 1; k < bins; k++) {
    if (avgMag[k] > bestMag) {
      bestMag = avgMag[k];
      bestK = k;
    }
  }

  let delta = 0.0;
  if (bestK > 0 && bestK < bins - 1) {
    const yL = avgMag[bestK - 1];
    const yC = avgMag[bestK];
    const yR = avgMag[bestK + 1];
    const denom = yL - 2.0 * yC + yR;
    if (Math.abs(denom) > 1.0e-20) {
      delta = Math.max(-0.5, Math.min(0.5, (0.5 * (yL - yR)) / denom));
    }
  }

  return ((bestK + delta) * sr) / nf;
}
