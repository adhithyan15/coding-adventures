"""Headless piano-roll note representation and self-contained Standard MIDI
File (SMF Type 0/1/2) + MPE serializer/parser (``AUD09``).

All MIDI VLQ, channel voice, meta, SMF chunk, MPE zone/RPN, and tempo-map
codecs are implemented directly in pure Python without external dependencies,
enforcing strict bounds against **CWE-20**, **CWE-125**, **CWE-190**,
**CWE-400**, **CWE-674**, and **CWE-835**.
"""

from __future__ import annotations

import struct
from collections.abc import Sequence
from dataclasses import dataclass
from enum import IntEnum

from audio_midi_editing.budget import WorkBudget, resolve_work_budget
from audio_midi_editing.error import (
    DEFAULT_MPE_BEND_RANGE_SEMITONES,
    ELEMENT_BYTES_MIDI_EVENT,
    ELEMENT_BYTES_NOTE,
    ELEMENT_BYTES_TIMED_MSG,
    MAX_EVENTS,
    MAX_META_BYTES,
    MAX_MIDI_BYTES,
    MAX_MPE_BEND_RANGE_SEMITONES,
    MAX_PITCH_BEND_CENTS,
    MAX_PPQN,
    MAX_SYSEX_BYTES,
    MAX_TEMPO_US_PER_QUARTER,
    MAX_TICK,
    MAX_TRACKS,
    MAX_VLQ_BYTES,
    MAX_VLQ_VALUE,
    MIN_PPQN,
    MIN_TEMPO_US_PER_QUARTER,
    PITCH_BEND_CENTER,
    PITCH_BEND_MAX,
    MidiEditError,
    canonicalize_f64,
    rust_round,
    validate_bool_strict,
    validate_bpm,
    validate_bytes_input,
    validate_channel,
    validate_data7,
    validate_finite_range,
    validate_int_no_bool,
    validate_ppqn,
    validate_sequence_bounds,
    validate_tick,
)
from audio_midi_editing.warrant_ops import (
    validate_event_budget_nat,
    validate_midi_note_nat,
)

_MTHD_MAGIC: bytes = b"MThd"
_MTRK_MAGIC: bytes = b"MTrk"
_MTHD_HEADER_LEN: int = 6
_CHUNK_PREFIX_LEN: int = 8
_SMPTE_RATES: frozenset[int] = frozenset({-24, -25, -29, -30})


def _validate_pitch_bend_14(value: object) -> int:
    v = validate_int_no_bool("pitch_bend", value)
    if v < 0 or v > PITCH_BEND_MAX:
        raise MidiEditError.invalid_parameter(
            "pitch_bend",
            f"14-bit pitch bend {v} out of 0..={PITCH_BEND_MAX}",
        )
    return v


def _validate_bend_range(semitones: object, *, allow_zero: bool = True) -> int:
    br = validate_int_no_bool("bend_range_semitones", semitones)
    lo = 0 if allow_zero else 1
    if br < lo or br > MAX_MPE_BEND_RANGE_SEMITONES:
        raise MidiEditError.invalid_parameter(
            "bend_range_semitones",
            (
                f"bend_range_semitones {br} out of "
                f"{lo}..={MAX_MPE_BEND_RANGE_SEMITONES}"
            ),
        )
    return br


def encode_vlq(value: int) -> bytes:
    """Encode a 28-bit unsigned integer into canonical 1..=4 byte MIDI VLQ."""
    v = validate_int_no_bool("vlq_value", value)
    if v < 0 or v > MAX_VLQ_VALUE:
        raise MidiEditError.invalid_parameter(
            "vlq_value", f"VLQ value {v} out of 0..={MAX_VLQ_VALUE}"
        )
    if v < 0x80:
        return bytes((v,))
    if v < 0x4000:
        return bytes((((v >> 7) & 0x7F) | 0x80, v & 0x7F))
    if v < 0x20_0000:
        return bytes(
            (
                ((v >> 14) & 0x7F) | 0x80,
                ((v >> 7) & 0x7F) | 0x80,
                v & 0x7F,
            )
        )
    return bytes(
        (
            ((v >> 21) & 0x7F) | 0x80,
            ((v >> 14) & 0x7F) | 0x80,
            ((v >> 7) & 0x7F) | 0x80,
            v & 0x7F,
        )
    )


def decode_vlq(
    data: bytes | bytearray | memoryview, offset: int = 0
) -> tuple[int, int]:
    """Decode a strict 1..=4 byte MIDI VLQ starting at ``offset``."""
    mv = validate_bytes_input(data, "vlq", MAX_MIDI_BYTES)
    off = validate_int_no_bool("offset", offset)
    if off < 0:
        raise MidiEditError.invalid_parameter("offset", "offset must be >= 0")
    end = min(len(mv), off + MAX_VLQ_BYTES)
    value = 0
    for idx in range(off, end):
        b = mv[idx]
        value = (value << 7) | (b & 0x7F)
        if (b & 0x80) == 0:
            return value, (idx - off + 1)
        if (idx - off + 1) == MAX_VLQ_BYTES:
            raise MidiEditError.invalid_parameter(
                "vlq", f"VLQ exceeded maximum of {MAX_VLQ_BYTES} bytes"
            )
    raise MidiEditError.out_of_bounds("unexpected end of MIDI input while reading VLQ")


def bpm_to_us_per_quarter(bpm: float) -> int:
    """Convert finite positive BPM to 24-bit microseconds per quarter note."""
    b = validate_bpm(bpm)
    us = rust_round(60_000_000.0 / b)
    if us < MIN_TEMPO_US_PER_QUARTER or us > MAX_TEMPO_US_PER_QUARTER:
        raise MidiEditError.invalid_parameter(
            "bpm",
            f"BPM {b} yields out-of-range MIDI tempo {us} us/quarter",
        )
    return us


def mpe_pitch_bend_cents_x1000(
    bend_14: int, bend_range_semitones: int
) -> int:
    """Exact integer conversion from 14-bit pitch bend to millicents (1/1000 cent)."""
    b14 = _validate_pitch_bend_14(bend_14)
    br = _validate_bend_range(bend_range_semitones, allow_zero=True)
    centered = b14 - PITCH_BEND_CENTER
    scaled = centered * br * 100_000
    # Match Rust signed integer division (truncation toward zero).
    if scaled >= 0:
        return scaled // PITCH_BEND_CENTER
    return -((-scaled) // PITCH_BEND_CENTER)


def mpe_pitch_bend_semitones(
    bend_14: int, bend_range_semitones: int
) -> float:
    """Convert 14-bit pitch bend and semitone range into finite semitone offset."""
    millicents = mpe_pitch_bend_cents_x1000(bend_14, bend_range_semitones)
    return canonicalize_f64("semitones", millicents / 100_000.0)


def semitones_to_pitch_bend_14(
    semitones_offset: float, bend_range_semitones: int
) -> int:
    """Quantize finite semitone offset into clamped 14-bit pitch bend ``0..=16383``."""
    off = canonicalize_f64("semitones_offset", semitones_offset)
    br = _validate_bend_range(bend_range_semitones, allow_zero=False)
    norm = max(-1.0, min(1.0, off / float(br)))
    raw = rust_round(float(PITCH_BEND_CENTER) + norm * float(PITCH_BEND_CENTER))
    if raw <= 0:
        return 0
    if raw >= PITCH_BEND_MAX:
        return PITCH_BEND_MAX
    return raw


class SmfFormat(IntEnum):
    """Standard MIDI File format type (0, 1, or 2)."""

    SINGLE_TRACK = 0
    MULTI_TRACK_SYNC = 1
    MULTI_TRACK_ASYNC = 2

    SingleTrack = 0
    MultiTrackSync = 1
    MultiTrackAsync = 2


@dataclass(frozen=True, slots=True)
class TimeDivision:
    """SMF header timing division (PPQN or SMPTE)."""

    kind: str
    ppqn: int = 480
    fps: int = -24
    ticks_per_frame: int = 1

    def __post_init__(self) -> None:
        if self.kind == "ppqn":
            p = validate_ppqn(self.ppqn)
            object.__setattr__(self, "ppqn", p)
        elif self.kind == "smpte":
            fps = validate_int_no_bool("fps", self.fps)
            if fps not in _SMPTE_RATES:
                raise MidiEditError.invalid_parameter(
                    "fps",
                    f"invalid SMPTE frame rate {fps} (expected -24, -25, -29, -30)",
                )
            tpf = validate_int_no_bool("ticks_per_frame", self.ticks_per_frame)
            if tpf < 1 or tpf > 255:
                raise MidiEditError.invalid_parameter(
                    "ticks_per_frame", "SMPTE ticks_per_frame must be in 1..=255"
                )
        else:
            raise MidiEditError.invalid_parameter(
                "kind", f"unsupported TimeDivision kind {self.kind!r}"
            )

    @classmethod
    def ticks_per_quarter(cls, ppqn: int) -> TimeDivision:
        """Construct a metrical PPQN time division."""
        return cls(kind="ppqn", ppqn=ppqn)

    @classmethod
    def smpte(cls, fps: int, ticks_per_frame: int) -> TimeDivision:
        """Construct an SMPTE timecode division."""
        return cls(kind="smpte", fps=fps, ticks_per_frame=ticks_per_frame)

    def to_u16(self) -> int:
        """Encode as 16-bit SMF header division word."""
        if self.kind == "ppqn":
            return self.ppqn
        hi = self.fps & 0xFF
        return (hi << 8) | self.ticks_per_frame

    @classmethod
    def from_u16(cls, raw: int) -> TimeDivision:
        """Decode 16-bit SMF header division word."""
        r = validate_int_no_bool("division", raw)
        if r < 0 or r > 0xFFFF:
            raise MidiEditError.invalid_parameter(
                "division", "division word out of 0..=65535"
            )
        if (r & 0x8000) == 0:
            ppqn = r & 0x7FFF
            if ppqn < MIN_PPQN or ppqn > MAX_PPQN:
                raise MidiEditError.invalid_parameter(
                    "division",
                    f"SMF PPQN division must be in {MIN_PPQN}..={MAX_PPQN}, got {ppqn}",
                )
            return cls.ticks_per_quarter(ppqn)
        fps_byte = (r >> 8) & 0xFF
        fps_signed = fps_byte - 256 if fps_byte >= 128 else fps_byte
        return cls.smpte(fps_signed, r & 0xFF)


@dataclass(frozen=True, slots=True)
class ChannelMessage:
    """MIDI 1.0 Channel Voice message (status ``0x80..=0xEF``)."""

    kind: str
    channel: int
    data1: int = 0
    data2: int = 0

    def __post_init__(self) -> None:
        ch = validate_channel(self.channel)
        object.__setattr__(self, "channel", ch)
        if self.kind in ("NoteOff", "NoteOn", "PolyAftertouch", "ControlChange"):
            d1 = validate_data7("data1", self.data1)
            d2 = validate_data7("data2", self.data2)
            object.__setattr__(self, "data1", d1)
            object.__setattr__(self, "data2", d2)
        elif self.kind in ("ProgramChange", "ChannelPressure"):
            d1 = validate_data7("data1", self.data1)
            d2 = validate_int_no_bool("data2", self.data2)
            object.__setattr__(self, "data1", d1)
            object.__setattr__(self, "data2", d2)
        elif self.kind == "PitchBend":
            val = _validate_pitch_bend_14(self.data1)
            d2 = validate_int_no_bool("data2", self.data2)
            object.__setattr__(self, "data1", val)
            object.__setattr__(self, "data2", d2)
        else:
            raise MidiEditError.invalid_parameter(
                "kind", f"unsupported ChannelMessage kind {self.kind!r}"
            )

    @classmethod
    def note_off(cls, channel: int, note: int, velocity: int) -> ChannelMessage:
        return cls("NoteOff", channel, note, velocity)

    @classmethod
    def note_on(cls, channel: int, note: int, velocity: int) -> ChannelMessage:
        return cls("NoteOn", channel, note, velocity)

    @classmethod
    def control_change(
        cls, channel: int, controller: int, value: int
    ) -> ChannelMessage:
        return cls("ControlChange", channel, controller, value)

    @classmethod
    def channel_pressure(cls, channel: int, pressure: int) -> ChannelMessage:
        return cls("ChannelPressure", channel, pressure, 0)

    @classmethod
    def pitch_bend(cls, channel: int, value: int) -> ChannelMessage:
        return cls("PitchBend", channel, value, 0)

    @property
    def note(self) -> int:
        return self.data1

    @property
    def velocity(self) -> int:
        return self.data2

    @property
    def controller(self) -> int:
        return self.data1

    @property
    def value(self) -> int:
        return self.data1 if self.kind == "PitchBend" else self.data2

    @property
    def pressure(self) -> int:
        return self.data1 if self.kind == "ChannelPressure" else self.data2

    def status_byte(self) -> int:
        base = {
            "NoteOff": 0x80,
            "NoteOn": 0x90,
            "PolyAftertouch": 0xA0,
            "ControlChange": 0xB0,
            "ProgramChange": 0xC0,
            "ChannelPressure": 0xD0,
            "PitchBend": 0xE0,
        }[self.kind]
        return base | self.channel

    def encode_bytes(self) -> bytes:
        status = self.status_byte()
        if self.kind in ("ProgramChange", "ChannelPressure"):
            return bytes((status, self.data1))
        if self.kind == "PitchBend":
            return bytes((status, self.data1 & 0x7F, (self.data1 >> 7) & 0x7F))
        return bytes((status, self.data1, self.data2))

    @classmethod
    def decode_with_status(
        cls, status: int, data: bytes | bytearray | memoryview, offset: int
    ) -> tuple[ChannelMessage, int]:
        kind = status & 0xF0
        channel = status & 0x0F
        if kind in (0x80, 0x90, 0xA0, 0xB0, 0xE0):
            if offset + 2 > len(data):
                raise MidiEditError.out_of_bounds(
                    "unexpected end of MIDI input in 2-byte channel message"
                )
            d0 = data[offset]
            d1 = data[offset + 1]
            if d0 >= 0x80 or d1 >= 0x80:
                raise MidiEditError.invalid_parameter(
                    "midi_data", f"expected 7-bit data byte at offset {offset}"
                )
            if kind == 0x80:
                return cls("NoteOff", channel, d0, d1), 2
            if kind == 0x90:
                return cls("NoteOn", channel, d0, d1), 2
            if kind == 0xA0:
                return cls("PolyAftertouch", channel, d0, d1), 2
            if kind == 0xB0:
                return cls("ControlChange", channel, d0, d1), 2
            return cls("PitchBend", channel, d0 | (d1 << 7), 0), 2
        if kind in (0xC0, 0xD0):
            if offset + 1 > len(data):
                raise MidiEditError.out_of_bounds(
                    "unexpected end of MIDI input in 1-byte channel message"
                )
            d0 = data[offset]
            if d0 >= 0x80:
                raise MidiEditError.invalid_parameter(
                    "midi_data", f"expected 7-bit data byte at offset {offset}"
                )
            if kind == 0xC0:
                return cls("ProgramChange", channel, d0, 0), 1
            return cls("ChannelPressure", channel, d0, 0), 1
        raise MidiEditError.invalid_parameter(
            "status", f"invalid MIDI status byte 0x{status:02x}"
        )


@dataclass(frozen=True, slots=True)
class MidiEvent:
    """Single SMF track event with 28-bit delta-time in ticks."""

    delta_ticks: int
    kind: str
    channel_msg: ChannelMessage | None = None
    sysex_prefix: int = 0xF0
    meta_type: int = 0
    data: bytes = b""

    def __post_init__(self) -> None:
        dt = validate_int_no_bool("delta_ticks", self.delta_ticks)
        if dt < 0 or dt > MAX_VLQ_VALUE:
            raise MidiEditError.invalid_parameter(
                "delta_ticks", f"delta_ticks {dt} out of 0..={MAX_VLQ_VALUE}"
            )
        object.__setattr__(self, "delta_ticks", dt)
        if not isinstance(self.data, (bytes, bytearray)):
            raise MidiEditError.invalid_parameter(
                "data", f"data must be bytes, got {type(self.data).__name__}"
            )
        raw = bytes(self.data)
        object.__setattr__(self, "data", raw)
        if self.kind == "channel":
            if not isinstance(self.channel_msg, ChannelMessage):
                raise MidiEditError.invalid_parameter(
                    "channel_msg", "channel event requires ChannelMessage"
                )
        elif self.kind == "sysex":
            sp = validate_int_no_bool("sysex_prefix", self.sysex_prefix)
            if sp not in (0xF0, 0xF7):
                raise MidiEditError.invalid_parameter(
                    "sysex_prefix", "sysex_prefix must be 0xF0 or 0xF7"
                )
            if len(raw) > MAX_SYSEX_BYTES:
                raise MidiEditError.limit_exceeded(
                    "MAX_SYSEX_BYTES", len(raw), MAX_SYSEX_BYTES
                )
        elif self.kind == "meta":
            mt = validate_int_no_bool("meta_type", self.meta_type)
            if mt < 0 or mt >= 0x80:
                raise MidiEditError.invalid_parameter(
                    "meta_type", f"meta_type 0x{mt:02x} must be in 0..=127"
                )
            if len(raw) > MAX_META_BYTES:
                raise MidiEditError.limit_exceeded(
                    "MAX_META_BYTES", len(raw), MAX_META_BYTES
                )
            if mt == 0x2F and len(raw) != 0:
                raise MidiEditError.invalid_parameter(
                    "end_of_track", "EndOfTrack meta event must be empty"
                )
            object.__setattr__(self, "meta_type", mt)
        else:
            raise MidiEditError.invalid_parameter(
                "kind", f"unsupported MidiEvent kind {self.kind!r}"
            )

    @classmethod
    def channel(cls, delta_ticks: int, msg: ChannelMessage) -> MidiEvent:
        return cls(delta_ticks=delta_ticks, kind="channel", channel_msg=msg)

    @classmethod
    def set_tempo(cls, delta_ticks: int, us_per_quarter: int) -> MidiEvent:
        us = validate_int_no_bool("microseconds_per_quarter", us_per_quarter)
        if us < MIN_TEMPO_US_PER_QUARTER or us > MAX_TEMPO_US_PER_QUARTER:
            raise MidiEditError.invalid_parameter(
                "microseconds_per_quarter",
                f"tempo {us} out of 1..={MAX_TEMPO_US_PER_QUARTER}",
            )
        payload = bytes(((us >> 16) & 0xFF, (us >> 8) & 0xFF, us & 0xFF))
        return cls(delta_ticks=delta_ticks, kind="meta", meta_type=0x51, data=payload)

    @classmethod
    def end_of_track(cls, delta_ticks: int = 0) -> MidiEvent:
        return cls(delta_ticks=delta_ticks, kind="meta", meta_type=0x2F, data=b"")


@dataclass(frozen=True, slots=True)
class MidiTrack:
    """Single SMF ``MTrk`` track containing validated timed events."""

    events: Sequence[MidiEvent]

    def __post_init__(self) -> None:
        seq = validate_sequence_bounds(self.events, "MAX_EVENTS", MAX_EVENTS)
        validated: list[MidiEvent] = []
        for idx, ev in enumerate(seq):
            if not isinstance(ev, MidiEvent):
                raise MidiEditError.invalid_parameter(
                    f"events[{idx}]",
                    f"expected MidiEvent, got {type(ev).__name__}",
                )
            validated.append(ev)
        object.__setattr__(self, "events", tuple(validated))


@dataclass(frozen=True, slots=True)
class MidiFile:
    """Parsed or constructed Standard MIDI File (Type 0, 1, or 2)."""

    format: SmfFormat
    division: TimeDivision
    tracks: Sequence[MidiTrack]

    def __post_init__(self) -> None:
        if isinstance(self.format, bool) or not isinstance(
            self.format, (SmfFormat, int)
        ):
            raise MidiEditError.invalid_parameter(
                "format", f"invalid SmfFormat {self.format!r}"
            )
        try:
            fmt = SmfFormat(int(self.format))
        except ValueError as exc:
            raise MidiEditError.invalid_parameter(
                "format", f"invalid SmfFormat {self.format!r}"
            ) from exc
        object.__setattr__(self, "format", fmt)
        if not isinstance(self.division, TimeDivision):
            raise MidiEditError.invalid_parameter(
                "division",
                f"expected TimeDivision, got {type(self.division).__name__}",
            )
        seq = validate_sequence_bounds(self.tracks, "MAX_TRACKS", MAX_TRACKS)
        if len(seq) == 0:
            raise MidiEditError.invalid_parameter(
                "tracks", "SMF must contain at least 1 track"
            )
        if fmt == SmfFormat.SINGLE_TRACK and len(seq) != 1:
            raise MidiEditError.invalid_parameter(
                "tracks",
                f"SMF Format 0 requires exactly 1 track, got {len(seq)}",
            )
        validated_tracks: list[MidiTrack] = []
        total_events = 0
        for t_idx, trk in enumerate(seq):
            if not isinstance(trk, MidiTrack):
                raise MidiEditError.invalid_parameter(
                    f"tracks[{t_idx}]",
                    f"expected MidiTrack, got {type(trk).__name__}",
                )
            if len(trk.events) == 0:
                raise MidiEditError.invalid_parameter(
                    f"tracks[{t_idx}]", "track has no events (missing EndOfTrack)"
                )
            total_events += len(trk.events)
            if total_events > MAX_EVENTS:
                raise MidiEditError.limit_exceeded(
                    "MAX_EVENTS", total_events, MAX_EVENTS
                )
            for e_idx, ev in enumerate(trk.events):
                is_eot = (
                    ev.kind == "meta" and ev.meta_type == 0x2F and len(ev.data) == 0
                )
                is_last = e_idx + 1 == len(trk.events)
                if is_eot and not is_last:
                    raise MidiEditError.invalid_parameter(
                        f"tracks[{t_idx}]",
                        "EndOfTrack (FF 2F 00) appeared before end of track",
                    )
                if is_last and not is_eot:
                    raise MidiEditError.invalid_parameter(
                        f"tracks[{t_idx}]",
                        "track missing terminating EndOfTrack (FF 2F 00)",
                    )
            validated_tracks.append(trk)
        object.__setattr__(self, "tracks", tuple(validated_tracks))


def encode_smf(midi_file: MidiFile) -> bytes:
    """Encode a validated ``MidiFile`` into canonical Standard MIDI File bytes."""
    if not isinstance(midi_file, MidiFile):
        raise MidiEditError.invalid_parameter(
            "midi_file", f"expected MidiFile, got {type(midi_file).__name__}"
        )
    parts: list[bytes] = [
        _MTHD_MAGIC,
        struct.pack(
            ">IHHH",
            _MTHD_HEADER_LEN,
            int(midi_file.format),
            len(midi_file.tracks),
            midi_file.division.to_u16(),
        ),
    ]
    total_bytes = 14
    for trk in midi_file.tracks:
        track_buf = bytearray()
        for ev in trk.events:
            track_buf.extend(encode_vlq(ev.delta_ticks))
            if ev.kind == "channel":
                assert ev.channel_msg is not None
                track_buf.extend(ev.channel_msg.encode_bytes())
            elif ev.kind == "sysex":
                track_buf.append(ev.sysex_prefix)
                track_buf.extend(encode_vlq(len(ev.data)))
                track_buf.extend(ev.data)
            else:
                track_buf.append(0xFF)
                track_buf.append(ev.meta_type)
                track_buf.extend(encode_vlq(len(ev.data)))
                track_buf.extend(ev.data)
            projected = total_bytes + _CHUNK_PREFIX_LEN + len(track_buf)
            if projected > MAX_MIDI_BYTES:
                raise MidiEditError.limit_exceeded(
                    "MAX_MIDI_BYTES", projected, MAX_MIDI_BYTES
                )
        parts.append(_MTRK_MAGIC)
        parts.append(struct.pack(">I", len(track_buf)))
        parts.append(bytes(track_buf))
        total_bytes += _CHUNK_PREFIX_LEN + len(track_buf)
    return b"".join(parts)


def parse_smf(data: bytes | bytearray | memoryview) -> MidiFile:
    """Parse a Standard MIDI File byte buffer into a validated ``MidiFile``."""
    mv = validate_bytes_input(data, "smf", MAX_MIDI_BYTES)
    if len(mv) < _CHUNK_PREFIX_LEN + _MTHD_HEADER_LEN:
        raise MidiEditError.out_of_bounds("truncated MThd header")
    if bytes(mv[0:4]) != _MTHD_MAGIC:
        raise MidiEditError.invalid_parameter("smf", "missing 'MThd' magic bytes")
    header_len, fmt_raw, track_count, div_raw = struct.unpack_from(">IHHH", mv, 4)
    if header_len != _MTHD_HEADER_LEN:
        raise MidiEditError.invalid_parameter(
            "smf", f"MThd chunk length must be 6, got {header_len}"
        )
    if fmt_raw not in (0, 1, 2):
        raise MidiEditError.invalid_parameter(
            "smf", f"unsupported SMF format {fmt_raw}"
        )
    fmt = SmfFormat(fmt_raw)
    if track_count == 0:
        raise MidiEditError.invalid_parameter("smf", "SMF header declares 0 tracks")
    if track_count > MAX_TRACKS:
        raise MidiEditError.limit_exceeded("MAX_TRACKS", track_count, MAX_TRACKS)
    if fmt == SmfFormat.SINGLE_TRACK and track_count != 1:
        raise MidiEditError.invalid_parameter(
            "smf", f"SMF Format 0 must declare 1 track, got {track_count}"
        )
    division = TimeDivision.from_u16(div_raw)

    pos = 14
    total_events = 0
    tracks: list[MidiTrack] = []

    for track_idx in range(track_count):
        if len(mv) - pos < _CHUNK_PREFIX_LEN:
            raise MidiEditError.out_of_bounds("truncated MTrk chunk header")
        if bytes(mv[pos : pos + 4]) != _MTRK_MAGIC:
            raise MidiEditError.invalid_parameter(
                f"track[{track_idx}]", f"expected 'MTrk' magic at offset {pos}"
            )
        declared_len = struct.unpack_from(">I", mv, pos + 4)[0]
        pos += _CHUNK_PREFIX_LEN
        if declared_len > len(mv) - pos:
            raise MidiEditError.out_of_bounds(
                f"MTrk {track_idx} declared length {declared_len} exceeds input"
            )
        track_slice = mv[pos : pos + declared_len]
        pos += declared_len

        cursor = 0
        running_status: int | None = None
        saw_eot = False
        events: list[MidiEvent] = []
        while cursor < len(track_slice):
            if saw_eot:
                raise MidiEditError.invalid_parameter(
                    f"track[{track_idx}]",
                    "trailing bytes after EndOfTrack (FF 2F 00)",
                )
            if total_events >= MAX_EVENTS:
                raise MidiEditError.limit_exceeded(
                    "MAX_EVENTS", total_events + 1, MAX_EVENTS
                )
            delta_ticks, vlq_len = decode_vlq(track_slice, cursor)
            cursor += vlq_len
            if cursor >= len(track_slice):
                raise MidiEditError.out_of_bounds("missing MIDI event status byte")
            first = track_slice[cursor]
            if first < 0x80:
                if running_status is None:
                    raise MidiEditError.invalid_parameter(
                        f"track[{track_idx}]",
                        f"data byte at offset {cursor} without running status",
                    )
                msg, used = ChannelMessage.decode_with_status(
                    running_status, track_slice, cursor
                )
                cursor += used
                ev = MidiEvent.channel(delta_ticks, msg)
            else:
                cursor += 1
                if 0x80 <= first <= 0xEF:
                    running_status = first
                    msg, used = ChannelMessage.decode_with_status(
                        first, track_slice, cursor
                    )
                    cursor += used
                    ev = MidiEvent.channel(delta_ticks, msg)
                elif first in (0xF0, 0xF7):
                    running_status = None
                    sx_len, len_vlq = decode_vlq(track_slice, cursor)
                    cursor += len_vlq
                    if sx_len > MAX_SYSEX_BYTES:
                        raise MidiEditError.limit_exceeded(
                            "MAX_SYSEX_BYTES", sx_len, MAX_SYSEX_BYTES
                        )
                    if sx_len > len(track_slice) - cursor:
                        raise MidiEditError.out_of_bounds("truncated SysEx payload")
                    payload = bytes(track_slice[cursor : cursor + sx_len])
                    cursor += sx_len
                    ev = MidiEvent(
                        delta_ticks=delta_ticks,
                        kind="sysex",
                        sysex_prefix=first,
                        data=payload,
                    )
                elif first == 0xFF:
                    running_status = None
                    if cursor >= len(track_slice):
                        raise MidiEditError.out_of_bounds("truncated Meta event type")
                    meta_type = track_slice[cursor]
                    if meta_type >= 0x80:
                        raise MidiEditError.invalid_parameter(
                            "meta_type", f"meta_type 0x{meta_type:02x} >= 0x80"
                        )
                    cursor += 1
                    m_len, len_vlq = decode_vlq(track_slice, cursor)
                    cursor += len_vlq
                    if m_len > MAX_META_BYTES:
                        raise MidiEditError.limit_exceeded(
                            "MAX_META_BYTES", m_len, MAX_META_BYTES
                        )
                    if m_len > len(track_slice) - cursor:
                        raise MidiEditError.out_of_bounds("truncated Meta payload")
                    if meta_type == 0x2F:
                        if m_len != 0:
                            raise MidiEditError.invalid_parameter(
                                "end_of_track",
                                f"EndOfTrack must have length 0, got {m_len}",
                            )
                        saw_eot = True
                    payload = bytes(track_slice[cursor : cursor + m_len])
                    cursor += m_len
                    ev = MidiEvent(
                        delta_ticks=delta_ticks,
                        kind="meta",
                        meta_type=meta_type,
                        data=payload,
                    )
                else:
                    raise MidiEditError.invalid_parameter(
                        "status", f"invalid SMF status byte 0x{first:02x}"
                    )
            total_events += 1
            events.append(ev)

        if not saw_eot:
            raise MidiEditError.invalid_parameter(
                f"track[{track_idx}]", "MTrk ended without EndOfTrack (FF 2F 00)"
            )
        tracks.append(MidiTrack(events))

    if pos != len(mv):
        raise MidiEditError.invalid_parameter(
            "smf", f"unexpected {len(mv) - pos} trailing bytes after final MTrk"
        )
    return MidiFile(format=fmt, division=division, tracks=tracks)


class MpeZoneKind(IntEnum):
    """MPE zone side (Lower master ch 0; Upper master ch 15)."""

    LOWER = 0
    UPPER = 1

    Lower = 0
    Upper = 1


@dataclass(frozen=True, slots=True)
class MpeZoneConfig:
    """Configuration for one MPE zone (Lower or Upper)."""

    kind: MpeZoneKind
    member_channels: int
    member_pitch_bend_range_semitones: int = DEFAULT_MPE_BEND_RANGE_SEMITONES
    master_pitch_bend_range_semitones: int = 2

    def __post_init__(self) -> None:
        if isinstance(self.kind, bool) or not isinstance(
            self.kind, (MpeZoneKind, int)
        ):
            raise MidiEditError.invalid_parameter(
                "kind", f"invalid MpeZoneKind {self.kind!r}"
            )
        try:
            kind_val = MpeZoneKind(int(self.kind))
        except ValueError as exc:
            raise MidiEditError.invalid_parameter(
                "kind", f"invalid MpeZoneKind {self.kind!r}"
            ) from exc
        object.__setattr__(self, "kind", kind_val)
        mc = validate_int_no_bool("member_channels", self.member_channels)
        if mc < 0 or mc > 15:
            raise MidiEditError.invalid_parameter(
                "member_channels", f"member_channels {mc} out of 0..=15"
            )
        object.__setattr__(self, "member_channels", mc)
        mbr = _validate_bend_range(
            self.member_pitch_bend_range_semitones, allow_zero=True
        )
        mstr = _validate_bend_range(
            self.master_pitch_bend_range_semitones, allow_zero=True
        )
        object.__setattr__(self, "member_pitch_bend_range_semitones", mbr)
        object.__setattr__(self, "master_pitch_bend_range_semitones", mstr)

    def master_channel(self) -> int:
        return 0 if self.kind == MpeZoneKind.LOWER else 15

    def contains_member(self, channel: int) -> bool:
        ch = validate_int_no_bool("channel", channel)
        if self.member_channels == 0 or ch < 0 or ch > 15:
            return False
        if self.kind == MpeZoneKind.LOWER:
            return 1 <= ch <= self.member_channels
        low = 15 - self.member_channels
        return low <= ch <= 14


@dataclass(frozen=True, slots=True)
class MpeConfiguration:
    """Dual-zone MPE configuration ensuring Lower and Upper zones never overlap."""

    lower: MpeZoneConfig | None = None
    upper: MpeZoneConfig | None = None

    def __post_init__(self) -> None:
        l_count = 0
        u_count = 0
        if self.lower is not None:
            if not isinstance(self.lower, MpeZoneConfig):
                raise MidiEditError.invalid_parameter("lower", "expected MpeZoneConfig")
            if self.lower.kind != MpeZoneKind.LOWER:
                raise MidiEditError.invalid_parameter(
                    "lower", "lower zone must have MpeZoneKind.LOWER"
                )
            l_count = self.lower.member_channels
            if l_count == 0:
                object.__setattr__(self, "lower", None)
        if self.upper is not None:
            if not isinstance(self.upper, MpeZoneConfig):
                raise MidiEditError.invalid_parameter("upper", "expected MpeZoneConfig")
            if self.upper.kind != MpeZoneKind.UPPER:
                raise MidiEditError.invalid_parameter(
                    "upper", "upper zone must have MpeZoneKind.UPPER"
                )
            u_count = self.upper.member_channels
            if u_count == 0:
                object.__setattr__(self, "upper", None)
        if l_count > 0 and u_count > 0 and l_count + u_count > 14:
            raise MidiEditError.invalid_parameter(
                "mpe_zones",
                f"overlapping MPE zones: lower ({l_count}) + upper ({u_count}) > 14",
            )

    @classmethod
    def default_lower_15(cls) -> MpeConfiguration:
        return cls(
            lower=MpeZoneConfig(
                kind=MpeZoneKind.LOWER,
                member_channels=15,
                member_pitch_bend_range_semitones=DEFAULT_MPE_BEND_RANGE_SEMITONES,
                master_pitch_bend_range_semitones=2,
            ),
            upper=None,
        )

    def bend_range_for_channel(self, channel: int) -> int:
        ch = validate_channel(channel)
        if self.lower is not None:
            if ch == 0:
                return self.lower.master_pitch_bend_range_semitones
            if self.lower.contains_member(ch):
                return self.lower.member_pitch_bend_range_semitones
        if self.upper is not None:
            if ch == 15:
                return self.upper.master_pitch_bend_range_semitones
            if self.upper.contains_member(ch):
                return self.upper.member_pitch_bend_range_semitones
        return 2

    @staticmethod
    def encode_mcm_messages(zone: MpeZoneConfig) -> list[ChannelMessage]:
        if not isinstance(zone, MpeZoneConfig):
            raise MidiEditError.invalid_parameter("zone", "expected MpeZoneConfig")
        ch = zone.master_channel()
        return [
            ChannelMessage.control_change(ch, 101, 0),
            ChannelMessage.control_change(ch, 100, 6),
            ChannelMessage.control_change(ch, 6, zone.member_channels),
        ]


@dataclass(slots=True)
class MpeMemberState:
    """Per-channel expressive state tracked by ``MpeProcessor``."""

    channel: int
    active: bool = False
    note: int = 0
    velocity: int = 0
    pitch_bend_14: int = PITCH_BEND_CENTER
    slide_cc74: int = 64
    pressure: int = 0

    def __post_init__(self) -> None:
        self.channel = validate_channel(self.channel)
        self.active = validate_bool_strict("active", self.active)
        self.note = validate_data7("note", self.note)
        self.velocity = validate_data7("velocity", self.velocity)
        self.pitch_bend_14 = _validate_pitch_bend_14(self.pitch_bend_14)
        self.slide_cc74 = validate_data7("slide_cc74", self.slide_cc74)
        self.pressure = validate_data7("pressure", self.pressure)


class MpeProcessor:
    """Stateful MIDI 1.0 + MPE expression processor tracking zone configuration,
    per-channel RPN state, and per-note pitch bend, CC74 slide, and pressure.
    """

    def __init__(self, config: MpeConfiguration | None = None) -> None:
        cfg = MpeConfiguration.default_lower_15() if config is None else config
        if not isinstance(cfg, MpeConfiguration):
            raise MidiEditError.invalid_parameter(
                "config", "expected MpeConfiguration"
            )
        self._config = cfg
        self._channels = [MpeMemberState(channel=i) for i in range(16)]
        self._rpn_msb = [127] * 16
        self._rpn_lsb = [127] * 16

    def config(self) -> MpeConfiguration:
        return self._config

    def channel_state(self, channel: int) -> MpeMemberState:
        ch = validate_channel(channel)
        return self._channels[ch]

    def process_message(self, msg: ChannelMessage) -> None:
        if not isinstance(msg, ChannelMessage):
            raise MidiEditError.invalid_parameter("msg", "expected ChannelMessage")
        ch = msg.channel
        if msg.kind == "NoteOn":
            if msg.velocity == 0:
                self._channels[ch].active = False
                self._channels[ch].velocity = 0
            else:
                self._channels[ch].active = True
                self._channels[ch].note = msg.note
                self._channels[ch].velocity = msg.velocity
        elif msg.kind == "NoteOff":
            self._channels[ch].active = False
            self._channels[ch].velocity = 0
        elif msg.kind == "PitchBend":
            self._channels[ch].pitch_bend_14 = msg.value
        elif msg.kind == "ChannelPressure":
            self._channels[ch].pressure = msg.pressure
        elif msg.kind == "ControlChange":
            cc = msg.controller
            val = msg.value
            if cc == 74:
                self._channels[ch].slide_cc74 = val
            elif cc in (98, 99):
                self._rpn_msb[ch] = 127
                self._rpn_lsb[ch] = 127
            elif cc == 101:
                self._rpn_msb[ch] = val
            elif cc == 100:
                self._rpn_lsb[ch] = val
            elif cc == 6:
                self._apply_rpn_data_msb(ch, val)
            elif cc == 123:
                self._channels[ch].active = False

    def _apply_rpn_data_msb(self, channel: int, value: int) -> None:
        rpn = (self._rpn_msb[channel], self._rpn_lsb[channel])
        if rpn == (0, 6):
            if channel == 0:
                next_lower = (
                    None
                    if value == 0
                    else MpeZoneConfig(MpeZoneKind.LOWER, min(value, 15))
                )
                next_upper = self._config.upper
                if (
                    next_lower is not None
                    and next_upper is not None
                    and next_lower.member_channels + next_upper.member_channels > 14
                ):
                    avail = max(0, 14 - next_lower.member_channels)
                    next_upper = (
                        None
                        if avail == 0
                        else MpeZoneConfig(
                            MpeZoneKind.UPPER,
                            avail,
                            next_upper.member_pitch_bend_range_semitones,
                            next_upper.master_pitch_bend_range_semitones,
                        )
                    )
                self._config = MpeConfiguration(next_lower, next_upper)
            elif channel == 15:
                next_upper = (
                    None
                    if value == 0
                    else MpeZoneConfig(MpeZoneKind.UPPER, min(value, 15))
                )
                next_lower = self._config.lower
                if (
                    next_lower is not None
                    and next_upper is not None
                    and next_lower.member_channels + next_upper.member_channels > 14
                ):
                    avail = max(0, 14 - next_upper.member_channels)
                    next_lower = (
                        None
                        if avail == 0
                        else MpeZoneConfig(
                            MpeZoneKind.LOWER,
                            avail,
                            next_lower.member_pitch_bend_range_semitones,
                            next_lower.master_pitch_bend_range_semitones,
                        )
                    )
                self._config = MpeConfiguration(next_lower, next_upper)
        elif rpn == (0, 0):
            clamped = min(value, MAX_MPE_BEND_RANGE_SEMITONES)
            low = self._config.lower
            up = self._config.upper
            if low is not None:
                if channel == 0:
                    low = MpeZoneConfig(
                        low.kind,
                        low.member_channels,
                        low.member_pitch_bend_range_semitones,
                        clamped,
                    )
                elif low.contains_member(channel):
                    low = MpeZoneConfig(
                        low.kind,
                        low.member_channels,
                        clamped,
                        low.master_pitch_bend_range_semitones,
                    )
            if up is not None:
                if channel == 15:
                    up = MpeZoneConfig(
                        up.kind,
                        up.member_channels,
                        up.member_pitch_bend_range_semitones,
                        clamped,
                    )
                elif up.contains_member(channel):
                    up = MpeZoneConfig(
                        up.kind,
                        up.member_channels,
                        clamped,
                        up.master_pitch_bend_range_semitones,
                    )
            self._config = MpeConfiguration(low, up)


@dataclass(frozen=True, slots=True)
class PianoRollNote:
    """A single headless piano-roll note with optional per-note MPE expression."""

    start_tick: int
    duration_ticks: int
    channel: int
    note: int
    velocity: int
    pitch_bend_cents: float = 0.0
    timbre_cc74: int = 64
    pressure: int = 0

    def __post_init__(self) -> None:
        st = validate_tick("start_tick", self.start_tick)
        dur = validate_tick("duration_ticks", self.duration_ticks)
        if dur == 0:
            raise MidiEditError.invalid_parameter(
                "duration_ticks", "note duration_ticks must be >= 1"
            )
        end = st + dur
        if end > MAX_TICK:
            raise MidiEditError.limit_exceeded("MAX_TICK", end, MAX_TICK)
        _ = validate_midi_note_nat(self.note, self.velocity, self.channel)
        pbc = validate_finite_range(
            "pitch_bend_cents",
            self.pitch_bend_cents,
            -MAX_PITCH_BEND_CENTS,
            MAX_PITCH_BEND_CENTS,
        )
        cc74 = validate_data7("timbre_cc74", self.timbre_cc74)
        pres = validate_data7("pressure", self.pressure)
        object.__setattr__(self, "start_tick", st)
        object.__setattr__(self, "duration_ticks", dur)
        object.__setattr__(self, "pitch_bend_cents", pbc)
        object.__setattr__(self, "timbre_cc74", cc74)
        object.__setattr__(self, "pressure", pres)

    @classmethod
    def new(
        cls,
        start_tick: int,
        duration_ticks: int,
        channel: int,
        note: int,
        velocity: int,
    ) -> PianoRollNote:
        """Construct a standard 12-TET ``PianoRollNote``."""
        return cls(
            start_tick=start_tick,
            duration_ticks=duration_ticks,
            channel=channel,
            note=note,
            velocity=velocity,
            pitch_bend_cents=0.0,
            timbre_cc74=64,
            pressure=0,
        )

    @classmethod
    def with_mpe(
        cls,
        start_tick: int,
        duration_ticks: int,
        channel: int,
        note: int,
        velocity: int,
        pitch_bend_cents: float,
        timbre_cc74: int,
        pressure: int,
    ) -> PianoRollNote:
        """Construct an expressive MPE ``PianoRollNote``."""
        return cls(
            start_tick=start_tick,
            duration_ticks=duration_ticks,
            channel=channel,
            note=note,
            velocity=velocity,
            pitch_bend_cents=pitch_bend_cents,
            timbre_cc74=timbre_cc74,
            pressure=pressure,
        )

    def validate(self) -> PianoRollNote:
        """Re-validate all fields and end-tick bound of ``self``."""
        return PianoRollNote.with_mpe(
            self.start_tick,
            self.duration_ticks,
            self.channel,
            self.note,
            self.velocity,
            self.pitch_bend_cents,
            self.timbre_cc74,
            self.pressure,
        )

    def end_tick(self) -> int:
        """Return checked note-off tick (``start_tick + duration_ticks``)."""
        valid = self.validate()
        return validate_tick("end_tick", valid.start_tick + valid.duration_ticks)

    def pitch_bend_14(self, bend_range_semitones: int) -> int:
        """Convert ``pitch_bend_cents`` to 14-bit pitch bend ``0..=16_383``."""
        valid = self.validate()
        br = _validate_bend_range(bend_range_semitones, allow_zero=False)
        max_cents = float(br) * 100.0
        if abs(valid.pitch_bend_cents) > max_cents:
            raise MidiEditError.out_of_bounds(
                "pitch_bend_cents exceeds MPE bend_range_semitones"
            )
        return semitones_to_pitch_bend_14(valid.pitch_bend_cents / 100.0, br)


def validate_note_slice(
    notes: Sequence[PianoRollNote], budget: WorkBudget
) -> list[PianoRollNote]:
    """Validate a note sequence upfront and charge ``WorkBudget`` per note."""
    seq = validate_sequence_bounds(notes, "MAX_EVENTS", MAX_EVENTS)
    budget.check_available(len(seq))
    out: list[PianoRollNote] = []
    for idx, note in enumerate(seq):
        budget.charge(1)
        if not isinstance(note, PianoRollNote):
            raise MidiEditError.invalid_parameter(
                f"notes[{idx}]",
                f"expected PianoRollNote, got {type(note).__name__}",
            )
        out.append(note.validate())
    return out


def notes_to_midi_file(
    notes: Sequence[PianoRollNote],
    ppqn: int,
    bpm: float,
    mpe_bend_range_semitones: int | None = None,
    budget: WorkBudget | None = None,
) -> MidiFile:
    """Convert ``PianoRollNote`` sequence into a validated SMF Type 0 ``MidiFile``."""
    b = resolve_work_budget(budget)
    ppqn_v = validate_ppqn(ppqn)
    bpm_v = validate_bpm(bpm)
    us_per_quarter = bpm_to_us_per_quarter(bpm_v)
    valid_notes = validate_note_slice(notes, b)

    if mpe_bend_range_semitones is None:
        bend_range = DEFAULT_MPE_BEND_RANGE_SEMITONES
    else:
        bend_range = _validate_bend_range(
            mpe_bend_range_semitones, allow_zero=False
        )

    setup_count = 8 if mpe_bend_range_semitones is not None else 0
    max_msg_count = len(valid_notes) * 5 + setup_count + 2
    _ = validate_event_budget_nat(0, max_msg_count)

    b.reserve_output(len(valid_notes), ELEMENT_BYTES_NOTE, len(valid_notes))
    sorted_notes = sorted(valid_notes, key=lambda n: (n.start_tick, n.channel, n.note))

    b.reserve_output(max_msg_count, ELEMENT_BYTES_TIMED_MSG, max_msg_count)
    timed: list[tuple[int, int, int, ChannelMessage]] = []
    seq = 0

    if mpe_bend_range_semitones is not None:
        mpe_cfg = MpeConfiguration.default_lower_15()
        if mpe_cfg.lower is not None:
            for msg in MpeConfiguration.encode_mcm_messages(mpe_cfg.lower):
                timed.append((0, 0, seq, msg))
                seq += 1
        for ctrl, val in (
            (101, 0),
            (100, 0),
            (6, bend_range),
            (101, 127),
            (100, 127),
        ):
            timed.append(
                (0, 0, seq, ChannelMessage.control_change(1, ctrl, val))
            )
            seq += 1

    last_bend = [PITCH_BEND_CENTER] * 16
    last_cc74 = [64] * 16
    last_press = [0] * 16
    emit_all = mpe_bend_range_semitones is not None

    for v in sorted_notes:
        end_tick = v.end_tick()
        ch = v.channel
        bend_14 = v.pitch_bend_14(bend_range)
        if emit_all or bend_14 != last_bend[ch]:
            timed.append(
                (v.start_tick, 1, seq, ChannelMessage.pitch_bend(ch, bend_14))
            )
            last_bend[ch] = bend_14
            seq += 1
        if emit_all or v.timbre_cc74 != last_cc74[ch]:
            timed.append(
                (
                    v.start_tick,
                    2,
                    seq,
                    ChannelMessage.control_change(ch, 74, v.timbre_cc74),
                )
            )
            last_cc74[ch] = v.timbre_cc74
            seq += 1
        if emit_all or v.pressure != last_press[ch]:
            timed.append(
                (
                    v.start_tick,
                    3,
                    seq,
                    ChannelMessage.channel_pressure(ch, v.pressure),
                )
            )
            last_press[ch] = v.pressure
            seq += 1
        timed.append(
            (
                v.start_tick,
                4,
                seq,
                ChannelMessage.note_on(ch, v.note, v.velocity),
            )
        )
        seq += 1
        timed.append(
            (end_tick, 0, seq, ChannelMessage.note_off(ch, v.note, 0))
        )
        seq += 1

    if len(timed) + 2 > MAX_EVENTS:
        raise MidiEditError.limit_exceeded(
            "MAX_EVENTS", len(timed) + 2, MAX_EVENTS
        )

    timed.sort(key=lambda item: (item[0], item[1], item[2]))
    b.reserve_output(len(timed) + 2, ELEMENT_BYTES_MIDI_EVENT, len(timed))

    events: list[MidiEvent] = [MidiEvent.set_tempo(0, us_per_quarter)]
    prev_tick = 0
    for abs_tick, _prio, _seq, msg in timed:
        delta = abs_tick - prev_tick
        if delta > MAX_VLQ_VALUE:
            raise MidiEditError.arithmetic_overflow(
                "SMF VLQ delta_ticks exceeds 28-bit VLQ max"
            )
        events.append(MidiEvent.channel(delta, msg))
        prev_tick = abs_tick
    events.append(MidiEvent.end_of_track(0))

    return MidiFile(
        format=SmfFormat.SINGLE_TRACK,
        division=TimeDivision.ticks_per_quarter(ppqn_v),
        tracks=[MidiTrack(events)],
    )


def midi_track_to_notes(
    track: MidiTrack,
    bend_range_semitones: int = DEFAULT_MPE_BEND_RANGE_SEMITONES,
    budget: WorkBudget | None = None,
) -> list[PianoRollNote]:
    """Extract ``PianoRollNote``s from a ``MidiTrack`` with MPE expression."""
    if not isinstance(track, MidiTrack):
        raise MidiEditError.invalid_parameter(
            "track", f"expected MidiTrack, got {type(track).__name__}"
        )
    br = _validate_bend_range(bend_range_semitones, allow_zero=False)
    b = resolve_work_budget(budget)
    events = track.events
    if len(events) > MAX_EVENTS:
        raise MidiEditError.limit_exceeded("MAX_EVENTS", len(events), MAX_EVENTS)

    b.check_available(len(events))
    b.reserve_output(len(events), ELEMENT_BYTES_TIMED_MSG, len(events))

    ch_bend = [PITCH_BEND_CENTER] * 16
    ch_cc74 = [64] * 16
    ch_press = [0] * 16

    # Intrusive O(1) per-(channel, note) LIFO stacks (16 * 128 = 2048 slots)
    # and per-channel active note linked list for ChannelPressure updates.
    slot_head: list[int | None] = [None] * 2048
    ch_active_head: list[int | None] = [None] * 16
    active: list[list[object]] = []
    prev_in_slot: list[int | None] = []
    ch_prev: list[int | None] = []
    ch_next: list[int | None] = []
    notes: list[PianoRollNote] = []

    abs_tick = 0
    for ev in events:
        abs_tick = validate_tick("abs_tick", abs_tick + ev.delta_ticks)
        if ev.kind != "channel" or ev.channel_msg is None:
            continue
        msg = ev.channel_msg
        if msg.kind == "PitchBend":
            ch_bend[msg.channel] = msg.value
        elif msg.kind == "ControlChange":
            if msg.controller == 74:
                ch_cc74[msg.channel] = msg.value
        elif msg.kind == "ChannelPressure":
            ch_press[msg.channel] = msg.pressure
            cur = ch_active_head[msg.channel]
            while cur is not None:
                b.charge(1)
                active[cur][4] = msg.pressure
                cur = ch_next[cur]
        elif msg.kind == "NoteOn" and msg.velocity > 0:
            millicents = mpe_pitch_bend_cents_x1000(ch_bend[msg.channel], br)
            cents = millicents / 1000.0
            slot = msg.channel * 128 + msg.note
            idx = len(active)
            active.append(
                [
                    abs_tick,
                    msg.velocity,
                    cents,
                    ch_cc74[msg.channel],
                    ch_press[msg.channel],
                ]
            )
            prev_in_slot.append(slot_head[slot])
            slot_head[slot] = idx

            old_head = ch_active_head[msg.channel]
            ch_prev.append(None)
            ch_next.append(old_head)
            if old_head is not None:
                ch_prev[old_head] = idx
            ch_active_head[msg.channel] = idx
        elif msg.kind == "NoteOff" or (
            msg.kind == "NoteOn" and msg.velocity == 0
        ):
            slot = msg.channel * 128 + msg.note
            idx = slot_head[slot]
            if idx is not None:
                slot_head[slot] = prev_in_slot[idx]
                p = ch_prev[idx]
                n = ch_next[idx]
                if p is not None:
                    ch_next[p] = n
                else:
                    ch_active_head[msg.channel] = n
                if n is not None:
                    ch_prev[n] = p
                start_tick, velocity, cents, cc74, pressure = active[idx]
                dur = max(1, abs_tick - int(start_tick))  # type: ignore[arg-type]
                notes.append(
                    PianoRollNote.with_mpe(
                        int(start_tick),  # type: ignore[arg-type]
                        dur,
                        msg.channel,
                        msg.note,
                        int(velocity),  # type: ignore[arg-type]
                        float(cents),  # type: ignore[arg-type]
                        int(cc74),  # type: ignore[arg-type]
                        int(pressure),  # type: ignore[arg-type]
                    )
                )

    notes.sort(key=lambda n: (n.start_tick, n.channel, n.note))
    return notes
