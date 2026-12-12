"""MIDI 1.0 channel voice, SysEx, and Meta event types (DAW03)."""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum

from midi_core.error import (
    MAX_META_BYTES,
    MAX_SYSEX_BYTES,
    MAX_TEMPO_US_PER_QUARTER,
    MAX_VLQ_VALUE,
    MIN_TEMPO_US_PER_QUARTER,
    PITCH_BEND_MAX,
    MidiError,
    require_i8,
    require_u8,
    require_u16,
    require_u32,
)


def validate_channel(channel: int) -> int:
    """Validate that a MIDI channel index is in ``0..=15``."""
    ch = require_u8("channel", channel)
    if ch > 15:
        raise MidiError.invalid_parameter(
            "channel", f"MIDI channel {ch} out of range 0..=15"
        )
    return ch


def validate_data7(field: str, value: int) -> int:
    """Validate that a 7-bit MIDI data value is in ``0..=127``."""
    v = require_u8(field, value)
    if v > 127:
        raise MidiError.invalid_parameter(
            field, f"7-bit MIDI value {v} out of range 0..=127"
        )
    return v


def validate_pitch_bend_14(value: int) -> int:
    """Validate a 14-bit MIDI pitch-bend value (``0..=16383``)."""
    v = require_u16("pitch_bend", value)
    if v > PITCH_BEND_MAX:
        raise MidiError.invalid_parameter(
            "pitch_bend",
            f"14-bit pitch bend {v} out of range 0..={PITCH_BEND_MAX}",
        )
    return v


class ChannelMessage:
    """MIDI 1.0 Channel Voice messages (status ``0x80..=0xEF``)."""

    NoteOff: type[NoteOff]
    NoteOn: type[NoteOn]
    PolyAftertouch: type[PolyAftertouch]
    ControlChange: type[ControlChange]
    ProgramChange: type[ProgramChange]
    ChannelPressure: type[ChannelPressure]
    PitchBend: type[PitchBend]

    def validate(self) -> None:
        """Validate all fields of this ``ChannelMessage``."""
        if isinstance(self, NoteOff | NoteOn):
            validate_channel(self.channel)
            validate_data7("note", self.note)
            validate_data7("velocity", self.velocity)
        elif isinstance(self, PolyAftertouch):
            validate_channel(self.channel)
            validate_data7("note", self.note)
            validate_data7("pressure", self.pressure)
        elif isinstance(self, ControlChange):
            validate_channel(self.channel)
            validate_data7("controller", self.controller)
            validate_data7("value", self.value)
        elif isinstance(self, ProgramChange):
            validate_channel(self.channel)
            validate_data7("program", self.program)
        elif isinstance(self, ChannelPressure):
            validate_channel(self.channel)
            validate_data7("pressure", self.pressure)
        elif isinstance(self, PitchBend):
            validate_channel(self.channel)
            validate_pitch_bend_14(self.value)
        else:  # pragma: no cover - defensive branch
            raise MidiError.invalid_parameter(
                "channel_message", "unknown ChannelMessage variant"
            )

    def status_byte(self) -> int:
        """Return the MIDI status byte (``0x80..=0xEF``) after validation."""
        self.validate()
        if isinstance(self, NoteOff):
            return 0x80 | self.channel
        if isinstance(self, NoteOn):
            return 0x90 | self.channel
        if isinstance(self, PolyAftertouch):
            return 0xA0 | self.channel
        if isinstance(self, ControlChange):
            return 0xB0 | self.channel
        if isinstance(self, ProgramChange):
            return 0xC0 | self.channel
        if isinstance(self, ChannelPressure):
            return 0xD0 | self.channel
        if isinstance(self, PitchBend):
            return 0xE0 | self.channel
        raise MidiError.invalid_parameter(  # pragma: no cover
            "channel_message", "unknown ChannelMessage variant"
        )

    def channel_index(self) -> int:
        """Return the 0-based MIDI channel (``0..=15``)."""
        return int(self.channel)  # type: ignore[attr-defined]

    def encode_into(self, out: bytearray) -> None:
        """Encode this channel message (with explicit status byte) into ``out``."""
        if not isinstance(out, bytearray):
            raise MidiError.invalid_parameter(
                "out", "output buffer must be a bytearray"
            )
        status = self.status_byte()
        out.append(status)
        if isinstance(self, NoteOff | NoteOn):
            out.append(self.note)
            out.append(self.velocity)
        elif isinstance(self, PolyAftertouch):
            out.append(self.note)
            out.append(self.pressure)
        elif isinstance(self, ControlChange):
            out.append(self.controller)
            out.append(self.value)
        elif isinstance(self, ProgramChange):
            out.append(self.program)
        elif isinstance(self, ChannelPressure):
            out.append(self.pressure)
        elif isinstance(self, PitchBend):
            out.append(self.value & 0x7F)
            out.append((self.value >> 7) & 0x7F)

    @classmethod
    def decode_with_status(
        cls,
        status: int,
        data: memoryview,
        base_offset: int,
    ) -> tuple[ChannelMessage, int]:
        """Decode a channel voice message from a validated status byte and slice."""
        kind = status & 0xF0
        channel = status & 0x0F
        if kind in (0x80, 0x90, 0xA0, 0xB0, 0xE0):
            if len(data) < 2:
                raise MidiError.unexpected_eof("2-byte MIDI channel message")
            d0 = data[0]
            d1 = data[1]
            if d0 >= 0x80:
                raise MidiError.invalid_data_byte(d0, base_offset)
            if d1 >= 0x80:
                raise MidiError.invalid_data_byte(d1, base_offset + 1)
            if kind == 0x80:
                return (NoteOff(channel=channel, note=d0, velocity=d1), 2)
            if kind == 0x90:
                return (NoteOn(channel=channel, note=d0, velocity=d1), 2)
            if kind == 0xA0:
                return (PolyAftertouch(channel=channel, note=d0, pressure=d1), 2)
            if kind == 0xB0:
                return (ControlChange(channel=channel, controller=d0, value=d1), 2)
            return (PitchBend(channel=channel, value=d0 | (d1 << 7)), 2)

        if kind in (0xC0, 0xD0):
            if len(data) == 0:
                raise MidiError.unexpected_eof("1-byte MIDI channel message")
            d0 = data[0]
            if d0 >= 0x80:
                raise MidiError.invalid_data_byte(d0, base_offset)
            if kind == 0xC0:
                return (ProgramChange(channel=channel, program=d0), 1)
            return (ChannelPressure(channel=channel, pressure=d0), 1)

        raise MidiError.invalid_status_byte(status, base_offset)


@dataclass(frozen=True, slots=True)
class NoteOff(ChannelMessage):
    """Note Off (``0x8n note velocity``)."""

    channel: int
    note: int
    velocity: int


@dataclass(frozen=True, slots=True)
class NoteOn(ChannelMessage):
    """Note On (``0x9n note velocity``). Note: velocity ``0`` is preserved verbatim."""

    channel: int
    note: int
    velocity: int


@dataclass(frozen=True, slots=True)
class PolyAftertouch(ChannelMessage):
    """Polyphonic Key Pressure / Aftertouch (``0xAn note pressure``)."""

    channel: int
    note: int
    pressure: int


@dataclass(frozen=True, slots=True)
class ControlChange(ChannelMessage):
    """Control Change (``0xBn controller value``)."""

    channel: int
    controller: int
    value: int


@dataclass(frozen=True, slots=True)
class ProgramChange(ChannelMessage):
    """Program Change (``0xCn program``)."""

    channel: int
    program: int


@dataclass(frozen=True, slots=True)
class ChannelPressure(ChannelMessage):
    """Channel Pressure / Aftertouch (``0xDn pressure``)."""

    channel: int
    pressure: int


@dataclass(frozen=True, slots=True)
class PitchBend(ChannelMessage):
    """14-bit Pitch Bend (``0xEn lsb msb``), centered at ``8192``."""

    channel: int
    value: int


ChannelMessage.NoteOff = NoteOff
ChannelMessage.NoteOn = NoteOn
ChannelMessage.PolyAftertouch = PolyAftertouch
ChannelMessage.ControlChange = ControlChange
ChannelMessage.ProgramChange = ProgramChange
ChannelMessage.ChannelPressure = ChannelPressure
ChannelMessage.PitchBend = PitchBend


class SysExKind(Enum):
    """SMF SysEx event framing prefix (``0xF0`` normal or ``0xF7`` escaped)."""

    F0 = 0xF0
    F7 = 0xF7


class MetaEvent:
    """Structured view of common SMF Meta events (``0xFF <type> <len> <data...>``)."""

    EndOfTrack: type[EndOfTrack]
    SetTempo: type[SetTempo]
    TimeSignature: type[TimeSignature]
    KeySignature: type[KeySignature]
    TrackName: type[TrackName]
    Other: type[Other]

    def to_raw(self) -> tuple[int, bytes]:
        """Encode a structured ``MetaEvent`` into ``(meta_type, payload)``."""
        if isinstance(self, EndOfTrack):
            return (0x2F, b"")
        if isinstance(self, SetTempo):
            us = require_u32("microseconds_per_quarter", self.microseconds_per_quarter)
            if us < MIN_TEMPO_US_PER_QUARTER or us > MAX_TEMPO_US_PER_QUARTER:
                raise MidiError.invalid_parameter(
                    "microseconds_per_quarter",
                    f"tempo {us} out of 24-bit range "
                    f"{MIN_TEMPO_US_PER_QUARTER}..={MAX_TEMPO_US_PER_QUARTER}",
                )
            return (0x51, bytes(((us >> 16) & 0xFF, (us >> 8) & 0xFF, us & 0xFF)))
        if isinstance(self, TimeSignature):
            num = require_u8("numerator", self.numerator)
            den = require_u8("denominator_pow2", self.denominator_pow2)
            cpc = require_u8("clocks_per_click", self.clocks_per_click)
            tsq = require_u8(
                "thirty_seconds_per_quarter", self.thirty_seconds_per_quarter
            )
            return (0x58, bytes((num, den, cpc, tsq)))
        if isinstance(self, KeySignature):
            sf = require_i8("sharps_flats", self.sharps_flats)
            if sf < -7 or sf > 7:
                raise MidiError.invalid_parameter(
                    "sharps_flats",
                    f"key signature sharps_flats {sf} out of -7..=7",
                )
            if not isinstance(self.is_minor, bool):
                raise MidiError.invalid_parameter(
                    "is_minor", "key signature is_minor must be a bool"
                )
            return (0x59, bytes((sf & 0xFF, 1 if self.is_minor else 0)))
        if isinstance(self, TrackName):
            if not isinstance(self.data, bytes | bytearray):
                raise MidiError.invalid_parameter(
                    "data", "TrackName data must be bytes or bytearray"
                )
            raw = bytes(self.data)
            if len(raw) > MAX_META_BYTES:
                raise MidiError.limit_exceeded(
                    "MAX_META_BYTES", len(raw), MAX_META_BYTES
                )
            return (0x03, raw)
        if isinstance(self, Other):
            mt = require_u8("meta_type", self.meta_type)
            if mt >= 0x80:
                raise MidiError.invalid_parameter(
                    "meta_type", f"SMF meta_type 0x{mt:02X} must be < 0x80"
                )
            if not isinstance(self.data, bytes | bytearray):
                raise MidiError.invalid_parameter(
                    "data", "Meta event data must be bytes or bytearray"
                )
            raw = bytes(self.data)
            if len(raw) > MAX_META_BYTES:
                raise MidiError.limit_exceeded(
                    "MAX_META_BYTES", len(raw), MAX_META_BYTES
                )
            return (mt, raw)
        raise MidiError.invalid_parameter(  # pragma: no cover
            "meta_event", "unknown MetaEvent variant"
        )

    @classmethod
    def from_raw(
        cls, meta_type: int, data: bytes | bytearray | memoryview
    ) -> MetaEvent:
        """Decode a raw SMF Meta event ``(meta_type, data)`` into a ``MetaEvent``."""
        mt = require_u8("meta_type", meta_type)
        if mt >= 0x80:
            raise MidiError.invalid_parameter(
                "meta_type", f"SMF meta_type 0x{mt:02X} must be < 0x80"
            )
        if not isinstance(data, bytes | bytearray | memoryview):
            raise MidiError.invalid_parameter(
                "data", "Meta event data must be bytes-like"
            )
        raw = bytes(data)
        if len(raw) > MAX_META_BYTES:
            raise MidiError.limit_exceeded("MAX_META_BYTES", len(raw), MAX_META_BYTES)

        if mt == 0x2F:
            if len(raw) != 0:
                raise MidiError.invalid_parameter(
                    "end_of_track",
                    f"EndOfTrack meta event must be empty, got {len(raw)} bytes",
                )
            return EndOfTrack()
        if mt == 0x51:
            if len(raw) != 3:
                raise MidiError.invalid_parameter(
                    "set_tempo",
                    f"SetTempo meta event must be 3 bytes, got {len(raw)}",
                )
            us = (raw[0] << 16) | (raw[1] << 8) | raw[2]
            if us < MIN_TEMPO_US_PER_QUARTER:
                raise MidiError.invalid_parameter(
                    "microseconds_per_quarter", "SetTempo value cannot be zero"
                )
            return SetTempo(microseconds_per_quarter=us)
        if mt == 0x58:
            if len(raw) != 4:
                raise MidiError.invalid_parameter(
                    "time_signature",
                    f"TimeSignature meta event must be 4 bytes, got {len(raw)}",
                )
            return TimeSignature(
                numerator=raw[0],
                denominator_pow2=raw[1],
                clocks_per_click=raw[2],
                thirty_seconds_per_quarter=raw[3],
            )
        if mt == 0x59:
            if len(raw) != 2:
                raise MidiError.invalid_parameter(
                    "key_signature",
                    f"KeySignature meta event must be 2 bytes, got {len(raw)}",
                )
            sharps_flats = raw[0] - 256 if raw[0] >= 128 else raw[0]
            if sharps_flats < -7 or sharps_flats > 7:
                raise MidiError.invalid_parameter(
                    "sharps_flats",
                    f"key signature sharps_flats {sharps_flats} out of -7..=7",
                )
            if raw[1] > 1:
                raise MidiError.invalid_parameter(
                    "is_minor",
                    f"key signature mode byte {raw[1]} must be 0 or 1",
                )
            return KeySignature(sharps_flats=sharps_flats, is_minor=raw[1] != 0)
        if mt == 0x03:
            return TrackName(data=raw)
        return Other(meta_type=mt, data=raw)


@dataclass(frozen=True, slots=True)
class EndOfTrack(MetaEvent):
    """End of Track (``0x2F``, empty payload)."""


@dataclass(frozen=True, slots=True)
class SetTempo(MetaEvent):
    """Set Tempo (``0x51``, 3-byte big-endian microseconds per quarter note)."""

    microseconds_per_quarter: int


@dataclass(frozen=True, slots=True)
class TimeSignature(MetaEvent):
    """Time Signature (``0x58``, 4 bytes)."""

    numerator: int
    denominator_pow2: int
    clocks_per_click: int
    thirty_seconds_per_quarter: int


@dataclass(frozen=True, slots=True)
class KeySignature(MetaEvent):
    """Key Signature (``0x59``, 2 bytes)."""

    sharps_flats: int
    is_minor: bool


@dataclass(frozen=True, slots=True)
class TrackName(MetaEvent):
    """Track Name (``0x03``)."""

    data: bytes

    def __post_init__(self) -> None:
        if isinstance(self.data, bytearray | memoryview):
            object.__setattr__(self, "data", bytes(self.data))


@dataclass(frozen=True, slots=True)
class Other(MetaEvent):
    """Any other Meta event (``meta_type``, raw payload)."""

    meta_type: int
    data: bytes

    def __post_init__(self) -> None:
        if isinstance(self.data, bytearray | memoryview):
            object.__setattr__(self, "data", bytes(self.data))


MetaEvent.EndOfTrack = EndOfTrack
MetaEvent.SetTempo = SetTempo
MetaEvent.TimeSignature = TimeSignature
MetaEvent.KeySignature = KeySignature
MetaEvent.TrackName = TrackName
MetaEvent.Other = Other


class MidiEventKind:
    """Payload of a timed SMF event."""

    Channel: type[Channel]
    SysEx: type[SysEx]
    Meta: type[Meta]

    def validate(self) -> None:
        """Validate invariants of this event payload."""
        if isinstance(self, Channel):
            if not isinstance(self.message, ChannelMessage):
                raise MidiError.invalid_parameter(
                    "message", "Channel event requires a ChannelMessage"
                )
            self.message.validate()
        elif isinstance(self, SysEx):
            if not isinstance(self.kind, SysExKind):
                raise MidiError.invalid_parameter(
                    "kind", "SysEx event requires a SysExKind"
                )
            if not isinstance(self.data, bytes | bytearray):
                raise MidiError.invalid_parameter(
                    "data", "SysEx payload must be bytes or bytearray"
                )
            if len(self.data) > MAX_SYSEX_BYTES:
                raise MidiError.limit_exceeded(
                    "MAX_SYSEX_BYTES", len(self.data), MAX_SYSEX_BYTES
                )
        elif isinstance(self, Meta):
            mt = require_u8("meta_type", self.meta_type)
            if mt >= 0x80:
                raise MidiError.invalid_parameter(
                    "meta_type", f"SMF meta_type 0x{mt:02X} must be < 0x80"
                )
            if not isinstance(self.data, bytes | bytearray):
                raise MidiError.invalid_parameter(
                    "data", "Meta payload must be bytes or bytearray"
                )
            if len(self.data) > MAX_META_BYTES:
                raise MidiError.limit_exceeded(
                    "MAX_META_BYTES", len(self.data), MAX_META_BYTES
                )
            if mt == 0x2F and len(self.data) != 0:
                raise MidiError.invalid_parameter(
                    "end_of_track", "EndOfTrack meta payload must have length 0"
                )
        else:  # pragma: no cover
            raise MidiError.invalid_parameter(
                "event_kind", "unknown MidiEventKind variant"
            )

    def as_meta(self) -> MetaEvent | None:
        """Interpret this event as a structured ``MetaEvent`` if it is ``Meta``."""
        if isinstance(self, Meta):
            return MetaEvent.from_raw(self.meta_type, self.data)
        return None


@dataclass(frozen=True, slots=True)
class Channel(MidiEventKind):
    """Channel Voice message (``0x80..=0xEF``)."""

    message: ChannelMessage


@dataclass(frozen=True, slots=True)
class SysEx(MidiEventKind):
    """System Exclusive message (``0xF0`` or ``0xF7``)."""

    kind: SysExKind
    data: bytes

    def __post_init__(self) -> None:
        if isinstance(self.data, bytearray | memoryview):
            object.__setattr__(self, "data", bytes(self.data))


@dataclass(frozen=True, slots=True)
class Meta(MidiEventKind):
    """SMF Meta event (``0xFF``), payload capped at ``MAX_META_BYTES``."""

    meta_type: int
    data: bytes

    def __post_init__(self) -> None:
        if isinstance(self.data, bytearray | memoryview):
            object.__setattr__(self, "data", bytes(self.data))


MidiEventKind.Channel = Channel
MidiEventKind.SysEx = SysEx
MidiEventKind.Meta = Meta


@dataclass(frozen=True, slots=True)
class MidiEvent:
    """A single SMF track event with its 28-bit delta-time in ticks."""

    delta_ticks: int
    kind: MidiEventKind

    @classmethod
    def new(cls, delta_ticks: int, kind: MidiEventKind) -> MidiEvent:
        """Construct and validate a ``MidiEvent``."""
        ticks = require_u32("delta_ticks", delta_ticks)
        if ticks > MAX_VLQ_VALUE:
            raise MidiError.vlq_overflow(ticks)
        if not isinstance(kind, MidiEventKind):
            raise MidiError.invalid_parameter(
                "kind", "MidiEvent requires a MidiEventKind"
            )
        kind.validate()
        return cls(delta_ticks=ticks, kind=kind)
