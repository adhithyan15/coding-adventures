"""Multi-track non-destructive DAW arrangement timeline and block scheduler."""

from __future__ import annotations

import math
from bisect import bisect_left, bisect_right
from dataclasses import dataclass, replace
from enum import Enum
from typing import overload

from daw_timeline.clip import (
    AudioClip,
    AutomationClip,
    ClipInstance,
    ClipSource,
    ClipSourceKind,
    MidiClip,
    NoteEvent,
    split_clip_bounds,
)
from daw_timeline.error import (
    MAX_CLIPS,
    MAX_SCHEDULED_EVENTS,
    MAX_TRACK_NAME_LEN,
    MAX_TRACKS,
    U64_BOUND_F64,
    U64_MAX,
    TimelineError,
    checked_add_u64,
    round_half_away,
    try_u64,
    validate_block_frames,
    validate_i64,
    validate_u64,
)
from daw_timeline.transport import Transport, TransportState, VibhagMarker


class TrackKind(Enum):
    """Track domain kind."""

    AUDIO = "Audio"
    MIDI = "Midi"
    INSTRUMENT = "Instrument"
    AUTOMATION = "Automation"

    Audio = AUDIO
    Midi = MIDI
    Instrument = INSTRUMENT
    Automation = AUTOMATION

    def accepts(self, source: ClipSourceKind) -> bool:
        if self == TrackKind.AUDIO:
            return source.tag == "Audio"
        if self in (TrackKind.MIDI, TrackKind.INSTRUMENT):
            return source.tag == "Midi"
        return source.tag == "Automation"


class PlacementPolicy(Enum):
    """Per-track clip overlap policy."""

    NON_OVERLAPPING = "NonOverlapping"
    LAYERED = "Layered"

    NonOverlapping = NON_OVERLAPPING
    Layered = LAYERED


class Track:
    """Single arrangement track owning non-destructive ClipInstance placements."""

    __slots__ = ("id", "name", "kind", "muted", "solo", "policy", "_clips")

    def __init__(
        self,
        track_id: int,
        name: str,
        kind: TrackKind,
        policy: PlacementPolicy,
        muted: bool = False,
        solo: bool = False,
        clips: list[ClipInstance] | None = None,
    ) -> None:
        self.id = track_id
        self.name = name
        self.kind = kind
        self.muted = muted
        self.solo = solo
        self.policy = policy
        self._clips: list[ClipInstance] = list(clips) if clips else []

    def clips(self) -> tuple[ClipInstance, ...]:
        """Read-only view of clip placements on this track."""
        return tuple(self._clips)

    def clone(self) -> Track:
        return Track(
            self.id,
            self.name,
            self.kind,
            self.policy,
            self.muted,
            self.solo,
            self._clips,
        )

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Track):
            return NotImplemented
        return (
            self.id == other.id
            and self.name == other.name
            and self.kind == other.kind
            and self.muted == other.muted
            and self.solo == other.solo
            and self.policy == other.policy
            and self._clips == other._clips
        )


class ScheduledEventKind:
    """Base class / namespace for sample-accurate event payloads."""

    NoteOn: type[NoteOn]
    NoteOff: type[NoteOff]
    AutomationValue: type[AutomationValue]
    AudioSlice: type[AudioSlice]
    LoopWrap: type[LoopWrap]
    TalaMarker: type[TalaMarker]


@dataclass(frozen=True, slots=True)
class NoteOn(ScheduledEventKind):
    """Piano-roll / MPE note onset."""

    channel: int
    note: int
    velocity: int
    pitch_bend_cents: float
    timbre: float
    pressure: float


@dataclass(frozen=True, slots=True)
class NoteOff(ScheduledEventKind):
    """Piano-roll note release."""

    channel: int
    note: int


@dataclass(frozen=True, slots=True)
class AutomationValue(ScheduledEventKind):
    """Automation breakpoint control value."""

    value: float


@dataclass(frozen=True, slots=True)
class AudioSlice(ScheduledEventKind):
    """Audio source playback slice."""

    source_id: int
    source_start_frame: int
    frame_count: int
    gain: float


@dataclass(frozen=True, slots=True)
class LoopWrap(ScheduledEventKind):
    """Transport cycle/loop boundary wrap (from_tick -> to_tick)."""

    from_tick: int
    to_tick: int


@dataclass(frozen=True, slots=True)
class TalaMarker(ScheduledEventKind):
    """Indian Tala subdivision marker (Sam / Tali / Khali)."""

    avartan: int
    matra: int
    vibhag: int
    marker: VibhagMarker


ScheduledEventKind.NoteOn = NoteOn
ScheduledEventKind.NoteOff = NoteOff
ScheduledEventKind.AutomationValue = AutomationValue
ScheduledEventKind.AudioSlice = AudioSlice
ScheduledEventKind.LoopWrap = LoopWrap
ScheduledEventKind.TalaMarker = TalaMarker


def _kind_priority(kind: ScheduledEventKind) -> int:
    if isinstance(kind, NoteOff):
        return 0
    if isinstance(kind, TalaMarker):
        return 1
    if isinstance(kind, AutomationValue):
        return 2
    if isinstance(kind, AudioSlice):
        return 3
    if isinstance(kind, NoteOn):
        return 4
    return 5  # LoopWrap


@dataclass(frozen=True, slots=True)
class ScheduledEvent:
    """Sample-accurate event emitted during block scheduling."""

    sample_offset: int
    track_id: int
    clip_id: int
    tick: int
    kind: ScheduledEventKind

    @classmethod
    def default(cls) -> ScheduledEvent:
        """Placeholder event for pre-allocated caller buffers."""
        return cls(0, 0, 0, 0, NoteOff(0, 0))


class Timeline:
    """Multi-track arrangement timeline and sample-accurate real-time scheduler."""

    __slots__ = (
        "transport",
        "_tracks",
        "_sources",
        "_next_track_id",
        "_next_source_id",
        "_next_clip_id",
        "_emit_tala_markers",
    )

    def __init__(
        self, ppqn: int, sample_rate_hz: float, initial_bpm: float
    ) -> None:
        self.transport = Transport.new(ppqn, sample_rate_hz, initial_bpm)
        self._tracks: list[Track] = []
        self._sources: list[ClipSource] = []
        self._next_track_id = 1
        self._next_source_id = 1
        self._next_clip_id = 1
        self._emit_tala_markers = False

    @classmethod
    def new(
        cls, ppqn: int, sample_rate_hz: float, initial_bpm: float
    ) -> Timeline:
        """Construct an empty Timeline with validated transport defaults."""
        return cls(ppqn, sample_rate_hz, initial_bpm)

    def set_emit_tala_markers(self, enabled: bool) -> None:
        """Enable or disable emission of TalaMarker events on vibhag/Sam boundaries."""
        if not isinstance(enabled, bool):
            raise TimelineError.invalid_parameter("enabled", "enabled must be bool")
        self._emit_tala_markers = enabled

    def tracks(self) -> tuple[Track, ...]:
        """Read-only view of tracks."""
        return tuple(self._tracks)

    def sources(self) -> tuple[ClipSource, ...]:
        """Read-only view of immutable source clips."""
        return tuple(self._sources)

    def total_clips(self) -> int:
        """Total clip placements across all tracks."""
        return sum(len(t._clips) for t in self._tracks)

    def _find_track_idx(self, track_id: int) -> int:
        tid = validate_u64("track_id", track_id)
        for idx, t in enumerate(self._tracks):
            if t.id == tid:
                return idx
        raise TimelineError.not_found("track", tid)

    @staticmethod
    def _find_clip_idx(track: Track, clip_id: int) -> int:
        cid = validate_u64("clip_id", clip_id)
        for idx, c in enumerate(track._clips):
            if c.clip_id == cid:
                return idx
        raise TimelineError.not_found("clip", cid)

    def add_track(
        self, name: str, kind: TrackKind, policy: PlacementPolicy
    ) -> int:
        """Add a track bounded by MAX_TRACKS and MAX_TRACK_NAME_LEN."""
        if len(self._tracks) >= MAX_TRACKS:
            raise TimelineError.limit_exceeded(
                "MAX_TRACKS", len(self._tracks) + 1, MAX_TRACKS
            )
        if not isinstance(name, str):
            raise TimelineError.invalid_parameter("name", "track name must be str")
        name_len = len(name.encode("utf-8"))
        if name_len == 0 or name_len > MAX_TRACK_NAME_LEN:
            raise TimelineError.invalid_parameter(
                "name",
                f"track name byte length {name_len} out of range "
                f"1..={MAX_TRACK_NAME_LEN}",
            )
        if not isinstance(kind, TrackKind):
            raise TimelineError.invalid_parameter(
                "kind", f"expected TrackKind, got {type(kind).__name__}"
            )
        if not isinstance(policy, PlacementPolicy):
            raise TimelineError.invalid_parameter(
                "policy", f"expected PlacementPolicy, got {type(policy).__name__}"
            )
        track_id = self._next_track_id
        self._next_track_id = checked_add_u64(
            self._next_track_id, 1, "Timeline::add_track id"
        )
        self._tracks.append(Track(track_id, name, kind, policy))
        return track_id

    def set_track_mute(self, track_id: int, muted: bool) -> None:
        """Set track mute state."""
        if not isinstance(muted, bool):
            raise TimelineError.invalid_parameter("muted", "muted must be bool")
        idx = self._find_track_idx(track_id)
        self._tracks[idx].muted = muted

    def set_track_solo(self, track_id: int, solo: bool) -> None:
        """Set track solo state."""
        if not isinstance(solo, bool):
            raise TimelineError.invalid_parameter("solo", "solo must be bool")
        idx = self._find_track_idx(track_id)
        self._tracks[idx].solo = solo

    def is_track_audible(self, track_id: int) -> bool:
        """Determine whether track_id is audible under DAW solo-in-place rules."""
        any_solo = any(t.solo for t in self._tracks)
        idx = self._find_track_idx(track_id)
        return self._track_audible_flag(self._tracks[idx], any_solo)

    @staticmethod
    def _track_audible_flag(track: Track, any_solo: bool) -> bool:
        if any_solo:
            return track.solo and not track.muted
        return not track.muted

    def register_source(self, kind: ClipSourceKind) -> int:
        """Register an immutable source clip in the timeline pool."""
        if len(self._sources) >= MAX_CLIPS:
            raise TimelineError.limit_exceeded(
                "MAX_CLIPS", len(self._sources) + 1, MAX_CLIPS
            )
        if not isinstance(kind, ClipSourceKind):
            raise TimelineError.invalid_parameter(
                "kind", f"expected ClipSourceKind, got {type(kind).__name__}"
            )
        if kind.tag == "Midi":
            assert isinstance(kind.clip, MidiClip)
            validated_kind = ClipSourceKind.Midi(
                MidiClip.new(kind.clip.length_ticks(), kind.clip.events())
            )
        elif kind.tag == "Audio":
            assert isinstance(kind.clip, AudioClip)
            validated_kind = ClipSourceKind.Audio(
                AudioClip.new(
                    kind.clip.length_ticks(),
                    kind.clip.source_frames(),
                    kind.clip.sample_rate_hz(),
                    kind.clip.channels(),
                )
            )
        else:
            assert isinstance(kind.clip, AutomationClip)
            validated_kind = ClipSourceKind.Automation(
                AutomationClip.new(kind.clip.length_ticks(), kind.clip.points())
            )

        src_id = self._next_source_id
        self._next_source_id = checked_add_u64(
            self._next_source_id, 1, "Timeline::register_source id"
        )
        self._sources.append(ClipSource(id=src_id, kind=validated_kind))
        return src_id

    def get_source(self, source_id: int) -> ClipSource | None:
        """Look up an immutable source clip by ID."""
        sid = validate_u64("source_id", source_id)
        for s in self._sources:
            if s.id == sid:
                return s
        return None

    def place_clip(
        self,
        track_id: int,
        source_id: int,
        timeline_start_tick: int,
        timeline_duration_ticks: int,
        source_offset_ticks: int,
        gain: float,
    ) -> int:
        """Place a non-destructive clip instance onto track_id."""
        total = self.total_clips()
        if total >= MAX_CLIPS:
            raise TimelineError.limit_exceeded("MAX_CLIPS", total + 1, MAX_CLIPS)

        tl_start = validate_u64("timeline_start_tick", timeline_start_tick)
        tl_dur = validate_u64("timeline_duration_ticks", timeline_duration_ticks)
        src_off = validate_u64("source_offset_ticks", source_offset_ticks)

        if tl_dur == 0:
            raise TimelineError.invalid_parameter(
                "timeline_duration_ticks", "clip placement duration must be >= 1"
            )
        new_end = checked_add_u64(tl_start, tl_dur, "Timeline::place_clip end_tick")
        clean_gain = ClipInstance.validate_gain(gain)

        sid = validate_u64("source_id", source_id)
        src = self.get_source(sid)
        if src is None:
            raise TimelineError.not_found("source", sid)
        src_len = src.kind.length_ticks()
        if src_off >= src_len:
            raise TimelineError.invalid_parameter(
                "source_offset_ticks",
                f"source_offset_ticks {src_off} must be < source length {src_len}",
            )

        track_idx = self._find_track_idx(track_id)
        track = self._tracks[track_idx]
        if not track.kind.accepts(src.kind):
            raise TimelineError.invalid_parameter(
                "source_id", "source clip kind does not match track kind"
            )

        if track.policy == PlacementPolicy.NON_OVERLAPPING:
            for existing in track._clips:
                ex_end = existing.timeline_end_tick()
                if tl_start < ex_end and existing.timeline_start_tick < new_end:
                    raise TimelineError.overlap("place_clip on NonOverlapping track")

        clip_id = self._next_clip_id
        self._next_clip_id = checked_add_u64(
            self._next_clip_id, 1, "Timeline::place_clip id"
        )
        track._clips.append(
            ClipInstance(
                clip_id=clip_id,
                source_id=sid,
                timeline_start_tick=tl_start,
                timeline_duration_ticks=tl_dur,
                source_offset_ticks=src_off,
                loop_enabled=False,
                loop_start_tick=0,
                loop_length_ticks=src_len,
                gain=clean_gain,
                muted=False,
            )
        )
        return clip_id

    def split_clip(
        self, track_id: int, clip_id: int, split_tick: int
    ) -> tuple[int, int]:
        """Non-destructively split clip_id at split_tick into (left_id, right_id)."""
        total = self.total_clips()
        if total >= MAX_CLIPS:
            raise TimelineError.limit_exceeded("MAX_CLIPS", total + 1, MAX_CLIPS)

        track_idx = self._find_track_idx(track_id)
        track = self._tracks[track_idx]
        clip_idx = self._find_clip_idx(track, clip_id)
        orig = track._clips[clip_idx]

        src = self.get_source(orig.source_id)
        if src is None:
            raise TimelineError.not_found("source", orig.source_id)
        src_len = src.kind.length_ticks()

        left_duration, raw_right_offset = split_clip_bounds(
            orig.timeline_start_tick,
            orig.timeline_duration_ticks,
            orig.source_offset_ticks,
            split_tick,
        )
        right_duration = orig.timeline_duration_ticks - left_duration
        if (
            orig.loop_enabled
            and orig.loop_length_ticks > 0
            and raw_right_offset >= orig.loop_start_tick
        ):
            right_offset = orig.loop_start_tick + (
                (raw_right_offset - orig.loop_start_tick) % orig.loop_length_ticks
            )
        else:
            if not orig.loop_enabled and raw_right_offset >= src_len:
                raise TimelineError.invalid_parameter(
                    "split_tick",
                    f"non-looped split produces right source_offset_ticks "
                    f"{raw_right_offset} >= source length {src_len}",
                )
            right_offset = raw_right_offset

        right_id = self._next_clip_id
        self._next_clip_id = checked_add_u64(
            self._next_clip_id, 1, "Timeline::split_clip id"
        )

        track._clips[clip_idx] = replace(orig, timeline_duration_ticks=left_duration)
        track._clips.insert(
            clip_idx + 1,
            ClipInstance(
                clip_id=right_id,
                source_id=orig.source_id,
                timeline_start_tick=split_tick,
                timeline_duration_ticks=right_duration,
                source_offset_ticks=right_offset,
                loop_enabled=orig.loop_enabled,
                loop_start_tick=orig.loop_start_tick,
                loop_length_ticks=orig.loop_length_ticks,
                gain=orig.gain,
                muted=orig.muted,
            ),
        )
        return (orig.clip_id, right_id)

    def trim_clip(
        self,
        track_id: int,
        clip_id: int,
        new_start_tick: int,
        new_duration_ticks: int,
    ) -> None:
        """Non-destructively trim clip_id to [new_start_tick, new_start + new_dur)."""
        n_start = validate_u64("new_start_tick", new_start_tick)
        n_dur = validate_u64("new_duration_ticks", new_duration_ticks)
        if n_dur == 0:
            raise TimelineError.invalid_parameter(
                "new_duration_ticks", "trimmed clip duration must be >= 1"
            )
        new_end = checked_add_u64(n_start, n_dur, "Timeline::trim_clip end_tick")

        track_idx = self._find_track_idx(track_id)
        track = self._tracks[track_idx]
        clip_idx = self._find_clip_idx(track, clip_id)
        orig = track._clips[clip_idx]

        src = self.get_source(orig.source_id)
        if src is None:
            raise TimelineError.not_found("source", orig.source_id)
        src_len = src.kind.length_ticks()

        if n_start >= orig.timeline_start_tick:
            delta = n_start - orig.timeline_start_tick
            raw = checked_add_u64(
                orig.source_offset_ticks, delta, "Timeline::trim_clip source_offset"
            )
            if (
                orig.loop_enabled
                and orig.loop_length_ticks > 0
                and raw >= orig.loop_start_tick
            ):
                new_source_offset = orig.loop_start_tick + (
                    (raw - orig.loop_start_tick) % orig.loop_length_ticks
                )
            elif raw < src_len:
                new_source_offset = raw
            else:
                raise TimelineError.invalid_parameter(
                    "new_start_tick",
                    "trim start advances past source clip length",
                )
        else:
            delta = orig.timeline_start_tick - n_start
            if delta > orig.source_offset_ticks:
                raise TimelineError.invalid_parameter(
                    "new_start_tick",
                    "cannot trim start earlier than source offset 0",
                )
            new_source_offset = orig.source_offset_ticks - delta

        if track.policy == PlacementPolicy.NON_OVERLAPPING:
            for idx, existing in enumerate(track._clips):
                if idx == clip_idx:
                    continue
                ex_end = existing.timeline_end_tick()
                if n_start < ex_end and existing.timeline_start_tick < new_end:
                    raise TimelineError.overlap("trim_clip on NonOverlapping track")

        track._clips[clip_idx] = replace(
            orig,
            timeline_start_tick=n_start,
            timeline_duration_ticks=n_dur,
            source_offset_ticks=new_source_offset,
        )

    def slip_clip(
        self, track_id: int, clip_id: int, delta_ticks: int
    ) -> None:
        """Non-destructively slip clip content without changing timeline placement."""
        delta = validate_i64("delta_ticks", delta_ticks)
        track_idx = self._find_track_idx(track_id)
        track = self._tracks[track_idx]
        clip_idx = self._find_clip_idx(track, clip_id)
        orig = track._clips[clip_idx]

        src = self.get_source(orig.source_id)
        if src is None:
            raise TimelineError.not_found("source", orig.source_id)
        src_len = src.kind.length_ticks()

        shifted = orig.source_offset_ticks + delta
        if shifted < 0:
            raise TimelineError.invalid_parameter(
                "delta_ticks", "slip_clip would move source_offset_ticks below 0"
            )
        new_offset = try_u64(shifted, "Timeline::slip_clip new_offset")
        if new_offset >= src_len:
            raise TimelineError.invalid_parameter(
                "delta_ticks",
                f"slip_clip new source_offset_ticks {new_offset} must be "
                f"< source length {src_len}",
            )

        track._clips[clip_idx] = replace(orig, source_offset_ticks=new_offset)

    def set_clip_loop(
        self,
        track_id: int,
        clip_id: int,
        enabled: bool,
        loop_start_tick: int,
        loop_length_ticks: int,
    ) -> None:
        """Enable or configure non-destructive clip-level looping."""
        if not isinstance(enabled, bool):
            raise TimelineError.invalid_parameter("enabled", "enabled must be bool")
        l_start = validate_u64("loop_start_tick", loop_start_tick)
        l_len = validate_u64("loop_length_ticks", loop_length_ticks)

        track_idx = self._find_track_idx(track_id)
        track = self._tracks[track_idx]
        clip_idx = self._find_clip_idx(track, clip_id)
        orig = track._clips[clip_idx]

        src = self.get_source(orig.source_id)
        if src is None:
            raise TimelineError.not_found("source", orig.source_id)
        src_len = src.kind.length_ticks()

        if enabled:
            if l_len == 0:
                raise TimelineError.invalid_parameter(
                    "loop_length_ticks", "clip loop_length_ticks must be >= 1"
                )
            loop_end = checked_add_u64(
                l_start, l_len, "Timeline::set_clip_loop loop_end"
            )
            if loop_end > src_len:
                raise TimelineError.invalid_parameter(
                    "loop_length_ticks",
                    f"clip loop end {loop_end} exceeds source length {src_len}",
                )

        track._clips[clip_idx] = replace(
            orig,
            loop_enabled=enabled,
            loop_start_tick=l_start,
            loop_length_ticks=l_len,
        )

    @overload
    def schedule_block(
        self, block_frames: int, out_events: None = None
    ) -> list[ScheduledEvent]: ...

    @overload
    def schedule_block(
        self, block_frames: int, out_events: list[ScheduledEvent]
    ) -> int: ...

    def schedule_block(
        self,
        block_frames: int,
        out_events: list[ScheduledEvent] | None = None,
    ) -> int | list[ScheduledEvent]:
        """Sample-accurate, transactional block scheduler.

        When ``out_events`` is provided, writes events into ``out_events[0:n]``
        and returns ``n`` (raising ``BUFFER_TOO_SMALL`` without mutating
        ``transport`` or ``out_events`` if capacity is insufficient).
        When ``out_events`` is ``None``, returns a ``list[ScheduledEvent]``
        bounded by ``MAX_SCHEDULED_EVENTS``.
        """
        frames = validate_block_frames(block_frames)
        capacity: int | None = None
        if out_events is not None:
            if not isinstance(out_events, list):
                raise TimelineError.invalid_parameter(
                    "out_events", "out_events must be a list when provided"
                )
            capacity = len(out_events)

        if self.transport.state() not in (
            TransportState.PLAYING,
            TransportState.RECORDING,
        ):
            return 0 if out_events is not None else []

        sr = self.transport.sample_rate_hz()
        ppqn = float(self.transport.ppqn())
        tempo_map = self.transport.tempo_map()
        const_ticks_per_frame: float | None = (
            (tempo_map._points[0].bpm / 60.0) * ppqn / sr
            if len(tempo_map._points) == 1
            else None
        )
        loop_enabled = self.transport.loop_enabled()
        loop_start = self.transport.loop_start_tick()
        loop_end = self.transport.loop_end_tick()
        if loop_enabled:
            if loop_start >= loop_end:
                raise TimelineError.invalid_parameter(
                    "loop_end_tick", "loop_start_tick must be < loop_end_tick"
                )
            loop_len = loop_end - loop_start
        else:
            loop_len = 0

        cur_tick = self.transport.position_ticks()
        cur_phase = self.transport.sub_tick_phase()
        cur_samples = self.transport.position_samples()
        events: list[ScheduledEvent] = []
        epoch_start = 0
        any_solo = any(t.solo for t in self._tracks)
        loop_end_opt = loop_end if loop_enabled else None
        source_by_id = {s.id: s for s in self._sources}
        audible_clips: list[tuple[Track, ClipInstance, int, ClipSource]] = []
        has_audio_clips = False
        for track in self._tracks:
            if not self._track_audible_flag(track, any_solo):
                continue
            for clip in track._clips:
                if clip.muted:
                    continue
                src = source_by_id.get(clip.source_id)
                if src is None:
                    continue
                clip_end = clip.timeline_end_tick()
                if track.kind == TrackKind.AUDIO and src.kind.tag == "Audio":
                    has_audio_clips = True
                audible_clips.append((track, clip, clip_end, src))
        clip_next_tick: list[int] = [
            clip.timeline_start_tick
            if src.kind.tag in ("Midi", "Automation")
            else 0
            for _, clip, _, src in audible_clips
        ]
        global_next_tick: list[int] = [0]
        last_lo_tick: list[int] = [0]
        emit_tala = self._emit_tala_markers

        for f in range(frames):
            sample_offset = f
            remaining_frames = frames - f
            skip_audio_at_tick: int | None = None

            if (
                has_audio_clips
                and f == 0
                and not (loop_enabled and cur_tick >= loop_end)
            ):
                self._emit_audio_slices_at_tick(
                    sample_offset,
                    cur_tick,
                    remaining_frames,
                    loop_end_opt,
                    any_solo,
                    events,
                    capacity,
                    source_by_id,
                )
                skip_audio_at_tick = cur_tick

            if loop_enabled and cur_tick >= loop_end:
                overshoot = cur_tick - loop_end
                wrapped = loop_start + (overshoot % loop_len)
                self._emit_loop_wrap_note_offs(
                    sample_offset,
                    loop_end,
                    any_solo,
                    events,
                    capacity,
                    source_by_id,
                )
                self._push_event(
                    events,
                    capacity,
                    ScheduledEvent(
                        sample_offset=sample_offset,
                        track_id=0,
                        clip_id=0,
                        tick=loop_end,
                        kind=LoopWrap(from_tick=loop_end, to_tick=wrapped),
                    ),
                )
                self._sort_epoch(events, epoch_start)
                epoch_start = len(events)
                cur_tick = wrapped
                if has_audio_clips:
                    self._emit_audio_slices_at_tick(
                        sample_offset,
                        cur_tick,
                        remaining_frames,
                        loop_end_opt,
                        any_solo,
                        events,
                        capacity,
                        source_by_id,
                    )
                skip_audio_at_tick = cur_tick

            if const_ticks_per_frame is not None:
                ticks_per_frame = const_ticks_per_frame
            else:
                bpm = tempo_map.tempo_at_tick(cur_tick)
                ticks_per_frame = (bpm / 60.0) * ppqn / sr
            step_ticks, next_phase = self._advance_frame_phase(
                cur_phase, ticks_per_frame
            )
            lo_tick = self._cursor_unemitted(cur_tick, cur_phase)

            if loop_enabled:
                dist_to_end = loop_end - cur_tick
                crosses = step_ticks > dist_to_end or (
                    step_ticks == dist_to_end and next_phase > 0.0
                )
                if not crosses:
                    next_tick = checked_add_u64(
                        cur_tick, step_ticks, "schedule_block next_tick"
                    )
                    hi_tick = self._cursor_unemitted(next_tick, next_phase)
                    if lo_tick < hi_tick:
                        self._emit_tick_range(
                            sample_offset,
                            lo_tick,
                            hi_tick,
                            remaining_frames,
                            loop_end_opt,
                            skip_audio_at_tick,
                            any_solo,
                            events,
                            capacity,
                            audible_clips,
                            source_by_id,
                            clip_next_tick,
                            global_next_tick,
                            last_lo_tick,
                        )
                    cur_tick = next_tick
                    cur_phase = next_phase
                else:
                    if lo_tick < loop_end:
                        self._emit_tick_range(
                            sample_offset,
                            lo_tick,
                            loop_end,
                            remaining_frames,
                            loop_end_opt,
                            skip_audio_at_tick,
                            any_solo,
                            events,
                            capacity,
                            audible_clips,
                            source_by_id,
                            clip_next_tick,
                            global_next_tick,
                            last_lo_tick,
                        )

                    overshoot_ticks = step_ticks - dist_to_end
                    full_wraps = overshoot_ticks // loop_len
                    rem_in_loop = overshoot_ticks % loop_len

                    self._emit_loop_wrap_note_offs(
                        sample_offset,
                        loop_end,
                        any_solo,
                        events,
                        capacity,
                        source_by_id,
                    )
                    self._push_event(
                        events,
                        capacity,
                        ScheduledEvent(
                            sample_offset=sample_offset,
                            track_id=0,
                            clip_id=0,
                            tick=loop_end,
                            kind=LoopWrap(from_tick=loop_end, to_tick=loop_start),
                        ),
                    )
                    self._sort_epoch(events, epoch_start)
                    epoch_start = len(events)

                    for _ in range(full_wraps):
                        if has_audio_clips:
                            self._emit_audio_slices_at_tick(
                                sample_offset,
                                loop_start,
                                remaining_frames,
                                loop_end_opt,
                                any_solo,
                                events,
                                capacity,
                                source_by_id,
                            )
                        self._emit_tick_range(
                            sample_offset,
                            loop_start,
                            loop_end,
                            remaining_frames,
                            loop_end_opt,
                            loop_start,
                            any_solo,
                            events,
                            capacity,
                            audible_clips,
                            source_by_id,
                            clip_next_tick,
                            global_next_tick,
                            last_lo_tick,
                        )
                        self._emit_loop_wrap_note_offs(
                            sample_offset,
                            loop_end,
                            any_solo,
                            events,
                            capacity,
                            source_by_id,
                        )
                        self._push_event(
                            events,
                            capacity,
                            ScheduledEvent(
                                sample_offset=sample_offset,
                                track_id=0,
                                clip_id=0,
                                tick=loop_end,
                                kind=LoopWrap(
                                    from_tick=loop_end, to_tick=loop_start
                                ),
                            ),
                        )
                        self._sort_epoch(events, epoch_start)
                        epoch_start = len(events)

                    tail_tick = loop_start + rem_in_loop
                    tail_hi = self._cursor_unemitted(tail_tick, next_phase)
                    if has_audio_clips:
                        self._emit_audio_slices_at_tick(
                            sample_offset,
                            loop_start,
                            remaining_frames,
                            loop_end_opt,
                            any_solo,
                            events,
                            capacity,
                            source_by_id,
                        )
                    if loop_start < tail_hi:
                        self._emit_tick_range(
                            sample_offset,
                            loop_start,
                            tail_hi,
                            remaining_frames,
                            loop_end_opt,
                            loop_start,
                            any_solo,
                            events,
                            capacity,
                            audible_clips,
                            source_by_id,
                            clip_next_tick,
                            global_next_tick,
                            last_lo_tick,
                        )
                    cur_tick = tail_tick
                    cur_phase = next_phase
            else:
                next_tick = checked_add_u64(
                    cur_tick, step_ticks, "schedule_block next_tick"
                )
                hi_tick = self._cursor_unemitted(next_tick, next_phase)
                if lo_tick < hi_tick and (
                    emit_tala
                    or (
                        audible_clips
                        and (
                            hi_tick > global_next_tick[0]
                            or lo_tick < last_lo_tick[0]
                        )
                    )
                ):
                    self._emit_tick_range(
                        sample_offset,
                        lo_tick,
                        hi_tick,
                        remaining_frames,
                        None,
                        skip_audio_at_tick,
                        any_solo,
                        events,
                        capacity,
                        audible_clips,
                        source_by_id,
                        clip_next_tick,
                        global_next_tick,
                        last_lo_tick,
                    )
                cur_tick = next_tick
                cur_phase = next_phase

            cur_samples = checked_add_u64(
                cur_samples, 1, "Timeline::schedule_block samples"
            )

        self._sort_epoch(events, epoch_start)

        # Commit transport state and caller buffer ONLY after all events succeeded.
        self.transport._commit_cursor(cur_tick, cur_phase, cur_samples)
        if out_events is not None:
            for idx, ev in enumerate(events):
                out_events[idx] = ev
            return len(events)
        return events

    @overload
    def advance_block(
        self, block_frames: int, out_events: None = None
    ) -> list[ScheduledEvent]: ...

    @overload
    def advance_block(
        self, block_frames: int, out_events: list[ScheduledEvent]
    ) -> int: ...

    def advance_block(
        self,
        block_frames: int,
        out_events: list[ScheduledEvent] | None = None,
    ) -> int | list[ScheduledEvent]:
        """Convenience alias for schedule_block."""
        return self.schedule_block(block_frames, out_events)  # type: ignore[call-overload]

    @staticmethod
    def _cursor_unemitted(tick: int, phase: float) -> int:
        if phase == 0.0:
            return tick
        return checked_add_u64(tick, 1, "schedule_block cursor_unemitted")

    @staticmethod
    def _advance_frame_phase(
        cur_phase: float, ticks_per_frame: float
    ) -> tuple[int, float]:
        total = cur_phase + ticks_per_frame
        whole_f = math.floor(total)
        if not math.isfinite(whole_f) or whole_f < 0.0 or whole_f >= U64_BOUND_F64:
            raise TimelineError.arithmetic_overflow(
                "schedule_block advance_frame_phase"
            )
        step_ticks = int(whole_f)
        next_phase = total - whole_f
        if next_phase < 1.0e-12:
            next_phase = 0.0
        elif 1.0 - next_phase < 1.0e-12:
            step_ticks = checked_add_u64(
                step_ticks, 1, "schedule_block snap step_ticks"
            )
            next_phase = 0.0
        return (step_ticks, next_phase)

    @staticmethod
    def _sort_epoch(events: list[ScheduledEvent], epoch_start: int) -> None:
        if len(events) - epoch_start <= 1:
            return
        events[epoch_start:] = sorted(
            events[epoch_start:],
            key=lambda e: (e.sample_offset, e.tick, _kind_priority(e.kind)),
        )

    @staticmethod
    def _push_event(
        events: list[ScheduledEvent],
        capacity: int | None,
        ev: ScheduledEvent,
    ) -> None:
        if capacity is not None:
            if len(events) >= capacity:
                raise TimelineError.buffer_too_small(len(events) + 1, capacity)
        elif len(events) >= MAX_SCHEDULED_EVENTS:
            raise TimelineError.limit_exceeded(
                "MAX_SCHEDULED_EVENTS", len(events) + 1, MAX_SCHEDULED_EVENTS
            )
        events.append(ev)

    def _emit_loop_wrap_note_offs(
        self,
        sample_offset: int,
        loop_end: int,
        any_solo: bool,
        events: list[ScheduledEvent],
        capacity: int | None,
        source_by_id: dict[int, ClipSource],
    ) -> None:
        for track in self._tracks:
            if not self._track_audible_flag(track, any_solo):
                continue
            for clip in track._clips:
                if clip.muted:
                    continue
                clip_end = clip.timeline_end_tick()
                if loop_end <= clip.timeline_start_tick or loop_end > clip_end:
                    continue
                src = source_by_id.get(clip.source_id)
                if src is None or src.kind.tag != "Midi":
                    continue
                midi = src.kind.clip
                assert isinstance(midi, MidiClip)
                src_len = midi.length_ticks()
                if not clip.loop_enabled:
                    clip_src_start = clip.source_offset_ticks
                    max_on_src = clip_src_start + (
                        loop_end - clip.timeline_start_tick
                    )
                    lo_i = bisect_left(midi._start_ticks, clip_src_start)
                    hi_i = bisect_left(midi._start_ticks, max_on_src)
                    for ev in midi._events[lo_i:hi_i]:
                        ev_end = ev.end_tick()
                        tl_off = min(
                            clip_end,
                            min(
                                U64_MAX,
                                clip.timeline_start_tick
                                + (ev_end - clip_src_start),
                            ),
                        )
                        if tl_off >= loop_end:
                            self._push_event(
                                events,
                                capacity,
                                ScheduledEvent(
                                    sample_offset=sample_offset,
                                    track_id=track.id,
                                    clip_id=clip.clip_id,
                                    tick=loop_end,
                                    kind=NoteOff(channel=ev.channel, note=ev.note),
                                ),
                            )
                else:
                    prev_src = clip.map_timeline_tick_to_source(
                        loop_end - 1, src_len
                    )
                    if prev_src is not None:
                        hi_i = bisect_right(midi._start_ticks, prev_src)
                        for ev in midi._events[:hi_i]:
                            if ev.end_tick() > prev_src:
                                self._push_event(
                                    events,
                                    capacity,
                                    ScheduledEvent(
                                        sample_offset=sample_offset,
                                        track_id=track.id,
                                        clip_id=clip.clip_id,
                                        tick=loop_end,
                                        kind=NoteOff(
                                            channel=ev.channel, note=ev.note
                                        ),
                                    ),
                                )

    def _emit_audio_slices_at_tick(
        self,
        sample_offset: int,
        tick: int,
        remaining_frames: int,
        transport_loop_end: int | None,
        any_solo: bool,
        events: list[ScheduledEvent],
        capacity: int | None,
        source_by_id: dict[int, ClipSource],
    ) -> None:
        sr = self.transport.sample_rate_hz()
        ppqn = float(self.transport.ppqn())
        bpm = self.transport.tempo_map().tempo_at_tick(tick)
        for track in self._tracks:
            if track.kind != TrackKind.AUDIO or not self._track_audible_flag(
                track, any_solo
            ):
                continue
            for clip in track._clips:
                if clip.muted:
                    continue
                clip_end = clip.timeline_end_tick()
                if tick < clip.timeline_start_tick or tick >= clip_end:
                    continue
                src = source_by_id.get(clip.source_id)
                if src is None or src.kind.tag != "Audio":
                    continue
                audio = src.kind.clip
                assert isinstance(audio, AudioClip)
                src_tick = clip.map_timeline_tick_to_source(
                    tick, audio.length_ticks()
                )
                if src_tick is None:
                    continue
                start_frame = try_u64(
                    (src_tick * audio.source_frames()) // audio.length_ticks(),
                    "emit_audio_slices source_start_frame",
                )
                avail = max(0, audio.source_frames() - start_frame)
                until_tick = clip_end
                if transport_loop_end is not None and transport_loop_end > tick:
                    until_tick = min(until_tick, transport_loop_end)
                if clip.loop_enabled and clip.loop_length_ticks > 0:
                    clip_loop_end = clip.loop_start_tick + clip.loop_length_ticks
                    if src_tick < clip_loop_end:
                        ticks_to_clip_loop = clip_loop_end - src_tick
                        until_tick = min(
                            until_tick, min(U64_MAX, tick + ticks_to_clip_loop)
                        )
                delta_ticks = max(0, until_tick - tick)
                if delta_ticks == 0:
                    frames_to_boundary = 0
                else:
                    f_est = (float(delta_ticks) * 60.0 * sr) / (ppqn * bpm)
                    if not math.isfinite(f_est) or f_est >= U64_BOUND_F64:
                        frames_to_boundary = U64_MAX
                    else:
                        frames_to_boundary = min(
                            max(round_half_away(f_est), 1), U64_MAX
                        )
                slice_frames = min(remaining_frames, avail, frames_to_boundary)
                if slice_frames > 0:
                    self._push_event(
                        events,
                        capacity,
                        ScheduledEvent(
                            sample_offset=sample_offset,
                            track_id=track.id,
                            clip_id=clip.clip_id,
                            tick=tick,
                            kind=AudioSlice(
                                source_id=src.id,
                                source_start_frame=start_frame,
                                frame_count=slice_frames,
                                gain=clip.gain,
                            ),
                        ),
                    )

    def _emit_tick_range(
        self,
        sample_offset: int,
        lo_tick: int,
        hi_tick: int,
        remaining_frames: int,
        transport_loop_end: int | None,
        skip_audio_at_tick: int | None,
        any_solo: bool,
        events: list[ScheduledEvent],
        capacity: int | None,
        audible_clips: list[tuple[Track, ClipInstance, int, ClipSource]],
        source_by_id: dict[int, ClipSource],
        clip_next_tick: list[int],
        global_next_tick: list[int],
        last_lo_tick: list[int],
    ) -> None:
        if self._emit_tala_markers:
            matra_ticks = self.transport.tala().matra_ticks()
            if lo_tick % matra_ticks == 0:
                m_tick: int | None = lo_tick
            else:
                cand = lo_tick + (matra_ticks - (lo_tick % matra_ticks))
                m_tick = cand if cand <= U64_MAX else None
            while m_tick is not None and m_tick < hi_tick:
                pos = self.transport.tala().position_at_tick(m_tick)
                if pos.is_sam or pos.is_vibhag_start:
                    self._push_event(
                        events,
                        capacity,
                        ScheduledEvent(
                            sample_offset=sample_offset,
                            track_id=0,
                            clip_id=0,
                            tick=m_tick,
                            kind=TalaMarker(
                                avartan=pos.avartan,
                                matra=pos.matra,
                                vibhag=pos.vibhag,
                                marker=pos.marker,
                            ),
                        ),
                    )
                next_m = m_tick + matra_ticks
                if next_m > U64_MAX:
                    break
                m_tick = next_m

        if not audible_clips:
            return
        if lo_tick < last_lo_tick[0]:
            for idx, (_, clip, _, src) in enumerate(audible_clips):
                clip_next_tick[idx] = (
                    clip.timeline_start_tick
                    if src.kind.tag in ("Midi", "Automation")
                    else 0
                )
            global_next_tick[0] = 0
        last_lo_tick[0] = lo_tick
        if hi_tick <= global_next_tick[0]:
            return

        for idx, (track, clip, clip_end, src) in enumerate(audible_clips):
            if hi_tick <= clip_next_tick[idx]:
                continue
            if lo_tick > clip_end:
                clip_next_tick[idx] = U64_MAX + 1
                continue
            if hi_tick <= clip.timeline_start_tick:
                continue
            overlap_lo = max(lo_tick, clip.timeline_start_tick)
            overlap_hi_excl_end = min(hi_tick, clip_end)

            if src.kind.tag == "Midi":
                midi = src.kind.clip
                assert isinstance(midi, MidiClip)
                self._emit_midi_clip(
                    track,
                    clip,
                    clip_end,
                    midi,
                    sample_offset,
                    lo_tick,
                    hi_tick,
                    overlap_lo,
                    overlap_hi_excl_end,
                    events,
                    capacity,
                )
                if (
                    clip.source_offset_ticks + clip.timeline_duration_ticks - 1
                    <= U64_MAX
                ):
                    clip_next_tick[idx] = self._next_midi_event_tick(
                        clip, clip_end, midi, hi_tick
                    )
                else:
                    clip_next_tick[idx] = 0
            elif src.kind.tag == "Automation":
                auto = src.kind.clip
                assert isinstance(auto, AutomationClip)
                self._emit_automation_clip(
                    track,
                    clip,
                    auto,
                    sample_offset,
                    overlap_lo,
                    overlap_hi_excl_end,
                    events,
                    capacity,
                )
                if (
                    clip.source_offset_ticks + clip.timeline_duration_ticks - 1
                    <= U64_MAX
                ):
                    clip_next_tick[idx] = self._next_auto_event_tick(
                        clip, clip_end, auto, hi_tick
                    )
                else:
                    clip_next_tick[idx] = 0
            else:
                clip_next_tick[idx] = 0
                self._emit_audio_clip(
                    clip,
                    sample_offset,
                    overlap_lo,
                    overlap_hi_excl_end,
                    remaining_frames,
                    transport_loop_end,
                    skip_audio_at_tick,
                    any_solo,
                    events,
                    capacity,
                    source_by_id,
                )
        global_next_tick[0] = min(clip_next_tick)

    @staticmethod
    def _next_midi_event_tick(
        clip: ClipInstance, clip_end: int, midi: MidiClip, hi_tick: int
    ) -> int:
        if not midi._events or hi_tick > clip_end:
            return U64_MAX + 1
        tl_start = clip.timeline_start_tick
        src_off = clip.source_offset_ticks
        start_ticks = midi._start_ticks
        end_ticks = midi._end_ticks
        next_t = clip_end
        raw_hi = src_off + max(0, hi_tick - tl_start)
        if not clip.loop_enabled:
            on_i = bisect_left(start_ticks, raw_hi)
            if on_i < len(start_ticks):
                next_t = min(next_t, tl_start + (start_ticks[on_i] - src_off))
            off_i = bisect_left(end_ticks, raw_hi)
            while (
                off_i < len(end_ticks)
                and midi._end_events[off_i].start_tick < src_off
            ):
                off_i += 1
            if off_i < len(end_ticks):
                next_t = min(next_t, tl_start + (end_ticks[off_i] - src_off))
            return next_t

        l_start = clip.loop_start_tick
        l_len = clip.loop_length_ticks
        l_end = l_start + l_len
        if raw_hi < l_start:
            on_i = bisect_left(start_ticks, raw_hi)
            if on_i < len(start_ticks) and start_ticks[on_i] < l_start:
                next_t = min(next_t, tl_start + (start_ticks[on_i] - src_off))
            off_i = bisect_left(end_ticks, raw_hi)
            if off_i < len(end_ticks) and end_ticks[off_i] < l_start:
                next_t = min(next_t, tl_start + (end_ticks[off_i] - src_off))
        on_lo = bisect_left(start_ticks, l_start)
        on_hi = bisect_left(start_ticks, l_end)
        off_lo = bisect_left(end_ticks, l_start)
        off_hi = bisect_left(end_ticks, l_end)
        max_raw = max(raw_hi, l_start)
        c = (max_raw - l_start) // l_len
        src_pos = l_start + (max_raw - l_start) % l_len
        if on_lo < on_hi:
            on_i = bisect_left(start_ticks, src_pos, on_lo, on_hi)
            if on_i < on_hi:
                next_raw = l_start + c * l_len + (start_ticks[on_i] - l_start)
            else:
                next_raw = (
                    l_start + (c + 1) * l_len + (start_ticks[on_lo] - l_start)
                )
            next_t = min(next_t, tl_start + (next_raw - src_off))
            if any(ev.end_tick() >= l_end for ev in midi._events[on_lo:on_hi]):
                wrap_c = c + (1 if src_pos > l_start or c == 0 else 0)
                next_t = min(
                    next_t, tl_start + (l_start + wrap_c * l_len - src_off)
                )
        if off_lo < off_hi:
            off_i = bisect_left(end_ticks, src_pos, off_lo, off_hi)
            if off_i < off_hi:
                next_raw = l_start + c * l_len + (end_ticks[off_i] - l_start)
            else:
                next_raw = (
                    l_start + (c + 1) * l_len + (end_ticks[off_lo] - l_start)
                )
            next_t = min(next_t, tl_start + (next_raw - src_off))
        return next_t

    @staticmethod
    def _next_auto_event_tick(
        clip: ClipInstance, clip_end: int, auto: AutomationClip, hi_tick: int
    ) -> int:
        pt_ticks = auto._ticks
        if not pt_ticks or hi_tick >= clip_end:
            return U64_MAX + 1
        tl_start = clip.timeline_start_tick
        src_off = clip.source_offset_ticks
        raw_hi = src_off + max(0, hi_tick - tl_start)
        if not clip.loop_enabled:
            i = bisect_left(pt_ticks, raw_hi)
            if i < len(pt_ticks):
                return min(U64_MAX + 1, tl_start + (pt_ticks[i] - src_off))
            return U64_MAX + 1

        l_start = clip.loop_start_tick
        l_len = clip.loop_length_ticks
        l_end = l_start + l_len
        next_t = U64_MAX + 1
        if raw_hi < l_start:
            i = bisect_left(pt_ticks, raw_hi)
            if i < len(pt_ticks) and pt_ticks[i] < l_start:
                next_t = min(next_t, tl_start + (pt_ticks[i] - src_off))
        pt_lo = bisect_left(pt_ticks, l_start)
        pt_hi = bisect_left(pt_ticks, l_end)
        if pt_lo < pt_hi:
            max_raw = max(raw_hi, l_start)
            c = (max_raw - l_start) // l_len
            src_pos = l_start + (max_raw - l_start) % l_len
            i = bisect_left(pt_ticks, src_pos, pt_lo, pt_hi)
            if i < pt_hi:
                next_raw = l_start + c * l_len + (pt_ticks[i] - l_start)
            else:
                next_raw = (
                    l_start + (c + 1) * l_len + (pt_ticks[pt_lo] - l_start)
                )
            next_t = min(next_t, tl_start + (next_raw - src_off))
        return next_t

    def _emit_midi_clip(
        self,
        track: Track,
        clip: ClipInstance,
        clip_end: int,
        midi: MidiClip,
        sample_offset: int,
        lo_tick: int,
        hi_tick: int,
        overlap_lo: int,
        overlap_hi_excl_end: int,
        events: list[ScheduledEvent],
        capacity: int | None,
    ) -> None:
        src_len = midi.length_ticks()
        midi_events = midi._events
        start_ticks = midi._start_ticks
        end_ticks = midi._end_ticks
        end_events = midi._end_events
        if not clip.loop_enabled:
            if not midi_events:
                return
            clip_src_start = clip.source_offset_ticks
            tl_start = clip.timeline_start_tick
            if overlap_lo < overlap_hi_excl_end:
                src_on_lo = clip_src_start + (overlap_lo - tl_start)
                src_on_hi = clip_src_start + (overlap_hi_excl_end - tl_start)
                on_i = bisect_left(start_ticks, src_on_lo)
                on_end = bisect_left(start_ticks, src_on_hi)
                for ev in midi_events[on_i:on_end]:
                    tl_on = tl_start + (ev.start_tick - clip_src_start)
                    self._push_event(
                        events,
                        capacity,
                        ScheduledEvent(
                            sample_offset=sample_offset,
                            track_id=track.id,
                            clip_id=clip.clip_id,
                            tick=tl_on,
                            kind=NoteOn(
                                channel=ev.channel,
                                note=ev.note,
                                velocity=ev.velocity,
                                pitch_bend_cents=ev.pitch_bend_cents,
                                timbre=ev.timbre,
                                pressure=ev.pressure,
                            ),
                        ),
                    )
                off_i = bisect_left(end_ticks, src_on_lo)
                off_end = bisect_left(end_ticks, src_on_hi)
                for ev in end_events[off_i:off_end]:
                    if ev.start_tick < clip_src_start:
                        continue
                    tl_off = tl_start + (ev.end_tick() - clip_src_start)
                    self._push_event(
                        events,
                        capacity,
                        ScheduledEvent(
                            sample_offset=sample_offset,
                            track_id=track.id,
                            clip_id=clip.clip_id,
                            tick=tl_off,
                            kind=NoteOff(channel=ev.channel, note=ev.note),
                        ),
                    )
            if lo_tick <= clip_end < hi_tick:
                clip_end_src = clip_src_start + (clip_end - tl_start)
                off_i = bisect_left(end_ticks, clip_end_src)
                for ev in end_events[off_i:]:
                    if ev.start_tick < clip_src_start:
                        continue
                    self._push_event(
                        events,
                        capacity,
                        ScheduledEvent(
                            sample_offset=sample_offset,
                            track_id=track.id,
                            clip_id=clip.clip_id,
                            tick=clip_end,
                            kind=NoteOff(channel=ev.channel, note=ev.note),
                        ),
                    )
        else:
            l_start = clip.loop_start_tick
            l_len = clip.loop_length_ticks
            if overlap_lo < overlap_hi_excl_end:
                if l_len == 0:
                    raise TimelineError.invalid_parameter(
                        "loop_length_ticks", "clip loop_length_ticks must be >= 1"
                    )
                clip_loop_end = checked_add_u64(
                    l_start, l_len, "ClipInstance loop_end"
                )
                if clip_loop_end > src_len:
                    raise TimelineError.invalid_parameter(
                        "loop_length_ticks",
                        "clip loop region exceeds source length",
                    )
                raw_lo = checked_add_u64(
                    clip.source_offset_ticks,
                    overlap_lo - clip.timeline_start_tick,
                    "emit_tick_range looped midi raw_src",
                )
                raw_hi_last = checked_add_u64(
                    clip.source_offset_ticks,
                    (overlap_hi_excl_end - 1) - clip.timeline_start_tick,
                    "emit_tick_range looped midi raw_src",
                )
                if midi_events:
                    raw_hi = raw_hi_last + 1
                    pre_lo = raw_lo
                    pre_hi = min(raw_hi, l_start)
                    if pre_lo < pre_hi:
                        on_i = bisect_left(start_ticks, pre_lo)
                        on_end = bisect_left(start_ticks, pre_hi)
                        for ev in midi_events[on_i:on_end]:
                            self._push_event(
                                events,
                                capacity,
                                ScheduledEvent(
                                    sample_offset=sample_offset,
                                    track_id=track.id,
                                    clip_id=clip.clip_id,
                                    tick=overlap_lo + (ev.start_tick - raw_lo),
                                    kind=NoteOn(
                                        channel=ev.channel,
                                        note=ev.note,
                                        velocity=ev.velocity,
                                        pitch_bend_cents=ev.pitch_bend_cents,
                                        timbre=ev.timbre,
                                        pressure=ev.pressure,
                                    ),
                                ),
                            )
                        off_i = bisect_left(end_ticks, pre_lo)
                        off_end = bisect_left(end_ticks, pre_hi)
                        for ev in end_events[off_i:off_end]:
                            self._push_event(
                                events,
                                capacity,
                                ScheduledEvent(
                                    sample_offset=sample_offset,
                                    track_id=track.id,
                                    clip_id=clip.clip_id,
                                    tick=overlap_lo + (ev.end_tick() - raw_lo),
                                    kind=NoteOff(
                                        channel=ev.channel, note=ev.note
                                    ),
                                ),
                            )

                    loop_raw_lo = max(raw_lo, l_start)
                    loop_raw_hi = raw_hi
                    if loop_raw_lo < loop_raw_hi:
                        on_lo = bisect_left(start_ticks, l_start)
                        on_hi = bisect_left(start_ticks, clip_loop_end)
                        off_lo = bisect_left(end_ticks, l_start)
                        off_hi = bisect_left(end_ticks, clip_loop_end)
                        if on_lo < on_hi or off_lo < off_hi:
                            has_strict_inner_off = (
                                bisect_left(
                                    end_ticks, l_start + 1, off_lo, off_hi
                                )
                                < off_hi
                            )
                            c_start = (loop_raw_lo - l_start) // l_len
                            c_end = (loop_raw_hi - 1 - l_start) // l_len
                            if on_lo == on_hi and not has_strict_inner_off:
                                c_end = min(c_end, 0)
                            wrap_notes: list[NoteEvent] | None = None
                            for c in range(c_start, c_end + 1):
                                cycle_base_raw = l_start + c * l_len
                                sub_raw_lo = max(loop_raw_lo, cycle_base_raw)
                                sub_raw_hi = min(
                                    loop_raw_hi, cycle_base_raw + l_len
                                )
                                sub_lo = l_start + (sub_raw_lo - cycle_base_raw)
                                sub_hi = l_start + (sub_raw_hi - cycle_base_raw)
                                wrapped_boundary = (
                                    c >= 1 and sub_lo == l_start
                                )
                                if wrapped_boundary and on_lo < on_hi:
                                    if wrap_notes is None:
                                        wrap_notes = [
                                            ev
                                            for ev in midi_events[on_lo:on_hi]
                                            if ev.end_tick() >= clip_loop_end
                                        ]
                                    if wrap_notes:
                                        tl_wrap = overlap_lo + (
                                            cycle_base_raw - raw_lo
                                        )
                                        for ev in wrap_notes:
                                            self._push_event(
                                                events,
                                                capacity,
                                                ScheduledEvent(
                                                    sample_offset=sample_offset,
                                                    track_id=track.id,
                                                    clip_id=clip.clip_id,
                                                    tick=tl_wrap,
                                                    kind=NoteOff(
                                                        channel=ev.channel,
                                                        note=ev.note,
                                                    ),
                                                ),
                                            )
                                if on_lo < on_hi:
                                    i = bisect_left(
                                        start_ticks, sub_lo, on_lo, on_hi
                                    )
                                    end_i = bisect_left(
                                        start_ticks, sub_hi, on_lo, on_hi
                                    )
                                    for ev in midi_events[i:end_i]:
                                        tl_tick = overlap_lo + (
                                            cycle_base_raw
                                            + (ev.start_tick - l_start)
                                            - raw_lo
                                        )
                                        self._push_event(
                                            events,
                                            capacity,
                                            ScheduledEvent(
                                                sample_offset=sample_offset,
                                                track_id=track.id,
                                                clip_id=clip.clip_id,
                                                tick=tl_tick,
                                                kind=NoteOn(
                                                    channel=ev.channel,
                                                    note=ev.note,
                                                    velocity=ev.velocity,
                                                    pitch_bend_cents=(
                                                        ev.pitch_bend_cents
                                                    ),
                                                    timbre=ev.timbre,
                                                    pressure=ev.pressure,
                                                ),
                                            ),
                                        )
                                if off_lo < off_hi:
                                    off_sub_lo = (
                                        l_start + 1
                                        if wrapped_boundary
                                        else sub_lo
                                    )
                                    if off_sub_lo < sub_hi:
                                        j = bisect_left(
                                            end_ticks, off_sub_lo, off_lo, off_hi
                                        )
                                        end_j = bisect_left(
                                            end_ticks, sub_hi, off_lo, off_hi
                                        )
                                        for ev in end_events[j:end_j]:
                                            tl_tick = overlap_lo + (
                                                cycle_base_raw
                                                + (ev.end_tick() - l_start)
                                                - raw_lo
                                            )
                                            self._push_event(
                                                events,
                                                capacity,
                                                ScheduledEvent(
                                                    sample_offset=sample_offset,
                                                    track_id=track.id,
                                                    clip_id=clip.clip_id,
                                                    tick=tl_tick,
                                                    kind=NoteOff(
                                                        channel=ev.channel,
                                                        note=ev.note,
                                                    ),
                                                ),
                                            )
            if midi_events and lo_tick <= clip_end < hi_tick:
                last_src = clip.map_timeline_tick_to_source(clip_end - 1, src_len)
                if last_src is not None:
                    end_i = bisect_right(start_ticks, last_src)
                    for ev in midi_events[:end_i]:
                        if ev.end_tick() > last_src:
                            self._push_event(
                                events,
                                capacity,
                                ScheduledEvent(
                                    sample_offset=sample_offset,
                                    track_id=track.id,
                                    clip_id=clip.clip_id,
                                    tick=clip_end,
                                    kind=NoteOff(
                                        channel=ev.channel, note=ev.note
                                    ),
                                ),
                            )

    def _emit_automation_clip(
        self,
        track: Track,
        clip: ClipInstance,
        auto: AutomationClip,
        sample_offset: int,
        overlap_lo: int,
        overlap_hi_excl_end: int,
        events: list[ScheduledEvent],
        capacity: int | None,
    ) -> None:
        if overlap_lo >= overlap_hi_excl_end:
            return
        src_len = auto.length_ticks()
        pts = auto._points
        pt_ticks = auto._ticks
        if not clip.loop_enabled:
            if not pts:
                return
            clip_src_start = clip.source_offset_ticks
            span_rel_lo = overlap_lo - clip.timeline_start_tick
            span_rel_hi = overlap_hi_excl_end - clip.timeline_start_tick
            src_lo = min(U64_MAX, clip_src_start + span_rel_lo)
            src_hi = min(src_len, min(U64_MAX, clip_src_start + span_rel_hi))
            if src_lo < src_hi:
                i = bisect_left(pt_ticks, src_lo)
                end_i = bisect_left(pt_ticks, src_hi)
                for pt in pts[i:end_i]:
                    tl_tick = min(
                        U64_MAX,
                        clip.timeline_start_tick + (pt.tick - clip_src_start),
                    )
                    self._push_event(
                        events,
                        capacity,
                        ScheduledEvent(
                            sample_offset=sample_offset,
                            track_id=track.id,
                            clip_id=clip.clip_id,
                            tick=tl_tick,
                            kind=AutomationValue(value=pt.value),
                        ),
                    )
        else:
            l_start = clip.loop_start_tick
            l_len = clip.loop_length_ticks
            if l_len == 0:
                raise TimelineError.invalid_parameter(
                    "loop_length_ticks", "clip loop_length_ticks must be >= 1"
                )
            clip_loop_end = checked_add_u64(
                l_start, l_len, "ClipInstance loop_end"
            )
            if clip_loop_end > src_len:
                raise TimelineError.invalid_parameter(
                    "loop_length_ticks",
                    "clip loop region exceeds source length",
                )
            raw_lo = checked_add_u64(
                clip.source_offset_ticks,
                overlap_lo - clip.timeline_start_tick,
                "ClipInstance::map_timeline_tick_to_source",
            )
            raw_hi_last = checked_add_u64(
                clip.source_offset_ticks,
                (overlap_hi_excl_end - 1) - clip.timeline_start_tick,
                "ClipInstance::map_timeline_tick_to_source",
            )
            if not pts:
                return
            raw_hi = raw_hi_last + 1
            pre_lo = raw_lo
            pre_hi = min(raw_hi, l_start)
            if pre_lo < pre_hi:
                i = bisect_left(pt_ticks, pre_lo)
                end_i = bisect_left(pt_ticks, pre_hi)
                for pt in pts[i:end_i]:
                    self._push_event(
                        events,
                        capacity,
                        ScheduledEvent(
                            sample_offset=sample_offset,
                            track_id=track.id,
                            clip_id=clip.clip_id,
                            tick=overlap_lo + (pt.tick - raw_lo),
                            kind=AutomationValue(value=pt.value),
                        ),
                    )
            loop_raw_lo = max(raw_lo, l_start)
            loop_raw_hi = raw_hi
            if loop_raw_lo < loop_raw_hi:
                pt_lo = bisect_left(pt_ticks, l_start)
                pt_hi = bisect_left(pt_ticks, clip_loop_end)
                if pt_lo < pt_hi:
                    c_start = (loop_raw_lo - l_start) // l_len
                    c_end = (loop_raw_hi - 1 - l_start) // l_len
                    for c in range(c_start, c_end + 1):
                        cycle_base_raw = l_start + c * l_len
                        sub_raw_lo = max(loop_raw_lo, cycle_base_raw)
                        sub_raw_hi = min(loop_raw_hi, cycle_base_raw + l_len)
                        sub_lo = l_start + (sub_raw_lo - cycle_base_raw)
                        sub_hi = l_start + (sub_raw_hi - cycle_base_raw)
                        i = bisect_left(pt_ticks, sub_lo, pt_lo, pt_hi)
                        end_i = bisect_left(pt_ticks, sub_hi, pt_lo, pt_hi)
                        for pt in pts[i:end_i]:
                            tl_tick = overlap_lo + (
                                cycle_base_raw + (pt.tick - l_start) - raw_lo
                            )
                            self._push_event(
                                events,
                                capacity,
                                ScheduledEvent(
                                    sample_offset=sample_offset,
                                    track_id=track.id,
                                    clip_id=clip.clip_id,
                                    tick=tl_tick,
                                    kind=AutomationValue(value=pt.value),
                                ),
                            )

    def _emit_audio_clip(
        self,
        clip: ClipInstance,
        sample_offset: int,
        overlap_lo: int,
        overlap_hi_excl_end: int,
        remaining_frames: int,
        transport_loop_end: int | None,
        skip_audio_at_tick: int | None,
        any_solo: bool,
        events: list[ScheduledEvent],
        capacity: int | None,
        source_by_id: dict[int, ClipSource],
    ) -> None:
        if overlap_lo >= overlap_hi_excl_end:
            return
        if (
            overlap_lo == clip.timeline_start_tick
            and skip_audio_at_tick != overlap_lo
        ):
            self._emit_audio_slices_at_tick(
                sample_offset,
                overlap_lo,
                remaining_frames,
                transport_loop_end,
                any_solo,
                events,
                capacity,
                source_by_id,
            )
        elif clip.loop_enabled and clip.loop_length_ticks > 0:
            raw_lo = checked_add_u64(
                clip.source_offset_ticks,
                overlap_lo - clip.timeline_start_tick,
                "emit_tick_range looped audio raw_src",
            )
            checked_add_u64(
                clip.source_offset_ticks,
                (overlap_hi_excl_end - 1) - clip.timeline_start_tick,
                "emit_tick_range looped audio raw_src",
            )
            raw_hi = raw_lo + (overlap_hi_excl_end - overlap_lo)
            l_start = clip.loop_start_tick
            l_len = clip.loop_length_ticks
            min_target = max(raw_lo, l_start + 1)
            if min_target < raw_hi:
                k_start = (min_target - l_start + l_len - 1) // l_len
                first_raw = l_start + k_start * l_len
                tl_tick = overlap_lo + (first_raw - raw_lo)
                while tl_tick < overlap_hi_excl_end:
                    if (
                        tl_tick != skip_audio_at_tick
                        and tl_tick != clip.timeline_start_tick
                    ):
                        self._emit_audio_slices_at_tick(
                            sample_offset,
                            tl_tick,
                            remaining_frames,
                            transport_loop_end,
                            any_solo,
                            events,
                            capacity,
                            source_by_id,
                        )
                    tl_tick += l_len

    def clone(self) -> Timeline:
        copy = Timeline.__new__(Timeline)
        copy.transport = self.transport.clone()
        copy._tracks = [t.clone() for t in self._tracks]
        copy._sources = [
            ClipSource(id=s.id, kind=s.kind.clone()) for s in self._sources
        ]
        copy._next_track_id = self._next_track_id
        copy._next_source_id = self._next_source_id
        copy._next_clip_id = self._next_clip_id
        copy._emit_tala_markers = self._emit_tala_markers
        return copy

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Timeline):
            return NotImplemented
        return (
            self.transport == other.transport
            and self._tracks == other._tracks
            and self._sources == other._sources
            and self._next_track_id == other._next_track_id
            and self._next_source_id == other._next_source_id
            and self._next_clip_id == other._next_clip_id
            and self._emit_tala_markers == other._emit_tala_markers
        )
