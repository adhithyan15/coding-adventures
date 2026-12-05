"""Non-destructive clip sources, piano-roll MIDI/MPE notes, and clip placement."""

from __future__ import annotations

from bisect import bisect_right
from collections.abc import Sequence
from dataclasses import dataclass

from daw_timeline.error import (
    MAX_CLIP_GAIN,
    MAX_EVENTS_PER_CLIP,
    MAX_PITCH_BEND_CENTS,
    TimelineError,
    checked_add_u64,
    validate_finite_range,
    validate_sample_rate,
    validate_u8,
    validate_u64,
)


@dataclass(frozen=True, slots=True)
class NoteEvent:
    """Piano-roll MIDI / MPE note event with per-note continuous expression."""

    start_tick: int
    duration_ticks: int
    channel: int
    note: int
    velocity: int
    pitch_bend_cents: float = 0.0
    timbre: float = 0.0
    pressure: float = 0.0

    def __post_init__(self) -> None:
        start_tick = validate_u64("start_tick", self.start_tick)
        duration_ticks = validate_u64("duration_ticks", self.duration_ticks)
        if duration_ticks == 0:
            raise TimelineError.invalid_parameter(
                "duration_ticks", "note duration_ticks must be >= 1"
            )
        checked_add_u64(start_tick, duration_ticks, "NoteEvent::end_tick")

        channel = validate_u8("channel", self.channel)
        if channel > 15:
            raise TimelineError.invalid_parameter(
                "channel", f"MIDI channel {channel} out of range 0..=15"
            )
        note = validate_u8("note", self.note)
        if note > 127:
            raise TimelineError.invalid_parameter(
                "note", f"MIDI note {note} out of range 0..=127"
            )
        velocity = validate_u8("velocity", self.velocity)
        if velocity > 127:
            raise TimelineError.invalid_parameter(
                "velocity", f"MIDI velocity {velocity} out of range 0..=127"
            )

        pitch_bend_cents = validate_finite_range(
            "pitch_bend_cents",
            self.pitch_bend_cents,
            -MAX_PITCH_BEND_CENTS,
            MAX_PITCH_BEND_CENTS,
        )
        timbre = validate_finite_range("timbre", self.timbre, 0.0, 1.0)
        pressure = validate_finite_range("pressure", self.pressure, 0.0, 1.0)

        object.__setattr__(self, "start_tick", start_tick)
        object.__setattr__(self, "duration_ticks", duration_ticks)
        object.__setattr__(self, "channel", channel)
        object.__setattr__(self, "note", note)
        object.__setattr__(self, "velocity", velocity)
        object.__setattr__(self, "pitch_bend_cents", pitch_bend_cents)
        object.__setattr__(self, "timbre", timbre)
        object.__setattr__(self, "pressure", pressure)

    @classmethod
    def new(
        cls,
        start_tick: int,
        duration_ticks: int,
        channel: int,
        note: int,
        velocity: int,
        pitch_bend_cents: float = 0.0,
        timbre: float = 0.0,
        pressure: float = 0.0,
    ) -> NoteEvent:
        """Construct and validate a piano-roll MIDI/MPE note event."""
        return cls(
            start_tick=start_tick,
            duration_ticks=duration_ticks,
            channel=channel,
            note=note,
            velocity=velocity,
            pitch_bend_cents=pitch_bend_cents,
            timbre=timbre,
            pressure=pressure,
        )

    def end_tick(self) -> int:
        """Exclusive end tick (start_tick + duration_ticks), checked against u64."""
        return checked_add_u64(
            self.start_tick, self.duration_ticks, "NoteEvent::end_tick"
        )


def _revalidate_note(ev: object) -> NoteEvent:
    if not isinstance(ev, NoteEvent):
        raise TimelineError.invalid_parameter(
            "events", f"expected NoteEvent, got {type(ev).__name__}"
        )
    return NoteEvent.new(
        ev.start_tick,
        ev.duration_ticks,
        ev.channel,
        ev.note,
        ev.velocity,
        ev.pitch_bend_cents,
        ev.timbre,
        ev.pressure,
    )


class MidiClip:
    """Validated, sorted, overlap-free piano-roll MIDI/MPE clip."""

    __slots__ = (
        "_length_ticks",
        "_events",
        "_start_ticks",
        "_end_ticks",
        "_end_events",
    )

    def __init__(self, length_ticks: int, events: Sequence[NoteEvent]) -> None:
        length = validate_u64("length_ticks", length_ticks)
        if length == 0:
            raise TimelineError.invalid_parameter(
                "length_ticks", "clip length_ticks must be >= 1"
            )
        if isinstance(events, (str, bytes, bytearray)) or not isinstance(
            events, Sequence
        ):
            raise TimelineError.invalid_parameter(
                "events", "events must be a sequence of NoteEvent"
            )
        if len(events) > MAX_EVENTS_PER_CLIP:
            raise TimelineError.limit_exceeded(
                "MAX_EVENTS_PER_CLIP", len(events), MAX_EVENTS_PER_CLIP
            )

        validated: list[NoteEvent] = []
        for ev in events:
            clean = _revalidate_note(ev)
            end = clean.end_tick()
            if end > length:
                raise TimelineError.invalid_parameter(
                    "events",
                    f"note ends at tick {end} past clip length {length}",
                )
            validated.append(clean)

        validated.sort(key=lambda e: (e.start_tick, e.channel, e.note))

        # O(N) same-(channel, note) overlap detection using a flat 16 * 128 table.
        active_end: list[int | None] = [None] * (16 * 128)
        for ev in validated:
            slot = ev.channel * 128 + ev.note
            prev_end = active_end[slot]
            if prev_end is not None and ev.start_tick < prev_end:
                raise TimelineError.overlap("MidiClip same-(channel, note) notes")
            active_end[slot] = ev.end_tick()

        self._length_ticks = length
        self._events: tuple[NoteEvent, ...] = tuple(validated)
        self._rebuild_indices()

    def _rebuild_indices(self) -> None:
        self._start_ticks: tuple[int, ...] = tuple(e.start_tick for e in self._events)
        end_pairs = sorted(
            ((e.end_tick(), idx, e) for idx, e in enumerate(self._events)),
            key=lambda item: (item[0], item[1]),
        )
        self._end_ticks: tuple[int, ...] = tuple(item[0] for item in end_pairs)
        self._end_events: tuple[NoteEvent, ...] = tuple(item[2] for item in end_pairs)

    @classmethod
    def new(cls, length_ticks: int, events: Sequence[NoteEvent]) -> MidiClip:
        """Validate and construct a new MidiClip."""
        return cls(length_ticks, events)

    def length_ticks(self) -> int:
        """Clip length in ticks (>= 1)."""
        return self._length_ticks

    def events(self) -> tuple[NoteEvent, ...]:
        """Sorted, non-overlapping piano-roll events."""
        return self._events

    def add_note(self, event: NoteEvent) -> None:
        """Transactionally add a note, checking capacity, bounds, and overlap."""
        if len(self._events) >= MAX_EVENTS_PER_CLIP:
            raise TimelineError.limit_exceeded(
                "MAX_EVENTS_PER_CLIP", len(self._events) + 1, MAX_EVENTS_PER_CLIP
            )
        clean = _revalidate_note(event)
        new_end = clean.end_tick()
        if new_end > self._length_ticks:
            raise TimelineError.invalid_parameter(
                "event",
                f"note ends at tick {new_end} past clip length {self._length_ticks}",
            )
        for existing in self._events:
            if existing.channel == clean.channel and existing.note == clean.note:
                existing_end = existing.end_tick()
                if clean.start_tick < existing_end and existing.start_tick < new_end:
                    raise TimelineError.overlap(
                        "MidiClip::add_note same-(channel, note)"
                    )

        keys = [(e.start_tick, e.channel, e.note) for e in self._events]
        pos = bisect_right(keys, (clean.start_tick, clean.channel, clean.note))
        updated = list(self._events)
        updated.insert(pos, clean)
        self._events = tuple(updated)
        self._rebuild_indices()

    def clone(self) -> MidiClip:
        """Return an independent copy of this MidiClip."""
        return MidiClip(self._length_ticks, self._events)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, MidiClip):
            return NotImplemented
        return (
            self._length_ticks == other._length_ticks
            and self._events == other._events
        )

    def __repr__(self) -> str:
        return (
            f"MidiClip(length_ticks={self._length_ticks}, "
            f"events={list(self._events)!r})"
        )


class AudioClip:
    """Immutable audio source clip metadata referenced by placements."""

    __slots__ = ("_length_ticks", "_source_frames", "_sample_rate_hz", "_channels")

    def __init__(
        self,
        length_ticks: int,
        source_frames: int,
        sample_rate_hz: float,
        channels: int,
    ) -> None:
        length = validate_u64("length_ticks", length_ticks)
        if length == 0:
            raise TimelineError.invalid_parameter(
                "length_ticks", "audio clip length_ticks must be >= 1"
            )
        frames = validate_u64("source_frames", source_frames)
        if frames == 0:
            raise TimelineError.invalid_parameter(
                "source_frames", "audio clip source_frames must be >= 1"
            )
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_u8("channels", channels)
        if ch < 1 or ch > 8:
            raise TimelineError.invalid_parameter(
                "channels", f"channel count {ch} out of range 1..=8"
            )
        self._length_ticks = length
        self._source_frames = frames
        self._sample_rate_hz = sr
        self._channels = ch

    @classmethod
    def new(
        cls,
        length_ticks: int,
        source_frames: int,
        sample_rate_hz: float,
        channels: int,
    ) -> AudioClip:
        """Construct and validate audio source clip metadata."""
        return cls(length_ticks, source_frames, sample_rate_hz, channels)

    def length_ticks(self) -> int:
        return self._length_ticks

    def source_frames(self) -> int:
        return self._source_frames

    def sample_rate_hz(self) -> float:
        return self._sample_rate_hz

    def channels(self) -> int:
        return self._channels

    def clone(self) -> AudioClip:
        return AudioClip(
            self._length_ticks,
            self._source_frames,
            self._sample_rate_hz,
            self._channels,
        )

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, AudioClip):
            return NotImplemented
        return (
            self._length_ticks == other._length_ticks
            and self._source_frames == other._source_frames
            and self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
        )

    def __repr__(self) -> str:
        return (
            f"AudioClip(length_ticks={self._length_ticks}, "
            f"source_frames={self._source_frames}, "
            f"sample_rate_hz={self._sample_rate_hz}, channels={self._channels})"
        )


@dataclass(frozen=True, slots=True)
class AutomationPoint:
    """Normalized automation breakpoint (value in [0.0, 1.0])."""

    tick: int
    value: float

    def __post_init__(self) -> None:
        tick = validate_u64("tick", self.tick)
        value = validate_finite_range("value", self.value, 0.0, 1.0)
        object.__setattr__(self, "tick", tick)
        object.__setattr__(self, "value", value)

    @classmethod
    def new(cls, tick: int, value: float) -> AutomationPoint:
        """Validate and construct an automation breakpoint."""
        return cls(tick=tick, value=value)


class AutomationClip:
    """Validated, strictly monotonic automation clip."""

    __slots__ = ("_length_ticks", "_points", "_ticks")

    def __init__(
        self, length_ticks: int, points: Sequence[AutomationPoint]
    ) -> None:
        length = validate_u64("length_ticks", length_ticks)
        if length == 0:
            raise TimelineError.invalid_parameter(
                "length_ticks", "automation clip length_ticks must be >= 1"
            )
        if isinstance(points, (str, bytes, bytearray)) or not isinstance(
            points, Sequence
        ):
            raise TimelineError.invalid_parameter(
                "points", "points must be a sequence of AutomationPoint"
            )
        if len(points) > MAX_EVENTS_PER_CLIP:
            raise TimelineError.limit_exceeded(
                "MAX_EVENTS_PER_CLIP", len(points), MAX_EVENTS_PER_CLIP
            )

        clean: list[AutomationPoint] = []
        prev_tick: int | None = None
        for pt in points:
            if not isinstance(pt, AutomationPoint):
                raise TimelineError.invalid_parameter(
                    "points", f"expected AutomationPoint, got {type(pt).__name__}"
                )
            p = AutomationPoint.new(pt.tick, pt.value)
            if p.tick >= length:
                raise TimelineError.invalid_parameter(
                    "points",
                    f"automation point tick {p.tick} must be < length_ticks {length}",
                )
            if prev_tick is not None and p.tick <= prev_tick:
                raise TimelineError.invalid_parameter(
                    "points",
                    f"automation ticks must be strictly increasing "
                    f"({p.tick} <= {prev_tick})",
                )
            prev_tick = p.tick
            clean.append(p)

        self._length_ticks = length
        self._points: tuple[AutomationPoint, ...] = tuple(clean)
        self._ticks: tuple[int, ...] = tuple(p.tick for p in clean)

    @classmethod
    def new(
        cls, length_ticks: int, points: Sequence[AutomationPoint]
    ) -> AutomationClip:
        """Construct and validate an automation clip with strictly increasing ticks."""
        return cls(length_ticks, points)

    def length_ticks(self) -> int:
        return self._length_ticks

    def points(self) -> tuple[AutomationPoint, ...]:
        return self._points

    def clone(self) -> AutomationClip:
        return AutomationClip(self._length_ticks, self._points)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, AutomationClip):
            return NotImplemented
        return (
            self._length_ticks == other._length_ticks
            and self._points == other._points
        )

    def __repr__(self) -> str:
        return (
            f"AutomationClip(length_ticks={self._length_ticks}, "
            f"points={list(self._points)!r})"
        )


@dataclass(frozen=True, slots=True)
class ClipSourceKind:
    """Typed immutable source clip payload."""

    tag: str
    clip: MidiClip | AudioClip | AutomationClip

    def __post_init__(self) -> None:
        if self.tag == "Midi":
            if not isinstance(self.clip, MidiClip):
                raise TimelineError.invalid_parameter(
                    "kind", "Midi payload must be MidiClip"
                )
        elif self.tag == "Audio":
            if not isinstance(self.clip, AudioClip):
                raise TimelineError.invalid_parameter(
                    "kind", "Audio payload must be AudioClip"
                )
        elif self.tag == "Automation":
            if not isinstance(self.clip, AutomationClip):
                raise TimelineError.invalid_parameter(
                    "kind", "Automation payload must be AutomationClip"
                )
        else:
            raise TimelineError.invalid_parameter(
                "tag", f"unknown ClipSourceKind tag: {self.tag}"
            )

    @classmethod
    def Midi(cls, clip: MidiClip) -> ClipSourceKind:  # noqa: N802
        return cls("Midi", clip)

    @classmethod
    def Audio(cls, clip: AudioClip) -> ClipSourceKind:  # noqa: N802
        return cls("Audio", clip)

    @classmethod
    def Automation(cls, clip: AutomationClip) -> ClipSourceKind:  # noqa: N802
        return cls("Automation", clip)

    def length_ticks(self) -> int:
        """Total length of the underlying source buffer in ticks."""
        return self.clip.length_ticks()

    def clone(self) -> ClipSourceKind:
        return ClipSourceKind(self.tag, self.clip.clone())


@dataclass(frozen=True, slots=True)
class ClipSource:
    """Immutable source clip registered in a Timeline."""

    id: int
    kind: ClipSourceKind


@dataclass(frozen=True, slots=True)
class ClipInstance:
    """Non-destructive placement of a ClipSource on a track."""

    clip_id: int
    source_id: int
    timeline_start_tick: int
    timeline_duration_ticks: int
    source_offset_ticks: int
    loop_enabled: bool
    loop_start_tick: int
    loop_length_ticks: int
    gain: float
    muted: bool

    def __post_init__(self) -> None:
        clip_id = validate_u64("clip_id", self.clip_id)
        source_id = validate_u64("source_id", self.source_id)
        start = validate_u64("timeline_start_tick", self.timeline_start_tick)
        dur = validate_u64("timeline_duration_ticks", self.timeline_duration_ticks)
        src_off = validate_u64("source_offset_ticks", self.source_offset_ticks)
        if not isinstance(self.loop_enabled, bool):
            raise TimelineError.invalid_parameter(
                "loop_enabled", "loop_enabled must be bool"
            )
        loop_start = validate_u64("loop_start_tick", self.loop_start_tick)
        loop_len = validate_u64("loop_length_ticks", self.loop_length_ticks)
        gain = ClipInstance.validate_gain(self.gain)
        if not isinstance(self.muted, bool):
            raise TimelineError.invalid_parameter("muted", "muted must be bool")

        object.__setattr__(self, "clip_id", clip_id)
        object.__setattr__(self, "source_id", source_id)
        object.__setattr__(self, "timeline_start_tick", start)
        object.__setattr__(self, "timeline_duration_ticks", dur)
        object.__setattr__(self, "source_offset_ticks", src_off)
        object.__setattr__(self, "loop_start_tick", loop_start)
        object.__setattr__(self, "loop_length_ticks", loop_len)
        object.__setattr__(self, "gain", gain)

    def timeline_end_tick(self) -> int:
        """Exclusive end tick on the timeline."""
        return checked_add_u64(
            self.timeline_start_tick,
            self.timeline_duration_ticks,
            "ClipInstance::timeline_end_tick",
        )

    @staticmethod
    def validate_gain(gain: float) -> float:
        """Validate gain into [0.0, MAX_CLIP_GAIN] and canonicalize."""
        return validate_finite_range("gain", gain, 0.0, MAX_CLIP_GAIN)

    def map_timeline_tick_to_source(
        self, timeline_tick: int, source_length_ticks: int
    ) -> int | None:
        """Map a timeline tick inside the clip to the corresponding source tick."""
        t = validate_u64("timeline_tick", timeline_tick)
        src_len = validate_u64("source_length_ticks", source_length_ticks)
        end = self.timeline_end_tick()
        if t < self.timeline_start_tick or t >= end:
            return None
        rel = t - self.timeline_start_tick
        raw_src = checked_add_u64(
            self.source_offset_ticks,
            rel,
            "ClipInstance::map_timeline_tick_to_source",
        )
        if self.loop_enabled:
            if self.loop_length_ticks == 0:
                raise TimelineError.invalid_parameter(
                    "loop_length_ticks", "clip loop_length_ticks must be >= 1"
                )
            loop_end = checked_add_u64(
                self.loop_start_tick,
                self.loop_length_ticks,
                "ClipInstance loop_end",
            )
            if loop_end > src_len:
                raise TimelineError.invalid_parameter(
                    "loop_length_ticks", "clip loop region exceeds source length"
                )
            if raw_src < self.loop_start_tick:
                return raw_src
            into_loop = (raw_src - self.loop_start_tick) % self.loop_length_ticks
            return self.loop_start_tick + into_loop
        if raw_src < src_len:
            return raw_src
        return None


def split_clip_bounds(
    clip_start: int,
    clip_duration: int,
    source_offset: int,
    split_tick: int,
) -> tuple[int, int]:
    """Compute non-destructive clip split geometry (Warrant-bound kernel).

    Returns ``(left_duration, right_source_offset)`` without mutating buffers.
    """
    c_start = validate_u64("clip_start", clip_start)
    c_dur = validate_u64("clip_duration", clip_duration)
    s_off = validate_u64("source_offset", source_offset)
    s_tick = validate_u64("split_tick", split_tick)

    if c_dur == 0:
        raise TimelineError.invalid_parameter(
            "clip_duration", "clip_duration must be >= 1"
        )
    clip_end = checked_add_u64(c_start, c_dur, "split_clip_bounds clip_end")
    if s_tick <= c_start or s_tick >= clip_end:
        raise TimelineError.invalid_parameter(
            "split_tick",
            f"split_tick {s_tick} must lie strictly inside ({c_start}, {clip_end})",
        )
    left_duration = s_tick - c_start
    right_source_offset = checked_add_u64(
        s_off, left_duration, "split_clip_bounds right_source_offset"
    )
    return (left_duration, right_source_offset)
