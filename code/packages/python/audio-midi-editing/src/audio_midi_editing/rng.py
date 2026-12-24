"""Deterministic SplitMix64 PRNG matching
``coding_adventures_test_bootstrap.prng.SplitMix64``.

Used for reproducible humanization jitter and random arpeggiator ordering.
Never relies on OS entropy or global mutable state (``capabilities: []``).
"""

from __future__ import annotations

from audio_midi_editing.error import (
    I64_MAX,
    MidiEditError,
    validate_int_no_bool,
    validate_u64,
)

_MASK64: int = 0xFFFF_FFFF_FFFF_FFFF
_GOLDEN_GAMMA: int = 0x9E37_79B9_7F4A_7C15
_MIX_MUL1: int = 0xBF58_476D_1CE4_E5B9
_MIX_MUL2: int = 0x94D0_49BB_1331_11EB


class SplitMix64:
    """Deterministic 64-bit SplitMix64 PRNG."""

    __slots__ = ("_state",)

    def __init__(self, seed: int = 0) -> None:
        s = validate_u64("seed", seed)
        self._state = s & _MASK64

    @property
    def state(self) -> int:
        """Current internal 64-bit state."""
        return self._state

    def next_u64(self) -> int:
        """Advance state and return the next 64-bit pseudo-random word."""
        self._state = (self._state + _GOLDEN_GAMMA) & _MASK64
        z = self._state
        z = ((z ^ (z >> 30)) * _MIX_MUL1) & _MASK64
        z = ((z ^ (z >> 27)) * _MIX_MUL2) & _MASK64
        return (z ^ (z >> 31)) & _MASK64

    def bounded_u64(self, n: int) -> int:
        """Unbiased uniformly distributed integer in ``0..n`` for ``n >= 1``
        (returns ``0`` for ``n == 0`` matching Rust ``SplitMix64::bounded_u64``).
        """
        bound = validate_int_no_bool("n", n)
        if bound < 0 or bound > (1 << 64):
            raise MidiEditError.invalid_parameter(
                "n", f"n must be in 0..=2^64, got {bound}"
            )
        if bound <= 1:
            return 0
        if bound == (1 << 64):
            return self.next_u64()
        # Spell out 2^64 - n explicitly in Python (unlike unsigned wrapping -n).
        threshold = ((1 << 64) - bound) % bound
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % bound

    def bounded(self, n: int) -> int:
        """Alias for ``bounded_u64``."""
        return self.bounded_u64(n)

    def signed_range(self, max_abs: int) -> int:
        """Uniformly distributed signed integer in ``[-capped, +capped]`` where
        ``capped = min(max_abs, I64_MAX)``.
        """
        ma = validate_u64("max_abs", max_abs)
        if ma == 0:
            return 0
        capped = min(ma, I64_MAX)
        span = capped * 2 + 1
        r = self.bounded_u64(span)
        return r - capped

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, SplitMix64):
            return NotImplemented
        return self._state == other._state

    def __repr__(self) -> str:
        return f"SplitMix64(state=0x{self._state:016x})"
