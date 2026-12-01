/**
 * Passive *jawari* curved-bridge nonlinearity and *jiva* cotton-thread buzz (`IND02`).
 *
 * ## Physical Model
 *
 * On Indian plucked and drone instruments (Tanpura, Sitar, Sarod, Veena), strings
 * terminate on a broad, gently curved bridge (*jawari* / *gharach*) rather than a
 * sharp knife-edge saddle:
 *
 * - **Asymmetric grazing contact**: Negative excursions (`x < 0`) press the string
 *   into the curved bone ramp, experiencing stronger contact damping than positive
 *   lifting excursions (`x >= 0`). This asymmetry generates even and odd upper
 *   harmonics while keeping `0 < r(x) <= 1.0`.
 * - **Envelope-modulated formant sweep**: An orthogonal 2x2 Givens-rotation allpass
 *   filter (`sin(theta), cos(theta)`) varies its dispersion angle smoothly with the
 *   vibration envelope, sweeping partial phases without adding energy.
 * - ***Jiva* cotton-thread micro-impulses**: When `jivaThread > 0.0`, subtle grazing
 *   buzz micro-impulses appear near the grazing threshold on the bridge output tap
 *   while loop reflection remains strictly non-expansive (`|R_jawari| <= 1.0`).
 */

import {
  flushDenormalUnchecked,
  readOwn,
  validateConfigObject,
} from "./_internal.js";
import {
  OutOfRangeError,
  ZeroDivisionError,
  validateFinite,
  validateRange,
  validateUnitInterval,
} from "./error.js";

/** Configuration for a passive *jawari* curved bridge. */
export interface JawariConfig {
  /** Bridge grazing curvature intensity in `[0.0, 1.0]`. */
  curvature: number;
  /** Amplitude threshold at which string-bridge grazing becomes prominent, in `[1e-6, 1.0]`. */
  grazingThreshold: number;
  /** *Jiva* cotton-thread buzzing intensity in `[0.0, 1.0]` (prominent on Tanpura). */
  jivaThread: number;
  /** High-frequency reflection brightness in `[0.0, 1.0]`. */
  brightness: number;
  /** Depth of envelope-driven grazing formant sweep in `[0.0, 1.0]`. */
  formantSweepDepth: number;
}

/** Return the default *jawari* bridge configuration. */
export function defaultJawariConfig(): JawariConfig {
  return {
    curvature: 0.65,
    grazingThreshold: 0.15,
    jivaThread: 0.0,
    brightness: 0.72,
    formantSweepDepth: 0.55,
  };
}

/** Preset for a resonant open-*jawari* Tanpura bridge with *jiva* cotton thread. */
export function tanpuraJawariConfig(): JawariConfig {
  return {
    curvature: 0.85,
    grazingThreshold: 0.10,
    jivaThread: 0.72,
    brightness: 0.78,
    formantSweepDepth: 0.80,
  };
}

/** Preset for a Sitar *jawari* bridge (bright harmonic bloom, minimal *jiva* buzz). */
export function sitarJawariConfig(): JawariConfig {
  return {
    curvature: 0.75,
    grazingThreshold: 0.14,
    jivaThread: 0.10,
    brightness: 0.80,
    formantSweepDepth: 0.65,
  };
}

/** Preset for a Sarod bridge (tighter, warmer *chamra*-coupled termination). */
export function sarodJawariConfig(): JawariConfig {
  return {
    curvature: 0.30,
    grazingThreshold: 0.22,
    jivaThread: 0.0,
    brightness: 0.45,
    formantSweepDepth: 0.25,
  };
}

/** Preset for a Rudra / Saraswati Veena bridge (medium curved *kudirai* metallic buzz). */
export function veenaJawariConfig(): JawariConfig {
  return {
    curvature: 0.58,
    grazingThreshold: 0.16,
    jivaThread: 0.18,
    brightness: 0.65,
    formantSweepDepth: 0.50,
  };
}

/** Validate all fields of a `JawariConfig` fail-closed. */
export function validateJawariConfig(rawConfig: unknown): JawariConfig {
  const cfg = validateConfigObject("JawariConfig", rawConfig);
  const gtRaw = validateFinite("grazing_threshold", readOwn(cfg, "grazingThreshold"));
  if (gtRaw === 0.0) {
    throw new ZeroDivisionError("grazing_threshold");
  }
  if (gtRaw < 1.0e-6 || gtRaw > 1.0) {
    throw new OutOfRangeError("grazing_threshold", `must be in [1e-6, 1], got ${gtRaw}`);
  }
  const grazingThreshold = validateRange("grazing_threshold", gtRaw, 1.0e-6, 1.0);
  return {
    curvature: validateUnitInterval("curvature", readOwn(cfg, "curvature")),
    grazingThreshold,
    jivaThread: validateUnitInterval("jiva_thread", readOwn(cfg, "jivaThread")),
    brightness: validateUnitInterval("brightness", readOwn(cfg, "brightness")),
    formantSweepDepth: validateUnitInterval(
      "formant_sweep_depth",
      readOwn(cfg, "formantSweepDepth"),
    ),
  };
}

/**
 * Stateful passive *jawari* curved-bridge termination filter.
 */
export class JawariBridge {
  #config: JawariConfig;
  #envelope: number;
  #lpState: number;
  #apState: number;
  #prevIn: number;

  /** Construct a validated `JawariBridge`. */
  constructor(config: JawariConfig = defaultJawariConfig()) {
    this.#config = validateJawariConfig(config);
    this.#envelope = 0.0;
    this.#lpState = 0.0;
    this.#apState = 0.0;
    this.#prevIn = 0.0;
  }

  /** Return a defensive copy of the active bridge configuration. */
  get config(): JawariConfig {
    return { ...this.#config };
  }

  /** Current smoothed bridge vibration envelope. */
  get envelope(): number {
    return this.#envelope;
  }

  /** Update bridge configuration atomically after validation. */
  setConfig(config: JawariConfig): void {
    this.#config = validateJawariConfig(config);
  }

  /** Reset internal envelope and filter states to `0.0`. */
  reset(): void {
    this.#envelope = 0.0;
    this.#lpState = 0.0;
    this.#apState = 0.0;
    this.#prevIn = 0.0;
  }

  /** Deep-clone this `JawariBridge` preserving filter state. */
  clone(): JawariBridge {
    const copy = new JawariBridge(this.#config);
    copy.#envelope = this.#envelope;
    copy.#lpState = this.#lpState;
    copy.#apState = this.#apState;
    copy.#prevIn = this.#prevIn;
    return copy;
  }

  /**
   * Compute the instantaneous passive reflection factor `R_jawari(incoming)` in `[0.0, 1.0]`.
   *
   * Guaranteed `|R_jawari(x)| <= 1.0` for every finite input `x`.
   */
  effectiveReflectionGain(incoming: number): number {
    const raw = validateFinite("incoming", incoming);
    const x = flushDenormalUnchecked(raw);
    const mag = Math.abs(x);
    const contact = mag / (this.#config.grazingThreshold + mag);
    const asymGain =
      x < 0.0
        ? 1.0 - this.#config.curvature * 0.42 * contact
        : 1.0 - this.#config.curvature * 0.10 * contact;
    const dist =
      Math.abs(x + this.#config.grazingThreshold) / (this.#config.grazingThreshold + 1.0e-6);
    const buzzGate = Math.exp(-dist * dist * 6.0);
    const jivaAtten = 1.0 - 0.08 * this.#config.jivaThread * buzzGate;
    return Math.max(0.0, Math.min(1.0, asymGain * jivaAtten));
  }

  /**
   * Process one incoming string wave sample `incoming` through the passive *jawari* bridge.
   *
   * Returns `[reflectedIntoString, bridgeForceOutput]`.
   */
  reflect(incoming: number): [number, number] {
    const raw = validateFinite("incoming", incoming);
    const clamped = Math.max(-4.0, Math.min(4.0, raw));
    const x = flushDenormalUnchecked(clamped);

    // 1. Track vibration envelope for slow formant dispersion sweep.
    this.#envelope = flushDenormalUnchecked(0.996 * this.#envelope + 0.004 * Math.abs(x));

    // 2. Asymmetric curved-bridge grazing reflection (0 < r <= 1.0).
    const r = this.effectiveReflectionGain(x);
    const grazed = r * x;

    // 3. Passive one-pole bridge damping lowpass (convex combination, gain <= 1.0).
    const lpPole = 0.04 + 0.56 * (1.0 - this.#config.brightness);
    const damped = (1.0 - lpPole) * grazed + lpPole * this.#lpState;
    this.#lpState = flushDenormalUnchecked(damped);

    // 4. Time-varying passive DC-preserving orthogonal symmetric lattice allpass:
    //    Q = [[sin(theta), cos(theta)], [cos(theta), -sin(theta)]] preserves exact
    //    unit energy y^2 + ap_state'^2 == damped^2 + ap_state^2 even when theta varies.
    const envNorm = this.#envelope / (0.20 + this.#envelope);
    const theta = 0.05 + this.#config.formantSweepDepth * 0.22 * envNorm;
    const sinT = Math.sin(theta);
    const cosT = Math.cos(theta);
    const apOut = sinT * damped + cosT * this.#apState;
    this.#apState = flushDenormalUnchecked(cosT * damped - sinT * this.#apState);

    // 5. Bounded jiva cotton-thread grazing micro-impulse on the bridge output tap.
    let bridgeOut = apOut;
    if (this.#config.jivaThread > 0.0 && this.#envelope > 1.0e-5) {
      const dist =
        Math.abs(x + this.#config.grazingThreshold) / (this.#config.grazingThreshold + 1.0e-6);
      const buzzGate = Math.exp(-dist * dist * 6.0);
      const slope = Math.max(-0.8, Math.min(0.8, x - this.#prevIn));
      const microImpulse =
        0.24 *
        this.#config.jivaThread *
        buzzGate *
        slope *
        (this.#envelope / (0.08 + this.#envelope));
      bridgeOut = apOut * (1.0 - 0.12 * this.#config.jivaThread * buzzGate) + microImpulse;
    }

    this.#prevIn = x;
    return [flushDenormalUnchecked(apOut), flushDenormalUnchecked(bridgeOut)];
  }

  /**
   * Instantaneous low-frequency group delay (in samples) contributed by the
   * bridge LP and DC-preserving symmetric lattice allpass.
   */
  nominalGroupDelaySamples(): number {
    const lpPole = 0.04 + 0.56 * (1.0 - this.#config.brightness);
    const lpDelay = lpPole / (1.0 - lpPole);
    const envNorm = this.#envelope / (0.20 + this.#envelope);
    const theta = 0.05 + this.#config.formantSweepDepth * 0.22 * envNorm;
    const sinT = Math.sin(theta);
    const apDelay = (1.0 - sinT) / (1.0 + sinT);
    return lpDelay + apDelay;
  }
}
