"""Deterministic SplitMix64 Property-Based Tests (PBT) for audio-midi-editing
(AUD09).
"""

from __future__ import annotations

import math

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main
from coding_adventures_test_bootstrap.prng import (
    SplitMix64 as BootstrapSplitMix64,
)

from audio_midi_editing import (
    MAX_ALLOC_BYTES,
    MAX_EVENTS,
    MAX_PPQN,
    MAX_WORK_BUDGET,
    SUBNORMAL_THRESHOLD,
    CurvePoint,
    GrooveTemplate,
    HumanizeConfig,
    MidiEditError,
    PianoRollNote,
    RagaDirection,
    ScaleSnapMode,
    SplitMix64,
    Thaat,
    TuningOutputMode,
    WesternScale,
    WorkBudget,
    charge_work_and_alloc_nat,
    compute_tuplet_grid_ticks_nat,
    humanize_notes,
    mpe_bend_14_signed_nat,
    quantize_and_apply_groove,
    quantize_tick_swung_checked,
    quantize_tick_swung_nat,
    rdp_step_budget_nat,
    snap_notes_to_scale,
    thin_curve_rdp,
    validate_event_budget_nat,
    validate_midi_note_nat,
    validate_ppqn_nat,
)
from audio_midi_editing.scale_snap import RagaId


def test_pbt_splitmix64_parity_with_test_bootstrap() -> None:
    for seed in (0, 1, 42, 0xDEAD_BEEF_CAFE_BABE):
        a = BootstrapSplitMix64(seed)
        b = SplitMix64(seed)
        for _ in range(256):
            assert a.next_u64() == b.next_u64()
        for n in (1, 2, 7, 13, 128, 1024, 65_537):
            assert a.bounded(n) == b.bounded_u64(n)


def test_pbt_quantize_swung_bounds_monotonicity_and_idempotence() -> None:
    rng = BootstrapSplitMix64(0x000A_0D09_0001)
    for _ in range(2_000):
        tick = rng.bounded(200_000)
        grid = 1 + rng.bounded(4_096)
        strength_milli = rng.bounded(1_001)
        swing_milli = rng.bounded(751)

        q = quantize_tick_swung_checked(tick, grid, strength_milli, swing_milli)
        assert (
            quantize_tick_swung_checked(tick, grid, 0, swing_milli) == tick
        )
        assert abs(q - tick) <= grid

        q1 = quantize_tick_swung_checked(tick, grid, 1000, swing_milli)
        q2 = quantize_tick_swung_checked(q1, grid, 1000, swing_milli)
        assert q1 == q2

        tick2 = tick + rng.bounded(4_096)
        q1_b = quantize_tick_swung_checked(tick2, grid, 1000, swing_milli)
        assert q1 <= q1_b

    budget = WorkBudget.default_max()
    notes = [
        PianoRollNote.new(
            rng.bounded(20_000),
            1 + rng.bounded(960),
            i % 16,
            36 + rng.bounded(48),
            1 + rng.bounded(127),
        )
        for i in range(128)
    ]
    groove = GrooveTemplate.mpc_swing(240, 0.5, 0.8)
    out = quantize_and_apply_groove(notes, 240, groove, True, budget)
    assert len(out) == len(notes)
    for n in out:
        assert n.validate() == n
        assert n.velocity >= 1


def test_pbt_humanize_determinism_and_bounded_jitter() -> None:
    rng = BootstrapSplitMix64(0x000A_0D09_0002)
    budget = WorkBudget.default_max()

    for _ in range(100):
        count = 1 + rng.bounded(64)
        notes = [
            PianoRollNote.new(
                rng.bounded(50_000),
                1 + rng.bounded(1_000),
                rng.bounded(16),
                rng.bounded(128),
                1 + rng.bounded(127),
            )
            for _ in range(count)
        ]
        cfg = HumanizeConfig(
            rng.next_u64(),
            rng.bounded(500),
            rng.bounded(64),
            rng.bounded(500),
            True,
        )
        out_a = humanize_notes(notes, cfg, budget)
        out_b = humanize_notes(notes, cfg, budget)
        assert out_a == out_b
        for orig, hum in zip(notes, out_a, strict=True):
            assert abs(hum.start_tick - orig.start_tick) <= cfg.timing_jitter_ticks
            assert abs(hum.velocity - orig.velocity) <= cfg.velocity_jitter
            assert (
                abs(hum.duration_ticks - orig.duration_ticks)
                <= cfg.duration_jitter_ticks
            )
            assert hum.velocity >= 1
            assert hum.duration_ticks >= 1


def test_pbt_scale_snap_idempotence_western_and_indian_raga() -> None:
    rng = BootstrapSplitMix64(0x000A_0D09_0003)
    budget = WorkBudget.default_max()

    scales = [
        ScaleSnapMode.Western(0, WesternScale.Major),
        ScaleSnapMode.Western(5, WesternScale.Dorian),
        ScaleSnapMode.Western(9, WesternScale.PentatonicMinor),
        ScaleSnapMode.Thaat(60, Thaat.Bhairav),
        ScaleSnapMode.Melakarta(60, 29),
        ScaleSnapMode.Raga(60, RagaId.Yaman, RagaDirection.Both),
        ScaleSnapMode.Raga(58, RagaId.DarbariKanada, RagaDirection.Descending),
        ScaleSnapMode.CustomShrutis(60, [0, 2, 7, 9, 13, 15, 20]),
    ]
    tunings = [
        TuningOutputMode.TwelveTetMidi,
        TuningOutputMode.MpeShrutiMicrotonal(261.625_565_300_598_6, 48),
    ]

    for mode in scales:
        for tuning in tunings:
            notes = [
                PianoRollNote.with_mpe(
                    rng.bounded(10_000),
                    120,
                    1,
                    24 + rng.bounded(72),
                    100,
                    (float(rng.bounded(10_000)) - 5_000.0) * 0.01,
                    64,
                    0,
                )
                for _ in range(64)
            ]
            once = snap_notes_to_scale(notes, mode, tuning, budget)
            twice = snap_notes_to_scale(once, mode, tuning, budget)
            assert once == twice


def test_pbt_rdp_endpoint_preservation_and_epsilon_bound() -> None:
    rng = BootstrapSplitMix64(0x000A_0D09_0004)
    budget = WorkBudget.default_max()

    for _ in range(200):
        length = 3 + rng.bounded(120)
        pts: list[CurvePoint] = []
        t = 0
        for _ in range(length):
            t += 1 + rng.bounded(50)
            val = (float(rng.bounded(12_800)) - 6_400.0) * 0.01
            pts.append(CurvePoint.new(t, val))
        eps = 0.05 + float(rng.bounded(2_000)) * 0.01
        kept = thin_curve_rdp(pts, eps, budget)

        assert 2 <= len(kept) <= len(pts)
        assert kept[0] == pts[0]
        assert kept[-1] == pts[-1]

        seg_idx = 0
        for p in pts:
            while seg_idx + 1 < len(kept) and kept[seg_idx + 1].tick < p.tick:
                seg_idx += 1
            if seg_idx + 1 < len(kept):
                a = kept[seg_idx]
                b = kept[seg_idx + 1]
                dx = float(b.tick - a.tick)
                dy = b.value - a.value
                len_sq = dx * dx + dy * dy
                if len_sq <= SUBNORMAL_THRESHOLD:
                    dist = 0.0
                else:
                    px = float(p.tick - a.tick)
                    py = p.value - a.value
                    dist = abs(dy * px - dx * py) / math.sqrt(len_sq)
                assert dist <= eps + 1.0e-9


def test_pbt_warrant_oracle_parity() -> None:
    rng = BootstrapSplitMix64(0x000A_0D09_0005)
    for _ in range(2_000):
        # 1. validate_midi_note_nat
        n = rng.bounded(150)
        v = rng.bounded(150)
        ch = rng.bounded(24)
        if ch > 15 or n > 127 or v > 127:
            with raises(MidiEditError):
                validate_midi_note_nat(n, v, ch)
        else:
            assert validate_midi_note_nat(n, v, ch) == n

        # 2. validate_ppqn_nat
        ppqn = rng.bounded(MAX_PPQN + 10)
        if ppqn == 0 or ppqn > MAX_PPQN:
            with raises(MidiEditError):
                validate_ppqn_nat(ppqn)
        else:
            assert validate_ppqn_nat(ppqn) == ppqn

        # 3. validate_event_budget_nat
        cur = rng.bounded(MAX_EVENTS + 100)
        delta = rng.bounded(200)
        if cur + delta > MAX_EVENTS:
            with raises(MidiEditError):
                validate_event_budget_nat(cur, delta)
        else:
            assert validate_event_budget_nat(cur, delta) == cur + delta

        # 4. compute_tuplet_grid_ticks_nat
        qn = rng.bounded(6)
        qd = rng.bounded(20)
        tn = rng.bounded(8)
        ta = rng.bounded(8)
        p_t = rng.bounded(1_000)
        if (
            p_t == 0
            or qd == 0
            or ta == 0
            or qn == 0
            or qn > 4
            or qd > 16
            or tn == 0
            or tn > 64
            or ta > 64
            or (p_t * qn * tn) // (qd * ta) == 0
        ):
            with raises(MidiEditError):
                compute_tuplet_grid_ticks_nat(p_t, qn, qd, tn, ta)
        else:
            assert compute_tuplet_grid_ticks_nat(p_t, qn, qd, tn, ta) == (
                p_t * qn * tn
            ) // (qd * ta)

        # 5. quantize_tick_swung_nat
        t = rng.bounded(500)
        g = rng.bounded(64)
        st = rng.bounded(1_010)
        sw = rng.bounded(760)
        if g == 0 or st > 1000 or sw > 750:
            with raises(MidiEditError):
                quantize_tick_swung_nat(t, g, st, sw)
        else:
            q = quantize_tick_swung_nat(t, g, st, sw)
            assert abs(q - t) <= g

        # 6. mpe_bend_14_signed_nat
        neg = rng.bounded(3)
        br = rng.bounded(100)
        ac = rng.bounded(10_000)
        if br == 0 or br > 96 or neg > 1 or ac > br * 100:
            with raises(MidiEditError):
                mpe_bend_14_signed_nat(neg, ac, br)
        else:
            b14 = mpe_bend_14_signed_nat(neg, ac, br)
            assert 0 <= b14 <= 16_383

        # 7. rdp_step_budget_nat
        n_pts = rng.bounded(256)
        steps = rng.bounded(600)
        depth = rng.bounded(300)
        if depth > n_pts or steps >= 2 * n_pts:
            with raises(MidiEditError):
                rdp_step_budget_nat(n_pts, steps, depth)
        else:
            assert rdp_step_budget_nat(n_pts, steps, depth) == steps + 1

        # 8. charge_work_and_alloc_nat
        wr = rng.bounded(MAX_WORK_BUDGET + 10)
        wc = rng.bounded(1_000)
        au = rng.bounded(MAX_ALLOC_BYTES + 10)
        ad = rng.bounded(4_096)
        if (
            wr > MAX_WORK_BUDGET
            or au > MAX_ALLOC_BYTES
            or wc > wr
            or au + ad > MAX_ALLOC_BYTES
        ):
            with raises(MidiEditError):
                charge_work_and_alloc_nat(wr, wc, au, ad)
        else:
            assert charge_work_and_alloc_nat(wr, wc, au, ad) == (
                wr - wc,
                au + ad,
            )


def register_tests(suite: Suite) -> None:
    """Register all PBT tests with ``Suite``."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
