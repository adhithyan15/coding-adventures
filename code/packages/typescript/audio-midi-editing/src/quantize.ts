/**
 * Rhythmic grid quantization, tuplet divisions, MPC-style swing, and repeating
 * groove templates for `@coding-adventures/audio-midi-editing` (`AUD09`).
 *
 * All metrical tick divisions and swung quantization distances use exact
 * `bigint` arithmetic via Warrant v1 operations (`computeTupletGridTicksNat`,
 * `quantizeTickSwungNat`), guaranteeing zero division-by-zero (**CWE-369**) and
 * exact idempotence at `strengthMilli === 1000`.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  ELEMENT_BYTES_NOTE,
  MAX_GRID_TICKS,
  MAX_GROOVE_OFFSET_TICKS,
  MAX_GROOVE_STEPS,
  MAX_SWING_MILLI,
  MAX_SWING_RATIO,
  MAX_TICK,
  MidiEditError,
  copyDenseArray,
  rustRound,
  safeFormatValue,
  validateBoolStrict,
  validateFiniteRange,
  validatePpqn,
  validateSafeInt,
  validateTick,
} from "./error.js";
import { PianoRollNote, validateNoteSlice } from "./note.js";
import {
  computeTupletGridTicksNat,
  quantizeTickSwungNat,
} from "./warrant_ops.js";

/** Standard musical rhythmic grid divisions (`1/1` through `1/64`). */
export enum GridDivision {
  Whole = "Whole",
  Half = "Half",
  Quarter = "Quarter",
  Eighth = "Eighth",
  Sixteenth = "Sixteenth",
  ThirtySecond = "ThirtySecond",
  SixtyFourth = "SixtyFourth",
}

const GRID_QUARTER_RATIO = new Map<GridDivision, readonly [number, number]>([
  [GridDivision.Whole, [4, 1]],
  [GridDivision.Half, [2, 1]],
  [GridDivision.Quarter, [1, 1]],
  [GridDivision.Eighth, [1, 2]],
  [GridDivision.Sixteenth, [1, 4]],
  [GridDivision.ThirtySecond, [1, 8]],
  [GridDivision.SixtyFourth, [1, 16]],
]);

const validTupletRatios = new WeakSet<TupletRatio>();
const validGrooveSteps = new WeakSet<GrooveStep>();
const validGrooveTemplates = new WeakSet<GrooveTemplate>();

/** Tuplet rhythmic ratio: `actualNotes` fit inside `normalNotes` span (`1..=64`). */
export class TupletRatio {
  readonly actualNotes: number;
  readonly normalNotes: number;

  constructor(actualNotes: number, normalNotes: number) {
    const act = validateSafeInt("actual_notes", actualNotes);
    const norm = validateSafeInt("normal_notes", normalNotes);
    if (act === 0) {
      throw MidiEditError.zeroDivision("tuplet.actual_notes");
    }
    if (act < 0 || act > 64) {
      throw MidiEditError.invalidParameter(
        "tuplet.actual_notes",
        `actual_notes ${act} out of 1..=64`,
      );
    }
    if (norm <= 0 || norm > 64) {
      throw MidiEditError.invalidParameter(
        "tuplet.normal_notes",
        `normal_notes ${norm} out of 1..=64`,
      );
    }
    this.actualNotes = act;
    this.normalNotes = norm;
    validTupletRatios.add(this);
    Object.freeze(this);
  }

  static straight(): TupletRatio {
    return new TupletRatio(1, 1);
  }

  static triplet(): TupletRatio {
    return new TupletRatio(3, 2);
  }

  static quintuplet(): TupletRatio {
    return new TupletRatio(5, 4);
  }

  static septuplet(): TupletRatio {
    return new TupletRatio(7, 4);
  }

  static dotted(): TupletRatio {
    return new TupletRatio(2, 3);
  }

  validate(): TupletRatio {
    return new TupletRatio(this.actualNotes, this.normalNotes);
  }
}

export function assertTupletRatio(value: unknown): TupletRatio {
  if (!(value instanceof TupletRatio) || !validTupletRatios.has(value)) {
    throw MidiEditError.invalidParameter(
      "tuplet",
      `expected TupletRatio, got ${safeFormatValue(value)}`,
    );
  }
  return value.validate();
}

/** Compute exact integer grid step duration in ticks (**CWE-369**). */
export function gridTicksChecked(
  ppqn: number,
  division: GridDivision,
  tuplet?: TupletRatio,
): number {
  const p = validatePpqn(ppqn);
  const ratio = GRID_QUARTER_RATIO.get(division);
  if (ratio === undefined) {
    throw MidiEditError.invalidParameter(
      "division",
      `expected GridDivision, got ${safeFormatValue(division)}`,
    );
  }
  const tup =
    tuplet === undefined ? TupletRatio.straight() : assertTupletRatio(tuplet);
  const [qNum, qDen] = ratio;
  const ticks = Number(
    computeTupletGridTicksNat(
      BigInt(p),
      BigInt(qNum),
      BigInt(qDen),
      BigInt(tup.normalNotes),
      BigInt(tup.actualNotes),
    ),
  );
  if (ticks > MAX_GRID_TICKS) {
    throw MidiEditError.limitExceeded("MAX_GRID_TICKS", ticks, MAX_GRID_TICKS);
  }
  return ticks;
}

/** Quantize `tick` onto a swung grid in exact `bigint` arithmetic. */
export function quantizeTickSwungChecked(
  tick: number,
  gridTicks: number,
  strengthMilli: number,
  swingMilli: number,
): number {
  const t = validateTick("tick", tick);
  const g = validateSafeInt("grid_ticks", gridTicks);
  if (g < 0) {
    throw MidiEditError.invalidParameter("grid_ticks", "must be >= 0");
  }
  if (g === 0) {
    throw MidiEditError.zeroDivision("grid_ticks");
  }
  if (g > MAX_GRID_TICKS) {
    throw MidiEditError.limitExceeded("MAX_GRID_TICKS", g, MAX_GRID_TICKS);
  }
  const st = validateSafeInt("strength_milli", strengthMilli);
  if (st < 0 || st > 1000) {
    throw MidiEditError.invalidParameter(
      "strength_milli",
      `strength_milli ${st} out of 0..=1000`,
    );
  }
  const sw = validateSafeInt("swing_milli", swingMilli);
  if (sw < 0 || sw > MAX_SWING_MILLI) {
    throw MidiEditError.invalidParameter(
      "swing_milli",
      `swing_milli ${sw} out of 0..=${MAX_SWING_MILLI}`,
    );
  }
  const out = quantizeTickSwungNat(
    BigInt(t),
    BigInt(g),
    BigInt(st),
    BigInt(sw),
  );
  return validateTick("quantized_tick", Number(out));
}

/** Single step inside a repeating `GrooveTemplate`. */
export class GrooveStep {
  readonly timingOffsetTicks: number;
  readonly velocityScale: number;
  readonly durationScale: number;

  constructor(
    timingOffsetTicks: number,
    velocityScale: number,
    durationScale: number,
  ) {
    const off = validateSafeInt("timing_offset_ticks", timingOffsetTicks);
    if (off < -MAX_GROOVE_OFFSET_TICKS || off > MAX_GROOVE_OFFSET_TICKS) {
      throw MidiEditError.invalidParameter(
        "timing_offset_ticks",
        `timing_offset_ticks ${off} out of [${-MAX_GROOVE_OFFSET_TICKS}, ${MAX_GROOVE_OFFSET_TICKS}]`,
      );
    }
    const vs = validateFiniteRange("velocity_scale", velocityScale, 0.0, 2.0);
    const ds = validateFiniteRange("duration_scale", durationScale, 0.1, 4.0);
    this.timingOffsetTicks = off;
    this.velocityScale = vs;
    this.durationScale = ds;
    validGrooveSteps.add(this);
    Object.freeze(this);
  }

  static identity(): GrooveStep {
    return new GrooveStep(0, 1.0, 1.0);
  }
}

export function assertGrooveStep(value: unknown): GrooveStep {
  if (!(value instanceof GrooveStep) || !validGrooveSteps.has(value)) {
    throw MidiEditError.invalidParameter(
      "step",
      `expected GrooveStep, got ${safeFormatValue(value)}`,
    );
  }
  return new GrooveStep(
    value.timingOffsetTicks,
    value.velocityScale,
    value.durationScale,
  );
}

/** Repeating groove template combining MPC swing, pull strength, and steps. */
export class GrooveTemplate {
  readonly stepTicks: number;
  readonly swingRatio: number;
  readonly strength: number;
  readonly steps: readonly GrooveStep[];

  constructor(
    stepTicks: number,
    swingRatio: number,
    strength: number,
    steps: readonly GrooveStep[],
  ) {
    const st = validateSafeInt("step_ticks", stepTicks);
    if (st < 0) {
      throw MidiEditError.invalidParameter("step_ticks", "must be >= 0");
    }
    if (st === 0) {
      throw MidiEditError.zeroDivision("step_ticks");
    }
    if (st > MAX_GRID_TICKS) {
      throw MidiEditError.limitExceeded("MAX_GRID_TICKS", st, MAX_GRID_TICKS);
    }
    const sw = validateFiniteRange("swing_ratio", swingRatio, 0.0, MAX_SWING_RATIO);
    const strVal = validateFiniteRange("strength", strength, 0.0, 1.0);
    const rawSteps = copyDenseArray(
      steps,
      "steps",
      MAX_GROOVE_STEPS,
      "MAX_GROOVE_STEPS",
    );
    if (rawSteps.length === 0) {
      throw MidiEditError.invalidParameter(
        "steps",
        "groove template must contain at least 1 step",
      );
    }
    const validated: GrooveStep[] = new Array(rawSteps.length);
    for (let i = 0; i < rawSteps.length; i++) {
      validated[i] = assertGrooveStep(rawSteps[i]);
    }
    this.stepTicks = st;
    this.swingRatio = sw;
    this.strength = strVal;
    this.steps = Object.freeze(validated);
    validGrooveTemplates.add(this);
    Object.freeze(this);
  }

  static straight(stepTicks: number): GrooveTemplate {
    return new GrooveTemplate(stepTicks, 0.0, 1.0, [GrooveStep.identity()]);
  }

  static mpcSwing(
    stepTicks: number,
    swingRatio: number,
    strength: number,
  ): GrooveTemplate {
    return new GrooveTemplate(stepTicks, swingRatio, strength, [
      GrooveStep.identity(),
    ]);
  }

  validate(): GrooveTemplate {
    return new GrooveTemplate(
      this.stepTicks,
      this.swingRatio,
      this.strength,
      this.steps,
    );
  }
}

export function assertGrooveTemplate(value: unknown): GrooveTemplate {
  if (!(value instanceof GrooveTemplate) || !validGrooveTemplates.has(value)) {
    throw MidiEditError.invalidParameter(
      "groove",
      `expected GrooveTemplate, got ${safeFormatValue(value)}`,
    );
  }
  return value.validate();
}

/** Quantize `notes` onto a swung grid and apply repeating `groove` offsets. */
export function quantizeAndApplyGroove(
  notes: readonly PianoRollNote[],
  gridTicks: number,
  groove: GrooveTemplate,
  quantizeDuration = false,
  budget?: WorkBudget,
): PianoRollNote[] {
  const b = resolveWorkBudget(budget);
  const g = validateSafeInt("grid_ticks", gridTicks);
  if (g < 0) {
    throw MidiEditError.invalidParameter("grid_ticks", "must be >= 0");
  }
  if (g === 0) {
    throw MidiEditError.zeroDivision("grid_ticks");
  }
  if (g > MAX_GRID_TICKS) {
    throw MidiEditError.limitExceeded("MAX_GRID_TICKS", g, MAX_GRID_TICKS);
  }
  const validGroove = assertGrooveTemplate(groove);
  const qDurFlag = validateBoolStrict("quantize_duration", quantizeDuration);
  const validNotes = validateNoteSlice(notes, b);

  const strengthMilli = Math.max(
    0,
    Math.min(1000, rustRound(validGroove.strength * 1000.0)),
  );
  const swingMilli = Math.max(
    0,
    Math.min(MAX_SWING_MILLI, rustRound(validGroove.swingRatio * 1000.0)),
  );

  b.reserveOutput(validNotes.length, ELEMENT_BYTES_NOTE, validNotes.length);
  const stepCount = validGroove.steps.length;
  const out: PianoRollNote[] = new Array(validNotes.length);

  for (let i = 0; i < validNotes.length; i++) {
    const n = validNotes[i];
    const qStart = quantizeTickSwungChecked(
      n.startTick,
      g,
      strengthMilli,
      swingMilli,
    );
    const stepIdx = Math.floor(qStart / validGroove.stepTicks) % stepCount;
    const step = validGroove.steps[stepIdx];

    const scaledOffset = rustRound(
      step.timingOffsetTicks * validGroove.strength,
    );
    const newStartRaw = qStart + scaledOffset;
    const newStart =
      newStartRaw <= 0 ? 0 : validateTick("start_tick", newStartRaw);

    let baseDur: number;
    if (qDurFlag) {
      const qDur = Math.max(1, Math.floor((n.durationTicks + Math.floor(g / 2)) / g)) * g;
      const blend = rustRound(
        n.durationTicks * (1.0 - validGroove.strength) +
          qDur * validGroove.strength,
      );
      baseDur = Math.max(1.0, blend);
    } else {
      baseDur = n.durationTicks;
    }

    const durVal = rustRound(
      baseDur * (1.0 + (step.durationScale - 1.0) * validGroove.strength),
    );
    if (durVal > MAX_TICK) {
      throw MidiEditError.limitExceeded("MAX_TICK", durVal, MAX_TICK);
    }
    const newDur = Math.max(1, durVal);

    let newVel: number;
    if (n.velocity === 0) {
      newVel = 0;
    } else {
      const velFactor = 1.0 + (step.velocityScale - 1.0) * validGroove.strength;
      const v = rustRound(n.velocity * velFactor);
      newVel = Math.max(1, Math.min(127, v));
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
