"""Property-based tests for daw_timeline using inline SplitMix64 PRNG (DAW04)."""

from __future__ import annotations

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main
from daw_timeline import (
    MAX_GRID_TICKS,
    U64_MAX,
    ClipSourceKind,
    MidiClip,
    NoteEvent,
    PlacementPolicy,
    ScheduledEvent,
    TalaGrid,
    TalaPreset,
    TempoCurve,
    TempoMap,
    TempoPoint,
    Timeline,
    TimelineError,
    TimeSignature,
    TrackKind,
    TransportState,
    quantize_tick_swung_checked,
    split_clip_bounds,
    tala_position_at_tick,
    tick_to_bar_beat_tick,
    ticks_to_sample_count,
)


class SplitMix64:
    """Deterministic 64-bit SplitMix64 PRNG matching the Rust PBT suite."""

    def __init__(self, seed: int) -> None:
        self.state = seed & U64_MAX

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & U64_MAX
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MAX
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MAX
        return z ^ (z >> 31)

    def bounded(self, n: int) -> int:
        threshold = ((1 << 64) - n) % n
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % n


def test_pbt_ticks_to_sample_count_monotone_and_exact() -> None:
    rng = SplitMix64(0x4441_5730_3450_4254)
    for _ in range(2_000):
        ppqn = 1 + rng.bounded(32_767)
        bpm_x100 = 2_000 + rng.bounded(38_001)
        sr = 8_000 + rng.bounded(376_001)
        t1 = rng.bounded(10_000_000)
        t2 = t1 + rng.bounded(10_000_000)

        s1 = ticks_to_sample_count(t1, ppqn, bpm_x100, sr)
        s2 = ticks_to_sample_count(t2, ppqn, bpm_x100, sr)
        assert s2.samples >= s1.samples

        exact1 = (t1 * 6_000 * sr) // (ppqn * bpm_x100)
        assert s1.samples == exact1


def test_pbt_bar_beat_tick_bijection_across_all_valid_signatures() -> None:
    rng = SplitMix64(0x4242_545F_5042_5431)
    dens = (1, 2, 4, 8, 16, 32)
    for _ in range(2_000):
        ppqn = 16 + rng.bounded(1_920)
        num = 1 + rng.bounded(64)
        den = dens[rng.bounded(len(dens))]
        tick = rng.bounded(100_000_000)

        sig = TimeSignature.new(num, den)
        tpb = sig.ticks_per_beat(ppqn)
        tpbar = sig.ticks_per_bar(ppqn)

        bbt = tick_to_bar_beat_tick(tick, ppqn, num, den)
        assert bbt.bar >= 1
        assert 1 <= bbt.beat <= num
        assert bbt.tick < tpb

        reconstructed = (bbt.bar - 1) * tpbar + (bbt.beat - 1) * tpb + bbt.tick
        assert reconstructed == tick


def test_pbt_tala_cycle_reconstruction_and_sam_invariant() -> None:
    rng = SplitMix64(0x5441_4C41_5F50_4254)
    presets = (
        TalaPreset.Teental,
        TalaPreset.Jhaptaal,
        TalaPreset.Rupak,
        TalaPreset.Adi,
        TalaPreset.Ektaal,
        TalaPreset.Dadra,
        TalaPreset.Keherwa,
    )
    for _ in range(2_000):
        preset = presets[rng.bounded(len(presets))]
        matra_ticks = 1 + rng.bounded(2_000)
        grid = TalaGrid.from_preset(preset, matra_ticks)
        tick = rng.bounded(1_000_000)

        step = tala_position_at_tick(tick, matra_ticks, grid.total_matras())
        pos = grid.position_at_tick(tick)
        assert step.avartan == pos.avartan
        assert step.matra == pos.matra
        assert step.tick_in_matra == pos.tick_in_matra

        cycle = matra_ticks * grid.total_matras()
        reconstructed = (
            (pos.avartan - 1) * cycle
            + (pos.matra - 1) * matra_ticks
            + pos.tick_in_matra
        )
        assert reconstructed == tick
        assert pos.is_sam == (pos.matra == 1 and pos.tick_in_matra == 0)


def test_pbt_quantize_swung_is_monotone_and_idempotent() -> None:
    rng = SplitMix64(0x5155_414E_545F_5357)
    for _ in range(2_000):
        grid = 1 + rng.bounded(min(10_000, MAX_GRID_TICKS))
        swing_milli = rng.bounded(751)
        t1 = rng.bounded(50_000)
        t2 = t1 + rng.bounded(50_000)

        q1, _ = quantize_tick_swung_checked(t1, grid, 1_000, swing_milli)
        q1_again, _ = quantize_tick_swung_checked(q1, grid, 1_000, swing_milli)
        q2, _ = quantize_tick_swung_checked(t2, grid, 1_000, swing_milli)

        assert q1 == q1_again
        assert q1 <= q2


def test_pbt_non_destructive_split_preserves_source_and_duration() -> None:
    rng = SplitMix64(0x5350_4C49_545F_4E44)
    for _ in range(500):
        tl = Timeline.new(480, 48_000.0, 120.0)
        track = tl.add_track("M", TrackKind.Midi, PlacementPolicy.NonOverlapping)
        src_len = 100 + rng.bounded(2_000)
        note = NoteEvent.new(0, 50, 0, 60, 100, 0.0, 0.5, 0.5)
        src_kind = ClipSourceKind.Midi(MidiClip.new(src_len, [note]))
        src_id = tl.register_source(src_kind)

        start = rng.bounded(5_000)
        src_off = rng.bounded(src_len - 1)
        max_valid_dur = src_len - src_off
        dur = 2 + rng.bounded(max(max_valid_dur - 2, 1))
        clip_id = tl.place_clip(track, src_id, start, dur, src_off, 1.0)

        split_tick = start + 1 + rng.bounded(dur - 1)
        expected_left, expected_right_off = split_clip_bounds(
            start, dur, src_off, split_tick
        )
        if expected_right_off >= src_len:
            snap = tl.clone()
            with raises(TimelineError):
                tl.split_clip(track, clip_id, split_tick)
            assert tl.tracks()[0].clips() == snap.tracks()[0].clips()
            continue

        left_id, right_id = tl.split_clip(track, clip_id, split_tick)
        clips = tl.tracks()[0].clips()
        assert len(clips) == 2
        assert clips[0].clip_id == left_id
        assert clips[0].timeline_duration_ticks == expected_left
        assert clips[1].clip_id == right_id
        assert clips[1].source_offset_ticks == expected_right_off
        assert (
            clips[0].timeline_duration_ticks + clips[1].timeline_duration_ticks
            == dur
        )
        src = tl.get_source(src_id)
        assert src is not None and src.kind == src_kind


def test_pbt_block_scheduler_across_tempo_ramp_and_partitioning() -> None:
    rng = SplitMix64(0x5343_4845_445F_424C)
    for _ in range(100):
        bpm0 = 60.0 + float(rng.bounded(120))
        bpm1 = 60.0 + float(rng.bounded(120))
        tm = TempoMap.from_points(
            [
                TempoPoint.new(0, bpm0, TempoCurve.LinearRamp),
                TempoPoint.new(960, bpm1, TempoCurve.Constant),
            ]
        )

        tl_single = Timeline.new(480, 48_000.0, bpm0)
        tl_single.transport.set_tempo_map(tm)
        trk = tl_single.add_track(
            "Lead", TrackKind.Midi, PlacementPolicy.NonOverlapping
        )
        n1 = NoteEvent.new(0, 120, 0, 60, 100, 0.0, 0.25, 0.5)
        n2 = NoteEvent.new(240, 120, 0, 64, 110, 0.0, 0.5, 0.75)
        src_id = tl_single.register_source(
            ClipSourceKind.Midi(MidiClip.new(960, [n1, n2]))
        )
        tl_single.place_clip(trk, src_id, 0, 960, 0, 1.0)

        tl_chunked = tl_single.clone()
        tl_single.transport.set_state(TransportState.Playing)
        tl_chunked.transport.set_state(TransportState.Playing)

        buf_single = [ScheduledEvent.default() for _ in range(128)]
        buf_chunk = [ScheduledEvent.default() for _ in range(128)]

        total_frames = 8_000
        single_count = tl_single.schedule_block(total_frames, buf_single)

        chunk_total = 0
        rem = total_frames
        while rem > 0:
            step = min(1 + rng.bounded(512), rem)
            chunk_total += tl_chunked.schedule_block(step, buf_chunk)
            rem -= step

        assert single_count == chunk_total
        assert (
            tl_single.transport.position_samples()
            == tl_chunked.transport.position_samples()
        )
        assert (
            tl_single.transport.position_ticks()
            == tl_chunked.transport.position_ticks()
        )

def register_tests(suite: Suite) -> None:
    """Register all pbt tests into ``suite``."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
