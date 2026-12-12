"""22-Shruti exact-rational tuning & just intonation engine (`IND01`).

Indian classical music divides the octave (*Saptak*) into 22 microtonal
intervals called *Shrutis*. Each Shruti is an exact just-intonation frequency
ratio ``num / den`` relative to the tonic *Shadja* (*Sa*). All rational
arithmetic uses explicit ``u64``/``u128`` checked bounds (**CWE-190**) and
iterative Euclidean GCD reduction (**CWE-674**).
"""

from __future__ import annotations

import math
from dataclasses import dataclass

from indian_music_theory.error import (
    I32_MAX,
    I32_MIN,
    SUBNORMAL_THRESHOLD,
    U8_MAX,
    U64_MAX,
    U128_MAX,
    MusicTheoryError,
    validate_finite_range,
    validate_int_range,
)

SHRUTI_COUNT: int = 22
"""Number of canonical Shrutis in an octave (*Saptak*)."""

MIN_SA_HZ: float = 20.0
"""Minimum allowed tonic *Sa* frequency in Hertz (**CWE-20**)."""

MAX_SA_HZ: float = 2000.0
"""Maximum allowed tonic *Sa* frequency in Hertz (**CWE-20**)."""

DEFAULT_SA_HZ: float = 261.625_565_300_598_6
"""Default concert tonic *Sa* frequency (C4 in equal-tempered A4=440 Hz)."""

MIN_OCTAVE_SHIFT: int = -8
"""Minimum allowed octave shift relative to middle *Madhya Saptak*."""

MAX_OCTAVE_SHIFT: int = 8
"""Maximum allowed octave shift relative to middle *Madhya Saptak*."""


def gcd_u64(a: int, b: int) -> int:
    """Compute greatest common divisor of two ``u64`` integers iteratively."""
    x = validate_int_range("a", a, 0, U64_MAX)
    y = validate_int_range("b", b, 0, U64_MAX)
    while y != 0:
        x, y = y, x % y
    return x


def gcd_u128(a: int, b: int) -> int:
    """Compute greatest common divisor of two ``u128`` integers iteratively."""
    x = validate_int_range("a", a, 0, U128_MAX)
    y = validate_int_range("b", b, 0, U128_MAX)
    while y != 0:
        x, y = y, x % y
    return x


def validate_sa_hz(sa_hz: float) -> float:
    """Validate that tonic *Sa* frequency is finite and in ``[20.0, 2000.0]`` Hz."""
    return validate_finite_range(
        "sa_hz", sa_hz, MIN_SA_HZ, MAX_SA_HZ, flush_ftz=False
    )


@dataclass(frozen=True, order=False, slots=True)
class RationalRatio:
    """Exact positive rational pitch ratio ``num / den`` within ``u64`` bounds."""

    num: int
    den: int

    def __post_init__(self) -> None:
        validate_int_range("num", self.num, 0, U64_MAX)
        validate_int_range("den", self.den, 0, U64_MAX)

    def _ensure_positive(self) -> None:
        if self.num == 0 or self.den == 0:
            raise MusicTheoryError.invalid_input(
                "rational pitch ratio numerator and denominator must both be > 0"
            )

    @classmethod
    def new(cls, num: int, den: int) -> RationalRatio:
        """Construct a reduced positive rational ratio ``num / den``."""
        n = validate_int_range("num", num, 0, U64_MAX)
        d = validate_int_range("den", den, 0, U64_MAX)
        if n == 0 or d == 0:
            raise MusicTheoryError.invalid_input(
                "rational pitch ratio numerator and denominator must both be > 0"
            )
        g = gcd_u64(n, d)
        return cls(num=n // g, den=d // g)

    def checked_mul(self, other: RationalRatio) -> RationalRatio:
        """Multiply two ratios with cross-term GCD reduction and ``u128`` checks."""
        if not isinstance(other, RationalRatio):
            raise MusicTheoryError.invalid_input(
                "other must be a RationalRatio"
            )
        self._ensure_positive()
        other._ensure_positive()
        g1 = gcd_u64(self.num, other.den)
        g2 = gcd_u64(other.num, self.den)
        a = self.num // g1
        b = other.num // g2
        c = self.den // g2
        d = other.den // g1

        num_wide = a * b
        if num_wide > U128_MAX:
            raise MusicTheoryError.overflow(
                "rational multiplication numerator overflow"
            )
        den_wide = c * d
        if den_wide > U128_MAX:
            raise MusicTheoryError.overflow(
                "rational multiplication denominator overflow"
            )

        g = gcd_u128(num_wide, den_wide)
        num_reduced = num_wide // g
        den_reduced = den_wide // g
        if num_reduced > U64_MAX:
            raise MusicTheoryError.overflow("rational numerator exceeds u64")
        if den_reduced > U64_MAX:
            raise MusicTheoryError.overflow("rational denominator exceeds u64")
        return RationalRatio(num=num_reduced, den=den_reduced)

    def recip(self) -> RationalRatio:
        """Return the reciprocal ``den / num``."""
        return RationalRatio(num=self.den, den=self.num)

    def checked_div(self, other: RationalRatio) -> RationalRatio:
        """Divide ``self`` by ``other`` using exact checked multiplication."""
        if not isinstance(other, RationalRatio):
            raise MusicTheoryError.invalid_input(
                "other must be a RationalRatio"
            )
        self._ensure_positive()
        other._ensure_positive()
        return self.checked_mul(other.recip())

    def normalize_to_octave(self) -> RationalRatio:
        """Fold any positive rational ratio by powers of 2 into ``[1/1, 2/1)``."""
        self._ensure_positive()
        num = self.num
        den = self.den

        while num < den:
            num *= 2
            if num > U128_MAX:
                raise MusicTheoryError.overflow("octave fold numerator overflow")
        while num >= den * 2:
            den *= 2
            if den > U128_MAX:
                raise MusicTheoryError.overflow(
                    "octave fold denominator overflow"
                )

        g = gcd_u128(num, den)
        reduced_num = num // g
        reduced_den = den // g
        if reduced_num > U64_MAX:
            raise MusicTheoryError.overflow("normalized numerator exceeds u64")
        if reduced_den > U64_MAX:
            raise MusicTheoryError.overflow(
                "normalized denominator exceeds u64"
            )
        return RationalRatio(num=reduced_num, den=reduced_den)

    def to_f64(self) -> float:
        """Convert ratio to float (returns ``NaN`` if ``num == 0`` or ``den == 0``)."""
        if self.num == 0 or self.den == 0:
            return math.nan
        return self.num / self.den

    def to_cents(self) -> float:
        """Convert ratio to cents relative to ``1/1`` (``1200 * log2(num/den)``)."""
        if self.num == 0 or self.den == 0:
            return math.nan
        return 1200.0 * math.log2(self.to_f64())

    def to_frequency_hz(self, sa_hz: float, octave_shift: int) -> float:
        """Compute frequency in Hz for ``sa_hz`` and ``octave_shift`` in ``[-8, 8]``."""
        self._ensure_positive()
        sa = validate_sa_hz(sa_hz)
        shift = validate_int_range(
            "octave_shift", octave_shift, I32_MIN, I32_MAX
        )
        if shift < MIN_OCTAVE_SHIFT or shift > MAX_OCTAVE_SHIFT:
            raise MusicTheoryError.invalid_input(
                f"octave_shift must be within [{MIN_OCTAVE_SHIFT}, "
                f"{MAX_OCTAVE_SHIFT}], got {shift}"
            )
        hz = sa * self.to_f64() * math.ldexp(1.0, shift)
        if not math.isfinite(hz) or hz < SUBNORMAL_THRESHOLD:
            raise MusicTheoryError.overflow(
                "computed frequency is non-finite or underflowed"
            )
        return hz

    def _cmp_key(self, other: RationalRatio) -> int:
        lhs = self.num * other.den
        rhs = other.num * self.den
        if lhs != rhs:
            return -1 if lhs < rhs else 1
        if self.num != other.num:
            return -1 if self.num < other.num else 1
        if self.den != other.den:
            return -1 if self.den < other.den else 1
        return 0

    def __lt__(self, other: object) -> bool:
        if not isinstance(other, RationalRatio):
            return NotImplemented
        return self._cmp_key(other) < 0

    def __le__(self, other: object) -> bool:
        if not isinstance(other, RationalRatio):
            return NotImplemented
        return self._cmp_key(other) <= 0

    def __gt__(self, other: object) -> bool:
        if not isinstance(other, RationalRatio):
            return NotImplemented
        return self._cmp_key(other) > 0

    def __ge__(self, other: object) -> bool:
        if not isinstance(other, RationalRatio):
            return NotImplemented
        return self._cmp_key(other) >= 0

    def __str__(self) -> str:
        return f"{self.num}/{self.den}"


@dataclass(frozen=True, slots=True)
class ShrutiInfo:
    """Metadata for one of the 22 canonical Shrutis."""

    index: int
    name: str
    swara_symbol: str
    ratio: RationalRatio


SHRUTI_TABLE: tuple[ShrutiInfo, ...] = (
    ShrutiInfo(0, "Shadja (Sa)", "S", RationalRatio(1, 1)),
    ShrutiInfo(1, "Ekashruti Rishabh", "r1", RationalRatio(256, 243)),
    ShrutiInfo(2, "Dvishruti Rishabh", "r2", RationalRatio(16, 15)),
    ShrutiInfo(3, "Trishruti Rishabh", "R1", RationalRatio(10, 9)),
    ShrutiInfo(4, "Chatushruti Rishabh", "R2", RationalRatio(9, 8)),
    ShrutiInfo(5, "Ekashruti Gandhar", "g1", RationalRatio(32, 27)),
    ShrutiInfo(6, "Sadharana Gandhar", "g2", RationalRatio(6, 5)),
    ShrutiInfo(7, "Antara Gandhar", "G1", RationalRatio(5, 4)),
    ShrutiInfo(8, "Chyuta Madhyama Gandhar", "G2", RationalRatio(81, 64)),
    ShrutiInfo(9, "Shuddha Madhyama", "M1", RationalRatio(4, 3)),
    ShrutiInfo(10, "Ekashruti Madhyama", "M2", RationalRatio(27, 20)),
    ShrutiInfo(11, "Prati Madhyama", "m1", RationalRatio(45, 32)),
    ShrutiInfo(12, "Tivra Madhyama", "m2", RationalRatio(729, 512)),
    ShrutiInfo(13, "Panchama (Pa)", "P", RationalRatio(3, 2)),
    ShrutiInfo(14, "Ekashruti Dhaivat", "d1", RationalRatio(128, 81)),
    ShrutiInfo(15, "Dvishruti Dhaivat", "d2", RationalRatio(8, 5)),
    ShrutiInfo(16, "Trishruti Dhaivat", "D1", RationalRatio(5, 3)),
    ShrutiInfo(17, "Chatushruti Dhaivat", "D2", RationalRatio(27, 16)),
    ShrutiInfo(18, "Kaishiki Nishad", "n1", RationalRatio(16, 9)),
    ShrutiInfo(19, "Komal Nishad", "n2", RationalRatio(9, 5)),
    ShrutiInfo(20, "Kakali Nishad", "N1", RationalRatio(15, 8)),
    ShrutiInfo(21, "Chyuta Shadja Nishad", "N2", RationalRatio(243, 128)),
)
"""Canonical 22-Shruti just-intonation table."""


def shruti_ratio(index: int) -> RationalRatio:
    """Look up the exact rational ratio for Shruti ``index`` in ``0..21``."""
    idx = validate_int_range("index", index, 0, U8_MAX)
    if idx >= SHRUTI_COUNT:
        raise MusicTheoryError.invalid_input(
            f"shruti index must be in 0..{SHRUTI_COUNT}, got {idx}"
        )
    return SHRUTI_TABLE[idx].ratio


def shruti_info(index: int) -> ShrutiInfo:
    """Look up full metadata for Shruti ``index`` in ``0..21``."""
    idx = validate_int_range("index", index, 0, U8_MAX)
    if idx >= SHRUTI_COUNT:
        raise MusicTheoryError.invalid_input(
            f"shruti index must be in 0..{SHRUTI_COUNT}, got {idx}"
        )
    return SHRUTI_TABLE[idx]


def shruti_frequency_hz(
    index: int,
    sa_hz: float,
    octave_shift: int,
) -> float:
    """Compute frequency in Hz of Shruti ``index`` relative to ``sa_hz``."""
    ratio = shruti_ratio(index)
    return ratio.to_frequency_hz(sa_hz, octave_shift)
