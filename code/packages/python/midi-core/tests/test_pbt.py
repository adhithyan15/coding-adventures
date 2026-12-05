"""Property-based tests for ``midi_core`` using SplitMix64 PRNG (DAW03)."""

from __future__ import annotations

import contextlib
import math

from midi_core import (
    MAX_VLQ_VALUE,
    PITCH_BEND_CENTER,
    PITCH_BEND_MAX,
    ChannelMessage,
    MidiError,
    MidiEvent,
    MidiEventKind,
    MidiFile,
    MidiTrack,
    MpeConfiguration,
    MpeProcessor,
    MpeZoneConfig,
    MpeZoneKind,
    SmfFormat,
    SmpteFps,
    SysExKind,
    TempoChange,
    TempoMap,
    TimeDivision,
    decode_vlq_checked,
    encode_meend_glide,
    encode_smf,
    encode_vlq,
    micros_to_ticks_checked,
    mpe_note_frequency_hz,
    mpe_pitch_bend_cents_x1000,
    parse_smf,
    samples_to_ticks_checked,
    semitones_to_pitch_bend_14,
    ticks_to_micros_checked,
    ticks_to_samples_checked,
)
from midi_core.error import U64_MAX


class SplitMix64:
    """Pure-Python deterministic 64-bit SplitMix64 PRNG."""

    def __init__(self, seed: int) -> None:
        self.state: int = seed & U64_MAX

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & U64_MAX
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MAX
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MAX
        return (z ^ (z >> 31)) & U64_MAX

    def bounded(self, n: int) -> int:
        threshold = ((1 << 64) - n) % n
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % n


def test_pbt_vlq_roundtrip_and_canonical_length() -> None:
    rng = SplitMix64(0x4D49_4449_564C_5131)
    for _ in range(4000):
        bucket = rng.bounded(5)
        if bucket == 0:
            val = rng.bounded(0x80)
        elif bucket == 1:
            val = 0x80 + rng.bounded(0x4000 - 0x80)
        elif bucket == 2:
            val = 0x4000 + rng.bounded(0x20_0000 - 0x4000)
        elif bucket == 3:
            val = 0x20_0000 + rng.bounded(MAX_VLQ_VALUE - 0x20_0000 + 1)
        else:
            val = rng.bounded(MAX_VLQ_VALUE + 1)

        encoded = encode_vlq(val)
        assert 1 <= len(encoded) <= 4
        for b in encoded[:-1]:
            assert (b & 0x80) != 0
        assert (encoded[-1] & 0x80) == 0
        decoded = decode_vlq_checked(encoded)
        assert decoded.value == val
        assert decoded.consumed == len(encoded)


def test_pbt_smf_encode_parse_roundtrip_and_running_status() -> None:
    rng = SplitMix64(0x534D_465F_524F_554E)
    for case in range(200):
        fmt_choice = rng.bounded(3)
        if fmt_choice == 0:
            smf_format = SmfFormat.SingleTrack
        elif fmt_choice == 1:
            smf_format = SmfFormat.MultiTrackSync
        else:
            smf_format = SmfFormat.MultiTrackAsync

        track_count = (
            1 if smf_format is SmfFormat.SingleTrack else 1 + rng.bounded(6)
        )
        if case % 5 == 0:
            fps_choice = rng.bounded(4)
            fps = (
                SmpteFps.Fps24,
                SmpteFps.Fps25,
                SmpteFps.Fps29Drop,
                SmpteFps.Fps30,
            )[fps_choice]
            division: TimeDivision = TimeDivision.Smpte(
                fps=fps, ticks_per_frame=1 + rng.bounded(80)
            )
        else:
            division = TimeDivision.TicksPerQuarter(ppqn=1 + rng.bounded(1920))

        tracks: list[MidiTrack] = []
        for _ in range(track_count):
            ev_count = 1 + rng.bounded(24)
            events: list[MidiEvent] = []
            for _ in range(ev_count):
                delta_ticks = rng.bounded(50_000)
                ch = rng.bounded(16)
                choice = rng.bounded(9)
                if choice == 0:
                    kind: MidiEventKind = MidiEventKind.Channel(
                        ChannelMessage.NoteOff(
                            channel=ch,
                            note=rng.bounded(128),
                            velocity=rng.bounded(128),
                        )
                    )
                elif choice == 1:
                    kind = MidiEventKind.Channel(
                        ChannelMessage.NoteOn(
                            channel=ch,
                            note=rng.bounded(128),
                            velocity=rng.bounded(128),
                        )
                    )
                elif choice == 2:
                    kind = MidiEventKind.Channel(
                        ChannelMessage.PolyAftertouch(
                            channel=ch,
                            note=rng.bounded(128),
                            pressure=rng.bounded(128),
                        )
                    )
                elif choice == 3:
                    kind = MidiEventKind.Channel(
                        ChannelMessage.ControlChange(
                            channel=ch,
                            controller=rng.bounded(128),
                            value=rng.bounded(128),
                        )
                    )
                elif choice == 4:
                    kind = MidiEventKind.Channel(
                        ChannelMessage.ProgramChange(
                            channel=ch, program=rng.bounded(128)
                        )
                    )
                elif choice == 5:
                    kind = MidiEventKind.Channel(
                        ChannelMessage.ChannelPressure(
                            channel=ch, pressure=rng.bounded(128)
                        )
                    )
                elif choice == 6:
                    kind = MidiEventKind.Channel(
                        ChannelMessage.PitchBend(
                            channel=ch, value=rng.bounded(PITCH_BEND_MAX + 1)
                        )
                    )
                elif choice == 7:
                    plen = rng.bounded(32)
                    payload = bytes(rng.bounded(128) for _ in range(plen))
                    kind = MidiEventKind.SysEx(
                        kind=SysExKind.F0 if rng.bounded(2) == 0 else SysExKind.F7,
                        data=payload,
                    )
                else:
                    us = 200_000 + rng.bounded(800_000)
                    kind = MidiEventKind.Meta(
                        meta_type=0x51,
                        data=bytes(((us >> 16) & 0xFF, (us >> 8) & 0xFF, us & 0xFF)),
                    )
                events.append(MidiEvent(delta_ticks=delta_ticks, kind=kind))
            events.append(
                MidiEvent(
                    delta_ticks=rng.bounded(480),
                    kind=MidiEventKind.Meta(meta_type=0x2F, data=b""),
                )
            )
            tracks.append(MidiTrack(events=events))

        file = MidiFile.new(smf_format, division, tracks)
        encoded = encode_smf(file)
        reparsed = parse_smf(encoded)
        assert reparsed == file


def test_pbt_tempo_map_monotonicity_and_inverse_bounds() -> None:
    rng = SplitMix64(0x5445_4D50_4F5F_4D41)
    for _ in range(250):
        ppqn = 1 + rng.bounded(1920)
        sample_rate_hz = 8_000 + rng.bounded(184_000)
        n_changes = 1 + rng.bounded(8)
        tick = 0
        changes: list[TempoChange] = []
        for _ in range(n_changes):
            us = 100_000 + rng.bounded(1_500_000)
            changes.append(TempoChange(tick=tick, microseconds_per_quarter=us))
            tick += 1 + rng.bounded(10_000)
        tmap = TempoMap.new(ppqn, changes)
        prev_us = 0
        prev_smp = 0
        for step in range(16):
            t = step * 1500 + rng.bounded(500)
            us = tmap.tick_to_micros(t)
            smp = tmap.tick_to_samples(t, sample_rate_hz)
            assert us >= prev_us
            assert smp >= prev_smp
            prev_us = us
            prev_smp = smp
            assert tmap.micros_to_tick(us) <= t
            assert tmap.samples_to_tick(smp, sample_rate_hz) <= t

        us0 = tmap.changes()[0].microseconds_per_quarter
        const_map = TempoMap.new(
            ppqn, [TempoChange(tick=0, microseconds_per_quarter=us0)]
        )
        probe = rng.bounded(100_000)
        assert ticks_to_micros_checked(probe, ppqn, us0) == const_map.tick_to_micros(
            probe
        )
        assert ticks_to_samples_checked(
            probe, ppqn, us0, sample_rate_hz
        ) == const_map.tick_to_samples(probe, sample_rate_hz)
        us_probe = ticks_to_micros_checked(probe, ppqn, us0)
        assert micros_to_ticks_checked(us_probe, ppqn, us0) <= probe
        smp_probe = ticks_to_samples_checked(probe, ppqn, us0, sample_rate_hz)
        assert samples_to_ticks_checked(smp_probe, ppqn, us0, sample_rate_hz) <= probe


def test_pbt_mpe_pitch_bend_and_processor_invariants() -> None:
    rng = SplitMix64(0x4D50_455F_4741_4D41)
    for _ in range(500):
        bend_range = rng.bounded(97)
        b1 = rng.bounded(PITCH_BEND_MAX)
        b2 = b1 + 1 + rng.bounded(PITCH_BEND_MAX - b1)
        c1 = mpe_pitch_bend_cents_x1000(b1, bend_range)
        c2 = mpe_pitch_bend_cents_x1000(b2, bend_range)
        assert c2 >= c1
        assert mpe_pitch_bend_cents_x1000(PITCH_BEND_CENTER, bend_range) == 0

        note = rng.bounded(128)
        freq = mpe_note_frequency_hz(note, b1, bend_range, 440.0)
        assert math.isfinite(freq) and freq > 0.0

        if bend_range >= 1:
            offset = float(c1) / 100_000.0
            q = semitones_to_pitch_bend_14(offset, bend_range)
            assert abs(q - b1) <= 1

    lower = MpeZoneConfig.new(MpeZoneKind.Lower, 7)
    upper = MpeZoneConfig.new(MpeZoneKind.Upper, 7)
    cfg = MpeConfiguration.new(lower, upper)
    proc = MpeProcessor.new(cfg)

    for _ in range(300):
        ch = rng.bounded(16)
        msg_kind = rng.bounded(4)
        if msg_kind == 0:
            msg: ChannelMessage = ChannelMessage.NoteOn(
                channel=ch, note=rng.bounded(128), velocity=1 + rng.bounded(127)
            )
        elif msg_kind == 1:
            msg = ChannelMessage.PitchBend(
                channel=ch, value=rng.bounded(PITCH_BEND_MAX + 1)
            )
        elif msg_kind == 2:
            msg = ChannelMessage.ControlChange(
                channel=ch, controller=74, value=rng.bounded(128)
            )
        else:
            msg = ChannelMessage.ChannelPressure(
                channel=ch, pressure=rng.bounded(128)
            )
        proc.process_message(msg)
        st = proc.channel_state(ch)
        assert st.pitch_bend_14 <= PITCH_BEND_MAX
        assert st.slide_cc74 <= 127
        assert st.pressure <= 127

    glide = encode_meend_glide(1, 0.0, 2.5, 48, 16, 15)
    assert len(glide) == 16


def test_pbt_random_mutated_bytes_never_crash_unhandled() -> None:
    rng = SplitMix64(0xDEAF_BEEF_CAFE_BABE)
    for _ in range(1000):
        length = rng.bounded(96)
        buf = bytearray(rng.next_u64() & 0xFF for _ in range(length))
        if length >= 14 and rng.bounded(2) == 0:
            buf[0:8] = b"MThd\x00\x00\x00\x06"
        with contextlib.suppress(MidiError):
            decode_vlq_checked(buf)
        with contextlib.suppress(MidiError):
            parse_smf(buf)
