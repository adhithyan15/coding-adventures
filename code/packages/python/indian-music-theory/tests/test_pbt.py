"""Deterministic property-based tests using SplitMix64 (`IND01`)."""

from __future__ import annotations

import contextlib
import math

from coding_adventures_test_bootstrap import (
    Suite,
    register_namespace,
    run_main,
)

from indian_music_theory import (
    DEFAULT_MPE_BEND_RANGE_SEMITONES,
    MIDI_PITCH_BEND_MAX,
    MeendKind,
    MusicTheoryError,
    RationalRatio,
    encode_midi_messages,
    export_ornament_note,
    gcd_u64,
    generate_andolan_curve,
    generate_gamaka_curve,
    generate_meend_curve,
    melakarta_swaras,
    mpe_pitch_bend_14bit,
    parse_scl,
    shruti_ratio,
    tihai_solve,
)

U64_MASK = 0xFFFF_FFFF_FFFF_FFFF


class SplitMix64:
    """Pure-Python deterministic 64-bit PRNG matching Rust ``SplitMix64``."""

    def __init__(self, seed: int) -> None:
        self.state = seed & U64_MASK

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & U64_MASK
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MASK
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MASK
        return (z ^ (z >> 31)) & U64_MASK


def test_pbt_rational_arithmetic_and_octave_folding() -> None:
    prng = SplitMix64(0x1D01_2254_5241_5449)
    for _ in range(500):
        a = 1 + (prng.next_u64() % 10_000)
        b = 1 + (prng.next_u64() % 10_000)
        c = 1 + (prng.next_u64() % 10_000)
        d = 1 + (prng.next_u64() % 10_000)

        r1 = RationalRatio.new(a, b)
        r2 = RationalRatio.new(c, d)
        assert gcd_u64(r1.num, r1.den) == 1
        assert gcd_u64(r2.num, r2.den) == 1

        prod = r1.checked_mul(r2)
        back = prod.checked_div(r2)
        assert back == r1

        folded = prod.normalize_to_octave()
        assert folded.num >= folded.den
        assert folded.num < 2 * folded.den


def test_pbt_shruti_and_melakarta_invariants() -> None:
    prng = SplitMix64(0x1D01_4D45_4C41_4B41)
    for _ in range(500):
        idx = prng.next_u64() % 256
        if idx < 22:
            r = shruti_ratio(idx)
            assert gcd_u64(r.num, r.den) == 1
            assert r.den <= r.num < 2 * r.den
        else:
            try:
                shruti_ratio(idx)
                raise AssertionError("expected InvalidInput")
            except MusicTheoryError as err:
                assert err.kind == "InvalidInput"

        m = prng.next_u64() % 256
        if 1 <= m <= 72:
            sw = melakarta_swaras(m)
            assert 1 <= sw.r <= sw.g <= 3
            assert sw.m in (1, 2)
            assert 1 <= sw.d <= sw.n <= 3
        else:
            try:
                melakarta_swaras(m)
                raise AssertionError("expected InvalidInput")
            except MusicTheoryError as err:
                assert err.kind == "InvalidInput"


def test_pbt_tihai_solver_always_lands_on_sam() -> None:
    prng = SplitMix64(0x1D01_5449_4841_4953)
    for _ in range(500):
        total = 1 + (prng.next_u64() % 100)
        phrase = 1 + (prng.next_u64() % 200)
        gap = prng.next_u64() % 50

        plan = tihai_solve(total, phrase, gap)
        assert plan.total_span == 3 * phrase + 2 * gap
        assert plan.cycles_spanned >= 1
        assert plan.start_beat < total
        assert (plan.start_beat + plan.total_span) % total == 0


def test_pbt_mpe_pitch_bend_monotonic_and_midi_bytes_valid() -> None:
    prng = SplitMix64(0x1D01_4D50_4542_454E)
    for _ in range(300):
        bend_range = 1 + (prng.next_u64() % 96)
        max_c = bend_range * 100
        c1 = -max_c + (prng.next_u64() % (2 * max_c + 1))
        c2 = -max_c + (prng.next_u64() % (2 * max_c + 1))

        b1 = mpe_pitch_bend_14bit(c1, bend_range)
        b2 = mpe_pitch_bend_14bit(c2, bend_range)
        assert 0 <= b1 <= MIDI_PITCH_BEND_MAX
        assert 0 <= b2 <= MIDI_PITCH_BEND_MAX
        if c1 <= c2:
            assert b1 <= b2
        else:
            assert b1 >= b2

    for _ in range(50):
        start = float(prng.next_u64() % 2400) - 1200.0
        end = float(prng.next_u64() % 2400) - 1200.0
        pts = 4 + (prng.next_u64() % 64)
        curve = generate_meend_curve(start, end, 0.5, pts, MeendKind.SMOOTH_COSINE)
        gamaka = generate_gamaka_curve(0.0, 100.0, 6.0, 0.5, pts)
        andolan = generate_andolan_curve(0.0, 40.0, 2.0, 0.5, pts)
        for c in (curve, gamaka, andolan):
            assert all(
                math.isfinite(p.pitch_cents) and math.isfinite(p.time_seconds)
                for p in c
            )
            events = export_ornament_note(
                1 + (prng.next_u64() % 15),
                60,
                100,
                c,
                DEFAULT_MPE_BEND_RANGE_SEMITONES,
            )
            raw = encode_midi_messages(events)
            assert len(raw) > 0
            i = 0
            while i < len(raw):
                status = raw[i]
                assert status >= 0x80
                data_len = 1 if (status & 0xF0) == 0xD0 else 2
                for d in range(1, data_len + 1):
                    assert raw[i + d] < 0x80
                i += 1 + data_len


def test_pbt_scl_fuzz_never_crashes() -> None:
    prng = SplitMix64(0x1D01_5343_4C46_555A)
    alphabet = "0123456789/.\n! +-abcdefghijklmnopqrstuvwxyzINFTYnan\r\t"
    for _ in range(300):
        length = prng.next_u64() % 256
        chars = [alphabet[prng.next_u64() % len(alphabet)] for _ in range(length)]
        doc = "".join(chars)
        with contextlib.suppress(MusicTheoryError):
            parse_scl(doc)


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "indian-music-theory/test_pbt", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
