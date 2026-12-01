/**
 * 8-Channel Unitary Hadamard / Householder Feedback Delay Network Reverb (`FdnReverb`, `FdnMatrix`).
 *
 * Literate Design Notes:
 * - Scales 8 reference primes `[1103, 1327, 1559, 1801, 2089, 2411, 2777, 3187]`
 *   from 48 kHz by `(sampleRateHz / 48_000) * roomSize` and snaps each strictly
 *   upward to 8 distinct prime integers (`>= 2`), guaranteeing pairwise coprimality
 *   (`gcd(d_i, d_j) == 1`).
 * - Per-line RT60 gains `g_i = ftz(min(10^(-3 * d_i / (sr * rt60)), 0.999999))`
 *   satisfy `g_i in {0.0} U [1e-30, 1.0)` and combine with 1-pole damping
 *   `alpha in (0, 1)` and unitary mixing `U` (`Hadamard` or `Householder`),
 *   yielding monotonic Lyapunov tank energy decay under zero input.
 */

import {
  assertOptionalConfigObject,
  convexMix,
  FDN_CHANNELS,
  finalizeEnergySq,
  flushDenormal,
  lowpassPole,
  MAX_PRE_DELAY_MS,
  MAX_ROOM_SIZE,
  MAX_RT60_SECONDS,
  MIN_ROOM_SIZE,
  MIN_RT60_SECONDS,
  readOwnProp,
  RingDelayLine,
  secondsToSamplesChecked,
  ShapeMismatchError,
  StagedDelayView,
  SUBNORMAL_THRESHOLD,
  validateChannelBuffers,
  validateChannels,
  validateNyquistFreq,
  validatePositiveBounded,
  validateRange,
  validateSampleRate,
} from "./errors.js";

/** Reference prime delay lengths in samples at `48_000 Hz` (`~23 ms` to `~66 ms`). */
const REF_PRIMES_48K: readonly number[] = [1103, 1327, 1559, 1801, 2089, 2411, 2777, 3187];

/** Unitary 8x8 Hadamard normalization factor `1 / sqrt(8)`. */
const INV_SQRT_8 = Math.SQRT1_2 * 0.5;

/** Unitary 8x8 feedback scattering matrix topology. */
export enum FdnMatrix {
  /** Normalized 8x8 Walsh-Hadamard orthogonal matrix (`H_8 / sqrt(8)`). */
  Hadamard = "Hadamard",
  /** Normalized 8x8 Householder reflection matrix (`I - 0.25 * 1 * 1^T`). */
  Householder = "Householder",
}

/** Configuration for `FdnReverb`. */
export interface FdnReverbConfig {
  /** Unitary 8x8 scattering matrix (`Hadamard` or `Householder`). */
  matrix: FdnMatrix;
  /** Reverberation decay time (-60 dB) in seconds (`MIN_RT60_SECONDS..=MAX_RT60_SECONDS`). */
  rt60Seconds: number;
  /** Room size multiplier scaling the 8 prime delay lengths (`MIN_ROOM_SIZE..=MAX_ROOM_SIZE`). */
  roomSize: number;
  /** Optional 1-pole high-frequency damping cutoff in Hz (`< 0.495 * sampleRateHz`). */
  dampingHz: number | null;
  /** Pre-delay before tank injection in milliseconds (`0.0..=MAX_PRE_DELAY_MS`). */
  preDelayMs: number;
  /** Dry/wet mix in `[0.0, 1.0]`. */
  mix: number;
}

/** Returns a fresh default `FdnReverbConfig`. */
export function defaultFdnReverbConfig(): FdnReverbConfig {
  return {
    matrix: FdnMatrix.Hadamard,
    rt60Seconds: 1.8,
    roomSize: 1.0,
    dampingHz: null,
    preDelayMs: 12.0,
    mix: 0.25,
  };
}

/** Validates `Partial<FdnReverbConfig>` and returns `[resolved, resolvedDampingHz, preDelayCap]`. */
function validateReverbConfig(
  sampleRateHz: number,
  partial?: Partial<FdnReverbConfig>
): [FdnReverbConfig, number, number] {
  assertOptionalConfigObject(partial, "FdnReverbConfig");
  const defaults = defaultFdnReverbConfig();

  const matrix = readOwnProp(partial, "matrix", defaults.matrix);
  if (matrix !== FdnMatrix.Hadamard && matrix !== FdnMatrix.Householder) {
    throw new ShapeMismatchError(
      "FdnReverbConfig.matrix must be FdnMatrix.Hadamard or FdnMatrix.Householder"
    );
  }

  const rt60Seconds = validatePositiveBounded(
    "rt60Seconds",
    readOwnProp(partial, "rt60Seconds", defaults.rt60Seconds),
    MIN_RT60_SECONDS,
    MAX_RT60_SECONDS
  );
  const roomSize = validateRange(
    "roomSize",
    readOwnProp(partial, "roomSize", defaults.roomSize),
    MIN_ROOM_SIZE,
    MAX_ROOM_SIZE
  );
  const rawDamping = readOwnProp(partial, "dampingHz", defaults.dampingHz);
  const resolvedDampingHz =
    rawDamping === null
      ? Math.min(0.35 * sampleRateHz, 6_000.0)
      : validateNyquistFreq("dampingHz", rawDamping, sampleRateHz);

  const preDelayMs = validateRange(
    "preDelayMs",
    readOwnProp(partial, "preDelayMs", defaults.preDelayMs),
    0.0,
    MAX_PRE_DELAY_MS
  );
  const mix = validateRange(
    "mix",
    readOwnProp(partial, "mix", defaults.mix),
    0.0,
    1.0
  );

  const preCap = Math.max(
    secondsToSamplesChecked("preDelayMs", preDelayMs * 0.001, sampleRateHz),
    2
  );

  return [
    Object.freeze({
      matrix,
      rt60Seconds,
      roomSize,
      dampingHz: rawDamping as number | null,
      preDelayMs,
      mix,
    }),
    resolvedDampingHz,
    preCap,
  ];
}

function isPrime(n: number): boolean {
  if (n < 2) return false;
  if (n === 2 || n === 3) return true;
  if (n % 2 === 0 || n % 3 === 0) return false;
  for (let d = 5; d * d <= n; d += 6) {
    if (n % d === 0 || n % (d + 2) === 0) {
      return false;
    }
  }
  return true;
}

function nextPrime(nStart: number): number {
  let n = nStart;
  if (n <= 2) return 2;
  if (n % 2 === 0) n += 1;
  while (!isPrime(n)) {
    n += 2;
  }
  return n;
}

/** Generates 8 strictly distinct prime delay lengths scaled by sample rate and room size. */
function computePrimeDelayLengths(sampleRateHz: number, roomSize: number): number[] {
  const scale = (sampleRateHz / 48_000.0) * roomSize;
  const out: number[] = [];
  let minNext = 2;
  for (let i = 0; i < FDN_CHANNELS; i++) {
    const scaled = Math.round(REF_PRIMES_48K[i] * scale);
    const candidate = nextPrime(Math.max(scaled, minNext));
    out.push(candidate);
    minNext = candidate + 1;
  }
  return out;
}

/** Applies the selected unitary 8x8 scattering matrix with overflow-safe pre-scaling (CWE-681). */
function applyUnitaryMatrix(
  matrix: FdnMatrix,
  x: Float64Array,
  work: Float64Array,
  out: Float64Array
): void {
  let maxAbs = 0.0;
  for (let i = 0; i < FDN_CHANNELS; i++) {
    maxAbs = Math.max(maxAbs, Math.abs(x[i]));
  }
  const scale = maxAbs > 1.0e290 ? 0.125 : 1.0;
  for (let i = 0; i < FDN_CHANNELS; i++) {
    work[i] = x[i] * scale;
  }

  if (matrix === FdnMatrix.Hadamard) {
    // Fast Walsh-Hadamard Transform (radix-2, 3 iterative stages).
    let step = 1;
    while (step < FDN_CHANNELS) {
      let i = 0;
      while (i < FDN_CHANNELS) {
        for (let j = i; j < i + step; j++) {
          const a = work[j];
          const b = work[j + step];
          work[j] = a + b;
          work[j + step] = a - b;
        }
        i += step * 2;
      }
      step *= 2;
    }
    for (let i = 0; i < FDN_CHANNELS; i++) {
      work[i] *= INV_SQRT_8;
    }
  } else {
    let sum = 0.0;
    for (let i = 0; i < FDN_CHANNELS; i++) {
      sum += work[i];
    }
    const offset = 0.25 * sum;
    for (let i = 0; i < FDN_CHANNELS; i++) {
      work[i] -= offset;
    }
  }

  for (let i = 0; i < FDN_CHANNELS; i++) {
    let rescaled: number;
    if (scale < 1.0) {
      const limit = Number.MAX_VALUE * scale;
      if (work[i] >= limit) {
        rescaled = Number.MAX_VALUE;
      } else if (work[i] <= -limit) {
        rescaled = -Number.MAX_VALUE;
      } else {
        rescaled = work[i] / scale;
      }
    } else {
      rescaled = work[i];
    }
    out[i] = flushDenormal(rescaled);
  }
}

/** Extracts a balanced, norm-bounded output tap for caller `channel` from the 8 tank lines. */
function tapChannelOutput(damped: Float64Array, channel: number): number {
  let maxAbs = 0.0;
  for (let i = 0; i < FDN_CHANNELS; i++) {
    maxAbs = Math.max(maxAbs, Math.abs(damped[i]));
  }
  const scale = maxAbs > 1.0e290 ? 0.125 : 1.0;
  let sum = 0.0;
  const shift = channel % 3;
  for (let i = 0; i < FDN_CHANNELS; i++) {
    const bitA = (i >> shift) & 1;
    const bitB = channel >= 8 ? (i >> 2) & 1 : 0;
    const sign = (bitA ^ bitB) === 0 ? 1.0 : -1.0;
    sum += sign * (damped[i] * scale) * INV_SQRT_8;
  }
  let out: number;
  if (scale < 1.0) {
    const limit = Number.MAX_VALUE * scale;
    if (sum >= limit) {
      out = Number.MAX_VALUE;
    } else if (sum <= -limit) {
      out = -Number.MAX_VALUE;
    } else {
      out = sum / scale;
    }
  } else {
    out = sum;
  }
  return flushDenormal(out);
}

const INTERNAL_TOKEN = Symbol("FdnReverb.internal");

interface FdnReverbInternalInit {
  sampleRateHz: number;
  channels: number;
  config: FdnReverbConfig;
  delayLengths: number[];
  lineGains: Float64Array;
  dampingAlpha: number;
  preDelaySamples: number;
  preDelayLines: RingDelayLine[];
  tankLines: RingDelayLine[];
  lpState: Float64Array;
}

/** 8-Channel Unitary Feedback Delay Network Reverb (DAW06). */
export class FdnReverb {
  readonly #sampleRateHz: number;
  readonly #channels: number;
  readonly #config: FdnReverbConfig;
  readonly #delayLengths: number[];
  readonly #lineGains: Float64Array;
  readonly #dampingAlpha: number;
  readonly #preDelaySamples: number;
  readonly #preDelayLines: RingDelayLine[];
  readonly #tankLines: RingDelayLine[];
  #lpState: Float64Array;

  /** Creates a new `FdnReverb` with 8 mutually prime delay lines. */
  constructor(
    sampleRateHz: number,
    channels: number,
    config?: Partial<FdnReverbConfig>
  ) {
    if ((sampleRateHz as unknown) === INTERNAL_TOKEN) {
      const init = channels as unknown as FdnReverbInternalInit;
      this.#sampleRateHz = init.sampleRateHz;
      this.#channels = init.channels;
      this.#config = init.config;
      this.#delayLengths = init.delayLengths;
      this.#lineGains = init.lineGains;
      this.#dampingAlpha = init.dampingAlpha;
      this.#preDelaySamples = init.preDelaySamples;
      this.#preDelayLines = init.preDelayLines;
      this.#tankLines = init.tankLines;
      this.#lpState = init.lpState;
      return;
    }

    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const [resolved, dampingHz, preDelayCap] = validateReverbConfig(sr, config);

    const delayLengths = computePrimeDelayLengths(sr, resolved.roomSize);
    const lineGains = new Float64Array(FDN_CHANNELS);
    const tankLines: RingDelayLine[] = [];

    for (let i = 0; i < FDN_CHANNELS; i++) {
      const d = delayLengths[i];
      const expArg = (-3.0 * d) / (sr * resolved.rt60Seconds);
      const gRaw = Math.min(Math.pow(10.0, expArg), 0.999_999);
      lineGains[i] = gRaw < SUBNORMAL_THRESHOLD ? 0.0 : gRaw;
      tankLines.push(new RingDelayLine(d));
    }

    const preDelayLines: RingDelayLine[] = [];
    for (let c = 0; c < ch; c++) {
      preDelayLines.push(new RingDelayLine(preDelayCap));
    }

    this.#sampleRateHz = sr;
    this.#channels = ch;
    this.#config = resolved;
    this.#delayLengths = delayLengths;
    this.#lineGains = lineGains;
    this.#dampingAlpha = lowpassPole(dampingHz, sr);
    this.#preDelaySamples = resolved.preDelayMs * 0.001 * sr;
    this.#preDelayLines = preDelayLines;
    this.#tankLines = tankLines;
    this.#lpState = new Float64Array(FDN_CHANNELS);
  }

  /** Resets pre-delay lines, all 8 FDN tank lines, and damping filter states to zero. */
  reset(): void {
    for (const line of this.#preDelayLines) {
      line.reset();
    }
    for (const line of this.#tankLines) {
      line.reset();
    }
    this.#lpState.fill(0.0);
  }

  /** Deep-clones the processor state. */
  clone(): FdnReverb {
    const init: FdnReverbInternalInit = {
      sampleRateHz: this.#sampleRateHz,
      channels: this.#channels,
      config: Object.freeze({ ...this.#config }),
      delayLengths: [...this.#delayLengths],
      lineGains: new Float64Array(this.#lineGains),
      dampingAlpha: this.#dampingAlpha,
      preDelaySamples: this.#preDelaySamples,
      preDelayLines: this.#preDelayLines.map((l) => l.clone()),
      tankLines: this.#tankLines.map((l) => l.clone()),
      lpState: new Float64Array(this.#lpState),
    };
    return new FdnReverb(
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
  config(): FdnReverbConfig {
    return { ...this.#config };
  }

  /** Returns a defensive copy of the 8 mutually prime delay lengths in samples. */
  delayLengths(): number[] {
    return [...this.#delayLengths];
  }

  /**
   * Returns a defensive copy of the 8 per-line RT60 decay gains
   * (`0.0 <= g_i < 1.0`, FTZ-flushed so `g_i === 0.0 || g_i >= SUBNORMAL_THRESHOLD`).
   */
  lineGains(): number[] {
    return Array.from(this.#lineGains);
  }

  /**
   * Computes the exact tank + damping Lyapunov energy `V[n]` over active delay slots
   * and 1-pole filter states (proved monotonically non-increasing on zero input),
   * clamped to `Number.MAX_VALUE` and FTZ-flushed.
   */
  tankEnergy(): number {
    const lpWeight =
      this.#dampingAlpha < 1.0 ? this.#dampingAlpha / (1.0 - this.#dampingAlpha) : 0.0;
    let total = 0.0;
    for (let i = 0; i < FDN_CHANNELS; i++) {
      total += this.#tankLines[i].activeEnergySq(this.#delayLengths[i]);
      const lp = this.#lpState[i];
      if (lpWeight > 0.0 && lp !== 0.0) {
        total += lpWeight * (lp * lp);
      }
    }
    return finalizeEnergySq(total);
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

    const preViews: StagedDelayView[] = this.#preDelayLines.map((l) => l.stagedView(frames));
    const tankViews: StagedDelayView[] = this.#tankLines.map((l) => l.stagedView(frames));
    const nextLp = new Float64Array(this.#lpState);
    const stagedOut: Float64Array[] = [];
    for (let c = 0; c < this.#channels; c++) {
      stagedOut.push(new Float64Array(frames));
    }

    const a = this.#dampingAlpha;
    const oneMinusA = 1.0 - a;
    const mix = this.#config.mix;
    const invSqrtChannels = 1.0 / Math.sqrt(this.#channels);

    const inject = new Float64Array(FDN_CHANNELS);
    const damped = new Float64Array(FDN_CHANNELS);
    const work = new Float64Array(FDN_CHANNELS);
    const scattered = new Float64Array(FDN_CHANNELS);

    for (let f = 0; f < frames; f++) {
      // 1. Pre-delay caller channels and inject orthogonally into the 8 tank channels.
      inject.fill(0.0);
      for (let c = 0; c < this.#channels; c++) {
        const dry = channels[c][f];
        const delayedIn = preViews[c].readFractional(this.#preDelaySamples, dry);
        preViews[c].push(dry);
        const spread = delayedIn * invSqrtChannels;
        const shift = c % 3;
        for (let i = 0; i < FDN_CHANNELS; i++) {
          const sign = ((i >> shift) & 1) === 0 ? 1.0 : -1.0;
          inject[i] += sign * spread * INV_SQRT_8;
        }
      }

      // 2. Read the 8 prime delay lines, apply RT60 gain + 1-pole damping.
      for (let i = 0; i < FDN_CHANNELS; i++) {
        const xI = tankViews[i].readInt(this.#delayLengths[i]);
        const wI = this.#lineGains[i] * xI;
        const yI = flushDenormal(oneMinusA * wI + a * nextLp[i]);
        nextLp[i] = yI;
        damped[i] = yI;
      }

      // 3. Apply unitary 8x8 scattering matrix (Hadamard or Householder).
      applyUnitaryMatrix(this.#config.matrix, damped, work, scattered);

      // 4. Push `inject[i] + scattered[i]` back into delay lines.
      for (let i = 0; i < FDN_CHANNELS; i++) {
        tankViews[i].push(inject[i] + scattered[i]);
      }

      // 5. Tap decorrelated wet outputs per channel and mix with dry.
      for (let c = 0; c < this.#channels; c++) {
        const dry = channels[c][f];
        const wet = tapChannelOutput(damped, c);
        stagedOut[c][f] = convexMix(dry, wet, mix);
      }
    }

    const outTarget = output === undefined ? channels : output;
    for (let c = 0; c < this.#channels; c++) {
      this.#preDelayLines[c].commitStaged(preViews[c], frames);
      outTarget[c].set(stagedOut[c]);
    }
    for (let i = 0; i < FDN_CHANNELS; i++) {
      this.#tankLines[i].commitStaged(tankViews[i], frames);
    }
    this.#lpState = nextLp;
  }
}
