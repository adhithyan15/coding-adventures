"""Rhythmic grid quantization, tuplets, MPC-style swing, and groove templates
(``AUD09``).
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum

from audio_midi_editing.budget import WorkBudget, resolve_work_budget
from audio_midi_editing.error import (
    ELEMENT_BYTES_NOTE,
    MAX_GRID_TICKS,
    MAX_GROOVE_OFFSET_TICKS,
    MAX_GROOVE_STEPS,
    MAX_SWING_MILLI,
    MAX_SWING_RATIO,
    MAX_TICK,
    MidiEditError,
    rust_round,
    validate_bool_strict,
    validate_finite_range,
    validate_int_no_bool,
    validate_ppqn,
    validate_sequence_bounds,
    validate_tick,
)
from audio_midi_editing.note import PianoRollNote, validate_note_slice
from audio_midi_editing.warrant_ops import (
    compute_tuplet_grid_ticks_nat,
    quantize_tick_swung_nat,
)


class GridDivision(Enum):
    """Standard musical rhythmic grid divisions (``1/1`` through ``1/64``)."""

    WHOLE = (4, 1)
    HALF = (2, 1)
    QUARTER = (1, 1)
    EIGHTH = (1, 2)
    SIXTEENTH = (1, 4)
    THIRTY_SECOND = (1, 8)
    SIXTY_FOURTH = (1, 16)

    Whole = (4, 1)
    Half = (2, 1)
    Quarter = (1, 1)
    Eighth = (1, 2)
    Sixteenth = (1, 4)
    ThirtySecond = (1, 8)
    SixtyFourth = (1, 16)

    def quarter_ratio(self) -> tuple[int, int]:
        """Return quarter-note rational multiplier ``(numerator, denominator)``."""
        return self.value


@dataclass(frozen=True, slots=True)
class TupletRatio:
    """Tuplet rhythmic ratio: ``actual_notes`` fit in ``normal_notes`` span."""

    actual_notes: int
    normal_notes: int

    def __post_init__(self) -> None:
        act = validate_int_no_bool("actual_notes", self.actual_notes)
        norm = validate_int_no_bool("normal_notes", self.normal_notes)
        if act == 0:
            raise MidiEditError.zero_division("tuplet.actual_notes")
        if act < 0 or act > 64:
            raise MidiEditError.invalid_parameter(
                "tuplet.actual_notes", f"actual_notes {act} out of 1..=64"
            )
        if norm <= 0 or norm > 64:
            raise MidiEditError.invalid_parameter(
                "tuplet.normal_notes", f"normal_notes {norm} out of 1..=64"
            )
        object.__setattr__(self, "actual_notes", act)
        object.__setattr__(self, "normal_notes", norm)

    @classmethod
    def straight(cls) -> TupletRatio:
        return cls(1, 1)

    @classmethod
    def triplet(cls) -> TupletRatio:
        return cls(3, 2)

    @classmethod
    def quintuplet(cls) -> TupletRatio:
        return cls(5, 4)

    @classmethod
    def septuplet(cls) -> TupletRatio:
        return cls(7, 4)

    @classmethod
    def dotted(cls) -> TupletRatio:
        return cls(2, 3)

    def validate(self) -> TupletRatio:
        return TupletRatio(self.actual_notes, self.normal_notes)


def grid_ticks_checked(
    ppqn: int, division: GridDivision, tuplet: TupletRatio | None = None
) -> int:
    """Compute exact integer grid step duration in ticks (**CWE-369**)."""
    p = validate_ppqn(ppqn)
    if not isinstance(division, GridDivision):
        raise MidiEditError.invalid_parameter(
            "division", f"expected GridDivision, got {type(division).__name__}"
        )
    if tuplet is None:
        tup = TupletRatio.straight()
    else:
        if not isinstance(tuplet, TupletRatio):
            raise MidiEditError.invalid_parameter(
                "tuplet", f"expected TupletRatio, got {type(tuplet).__name__}"
            )
        tup = tuplet.validate()
    q_num, q_den = division.quarter_ratio()
    ticks = compute_tuplet_grid_ticks_nat(
        p, q_num, q_den, tup.normal_notes, tup.actual_notes
    )
    if ticks > MAX_GRID_TICKS:
        raise MidiEditError.limit_exceeded("MAX_GRID_TICKS", ticks, MAX_GRID_TICKS)
    return ticks


def quantize_tick_swung_checked(
    tick: int, grid_ticks: int, strength_milli: int, swing_milli: int
) -> int:
    """Quantize ``tick`` onto a swung grid in exact integer arithmetic."""
    t = validate_tick("tick", tick)
    g = validate_int_no_bool("grid_ticks", grid_ticks)
    if g < 0:
        raise MidiEditError.invalid_parameter("grid_ticks", "must be >= 0")
    if g == 0:
        raise MidiEditError.zero_division("grid_ticks")
    if g > MAX_GRID_TICKS:
        raise MidiEditError.limit_exceeded("MAX_GRID_TICKS", g, MAX_GRID_TICKS)
    st = validate_int_no_bool("strength_milli", strength_milli)
    if st < 0 or st > 1000:
        raise MidiEditError.invalid_parameter(
            "strength_milli", f"strength_milli {st} out of 0..=1000"
        )
    sw = validate_int_no_bool("swing_milli", swing_milli)
    if sw < 0 or sw > MAX_SWING_MILLI:
        raise MidiEditError.invalid_parameter(
            "swing_milli", f"swing_milli {sw} out of 0..={MAX_SWING_MILLI}"
        )
    out = quantize_tick_swung_nat(t, g, st, sw)
    return validate_tick("quantized_tick", out)


@dataclass(frozen=True, slots=True)
class GrooveStep:
    """Single step inside a repeating ``GrooveTemplate``."""

    timing_offset_ticks: int
    velocity_scale: float
    duration_scale: float

    def __post_init__(self) -> None:
        off = validate_int_no_bool("timing_offset_ticks", self.timing_offset_ticks)
        if off < -MAX_GROOVE_OFFSET_TICKS or off > MAX_GROOVE_OFFSET_TICKS:
            raise MidiEditError.invalid_parameter(
                "timing_offset_ticks",
                (
                    f"timing_offset_ticks {off} out of "
                    f"[{-MAX_GROOVE_OFFSET_TICKS}, {MAX_GROOVE_OFFSET_TICKS}]"
                ),
            )
        vs = validate_finite_range("velocity_scale", self.velocity_scale, 0.0, 2.0)
        ds = validate_finite_range("duration_scale", self.duration_scale, 0.1, 4.0)
        object.__setattr__(self, "timing_offset_ticks", off)
        object.__setattr__(self, "velocity_scale", vs)
        object.__setattr__(self, "duration_scale", ds)

    @classmethod
    def identity(cls) -> GrooveStep:
        return cls(0, 1.0, 1.0)


@dataclass(frozen=True, slots=True)
class GrooveTemplate:
    """Repeating groove template combining MPC swing, pull strength, and steps."""

    step_ticks: int
    swing_ratio: float
    strength: float
    steps: Sequence[GrooveStep]

    def __post_init__(self) -> None:
        st = validate_int_no_bool("step_ticks", self.step_ticks)
        if st < 0:
            raise MidiEditError.invalid_parameter("step_ticks", "must be >= 0")
        if st == 0:
            raise MidiEditError.zero_division("step_ticks")
        if st > MAX_GRID_TICKS:
            raise MidiEditError.limit_exceeded("MAX_GRID_TICKS", st, MAX_GRID_TICKS)
        sw = validate_finite_range(
            "swing_ratio", self.swing_ratio, 0.0, MAX_SWING_RATIO
        )
        str_val = validate_finite_range("strength", self.strength, 0.0, 1.0)
        seq = validate_sequence_bounds(
            self.steps, "MAX_GROOVE_STEPS", MAX_GROOVE_STEPS
        )
        if len(seq) == 0:
            raise MidiEditError.invalid_parameter(
                "steps", "groove template must contain at least 1 step"
            )
        validated: list[GrooveStep] = []
        for idx, step in enumerate(seq):
            if not isinstance(step, GrooveStep):
                raise MidiEditError.invalid_parameter(
                    f"steps[{idx}]",
                    f"expected GrooveStep, got {type(step).__name__}",
                )
            validated.append(
                GrooveStep(
                    step.timing_offset_ticks,
                    step.velocity_scale,
                    step.duration_scale,
                )
            )
        object.__setattr__(self, "step_ticks", st)
        object.__setattr__(self, "swing_ratio", sw)
        object.__setattr__(self, "strength", str_val)
        object.__setattr__(self, "steps", tuple(validated))

    @classmethod
    def straight(cls, step_ticks: int) -> GrooveTemplate:
        return cls(step_ticks, 0.0, 1.0, (GrooveStep.identity(),))

    @classmethod
    def mpc_swing(
        cls, step_ticks: int, swing_ratio: float, strength: float
    ) -> GrooveTemplate:
        return cls(step_ticks, swing_ratio, strength, (GrooveStep.identity(),))

    def validate(self) -> None:
        _ = GrooveTemplate(
            self.step_ticks, self.swing_ratio, self.strength, self.steps
        )


def quantize_and_apply_groove(
    notes: Sequence[PianoRollNote],
    grid_ticks: int,
    groove: GrooveTemplate,
    quantize_duration: bool = False,
    budget: WorkBudget | None = None,
) -> list[PianoRollNote]:
    """Quantize ``notes`` onto a swung grid and apply repeating ``groove`` offsets."""
    b = resolve_work_budget(budget)
    g = validate_int_no_bool("grid_ticks", grid_ticks)
    if g < 0:
        raise MidiEditError.invalid_parameter("grid_ticks", "must be >= 0")
    if g == 0:
        raise MidiEditError.zero_division("grid_ticks")
    if g > MAX_GRID_TICKS:
        raise MidiEditError.limit_exceeded("MAX_GRID_TICKS", g, MAX_GRID_TICKS)
    if not isinstance(groove, GrooveTemplate):
        raise MidiEditError.invalid_parameter(
            "groove", f"expected GrooveTemplate, got {type(groove).__name__}"
        )
    groove.validate()
    q_dur_flag = validate_bool_strict("quantize_duration", quantize_duration)
    valid_notes = validate_note_slice(notes, b)

    strength_milli = max(0, min(1000, rust_round(groove.strength * 1000.0)))
    swing_milli = max(
        0, min(MAX_SWING_MILLI, rust_round(groove.swing_ratio * 1000.0))
    )

    b.reserve_output(len(valid_notes), ELEMENT_BYTES_NOTE, len(valid_notes))
    step_count = len(groove.steps)
    out: list[PianoRollNote] = []

    for n in valid_notes:
        q_start = quantize_tick_swung_checked(
            n.start_tick, g, strength_milli, swing_milli
        )
        step_idx = (q_start // groove.step_ticks) % step_count
        step = groove.steps[step_idx]

        scaled_offset = rust_round(
            float(step.timing_offset_ticks) * groove.strength
        )
        new_start_raw = q_start + scaled_offset
        new_start = (
            0
            if new_start_raw <= 0
            else validate_tick("start_tick", new_start_raw)
        )

        if q_dur_flag:
            q_dur = max(1, (n.duration_ticks + g // 2) // g) * g
            blend = float(
                rust_round(
                    float(n.duration_ticks) * (1.0 - groove.strength)
                    + float(q_dur) * groove.strength
                )
            )
            base_dur = max(1.0, blend)
        else:
            base_dur = float(n.duration_ticks)

        dur_val = rust_round(
            base_dur * (1.0 + (step.duration_scale - 1.0) * groove.strength)
        )
        if dur_val > MAX_TICK:
            raise MidiEditError.limit_exceeded("MAX_TICK", dur_val, MAX_TICK)
        new_dur = max(1, dur_val)

        if n.velocity == 0:
            new_vel = 0
        else:
            vel_factor = 1.0 + (step.velocity_scale - 1.0) * groove.strength
            v = rust_round(float(n.velocity) * vel_factor)
            new_vel = max(1, min(127, v))

        out.append(
            PianoRollNote.with_mpe(
                new_start,
                new_dur,
                n.channel,
                n.note,
                new_vel,
                n.pitch_bend_cents,
                n.timbre_cc74,
                n.pressure,
            )
        )

    return out
