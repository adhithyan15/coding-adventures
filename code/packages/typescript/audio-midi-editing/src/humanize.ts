/**
 * Deterministic `SplitMix64` humanizer for MIDI timing, velocity, and duration
 * in `@coding-adventures/audio-midi-editing` (`AUD09`).
 *
 * Uses zero OS entropy (`capabilities: []`), bounds all jitter caps against
 * `MAX_HUMANIZE_*`, and validates `HumanizeConfig` via `WeakSet` + `Object.freeze`.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  ELEMENT_BYTES_NOTE,
  MAX_HUMANIZE_DURATION_TICKS,
  MAX_HUMANIZE_TIMING_TICKS,
  MAX_HUMANIZE_VELOCITY,
  MAX_TICK,
  MidiEditError,
  safeFormatValue,
  validateBoolStrict,
  validateSafeInt,
  validateU64,
} from "./error.js";
import { PianoRollNote, validateNoteSlice } from "./note.js";
import { SplitMix64 } from "./rng.js";

const validHumanizeConfigs = new WeakSet<HumanizeConfig>();

/** Configuration for deterministic `humanizeNotes`. */
export class HumanizeConfig {
  readonly seed: bigint;
  readonly timingJitterTicks: number;
  readonly velocityJitter: number;
  readonly durationJitterTicks: number;
  readonly preserveNonzeroVelocity: boolean;

  constructor(
    seed: bigint | number,
    timingJitterTicks: number,
    velocityJitter: number,
    durationJitterTicks: number,
    preserveNonzeroVelocity = true,
  ) {
    let s: bigint;
    if (typeof seed === "number") {
      const si = validateSafeInt("seed", seed);
      if (si < 0) {
        throw MidiEditError.invalidParameter("seed", "must be >= 0");
      }
      s = BigInt(si);
    } else {
      s = validateU64("seed", seed);
    }
    const tj = validateSafeInt("timing_jitter_ticks", timingJitterTicks);
    if (tj < 0) {
      throw MidiEditError.invalidParameter("timing_jitter_ticks", "must be >= 0");
    }
    if (tj > MAX_HUMANIZE_TIMING_TICKS) {
      throw MidiEditError.limitExceeded(
        "MAX_HUMANIZE_TIMING_TICKS",
        tj,
        MAX_HUMANIZE_TIMING_TICKS,
      );
    }
    const vj = validateSafeInt("velocity_jitter", velocityJitter);
    if (vj < 0 || vj > MAX_HUMANIZE_VELOCITY) {
      throw MidiEditError.invalidParameter(
        "velocity_jitter",
        `velocity_jitter ${vj} out of 0..=${MAX_HUMANIZE_VELOCITY}`,
      );
    }
    const dj = validateSafeInt("duration_jitter_ticks", durationJitterTicks);
    if (dj < 0) {
      throw MidiEditError.invalidParameter(
        "duration_jitter_ticks",
        "must be >= 0",
      );
    }
    if (dj > MAX_HUMANIZE_DURATION_TICKS) {
      throw MidiEditError.limitExceeded(
        "MAX_HUMANIZE_DURATION_TICKS",
        dj,
        MAX_HUMANIZE_DURATION_TICKS,
      );
    }
    const pnv = validateBoolStrict(
      "preserve_nonzero_velocity",
      preserveNonzeroVelocity,
    );

    this.seed = s;
    this.timingJitterTicks = tj;
    this.velocityJitter = vj;
    this.durationJitterTicks = dj;
    this.preserveNonzeroVelocity = pnv;
    validHumanizeConfigs.add(this);
    Object.freeze(this);
  }

  validate(): HumanizeConfig {
    return new HumanizeConfig(
      this.seed,
      this.timingJitterTicks,
      this.velocityJitter,
      this.durationJitterTicks,
      this.preserveNonzeroVelocity,
    );
  }
}

export function assertHumanizeConfig(value: unknown): HumanizeConfig {
  if (!(value instanceof HumanizeConfig) || !validHumanizeConfigs.has(value)) {
    throw MidiEditError.invalidParameter(
      "config",
      `expected HumanizeConfig, got ${safeFormatValue(value)}`,
    );
  }
  return value.validate();
}

/** Apply deterministic `SplitMix64` timing, velocity, and duration jitter. */
export function humanizeNotes(
  notes: readonly PianoRollNote[],
  config: HumanizeConfig,
  budget?: WorkBudget,
): PianoRollNote[] {
  const cfg = assertHumanizeConfig(config);
  const b = resolveWorkBudget(budget);
  const validNotes = validateNoteSlice(notes, b);

  b.reserveOutput(validNotes.length, ELEMENT_BYTES_NOTE, validNotes.length);
  const rng = new SplitMix64(cfg.seed);
  const out: PianoRollNote[] = new Array(validNotes.length);

  for (let i = 0; i < validNotes.length; i++) {
    const n = validNotes[i];
    const dt = rng.signedRangeNumber(cfg.timingJitterTicks);
    const dv = rng.signedRangeNumber(cfg.velocityJitter);
    const dd = rng.signedRangeNumber(cfg.durationJitterTicks);

    const rawStart = n.startTick + dt;
    let newStart: number;
    if (rawStart <= 0) {
      newStart = 0;
    } else {
      if (rawStart > MAX_TICK) {
        throw MidiEditError.limitExceeded("MAX_TICK", rawStart, MAX_TICK);
      }
      newStart = rawStart;
    }

    const minVel = cfg.preserveNonzeroVelocity && n.velocity > 0 ? 1 : 0;
    const newVel = Math.max(minVel, Math.min(127, n.velocity + dv));

    const newDur = Math.max(1, n.durationTicks + dd);
    const endTick = newStart + newDur;
    if (endTick > MAX_TICK) {
      throw MidiEditError.limitExceeded("MAX_TICK", endTick, MAX_TICK);
    }

    out[i] = PianoRollNote.withMpe(
      newStart,
      newDur,
      n.channel,
      n.note,
      newVel,
      n.pitchBendCents,
      n.timbreCc74,
      n.pressure,
    );
  }

  return out;
}
