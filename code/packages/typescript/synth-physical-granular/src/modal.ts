/**
 * Modal body resonator bank (`ModalResonator`, `ModalMode`) for `SYN03`.
 *
 * Models up to `MAX_MODES = 64` damped 2-pole conjugate resonator modes in
 * normal (coupled) state-space form:
 *
 * ```text
 * u_i[n] = r_i cos(w_i) u_i[n-1] - r_i sin(w_i) v_i[n-1] + A_i x[n]
 * v_i[n] = r_i sin(w_i) u_i[n-1] + r_i cos(w_i) v_i[n-1]
 * ```
 *
 * With `|p_i| = r_i < 1.0`, every mode guarantees exact per-sample passive
 * energy decay (`u_i[n]^2 + v_i[n]^2 <= r_i^2 (u_i[n-1]^2 + v_i[n-1]^2)`)
 * on zero input, FTZ denormal flushing (`1e-30`), and strict transactional
 * `processBlock` error atomicity.
 */

import {
  ScaledSqAccum,
  float64BuffersAlias,
  flushCoeff,
  readOwn,
  validateBlockFrames,
  validateFloat64Buffer,
  validatePlainObject,
  validateSliceFinite,
} from "./_internal.js";
import {
  InvalidInputError,
  LimitExceededError,
  MAX_DECAY_SECONDS,
  MAX_MODES,
  MAX_MODE_AMPLITUDE,
  MIN_DECAY_SECONDS,
  NonFiniteOutputError,
  ShapeMismatchError,
  ZeroDimensionError,
  flushDenormal,
  safeFormatValue,
  validateNyquistFreq,
  validatePositiveBounded,
  validateRange,
  validateSampleRate,
} from "./error.js";

const TWO_PI = 2.0 * Math.PI;
const MAX_POLE_RADIUS = 1.0 - 1.0e-9;
// ln(1000) = 60 dB amplitude decay constant.
const LN_1000 = 6.907_755_278_982_137;

/** Specification for a single damped 2-pole resonant mode in `ModalResonator`. */
export interface ModalMode {
  /** Modal resonant frequency in Hertz (`0 < freqHz < 0.495 * sampleRateHz`). */
  freqHz: number;
  /** 60 dB amplitude decay time in seconds (`decaySeconds > 0`). */
  decaySeconds: number;
  /** Excitation coupling amplitude (`|amplitude| <= MAX_MODE_AMPLITUDE`). */
  amplitude: number;
}

/** Return a fresh default `ModalMode`. */
export function defaultModalMode(): ModalMode {
  return {
    freqHz: 440.0,
    decaySeconds: 1.0,
    amplitude: 1.0,
  };
}

interface CompiledMode {
  readonly c: number;
  readonly s: number;
  readonly r: number;
  readonly gain: number;
  u: number;
  v: number;
}

/** Damped 2-pole modal body resonator bank supporting up to `MAX_MODES = 64` modes (`SYN03`). */
export class ModalResonator {
  readonly #sampleRateHz: number;
  #modes: CompiledMode[];

  /** Construct a `ModalResonator` bank from up to `MAX_MODES = 64` `ModalMode` specs. */
  constructor(sampleRateHz: number, modeSpecs: readonly ModalMode[]) {
    const sr = validateSampleRate(sampleRateHz);
    if (!Array.isArray(modeSpecs)) {
      throw new InvalidInputError(`modeSpecs must be an array; got ${safeFormatValue(modeSpecs)}`);
    }
    if (modeSpecs.length === 0) {
      throw new ZeroDimensionError("modes");
    }
    if (modeSpecs.length > MAX_MODES) {
      throw new LimitExceededError("MAX_MODES", modeSpecs.length, MAX_MODES);
    }

    const minHz = Math.max(1.0e-6 * sr, 1.0e-4);
    const compiled: CompiledMode[] = [];
    for (let i = 0; i < modeSpecs.length; i++) {
      const rawSpec = readOwn(modeSpecs, String(i));
      const spec = validatePlainObject("ModalMode", rawSpec);
      const freqHz = validateNyquistFreq("freq_hz", readOwn(spec, "freqHz"), sr, minHz);
      const decaySeconds = validatePositiveBounded(
        "decay_seconds",
        readOwn(spec, "decaySeconds"),
        MIN_DECAY_SECONDS,
        MAX_DECAY_SECONDS,
      );
      const gain = flushCoeff(
        validateRange("amplitude", readOwn(spec, "amplitude"), -MAX_MODE_AMPLITUDE, MAX_MODE_AMPLITUDE),
      );

      const rawR = Math.min(Math.exp(-LN_1000 / (decaySeconds * sr)), MAX_POLE_RADIUS);
      const r = flushCoeff(rawR);
      const omega = (TWO_PI * freqHz) / sr;
      const c = flushCoeff(r * Math.cos(omega));
      const s = flushCoeff(r * Math.sin(omega));

      compiled.push({ c, s, r, gain, u: 0.0, v: 0.0 });
    }

    this.#sampleRateHz = sr;
    this.#modes = compiled;
    Object.freeze(this);
  }

  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  get modeCount(): number {
    return this.#modes.length;
  }

  /** Return a fresh `Float64Array` copy of the pole radii `|p_i| < 1.0` for all modes. */
  poleRadii(): Float64Array {
    const out = new Float64Array(this.#modes.length);
    for (let i = 0; i < this.#modes.length; i++) {
      out[i] = this.#modes[i].r;
    }
    return out;
  }

  /** Deep-clone this `ModalResonator` including all modal state variables. */
  clone(): ModalResonator {
    const copy = new ModalResonator(this.#sampleRateHz, [defaultModalMode()]);
    copy.#copyFrom(this);
    return copy;
  }

  #copyFrom(src: ModalResonator): void {
    this.#modes = src.#modes.map((m) => ({ ...m }));
  }

  /** Reset all modal state variables `(u_i, v_i)` to zero. */
  reset(): void {
    for (let i = 0; i < this.#modes.length; i++) {
      this.#modes[i].u = 0.0;
      this.#modes[i].v = 0.0;
    }
  }

  /**
   * Apply an instantaneous unit-sample impulse strike of `impulseAmplitude` across all modes.
   * Strictly transactional on error.
   */
  strike(impulseAmplitude: number): void {
    const amp = validateRange(
      "impulse_amplitude",
      impulseAmplitude,
      -MAX_MODE_AMPLITUDE,
      MAX_MODE_AMPLITUDE,
    );
    const nextU = new Float64Array(this.#modes.length);
    for (let i = 0; i < this.#modes.length; i++) {
      const m = this.#modes[i];
      nextU[i] = flushDenormal(m.u + m.gain * amp);
    }
    for (let i = 0; i < this.#modes.length; i++) {
      this.#modes[i].u = nextU[i];
    }
  }

  /**
   * Process `input` through all active resonant modes into `output`.
   * Strictly transactional: never mutates `output` or `this` on error.
   */
  processBlock(input: Float64Array, output: Float64Array): void {
    const inBuf = validateFloat64Buffer("input", input);
    const outBuf = validateFloat64Buffer("output", output);
    if (inBuf.length !== outBuf.length) {
      throw new ShapeMismatchError(`input len ${inBuf.length} != output len ${outBuf.length}`);
    }
    const frames = validateBlockFrames(inBuf.length);
    if (frames > 0 && float64BuffersAlias(inBuf, outBuf)) {
      throw new ShapeMismatchError("input and output buffers must not alias or overlap");
    }
    validateSliceFinite("input", inBuf);
    if (frames === 0) {
      return;
    }

    const stagedModes: CompiledMode[] = this.#modes.map((m) => ({ ...m }));
    const stagedOut = new Float64Array(frames);
    const quarterMax = Number.MAX_VALUE * 0.25;

    for (let f = 0; f < frames; f++) {
      const x = flushDenormal(inBuf[f]);
      let sum = 0.0;
      for (let i = 0; i < stagedModes.length; i++) {
        const m = stagedModes[i];
        const maxUv = Math.max(Math.abs(m.u), Math.abs(m.v));
        let rotU: number;
        let rotV: number;
        if (maxUv > 1.0e300) {
          const us = m.u * 0.25;
          const vs = m.v * 0.25;
          const ru = m.c * us - m.s * vs;
          const rv = m.s * us + m.c * vs;
          if (
            !Number.isFinite(ru) ||
            !Number.isFinite(rv) ||
            Math.abs(ru) > quarterMax ||
            Math.abs(rv) > quarterMax
          ) {
            throw new NonFiniteOutputError();
          }
          rotU = ru * 4.0;
          rotV = rv * 4.0;
        } else {
          rotU = m.c * m.u - m.s * m.v;
          rotV = m.s * m.u + m.c * m.v;
        }

        const uNext = flushDenormal(rotU + m.gain * x);
        const vNext = flushDenormal(rotV);
        m.u = uNext;
        m.v = vNext;
        sum = flushDenormal(sum + uNext);
      }
      stagedOut[f] = sum;
    }

    this.#modes = stagedModes;
    outBuf.set(stagedOut);
  }

  /**
   * Return total modal state energy `sum_i (u_i^2 + v_i^2)`, overflow-safe and FTZ-flushed.
   */
  totalEnergySq(): number {
    const acc = new ScaledSqAccum();
    for (let i = 0; i < this.#modes.length; i++) {
      acc.addWeightedSq(1.0, this.#modes[i].u);
      acc.addWeightedSq(1.0, this.#modes[i].v);
    }
    return acc.finish();
  }
}
