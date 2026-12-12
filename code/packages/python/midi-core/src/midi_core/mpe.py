"""MIDI Polyphonic Expression (MPE) zones, state, and glide helpers (DAW03)."""

from __future__ import annotations

import math
from dataclasses import dataclass, replace
from enum import Enum

from midi_core.error import (
    DEFAULT_MPE_BEND_RANGE_SEMITONES,
    MAX_EVENTS,
    MAX_MPE_BEND_RANGE_SEMITONES,
    MAX_VLQ_VALUE,
    PITCH_BEND_CENTER,
    PITCH_BEND_MAX,
    MidiError,
    div_trunc,
    flush_denormal,
    require_finite_float,
    require_int_range,
    require_u8,
    require_u16,
    require_u32,
    round_half_away,
)
from midi_core.midi import (
    ChannelMessage,
    ControlChange,
    MidiEvent,
    MidiEventKind,
    PitchBend,
    validate_channel,
)


class MpeZoneKind(Enum):
    """MPE zone side (Lower starts at MIDI channel 0; Upper at MIDI channel 15)."""

    Lower = "Lower"
    LOWER = "Lower"
    Upper = "Upper"
    UPPER = "Upper"


def validate_bend_range(semitones: int) -> int:
    """Validate an MPE pitch-bend range in semitones (``0..=96``)."""
    s = require_u8("bend_range_semitones", semitones)
    if s > MAX_MPE_BEND_RANGE_SEMITONES:
        raise MidiError.invalid_parameter(
            "bend_range_semitones",
            f"pitch bend range {s} exceeds maximum "
            f"{MAX_MPE_BEND_RANGE_SEMITONES} semitones",
        )
    return s


@dataclass(frozen=True, slots=True)
class MpeZoneConfig:
    """Configuration for one MPE Zone (Lower or Upper)."""

    kind: MpeZoneKind
    member_channels: int
    member_pitch_bend_range_semitones: int = DEFAULT_MPE_BEND_RANGE_SEMITONES
    master_pitch_bend_range_semitones: int = 2

    def __post_init__(self) -> None:
        if not isinstance(self.kind, MpeZoneKind):
            raise MidiError.invalid_parameter(
                "kind", "MpeZoneConfig kind must be MpeZoneKind"
            )
        mc = require_u8("member_channels", self.member_channels)
        if mc > 15:
            raise MidiError.invalid_parameter(
                "member_channels",
                f"MPE zone member_channels {mc} out of 0..=15",
            )
        validate_bend_range(self.member_pitch_bend_range_semitones)
        validate_bend_range(self.master_pitch_bend_range_semitones)

    @classmethod
    def new(cls, kind: MpeZoneKind, member_channels: int) -> MpeZoneConfig:
        """Construct a zone with default MPE pitch-bend ranges."""
        return cls(
            kind=kind,
            member_channels=member_channels,
            member_pitch_bend_range_semitones=DEFAULT_MPE_BEND_RANGE_SEMITONES,
            master_pitch_bend_range_semitones=2,
        )

    def with_bend_ranges(
        self, member_semitones: int, master_semitones: int
    ) -> MpeZoneConfig:
        """Return a copy with custom member and master pitch-bend ranges."""
        mem = validate_bend_range(member_semitones)
        mst = validate_bend_range(master_semitones)
        return replace(
            self,
            member_pitch_bend_range_semitones=mem,
            master_pitch_bend_range_semitones=mst,
        )

    def master_channel(self) -> int:
        """Return the 0-based master channel (``0`` for Lower, ``15`` for Upper)."""
        return 0 if self.kind is MpeZoneKind.Lower else 15

    def contains_member(self, channel: int) -> bool:
        """Return ``True`` if 0-based ``channel`` belongs to this zone."""
        ch = require_u8("channel", channel)
        if self.member_channels == 0 or ch > 15:
            return False
        if self.kind is MpeZoneKind.Lower:
            return 1 <= ch <= self.member_channels
        low = 15 - self.member_channels
        return low <= ch <= 14


@dataclass(frozen=True, slots=True)
class MpeConfiguration:
    """Dual-zone MPE configuration ensuring Lower and Upper zones never overlap."""

    lower: MpeZoneConfig | None = None
    upper: MpeZoneConfig | None = None

    def __post_init__(self) -> None:
        lower = self.lower
        upper = self.upper
        if lower is not None:
            if not isinstance(lower, MpeZoneConfig):
                raise MidiError.invalid_parameter(
                    "lower", "lower zone must be an MpeZoneConfig or None"
                )
            if lower.kind is not MpeZoneKind.Lower:
                raise MidiError.invalid_parameter(
                    "lower", "lower zone must have MpeZoneKind.Lower"
                )
        if upper is not None:
            if not isinstance(upper, MpeZoneConfig):
                raise MidiError.invalid_parameter(
                    "upper", "upper zone must be an MpeZoneConfig or None"
                )
            if upper.kind is not MpeZoneKind.Upper:
                raise MidiError.invalid_parameter(
                    "upper", "upper zone must have MpeZoneKind.Upper"
                )
        l_count = 0 if lower is None else lower.member_channels
        u_count = 0 if upper is None else upper.member_channels
        if l_count > 0 and u_count > 0 and (l_count + u_count) > 14:
            raise MidiError.invalid_parameter(
                "mpe_zones",
                f"overlapping MPE zones: lower ({l_count}) + upper ({u_count}) "
                "exceeds 14 shared channels",
            )
        norm_lower = (
            lower if (lower is not None and lower.member_channels > 0) else None
        )
        norm_upper = (
            upper if (upper is not None and upper.member_channels > 0) else None
        )
        object.__setattr__(self, "lower", norm_lower)
        object.__setattr__(self, "upper", norm_upper)

    @classmethod
    def new(
        cls,
        lower: MpeZoneConfig | None,
        upper: MpeZoneConfig | None,
    ) -> MpeConfiguration:
        """Construct and validate a non-overlapping ``MpeConfiguration``."""
        return cls(lower=lower, upper=upper)

    @classmethod
    def default_lower_15(cls) -> MpeConfiguration:
        """Standard single-zone MPE Lower configuration (channels 1..=15)."""
        return cls(
            lower=MpeZoneConfig(
                kind=MpeZoneKind.Lower,
                member_channels=15,
                member_pitch_bend_range_semitones=DEFAULT_MPE_BEND_RANGE_SEMITONES,
                master_pitch_bend_range_semitones=2,
            ),
            upper=None,
        )

    def bend_range_for_channel(self, channel: int) -> int:
        """Look up effective pitch-bend range (semitones) for ``channel``."""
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
        """Encode an MPE Configuration Message (``RPN 0x0006``) sequence for a zone."""
        if not isinstance(zone, MpeZoneConfig):
            raise MidiError.invalid_parameter(
                "zone", "encode_mcm_messages requires an MpeZoneConfig"
            )
        ch = zone.master_channel()
        return [
            ControlChange(channel=ch, controller=101, value=0),
            ControlChange(channel=ch, controller=100, value=6),
            ControlChange(channel=ch, controller=6, value=zone.member_channels),
        ]


@dataclass(frozen=True, slots=True)
class Millicents:
    """Validated MPE pitch-bend offset in millicents (``1/1000`` cent)."""

    cents_x1000: int


def mpe_pitch_bend_cents_x1000(bend_14: int, bend_range_semitones: int) -> int:
    """Exact integer conversion from 14-bit pitch-bend to millicents."""
    b14 = require_u16("bend_14", bend_14)
    if b14 > PITCH_BEND_MAX:
        raise MidiError.invalid_parameter(
            "bend_14",
            f"14-bit pitch bend {b14} out of 0..={PITCH_BEND_MAX}",
        )
    br = validate_bend_range(bend_range_semitones)
    centered = b14 - PITCH_BEND_CENTER
    scaled = centered * br * 100_000
    return div_trunc(scaled, PITCH_BEND_CENTER)


def mpe_pitch_bend_millicents(bend_14: int, bend_range_semitones: int) -> Millicents:
    """Checked wrapper returning ``Millicents`` for Warrant composite binding."""
    return Millicents(
        cents_x1000=mpe_pitch_bend_cents_x1000(bend_14, bend_range_semitones)
    )


def mpe_pitch_bend_semitones(bend_14: int, bend_range_semitones: int) -> float:
    """Convert 14-bit pitch-bend and semitone range to a finite float offset."""
    millicents = mpe_pitch_bend_cents_x1000(bend_14, bend_range_semitones)
    return flush_denormal(float(millicents) / 100_000.0)


def mpe_note_frequency_hz(
    note: int,
    bend_14: int,
    bend_range_semitones: int,
    a4_hz: float,
) -> float:
    """Convert MIDI note, bend, range, and finite positive ``a4_hz`` to Hertz."""
    n = require_u8("note", note)
    if n > 127:
        raise MidiError.invalid_parameter("note", f"MIDI note {n} out of 0..=127")
    ref_hz = flush_denormal(require_finite_float("a4_hz", a4_hz))
    if ref_hz <= 0.0 or ref_hz > 100_000.0:
        raise MidiError.invalid_parameter(
            "a4_hz",
            f"reference frequency a4_hz must be finite in (0, 100000], got {a4_hz}",
        )
    bend_semis = mpe_pitch_bend_semitones(bend_14, bend_range_semitones)
    total_semitones = (float(n) - 69.0) + bend_semis
    try:
        freq = flush_denormal(ref_hz * (2.0 ** (total_semitones / 12.0)))
    except OverflowError as exc:
        raise MidiError.invalid_parameter(
            "frequency", "computed MPE note frequency overflowed"
        ) from exc
    if not math.isfinite(freq) or freq <= 0.0:
        raise MidiError.invalid_parameter(
            "frequency", "computed MPE note frequency was non-finite"
        )
    return freq


def semitones_to_pitch_bend_14(
    semitones_offset: float, bend_range_semitones: int
) -> int:
    """Quantize a finite semitone offset into a clamped 14-bit pitch-bend."""
    offset = flush_denormal(require_finite_float("semitones_offset", semitones_offset))
    br = require_u8("bend_range_semitones", bend_range_semitones)
    if br == 0 or br > MAX_MPE_BEND_RANGE_SEMITONES:
        raise MidiError.invalid_parameter(
            "bend_range_semitones",
            f"bend_range_semitones {br} must be in 1..={MAX_MPE_BEND_RANGE_SEMITONES}",
        )
    norm = max(-1.0, min(1.0, offset / float(br)))
    raw = round_half_away(float(PITCH_BEND_CENTER) + norm * float(PITCH_BEND_CENTER))
    if raw <= 0.0:
        return 0
    if raw >= float(PITCH_BEND_MAX):
        return PITCH_BEND_MAX
    return int(raw)


def encode_meend_glide(
    channel: int,
    start_semitones: float,
    end_semitones: float,
    bend_range_semitones: int,
    steps: int,
    step_delta_ticks: int,
) -> list[MidiEvent]:
    """Generate a discrete MPE pitch-bend trajectory between two semitone offsets."""
    ch = validate_channel(channel)
    start = flush_denormal(require_finite_float("semitones", start_semitones))
    end = flush_denormal(require_finite_float("semitones", end_semitones))
    step_count = require_int_range("steps", steps, 0, MAX_EVENTS + 1)
    if step_count == 0:
        raise MidiError.invalid_parameter("steps", "steps must be >= 1")
    if step_count > MAX_EVENTS:
        raise MidiError.limit_exceeded("MAX_EVENTS", step_count, MAX_EVENTS)
    delta_ticks = require_u32("step_delta_ticks", step_delta_ticks)
    if delta_ticks > MAX_VLQ_VALUE:
        raise MidiError.vlq_overflow(delta_ticks)
    # Validate bend_range_semitones upfront.
    _ = semitones_to_pitch_bend_14(start, bend_range_semitones)

    events: list[MidiEvent] = []
    denom = 1.0 if step_count <= 1 else float(step_count - 1)
    for idx in range(step_count):
        if step_count == 1 or idx + 1 == step_count:
            offset = end
        elif idx == 0:
            offset = start
        else:
            t = float(idx) / denom
            span = end - start
            if math.isfinite(span):
                offset = start + span * t
            else:
                offset = (1.0 - t) * start + t * end
        bend_14 = semitones_to_pitch_bend_14(offset, bend_range_semitones)
        delta = 0 if idx == 0 else delta_ticks
        events.append(
            MidiEvent.new(
                delta,
                MidiEventKind.Channel(PitchBend(channel=ch, value=bend_14)),
            )
        )
    return events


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

    def copy(self) -> MpeMemberState:
        """Return an isolated snapshot of this member channel state."""
        return MpeMemberState(
            channel=self.channel,
            active=self.active,
            note=self.note,
            velocity=self.velocity,
            pitch_bend_14=self.pitch_bend_14,
            slide_cc74=self.slide_cc74,
            pressure=self.pressure,
        )


class MpeProcessor:
    """Stateful MIDI 1.0 + MPE expression processor."""

    __slots__ = ("_config", "_channels", "_rpn_msb", "_rpn_lsb")

    def __init__(self, config: MpeConfiguration) -> None:
        if not isinstance(config, MpeConfiguration):
            raise MidiError.invalid_parameter(
                "config", "MpeProcessor requires an MpeConfiguration"
            )
        self._config: MpeConfiguration = config
        self._channels: list[MpeMemberState] = [
            MpeMemberState(channel=idx) for idx in range(16)
        ]
        self._rpn_msb: list[int] = [127] * 16
        self._rpn_lsb: list[int] = [127] * 16

    @classmethod
    def new(cls, config: MpeConfiguration) -> MpeProcessor:
        """Create a new ``MpeProcessor`` with the given validated zone configuration."""
        return cls(config)

    def config(self) -> MpeConfiguration:
        """Return the current ``MpeConfiguration``."""
        return self._config

    def channel_state(self, channel: int) -> MpeMemberState:
        """Return the expressive state for 0-based ``channel`` (``0..=15``)."""
        ch = validate_channel(channel)
        return self._channels[ch].copy()

    def active_channels(self) -> list[MpeMemberState]:
        """Return a list of all active MPE channel states."""
        return [st.copy() for st in self._channels if st.active]

    def process_message(self, msg: ChannelMessage) -> None:
        """Process a validated ``ChannelMessage``, updating MPE zones and expression."""
        if not isinstance(msg, ChannelMessage):
            raise MidiError.invalid_parameter(
                "message", "process_message requires a ChannelMessage"
            )
        msg.validate()
        ch = msg.channel_index()
        slot = self._channels[ch]
        if isinstance(msg, ChannelMessage.NoteOn):
            if msg.velocity == 0:
                slot.active = False
                slot.velocity = 0
            else:
                slot.active = True
                slot.note = msg.note
                slot.velocity = msg.velocity
        elif isinstance(msg, ChannelMessage.NoteOff):
            slot.active = False
            slot.velocity = 0
        elif isinstance(msg, ChannelMessage.PitchBend):
            slot.pitch_bend_14 = msg.value
        elif isinstance(msg, ChannelMessage.ChannelPressure):
            slot.pressure = msg.pressure
        elif isinstance(msg, ChannelMessage.ControlChange):
            ctrl = msg.controller
            val = msg.value
            if ctrl == 74:
                slot.slide_cc74 = val
            elif ctrl in (98, 99):
                # NRPN selection clears active RPN so subsequent Data Entry (CC 6)
                # cannot mutate MPE configuration or pitch-bend sensitivity.
                self._rpn_msb[ch] = 127
                self._rpn_lsb[ch] = 127
            elif ctrl == 101:
                self._rpn_msb[ch] = val
            elif ctrl == 100:
                self._rpn_lsb[ch] = val
            elif ctrl == 6:
                self._apply_rpn_data_msb(ch, val)
            elif ctrl == 123:
                slot.active = False

    def _apply_rpn_data_msb(self, channel: int, value: int) -> None:
        rpn = (self._rpn_msb[channel], self._rpn_lsb[channel])
        if rpn == (0, 6):
            if channel == 0:
                next_lower = (
                    None
                    if value == 0
                    else MpeZoneConfig.new(MpeZoneKind.Lower, min(value, 15))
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
                        else replace(next_upper, member_channels=avail)
                    )
                self._config = MpeConfiguration.new(next_lower, next_upper)
            elif channel == 15:
                next_upper = (
                    None
                    if value == 0
                    else MpeZoneConfig.new(MpeZoneKind.Upper, min(value, 15))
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
                        else replace(next_lower, member_channels=avail)
                    )
                self._config = MpeConfiguration.new(next_lower, next_upper)
        elif rpn == (0, 0):
            clamped = min(value, MAX_MPE_BEND_RANGE_SEMITONES)
            next_lower = self._config.lower
            next_upper = self._config.upper
            if next_lower is not None:
                if channel == 0:
                    next_lower = replace(
                        next_lower, master_pitch_bend_range_semitones=clamped
                    )
                elif next_lower.contains_member(channel):
                    next_lower = replace(
                        next_lower, member_pitch_bend_range_semitones=clamped
                    )
            if next_upper is not None:
                if channel == 15:
                    next_upper = replace(
                        next_upper, master_pitch_bend_range_semitones=clamped
                    )
                elif next_upper.contains_member(channel):
                    next_upper = replace(
                        next_upper, member_pitch_bend_range_semitones=clamped
                    )
            self._config = MpeConfiguration.new(next_lower, next_upper)
