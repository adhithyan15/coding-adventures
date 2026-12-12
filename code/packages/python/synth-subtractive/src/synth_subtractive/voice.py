"""Deterministic polyphonic voice allocator with MPE expression state (`SYN01`)."""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum

from synth_subtractive.error import (
    MAX_PITCH_BEND_SEMITONES,
    U64_MASK,
    SynthError,
    flush_coeff,
    validate_midi_channel,
    validate_midi_note,
    validate_range,
    validate_unit,
    validate_voices,
)


class StealPolicy(Enum):
    """Voice stealing policy applied when all polyphonic voice slots are active."""

    OLDEST = "Oldest"
    QUIETEST = "Quietest"
    LOWEST = "Lowest"
    HIGHEST = "Highest"


@dataclass
class VoiceSlot:
    """Publicly observable state of an allocated polyphonic voice slot."""

    active: bool = False
    held: bool = False
    channel: int = 0
    note: int = 60
    velocity: float = 0.0
    aftertouch: float = 0.0
    cc74: float = 0.0
    pitch_bend_semitones: float = 0.0
    amp_level: float = 0.0
    age: int = 0

    def clone(self) -> VoiceSlot:
        """Return an independent copy of this voice slot."""
        return VoiceSlot(
            active=self.active,
            held=self.held,
            channel=self.channel,
            note=self.note,
            velocity=self.velocity,
            aftertouch=self.aftertouch,
            cc74=self.cc74,
            pitch_bend_semitones=self.pitch_bend_semitones,
            amp_level=self.amp_level,
            age=self.age,
        )


class VoiceAllocator:
    """Deterministic fixed-capacity polyphonic voice allocator (``1..=MAX_VOICES``)."""

    __slots__ = (
        "_channel_aftertouch",
        "_channel_bend",
        "_channel_cc74",
        "_max_voices",
        "_next_age",
        "_slots",
        "_steal_policy",
    )

    def __init__(self, max_voices: int, steal_policy: StealPolicy) -> None:
        count = validate_voices(max_voices)
        if not isinstance(steal_policy, StealPolicy):
            raise SynthError.out_of_range("steal_policy", "expected StealPolicy")
        self._max_voices: int = count
        self._steal_policy: StealPolicy = steal_policy
        self._slots: list[VoiceSlot] = [VoiceSlot() for _ in range(count)]
        self._next_age: int = 1
        self._channel_bend: list[float] = [0.0] * 16
        self._channel_aftertouch: list[float] = [0.0] * 16
        self._channel_cc74: list[float] = [0.0] * 16

    def clone(self) -> VoiceAllocator:
        """Return an independent copy of this voice allocator."""
        copy = VoiceAllocator.__new__(VoiceAllocator)
        copy._max_voices = self._max_voices
        copy._steal_policy = self._steal_policy
        copy._slots = [s.clone() for s in self._slots]
        copy._next_age = self._next_age
        copy._channel_bend = list(self._channel_bend)
        copy._channel_aftertouch = list(self._channel_aftertouch)
        copy._channel_cc74 = list(self._channel_cc74)
        return copy

    def max_voices(self) -> int:
        """Return the configured maximum voice polyphony."""
        return self._max_voices

    def steal_policy(self) -> StealPolicy:
        """Return the active voice-stealing policy."""
        return self._steal_policy

    def set_steal_policy(self, policy: StealPolicy) -> None:
        """Update the voice-stealing policy."""
        if not isinstance(policy, StealPolicy):
            raise SynthError.out_of_range("steal_policy", "expected StealPolicy")
        self._steal_policy = policy

    def active_count(self) -> int:
        """Return the number of currently active voices."""
        return sum(1 for s in self._slots if s.active)

    def slots(self) -> list[VoiceSlot]:
        """Return defensive copies of all voice slots."""
        return [s.clone() for s in self._slots]

    def reset(self) -> None:
        """Reset all voice slots and per-channel MPE state to defaults."""
        self._slots = [VoiceSlot() for _ in range(self._max_voices)]
        self._next_age = 1
        self._channel_bend = [0.0] * 16
        self._channel_aftertouch = [0.0] * 16
        self._channel_cc74 = [0.0] * 16

    def allocate(self, channel: int, note: int, velocity: float) -> tuple[int, bool]:
        """Allocate a voice slot for ``(channel, note, velocity)``."""
        ch = validate_midi_channel(channel)
        n = validate_midi_note(note)
        vel = validate_unit("velocity", velocity)
        if vel == 0.0:
            raise SynthError.out_of_range(
                "velocity",
                "allocate requires velocity > 0.0; use release() for note-off",
            )

        age = self._next_age
        self._next_age = (self._next_age + 1) & U64_MASK

        for idx, s in enumerate(self._slots):
            if s.active and s.held and s.channel == ch and s.note == n:
                self._assign_slot(idx, ch, n, vel, age)
                return (idx, False)

        for idx, s in enumerate(self._slots):
            if not s.active:
                self._assign_slot(idx, ch, n, vel, age)
                return (idx, False)

        victim = self._select_victim()
        self._assign_slot(victim, ch, n, vel, age)
        return (victim, True)

    def _assign_slot(
        self, idx: int, channel: int, note: int, velocity: float, age: int
    ) -> None:
        slot = self._slots[idx]
        slot.active = True
        slot.held = True
        slot.channel = channel
        slot.note = note
        slot.velocity = flush_coeff(velocity)
        slot.aftertouch = self._channel_aftertouch[channel]
        slot.cc74 = self._channel_cc74[channel]
        slot.pitch_bend_semitones = self._channel_bend[channel]
        slot.age = age

    def _select_victim(self) -> int:
        best_idx = 0
        policy = self._steal_policy
        for idx in range(1, len(self._slots)):
            cand = self._slots[idx]
            best = self._slots[best_idx]
            if policy is StealPolicy.OLDEST:
                better = cand.age < best.age
            elif policy is StealPolicy.QUIETEST:
                if cand.amp_level != best.amp_level:
                    better = cand.amp_level < best.amp_level
                else:
                    better = cand.age < best.age
            elif policy is StealPolicy.LOWEST:
                if cand.note != best.note:
                    better = cand.note < best.note
                else:
                    better = cand.age < best.age
            else:
                if cand.note != best.note:
                    better = cand.note > best.note
                else:
                    better = cand.age < best.age
            if better:
                best_idx = idx
        return best_idx

    def release(self, channel: int, note: int) -> list[int]:
        """Mark active held voices matching ``(channel, note)`` as released."""
        ch = validate_midi_channel(channel)
        n = validate_midi_note(note)
        released: list[int] = []
        for idx, slot in enumerate(self._slots):
            if slot.active and slot.held and slot.channel == ch and slot.note == n:
                slot.held = False
                released.append(idx)
        return released

    def release_all(self) -> list[int]:
        """Mark all currently held voices as released and return their indices."""
        released: list[int] = []
        for idx, slot in enumerate(self._slots):
            if slot.active and slot.held:
                slot.held = False
                released.append(idx)
        return released

    def set_amp_level(self, slot: int, level: float) -> None:
        """Update a slot's cached amplitude envelope level."""
        if isinstance(slot, bool) or not isinstance(slot, int):
            raise SynthError.out_of_range("slot", "slot must be an integer")
        if slot < 0 or slot >= self._max_voices:
            raise SynthError.out_of_range(
                "slot", f"{slot} not in 0..{self._max_voices}"
            )
        valid = flush_coeff(validate_unit("amp_level", level))
        self._slots[slot].amp_level = valid

    def mark_idle(self, slot: int) -> None:
        """Mark a slot idle once its amplitude envelope finishes releasing."""
        if (
            isinstance(slot, int)
            and not isinstance(slot, bool)
            and 0 <= slot < len(self._slots)
        ):
            s = self._slots[slot]
            s.active = False
            s.held = False
            s.amp_level = 0.0

    def set_channel_pitch_bend(self, channel: int, semitones: float) -> None:
        """Apply MPE per-channel pitch bend (``-96.0..=96.0`` semitones)."""
        ch = validate_midi_channel(channel)
        bend = flush_coeff(
            validate_range(
                "pitch_bend_semitones",
                semitones,
                -MAX_PITCH_BEND_SEMITONES,
                MAX_PITCH_BEND_SEMITONES,
            )
        )
        self._channel_bend[ch] = bend
        for slot in self._slots:
            if slot.active and slot.channel == ch:
                slot.pitch_bend_semitones = bend

    def set_channel_aftertouch(self, channel: int, value: float) -> None:
        """Apply per-channel aftertouch (``0.0..=1.0``)."""
        ch = validate_midi_channel(channel)
        at = flush_coeff(validate_unit("aftertouch", value))
        self._channel_aftertouch[ch] = at
        for slot in self._slots:
            if slot.active and slot.channel == ch:
                slot.aftertouch = at

    def set_note_aftertouch(self, channel: int, note: int, value: float) -> None:
        """Apply polyphonic key aftertouch (``0.0..=1.0``) to ``(channel, note)``."""
        ch = validate_midi_channel(channel)
        n = validate_midi_note(note)
        at = flush_coeff(validate_unit("aftertouch", value))
        for slot in self._slots:
            if slot.active and slot.channel == ch and slot.note == n:
                slot.aftertouch = at

    def set_channel_cc74(self, channel: int, value: float) -> None:
        """Apply MPE CC#74 timbre/slide (``0.0..=1.0``)."""
        ch = validate_midi_channel(channel)
        cc = flush_coeff(validate_unit("cc74", value))
        self._channel_cc74[ch] = cc
        for slot in self._slots:
            if slot.active and slot.channel == ch:
                slot.cc74 = cc
