/**
 * Band-limited PolyBLEP / PolyBLAMP oscillators with PWM, deterministic
 * `SplitMix64` white noise, and stereo unison stacking (`MAX_UNISON = 8`).
 */

import {
  flushCoeff,
  oscInternals,
  readOwn,
  validateConfigObject,
  validateEnumValue,
  validateMutableFloat64Buffer,
  validateSeedU64,
  validateStereoOutputBuffers,
} from "./_internal.js";
import {
  MAX_DETUNE_CENTS,
  MAX_DUTY_CYCLE,
  MAX_UNISON,
  MIN_DUTY_CYCLE,
  MIN_OSC_FREQ_HZ,
  OSC_NYQUIST_RATIO,
  SplitMix64,
  flushDenormal,
  validateOscFrequency,
  validateRange,
  validateSampleRate,
  validateUnison,
  validateUnit,
} from "./error.js";

const TAU = 2.0 * Math.PI;
const GOLDEN_GAMMA = 0x9e37_79b9_7f4a_7c15n;

/** Oscillator waveform selection. */
export const OscWaveform = Object.freeze({
  /** Band-limited PolyBLEP sawtooth wave (`-1.0..=1.0`). */
  Saw: "Saw",
  /** Band-limited PolyBLEP pulse/square wave with PWM duty cycle (`0.05..=0.95`). */
  Square: "Square",
  /** Band-limited PolyBLAMP triangle wave (`-1.0..=1.0`). */
  Triangle: "Triangle",
  /** Pure sinusoidal wave (`-1.0..=1.0`). */
  Sine: "Sine",
  /** Sub-octave (`0.5 * freqHz`) band-limited PolyBLEP 50% square wave. */
  SubOsc: "SubOsc",
  /** Deterministic `SplitMix64` uniform white noise (`[-1.0, 1.0)`). */
  Noise: "Noise",
} as const);

export type OscWaveform = (typeof OscWaveform)[keyof typeof OscWaveform];

const VALID_WAVEFORMS = new Set<string>(Object.values(OscWaveform));

/** Configuration for `PolyBlepOscillator`. */
export interface PolyBlepOscConfig {
  /** Selected oscillator waveform. */
  waveform: OscWaveform;
  /** Fundamental frequency in Hertz (`[MIN_OSC_FREQ_HZ, 0.495 * sr]`). */
  freqHz: number;
  /** Pulse-width modulation duty cycle for `OscWaveform.Square` (`0.05..=0.95`). */
  dutyCycle: number;
  /** Number of stacked unison voices (`1..=MAX_UNISON`). */
  unisonVoices: number;
  /** Total unison detune spread in cents (`0.0..=1200.0`). */
  detuneCents: number;
  /** Stereo panning width across unison voices (`0.0..=1.0`). */
  stereoSpread: number;
  /** Deterministic PRNG seed used by `OscWaveform.Noise`. */
  seed: bigint;
}

/** Return a fresh default `PolyBlepOscConfig`. */
export function defaultPolyBlepOscConfig(): PolyBlepOscConfig {
  return {
    waveform: OscWaveform.Saw,
    freqHz: 440.0,
    dutyCycle: 0.5,
    unisonVoices: 1,
    detuneCents: 0.0,
    stereoSpread: 0.5,
    seed: 0x504f_4c59_424c_4550n,
  };
}

function validateOscConfig(sr: number, config: unknown): PolyBlepOscConfig {
  validateConfigObject("PolyBlepOscConfig", config);
  const obj = config as object;
  const waveform = validateEnumValue<OscWaveform>(
    "waveform",
    readOwn(obj, "waveform"),
    VALID_WAVEFORMS,
  );
  const freqHz = validateOscFrequency(readOwn(obj, "freqHz"), sr);
  const dutyCycle = validateRange(
    "duty_cycle",
    readOwn(obj, "dutyCycle"),
    MIN_DUTY_CYCLE,
    MAX_DUTY_CYCLE,
  );
  const unisonVoices = validateUnison(readOwn(obj, "unisonVoices"));
  const detuneCents = validateRange(
    "detune_cents",
    readOwn(obj, "detuneCents"),
    0.0,
    MAX_DETUNE_CENTS,
  );
  const stereoSpread = validateUnit("stereo_spread", readOwn(obj, "stereoSpread"));
  const seed = validateSeedU64("seed", readOwn(obj, "seed"));
  return {
    waveform,
    freqHz,
    dutyCycle,
    unisonVoices,
    detuneCents,
    stereoSpread,
    seed,
  };
}

function polyBlep(t: number, dt: number): number {
  if (dt <= 0.0 || dt >= 0.5) {
    return 0.0;
  }
  if (t < dt) {
    const x = t / dt;
    return x + x - x * x - 1.0;
  }
  if (t > 1.0 - dt) {
    const x = (t - 1.0) / dt;
    return x * x + x + x + 1.0;
  }
  return 0.0;
}

function polyBlamp(t: number, dt: number): number {
  if (dt <= 0.0 || dt >= 0.5) {
    return 0.0;
  }
  if (t < dt) {
    const x = 1.0 - t / dt;
    return (dt / 6.0) * x * x * x;
  }
  if (t > 1.0 - dt) {
    const x = 1.0 - (1.0 - t) / dt;
    return (dt / 6.0) * x * x * x;
  }
  return 0.0;
}

function evalWaveform(
  waveform: OscWaveform,
  phase: number,
  subPhase: number,
  dt: number,
  dutyCycle: number,
  rng: SplitMix64,
): number {
  switch (waveform) {
    case OscWaveform.Saw:
      return 2.0 * phase - 1.0 - polyBlep(phase, dt);
    case OscWaveform.Square: {
      const naive = phase < dutyCycle ? 1.0 : -1.0;
      const fallingPhase = phase >= dutyCycle ? phase - dutyCycle : phase + 1.0 - dutyCycle;
      return naive + polyBlep(phase, dt) - polyBlep(fallingPhase, dt);
    }
    case OscWaveform.Triangle: {
      let naive: number;
      if (phase < 0.25) {
        naive = 4.0 * phase;
      } else if (phase < 0.75) {
        naive = 2.0 - 4.0 * phase;
      } else {
        naive = 4.0 * phase - 4.0;
      }
      const pTop = phase >= 0.25 ? phase - 0.25 : phase + 0.75;
      const pBot = phase >= 0.75 ? phase - 0.75 : phase + 0.25;
      return naive - 8.0 * polyBlamp(pTop, dt) + 8.0 * polyBlamp(pBot, dt);
    }
    case OscWaveform.Sine:
      return Math.sin(TAU * phase);
    case OscWaveform.SubOsc: {
      const subDt = 0.5 * dt;
      const naive = subPhase < 0.5 ? 1.0 : -1.0;
      const falling = subPhase >= 0.5 ? subPhase - 0.5 : subPhase + 0.5;
      return naive + polyBlep(subPhase, subDt) - polyBlep(falling, subDt);
    }
    case OscWaveform.Noise:
      return rng.nextBipolarF64();
  }
}

interface UnisonVoiceState {
  phase: number;
  subPhase: number;
  freqRatio: number;
  leftGain: number;
  rightGain: number;
  rng: SplitMix64;
}

/**
 * Band-limited PolyBLEP / PolyBLAMP oscillator with stereo unison up to `MAX_UNISON`.
 */
export class PolyBlepOscillator {
  #sampleRateHz: number;
  #config: PolyBlepOscConfig;
  #voices: UnisonVoiceState[];

  constructor(sampleRateHz: number, config: PolyBlepOscConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const validCfg = validateOscConfig(sr, config);

    this.#sampleRateHz = sr;
    this.#config = validCfg;
    this.#voices = [];
    for (let i = 0; i < MAX_UNISON; i++) {
      this.#voices.push({
        phase: 0.0,
        subPhase: 0.0,
        freqRatio: 1.0,
        leftGain: Math.SQRT1_2,
        rightGain: Math.SQRT1_2,
        rng: new SplitMix64(i),
      });
    }
    this.#rebuildUnisonLayout();
    this.reset();
    oscInternals.set(this, (freqHz: number, dutyCycle: number) =>
      this.#renderFrameModulated(freqHz, dutyCycle),
    );
  }

  /** Returns the configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Returns a frozen copy of the current oscillator configuration. */
  get config(): PolyBlepOscConfig {
    return Object.freeze({ ...this.#config });
  }

  /** Resets oscillator phases and noise generators deterministically. */
  reset(): void {
    const count = this.#config.unisonVoices;
    for (let i = 0; i < MAX_UNISON; i++) {
      const initPhase = count > 1 && i < count ? i / count : 0.0;
      const voice = this.#voices[i];
      voice.phase = initPhase;
      voice.subPhase = 0.5 * initPhase;
      const voiceSeed = BigInt.asUintN(
        64,
        this.#config.seed + BigInt.asUintN(64, BigInt(i) * GOLDEN_GAMMA),
      );
      voice.rng = new SplitMix64(voiceSeed);
    }
  }

  /** Returns a deep copy of this oscillator including phases and RNG state. */
  clone(): PolyBlepOscillator {
    const copy = new PolyBlepOscillator(this.#sampleRateHz, this.#config);
    for (let i = 0; i < MAX_UNISON; i++) {
      const src = this.#voices[i];
      copy.#voices[i] = {
        phase: src.phase,
        subPhase: src.subPhase,
        freqRatio: src.freqRatio,
        leftGain: src.leftGain,
        rightGain: src.rightGain,
        rng: src.rng.clone(),
      };
    }
    return copy;
  }

  #commitFrom(staged: PolyBlepOscillator): void {
    for (let i = 0; i < MAX_UNISON; i++) {
      this.#voices[i] = staged.#voices[i];
    }
  }

  /** Updates fundamental frequency in Hertz (**CWE-20 / CWE-369**). */
  setFrequency(freqHz: number): void {
    this.#config.freqHz = validateOscFrequency(freqHz, this.#sampleRateHz);
  }

  /** Updates square-wave PWM duty cycle (`0.05..=0.95`) (**CWE-20**). */
  setDutyCycle(dutyCycle: number): void {
    this.#config.dutyCycle = validateRange(
      "duty_cycle",
      dutyCycle,
      MIN_DUTY_CYCLE,
      MAX_DUTY_CYCLE,
    );
  }

  /** Updates waveform type without resetting phase continuity. */
  setWaveform(waveform: OscWaveform): void {
    this.#config.waveform = validateEnumValue<OscWaveform>(
      "waveform",
      waveform,
      VALID_WAVEFORMS,
    );
  }

  /** Updates unison voice count, detune spread, and stereo spread (**CWE-20 / CWE-400**). */
  setUnison(unisonVoices: number, detuneCents: number, stereoSpread: number): void {
    const u = validateUnison(unisonVoices);
    const d = validateRange("detune_cents", detuneCents, 0.0, MAX_DETUNE_CENTS);
    const s = validateUnit("stereo_spread", stereoSpread);
    this.#config.unisonVoices = u;
    this.#config.detuneCents = d;
    this.#config.stereoSpread = s;
    this.#rebuildUnisonLayout();
  }

  #rebuildUnisonLayout(): void {
    const n = this.#config.unisonVoices;
    for (let i = 0; i < MAX_UNISON; i++) {
      const v = this.#voices[i];
      if (i >= n) {
        v.freqRatio = 1.0;
        v.leftGain = 0.0;
        v.rightGain = 0.0;
        continue;
      }
      if (n === 1) {
        v.freqRatio = 1.0;
        v.leftGain = Math.SQRT1_2;
        v.rightGain = Math.SQRT1_2;
      } else {
        const pos = (2.0 * i) / (n - 1) - 1.0;
        const cents = pos * (this.#config.detuneCents * 0.5);
        const ratio = Math.pow(2.0, cents / 1200.0);
        const pan = pos * this.#config.stereoSpread;
        const theta = (pan + 1.0) * 0.25 * Math.PI;
        v.freqRatio = flushCoeff(ratio);
        v.leftGain = flushCoeff(Math.cos(theta));
        v.rightGain = flushCoeff(Math.sin(theta));
      }
    }
  }

  #renderFrameModulated(freqHz: number, dutyCycle: number): [number, number] {
    const n = this.#config.unisonVoices;
    const invN = 1.0 / n;
    const maxHz = OSC_NYQUIST_RATIO * this.#sampleRateHz;
    const invSr = 1.0 / this.#sampleRateHz;
    const wf = this.#config.waveform;

    let sumL = 0.0;
    let sumR = 0.0;

    for (let i = 0; i < n; i++) {
      const v = this.#voices[i];
      const rawFreq = freqHz * v.freqRatio;
      const voiceFreq = Math.max(MIN_OSC_FREQ_HZ, Math.min(maxHz, rawFreq));
      const dt = flushCoeff(voiceFreq * invSr);
      const sample = evalWaveform(wf, v.phase, v.subPhase, dt, dutyCycle, v.rng);
      sumL += sample * v.leftGain;
      sumR += sample * v.rightGain;

      let nextPhase = v.phase + dt;
      if (nextPhase >= 1.0) {
        nextPhase -= 1.0;
      }
      v.phase = nextPhase;

      let nextSub = v.subPhase + 0.5 * dt;
      if (nextSub >= 1.0) {
        nextSub -= 1.0;
      }
      v.subPhase = nextSub;
    }

    return [flushCoeff(sumL * invN), flushCoeff(sumR * invN)];
  }

  /** Advances the oscillator by one frame and returns `[left, right]` stereo samples. */
  nextStereoSample(): [number, number] {
    const [l, r] = this.#renderFrameModulated(
      this.#config.freqHz,
      this.#config.dutyCycle,
    );
    return [flushDenormal(l), flushDenormal(r)];
  }

  /** Advances the oscillator by one frame and returns a mono equal-power sum. */
  nextSample(): number {
    const [l, r] = this.nextStereoSample();
    return flushDenormal((l + r) * Math.SQRT1_2);
  }

  /** Renders a mono block transactionally: never mutates `out` or `this` on error. */
  processBlock(out: Float64Array): void {
    const frames = validateMutableFloat64Buffer("out", out);
    if (frames === 0) {
      return;
    }
    const staged = this.clone();
    const buf = new Float64Array(frames);
    for (let i = 0; i < frames; i++) {
      buf[i] = staged.nextSample();
    }
    this.#commitFrom(staged);
    out.set(buf);
  }

  /** Renders a stereo block transactionally: never mutates `left`, `right`, or `this` on error. */
  renderStereoBlock(left: Float64Array, right: Float64Array): void {
    const frames = validateStereoOutputBuffers(left, right);
    if (frames === 0) {
      return;
    }
    const staged = this.clone();
    const outL = new Float64Array(frames);
    const outR = new Float64Array(frames);
    for (let i = 0; i < frames; i++) {
      const [l, r] = staged.nextStereoSample();
      outL[i] = l;
      outR[i] = r;
    }
    this.#commitFrom(staged);
    left.set(outL);
    right.set(outR);
  }
}
