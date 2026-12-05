"""Self-contained MIDI 1.0 / MPE byte stream exporter (`IND01`).

Supports Master Channel MPE Configuration Messages (RPN ``00 06``), Pitch Bend
Sensitivity (RPN ``00 00``, default ``+/-48`` semitones), 14-bit Pitch Bend,
``CC74`` Slide/Timbre, Channel Pressure, Note-On, and Note-Off with strict
event and byte caps (**CWE-400**).
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass

from indian_music_theory.error import (
    I64_MAX,
    I64_MIN,
    U8_MAX,
    U16_MAX,
    MusicTheoryError,
    validate_finite_raw,
    validate_int_range,
    validate_sequence,
)
from indian_music_theory.ornament import CurvePoint

DEFAULT_MPE_BEND_RANGE_SEMITONES: int = 48
"""Default MPE Pitch Bend range in semitones (``+/-48`` = ``+/-4800`` cents)."""

MAX_MPE_BEND_RANGE_SEMITONES: int = 96
"""Maximum supported MPE Pitch Bend range in semitones (``+/-96`` semitones)."""

MIDI_PITCH_BEND_CENTER: int = 8192
"""Neutral 14-bit MIDI Pitch Bend center value (``0x2000`` = ``8192``)."""

MIDI_PITCH_BEND_MAX: int = 16383
"""Maximum 14-bit MIDI Pitch Bend value (``0x3FFF`` = ``16383``)."""

MAX_MPE_EVENTS: int = 65_536
"""Maximum MPE events exported in a single stream (**CWE-400**)."""

MAX_MPE_BYTES: int = 1_048_576
"""Maximum serialized MIDI 1.0 byte length emitted by ``encode_midi_messages``."""


@dataclass(frozen=True, slots=True)
class PitchBend14:
    """Validated 14-bit MIDI Pitch Bend value in ``[0, 16383]``."""

    value: int

    def __post_init__(self) -> None:
        validate_int_range("value", self.value, 0, U16_MAX)


def mpe_pitch_bend_14bit(cents: int, bend_range_semitones: int) -> int:
    """Convert signed integer cent offset to 14-bit MIDI Pitch Bend ``[0, 16383]``."""
    c = validate_int_range("cents", cents, I64_MIN, I64_MAX)
    bend_range = validate_int_range(
        "bend_range_semitones", bend_range_semitones, 0, U8_MAX
    )
    if bend_range == 0 or bend_range > MAX_MPE_BEND_RANGE_SEMITONES:
        raise MusicTheoryError.invalid_input(
            f"bend_range_semitones must be in 1..={MAX_MPE_BEND_RANGE_SEMITONES}, "
            f"got {bend_range}"
        )
    max_cents = bend_range * 100
    if c < -max_cents or c > max_cents:
        raise MusicTheoryError.invalid_input(
            f"cents {c} out of range [-{max_cents}, {max_cents}]"
        )
    # Truncated toward zero to match Rust/Warrant div_trunc semantics.
    prod = c * MIDI_PITCH_BEND_CENTER
    delta = -(abs(prod) // max_cents) if prod < 0 else (prod // max_cents)
    raw = MIDI_PITCH_BEND_CENTER + delta
    return max(0, min(MIDI_PITCH_BEND_MAX, raw))


def mpe_pitch_bend_14bit_record(
    cents: int, bend_range_semitones: int
) -> PitchBend14:
    """Convert signed integer cent offset to a ``PitchBend14`` record."""
    return PitchBend14(value=mpe_pitch_bend_14bit(cents, bend_range_semitones))


def mpe_pitch_bend_14bit_f64(cents: float, bend_range_semitones: int) -> int:
    """Convert finite float cent offset to 14-bit MIDI Pitch Bend ``[0, 16383]``."""
    c = validate_finite_raw("cents", cents)
    bend_range = validate_int_range(
        "bend_range_semitones", bend_range_semitones, 0, U8_MAX
    )
    if bend_range == 0 or bend_range > MAX_MPE_BEND_RANGE_SEMITONES:
        raise MusicTheoryError.invalid_input(
            f"bend_range_semitones must be in 1..={MAX_MPE_BEND_RANGE_SEMITONES}, "
            f"got {bend_range}"
        )
    max_cents = float(bend_range) * 100.0
    if abs(c) > max_cents:
        raise MusicTheoryError.invalid_input(f"cents {c} exceeds +/-{max_cents}")
    scaled = 8192.0 + (c / max_cents) * 8192.0
    rounded = int(max(0.0, min(float(MIDI_PITCH_BEND_MAX), scaled)) + 0.5)
    return max(0, min(MIDI_PITCH_BEND_MAX, rounded))


class MpeEvent:
    """Base class for standard MIDI 1.0 / MPE channel events."""


@dataclass(frozen=True, slots=True)
class MpeConfiguration(MpeEvent):
    """MPE Configuration Message (RPN ``00 06``) on ``master_channel``."""

    master_channel: int
    member_channels: int


@dataclass(frozen=True, slots=True)
class RpnPitchBendRange(MpeEvent):
    """RPN ``00 00`` Pitch Bend Sensitivity on ``channel``."""

    channel: int
    semitones: int
    cents: int


@dataclass(frozen=True, slots=True)
class NoteOn(MpeEvent):
    """Note On (``0x90 | channel``)."""

    channel: int
    note: int
    velocity: int


@dataclass(frozen=True, slots=True)
class NoteOff(MpeEvent):
    """Note Off (``0x80 | channel``)."""

    channel: int
    note: int
    velocity: int


@dataclass(frozen=True, slots=True)
class PitchBend(MpeEvent):
    """14-bit Pitch Bend (``0xE0 | channel``, value in ``0..=16383``)."""

    channel: int
    value_14bit: int


@dataclass(frozen=True, slots=True)
class SlideCc74(MpeEvent):
    """MPE Slide / Timbre (``CC74``)."""

    channel: int
    value: int


@dataclass(frozen=True, slots=True)
class ChannelPressure(MpeEvent):
    """Channel Pressure / Aftertouch (``0xD0 | channel``)."""

    channel: int
    value: int


def _validate_channel(ch: int) -> int:
    val = validate_int_range("channel", ch, 0, U8_MAX)
    if val > 15:
        raise MusicTheoryError.invalid_input(
            f"MIDI channel must be in 0..=15, got {val}"
        )
    return val


def _validate_data7(name: str, val: int) -> int:
    num = validate_int_range(name, val, 0, U8_MAX)
    if num > 127:
        raise MusicTheoryError.invalid_input(
            f"{name} must be in 0..=127, got {num}"
        )
    return num


def configure_lower_zone(
    member_channels: int,
    bend_range_semitones: int,
) -> list[MpeEvent]:
    """Emit Lower-Zone MPE configuration and ``+/-bend_range`` setup events."""
    members = validate_int_range("member_channels", member_channels, 0, U8_MAX)
    if members == 0 or members > 15:
        raise MusicTheoryError.invalid_input(
            f"MPE lower-zone member_channels must be in 1..=15, got {members}"
        )
    bend_range = validate_int_range(
        "bend_range_semitones", bend_range_semitones, 0, U8_MAX
    )
    if bend_range == 0 or bend_range > MAX_MPE_BEND_RANGE_SEMITONES:
        raise MusicTheoryError.invalid_input(
            f"bend_range_semitones must be in 1..={MAX_MPE_BEND_RANGE_SEMITONES}, "
            f"got {bend_range}"
        )

    events: list[MpeEvent] = [
        MpeConfiguration(master_channel=0, member_channels=members),
        RpnPitchBendRange(channel=0, semitones=2, cents=0),
    ]
    for ch in range(1, members + 1):
        events.append(
            RpnPitchBendRange(channel=ch, semitones=bend_range, cents=0)
        )
    return events


def export_ornament_note(
    member_channel: int,
    base_midi_note: int,
    velocity: int,
    curve: Sequence[CurvePoint],
    bend_range_semitones: int,
) -> list[MpeEvent]:
    """Convert an ornament ``CurvePoint`` sequence into bounded MPE events."""
    ch = validate_int_range("member_channel", member_channel, 0, U8_MAX)
    if ch == 0 or ch > 15:
        raise MusicTheoryError.invalid_input(
            f"MPE member_channel must be in 1..=15, got {ch}"
        )
    note = _validate_data7("base_midi_note", base_midi_note)
    vel = _validate_data7("velocity", velocity)
    raw_curve = validate_sequence("curve", curve, max_len=MAX_MPE_EVENTS)
    if not raw_curve:
        raise MusicTheoryError.invalid_input("ornament curve cannot be empty")

    estimated_events = len(raw_curve) * 3 + 2
    if estimated_events > MAX_MPE_EVENTS:
        raise MusicTheoryError.capacity_exceeded(
            f"exported event count {estimated_events} exceeds "
            f"MAX_MPE_EVENTS ({MAX_MPE_EVENTS})"
        )

    pts: list[CurvePoint] = []
    for item in raw_curve:
        if not isinstance(item, CurvePoint):
            raise MusicTheoryError.invalid_input(
                "all curve entries must be CurvePoint instances"
            )
        pts.append(item)

    first_bend = mpe_pitch_bend_14bit_f64(pts[0].pitch_cents, bend_range_semitones)
    events: list[MpeEvent] = [
        PitchBend(channel=ch, value_14bit=first_bend),
        NoteOn(channel=ch, note=note, velocity=vel),
    ]

    for pt in pts:
        bend = mpe_pitch_bend_14bit_f64(pt.pitch_cents, bend_range_semitones)
        cc74 = _validate_data7("timbre_cc74", pt.timbre_cc74)
        press = _validate_data7("pressure", pt.pressure)
        events.append(PitchBend(channel=ch, value_14bit=bend))
        events.append(SlideCc74(channel=ch, value=cc74))
        events.append(ChannelPressure(channel=ch, value=press))

    events.append(NoteOff(channel=ch, note=note, velocity=0))
    return events


def _append_checked(buf: bytearray, chunk: tuple[int, ...]) -> None:
    if len(buf) + len(chunk) > MAX_MPE_BYTES:
        raise MusicTheoryError.capacity_exceeded(
            f"MIDI byte stream exceeds MAX_MPE_BYTES ({MAX_MPE_BYTES})"
        )
    buf.extend(chunk)


def encode_midi_messages(events: Sequence[MpeEvent]) -> bytes:
    """Encode ``MpeEvent`` objects into bounded standard MIDI 1.0 bytes."""
    raw_events = validate_sequence("events", events, max_len=MAX_MPE_EVENTS)

    buf = bytearray()
    for ev in raw_events:
        if isinstance(ev, MpeConfiguration):
            master = validate_int_range(
                "master_channel", ev.master_channel, 0, U8_MAX
            )
            if master not in (0, 15):
                raise MusicTheoryError.invalid_input(
                    "MPE master_channel must be 0 or 15"
                )
            members = validate_int_range(
                "member_channels", ev.member_channels, 0, U8_MAX
            )
            if members > 15:
                raise MusicTheoryError.invalid_input(
                    "member_channels must be in 0..=15"
                )
            _append_checked(
                buf,
                (
                    0xB0 | master,
                    101,
                    0,
                    0xB0 | master,
                    100,
                    6,
                    0xB0 | master,
                    6,
                    members,
                ),
            )
        elif isinstance(ev, RpnPitchBendRange):
            ch = _validate_channel(ev.channel)
            st = _validate_data7("semitones", ev.semitones)
            ct = _validate_data7("cents", ev.cents)
            _append_checked(
                buf,
                (
                    0xB0 | ch,
                    101,
                    0,
                    0xB0 | ch,
                    100,
                    0,
                    0xB0 | ch,
                    6,
                    st,
                    0xB0 | ch,
                    38,
                    ct,
                ),
            )
        elif isinstance(ev, NoteOn):
            ch = _validate_channel(ev.channel)
            n = _validate_data7("note", ev.note)
            v = _validate_data7("velocity", ev.velocity)
            _append_checked(buf, (0x90 | ch, n, v))
        elif isinstance(ev, NoteOff):
            ch = _validate_channel(ev.channel)
            n = _validate_data7("note", ev.note)
            v = _validate_data7("velocity", ev.velocity)
            _append_checked(buf, (0x80 | ch, n, v))
        elif isinstance(ev, PitchBend):
            ch = _validate_channel(ev.channel)
            val = validate_int_range("value_14bit", ev.value_14bit, 0, U16_MAX)
            if val > MIDI_PITCH_BEND_MAX:
                raise MusicTheoryError.invalid_input(
                    f"14-bit pitch bend {val} exceeds {MIDI_PITCH_BEND_MAX}"
                )
            lsb = val & 0x7F
            msb = (val >> 7) & 0x7F
            _append_checked(buf, (0xE0 | ch, lsb, msb))
        elif isinstance(ev, SlideCc74):
            ch = _validate_channel(ev.channel)
            val = _validate_data7("cc74", ev.value)
            _append_checked(buf, (0xB0 | ch, 74, val))
        elif isinstance(ev, ChannelPressure):
            ch = _validate_channel(ev.channel)
            val = _validate_data7("pressure", ev.value)
            _append_checked(buf, (0xD0 | ch, val))
        else:
            raise MusicTheoryError.invalid_input(
                "all entries must be MpeEvent instances"
            )

    return bytes(buf)
