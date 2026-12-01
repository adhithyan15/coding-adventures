"""Hostile-input and Zero-CVE security tests for ``midi_core`` (DAW03).

Exercises CWE-20, CWE-125, CWE-190, CWE-369, CWE-400, CWE-674, CWE-835,
and CWE-1333 boundaries across VLQ, SMF, MPE, and TempoMap APIs, plus
Python-specific bool rejection, huge-int OverflowError/str-limit guards,
integer width bounds, and FTZ canonicalization.
"""

from __future__ import annotations

import ast
import math
from pathlib import Path

import pytest

from midi_core import (
    MAX_EVENTS,
    MAX_META_BYTES,
    MAX_MIDI_BYTES,
    MAX_SYSEX_BYTES,
    MAX_TEMPO_CHANGES,
    MAX_TRACKS,
    MAX_VLQ_VALUE,
    ChannelMessage,
    MetaEvent,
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
    SysExKind,
    TempoChange,
    TempoMap,
    TimeDivision,
    bpm_to_us_per_quarter,
    decode_vlq,
    decode_vlq_checked,
    encode_meend_glide,
    encode_smf,
    encode_vlq,
    encode_vlq_into,
    micros_to_ticks_checked,
    mpe_note_frequency_hz,
    mpe_pitch_bend_cents_x1000,
    mpe_pitch_bend_semitones,
    parse_smf,
    samples_to_ticks_checked,
    semitones_to_pitch_bend_14,
    ticks_to_micros_checked,
    ticks_to_samples_checked,
    validate_bend_range,
    validate_channel,
    validate_data7,
    validate_pitch_bend_14,
    validate_ppqn,
    validate_sample_rate,
    validate_tempo_us,
)
from midi_core.error import U64_MAX, flush_denormal


def _build_smf(
    fmt: int, tracks: int, division: int, track_chunks: list[bytes]
) -> bytes:
    out = bytearray()
    out.extend(b"MThd")
    out.extend((6).to_bytes(4, "big"))
    out.extend(fmt.to_bytes(2, "big"))
    out.extend(tracks.to_bytes(2, "big"))
    out.extend(division.to_bytes(2, "big"))
    for chunk in track_chunks:
        out.extend(b"MTrk")
        out.extend(len(chunk).to_bytes(4, "big"))
        out.extend(chunk)
    return bytes(out)


def test_hostile_vlq_rejects_empty_truncated_overlong_and_overflow() -> None:
    with pytest.raises(MidiError) as exc:
        decode_vlq(b"")
    assert exc.value == MidiError.unexpected_eof("VLQ")

    with pytest.raises(MidiError) as exc:
        decode_vlq_checked(b"\x80")
    assert exc.value.kind == "UnexpectedEof"

    with pytest.raises(MidiError) as exc:
        decode_vlq_checked(b"\x81\x80\x80")
    assert exc.value.kind == "UnexpectedEof"

    # 4 continuation bytes in a row -> CWE-835 bounded rejection
    with pytest.raises(MidiError) as exc:
        decode_vlq_checked(b"\x80\x80\x80\x80\x00")
    assert exc.value == MidiError.vlq_too_long()

    with pytest.raises(MidiError) as exc:
        decode_vlq(b"\xff\xff\xff\xff")
    assert exc.value.kind == "VlqTooLong"

    with pytest.raises(MidiError) as exc:
        encode_vlq(MAX_VLQ_VALUE + 1)
    assert exc.value == MidiError.vlq_overflow(MAX_VLQ_VALUE + 1)

    with pytest.raises(MidiError) as exc:
        encode_vlq(0xFFFF_FFFF)
    assert exc.value == MidiError.vlq_overflow(0xFFFF_FFFF)


def test_hostile_smf_headers_and_allocation_bombs_rejected() -> None:
    # Truncated header
    with pytest.raises(MidiError) as exc:
        parse_smf(b"MThd\x00\x00\x00\x06\x00\x00")
    assert exc.value.kind == "UnexpectedEof"

    # Bad magic
    with pytest.raises(MidiError) as exc:
        parse_smf(b"RIFF\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0")
    assert exc.value.kind == "InvalidHeader"

    # MThd length != 6
    bad_len = bytearray(_build_smf(0, 1, 480, [b"\x00\xff\x2f\x00"]))
    bad_len[7] = 7
    with pytest.raises(MidiError) as exc:
        parse_smf(bytes(bad_len))
    assert exc.value.kind == "InvalidHeader"

    # Unsupported SMF format 3
    bad_fmt = _build_smf(3, 1, 480, [b"\x00\xff\x2f\x00"])
    with pytest.raises(MidiError) as exc:
        parse_smf(bad_fmt)
    assert exc.value.kind == "InvalidHeader"

    # Format 0 with 2 tracks
    fmt0_2trk = _build_smf(0, 2, 480, [b"\x00\xff\x2f\x00", b"\x00\xff\x2f\x00"])
    with pytest.raises(MidiError) as exc:
        parse_smf(fmt0_2trk)
    assert exc.value.kind == "InvalidHeader"

    # Zero tracks
    zero_trk = _build_smf(1, 0, 480, [])
    with pytest.raises(MidiError) as exc:
        parse_smf(zero_trk)
    assert exc.value.kind == "InvalidHeader"

    # > MAX_TRACKS
    too_many_trk = _build_smf(1, MAX_TRACKS + 1, 480, [])
    with pytest.raises(MidiError) as exc:
        parse_smf(too_many_trk)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_TRACKS"

    # Zero PPQN (CWE-369)
    zero_ppqn = _build_smf(0, 1, 0, [b"\x00\xff\x2f\x00"])
    with pytest.raises(MidiError) as exc:
        parse_smf(zero_ppqn)
    assert exc.value.kind == "InvalidHeader"

    # Invalid SMPTE fps & 0 subframes
    bad_smpte_fps = _build_smf(0, 1, 0x9010, [b"\x00\xff\x2f\x00"])
    with pytest.raises(MidiError) as exc:
        parse_smf(bad_smpte_fps)
    assert exc.value.kind == "InvalidHeader"

    bad_smpte_sub = _build_smf(0, 1, 0xE800, [b"\x00\xff\x2f\x00"])
    with pytest.raises(MidiError) as exc:
        parse_smf(bad_smpte_sub)
    assert exc.value.kind == "InvalidHeader"

    # CWE-400 Allocation bomb: declared MTrk length = 0xFFFF_FFFF on tiny buffer
    bomb = (
        b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0"
        b"MTrk\xff\xff\xff\xff\x00\xff\x2f\x00"
    )
    with pytest.raises(MidiError) as exc:
        parse_smf(bomb)
    assert exc.value.kind == "TrackLengthMismatch"

    # Exceeds MAX_MIDI_BYTES upfront
    oversized = b"\x00" * (MAX_MIDI_BYTES + 1)
    with pytest.raises(MidiError) as exc:
        parse_smf(oversized)
    assert exc.value == MidiError.limit_exceeded(
        "MAX_MIDI_BYTES", MAX_MIDI_BYTES + 1, MAX_MIDI_BYTES
    )


def test_hostile_running_status_and_sysex_meta_bombs_rejected() -> None:
    # Missing initial running status
    missing_rs = _build_smf(0, 1, 480, [b"\x00\x3c\x40\x00\xff\x2f\x00"])
    with pytest.raises(MidiError) as exc:
        parse_smf(missing_rs)
    assert exc.value.kind == "MissingStatusByte"

    # Running status MUST be cleared by Meta event (FF 03 00)
    after_meta = _build_smf(
        0,
        1,
        480,
        [b"\x00\x90\x3c\x40\x00\xff\x03\x00\x00\x3e\x40\x00\xff\x2f\x00"],
    )
    with pytest.raises(MidiError) as exc:
        parse_smf(after_meta)
    assert exc.value.kind == "MissingStatusByte"

    # Running status MUST be cleared by SysEx (F0 / F7)
    for sysex_tag in (0xF0, 0xF7):
        after_sysex = _build_smf(
            0,
            1,
            480,
            [
                bytes(
                    [
                        0x00,
                        0x90,
                        0x3C,
                        0x40,
                        0x00,
                        sysex_tag,
                        0x01,
                        0x7F,
                        0x00,
                        0x3E,
                        0x40,
                        0x00,
                        0xFF,
                        0x2F,
                        0x00,
                    ]
                )
            ],
        )
        with pytest.raises(MidiError) as exc:
            parse_smf(after_sysex)
        assert exc.value.kind == "MissingStatusByte"

    # Truncated channel message under running status
    trunc_msg = _build_smf(0, 1, 480, [b"\x00\x90\x3c"])
    with pytest.raises(MidiError) as exc:
        parse_smf(trunc_msg)
    assert exc.value.kind == "UnexpectedEof"

    # High bit set inside MIDI data byte (0x80)
    bad_data = _build_smf(0, 1, 480, [b"\x00\x90\x80\x40\x00\xff\x2f\x00"])
    with pytest.raises(MidiError) as exc:
        parse_smf(bad_data)
    assert exc.value.kind == "InvalidDataByte"
    assert exc.value.byte == 0x80

    # Disallowed system realtime byte in SMF
    bad_status = _build_smf(0, 1, 480, [b"\x00\xf8\x00\xff\x2f\x00"])
    with pytest.raises(MidiError) as exc:
        parse_smf(bad_status)
    assert exc.value.kind == "InvalidStatusByte"
    assert exc.value.status == 0xF8

    # SysEx bomb
    sysex_len_vlq = encode_vlq(MAX_SYSEX_BYTES + 1)
    trk = b"\x00\xf0" + sysex_len_vlq + b"\x00\xff\x2f\x00"
    with pytest.raises(MidiError) as exc:
        parse_smf(_build_smf(0, 1, 480, [trk]))
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_SYSEX_BYTES"

    # Meta bomb
    meta_len_vlq = encode_vlq(MAX_META_BYTES + 1)
    mtrk = b"\x00\xff\x01" + meta_len_vlq + b"\x00\xff\x2f\x00"
    with pytest.raises(MidiError) as exc:
        parse_smf(_build_smf(0, 1, 480, [mtrk]))
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_META_BYTES"

    # Missing EndOfTrack
    no_eot = _build_smf(0, 1, 480, [b"\x00\x90\x3c\x40"])
    with pytest.raises(MidiError) as exc:
        parse_smf(no_eot)
    assert exc.value.kind == "TrackLengthMismatch"

    # Trailing bytes after EndOfTrack inside MTrk
    after_eot = _build_smf(0, 1, 480, [b"\x00\xff\x2f\x00\x00\x90\x3c\x40"])
    with pytest.raises(MidiError) as exc:
        parse_smf(after_eot)
    assert exc.value.kind == "TrackLengthMismatch"

    # Trailing bytes after final MTrk
    trailing_file = _build_smf(0, 1, 480, [b"\x00\xff\x2f\x00"]) + b"\x01\x02"
    with pytest.raises(MidiError) as exc:
        parse_smf(trailing_file)
    assert exc.value.kind == "InvalidTrackHeader"


def test_hostile_max_events_enforced() -> None:
    # 500,000 NoteOn events + EndOfTrack = 500,001 events -> MAX_EVENTS exceeded
    trk = (b"\x00\x90\x3c\x40" * MAX_EVENTS) + b"\x00\xff\x2f\x00"
    smf = _build_smf(0, 1, 480, [trk])
    with pytest.raises(MidiError) as exc:
        parse_smf(smf)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_EVENTS"


def test_hostile_tempo_and_mpe_guards() -> None:
    with pytest.raises(MidiError) as exc:
        ticks_to_samples_checked(480, 0, 500_000, 48_000)
    assert exc.value.kind == "InvalidParameter"
    assert exc.value.field == "ppqn"

    with pytest.raises(MidiError) as exc:
        ticks_to_samples_checked(480, 480, 0, 48_000)
    assert exc.value.kind == "InvalidParameter"
    assert exc.value.field == "us_per_quarter"

    with pytest.raises(MidiError) as exc:
        ticks_to_samples_checked(480, 480, 500_000, 0)
    assert exc.value.kind == "InvalidParameter"
    assert exc.value.field == "sample_rate_hz"

    with pytest.raises(MidiError) as exc:
        ticks_to_samples_checked(U64_MAX, 1, 16_777_215, 384_000)
    assert exc.value.kind == "ArithmeticOverflow"

    with pytest.raises(MidiError) as exc:
        ticks_to_micros_checked(U64_MAX, 1, 16_777_215)
    assert exc.value.kind == "ArithmeticOverflow"

    with pytest.raises(MidiError) as exc:
        micros_to_ticks_checked(U64_MAX, 32_767, 1)
    assert exc.value.kind == "ArithmeticOverflow"

    with pytest.raises(MidiError) as exc:
        samples_to_ticks_checked(U64_MAX, 32_767, 1, 1)
    assert exc.value.kind == "ArithmeticOverflow"

    for bad in (float("nan"), float("inf"), float("-inf"), 0.0, -120.0):
        with pytest.raises(MidiError):
            bpm_to_us_per_quarter(bad)
        with pytest.raises(MidiError):
            mpe_note_frequency_hz(69, 8192, 48, bad)

    for bad in (float("nan"), float("inf"), float("-inf")):
        with pytest.raises(MidiError):
            semitones_to_pitch_bend_14(bad, 48)
        with pytest.raises(MidiError):
            encode_meend_glide(1, bad, 0.0, 48, 8, 10)
        with pytest.raises(MidiError):
            encode_meend_glide(1, 0.0, bad, 48, 8, 10)

    with pytest.raises(MidiError):
        semitones_to_pitch_bend_14(0.0, 0)
    with pytest.raises(MidiError):
        mpe_pitch_bend_cents_x1000(16_384, 48)
    with pytest.raises(MidiError):
        mpe_pitch_bend_cents_x1000(8_192, 97)

    # Overlapping MPE zones rejected
    lower = MpeZoneConfig.new(MpeZoneKind.Lower, 8)
    upper = MpeZoneConfig.new(MpeZoneKind.Upper, 7)
    with pytest.raises(MidiError):
        MpeConfiguration.new(lower, upper)

    # Non-monotonic tempo changes rejected
    with pytest.raises(MidiError):
        TempoMap.new(
            480,
            [
                TempoChange(tick=100, microseconds_per_quarter=500_000),
                TempoChange(tick=50, microseconds_per_quarter=400_000),
            ],
        )

    # Too many tempo changes rejected
    too_many = [
        TempoChange(tick=i, microseconds_per_quarter=500_000)
        for i in range(MAX_TEMPO_CHANGES + 1)
    ]
    with pytest.raises(MidiError) as exc:
        TempoMap.new(480, too_many)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_TEMPO_CHANGES"

    # Reject invalid ChannelMessage passed to encode_smf / MpeProcessor
    proc = MpeProcessor.new(MpeConfiguration.default_lower_15())
    with pytest.raises(MidiError):
        proc.process_message(ChannelMessage.NoteOn(channel=16, note=60, velocity=100))

    bad_file = MidiFile(
        format=SmfFormat.SingleTrack,
        division=TimeDivision.TicksPerQuarter(480),
        tracks=[
            MidiTrack(
                events=[
                    MidiEvent(
                        delta_ticks=0,
                        kind=MidiEventKind.Channel(
                            ChannelMessage.NoteOn(channel=0, note=128, velocity=100)
                        ),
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
        encode_smf(bad_file)
    with pytest.raises(MidiError):
        MetaEvent.SetTempo(microseconds_per_quarter=0).to_raw()


def test_hostile_review_regressions_meend_nrpn_and_meta() -> None:
    with pytest.raises(MidiError) as exc:
        encode_meend_glide(1, 0.0, 2.0, 48, 0, 10)
    assert exc.value.kind == "InvalidParameter"
    assert exc.value.field == "steps"

    # Extreme finite endpoints do not overflow (end - start) to NaN/Inf
    fmax = 1.7976931348623157e308
    extreme = encode_meend_glide(1, -fmax, fmax, 48, 3, 10)
    assert len(extreme) == 3
    assert extreme[0].kind == MidiEventKind.Channel(
        ChannelMessage.PitchBend(channel=1, value=0)
    )
    assert extreme[1].kind == MidiEventKind.Channel(
        ChannelMessage.PitchBend(channel=1, value=8192)
    )
    assert extreme[2].kind == MidiEventKind.Channel(
        ChannelMessage.PitchBend(channel=1, value=16383)
    )
    assert semitones_to_pitch_bend_14(fmax, 48) == 16383
    assert semitones_to_pitch_bend_14(-fmax, 48) == 0

    # NRPN clears active RPN before CC 6 Data Entry
    proc = MpeProcessor.new(MpeConfiguration())
    for cc, val in ((101, 0), (100, 6), (6, 15)):
        proc.process_message(
            ChannelMessage.ControlChange(channel=0, controller=cc, value=val)
        )
    assert proc.config().lower is not None
    assert proc.config().lower.member_channels == 15
    for cc, val in ((99, 1), (98, 20), (6, 0)):
        proc.process_message(
            ChannelMessage.ControlChange(channel=0, controller=cc, value=val)
        )
    assert proc.config().lower is not None
    assert proc.config().lower.member_channels == 15

    # Zone shrink preserves custom bend ranges on opposite zone
    upper = MpeZoneConfig.new(MpeZoneKind.Upper, 7).with_bend_ranges(24, 12)
    lower = MpeZoneConfig.new(MpeZoneKind.Lower, 5).with_bend_ranges(36, 7)
    dual = MpeProcessor.new(MpeConfiguration.new(lower, upper))
    for cc, val in ((101, 0), (100, 6), (6, 10)):
        dual.process_message(
            ChannelMessage.ControlChange(channel=0, controller=cc, value=val)
        )
    shrunk_upper = dual.config().upper
    assert shrunk_upper is not None
    assert shrunk_upper.member_channels == 4
    assert shrunk_upper.member_pitch_bend_range_semitones == 24
    assert shrunk_upper.master_pitch_bend_range_semitones == 12

    # SMF 1.0 Meta validation & from_raw <-> to_raw symmetry
    bad_meta_smf = _build_smf(0, 1, 480, [b"\x00\xff\x80\x00\x00\xff\x2f\x00"])
    with pytest.raises(MidiError):
        parse_smf(bad_meta_smf)
    with pytest.raises(MidiError):
        MidiEventKind.Meta(meta_type=0x80, data=b"").validate()
    with pytest.raises(MidiError):
        MetaEvent.from_raw(0x80, b"")
    with pytest.raises(MidiError):
        MetaEvent.Other(meta_type=0x80, data=b"").to_raw()
    with pytest.raises(MidiError):
        MetaEvent.from_raw(0x59, b"\x10\x00")
    with pytest.raises(MidiError):
        MetaEvent.from_raw(0x59, b"\x00\x02")
    with pytest.raises(MidiError):
        MetaEvent.from_raw(0x59, b"\x00")
    with pytest.raises(MidiError):
        MetaEvent.from_raw(0x58, bytes([4, 2, 24]))

    ks = MetaEvent.from_raw(0x59, b"\xfd\x01")
    assert ks == MetaEvent.KeySignature(sharps_flats=-3, is_minor=True)
    ty, raw = ks.to_raw()
    assert (ty, raw) == (0x59, b"\xfd\x01")


def test_python_bool_rejection_and_integer_width_bounds() -> None:
    for b in (True, False):
        with pytest.raises(MidiError):
            encode_vlq(b)
        with pytest.raises(MidiError):
            validate_channel(b)
        with pytest.raises(MidiError):
            validate_data7("note", b)
        with pytest.raises(MidiError):
            validate_pitch_bend_14(b)
        with pytest.raises(MidiError):
            validate_ppqn(b)
        with pytest.raises(MidiError):
            validate_tempo_us(b)
        with pytest.raises(MidiError):
            validate_sample_rate(b)
        with pytest.raises(MidiError):
            validate_bend_range(b)
        with pytest.raises(MidiError):
            mpe_pitch_bend_cents_x1000(b, 48)
        with pytest.raises(MidiError):
            mpe_pitch_bend_cents_x1000(8192, b)
        with pytest.raises(MidiError):
            mpe_note_frequency_hz(b, 8192, 48, 440.0)
        with pytest.raises(MidiError):
            mpe_note_frequency_hz(69, 8192, 48, b)
        with pytest.raises(MidiError):
            semitones_to_pitch_bend_14(b, 48)
        with pytest.raises(MidiError):
            bpm_to_us_per_quarter(b)
        with pytest.raises(MidiError):
            ticks_to_micros_checked(b, 480, 500_000)
        with pytest.raises(MidiError):
            encode_meend_glide(1, 0.0, 1.0, 48, b, 10)

    # Explicit u8/u16/u32/u64 bounds
    for bad_u8 in (-1, 256):
        with pytest.raises(MidiError):
            validate_channel(bad_u8)
        with pytest.raises(MidiError):
            validate_data7("note", bad_u8)
        with pytest.raises(MidiError):
            validate_bend_range(bad_u8)
    for bad_u16 in (-1, 65536):
        with pytest.raises(MidiError):
            validate_pitch_bend_14(bad_u16)
        with pytest.raises(MidiError):
            validate_ppqn(bad_u16)
    for bad_u32 in (-1, 1 << 32):
        with pytest.raises(MidiError):
            encode_vlq(bad_u32)
        with pytest.raises(MidiError):
            validate_tempo_us(bad_u32)
        with pytest.raises(MidiError):
            validate_sample_rate(bad_u32)
    for bad_u64 in (-1, 1 << 64):
        with pytest.raises(MidiError):
            ticks_to_micros_checked(bad_u64, 480, 500_000)


def test_python_huge_int_overflow_and_ftz_canonicalization() -> None:
    # Huge int causing OverflowError in float() and >4300-digit int-to-str limit
    huge = 10**5000
    with pytest.raises(MidiError):
        bpm_to_us_per_quarter(huge)
    with pytest.raises(MidiError):
        mpe_note_frequency_hz(69, 8192, 48, huge)
    with pytest.raises(MidiError):
        semitones_to_pitch_bend_14(huge, 48)
    with pytest.raises(MidiError):
        encode_vlq(huge)
    with pytest.raises(MidiError):
        ticks_to_micros_checked(huge, 480, 500_000)

    # Non-byte inputs rejected fail-closed
    with pytest.raises(MidiError):
        decode_vlq("00")  # type: ignore[arg-type]
    with pytest.raises(MidiError):
        parse_smf("MThd")  # type: ignore[arg-type]
    with pytest.raises(MidiError):
        encode_vlq_into(0, [])  # type: ignore[arg-type]

    # FTZ 1.0e-30 + -0.0 -> +0.0
    neg_zero = -0.0
    res_zero = flush_denormal(neg_zero)
    assert res_zero == 0.0 and math.copysign(1.0, res_zero) > 0.0
    assert flush_denormal(1.0e-31) == 0.0
    assert flush_denormal(-1.0e-31) == 0.0
    assert flush_denormal(1.0e-30) == 1.0e-30

    bend_zero = mpe_pitch_bend_semitones(8192, 48)
    assert bend_zero == 0.0 and math.copysign(1.0, bend_zero) > 0.0

    # Subnormal a4_hz flushes to 0.0 and is rejected
    with pytest.raises(MidiError):
        mpe_note_frequency_hz(69, 8192, 48, 1.0e-35)


def test_cwe1333_and_forbidden_imports() -> None:
    pkg_src = Path(__file__).resolve().parents[1] / "src" / "midi_core"
    forbidden_modules = {"re", "pickle", "ctypes", "subprocess", "os", "socket"}
    forbidden_calls = {"eval", "exec"}
    for py_file in pkg_src.rglob("*.py"):
        tree = ast.parse(py_file.read_text(encoding="utf-8"))
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                for alias in node.names:
                    assert alias.name not in forbidden_modules, (
                        f"forbidden import {alias.name} in {py_file}"
                    )
            elif isinstance(node, ast.ImportFrom):
                assert node.module not in forbidden_modules, (
                    f"forbidden import {node.module} in {py_file}"
                )
            elif isinstance(node, ast.Call) and isinstance(node.func, ast.Name):
                assert node.func.id not in forbidden_calls, (
                    f"forbidden call {node.func.id} in {py_file}"
                )


def test_hostile_tempomap_validates_midi_file_and_defensive_copies() -> None:
    # Unvalidated MidiFile with missing EndOfTrack or > MAX_TRACKS must fail
    bad_file = MidiFile(
        format=SmfFormat.SingleTrack,
        division=TimeDivision.TicksPerQuarter(480),
        tracks=[MidiTrack(events=[])],
    )
    with pytest.raises(MidiError):
        TempoMap.from_midi_file(bad_file)

    with pytest.raises(MidiError):
        TempoMap.from_midi_file(None)  # type: ignore[arg-type]

    # Coercing mutable bytearray payloads to immutable bytes
    buf = bytearray(b"abc")
    sx = MidiEventKind.SysEx(kind=SysExKind.F0, data=buf)  # type: ignore[arg-type]
    buf[0] = ord("Z")
    assert sx.data == b"abc"
    assert isinstance(sx.data, bytes)

    mt_buf = bytearray(b"track1")
    meta = MidiEventKind.Meta(meta_type=0x03, data=mt_buf)  # type: ignore[arg-type]
    mt_buf[0] = ord("X")
    assert meta.data == b"track1"
    assert isinstance(meta.data, bytes)

    # Defensive copy of track/event lists in MidiTrack.new and MidiFile.new
    eot = MidiEvent.new(0, MidiEventKind.Meta(meta_type=0x2F, data=b""))
    ev_list = [eot]
    trk = MidiTrack.new(ev_list)
    ev_list.append(eot)
    assert len(trk.events) == 1

    tr_list = [trk]
    mf = MidiFile.new(SmfFormat.SingleTrack, TimeDivision.TicksPerQuarter(480), tr_list)
    tr_list.append(trk)
    trk.events.append(eot)
    assert len(mf.tracks) == 1
    assert len(mf.tracks[0].events) == 1

    with pytest.raises(MidiError):
        TempoMap.new(480, bytearray())  # type: ignore[arg-type]
