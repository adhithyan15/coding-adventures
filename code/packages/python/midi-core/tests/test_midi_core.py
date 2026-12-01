"""Unit and Warrant-parity tests for ``midi_core`` (DAW03)."""

from __future__ import annotations

import math

import pytest

from midi_core import (
    MAX_MIDI_BYTES,
    MAX_VLQ_VALUE,
    PITCH_BEND_CENTER,
    ChannelMessage,
    MetaEvent,
    MicrosCount,
    MidiError,
    MidiEvent,
    MidiEventKind,
    MidiFile,
    MidiTrack,
    Millicents,
    MpeConfiguration,
    MpeProcessor,
    MpeZoneConfig,
    MpeZoneKind,
    SampleCount,
    SmfFormat,
    SmpteFps,
    SysExKind,
    TempoChange,
    TempoMap,
    TimeDivision,
    VlqDecoded,
    bpm_to_us_per_quarter,
    decode_vlq_checked,
    encode_meend_glide,
    encode_smf,
    encode_vlq,
    encode_vlq_into,
    mpe_note_frequency_hz,
    mpe_pitch_bend_cents_x1000,
    mpe_pitch_bend_millicents,
    parse_smf,
    ticks_to_micros_checked,
    ticks_to_micros_count,
    ticks_to_sample_count,
    ticks_to_samples_checked,
)


def test_warrant_examples_parity() -> None:
    # VLQ examples
    with pytest.raises(MidiError) as exc:
        decode_vlq_checked(b"")
    assert exc.value == MidiError.unexpected_eof("VLQ")

    assert decode_vlq_checked(b"\x00") == VlqDecoded(value=0, consumed=1)
    assert decode_vlq_checked(b"\x7f") == VlqDecoded(value=127, consumed=1)
    assert decode_vlq_checked(b"\x81\x00") == VlqDecoded(value=128, consumed=2)
    assert decode_vlq_checked(b"\xff\xff\xff\x7f") == VlqDecoded(
        value=268_435_455, consumed=4
    )
    with pytest.raises(MidiError) as exc:
        decode_vlq_checked(b"\x81\x80\x80\x80\x00")
    assert exc.value == MidiError.vlq_too_long()
    with pytest.raises(MidiError) as exc:
        decode_vlq_checked(b"\x81")
    assert exc.value == MidiError.unexpected_eof("VLQ")

    assert encode_vlq(0) == b"\x00"
    assert encode_vlq(127) == b"\x7f"
    assert encode_vlq(128) == b"\x81\x00"
    assert encode_vlq(268_435_455) == b"\xff\xff\xff\x7f"
    with pytest.raises(MidiError) as exc:
        encode_vlq(268_435_456)
    assert exc.value == MidiError.vlq_overflow(268_435_456)

    # MPE examples
    assert mpe_pitch_bend_cents_x1000(8192, 48) == 0
    assert mpe_pitch_bend_cents_x1000(0, 48) == -4_800_000
    assert mpe_pitch_bend_cents_x1000(16383, 48) == 4_799_414
    assert mpe_pitch_bend_cents_x1000(8191, 48) == -585
    assert mpe_pitch_bend_millicents(16383, 48) == Millicents(cents_x1000=4_799_414)

    # Tempo examples
    assert ticks_to_samples_checked(480, 480, 500_000, 48_000) == 24_000
    assert ticks_to_sample_count(480, 480, 500_000, 48_000) == SampleCount(
        samples=24_000
    )
    assert ticks_to_micros_checked(480, 480, 500_000) == 500_000
    assert ticks_to_micros_count(480, 480, 500_000) == MicrosCount(micros=500_000)


def test_vlq_encode_into_and_3byte() -> None:
    buf = bytearray(b"hdr")
    written = encode_vlq_into(16_384, buf)
    assert written == 3
    assert buf == b"hdr\x81\x80\x00"
    assert decode_vlq_checked(memoryview(buf)[3:]) == VlqDecoded(
        value=16_384, consumed=3
    )

    with pytest.raises(MidiError):
        encode_vlq_into(MAX_VLQ_VALUE + 1, buf)
    assert buf == b"hdr\x81\x80\x00"


def test_midi_events_and_meta_roundtrip() -> None:
    msgs = [
        ChannelMessage.NoteOff(channel=0, note=60, velocity=64),
        ChannelMessage.NoteOn(channel=1, note=62, velocity=100),
        ChannelMessage.PolyAftertouch(channel=2, note=64, pressure=50),
        ChannelMessage.ControlChange(channel=3, controller=74, value=80),
        ChannelMessage.ProgramChange(channel=4, program=12),
        ChannelMessage.ChannelPressure(channel=5, pressure=90),
        ChannelMessage.PitchBend(channel=6, value=PITCH_BEND_CENTER),
    ]
    for msg in msgs:
        buf = bytearray()
        msg.encode_into(buf)
        status = msg.status_byte()
        assert buf[0] == status
        assert msg.channel_index() == msg.channel
        decoded, used = ChannelMessage.decode_with_status(
            status, memoryview(buf)[1:], 1
        )
        assert decoded == msg
        assert used == len(buf) - 1

    # ChannelMessage decode edge cases
    with pytest.raises(MidiError):
        ChannelMessage.decode_with_status(0x90, memoryview(b"\x3c\x80"), 0)
    with pytest.raises(MidiError):
        ChannelMessage.decode_with_status(0xC0, memoryview(b""), 0)
    with pytest.raises(MidiError):
        ChannelMessage.decode_with_status(0xC0, memoryview(b"\x80"), 0)
    with pytest.raises(MidiError):
        ChannelMessage.decode_with_status(0xF8, memoryview(b""), 0)
    with pytest.raises(MidiError):
        msgs[0].encode_into([])  # type: ignore[arg-type]

    # MetaEvent roundtrips
    metas = [
        MetaEvent.EndOfTrack(),
        MetaEvent.SetTempo(microseconds_per_quarter=500_000),
        MetaEvent.TimeSignature(
            numerator=4,
            denominator_pow2=2,
            clocks_per_click=24,
            thirty_seconds_per_quarter=8,
        ),
        MetaEvent.KeySignature(sharps_flats=2, is_minor=False),
        MetaEvent.KeySignature(sharps_flats=-3, is_minor=True),
        MetaEvent.TrackName(data=b"Sitar"),
        MetaEvent.Other(meta_type=0x01, data=b"hello"),
    ]
    for meta in metas:
        mt, raw = meta.to_raw()
        assert MetaEvent.from_raw(mt, raw) == meta

    # MetaEvent error cases
    with pytest.raises(MidiError):
        MetaEvent.KeySignature(sharps_flats=8, is_minor=False).to_raw()
    with pytest.raises(MidiError):
        MetaEvent.KeySignature(sharps_flats=0, is_minor=1).to_raw()  # type: ignore[arg-type]
    with pytest.raises(MidiError):
        MetaEvent.TrackName(data="abc").to_raw()  # type: ignore[arg-type]
    with pytest.raises(MidiError):
        MetaEvent.TrackName(data=b"x" * (65_536 + 1)).to_raw()
    with pytest.raises(MidiError):
        MetaEvent.Other(meta_type=0x01, data=b"x" * (65_536 + 1)).to_raw()
    with pytest.raises(MidiError):
        MetaEvent.Other(meta_type=0x01, data="bad").to_raw()  # type: ignore[arg-type]
    with pytest.raises(MidiError):
        MetaEvent.from_raw(0x2F, b"\x00")
    with pytest.raises(MidiError):
        MetaEvent.from_raw(0x51, b"\x00\x00")
    with pytest.raises(MidiError):
        MetaEvent.from_raw(0x51, b"\x00\x00\x00")
    with pytest.raises(MidiError):
        MetaEvent.from_raw(0x01, b"x" * (65_536 + 1))
    with pytest.raises(MidiError):
        MetaEvent.from_raw(0x01, "bad")  # type: ignore[arg-type]

    # MidiEventKind validation & as_meta
    ev = MidiEvent.new(120, MidiEventKind.Meta(meta_type=0x03, data=b"Lead"))
    assert ev.kind.as_meta() == MetaEvent.TrackName(data=b"Lead")
    assert (
        MidiEvent.new(0, MidiEventKind.Channel(msgs[0])).kind.as_meta() is None
    )
    with pytest.raises(MidiError):
        MidiEvent.new(MAX_VLQ_VALUE + 1, MidiEventKind.Meta(meta_type=0x2F, data=b""))
    with pytest.raises(MidiError):
        MidiEventKind.Meta(meta_type=0x2F, data=b"\x01").validate()
    with pytest.raises(MidiError):
        MidiEventKind.SysEx(kind=SysExKind.F0, data=b"x" * (65_536 + 1)).validate()


def test_smf_running_status_parsing_and_validation() -> None:
    # Hand-crafted SMF with running status across NoteOn and ProgramChange
    trk = bytes(
        [
            0x00,
            0x90,
            0x3C,
            0x64,  # NoteOn ch 0, 60, 100
            0x60,
            0x3E,
            0x50,  # running status NoteOn ch 0, 62, 80
            0x00,
            0xC0,
            0x05,  # ProgramChange ch 0, 5
            0x10,
            0x06,  # running status ProgramChange ch 0, 6
            0x00,
            0xFF,
            0x2F,
            0x00,  # EndOfTrack
        ]
    )
    smf_bytes = (
        b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0MTrk"
        + len(trk).to_bytes(4, "big")
        + trk
    )
    parsed = parse_smf(smf_bytes)
    assert parsed.format is SmfFormat.SingleTrack
    assert parsed.division == TimeDivision.TicksPerQuarter(480)
    assert len(parsed.tracks) == 1
    assert len(parsed.tracks[0].events) == 5

    # Roundtrip encode -> parse
    reencoded = encode_smf(parsed)
    assert parse_smf(reencoded) == parsed

    # TimeDivision & SmfFormat validation
    for fps in (SmpteFps.Fps24, SmpteFps.Fps25, SmpteFps.Fps29Drop, SmpteFps.Fps30):
        div = TimeDivision.Smpte(fps=fps, ticks_per_frame=40)
        assert TimeDivision.from_u16(div.to_u16()) == div
    with pytest.raises(MidiError):
        TimeDivision.TicksPerQuarter(0).to_u16()
    with pytest.raises(MidiError):
        TimeDivision.Smpte(fps=SmpteFps.Fps24, ticks_per_frame=0).to_u16()

    # MidiFile validation errors
    with pytest.raises(MidiError):
        MidiFile.new(SmfFormat.SingleTrack, TimeDivision.TicksPerQuarter(480), [])
    with pytest.raises(MidiError):
        MidiFile.new(
            SmfFormat.SingleTrack,
            TimeDivision.TicksPerQuarter(480),
            [MidiTrack(events=[]), MidiTrack(events=[])],
        )
    with pytest.raises(MidiError):
        MidiFile.new(
            SmfFormat.SingleTrack,
            TimeDivision.TicksPerQuarter(480),
            [MidiTrack(events=[])],
        )
    with pytest.raises(MidiError):
        MidiFile.new(
            SmfFormat.SingleTrack,
            TimeDivision.TicksPerQuarter(480),
            [
                MidiTrack(
                    events=[
                        MidiEvent(
                            delta_ticks=0,
                            kind=MidiEventKind.Meta(meta_type=0x2F, data=b""),
                        ),
                        MidiEvent(
                            delta_ticks=0,
                            kind=MidiEventKind.Meta(meta_type=0x2F, data=b""),
                        ),
                    ]
                )
            ],
        )
    with pytest.raises(MidiError):
        MidiFile.new(
            SmfFormat.SingleTrack,
            TimeDivision.TicksPerQuarter(480),
            [
                MidiTrack(
                    events=[
                        MidiEvent(
                            delta_ticks=0,
                            kind=MidiEventKind.Channel(
                                ChannelMessage.NoteOn(channel=0, note=60, velocity=64)
                            ),
                        )
                    ]
                )
            ],
        )

    # encode_smf MAX_MIDI_BYTES check
    big_sysex = MidiEvent(
        delta_ticks=0,
        kind=MidiEventKind.SysEx(kind=SysExKind.F0, data=b"\x01" * 65_536),
    )
    n_needed = (MAX_MIDI_BYTES // 65_536) + 2
    big_track = MidiTrack(
        events=[big_sysex] * n_needed
        + [MidiEvent(delta_ticks=0, kind=MidiEventKind.Meta(meta_type=0x2F, data=b""))]
    )
    with pytest.raises(MidiError) as exc:
        encode_smf(
            MidiFile(
                format=SmfFormat.SingleTrack,
                division=TimeDivision.TicksPerQuarter(480),
                tracks=[big_track],
            )
        )
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_MIDI_BYTES"


def test_mpe_zones_processor_and_meend() -> None:
    lower = MpeZoneConfig.new(MpeZoneKind.Lower, 4).with_bend_ranges(48, 2)
    upper = MpeZoneConfig.new(MpeZoneKind.Upper, 4).with_bend_ranges(24, 12)
    assert lower.master_channel() == 0
    assert upper.master_channel() == 15
    assert lower.contains_member(1) and lower.contains_member(4)
    assert not lower.contains_member(0) and not lower.contains_member(5)
    assert upper.contains_member(14) and upper.contains_member(11)
    assert not upper.contains_member(15) and not upper.contains_member(10)

    cfg = MpeConfiguration.new(lower, upper)
    assert cfg.bend_range_for_channel(0) == 2
    assert cfg.bend_range_for_channel(2) == 48
    assert cfg.bend_range_for_channel(8) == 2
    assert cfg.bend_range_for_channel(12) == 24
    assert cfg.bend_range_for_channel(15) == 12

    mcm = MpeConfiguration.encode_mcm_messages(lower)
    assert len(mcm) == 3

    # MpeProcessor full lifecycle
    proc = MpeProcessor.new(cfg)
    proc.process_message(ChannelMessage.NoteOn(channel=2, note=60, velocity=100))
    assert len(proc.active_channels()) == 1
    proc.process_message(ChannelMessage.PitchBend(channel=2, value=12000))
    proc.process_message(ChannelMessage.ChannelPressure(channel=2, pressure=77))
    proc.process_message(
        ChannelMessage.ControlChange(channel=2, controller=74, value=99)
    )
    st = proc.channel_state(2)
    assert st.active and st.note == 60 and st.velocity == 100
    assert st.pitch_bend_14 == 12000 and st.pressure == 77 and st.slide_cc74 == 99

    # NoteOn velocity 0 acts as NoteOff; CC 123 All Notes Off deactivates
    proc.process_message(ChannelMessage.NoteOn(channel=2, note=60, velocity=0))
    assert not proc.channel_state(2).active
    proc.process_message(ChannelMessage.NoteOn(channel=3, note=64, velocity=90))
    proc.process_message(
        ChannelMessage.ControlChange(channel=3, controller=123, value=0)
    )
    assert not proc.channel_state(3).active
    proc.process_message(ChannelMessage.NoteOff(channel=3, note=64, velocity=0))
    assert proc.channel_state(3).velocity == 0

    # RPN 0x0000 updates pitch-bend sensitivity
    for ch, val in ((0, 7), (2, 36), (15, 5), (12, 12)):
        for cc, v in ((101, 0), (100, 0), (6, val)):
            proc.process_message(
                ChannelMessage.ControlChange(channel=ch, controller=cc, value=v)
            )
    assert proc.config().bend_range_for_channel(0) == 7
    assert proc.config().bend_range_for_channel(2) == 36
    assert proc.config().bend_range_for_channel(15) == 5
    assert proc.config().bend_range_for_channel(12) == 12

    # RPN 0x0006 on ch 15 shrinks lower zone
    for cc, val in ((101, 0), (100, 6), (6, 12)):
        proc.process_message(
            ChannelMessage.ControlChange(channel=15, controller=cc, value=val)
        )
    assert proc.config().lower is not None
    assert proc.config().lower.member_channels == 2
    # Clear upper via value=0
    proc.process_message(
        ChannelMessage.ControlChange(channel=15, controller=6, value=0)
    )
    assert proc.config().upper is None

    # Frequency and meend single-step
    assert math.isclose(
        mpe_note_frequency_hz(69, 8192, 48, 440.0), 440.0, rel_tol=1e-12
    )
    single = encode_meend_glide(1, -2.0, 2.0, 48, 1, 10)
    assert len(single) == 1
    assert single[0].delta_ticks == 0


def test_tempo_map_extraction_and_bpm() -> None:
    assert bpm_to_us_per_quarter(120.0) == 500_000
    assert bpm_to_us_per_quarter(24_000_000.0) == 3  # 2.5 rounds half-away to 3

    # Extract TempoMap from multi-track SMF (unsorted & duplicate ticks)
    t0 = MidiTrack(
        events=[
            MidiEvent(
                delta_ticks=0,
                kind=MidiEventKind.Meta(
                    meta_type=0x51, data=bytes((0x07, 0xA1, 0x20))  # 500_000
                ),
            ),
            MidiEvent(
                delta_ticks=480,
                kind=MidiEventKind.Meta(
                    meta_type=0x51, data=bytes((0x0F, 0x42, 0x40))  # 1_000_000
                ),
            ),
            MidiEvent(delta_ticks=0, kind=MidiEventKind.Meta(meta_type=0x2F, data=b"")),
        ]
    )
    t1 = MidiTrack(
        events=[
            MidiEvent(
                delta_ticks=480,
                kind=MidiEventKind.Meta(
                    meta_type=0x51, data=bytes((0x03, 0xD0, 0x90))  # 250_000
                ),
            ),
            MidiEvent(delta_ticks=0, kind=MidiEventKind.Meta(meta_type=0x2F, data=b"")),
        ]
    )
    smf = MidiFile.new(
        SmfFormat.MultiTrackSync, TimeDivision.TicksPerQuarter(480), [t0, t1]
    )
    tmap = TempoMap.from_midi_file(smf)
    assert tmap.ticks_per_quarter() == 480
    assert tmap == TempoMap.new(480, tmap.changes())
    assert tmap != "not a tempo map"

    # TempoMap starting after tick 0 prepends default 500_000 at tick 0
    delayed = TempoMap.new(
        480, [TempoChange(tick=480, microseconds_per_quarter=250_000)]
    )
    assert delayed.changes()[0] == TempoChange(tick=0, microseconds_per_quarter=500_000)
    assert delayed.tick_to_micros(960) == 500_000 + 250_000
    assert delayed.micros_to_tick(750_000) == 960
    assert delayed.tick_to_samples(960, 48_000) == 36_000
    assert delayed.samples_to_tick(36_000, 48_000) == 960

    # Empty changes defaults to 500_000 at tick 0
    empty_map = TempoMap.new(480, [])
    assert empty_map.changes() == [
        TempoChange(tick=0, microseconds_per_quarter=500_000)
    ]

    # SMPTE MidiFile rejected by TempoMap.from_midi_file
    smpte_smf = MidiFile.new(
        SmfFormat.SingleTrack,
        TimeDivision.Smpte(fps=SmpteFps.Fps24, ticks_per_frame=40),
        [
            MidiTrack(
                events=[
                    MidiEvent(
                        delta_ticks=0,
                        kind=MidiEventKind.Meta(meta_type=0x2F, data=b""),
                    )
                ]
            )
        ],
    )
    with pytest.raises(MidiError):
        TempoMap.from_midi_file(smpte_smf)
