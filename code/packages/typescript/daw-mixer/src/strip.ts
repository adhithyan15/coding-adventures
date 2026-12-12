/**
 * Channel strips, constant-power panning, solo logic, and pre/post-fader aux sends (`DAW02`).
 *
 * ## Signal Flow inside a `ChannelStrip`
 *
 * ```text
 *   input ──► [polarity] ──┬──► [pre-fader AuxSends] ──────────────────► aux bus
 *                          │
 *                          └──► [gain] ──► [mute / solo] ──► [pan] ──┬─► targetBus
 *                                                                    └─► [post-fader AuxSends]
 * ```
 *
 * ## Solo Truth Table
 *
 * | `anySolo`  | `strip.solo` | `strip.mute` | Strip Main/Post-Fader Active? |
 * |------------|--------------|--------------|-------------------------------|
 * | `false`    | `false`      | `false`      | Yes                           |
 * | `false`    | `false`      | `true`       | No (muted)                    |
 * | `true`     | `true`       | `false`      | Yes (soloed)                  |
 * | `true`     | `true`       | `true`       | No (explicit mute overrides)  |
 * | `true`     | `false`      | `*`          | No (silenced by another solo) |
 */

import {
  assertBlocksDisjoint,
  isGenuineAuxSend,
  registerAuxSend,
  registerChannelStrip,
} from "./_internal.js";
import { assertAudioBlock, AudioBlock } from "./block.js";
import {
  clampNumber,
  dbToLinear,
  flushDenormalUnchecked,
  InvalidInputError,
  InvalidRoutingError,
  LimitExceededError,
  MAX_BUSES,
  MAX_SENDS,
  NonFiniteOutputError,
  OutOfRangeError,
  safeFormatValue,
  validateBoolean,
  validateChannels,
  validateFinite,
  validateGainLinear,
  validatePan,
  validateRawFinite,
  validateSafeNonNegInt,
} from "./error.js";

/** Solo behavior policy when toggling solo on a `ChannelStrip`. */
export enum SoloMode {
  /** Soloing a strip automatically clears `solo` on all other strips. */
  Exclusive = "Exclusive",
  /** Multiple strips may be soloed simultaneously (Solo-in-Place). */
  Multi = "Multi",
}

/** Validate that `mode` is a legal `SoloMode` enum value. */
export function validateSoloMode(mode: SoloMode): SoloMode {
  if (mode !== SoloMode.Exclusive && mode !== SoloMode.Multi) {
    throw new InvalidInputError(`invalid SoloMode: ${safeFormatValue(mode)}`);
  }
  return mode;
}

/** Aux send routing tap from a strip or bus into another bus. */
export class AuxSend {
  /** Destination bus index (`0..busCount`). */
  readonly busIndex: number;
  /** Linear send level in `[0.0, MAX_GAIN_LINEAR]`. */
  readonly levelLinear: number;
  /**
   * If `true`, taps after polarity invert and before fader/mute/solo/pan.
   * If `false`, taps post-fader, post-mute/solo, and post-pan.
   */
  readonly preFader: boolean;

  /** Create a validated `AuxSend` from a linear send level. */
  constructor(busIndex: number, levelLinear: number, preFader: boolean) {
    const idx = validateSafeNonNegInt("bus_index", busIndex);
    if (idx >= MAX_BUSES) {
      throw new InvalidRoutingError(`aux send bus_index ${idx} >= MAX_BUSES (${MAX_BUSES})`);
    }
    const level = validateGainLinear(levelLinear);
    const pre = validateBoolean("pre_fader", preFader);
    this.busIndex = idx;
    this.levelLinear = level;
    this.preFader = pre;
    registerAuxSend(this);
    Object.freeze(this);
  }

  /** Create a validated `AuxSend` from a dBFS send level. */
  static fromDb(busIndex: number, levelDb: number, preFader: boolean): AuxSend {
    const level = dbToLinear(levelDb);
    return new AuxSend(busIndex, level, preFader);
  }

  /** Structural equality check. */
  equals(other: unknown): boolean {
    if (!(other instanceof AuxSend) || !isGenuineAuxSend(other)) return false;
    return (
      this.busIndex === other.busIndex &&
      Object.is(this.levelLinear, other.levelLinear) &&
      this.preFader === other.preFader
    );
  }
}

/**
 * Compute constant-power stereo panning gains `[left, right]` for `pan ∈ [-1.0, 1.0]`.
 *
 * Uses the `-3 dB` equal-power law:
 * `θ = (pan + 1) * π/4`, `left = cos(θ)`, `right = sin(θ)`, so `left² + right² == 1.0`.
 * Exact endpoints (`-1.0`, `0.0`, `+1.0`) snap cleanly without trigonometric residuals.
 */
export function constantPowerGains(pan: number): [number, number] {
  const p = validatePan(pan);
  if (p === -1.0) {
    return [1.0, 0.0];
  }
  if (p === 0.0) {
    return [Math.SQRT1_2, Math.SQRT1_2];
  }
  if (p === 1.0) {
    return [0.0, 1.0];
  }
  const theta = (p + 1.0) * (Math.PI / 4.0);
  const left = flushDenormalUnchecked(clampNumber(Math.cos(theta), 0.0, 1.0));
  const right = flushDenormalUnchecked(clampNumber(Math.sin(theta), 0.0, 1.0));
  return [left, right];
}

/**
 * Per-channel pan multiplier for mono, stereo, or multichannel (`<= 16`) blocks.
 *
 * - `totalChannels <= 1`: `1.0` (mono unity)
 * - `totalChannels >= 2`: even channels receive `left`, odd channels receive `right`;
 *   an unpaired final odd channel receives `-3 dB` center (`Math.SQRT1_2`).
 */
export function channelPanGain(
  panGains: readonly [number, number],
  channel: number,
  totalChannels: number
): number {
  if (!Array.isArray(panGains) || panGains.length !== 2) {
    throw new InvalidInputError(
      `panGains must be a [left, right] pair; got ${safeFormatValue(panGains)}`
    );
  }
  const left = validateFinite("pan_gains[0]", panGains[0]);
  const right = validateFinite("pan_gains[1]", panGains[1]);
  const total = validateChannels(totalChannels);
  const ch = validateSafeNonNegInt("channel", channel);
  if (ch >= total) {
    throw new OutOfRangeError("channel", `channel ${ch} >= ${total}`);
  }
  if (total <= 1) {
    return 1.0;
  }
  if (ch % 2 === 0) {
    if (ch + 1 === total) {
      return Math.SQRT1_2;
    }
    return left;
  }
  return right;
}

/** Studio mixer channel strip with gain, mute, solo, polarity invert, pan, and aux sends. */
export class ChannelStrip {
  #gainLinear: number;
  #mute: boolean;
  #solo: boolean;
  #polarityInvert: boolean;
  #pan: number;
  #targetBus: number;
  readonly #sends: AuxSend[];

  /** Create a channel strip routed to `targetBus` (`0..MAX_BUSES`), defaulting to unity gain & center pan. */
  constructor(targetBus = 0) {
    const idx = validateSafeNonNegInt("target_bus", targetBus);
    if (idx >= MAX_BUSES) {
      throw new InvalidRoutingError(`target_bus ${idx} >= MAX_BUSES (${MAX_BUSES})`);
    }
    this.#gainLinear = 1.0;
    this.#mute = false;
    this.#solo = false;
    this.#polarityInvert = false;
    this.#pan = 0.0;
    this.#targetBus = idx;
    this.#sends = [];
    registerChannelStrip(this);
  }

  /** Current linear fader gain (`[0.0, MAX_GAIN_LINEAR]`). */
  get gainLinear(): number {
    return this.#gainLinear;
  }

  /** Whether the strip is muted. */
  get isMuted(): boolean {
    return this.#mute;
  }

  /** Whether the strip is soloed. */
  get isSoloed(): boolean {
    return this.#solo;
  }

  /** Whether phase polarity is inverted (`-1.0` multiplier). */
  get isPolarityInverted(): boolean {
    return this.#polarityInvert;
  }

  /** Current pan position in `[-1.0, 1.0]`. */
  get pan(): number {
    return this.#pan;
  }

  /** Destination bus index. */
  get targetBus(): number {
    return this.#targetBus;
  }

  /** Configured aux sends on this strip (snapshot slice). */
  get sends(): readonly AuxSend[] {
    return this.#sends.slice();
  }

  /** Set linear fader gain (`[0.0, MAX_GAIN_LINEAR]`). */
  setGainLinear(gain: number): void {
    this.#gainLinear = validateGainLinear(gain);
  }

  /** Set fader gain in dBFS (`[MIN_GAIN_DB, MAX_GAIN_DB]`). */
  setGainDb(db: number): void {
    this.#gainLinear = dbToLinear(db);
  }

  /** Set mute flag. */
  setMute(mute: boolean): void {
    this.#mute = validateBoolean("mute", mute);
  }

  /** Set solo flag directly on this strip. */
  setSolo(solo: boolean): void {
    this.#solo = validateBoolean("solo", solo);
  }

  /** Set polarity inversion flag (`true` multiplies samples by `-1.0`). */
  setPolarityInvert(invert: boolean): void {
    this.#polarityInvert = validateBoolean("invert", invert);
  }

  /** Set stereo/multichannel pan in `[-1.0, 1.0]`. */
  setPan(pan: number): void {
    this.#pan = validatePan(pan);
  }

  /** Retarget main strip output bus (`0..MAX_BUSES`). */
  setTargetBus(targetBus: number): void {
    const idx = validateSafeNonNegInt("target_bus", targetBus);
    if (idx >= MAX_BUSES) {
      throw new InvalidRoutingError(`target_bus ${idx} >= MAX_BUSES (${MAX_BUSES})`);
    }
    this.#targetBus = idx;
  }

  /** Attach a validated `AuxSend` to this strip, bounded by `MAX_SENDS`. */
  addSend(send: AuxSend): void {
    if (!(send instanceof AuxSend) || !isGenuineAuxSend(send)) {
      throw new InvalidInputError(`send must be an AuxSend; got ${safeFormatValue(send)}`);
    }
    if (this.#sends.length >= MAX_SENDS) {
      throw new LimitExceededError("MAX_SENDS", this.#sends.length + 1, MAX_SENDS);
    }
    const clean = new AuxSend(send.busIndex, send.levelLinear, send.preFader);
    this.#sends.push(clean);
  }

  /** Evaluate whether the strip's post-fader path is audible given `anySolo`. */
  isAudible(anySolo: boolean): boolean {
    const soloActive = validateBoolean("any_solo", anySolo);
    if (soloActive) {
      return this.#solo && !this.#mute;
    }
    return !this.#mute;
  }

  /** Deep-clone this `ChannelStrip`. */
  clone(): ChannelStrip {
    const copy = new ChannelStrip(this.#targetBus);
    copy.#gainLinear = this.#gainLinear;
    copy.#mute = this.#mute;
    copy.#solo = this.#solo;
    copy.#polarityInvert = this.#polarityInvert;
    copy.#pan = this.#pan;
    for (const s of this.#sends) {
      copy.#sends.push(new AuxSend(s.busIndex, s.levelLinear, s.preFader));
    }
    return copy;
  }

  /**
   * Process `input` through polarity, gain, mute/solo, and constant-power pan
   * atomically into `output`.
   */
  processInto(input: AudioBlock, anySolo: boolean, output: AudioBlock): void {
    assertAudioBlock(input, "input");
    assertAudioBlock(output, "output");
    assertBlocksDisjoint(input, output);
    const soloActive = validateBoolean("any_solo", anySolo);
    input.checkCompatible(output);

    const channels = input.channels;
    const frames = input.frames;
    for (let ch = 0; ch < channels; ch++) {
      const src = input.channelMut(ch);
      for (let f = 0; f < frames; f++) {
        validateRawFinite("sample", src[f]);
      }
    }

    const panGains = constantPowerGains(this.#pan);
    const polarity = this.#polarityInvert ? -1.0 : 1.0;
    const audible = this.isAudible(soloActive);

    if (!audible || this.#gainLinear === 0.0) {
      output.clear();
      return;
    }

    const chGains = new Float64Array(channels);
    for (let ch = 0; ch < channels; ch++) {
      const g = polarity * this.#gainLinear * channelPanGain(panGains, ch, channels);
      if (!Number.isFinite(g)) {
        throw new NonFiniteOutputError();
      }
      chGains[ch] = g;
    }

    // Pre-validate every output sample before mutating `output`.
    for (let ch = 0; ch < channels; ch++) {
      const g = chGains[ch];
      const src = input.channelMut(ch);
      for (let f = 0; f < frames; f++) {
        const v = src[f] * g;
        if (!Number.isFinite(v)) {
          throw new NonFiniteOutputError();
        }
      }
    }

    for (let ch = 0; ch < channels; ch++) {
      const g = chGains[ch];
      const src = input.channelMut(ch);
      const dst = output.channelMut(ch);
      for (let f = 0; f < frames; f++) {
        dst[f] = flushDenormalUnchecked(src[f] * g);
      }
    }
  }
}
