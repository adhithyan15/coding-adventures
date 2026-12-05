"""Standard MIDI File (SMF Type 0 / 1 / 2) parser and encoder (DAW03)."""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum

from midi_core.error import (
    MAX_EVENTS,
    MAX_META_BYTES,
    MAX_MIDI_BYTES,
    MAX_PPQN,
    MAX_SYSEX_BYTES,
    MAX_TRACKS,
    MAX_VLQ_VALUE,
    MIN_PPQN,
    U32_MAX,
    MidiError,
    require_bytes_like,
    require_u8,
    require_u16,
    require_u32,
)
from midi_core.midi import (
    ChannelMessage,
    Meta,
    MidiEvent,
    MidiEventKind,
    SysEx,
    SysExKind,
)
from midi_core.vlq import decode_vlq, encode_vlq_into

_MTHD_MAGIC: bytes = b"MThd"
_MTRK_MAGIC: bytes = b"MTrk"
_MTHD_HEADER_LEN: int = 6
_CHUNK_PREFIX_LEN: int = 8


class SmfFormat(Enum):
    """Standard MIDI File format type (``0``, ``1``, or ``2``)."""

    SingleTrack = 0
    SINGLE_TRACK = 0
    MultiTrackSync = 1
    MULTI_TRACK_SYNC = 1
    MultiTrackAsync = 2
    MULTI_TRACK_ASYNC = 2

    @classmethod
    def from_u16(cls, raw: int) -> SmfFormat:
        """Parse an SMF header format ``u16`` (``0``, ``1``, or ``2``)."""
        v = require_u16("format", raw)
        if v == 0:
            return cls.SingleTrack
        if v == 1:
            return cls.MultiTrackSync
        if v == 2:
            return cls.MultiTrackAsync
        raise MidiError.invalid_header(
            f"unsupported SMF format {v} (expected 0, 1, or 2)"
        )

    def to_u16(self) -> int:
        """Encode this SMF format as its 16-bit header code (``0``, ``1``, or ``2``)."""
        return int(self.value)


class SmpteFps(Enum):
    """Validated SMPTE timecode frame rates permitted in SMF division headers."""

    Fps24 = -24
    FPS_24 = -24
    Fps25 = -25
    FPS_25 = -25
    Fps29Drop = -29
    FPS_29_DROP = -29
    Fps30 = -30
    FPS_30 = -30

    @classmethod
    def from_signed_byte(cls, b: int) -> SmpteFps:
        """Decode a signed 8-bit SMPTE frame rate byte."""
        if b == -24:
            return cls.Fps24
        if b == -25:
            return cls.Fps25
        if b == -29:
            return cls.Fps29Drop
        if b == -30:
            return cls.Fps30
        raise MidiError.invalid_header(
            f"invalid SMPTE frame rate byte {b} (expected -24, -25, -29, -30)"
        )

    def to_signed_byte(self) -> int:
        """Return the signed 8-bit SMF representation."""
        return int(self.value)


class TimeDivision:
    """SMF header timing division."""

    TicksPerQuarter: type[TicksPerQuarter]
    Smpte: type[Smpte]

    @classmethod
    def from_u16(cls, raw: int) -> TimeDivision:
        """Decode a 16-bit SMF header division word."""
        word = require_u16("division", raw)
        if (word & 0x8000) == 0:
            ppqn = word & 0x7FFF
            if ppqn < MIN_PPQN or ppqn > MAX_PPQN:
                raise MidiError.invalid_header(
                    f"SMF PPQN division must be in {MIN_PPQN}..={MAX_PPQN}, got {ppqn}"
                )
            return TicksPerQuarter(ppqn=ppqn)

        raw_hi = (word >> 8) & 0xFF
        fps_byte = raw_hi - 256 if raw_hi >= 128 else raw_hi
        ticks_per_frame = word & 0x00FF
        fps = SmpteFps.from_signed_byte(fps_byte)
        if ticks_per_frame == 0:
            raise MidiError.invalid_header("SMPTE ticks_per_frame must be non-zero")
        return Smpte(fps=fps, ticks_per_frame=ticks_per_frame)

    def to_u16(self) -> int:
        """Encode this ``TimeDivision`` as a 16-bit SMF header division word."""
        if isinstance(self, TicksPerQuarter):
            ppqn = require_u16("ppqn", self.ppqn)
            if ppqn < MIN_PPQN or ppqn > MAX_PPQN:
                raise MidiError.invalid_header(
                    f"SMF PPQN division {ppqn} out of {MIN_PPQN}..={MAX_PPQN}"
                )
            return ppqn
        if isinstance(self, Smpte):
            if not isinstance(self.fps, SmpteFps):
                raise MidiError.invalid_header("SMPTE division requires a SmpteFps")
            tpf = require_u8("ticks_per_frame", self.ticks_per_frame)
            if tpf == 0:
                raise MidiError.invalid_header(
                    "SMPTE ticks_per_frame must be non-zero"
                )
            hi = self.fps.to_signed_byte() & 0xFF
            return (hi << 8) | tpf
        raise MidiError.invalid_header(  # pragma: no cover
            "unknown TimeDivision variant"
        )


@dataclass(frozen=True, slots=True)
class TicksPerQuarter(TimeDivision):
    """Metrical ticks per quarter note (``1..=32_767``)."""

    ppqn: int


@dataclass(frozen=True, slots=True)
class Smpte(TimeDivision):
    """SMPTE timecode frames per second and ticks per frame (``1..=255``)."""

    fps: SmpteFps
    ticks_per_frame: int


TimeDivision.TicksPerQuarter = TicksPerQuarter
TimeDivision.Smpte = Smpte


@dataclass(slots=True)
class MidiTrack:
    """A single SMF ``MTrk`` track containing validated timed events."""

    events: list[MidiEvent]

    def __post_init__(self) -> None:
        if isinstance(self.events, list):
            self.events = list(self.events)

    @classmethod
    def new(cls, events: list[MidiEvent]) -> MidiTrack:
        """Construct a ``MidiTrack`` with a defensive copy of ``events``."""
        if not isinstance(events, list):
            raise MidiError.invalid_track_header(
                0, "track must be a MidiTrack with an event list"
            )
        return cls(events=list(events))


@dataclass(slots=True)
class MidiFile:
    """Parsed or constructible Standard MIDI File (Type 0, 1, or 2)."""

    format: SmfFormat
    division: TimeDivision
    tracks: list[MidiTrack]

    @classmethod
    def new(
        cls,
        format: SmfFormat,
        division: TimeDivision,
        tracks: list[MidiTrack],
    ) -> MidiFile:
        """Construct and validate a ``MidiFile`` with defensive track/event copies."""
        if not isinstance(tracks, list):
            raise MidiError.invalid_header("tracks must be a list of MidiTrack")
        copied_tracks = [
            MidiTrack(events=list(t.events)) if isinstance(t, MidiTrack) else t
            for t in tracks
        ]
        file = cls(format=format, division=division, tracks=copied_tracks)
        file.validate()
        return file

    def validate(self) -> None:
        """Validate SMF structural, security, and event invariants."""
        if not isinstance(self.format, SmfFormat):
            raise MidiError.invalid_header("format must be an SmfFormat")
        if not isinstance(self.division, TimeDivision):
            raise MidiError.invalid_header("division must be a TimeDivision")
        _ = self.division.to_u16()
        if not isinstance(self.tracks, list):
            raise MidiError.invalid_header("tracks must be a list of MidiTrack")
        if len(self.tracks) == 0:
            raise MidiError.invalid_header("SMF must contain at least 1 track")
        if len(self.tracks) > MAX_TRACKS:
            raise MidiError.limit_exceeded(
                "MAX_TRACKS", len(self.tracks), MAX_TRACKS
            )
        if self.format is SmfFormat.SingleTrack and len(self.tracks) != 1:
            raise MidiError.invalid_header(
                f"SMF Format 0 requires exactly 1 track, got {len(self.tracks)}"
            )

        total_events = 0
        for track_idx, track in enumerate(self.tracks):
            if not isinstance(track, MidiTrack) or not isinstance(track.events, list):
                raise MidiError.invalid_track_header(
                    track_idx, "track must be a MidiTrack with an event list"
                )
            if len(track.events) == 0:
                raise MidiError.track_length_mismatch(
                    track_idx, "track has no events (missing EndOfTrack)"
                )
            n_events = len(track.events)
            for ev_idx, ev in enumerate(track.events):
                total_events += 1
                if total_events > MAX_EVENTS:
                    raise MidiError.limit_exceeded(
                        "MAX_EVENTS", total_events, MAX_EVENTS
                    )
                if not isinstance(ev, MidiEvent):
                    raise MidiError.invalid_parameter(
                        "event", "track items must be MidiEvent instances"
                    )
                ticks = require_u32("delta_ticks", ev.delta_ticks)
                if ticks > MAX_VLQ_VALUE:
                    raise MidiError.vlq_overflow(ticks)
                if not isinstance(ev.kind, MidiEventKind):
                    raise MidiError.invalid_parameter(
                        "kind", "MidiEvent requires a MidiEventKind"
                    )
                ev.kind.validate()
                is_eot = isinstance(ev.kind, Meta) and (
                    ev.kind.meta_type == 0x2F and len(ev.kind.data) == 0
                )
                is_last = ev_idx + 1 == n_events
                if is_eot and not is_last:
                    raise MidiError.track_length_mismatch(
                        track_idx,
                        "EndOfTrack (FF 2F 00) appeared before end of track",
                    )
                if is_last and not is_eot:
                    raise MidiError.track_length_mismatch(
                        track_idx,
                        "track missing terminating EndOfTrack (FF 2F 00)",
                    )


def _read_u16_be(view: memoryview, offset: int) -> int:
    return (view[offset] << 8) | view[offset + 1]


def _read_u32_be(view: memoryview, offset: int) -> int:
    return (
        (view[offset] << 24)
        | (view[offset + 1] << 16)
        | (view[offset + 2] << 8)
        | view[offset + 3]
    )


def _parse_track(
    track_idx: int, track_slice: memoryview, total_events: list[int]
) -> MidiTrack:
    cursor = 0
    running_status: int | None = None
    saw_end_of_track = False
    events: list[MidiEvent] = []
    slice_len = len(track_slice)

    while cursor < slice_len:
        if saw_end_of_track:
            raise MidiError.track_length_mismatch(
                track_idx,
                f"trailing {slice_len - cursor} bytes after EndOfTrack (FF 2F 00)",
            )
        if total_events[0] >= MAX_EVENTS:
            raise MidiError.limit_exceeded(
                "MAX_EVENTS", total_events[0] + 1, MAX_EVENTS
            )
        delta_ticks, vlq_len = decode_vlq(track_slice[cursor:])
        cursor += vlq_len

        if cursor >= slice_len:
            raise MidiError.unexpected_eof("MIDI event status byte")

        first = track_slice[cursor]
        if first < 0x80:
            if running_status is None:
                raise MidiError.missing_status_byte(track_idx, cursor)
            msg, used = ChannelMessage.decode_with_status(
                running_status, track_slice[cursor:], cursor
            )
            cursor += used
            kind: MidiEventKind = MidiEventKind.Channel(msg)
        else:
            cursor += 1
            if 0x80 <= first <= 0xEF:
                running_status = first
                msg, used = ChannelMessage.decode_with_status(
                    first, track_slice[cursor:], cursor
                )
                cursor += used
                kind = MidiEventKind.Channel(msg)
            elif first in (0xF0, 0xF7):
                # MIDI 1.0 / SMF spec: SysEx strictly clears running status.
                running_status = None
                payload_len, len_vlq = decode_vlq(track_slice[cursor:])
                cursor += len_vlq
                if payload_len > MAX_SYSEX_BYTES:
                    raise MidiError.limit_exceeded(
                        "MAX_SYSEX_BYTES", payload_len, MAX_SYSEX_BYTES
                    )
                rem = slice_len - cursor
                if payload_len > rem:
                    raise MidiError.unexpected_eof("SysEx payload")
                payload = bytes(track_slice[cursor : cursor + payload_len])
                cursor += payload_len
                kind = SysEx(
                    kind=SysExKind.F0 if first == 0xF0 else SysExKind.F7,
                    data=payload,
                )
            elif first == 0xFF:
                # MIDI 1.0 / SMF spec: Meta events strictly clear running status.
                running_status = None
                if cursor >= slice_len:
                    raise MidiError.unexpected_eof("Meta event type")
                meta_type = track_slice[cursor]
                if meta_type >= 0x80:
                    raise MidiError.invalid_data_byte(meta_type, cursor)
                cursor += 1
                payload_len, len_vlq = decode_vlq(track_slice[cursor:])
                cursor += len_vlq
                if payload_len > MAX_META_BYTES:
                    raise MidiError.limit_exceeded(
                        "MAX_META_BYTES", payload_len, MAX_META_BYTES
                    )
                rem = slice_len - cursor
                if payload_len > rem:
                    raise MidiError.unexpected_eof("Meta event payload")
                if meta_type == 0x2F:
                    if payload_len != 0:
                        raise MidiError.track_length_mismatch(
                            track_idx,
                            f"EndOfTrack must have length 0, got {payload_len}",
                        )
                    saw_end_of_track = True
                payload = bytes(track_slice[cursor : cursor + payload_len])
                cursor += payload_len
                kind = Meta(meta_type=meta_type, data=payload)
            else:
                raise MidiError.invalid_status_byte(first, cursor - 1)

        total_events[0] += 1
        events.append(MidiEvent(delta_ticks=delta_ticks, kind=kind))

    if not saw_end_of_track:
        raise MidiError.track_length_mismatch(
            track_idx, "MTrk ended without EndOfTrack (FF 2F 00)"
        )

    return MidiTrack(events=events)


def parse_smf(data: bytes | bytearray | memoryview) -> MidiFile:
    """Parse a Standard MIDI File byte buffer into a validated ``MidiFile``."""
    view = require_bytes_like("bytes", data)
    total_len = len(view)
    if total_len > MAX_MIDI_BYTES:
        raise MidiError.limit_exceeded("MAX_MIDI_BYTES", total_len, MAX_MIDI_BYTES)
    if total_len < _CHUNK_PREFIX_LEN + _MTHD_HEADER_LEN:
        raise MidiError.unexpected_eof("MThd header")
    if bytes(view[0:4]) != _MTHD_MAGIC:
        raise MidiError.invalid_header("missing 'MThd' magic bytes")
    header_len = _read_u32_be(view, 4)
    if header_len != _MTHD_HEADER_LEN:
        raise MidiError.invalid_header(
            f"MThd chunk length must be 6, got {header_len}"
        )
    smf_format = SmfFormat.from_u16(_read_u16_be(view, 8))
    track_count = _read_u16_be(view, 10)
    if track_count == 0:
        raise MidiError.invalid_header("SMF header declares 0 tracks")
    if track_count > MAX_TRACKS:
        raise MidiError.limit_exceeded("MAX_TRACKS", track_count, MAX_TRACKS)
    if smf_format is SmfFormat.SingleTrack and track_count != 1:
        raise MidiError.invalid_header(
            f"SMF Format 0 must declare exactly 1 track, got {track_count}"
        )
    division = TimeDivision.from_u16(_read_u16_be(view, 12))

    pos = 14
    total_events = [0]
    tracks: list[MidiTrack] = []
    for track_idx in range(track_count):
        remaining = total_len - pos
        if remaining < _CHUNK_PREFIX_LEN:
            raise MidiError.unexpected_eof("MTrk chunk header")
        if bytes(view[pos : pos + 4]) != _MTRK_MAGIC:
            raise MidiError.invalid_track_header(
                track_idx, f"expected 'MTrk' magic at offset {pos}"
            )
        declared_len = _read_u32_be(view, pos + 4)
        pos += _CHUNK_PREFIX_LEN

        avail = total_len - pos
        if declared_len > avail:
            raise MidiError.track_length_mismatch(
                track_idx,
                f"declared MTrk length {declared_len} exceeds remaining {avail} bytes",
            )
        track_slice = view[pos : pos + declared_len]
        pos += declared_len
        tracks.append(_parse_track(track_idx, track_slice, total_events))

    if pos != total_len:
        raise MidiError.invalid_track_header(
            track_count,
            f"unexpected {total_len - pos} trailing bytes after final MTrk",
        )

    return MidiFile(format=smf_format, division=division, tracks=tracks)


def encode_smf(file: MidiFile) -> bytes:
    """Encode a validated ``MidiFile`` into canonical Standard MIDI File bytes."""
    if not isinstance(file, MidiFile):
        raise MidiError.invalid_header("encode_smf requires a MidiFile")
    file.validate()
    division_u16 = file.division.to_u16()
    track_count_u16 = len(file.tracks)
    if track_count_u16 > MAX_TRACKS:  # pragma: no cover - guarded by validate()
        raise MidiError.limit_exceeded("MAX_TRACKS", track_count_u16, MAX_TRACKS)

    out = bytearray()
    out.extend(_MTHD_MAGIC)
    out.extend(_MTHD_HEADER_LEN.to_bytes(4, "big"))
    out.extend(file.format.to_u16().to_bytes(2, "big"))
    out.extend(track_count_u16.to_bytes(2, "big"))
    out.extend(division_u16.to_bytes(2, "big"))

    track_buf = bytearray()
    for track_idx, track in enumerate(file.tracks):
        track_buf.clear()
        for ev in track.events:
            encode_vlq_into(ev.delta_ticks, track_buf)
            kind = ev.kind
            if isinstance(kind, MidiEventKind.Channel):
                kind.message.encode_into(track_buf)
            elif isinstance(kind, SysEx):
                track_buf.append(0xF0 if kind.kind is SysExKind.F0 else 0xF7)
                if len(kind.data) > MAX_SYSEX_BYTES:
                    raise MidiError.limit_exceeded(
                        "MAX_SYSEX_BYTES", len(kind.data), MAX_SYSEX_BYTES
                    )
                encode_vlq_into(len(kind.data), track_buf)
                track_buf.extend(kind.data)
            elif isinstance(kind, Meta):
                track_buf.append(0xFF)
                track_buf.append(kind.meta_type)
                if len(kind.data) > MAX_META_BYTES:
                    raise MidiError.limit_exceeded(
                        "MAX_META_BYTES", len(kind.data), MAX_META_BYTES
                    )
                encode_vlq_into(len(kind.data), track_buf)
                track_buf.extend(kind.data)

            projected = len(out) + _CHUNK_PREFIX_LEN + len(track_buf)
            if projected > MAX_MIDI_BYTES:
                raise MidiError.limit_exceeded(
                    "MAX_MIDI_BYTES", projected, MAX_MIDI_BYTES
                )

        if len(track_buf) > U32_MAX:  # pragma: no cover - MAX_MIDI_BYTES triggers first
            raise MidiError.track_length_mismatch(
                track_idx, "encoded track exceeded 32-bit chunk length"
            )
        out.extend(_MTRK_MAGIC)
        out.extend(len(track_buf).to_bytes(4, "big"))
        out.extend(track_buf)

    if len(out) > MAX_MIDI_BYTES:  # pragma: no cover
        raise MidiError.limit_exceeded("MAX_MIDI_BYTES", len(out), MAX_MIDI_BYTES)
    return bytes(out)
