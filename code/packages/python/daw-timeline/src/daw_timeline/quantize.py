"""Deterministic grid quantization and MPC-style swing engine (DAW04)."""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum

from daw_timeline.clip import MidiClip, NoteEvent
from daw_timeline.error import (
    MAX_GRID_TICKS,
    MAX_STRENGTH_MILLI,
    MAX_SWING,
    MAX_SWING_MILLI,
    TimelineError,
    round_half_away,
    try_u64,
    validate_finite_range,
    validate_ppqn,
    validate_u16,
    validate_u64,
)


class GridDivision(Enum):
    """Standard musical rhythmic grid divisions (1/1 through 1/64)."""

    WHOLE = "Whole"
    HALF = "Half"
    QUARTER = "Quarter"
    EIGHTH = "Eighth"
    SIXTEENTH = "Sixteenth"
    THIRTY_SECOND = "ThirtySecond"
    SIXTY_FOURTH = "SixtyFourth"

    Whole = WHOLE
    Half = HALF
    Quarter = QUARTER
    Eighth = EIGHTH
    Sixteenth = SIXTEENTH
    ThirtySecond = THIRTY_SECOND
    SixtyFourth = SIXTY_FOURTH

    def quarter_ratio(self) -> tuple[int, int]:
        """Rational multiplier relative to a single quarter note (num, den)."""
        return _DIVISION_RATIOS[self]


_DIVISION_RATIOS: dict[GridDivision, tuple[int, int]] = {
    GridDivision.WHOLE: (4, 1),
    GridDivision.HALF: (2, 1),
    GridDivision.QUARTER: (1, 1),
    GridDivision.EIGHTH: (1, 2),
    GridDivision.SIXTEENTH: (1, 4),
    GridDivision.THIRTY_SECOND: (1, 8),
    GridDivision.SIXTY_FOURTH: (1, 16),
}


class GridModifier(Enum):
    """Grid rhythmic feel modifier."""

    STRAIGHT = "Straight"
    TRIPLET = "Triplet"
    DOTTED = "Dotted"

    Straight = STRAIGHT
    Triplet = TRIPLET
    Dotted = DOTTED

    def ratio(self) -> tuple[int, int]:
        """Rational modifier ratio (num, den)."""
        return _MODIFIER_RATIOS[self]


_MODIFIER_RATIOS: dict[GridModifier, tuple[int, int]] = {
    GridModifier.STRAIGHT: (1, 1),
    GridModifier.TRIPLET: (2, 3),
    GridModifier.DOTTED: (3, 2),
}


@dataclass(frozen=True, slots=True)
class QuantizeConfig:
    """Validated quantization configuration (strength in [0, 1], swing in [0, 0.75])."""

    division: GridDivision
    modifier: GridModifier
    strength: float
    swing: float

    def __post_init__(self) -> None:
        if not isinstance(self.division, GridDivision):
            raise TimelineError.invalid_parameter(
                "division",
                f"expected GridDivision, got {type(self.division).__name__}",
            )
        if not isinstance(self.modifier, GridModifier):
            raise TimelineError.invalid_parameter(
                "modifier",
                f"expected GridModifier, got {type(self.modifier).__name__}",
            )
        strength = validate_finite_range("strength", self.strength, 0.0, 1.0)
        swing = validate_finite_range("swing", self.swing, 0.0, MAX_SWING)
        object.__setattr__(self, "strength", strength)
        object.__setattr__(self, "swing", swing)

    @classmethod
    def new(
        cls,
        division: GridDivision,
        modifier: GridModifier,
        strength: float,
        swing: float,
    ) -> QuantizeConfig:
        """Construct and validate a QuantizeConfig."""
        return cls(division=division, modifier=modifier, strength=strength, swing=swing)


def grid_ticks_checked(
    ppqn: int, division: GridDivision, modifier: GridModifier
) -> int:
    """Compute exact integer grid step duration in ticks for ppqn/division/modifier."""
    ppqn_v = validate_ppqn(ppqn)
    if not isinstance(division, GridDivision):
        raise TimelineError.invalid_parameter(
            "division", f"expected GridDivision, got {type(division).__name__}"
        )
    if not isinstance(modifier, GridModifier):
        raise TimelineError.invalid_parameter(
            "modifier", f"expected GridModifier, got {type(modifier).__name__}"
        )
    d_num, d_den = division.quarter_ratio()
    m_num, m_den = modifier.ratio()
    num = ppqn_v * d_num * m_num
    den = d_den * m_den
    ticks = try_u64(num // den, "grid_ticks_checked result")
    if ticks == 0:
        raise TimelineError.invalid_parameter(
            "ppqn", "grid step resolves to 0 ticks at this PPQN"
        )
    if ticks > MAX_GRID_TICKS:
        raise TimelineError.invalid_parameter(
            "grid_ticks",
            f"grid step {ticks} exceeds MAX_GRID_TICKS ({MAX_GRID_TICKS})",
        )
    return ticks


def _swung_grid_pos(idx: int, g: int, swing_delay: int) -> int:
    base = idx * g
    if idx % 2 == 1:
        return base + swing_delay
    return base


def quantize_tick_swung_checked(
    tick: int,
    grid_ticks: int,
    strength_milli: int,
    swing_milli: int,
) -> tuple[int, int]:
    """Warrant-bound integer quantize & MPC-style swing kernel.

    Returns ``(quantized_tick, target_grid_index)``.
    """
    t = validate_u64("tick", tick)
    g = validate_u64("grid_ticks", grid_ticks)
    if g == 0 or g > MAX_GRID_TICKS:
        raise TimelineError.invalid_parameter(
            "grid_ticks", f"grid_ticks {g} out of range 1..={MAX_GRID_TICKS}"
        )
    sm = validate_u16("strength_milli", strength_milli)
    if sm > MAX_STRENGTH_MILLI:
        raise TimelineError.invalid_parameter(
            "strength_milli",
            f"strength_milli {sm} exceeds {MAX_STRENGTH_MILLI}",
        )
    sw = validate_u16("swing_milli", swing_milli)
    if sw > MAX_SWING_MILLI:
        raise TimelineError.invalid_parameter(
            "swing_milli", f"swing_milli {sw} exceeds {MAX_SWING_MILLI}"
        )

    swing_delay = (g * sw + 500) // 1_000
    base_idx = t // g
    c0 = base_idx - 1 if base_idx > 0 else 0
    c1 = base_idx
    c2 = base_idx + 1

    p0 = _swung_grid_pos(c0, g, swing_delay)
    p1 = _swung_grid_pos(c1, g, swing_delay)
    p2 = _swung_grid_pos(c2, g, swing_delay)

    d0 = abs(t - p0)
    d1 = abs(t - p1)
    d2 = abs(t - p2)

    if d1 <= d0:
        best01_idx, best01_dist = c1, d1
    else:
        best01_idx, best01_dist = c0, d0
    best_idx = c2 if d2 <= best01_dist else best01_idx
    target = _swung_grid_pos(best_idx, g, swing_delay)

    if target >= t:
        q = t + ((target - t) * sm + 500) // 1_000
    else:
        q = t - ((t - target) * sm + 500) // 1_000

    q_u64 = try_u64(q, "quantize_tick_swung_checked tick")
    idx_u64 = try_u64(best_idx, "quantize_tick_swung_checked grid index")
    return (q_u64, idx_u64)


def quantize_tick(tick: int, ppqn: int, config: QuantizeConfig) -> int:
    """Quantize a single tick using QuantizeConfig and ppqn."""
    if not isinstance(config, QuantizeConfig):
        raise TimelineError.invalid_parameter(
            "config", f"expected QuantizeConfig, got {type(config).__name__}"
        )
    clean = QuantizeConfig.new(
        config.division, config.modifier, config.strength, config.swing
    )
    grid_ticks = grid_ticks_checked(ppqn, clean.division, clean.modifier)
    strength_milli = round_half_away(clean.strength * 1_000.0)
    swing_milli = round_half_away(clean.swing * 1_000.0)
    q, _ = quantize_tick_swung_checked(tick, grid_ticks, strength_milli, swing_milli)
    return q


def quantize_midi_clip(
    clip: MidiClip, ppqn: int, config: QuantizeConfig
) -> MidiClip:
    """Non-destructively quantize all notes in a MidiClip, returning a new MidiClip."""
    if not isinstance(clip, MidiClip):
        raise TimelineError.invalid_parameter(
            "clip", f"expected MidiClip, got {type(clip).__name__}"
        )
    if not isinstance(config, QuantizeConfig):
        raise TimelineError.invalid_parameter(
            "config", f"expected QuantizeConfig, got {type(config).__name__}"
        )
    clean = QuantizeConfig.new(
        config.division, config.modifier, config.strength, config.swing
    )
    grid_ticks = grid_ticks_checked(ppqn, clean.division, clean.modifier)
    strength_milli = round_half_away(clean.strength * 1_000.0)
    swing_milli = round_half_away(clean.swing * 1_000.0)

    out_events: list[NoteEvent] = []
    max_end = clip.length_ticks()
    for ev in clip.events():
        new_start, _ = quantize_tick_swung_checked(
            ev.start_tick, grid_ticks, strength_milli, swing_milli
        )
        new_note = NoteEvent.new(
            new_start,
            ev.duration_ticks,
            ev.channel,
            ev.note,
            ev.velocity,
            ev.pitch_bend_cents,
            ev.timbre,
            ev.pressure,
        )
        end = new_note.end_tick()
        if end > max_end:
            max_end = end
        out_events.append(new_note)

    return MidiClip.new(max_end, out_events)
