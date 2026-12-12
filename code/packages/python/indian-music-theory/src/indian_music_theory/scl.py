"""Bounded, regex-free Scala (``.scl``) scale file parser and exporter (`IND01`).

Iterative line-by-line scanner enforcing ``MAX_SCL_BYTES = 65_536`` and
``MAX_SCL_DEGREES = 128`` with zero regexes (**CWE-1333**) and zero recursion
(**CWE-674**).
"""

from __future__ import annotations

import math
from dataclasses import dataclass

from indian_music_theory.error import (
    _MAX_INT_FOR_FLOAT,
    I32_MAX,
    I32_MIN,
    SUBNORMAL_THRESHOLD,
    U64_MAX,
    MusicTheoryError,
    bound_utf8_prefix,
    validate_int_range,
    validate_sequence,
)
from indian_music_theory.shruti import SHRUTI_TABLE, RationalRatio, validate_sa_hz

MAX_SCL_BYTES: int = 65_536
"""Maximum accepted Scala ``.scl`` document length in bytes (64 KiB, **CWE-400**)."""

MAX_SCL_DEGREES: int = 128
"""Maximum accepted degree count in a Scala ``.scl`` document (**CWE-400**)."""

MAX_SCL_CENTS: float = 12_000.0
"""Maximum cent value accepted on a single ``.scl`` pitch line (10 octaves)."""

MAX_SCL_DESCRIPTION_BYTES: int = 512
"""Maximum retained description UTF-8 byte length."""


@dataclass(frozen=True, slots=True)
class SclPitch:
    """A single degree entry in a parsed Scala ``.scl`` tuning scale."""

    ratio: RationalRatio | None = None
    cents: float | None = None

    def __post_init__(self) -> None:
        if (self.ratio is None) == (self.cents is None):
            raise MusicTheoryError.invalid_input(
                "SclPitch must specify exactly one of ratio or cents"
            )
        if self.ratio is not None and not isinstance(self.ratio, RationalRatio):
            raise MusicTheoryError.invalid_input("ratio must be a RationalRatio")
        if self.cents is not None:
            if isinstance(self.cents, bool) or not isinstance(
                self.cents, int | float
            ):
                raise MusicTheoryError.invalid_input("cents must be a float")
            if isinstance(self.cents, int) and abs(self.cents) > _MAX_INT_FOR_FLOAT:
                raise MusicTheoryError.invalid_input(
                    "cents integer magnitude exceeds finite float range"
                )

    @classmethod
    def Ratio(cls, ratio: RationalRatio) -> SclPitch:
        """Construct a rational ``SclPitch`` entry."""
        return cls(ratio=ratio, cents=None)

    @classmethod
    def Cents(cls, cents: float) -> SclPitch:
        """Construct a cent-offset ``SclPitch`` entry."""
        if isinstance(cents, bool) or not isinstance(cents, int | float):
            raise MusicTheoryError.invalid_input("cents must be a float")
        if isinstance(cents, int) and abs(cents) > _MAX_INT_FOR_FLOAT:
            raise MusicTheoryError.invalid_input(
                "cents integer magnitude exceeds finite float range"
            )
        return cls(ratio=None, cents=float(cents))

    def to_cents(self) -> float:
        """Return the interval in cents relative to the scale root."""
        if self.ratio is not None:
            return self.ratio.to_cents()
        assert self.cents is not None
        if isinstance(self.cents, int) and abs(self.cents) > _MAX_INT_FOR_FLOAT:
            raise MusicTheoryError.invalid_input(
                "cents integer magnitude exceeds finite float range"
            )
        return float(self.cents)

    def to_multiplier(self) -> float:
        """Return the linear frequency multiplier relative to the scale root."""
        if self.ratio is not None:
            return self.ratio.to_f64()
        assert self.cents is not None
        if isinstance(self.cents, int) and abs(self.cents) > _MAX_INT_FOR_FLOAT:
            return math.inf if self.cents > 0 else 0.0
        c = float(self.cents)
        if not math.isfinite(c):
            return math.nan
        try:
            return math.pow(2.0, c / 1200.0)
        except OverflowError:
            return math.inf


@dataclass(slots=True)
class ScalaScale:
    """Parsed Scala ``.scl`` tuning scale."""

    description: str
    degrees: list[SclPitch]

    def __post_init__(self) -> None:
        if not isinstance(self.description, str):
            raise MusicTheoryError.invalid_input("description must be a str")
        raw_degrees = validate_sequence(
            "degrees", self.degrees, max_len=MAX_SCL_DEGREES
        )
        clean: list[SclPitch] = []
        for pitch in raw_degrees:
            if not isinstance(pitch, SclPitch):
                raise MusicTheoryError.invalid_input(
                    "all scale degrees must be SclPitch instances"
                )
            clean.append(pitch)
        self.degrees = clean

    def period_multiplier(self) -> float:
        """Return the octave/period multiplier (last degree, or ``2.0`` if empty)."""
        if not self.degrees:
            return 2.0
        return self.degrees[-1].to_multiplier()

    def frequency_for_degree(self, base_hz: float, degree: int) -> float:
        """Compute frequency in Hz for a 0-based scale ``degree``."""
        base = validate_sa_hz(base_hz)
        deg = validate_int_range("degree", degree, I32_MIN, I32_MAX)
        if not self.degrees:
            if deg == 0:
                return base
            raise MusicTheoryError.invalid_input(
                "0-degree Scala scale only defines degree 0"
            )
        if deg < -1024 or deg > 1024:
            raise MusicTheoryError.invalid_input(
                f"degree must be within [-1024, 1024], got {deg}"
            )

        length = len(self.degrees)
        octave, step = divmod(deg, length)
        period = self.period_multiplier()
        if not math.isfinite(period) or period <= 0.0:
            raise MusicTheoryError.invalid_input("invalid scale period")

        step_mult = 1.0 if step == 0 else self.degrees[step - 1].to_multiplier()
        if not math.isfinite(step_mult) or step_mult <= 0.0:
            raise MusicTheoryError.invalid_input(
                "invalid scale degree multiplier"
            )

        try:
            hz = base * (period**octave) * step_mult
        except OverflowError as exc:
            raise MusicTheoryError.overflow(
                "computed Scala frequency underflowed or is non-finite"
            ) from exc
        if not math.isfinite(hz) or hz < SUBNORMAL_THRESHOLD:
            raise MusicTheoryError.overflow(
                "computed Scala frequency underflowed or is non-finite"
            )
        return hz


def _parse_strict_u64(raw: str) -> int:
    if not raw:
        raise MusicTheoryError.malformed_scale(
            "expected unsigned ASCII integer in ratio"
        )
    for ch in raw:
        if ch < "0" or ch > "9":
            raise MusicTheoryError.malformed_scale(
                "expected unsigned ASCII integer in ratio"
            )
    stripped = raw.lstrip("0") or "0"
    if len(stripped) > 20:
        raise MusicTheoryError.malformed_scale("integer overflow in ratio")
    val = int(stripped)
    if val > U64_MAX:
        raise MusicTheoryError.malformed_scale("integer overflow in ratio")
    return val


def _extract_pitch_token(line: str) -> str:
    bang_idx = line.find("!")
    before_comment = line if bang_idx == -1 else line[:bang_idx]
    trimmed = before_comment.strip()
    if not trimmed:
        raise MusicTheoryError.malformed_scale("empty pitch line")
    return trimmed.split()[0]


def _parse_pitch_token(token: str) -> SclPitch:
    if "." in token:
        if "/" in token:
            raise MusicTheoryError.malformed_scale(
                "pitch line cannot mix '.' cents and '/' ratio"
            )
        if "_" in token:
            raise MusicTheoryError.malformed_scale("invalid cents literal")
        try:
            cents = float(token)
        except ValueError as exc:
            raise MusicTheoryError.malformed_scale(
                "invalid cents literal"
            ) from exc
        if not math.isfinite(cents) or cents <= 0.0 or cents > MAX_SCL_CENTS:
            raise MusicTheoryError.malformed_scale(
                f"cents must be finite and in (0, {MAX_SCL_CENTS}], got {cents}"
            )
        return SclPitch.Cents(cents)

    if "/" in token:
        num_str, den_str = token.split("/", 1)
        if "/" in den_str:
            raise MusicTheoryError.malformed_scale(
                "ratio line contains multiple '/' separators"
            )
        num = _parse_strict_u64(num_str)
        den = _parse_strict_u64(den_str)
        try:
            ratio = RationalRatio.new(num, den)
        except MusicTheoryError as exc:
            if exc.kind == "InvalidInput":
                raise MusicTheoryError.malformed_scale(exc.message) from exc
            raise
        if ratio.num <= ratio.den:
            raise MusicTheoryError.malformed_scale(
                "Scala pitch ratio must be > 1/1 (strictly positive cents)"
            )
        return SclPitch.Ratio(ratio)

    num = _parse_strict_u64(token)
    try:
        ratio = RationalRatio.new(num, 1)
    except MusicTheoryError as exc:
        if exc.kind == "InvalidInput":
            raise MusicTheoryError.malformed_scale(exc.message) from exc
        raise
    if ratio.num <= ratio.den:
        raise MusicTheoryError.malformed_scale(
            "Scala pitch ratio must be > 1/1 (strictly positive cents)"
        )
    return SclPitch.Ratio(ratio)


def parse_scl(input_text: str) -> ScalaScale:
    """Parse a Scala (``.scl``) tuning document iteratively with strict caps."""
    if not isinstance(input_text, str):
        raise MusicTheoryError.invalid_input("Scala .scl input must be a str")
    if len(input_text) > MAX_SCL_BYTES:
        raise MusicTheoryError.capacity_exceeded(
            f"Scala .scl input exceeds {MAX_SCL_BYTES} bytes"
        )
    byte_len = len(input_text.encode("utf-8"))
    if byte_len > MAX_SCL_BYTES:
        raise MusicTheoryError.capacity_exceeded(
            f"Scala .scl input exceeds {MAX_SCL_BYTES} bytes (got {byte_len})"
        )
    if not input_text:
        raise MusicTheoryError.malformed_scale("empty Scala .scl input")

    lines = input_text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()

    description: str | None = None
    expected_degrees: int | None = None
    degrees: list[SclPitch] = []

    for raw_line in lines:
        line = raw_line.rstrip("\r")
        if line.lstrip().startswith("!"):
            continue

        if description is None:
            description = bound_utf8_prefix(
                line.strip(), MAX_SCL_DESCRIPTION_BYTES
            )
            continue

        if expected_degrees is None:
            count = _parse_strict_u64(line.strip())
            if count > MAX_SCL_DEGREES:
                raise MusicTheoryError.capacity_exceeded(
                    f"Scala degree count {count} exceeds "
                    f"MAX_SCL_DEGREES ({MAX_SCL_DEGREES})"
                )
            expected_degrees = count
            continue

        if len(degrees) >= expected_degrees:
            if not line.strip():
                continue
            raise MusicTheoryError.malformed_scale(
                f"extra pitch line beyond declared {expected_degrees} degrees"
            )

        token = _extract_pitch_token(line)
        degrees.append(_parse_pitch_token(token))

    if description is None:
        raise MusicTheoryError.malformed_scale(
            "missing description line in Scala .scl file"
        )
    if expected_degrees is None:
        raise MusicTheoryError.malformed_scale(
            "missing degree count line in Scala .scl file"
        )
    if len(degrees) != expected_degrees:
        raise MusicTheoryError.malformed_scale(
            f"declared {expected_degrees} degrees, but parsed {len(degrees)}"
        )

    return ScalaScale(description=description, degrees=degrees)


def export_22_shruti_scl() -> str:
    """Export the canonical 22-Shruti scale as a valid Scala ``.scl`` string."""
    lines = [
        "! Canonical 22-Shruti Just Intonation Scale (IND01)",
        "22-Shruti",
        "22",
        "!",
    ]
    for info in SHRUTI_TABLE[1:]:
        lines.append(f"{info.ratio.num}/{info.ratio.den} ! {info.name}")
    lines.append("2/1 ! Tara Shadja")
    return "\n".join(lines) + "\n"
