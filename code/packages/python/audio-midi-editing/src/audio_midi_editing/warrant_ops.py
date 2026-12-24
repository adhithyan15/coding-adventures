"""Exact-domain integer operations corresponding 1-to-1 with
``audio-midi-editing.warrant``.

Every function in this module operates strictly on non-boolean Python integers
using exact integer arithmetic with explicit overflow, zero-division, and bound
checks matching the Warrant v1 contract.
"""

from __future__ import annotations

from dataclasses import dataclass

from audio_midi_editing.error import (
    MAX_ALLOC_BYTES,
    MAX_EVENTS,
    MAX_GRID_TICKS,
    MAX_MPE_BEND_RANGE_SEMITONES,
    MAX_PPQN,
    MAX_SWING_MILLI,
    MAX_WORK_BUDGET,
    MidiEditError,
    validate_int_no_bool,
    validate_u128_no_bool,
)


@dataclass(frozen=True, slots=True)
class WorkAllocState:
    """Validated ``(work_remaining, alloc_used)`` Warrant state pair."""

    work_remaining: int
    alloc_used: int

    def __post_init__(self) -> None:
        wr = validate_u128_no_bool("work_remaining", self.work_remaining)
        au = validate_u128_no_bool("alloc_used", self.alloc_used)
        if wr > MAX_WORK_BUDGET:
            raise MidiEditError.limit_exceeded(
                "MAX_WORK_BUDGET", wr, MAX_WORK_BUDGET
            )
        if au > MAX_ALLOC_BYTES:
            raise MidiEditError.limit_exceeded(
                "MAX_ALLOC_BYTES", au, MAX_ALLOC_BYTES
            )


def validate_midi_note_nat(
    note: int, velocity: int, channel: int
) -> int:
    """Exact-domain validation of MIDI ``(note, velocity, channel)``."""
    n = validate_u128_no_bool("note", note)
    v = validate_u128_no_bool("velocity", velocity)
    ch = validate_u128_no_bool("channel", channel)
    if ch > 15:
        raise MidiEditError.invalid_parameter(
            "channel", f"channel {ch} out of 0..=15"
        )
    if n > 127:
        raise MidiEditError.invalid_parameter("note", f"note {n} out of 0..=127")
    if v > 127:
        raise MidiEditError.invalid_parameter(
            "velocity", f"velocity {v} out of 0..=127"
        )
    return n


def validate_ppqn_nat(ppqn: int) -> int:
    """Exact-domain validation of PPQN (``1..=32_767``)."""
    p = validate_u128_no_bool("ppqn", ppqn)
    if p == 0:
        raise MidiEditError.zero_division("ppqn")
    if p > MAX_PPQN:
        raise MidiEditError.limit_exceeded("MAX_PPQN", p, MAX_PPQN)
    return p


def validate_event_budget_nat(
    current_events: int, delta_events: int
) -> int:
    """Exact-domain check that ``current_events + delta_events <= MAX_EVENTS``."""
    cur = validate_u128_no_bool("current_events", current_events)
    delta = validate_u128_no_bool("delta_events", delta_events)
    total = cur + delta
    if total >= (1 << 128):
        raise MidiEditError.arithmetic_overflow("validate_event_budget_nat")
    if total > MAX_EVENTS:
        raise MidiEditError.limit_exceeded("MAX_EVENTS", total, MAX_EVENTS)
    return total


def compute_tuplet_grid_ticks_nat(
    ppqn: int,
    quarter_num: int,
    quarter_den: int,
    tuplet_normal: int,
    tuplet_actual: int,
) -> int:
    """Exact-domain tuplet grid tick computation:
    ``ticks = (ppqn * quarter_num * tuplet_normal) // (quarter_den * tuplet_actual)``.
    """
    p = validate_u128_no_bool("ppqn", ppqn)
    qn = validate_u128_no_bool("quarter_num", quarter_num)
    qd = validate_u128_no_bool("quarter_den", quarter_den)
    tn = validate_u128_no_bool("tuplet_normal", tuplet_normal)
    ta = validate_u128_no_bool("tuplet_actual", tuplet_actual)

    if p == 0:
        raise MidiEditError.zero_division("ppqn")
    if qd == 0:
        raise MidiEditError.zero_division("quarter_den")
    if ta == 0:
        raise MidiEditError.zero_division("tuplet_actual")
    if p > MAX_PPQN:
        raise MidiEditError.limit_exceeded("MAX_PPQN", p, MAX_PPQN)
    if qn == 0 or qn > 4:
        raise MidiEditError.invalid_parameter(
            "quarter_num", f"quarter_num {qn} out of 1..=4"
        )
    if qd > 16:
        raise MidiEditError.invalid_parameter(
            "quarter_den", f"quarter_den {qd} out of 1..=16"
        )
    if tn == 0 or tn > 64:
        raise MidiEditError.invalid_parameter(
            "tuplet_normal", f"tuplet_normal {tn} out of 1..=64"
        )
    if ta > 64:
        raise MidiEditError.invalid_parameter(
            "tuplet_actual", f"tuplet_actual {ta} out of 1..=64"
        )

    num = p * qn * tn
    den = qd * ta
    ticks = num // den
    if ticks == 0:
        raise MidiEditError.invalid_parameter(
            "grid_ticks", "grid resolution underflowed to 0 ticks"
        )
    return ticks


def quantize_tick_swung_nat(
    tick: int, grid_ticks: int, strength_milli: int, swing_milli: int
) -> int:
    """Exact-domain swung grid quantization with nearest-candidate search."""
    t = validate_int_no_bool("tick", tick)
    g = validate_int_no_bool("grid_ticks", grid_ticks)
    st = validate_int_no_bool("strength_milli", strength_milli)
    sw = validate_int_no_bool("swing_milli", swing_milli)

    if g <= 0:
        raise MidiEditError.zero_division("grid_ticks")
    if g > MAX_GRID_TICKS:
        raise MidiEditError.limit_exceeded("MAX_GRID_TICKS", g, MAX_GRID_TICKS)
    if t < 0:
        raise MidiEditError.invalid_parameter("tick", "tick must be >= 0")
    if st < 0 or st > 1000:
        raise MidiEditError.invalid_parameter(
            "strength_milli", f"strength_milli {st} out of 0..=1000"
        )
    if sw < 0 or sw > MAX_SWING_MILLI:
        raise MidiEditError.invalid_parameter(
            "swing_milli", f"swing_milli {sw} out of 0..={MAX_SWING_MILLI}"
        )

    delay = (g * sw + 500) // 1000

    def _swung_pos(idx: int) -> int:
        base = idx * g
        return base + delay if idx % 2 == 1 else base

    base_idx = t // g
    c0 = base_idx - 1 if base_idx > 0 else 0
    c1 = base_idx
    c2 = base_idx + 1

    d0 = abs(t - _swung_pos(c0))
    d1 = abs(t - _swung_pos(c1))
    d2 = abs(t - _swung_pos(c2))

    if d1 <= d0:
        best01_idx, best01_dist = c1, d1
    else:
        best01_idx, best01_dist = c0, d0
    best_idx = c2 if d2 <= best01_dist else best01_idx
    target = _swung_pos(best_idx)

    if target >= t:
        return t + ((target - t) * st + 500) // 1000
    return t - ((t - target) * st + 500) // 1000


def mpe_bend_14_signed_nat(
    is_neg: int, abs_cents: int, bend_range: int
) -> int:
    """Exact-domain 14-bit MPE pitch-bend computation from signed cent offset."""
    neg = validate_u128_no_bool("is_neg", is_neg)
    ac = validate_u128_no_bool("abs_cents", abs_cents)
    br = validate_u128_no_bool("bend_range", bend_range)

    if br == 0:
        raise MidiEditError.zero_division("bend_range")
    if br > MAX_MPE_BEND_RANGE_SEMITONES:
        raise MidiEditError.invalid_parameter(
            "bend_range",
            f"bend_range {br} out of 1..={MAX_MPE_BEND_RANGE_SEMITONES}",
        )
    if neg > 1:
        raise MidiEditError.invalid_parameter(
            "is_neg", f"is_neg {neg} must be 0 or 1"
        )
    max_cents = br * 100
    if ac > max_cents:
        raise MidiEditError.out_of_bounds("mpe_bend_14_signed_nat abs_cents")
    delta = (ac * 8192) // max_cents
    if neg == 0:
        return min(8192 + delta, 16383)
    if delta > 8192:
        return 0
    return 8192 - delta


def rdp_step_budget_nat(
    point_count: int, steps_taken: int, stack_depth: int
) -> int:
    """Exact-domain iterative RDP loop-step & stack-depth guard (``steps < 2 * N``)."""
    n_pts = validate_u128_no_bool("point_count", point_count)
    steps = validate_u128_no_bool("steps_taken", steps_taken)
    depth = validate_u128_no_bool("stack_depth", stack_depth)

    if n_pts > MAX_EVENTS:
        raise MidiEditError.limit_exceeded("MAX_EVENTS", n_pts, MAX_EVENTS)
    if depth > n_pts:
        raise MidiEditError.out_of_bounds("rdp_step_budget_nat stack_depth")
    max_steps = n_pts * 2
    if steps >= max_steps:
        raise MidiEditError.limit_exceeded("MAX_RDP_STEPS", steps, max_steps)
    return steps + 1


def charge_work_and_alloc_nat(
    work_rem: int, work_cost: int, alloc_used: int, alloc_delta: int
) -> tuple[int, int]:
    """Exact-domain non-rollback work & allocation budget update."""
    wr = validate_u128_no_bool("work_rem", work_rem)
    wc = validate_u128_no_bool("work_cost", work_cost)
    au = validate_u128_no_bool("alloc_used", alloc_used)
    ad = validate_u128_no_bool("alloc_delta", alloc_delta)

    if wr > MAX_WORK_BUDGET:
        raise MidiEditError.limit_exceeded(
            "MAX_WORK_BUDGET", wr, MAX_WORK_BUDGET
        )
    if au > MAX_ALLOC_BYTES:
        raise MidiEditError.limit_exceeded(
            "MAX_ALLOC_BYTES", au, MAX_ALLOC_BYTES
        )
    if wc > wr:
        raise MidiEditError.work_budget_exhausted(wc, wr)
    next_alloc = au + ad
    if next_alloc >= (1 << 128):
        raise MidiEditError.arithmetic_overflow(
            "charge_work_and_alloc_nat alloc"
        )
    if next_alloc > MAX_ALLOC_BYTES:
        raise MidiEditError.limit_exceeded(
            "MAX_ALLOC_BYTES", next_alloc, MAX_ALLOC_BYTES
        )
    return (wr - wc, next_alloc)
