/**
 * Modulated Stereo & Ping-Pong Tape Delay (`TapeDelay`, `DelayMode`).
 *
 * Literate Design Notes:
 * - Implements 4-point cubic Hermite fractional delay interpolation up to
 *   `MAX_DELAY_SECONDS` (10.0 s), with linear feedforward interpolation below
 *   2.0 samples and feedback read >= 1.0 samples to avoid algebraic loops.
 * - Feedback is bounded to `|g| <= MAX_FEEDBACK` (0.995). Combined with a passive
 *   1-pole lowpass (`|H_lp| <= 1`) and odd passive `tanh` soft saturation
 *   (`|sat(u)| <= |u|`), closed-loop ringdown energy decays strictly on zero input.
 */

import {
  advancePhase,
  assertOptionalConfigObject,
  clampScalar,
  convexMix,
  finalizeEnergySq,
  flushDenormal,
  lowpassPole,
  MAX_DELAY_SECONDS,
  MAX_DRIVE,
  MAX_LFO_RATE_HZ,
  MAX_MOD_DEPTH_MS,
  readOwnProp,
  RingDelayLine,
  secondsToSamplesChecked,
  ShapeMismatchError,
  StagedDelayView,
  validateChannelBuffers,
  validateChannels,
  validateFeedback,
  validateNyquistFreq,
  validateRange,
  validateSampleRate,
} from "./errors.js";

/** Stereo routing topology for `TapeDelay`. */
export enum DelayMode {
  /** Independent per-channel feedback loops. */
  Stereo = "Stereo",
  /** Cross-channel feedback (`c` feeds from `(c + 1) % channels`; L <-> R in stereo). */
  PingPong = "PingPong",
}

/** Configuration for `TapeDelay`. */
export interface TapeDelayConfig {
  /** Delay routing topology (`Stereo` or `PingPong`). */
  mode: DelayMode;
  /** Primary delay time in seconds (`0.0..=MAX_DELAY_SECONDS`). */
  delaySeconds: number;
  /** Optional separate right/odd-channel delay time in seconds (`0.0..=MAX_DELAY_SECONDS`). */
  rightDelaySeconds: number | null;
  /** Feedback gain `g` in `[-MAX_FEEDBACK, MAX_FEEDBACK]` (`|g| <= 0.995`). */
  feedback: number;
  /** Optional 1-pole lowpass cutoff in Hz (`< 0.495 * sampleRateHz`); `null` uses safe default. */
  dampingHz: number | null;
  /** Wow/flutter LFO rate in Hz (`0.0..=MAX_LFO_RATE_HZ`). */
  wowFlutterRateHz: number;
  /** Wow/flutter modulation depth in milliseconds (`0.0..=MAX_MOD_DEPTH_MS`). */
  wowFlutterDepthMs: number;
  /** Tape soft-saturation drive (`0.0..=MAX_DRIVE`, `0.0` bypasses `tanh` shaping). */
  saturationDrive: number;
  /** Dry/wet mix in `[0.0, 1.0]`. */
  mix: number;
}

/** Returns a fresh default `TapeDelayConfig`. */
export function defaultTapeDelayConfig(): TapeDelayConfig {
  return {
    mode: DelayMode.Stereo,
    delaySeconds: 0.25,
    rightDelaySeconds: null,
    feedback: 0.4,
    dampingHz: null,
    wowFlutterRateHz: 0.5,
    wowFlutterDepthMs: 0.5,
    saturationDrive: 1.0,
    mix: 0.35,
  };
}

/** Validates and resolves `Partial<TapeDelayConfig>` into `[resolved, dampingAlpha, neededSamples]`. */
function validateTapeConfig(
  sampleRateHz: number,
  channels: number,
  partial?: Partial<TapeDelayConfig>
): [TapeDelayConfig, number, number] {
  assertOptionalConfigObject(partial, "TapeDelayConfig");
  const defaults = defaultTapeDelayConfig();

  const mode = readOwnProp(partial, "mode", defaults.mode);
  if (mode !== DelayMode.Stereo && mode !== DelayMode.PingPong) {
    throw new ShapeMismatchError("TapeDelayConfig.mode must be DelayMode.Stereo or DelayMode.PingPong");
  }
  if (mode === DelayMode.PingPong && channels < 2) {
    throw new ShapeMismatchError("DelayMode.PingPong requires at least 2 channels");
  }

  const delaySeconds = validateRange(
    "delaySeconds",
    readOwnProp(partial, "delaySeconds", defaults.delaySeconds),
    0.0,
    MAX_DELAY_SECONDS
  );

  const rawRight = readOwnProp(partial, "rightDelaySeconds", defaults.rightDelaySeconds);
  const rightDelaySeconds =
    rawRight === null
      ? null
      : validateRange("rightDelaySeconds", rawRight, 0.0, MAX_DELAY_SECONDS);

  const feedback = validateFeedback(
    "feedback",
    readOwnProp(partial, "feedback", defaults.feedback)
  );

  const rawDamping = readOwnProp(partial, "dampingHz", defaults.dampingHz);
  const resolvedDampingHz =
    rawDamping === null
      ? Math.min(0.35 * sampleRateHz, 6_000.0)
      : validateNyquistFreq("dampingHz", rawDamping, sampleRateHz);

  const wowFlutterRateHz = validateRange(
    "wowFlutterRateHz",
    readOwnProp(partial, "wowFlutterRateHz", defaults.wowFlutterRateHz),
    0.0,
    MAX_LFO_RATE_HZ
  );

  const wowFlutterDepthMs = validateRange(
    "wowFlutterDepthMs",
    readOwnProp(partial, "wowFlutterDepthMs", defaults.wowFlutterDepthMs),
    0.0,
    MAX_MOD_DEPTH_MS
  );

  const saturationDrive = validateRange(
    "saturationDrive",
    readOwnProp(partial, "saturationDrive", defaults.saturationDrive),
    0.0,
    MAX_DRIVE
  );

  const mix = validateRange(
    "mix",
    readOwnProp(partial, "mix", defaults.mix),
    0.0,
    1.0
  );

  const rightS = rightDelaySeconds === null ? delaySeconds : rightDelaySeconds;
  const maxBaseS = Math.max(delaySeconds, rightS);
  const totalS = Math.min(maxBaseS + wowFlutterDepthMs * 0.001, MAX_DELAY_SECONDS);
  const neededSamples = Math.max(
    secondsToSamplesChecked("delaySeconds", totalS, sampleRateHz),
    2
  );
  const alpha = lowpassPole(resolvedDampingHz, sampleRateHz);

  const resolved: TapeDelayConfig = Object.freeze({
    mode,
    delaySeconds,
    rightDelaySeconds,
    feedback,
    dampingHz: rawDamping as number | null,
    wowFlutterRateHz,
    wowFlutterDepthMs,
    saturationDrive,
    mix,
  });
  return [resolved, alpha, neededSamples];
}

/** Odd passive soft saturation `tanh(drive * x) / drive` satisfying `|sat(x)| <= |x|`. */
function tapeSaturate(x: number, drive: number): number {
  if (drive < 1.0e-6) {
    return flushDenormal(x);
  }
  const arg = drive * x;
  const out = Number.isFinite(arg)
    ? Math.tanh(arg) / drive
    : Math.sign(x) / drive;
  return flushDenormal(out);
}

const INTERNAL_TOKEN = Symbol("TapeDelay.internal");

interface TapeDelayInternalInit {
  sampleRateHz: number;
  channels: number;
  config: TapeDelayConfig;
  dampingAlpha: number;
  lines: RingDelayLine[];
  lpState: Float64Array;
  lfoPhase: number;
}

/** Modulated Stereo & Ping-Pong Tape Delay processor (DAW06). */
export class TapeDelay {
  readonly #sampleRateHz: number;
  readonly #channels: number;
  #config: TapeDelayConfig;
  #dampingAlpha: number;
  #lines: RingDelayLine[];
  #lpState: Float64Array;
  #lfoPhase: number;

  /** Creates a new `TapeDelay` sized to the configured delay plus modulation headroom. */
  constructor(
    sampleRateHz: number,
    channels: number,
    config?: Partial<TapeDelayConfig>
  ) {
    if ((sampleRateHz as unknown) === INTERNAL_TOKEN) {
      const init = channels as unknown as TapeDelayInternalInit;
      this.#sampleRateHz = init.sampleRateHz;
      this.#channels = init.channels;
      this.#config = init.config;
      this.#dampingAlpha = init.dampingAlpha;
      this.#lines = init.lines;
      this.#lpState = init.lpState;
      this.#lfoPhase = init.lfoPhase;
      return;
    }

    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const [resolved, alpha, maxDelaySamples] = validateTapeConfig(sr, ch, config);

    this.#sampleRateHz = sr;
    this.#channels = ch;
    this.#config = resolved;
    this.#dampingAlpha = alpha;
    this.#lines = [];
    for (let c = 0; c < ch; c++) {
      this.#lines.push(new RingDelayLine(maxDelaySamples));
    }
    this.#lpState = new Float64Array(ch);
    this.#lfoPhase = 0.0;
  }

  /** Creates a new `TapeDelay` with pre-allocated delay capacity up to `maxDelaySeconds`. */
  static withMaxDelay(
    sampleRateHz: number,
    channels: number,
    maxDelaySeconds: number,
    config?: Partial<TapeDelayConfig>
  ): TapeDelay {
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const maxSec = validateRange("maxDelaySeconds", maxDelaySeconds, 0.0, MAX_DELAY_SECONDS);
    const [resolved, alpha, neededSamples] = validateTapeConfig(sr, ch, config);
    const capSamples = Math.max(
      secondsToSamplesChecked("maxDelaySeconds", maxSec, sr),
      neededSamples
    );

    const lines: RingDelayLine[] = [];
    for (let c = 0; c < ch; c++) {
      lines.push(new RingDelayLine(capSamples));
    }
    const init: TapeDelayInternalInit = {
      sampleRateHz: sr,
      channels: ch,
      config: resolved,
      dampingAlpha: alpha,
      lines,
      lpState: new Float64Array(ch),
      lfoPhase: 0.0,
    };
    return new TapeDelay(
      INTERNAL_TOKEN as unknown as number,
      init as unknown as number
    );
  }

  /** Updates delay configuration transactionally; grows delay buffers only if needed. */
  setConfig(config?: Partial<TapeDelayConfig>): void {
    const [resolved, alpha, neededSamples] = validateTapeConfig(
      this.#sampleRateHz,
      this.#channels,
      config
    );
    if (neededSamples > this.#lines[0].maxDelaySamples) {
      const newLines: RingDelayLine[] = [];
      for (let c = 0; c < this.#channels; c++) {
        newLines.push(this.#lines[c].grow(neededSamples));
      }
      this.#lines = newLines;
    }
    this.#config = resolved;
    this.#dampingAlpha = alpha;
  }

  /** Resets all delay lines, damping filters, and LFO phase to zero. */
  reset(): void {
    for (const line of this.#lines) {
      line.reset();
    }
    this.#lpState.fill(0.0);
    this.#lfoPhase = 0.0;
  }

  /** Deep-clones the processor state for snapshots or testing. */
  clone(): TapeDelay {
    const init: TapeDelayInternalInit = {
      sampleRateHz: this.#sampleRateHz,
      channels: this.#channels,
      config: Object.freeze({ ...this.#config }),
      dampingAlpha: this.#dampingAlpha,
      lines: this.#lines.map((l) => l.clone()),
      lpState: new Float64Array(this.#lpState),
      lfoPhase: this.#lfoPhase,
    };
    return new TapeDelay(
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
  config(): TapeDelayConfig {
    return { ...this.#config };
  }

  /**
   * Returns the Lyapunov delay-line plus damping-filter energy `V[n]` over each
   * channel's active feedback delay window (`V[n] <= V[n-1]` on zero input when
   * `wowFlutterDepthMs === 0.0`), clamped to `Number.MAX_VALUE` and FTZ-flushed.
   */
  totalEnergySq(): number {
    const maxD = this.#lines[0].maxDelaySamples;
    const baseLeftS = this.#config.delaySeconds;
    const baseRightS =
      this.#config.rightDelaySeconds === null ? baseLeftS : this.#config.rightDelaySeconds;
    const modSamples = this.#config.wowFlutterDepthMs * 0.001 * this.#sampleRateHz;
    const a = this.#dampingAlpha;
    const lpWeight = a < 1.0 ? a / (1.0 - a) : 0.0;

    let total = 0.0;
    for (let c = 0; c < this.#channels; c++) {
      const line = this.#lines[c];
      const baseS = c % 2 === 0 ? baseLeftS : baseRightS;
      const dC = clampScalar(baseS * this.#sampleRateHz + modSamples, 1.0, maxD);
      let activeWindowC: number;
      if (this.#config.wowFlutterDepthMs === 0.0 && dC === Math.trunc(dC)) {
        activeWindowC = Math.trunc(dC);
      } else if (dC < 2.0) {
        activeWindowC = 2;
      } else {
        activeWindowC = Math.floor(dC) + 2;
      }
      total += line.activeEnergySq(activeWindowC);
      const lp = this.#lpState[c];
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

    const views: StagedDelayView[] = this.#lines.map((line) => line.stagedView(frames));
    const nextLp = new Float64Array(this.#lpState);
    let phase = this.#lfoPhase;
    const stagedOut: Float64Array[] = [];
    for (let c = 0; c < this.#channels; c++) {
      stagedOut.push(new Float64Array(frames));
    }

    const maxD = this.#lines[0].maxDelaySamples;
    const baseLeftS = this.#config.delaySeconds;
    const baseRightS =
      this.#config.rightDelaySeconds === null ? baseLeftS : this.#config.rightDelaySeconds;
    const depthSamples = this.#config.wowFlutterDepthMs * 0.001 * this.#sampleRateHz;
    const a = this.#dampingAlpha;
    const oneMinusA = 1.0 - a;
    const drive = this.#config.saturationDrive;
    const fb = this.#config.feedback;
    const mix = this.#config.mix;
    const wetTaps = new Float64Array(this.#channels);
    const fbTaps = new Float64Array(this.#channels);

    for (let f = 0; f < frames; f++) {
      const lfoU = 0.5 * (1.0 + Math.sin(phase));
      const modSamples = depthSamples * lfoU;

      for (let c = 0; c < this.#channels; c++) {
        const dry = channels[c][f];
        const baseS = c % 2 === 0 ? baseLeftS : baseRightS;
        const d = clampScalar(baseS * this.#sampleRateHz + modSamples, 0.0, maxD);
        const wet = views[c].readFractional(d, dry);
        const fbTap = d < 1.0 ? views[c].readFractional(1.0, null) : wet;
        wetTaps[c] = wet;
        fbTaps[c] = fbTap;
      }

      for (let c = 0; c < this.#channels; c++) {
        const dry = channels[c][f];
        const srcC =
          this.#config.mode === DelayMode.Stereo ? c : (c + 1) % this.#channels;
        const rawFb = fbTaps[srcC];
        const lp = flushDenormal(oneMinusA * rawFb + a * nextLp[c]);
        nextLp[c] = lp;

        const shaped = tapeSaturate(lp, drive);
        const writeSample = flushDenormal(dry + fb * shaped);
        views[c].push(writeSample);
        stagedOut[c][f] = convexMix(dry, wetTaps[c], mix);
      }

      phase = advancePhase(phase, this.#config.wowFlutterRateHz, this.#sampleRateHz);
    }

    const outTarget = output === undefined ? channels : output;
    for (let c = 0; c < this.#channels; c++) {
      this.#lines[c].commitStaged(views[c], frames);
      outTarget[c].set(stagedOut[c]);
    }
    this.#lpState = nextLp;
    this.#lfoPhase = phase;
  }
}
