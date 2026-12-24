"""Deterministic SplitMix64 humanizer for MIDI timing, velocity, and duration
(``AUD09``).
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass

from audio_midi_editing.budget import WorkBudget, resolve_work_budget
from audio_midi_editing.error import (
    ELEMENT_BYTES_NOTE,
    MAX_HUMANIZE_DURATION_TICKS,
    MAX_HUMANIZE_TIMING_TICKS,
    MAX_HUMANIZE_VELOCITY,
    MAX_TICK,
    MidiEditError,
    validate_bool_strict,
    validate_int_no_bool,
    validate_u64,
)
from audio_midi_editing.note import PianoRollNote, validate_note_slice
from audio_midi_editing.rng import SplitMix64


@dataclass(frozen=True, slots=True)
class HumanizeConfig:
    """Configuration for ``humanize_notes``."""

    seed: int
    timing_jitter_ticks: int
    velocity_jitter: int
    duration_jitter_ticks: int
    preserve_nonzero_velocity: bool = True

    def __post_init__(self) -> None:
        s = validate_u64("seed", self.seed)
        tj = validate_int_no_bool("timing_jitter_ticks", self.timing_jitter_ticks)
        if tj < 0:
            raise MidiEditError.invalid_parameter(
                "timing_jitter_ticks", "must be >= 0"
            )
        if tj > MAX_HUMANIZE_TIMING_TICKS:
            raise MidiEditError.limit_exceeded(
                "MAX_HUMANIZE_TIMING_TICKS", tj, MAX_HUMANIZE_TIMING_TICKS
            )
        vj = validate_int_no_bool("velocity_jitter", self.velocity_jitter)
        if vj < 0 or vj > MAX_HUMANIZE_VELOCITY:
            raise MidiEditError.invalid_parameter(
                "velocity_jitter",
                f"velocity_jitter {vj} out of 0..={MAX_HUMANIZE_VELOCITY}",
            )
        dj = validate_int_no_bool(
            "duration_jitter_ticks", self.duration_jitter_ticks
        )
        if dj < 0:
            raise MidiEditError.invalid_parameter(
                "duration_jitter_ticks", "must be >= 0"
            )
        if dj > MAX_HUMANIZE_DURATION_TICKS:
            raise MidiEditError.limit_exceeded(
                "MAX_HUMANIZE_DURATION_TICKS", dj, MAX_HUMANIZE_DURATION_TICKS
            )
        pnv = validate_bool_strict(
            "preserve_nonzero_velocity", self.preserve_nonzero_velocity
        )
        object.__setattr__(self, "seed", s)
        object.__setattr__(self, "timing_jitter_ticks", tj)
        object.__setattr__(self, "velocity_jitter", vj)
        object.__setattr__(self, "duration_jitter_ticks", dj)
        object.__setattr__(self, "preserve_nonzero_velocity", pnv)

    def validate(self) -> None:
        _ = HumanizeConfig(
            self.seed,
            self.timing_jitter_ticks,
            self.velocity_jitter,
            self.duration_jitter_ticks,
            self.preserve_nonzero_velocity,
        )


def humanize_notes(
    notes: Sequence[PianoRollNote],
    config: HumanizeConfig,
    budget: WorkBudget | None = None,
) -> list[PianoRollNote]:
    """Apply deterministic ``SplitMix64`` timing, velocity, and duration jitter."""
    if not isinstance(config, HumanizeConfig):
        raise MidiEditError.invalid_parameter(
            "config", f"expected HumanizeConfig, got {type(config).__name__}"
        )
    config.validate()
    b = resolve_work_budget(budget)
    valid_notes = validate_note_slice(notes, b)

    b.reserve_output(len(valid_notes), ELEMENT_BYTES_NOTE, len(valid_notes))
    rng = SplitMix64(config.seed)
    out: list[PianoRollNote] = []

    for n in valid_notes:
        dt = rng.signed_range(config.timing_jitter_ticks)
        dv = rng.signed_range(config.velocity_jitter)
        dd = rng.signed_range(config.duration_jitter_ticks)

        raw_start = n.start_tick + dt
        if raw_start <= 0:
            new_start = 0
        else:
            if raw_start > MAX_TICK:
                raise MidiEditError.limit_exceeded(
                    "MAX_TICK", raw_start, MAX_TICK
                )
            new_start = raw_start

        min_vel = 1 if (config.preserve_nonzero_velocity and n.velocity > 0) else 0
        new_vel = max(min_vel, min(127, n.velocity + dv))

        new_dur = max(1, n.duration_ticks + dd)
        end_tick = new_start + new_dur
        if end_tick > MAX_TICK:
            raise MidiEditError.limit_exceeded("MAX_TICK", end_tick, MAX_TICK)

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
