"""Chord generator and deterministic arpeggiator capped at ``MAX_EVENTS``
(``AUD09``).
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from typing import ClassVar

from audio_midi_editing.budget import WorkBudget, resolve_work_budget
from audio_midi_editing.error import (
    ELEMENT_BYTES_NOTE,
    MAX_CHORD_VOICES,
    MAX_EVENTS,
    MAX_HUMANIZE_DURATION_TICKS,
    MAX_TICK,
    MidiEditError,
    rust_round,
    validate_channel,
    validate_data7,
    validate_int_no_bool,
    validate_positive_finite,
    validate_sequence_bounds,
    validate_tick,
    validate_u64,
)
from audio_midi_editing.note import PianoRollNote, validate_note_slice
from audio_midi_editing.rng import SplitMix64
from audio_midi_editing.warrant_ops import validate_event_budget_nat

_CHORD_INTERVAL_MAP: dict[str, tuple[int, ...]] = {
    "Major": (0, 4, 7),
    "Minor": (0, 3, 7),
    "Diminished": (0, 3, 6),
    "Augmented": (0, 4, 8),
    "Sus2": (0, 2, 7),
    "Sus4": (0, 5, 7),
    "Dominant7": (0, 4, 7, 10),
    "Major7": (0, 4, 7, 11),
    "Minor7": (0, 3, 7, 10),
    "Minor7Flat5": (0, 3, 6, 10),
    "Diminished7": (0, 3, 6, 9),
    "Add9": (0, 4, 7, 14),
    "Power5": (0, 7),
}


@dataclass(frozen=True, slots=True)
class ChordQuality:
    """Standard harmonic chord qualities plus bounded custom semitone voicings."""

    kind: str
    custom_intervals: tuple[int, ...] = ()

    def __post_init__(self) -> None:
        if self.kind in _CHORD_INTERVAL_MAP:
            return
        if self.kind == "Custom":
            seq = validate_sequence_bounds(
                self.custom_intervals, "MAX_CHORD_VOICES", MAX_CHORD_VOICES
            )
            if len(seq) == 0:
                raise MidiEditError.invalid_parameter(
                    "chord_intervals", "custom chord must have at least 1 interval"
                )
            validated: list[int] = []
            for idx, semi in enumerate(seq):
                s = validate_int_no_bool(f"chord_intervals[{idx}]", semi)
                if s < -48 or s > 48:
                    raise MidiEditError.invalid_parameter(
                        "chord_intervals",
                        f"interval {s} out of -48..=48 semitones",
                    )
                validated.append(s)
            object.__setattr__(self, "custom_intervals", tuple(validated))
            return
        raise MidiEditError.invalid_parameter(
            "kind", f"unsupported ChordQuality {self.kind!r}"
        )

    Major: ClassVar[ChordQuality]
    Minor: ClassVar[ChordQuality]
    Diminished: ClassVar[ChordQuality]
    Augmented: ClassVar[ChordQuality]
    Sus2: ClassVar[ChordQuality]
    Sus4: ClassVar[ChordQuality]
    Dominant7: ClassVar[ChordQuality]
    Major7: ClassVar[ChordQuality]
    Minor7: ClassVar[ChordQuality]
    Minor7Flat5: ClassVar[ChordQuality]
    Diminished7: ClassVar[ChordQuality]
    Add9: ClassVar[ChordQuality]
    Power5: ClassVar[ChordQuality]

    @classmethod
    def custom(cls, intervals: Sequence[int]) -> ChordQuality:
        """Construct a validated custom chord voicing."""
        seq = validate_sequence_bounds(
            intervals, "MAX_CHORD_VOICES", MAX_CHORD_VOICES
        )
        return cls("Custom", tuple(seq))  # type: ignore[arg-type]

    Custom = custom

    def intervals(self) -> list[int]:
        """Return validated semitone offsets relative to the root note."""
        if self.kind == "Custom":
            return list(self.custom_intervals)
        return list(_CHORD_INTERVAL_MAP[self.kind])


ChordQuality.Major = ChordQuality("Major")
ChordQuality.Minor = ChordQuality("Minor")
ChordQuality.Diminished = ChordQuality("Diminished")
ChordQuality.Augmented = ChordQuality("Augmented")
ChordQuality.Sus2 = ChordQuality("Sus2")
ChordQuality.Sus4 = ChordQuality("Sus4")
ChordQuality.Dominant7 = ChordQuality("Dominant7")
ChordQuality.Major7 = ChordQuality("Major7")
ChordQuality.Minor7 = ChordQuality("Minor7")
ChordQuality.Minor7Flat5 = ChordQuality("Minor7Flat5")
ChordQuality.Diminished7 = ChordQuality("Diminished7")
ChordQuality.Add9 = ChordQuality("Add9")
ChordQuality.Power5 = ChordQuality("Power5")


def generate_chord(
    root_note: int,
    quality: ChordQuality,
    inversion: int,
    start_tick: int,
    duration_ticks: int,
    channel: int,
    velocity: int,
    strum_ticks: int = 0,
    budget: WorkBudget | None = None,
) -> list[PianoRollNote]:
    """Generate a voiced chord with optional inversion and strum offset."""
    root = validate_data7("root_note", root_note)
    if not isinstance(quality, ChordQuality):
        raise MidiEditError.invalid_parameter(
            "quality", f"expected ChordQuality, got {type(quality).__name__}"
        )
    inv = validate_int_no_bool("inversion", inversion)
    if inv < 0:
        raise MidiEditError.invalid_parameter("inversion", "must be >= 0")
    st = validate_tick("start_tick", start_tick)
    dur = validate_tick("duration_ticks", duration_ticks)
    if dur == 0:
        raise MidiEditError.invalid_parameter(
            "duration_ticks", "duration_ticks must be >= 1"
        )
    ch = validate_channel(channel)
    vel = validate_data7("velocity", velocity)
    strum = validate_int_no_bool("strum_ticks", strum_ticks)
    if strum < 0:
        raise MidiEditError.invalid_parameter("strum_ticks", "must be >= 0")
    if strum > MAX_HUMANIZE_DURATION_TICKS:
        raise MidiEditError.limit_exceeded(
            "MAX_HUMANIZE_DURATION_TICKS", strum, MAX_HUMANIZE_DURATION_TICKS
        )
    b = resolve_work_budget(budget)

    intervals = quality.intervals()
    n_voices = len(intervals)
    if inv >= n_voices:
        raise MidiEditError.invalid_parameter(
            "inversion", f"inversion {inv} >= voice count {n_voices}"
        )
    for i in range(inv):
        intervals[i] += 12
    intervals.sort()

    b.reserve_output(n_voices, ELEMENT_BYTES_NOTE, n_voices)
    out: list[PianoRollNote] = []

    for idx, semi in enumerate(intervals):
        midi_note = root + semi
        if midi_note < 0 or midi_note > 127:
            raise MidiEditError.out_of_bounds(
                "chord voice MIDI note out of 0..=127"
            )
        voice_start = st + idx * strum
        voice_end = voice_start + dur
        if voice_end > MAX_TICK:
            raise MidiEditError.limit_exceeded("MAX_TICK", voice_end, MAX_TICK)
        out.append(PianoRollNote.new(voice_start, dur, ch, midi_note, vel))

    return out


_ARP_KINDS: frozenset[str] = frozenset(
    {"Up", "Down", "UpDown", "DownUp", "AsPlayed", "Random"}
)


@dataclass(frozen=True, slots=True)
class ArpDirection:
    """Arpeggiator traversal order."""

    kind: str
    seed: int = 0

    def __post_init__(self) -> None:
        if self.kind not in _ARP_KINDS:
            raise MidiEditError.invalid_parameter(
                "kind", f"unsupported ArpDirection {self.kind!r}"
            )
        s = validate_u64("seed", self.seed)
        object.__setattr__(self, "seed", s)

    Up: ClassVar[ArpDirection]
    Down: ClassVar[ArpDirection]
    UpDown: ClassVar[ArpDirection]
    DownUp: ClassVar[ArpDirection]
    AsPlayed: ClassVar[ArpDirection]

    @classmethod
    def random(cls, seed: int) -> ArpDirection:
        """Deterministic SplitMix64 random draw from the expanded pool."""
        return cls("Random", seed)

    Random = random


ArpDirection.Up = ArpDirection("Up")
ArpDirection.Down = ArpDirection("Down")
ArpDirection.UpDown = ArpDirection("UpDown")
ArpDirection.DownUp = ArpDirection("DownUp")
ArpDirection.AsPlayed = ArpDirection("AsPlayed")


@dataclass(frozen=True, slots=True)
class ArpConfig:
    """Configuration for ``arpeggiate``."""

    direction: ArpDirection
    octave_range: int
    rate_ticks: int
    gate: float
    total_steps: int
    start_tick: int = 0
    velocity_override: int | None = None

    def __post_init__(self) -> None:
        if not isinstance(self.direction, ArpDirection):
            raise MidiEditError.invalid_parameter(
                "direction",
                f"expected ArpDirection, got {type(self.direction).__name__}",
            )
        oct_r = validate_int_no_bool("octave_range", self.octave_range)
        if oct_r < 1 or oct_r > 8:
            raise MidiEditError.invalid_parameter(
                "octave_range", f"octave_range {oct_r} out of 1..=8"
            )
        rate = validate_int_no_bool("rate_ticks", self.rate_ticks)
        if rate < 0:
            raise MidiEditError.invalid_parameter("rate_ticks", "must be >= 0")
        if rate == 0:
            raise MidiEditError.zero_division("rate_ticks")
        rate = validate_tick("rate_ticks", rate)
        gate_v = validate_positive_finite("gate", self.gate, 2.0)
        steps = validate_int_no_bool("total_steps", self.total_steps)
        if steps <= 0:
            raise MidiEditError.invalid_parameter(
                "total_steps", "total_steps must be >= 1"
            )
        _ = validate_event_budget_nat(0, steps)
        st = validate_tick("start_tick", self.start_tick)
        if self.velocity_override is not None:
            vel = validate_data7("velocity_override", self.velocity_override)
            object.__setattr__(self, "velocity_override", vel)
        object.__setattr__(self, "octave_range", oct_r)
        object.__setattr__(self, "rate_ticks", rate)
        object.__setattr__(self, "gate", gate_v)
        object.__setattr__(self, "total_steps", steps)
        object.__setattr__(self, "start_tick", st)

    def validate(self) -> ArpConfig:
        return ArpConfig(
            self.direction,
            self.octave_range,
            self.rate_ticks,
            self.gate,
            self.total_steps,
            self.start_tick,
            self.velocity_override,
        )


def arpeggiate(
    input_notes: Sequence[PianoRollNote],
    config: ArpConfig,
    budget: WorkBudget | None = None,
) -> list[PianoRollNote]:
    """Generate a bounded sequence (``<= MAX_EVENTS``) of arpeggiated notes."""
    if not isinstance(config, ArpConfig):
        raise MidiEditError.invalid_parameter(
            "config", f"expected ArpConfig, got {type(config).__name__}"
        )
    cfg = cfg_valid = config.validate()
    b = resolve_work_budget(budget)
    valid_notes = validate_note_slice(input_notes, b)
    if len(valid_notes) == 0:
        raise MidiEditError.invalid_parameter(
            "input_notes", "arpeggiate requires at least 1 input note"
        )

    max_pool = len(valid_notes) * cfg_valid.octave_range
    if max_pool > MAX_EVENTS:
        raise MidiEditError.limit_exceeded("MAX_EVENTS", max_pool, MAX_EVENTS)

    b.reserve_output(max_pool, ELEMENT_BYTES_NOTE, max_pool)
    pool: list[PianoRollNote] = []
    for oct_idx in range(cfg.octave_range):
        shift = oct_idx * 12
        for n in valid_notes:
            shifted = n.note + shift
            if 0 <= shifted <= 127:
                pool.append(
                    PianoRollNote.with_mpe(
                        n.start_tick,
                        n.duration_ticks,
                        n.channel,
                        shifted,
                        n.velocity,
                        n.pitch_bend_cents,
                        n.timbre_cc74,
                        n.pressure,
                    )
                )

    if len(pool) == 0:
        raise MidiEditError.out_of_bounds(
            "arpeggiate produced empty pitch pool"
        )

    kind = cfg.direction.kind
    if kind in ("Up", "UpDown"):
        pool.sort(key=lambda n: (n.note, n.start_tick, n.channel))
    elif kind in ("Down", "DownUp"):
        pool.sort(key=lambda n: (-n.note, n.start_tick, n.channel))

    dur_ticks = rust_round(float(cfg.rate_ticks) * cfg.gate)
    if dur_ticks > MAX_TICK:
        raise MidiEditError.limit_exceeded("MAX_TICK", dur_ticks, MAX_TICK)
    dur_ticks = max(1, dur_ticks)

    b.reserve_output(cfg.total_steps, ELEMENT_BYTES_NOTE, cfg.total_steps)
    out: list[PianoRollNote] = []
    pool_len = len(pool)
    rng = SplitMix64(cfg.direction.seed) if kind == "Random" else None
    bounce_cycle = (pool_len - 1) * 2 if pool_len >= 2 else 1

    for step in range(cfg.total_steps):
        if kind in ("Up", "Down", "AsPlayed"):
            src_idx = step % pool_len
        elif kind in ("UpDown", "DownUp"):
            if pool_len == 1:
                src_idx = 0
            else:
                pos = step % bounce_cycle
                src_idx = pos if pos < pool_len else bounce_cycle - pos
        else:
            assert rng is not None
            src_idx = rng.bounded_u64(pool_len)

        base = pool[src_idx]
        note_start = cfg.start_tick + step * cfg.rate_ticks
        note_end = note_start + dur_ticks
        if note_end > MAX_TICK:
            raise MidiEditError.limit_exceeded("MAX_TICK", note_end, MAX_TICK)

        vel = (
            cfg.velocity_override
            if cfg.velocity_override is not None
            else base.velocity
        )
        out.append(
            PianoRollNote.with_mpe(
                note_start,
                dur_ticks,
                base.channel,
                base.note,
                vel,
                base.pitch_bend_cents,
                base.timbre_cc74,
                base.pressure,
            )
        )

    return out
