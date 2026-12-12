/**
 * Exact `BigInt` (`u64` / `u128`) tempo-map and tick <-> microsecond / sample
 * conversions (DAW03).
 *
 * JavaScript `number` loses integer precision above `2^53 - 1`, whereas SMF
 * tick/microsecond/sample products routinely exceed 53 bits and Warrant models
 * verify exact `u64`/`u128` semantics up to `U64_MAX` (`2^64 - 1`). All timing
 * math in this module uses `BigInt` with explicit `U128_MAX` and `U64_MAX`
 * checked bounds so multi-segment tempo maps never accumulate floating-point
 * drift, divide by zero (CWE-369), or silently overflow (CWE-190).
 */

import {
  ArithmeticOverflowError,
  DEFAULT_TEMPO_US_PER_QUARTER,
  InvalidParameterError,
  LimitExceededError,
  MAX_PPQN,
  MAX_SAMPLE_RATE_HZ,
  MAX_TEMPO_CHANGES,
  MAX_TEMPO_US_PER_QUARTER,
  MIN_PPQN,
  MIN_SAMPLE_RATE_HZ,
  MIN_TEMPO_US_PER_QUARTER,
  U128_MAX,
  U64_MAX,
  flushSubnormal,
  readOwn,
  requireFiniteFloat,
  requireSafeIntInRange,
  requireU64BigInt,
  safeFormatValue,
} from "./error.js";
import { MidiEventKind } from "./midi.js";
import { MidiFile, validateMidiFile } from "./smf.js";

const MICROS_PER_SECOND = 1_000_000n;

function checkedMulU128(a: bigint, b: bigint, context: string): bigint {
  const prod = a * b;
  if (prod > U128_MAX) {
    throw new ArithmeticOverflowError(context);
  }
  return prod;
}

function checkedAddU128(a: bigint, b: bigint, context: string): bigint {
  const sum = a + b;
  if (sum > U128_MAX) {
    throw new ArithmeticOverflowError(context);
  }
  return sum;
}

function checkedToU64(value: bigint, context: string): bigint {
  if (value < 0n || value > U64_MAX) {
    throw new ArithmeticOverflowError(context);
  }
  return value;
}

function checkedAddU64(a: bigint, b: bigint, context: string): bigint {
  const sum = a + b;
  if (sum > U64_MAX) {
    throw new ArithmeticOverflowError(context);
  }
  return sum;
}

/** Validate PPQN (`1..=32_767`, rejecting zero against CWE-369). */
export function validatePpqn(ppqn: number): number {
  return requireSafeIntInRange("ppqn", ppqn, MIN_PPQN, MAX_PPQN);
}

/** Validate `SetTempo` value in microseconds per quarter note (`1..=16_777_215`). */
export function validateTempoUs(usPerQuarter: number): number {
  return requireSafeIntInRange(
    "us_per_quarter",
    usPerQuarter,
    MIN_TEMPO_US_PER_QUARTER,
    MAX_TEMPO_US_PER_QUARTER
  );
}

/** Validate audio sample rate in Hertz (`1..=384_000`, rejecting zero against CWE-369). */
export function validateSampleRate(sampleRateHz: number): number {
  return requireSafeIntInRange(
    "sample_rate_hz",
    sampleRateHz,
    MIN_SAMPLE_RATE_HZ,
    MAX_SAMPLE_RATE_HZ
  );
}

/**
 * Convert a finite BPM (`beats per minute`) to microseconds per quarter note
 * (`1..=16_777_215`).
 */
export function bpmToUsPerQuarter(bpm: number): number {
  const rawBpm = requireFiniteFloat("bpm", bpm);
  if (rawBpm <= 0) {
    throw new InvalidParameterError(
      "bpm",
      `BPM must be finite and positive, got ${rawBpm}`
    );
  }
  const cleanBpm = flushSubnormal(rawBpm);
  if (cleanBpm <= 0) {
    throw new InvalidParameterError(
      "bpm",
      `BPM below subnormal FTZ threshold, got ${rawBpm}`
    );
  }
  const usFloat = Math.round(60_000_000.0 / cleanBpm);
  if (
    !Number.isFinite(usFloat) ||
    usFloat < MIN_TEMPO_US_PER_QUARTER ||
    usFloat > MAX_TEMPO_US_PER_QUARTER
  ) {
    throw new InvalidParameterError(
      "bpm",
      `BPM ${rawBpm} yields out-of-range MIDI tempo ${usFloat} us/quarter`
    );
  }
  return usFloat;
}

/** Validated elapsed microseconds returned by `ticksToMicrosCount`. */
export interface MicrosCount {
  /** Elapsed microseconds (`u64` BigInt). */
  readonly micros: bigint;
}

/** Validated discrete sample frame count returned by `ticksToSampleCount`. */
export interface SampleCount {
  /** Discrete audio sample frame count (`u64` BigInt). */
  readonly samples: bigint;
}

/**
 * Exact integer conversion of `deltaTicks` to microseconds at constant tempo
 * (CWE-190 / CWE-369).
 */
export function ticksToMicrosChecked(
  deltaTicks: bigint | number,
  ppqn: number,
  usPerQuarter: number
): bigint {
  const ticks = requireU64BigInt("delta_ticks", deltaTicks);
  const p = BigInt(validatePpqn(ppqn));
  const us = BigInt(validateTempoUs(usPerQuarter));
  const num = checkedMulU128(ticks, us, "ticks_to_micros numerator");
  return checkedToU64(num / p, "ticks_to_micros result");
}

/** Checked wrapper returning a frozen `MicrosCount` record for Warrant binding. */
export function ticksToMicrosCount(
  deltaTicks: bigint | number,
  ppqn: number,
  usPerQuarter: number
): MicrosCount {
  return Object.freeze({
    micros: ticksToMicrosChecked(deltaTicks, ppqn, usPerQuarter),
  });
}

/**
 * Exact integer conversion of `deltaTicks` to discrete audio sample frames at
 * constant tempo (CWE-190 / CWE-369).
 */
export function ticksToSamplesChecked(
  deltaTicks: bigint | number,
  ppqn: number,
  usPerQuarter: number,
  sampleRateHz: number
): bigint {
  const ticks = requireU64BigInt("delta_ticks", deltaTicks);
  const p = BigInt(validatePpqn(ppqn));
  const us = BigInt(validateTempoUs(usPerQuarter));
  const sr = BigInt(validateSampleRate(sampleRateHz));
  const num1 = checkedMulU128(ticks, us, "ticks_to_samples numerator");
  const num = checkedMulU128(num1, sr, "ticks_to_samples numerator");
  const den = p * MICROS_PER_SECOND;
  return checkedToU64(num / den, "ticks_to_samples result");
}

/** Checked wrapper returning a frozen `SampleCount` record for Warrant binding. */
export function ticksToSampleCount(
  deltaTicks: bigint | number,
  ppqn: number,
  usPerQuarter: number,
  sampleRateHz: number
): SampleCount {
  return Object.freeze({
    samples: ticksToSamplesChecked(deltaTicks, ppqn, usPerQuarter, sampleRateHz),
  });
}

/**
 * Exact integer conversion of `micros` to MIDI ticks at constant tempo
 * (CWE-190 / CWE-369).
 */
export function microsToTicksChecked(
  micros: bigint | number,
  ppqn: number,
  usPerQuarter: number
): bigint {
  const m = requireU64BigInt("micros", micros);
  const p = BigInt(validatePpqn(ppqn));
  const us = BigInt(validateTempoUs(usPerQuarter));
  const num = checkedMulU128(m, p, "micros_to_ticks numerator");
  return checkedToU64(num / us, "micros_to_ticks result");
}

/**
 * Exact integer conversion of discrete audio `samples` to MIDI ticks at
 * constant tempo (CWE-190 / CWE-369).
 */
export function samplesToTicksChecked(
  samples: bigint | number,
  ppqn: number,
  usPerQuarter: number,
  sampleRateHz: number
): bigint {
  const smp = requireU64BigInt("samples", samples);
  const p = BigInt(validatePpqn(ppqn));
  const us = BigInt(validateTempoUs(usPerQuarter));
  const sr = BigInt(validateSampleRate(sampleRateHz));
  const num1 = checkedMulU128(smp, p, "samples_to_ticks numerator");
  const num = checkedMulU128(num1, MICROS_PER_SECOND, "samples_to_ticks numerator");
  const den = us * sr;
  return checkedToU64(num / den, "samples_to_ticks result");
}

/** Input shape accepted when constructing a `TempoMap`. */
export interface TempoChangeInput {
  readonly tick: bigint | number;
  readonly microsecondsPerQuarter: number;
}

/** A single `SetTempo` breakpoint at an absolute MIDI tick position. */
export interface TempoChange {
  /** Absolute tick position where this tempo takes effect (`u64` BigInt). */
  readonly tick: bigint;
  /** Quarter-note duration in microseconds (`1..=16_777_215`). */
  readonly microsecondsPerQuarter: number;
}

/** Piecewise-constant SMF tempo map with exact `u128` rational `BigInt` conversions. */
export class TempoMap {
  readonly ticksPerQuarter: number;
  readonly #changes: readonly TempoChange[];

  constructor(ticksPerQuarter: number, changes: readonly TempoChangeInput[]) {
    const ppqn = validatePpqn(ticksPerQuarter);
    if (!Array.isArray(changes)) {
      throw new InvalidParameterError("tempo_changes", "changes must be an array");
    }
    if (changes.length > MAX_TEMPO_CHANGES) {
      throw new LimitExceededError("MAX_TEMPO_CHANGES", changes.length, MAX_TEMPO_CHANGES);
    }

    const normalized: Array<{ tick: bigint; microsecondsPerQuarter: number }> = [];
    for (let i = 0; i < changes.length; i++) {
      const entry = changes[i];
      if (entry === null || entry === undefined || typeof entry !== "object") {
        throw new InvalidParameterError(
          "tempo_changes",
          `tempo change ${i} must be an object, got ${safeFormatValue(entry)}`
        );
      }
      const tick = requireU64BigInt("tick", readOwn(entry, "tick"));
      const us = validateTempoUs(readOwn(entry, "microsecondsPerQuarter") as number);
      if (normalized.length > 0) {
        const last = normalized[normalized.length - 1];
        if (tick < last.tick) {
          throw new InvalidParameterError(
            "tempo_changes",
            `tempo map ticks must be non-decreasing: ${tick} < ${last.tick}`
          );
        }
        if (tick === last.tick) {
          last.microsecondsPerQuarter = us;
          continue;
        }
      } else if (tick > 0n) {
        normalized.push({
          tick: 0n,
          microsecondsPerQuarter: DEFAULT_TEMPO_US_PER_QUARTER,
        });
      }
      normalized.push({ tick, microsecondsPerQuarter: us });
    }

    if (normalized.length === 0) {
      normalized.push({
        tick: 0n,
        microsecondsPerQuarter: DEFAULT_TEMPO_US_PER_QUARTER,
      });
    }
    if (normalized.length > MAX_TEMPO_CHANGES) {
      throw new LimitExceededError("MAX_TEMPO_CHANGES", normalized.length, MAX_TEMPO_CHANGES);
    }

    this.ticksPerQuarter = ppqn;
    this.#changes = Object.freeze(
      normalized.map((c) => Object.freeze({ tick: c.tick, microsecondsPerQuarter: c.microsecondsPerQuarter }))
    );
    Object.freeze(this);
  }

  /** Construct and validate a `TempoMap`. */
  static create(ticksPerQuarter: number, changes: readonly TempoChangeInput[]): TempoMap {
    return new TempoMap(ticksPerQuarter, changes);
  }

  /**
   * Extract a `TempoMap` from all `SetTempo` (`FF 51 03`) Meta events in a `MidiFile`.
   *
   * Runs `file.validate()` upfront before scanning any tracks so malformed or
   * tampered `MidiFile` structures fail closed immediately.
   */
  static fromMidiFile(file: MidiFile): TempoMap {
    if (file instanceof MidiFile) {
      file.validate();
    }
    const validFile = validateMidiFile(file);
    if (validFile.division.kind !== "TicksPerQuarter") {
      throw new InvalidParameterError(
        "division",
        "TempoMap requires TicksPerQuarter (PPQN) time division"
      );
    }
    const ppqn = validatePpqn(validFile.division.ppqn);

    const rawChanges: Array<{ tick: bigint; microsecondsPerQuarter: number }> = [];
    for (let tIdx = 0; tIdx < validFile.tracks.length; tIdx++) {
      const track = validFile.tracks[tIdx];
      let absTick = 0n;
      for (let eIdx = 0; eIdx < track.events.length; eIdx++) {
        const ev = track.events[eIdx];
        absTick = checkedAddU64(
          absTick,
          BigInt(ev.deltaTicks),
          "tempo extraction tick sum"
        );
        const meta = MidiEventKind.asMeta(ev.kind);
        if (meta !== null && meta.kind === "SetTempo") {
          if (rawChanges.length >= MAX_TEMPO_CHANGES) {
            throw new LimitExceededError(
              "MAX_TEMPO_CHANGES",
              rawChanges.length + 1,
              MAX_TEMPO_CHANGES
            );
          }
          rawChanges.push({
            tick: absTick,
            microsecondsPerQuarter: meta.microsecondsPerQuarter,
          });
        }
      }
    }

    // Sort by tick ascending using BigInt comparison (preserving relative order for ties).
    rawChanges.sort((a, b) => (a.tick < b.tick ? -1 : a.tick > b.tick ? 1 : 0));
    return new TempoMap(ppqn, rawChanges);
  }

  /** Return a snapshot of the normalized strictly increasing tempo-change entries. */
  changes(): readonly TempoChange[] {
    return this.#changes.slice();
  }

  #integratedTickUsNum(tick: bigint): bigint {
    let acc = 0n;
    for (let i = 0; i < this.#changes.length; i++) {
      const segStart = this.#changes[i].tick;
      if (tick <= segStart) {
        break;
      }
      const next = i + 1 < this.#changes.length ? this.#changes[i + 1] : null;
      const segEnd = next !== null && next.tick < tick ? next.tick : tick;
      const segTicks = segEnd - segStart;
      const term = checkedMulU128(
        segTicks,
        BigInt(this.#changes[i].microsecondsPerQuarter),
        "tempo map segment numerator"
      );
      acc = checkedAddU128(acc, term, "tempo map accumulated numerator");
    }
    return acc;
  }

  /** Convert an absolute MIDI `tick` into elapsed microseconds (`u64` BigInt) along this tempo map. */
  tickToMicros(tick: bigint | number): bigint {
    const t = requireU64BigInt("tick", tick);
    const num = this.#integratedTickUsNum(t);
    return checkedToU64(num / BigInt(this.ticksPerQuarter), "TempoMap.tickToMicros result");
  }

  /** Convert an absolute MIDI `tick` into elapsed audio sample frames (`u64` BigInt) at `sampleRateHz`. */
  tickToSamples(tick: bigint | number, sampleRateHz: number): bigint {
    const t = requireU64BigInt("tick", tick);
    const sr = BigInt(validateSampleRate(sampleRateHz));
    const num = checkedMulU128(
      this.#integratedTickUsNum(t),
      sr,
      "TempoMap.tickToSamples numerator"
    );
    const den = BigInt(this.ticksPerQuarter) * MICROS_PER_SECOND;
    return checkedToU64(num / den, "TempoMap.tickToSamples result");
  }

  /** Convert elapsed `micros` back into the corresponding MIDI tick (`u64` BigInt) along this tempo map. */
  microsToTick(micros: bigint | number): bigint {
    const m = requireU64BigInt("micros", micros);
    const targetNum = checkedMulU128(
      m,
      BigInt(this.ticksPerQuarter),
      "TempoMap.microsToTick target"
    );
    let acc = 0n;
    for (let i = 0; i < this.#changes.length; i++) {
      const cur = this.#changes[i];
      const us = BigInt(cur.microsecondsPerQuarter);
      if (i + 1 < this.#changes.length) {
        const next = this.#changes[i + 1];
        const segTicks = next.tick - cur.tick;
        const segNum = checkedMulU128(segTicks, us, "TempoMap.microsToTick segment");
        const endAcc = checkedAddU128(acc, segNum, "TempoMap.microsToTick accumulate");
        if (endAcc > targetNum) {
          const offset = checkedToU64((targetNum - acc) / us, "TempoMap.microsToTick offset");
          return checkedAddU64(cur.tick, offset, "TempoMap.microsToTick tick");
        }
        acc = endAcc;
      } else {
        const offset = checkedToU64((targetNum - acc) / us, "TempoMap.microsToTick tail offset");
        return checkedAddU64(cur.tick, offset, "TempoMap.microsToTick tail tick");
      }
    }
    return 0n;
  }

  /** Convert elapsed audio `samples` at `sampleRateHz` back into the corresponding MIDI tick (`u64` BigInt). */
  samplesToTick(samples: bigint | number, sampleRateHz: number): bigint {
    const smp = requireU64BigInt("samples", samples);
    const sr = BigInt(validateSampleRate(sampleRateHz));
    const target1 = checkedMulU128(
      smp,
      BigInt(this.ticksPerQuarter),
      "TempoMap.samplesToTick target"
    );
    const targetNum = checkedMulU128(
      target1,
      MICROS_PER_SECOND,
      "TempoMap.samplesToTick target"
    );
    let acc = 0n;
    for (let i = 0; i < this.#changes.length; i++) {
      const cur = this.#changes[i];
      const rateFactor = BigInt(cur.microsecondsPerQuarter) * sr;
      if (i + 1 < this.#changes.length) {
        const next = this.#changes[i + 1];
        const segTicks = next.tick - cur.tick;
        const segNum = checkedMulU128(segTicks, rateFactor, "TempoMap.samplesToTick segment");
        const endAcc = checkedAddU128(acc, segNum, "TempoMap.samplesToTick accumulate");
        if (endAcc > targetNum) {
          const offset = checkedToU64(
            (targetNum - acc) / rateFactor,
            "TempoMap.samplesToTick offset"
          );
          return checkedAddU64(cur.tick, offset, "TempoMap.samplesToTick tick");
        }
        acc = endAcc;
      } else {
        const offset = checkedToU64(
          (targetNum - acc) / rateFactor,
          "TempoMap.samplesToTick tail offset"
        );
        return checkedAddU64(cur.tick, offset, "TempoMap.samplesToTick tail tick");
      }
    }
    return 0n;
  }
}
