"""Deterministic polyphonic voice allocator with MPE channel isolation.

Enforces ``1 <= max_voices <= MAX_VOICES (64)`` and tracks per-channel MPE
defaults (``channel_bend``, ``channel_aftertouch``, ``channel_cc74``) inside the
allocator so slot reuse never leaks stale MPE state across channels and
polyphonic key aftertouch on held notes is never clobbered by new ``note_on``
events on the same channel.
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum

from synth_fm_wavetable.error import (
    MAX_PITCH_BEND_SEMITONES,
    MAX_VOICES,
    U64_MAX,
    SynthError,
    flush_coeff,
    flush_denormal,
    validate_range,
    validate_unit,
)


class StealPolicy(Enum):
    """Voice stealing policy when all voice slots are active."""

    OLDEST = "Oldest"
    QUIETEST = "Quietest"
    LOWEST = "Lowest"
    HIGHEST = "Highest"


class VoiceState(Enum):
    """Lifecycle state of an individual voice slot."""

    IDLE = "Idle"
    ACTIVE = "Active"
    RELEASING = "Releasing"


@dataclass(frozen=True, slots=True)
class VoiceSlot:
    """Immutable snapshot of allocation metadata for a polyphonic voice slot."""

    state: VoiceState = VoiceState.IDLE
    channel: int = 0
    note: int = 0
    velocity: float = 0.0
    age: int = 0
    amp_level: float = 0.0
    pitch_bend_semitones: float = 0.0
    aftertouch: float = 0.0
    cc74: float = 0.5


@dataclass(frozen=True, slots=True)
class AllocationOutcome:
    """Allocation result returned by ``VoiceAllocator.allocate``."""

    slot: int
    stolen: bool


def _validate_channel(channel: object) -> int:
    if isinstance(channel, bool) or not isinstance(channel, int):
        raise SynthError.out_of_range("midi_channel")
    if channel < 0 or channel > 15:
        raise SynthError.out_of_range("midi_channel")
    return channel


def _validate_note(note: object) -> int:
    if isinstance(note, bool) or not isinstance(note, int):
        raise SynthError.out_of_range("midi_note")
    if note < 0 or note > 127:
        raise SynthError.out_of_range("midi_note")
    return note


class VoiceAllocator:
    """Deterministic polyphonic voice allocator (``1..=64`` voices)."""

    __slots__ = (
        "_channel_aftertouch",
        "_channel_bend",
        "_channel_cc74",
        "_max_voices",
        "_next_age",
        "_policy",
        "_slots",
    )

    def __init__(self, max_voices: int, policy: StealPolicy) -> None:
        if (
            isinstance(max_voices, bool)
            or not isinstance(max_voices, int)
            or max_voices <= 0
            or max_voices > MAX_VOICES
        ):
            raise SynthError.invalid_voice_count()
        if not isinstance(policy, StealPolicy):
            raise SynthError.invalid_parameter("steal_policy")
        self._max_voices: int = max_voices
        self._policy: StealPolicy = policy
        self._slots: list[VoiceSlot] = [VoiceSlot() for _ in range(max_voices)]
        self._next_age: int = 1
        self._channel_bend: list[float] = [0.0] * 16
        self._channel_aftertouch: list[float] = [0.0] * 16
        self._channel_cc74: list[float] = [0.5] * 16

    def copy_from_existing(self, other: VoiceAllocator) -> None:
        """Copy state from ``other`` into ``self`` without reallocating."""
        if not isinstance(other, VoiceAllocator):
            raise SynthError.invalid_parameter("voice_allocator")
        if (
            other._max_voices != self._max_voices
            or len(other._slots) != len(self._slots)
        ):
            raise SynthError.invalid_voice_count()
        self._max_voices = other._max_voices
        self._policy = other._policy
        self._next_age = other._next_age
        self._channel_bend[:] = other._channel_bend
        self._channel_aftertouch[:] = other._channel_aftertouch
        self._channel_cc74[:] = other._channel_cc74
        self._slots[:] = other._slots

    def max_voices(self) -> int:
        """Configured voice capacity (``1..=64``)."""
        return self._max_voices

    def policy(self) -> StealPolicy:
        """Active steal policy."""
        return self._policy

    def set_policy(self, policy: StealPolicy) -> None:
        """Update steal policy."""
        if not isinstance(policy, StealPolicy):
            raise SynthError.invalid_parameter("steal_policy")
        self._policy = policy

    def slots(self) -> tuple[VoiceSlot, ...]:
        """Read-only tuple of all voice slots."""
        return tuple(self._slots)

    def _internal_slots(self) -> list[VoiceSlot]:
        """Internal slot list reference for low-overhead rendering."""
        return self._slots

    def active_count(self) -> int:
        """Number of non-idle voices."""
        return sum(1 for s in self._slots if s.state != VoiceState.IDLE)

    def reset(self) -> None:
        """Reset all voice slots and channel MPE defaults."""
        for i in range(self._max_voices):
            self._slots[i] = VoiceSlot()
        self._next_age = 1
        for ch in range(16):
            self._channel_bend[ch] = 0.0
            self._channel_aftertouch[ch] = 0.0
            self._channel_cc74[ch] = 0.5

    def _assign_slot(self, idx: int, channel: int, note: int, velocity: float) -> None:
        age = self._next_age
        self._next_age = min(U64_MAX, self._next_age + 1)
        self._slots[idx] = VoiceSlot(
            state=VoiceState.ACTIVE,
            channel=channel,
            note=note,
            velocity=velocity,
            age=age,
            amp_level=velocity,
            pitch_bend_semitones=self._channel_bend[channel],
            aftertouch=self._channel_aftertouch[channel],
            cc74=self._channel_cc74[channel],
        )

    def _pick_steal_candidate(self, prefer_releasing: bool) -> int:
        best_idx = 0
        found = False
        policy = self._policy

        for i, slot in enumerate(self._slots):
            if prefer_releasing and slot.state != VoiceState.RELEASING:
                continue
            if not found:
                best_idx = i
                found = True
                continue
            best = self._slots[best_idx]
            if policy == StealPolicy.OLDEST:
                better = slot.age < best.age
            elif policy == StealPolicy.QUIETEST:
                better = slot.amp_level < best.amp_level or (
                    slot.amp_level == best.amp_level and slot.age < best.age
                )
            elif policy == StealPolicy.LOWEST:
                better = slot.note < best.note or (
                    slot.note == best.note and slot.age < best.age
                )
            else:
                better = slot.note > best.note or (
                    slot.note == best.note and slot.age < best.age
                )
            if better:
                best_idx = i
        return best_idx

    def allocate(
        self, channel: int, note: int, velocity: float
    ) -> AllocationOutcome:
        """Allocate or steal a slot for ``(channel, note, velocity)``."""
        ch = _validate_channel(channel)
        n = _validate_note(note)
        vel = flush_coeff(validate_unit("velocity", velocity))

        for idx, s in enumerate(self._slots):
            if s.state != VoiceState.IDLE and s.channel == ch and s.note == n:
                self._assign_slot(idx, ch, n, vel)
                return AllocationOutcome(slot=idx, stolen=False)

        for idx, s in enumerate(self._slots):
            if s.state == VoiceState.IDLE:
                self._assign_slot(idx, ch, n, vel)
                return AllocationOutcome(slot=idx, stolen=False)

        releasing_exists = any(
            s.state == VoiceState.RELEASING for s in self._slots
        )
        idx = self._pick_steal_candidate(releasing_exists)
        self._assign_slot(idx, ch, n, vel)
        return AllocationOutcome(slot=idx, stolen=True)

    def release_note(self, channel: int, note: int) -> int:
        """Mark active voices matching ``(channel, note)`` as releasing."""
        ch = _validate_channel(channel)
        n = _validate_note(note)
        count = 0
        for idx, slot in enumerate(self._slots):
            if (
                slot.state == VoiceState.ACTIVE
                and slot.channel == ch
                and slot.note == n
            ):
                self._slots[idx] = VoiceSlot(
                    state=VoiceState.RELEASING,
                    channel=slot.channel,
                    note=slot.note,
                    velocity=slot.velocity,
                    age=slot.age,
                    amp_level=slot.amp_level,
                    pitch_bend_semitones=slot.pitch_bend_semitones,
                    aftertouch=slot.aftertouch,
                    cc74=slot.cc74,
                )
                count += 1
        return count

    def set_amp_level(self, slot: int, level: float) -> None:
        """Update instantaneous envelope level on slot for ``StealPolicy.QUIETEST``."""
        if (
            isinstance(slot, bool)
            or not isinstance(slot, int)
            or slot < 0
            or slot >= self._max_voices
        ):
            raise SynthError.out_of_range("voice_slot")
        clean = flush_coeff(validate_unit("amp_level", level))
        s = self._slots[slot]
        self._slots[slot] = VoiceSlot(
            state=s.state,
            channel=s.channel,
            note=s.note,
            velocity=s.velocity,
            age=s.age,
            amp_level=clean,
            pitch_bend_semitones=s.pitch_bend_semitones,
            aftertouch=s.aftertouch,
            cc74=s.cc74,
        )

    def mark_idle(self, slot: int) -> None:
        """Mark a slot as idle when its envelopes finish releasing."""
        if (
            isinstance(slot, bool)
            or not isinstance(slot, int)
            or slot < 0
            or slot >= self._max_voices
        ):
            raise SynthError.out_of_range("voice_slot")
        s = self._slots[slot]
        self._slots[slot] = VoiceSlot(
            state=VoiceState.IDLE,
            channel=s.channel,
            note=s.note,
            velocity=s.velocity,
            age=s.age,
            amp_level=0.0,
            pitch_bend_semitones=s.pitch_bend_semitones,
            aftertouch=s.aftertouch,
            cc74=s.cc74,
        )

    def set_channel_pitch_bend(self, channel: int, semitones: float) -> None:
        """Set channel pitch bend in semitones (``-96.0..=96.0``)."""
        ch = _validate_channel(channel)
        bend = flush_denormal(
            validate_range(
                "pitch_bend_semitones",
                semitones,
                -MAX_PITCH_BEND_SEMITONES,
                MAX_PITCH_BEND_SEMITONES,
            )
        )
        self._channel_bend[ch] = bend
        for idx, slot in enumerate(self._slots):
            if slot.state != VoiceState.IDLE and slot.channel == ch:
                self._slots[idx] = VoiceSlot(
                    state=slot.state,
                    channel=slot.channel,
                    note=slot.note,
                    velocity=slot.velocity,
                    age=slot.age,
                    amp_level=slot.amp_level,
                    pitch_bend_semitones=bend,
                    aftertouch=slot.aftertouch,
                    cc74=slot.cc74,
                )

    def set_channel_aftertouch(self, channel: int, value: float) -> None:
        """Set channel-wide aftertouch (``0.0..=1.0``)."""
        ch = _validate_channel(channel)
        at = flush_coeff(validate_unit("aftertouch", value))
        self._channel_aftertouch[ch] = at
        for idx, slot in enumerate(self._slots):
            if slot.state != VoiceState.IDLE and slot.channel == ch:
                self._slots[idx] = VoiceSlot(
                    state=slot.state,
                    channel=slot.channel,
                    note=slot.note,
                    velocity=slot.velocity,
                    age=slot.age,
                    amp_level=slot.amp_level,
                    pitch_bend_semitones=slot.pitch_bend_semitones,
                    aftertouch=at,
                    cc74=slot.cc74,
                )

    def set_note_aftertouch(
        self, channel: int, note: int, value: float
    ) -> None:
        """Set polyphonic key aftertouch for ``(channel, note)``."""
        ch = _validate_channel(channel)
        n = _validate_note(note)
        at = flush_coeff(validate_unit("aftertouch", value))
        for idx, slot in enumerate(self._slots):
            if (
                slot.state != VoiceState.IDLE
                and slot.channel == ch
                and slot.note == n
            ):
                self._slots[idx] = VoiceSlot(
                    state=slot.state,
                    channel=slot.channel,
                    note=slot.note,
                    velocity=slot.velocity,
                    age=slot.age,
                    amp_level=slot.amp_level,
                    pitch_bend_semitones=slot.pitch_bend_semitones,
                    aftertouch=at,
                    cc74=slot.cc74,
                )

    def set_channel_cc74(self, channel: int, value: float) -> None:
        """Set channel CC74 brightness / morph controller (``0.0..=1.0``)."""
        ch = _validate_channel(channel)
        cc = flush_coeff(validate_unit("cc74", value))
        self._channel_cc74[ch] = cc
        for idx, slot in enumerate(self._slots):
            if slot.state != VoiceState.IDLE and slot.channel == ch:
                self._slots[idx] = VoiceSlot(
                    state=slot.state,
                    channel=slot.channel,
                    note=slot.note,
                    velocity=slot.velocity,
                    age=slot.age,
                    amp_level=slot.amp_level,
                    pitch_bend_semitones=slot.pitch_bend_semitones,
                    aftertouch=slot.aftertouch,
                    cc74=cc,
                )
