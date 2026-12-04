"""Sympathetic *taraf* string bank coupled passively via bridge admittance (``IND02``).

Each *taraf* string is a high-Q digital waveguide driven by ``k * v_b`` where
``|bridge_admittance| < 1.0`` and total sympathetic strings ``<= MAX_TARAF_STRINGS``
(``16``). Matching partials accumulate energy via round-trip phase alignment
while off-resonance frequencies interfere destructively.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass

from indian_plucked_drone.error import (
    MAX_STRING_FREQ_HZ,
    MAX_TARAF_STRINGS,
    MIN_STRING_FREQ_HZ,
    U64_MAX,
    IndianInstrumentError,
    _flush_denormal_unchecked,
    _validate_finite_raw,
    validate_bridge_admittance,
    validate_frequency,
    validate_output_list,
    validate_range,
    validate_sample_rate,
    validate_taraf_count,
    validate_u64,
    validate_unit_interval,
)
from indian_plucked_drone.waveguide import PluckedString, StringParams


@dataclass(frozen=True, slots=True)
class TarafConfig:
    """Configuration for a sympathetic *taraf* string bank."""

    frequencies_hz: Sequence[float]
    bridge_admittance: float = 0.08
    decay: float = 0.9988
    damping: float = 0.24
    output_gain: float = 0.40

    def __post_init__(self) -> None:
        if isinstance(
            self.frequencies_hz, str | bytes | bytearray | memoryview
        ) or not isinstance(self.frequencies_hz, Sequence):
            raise IndianInstrumentError.out_of_range(
                "frequencies_hz", "frequencies_hz must be a sequence of floats"
            )
        validate_taraf_count(len(self.frequencies_hz))
        if isinstance(self.frequencies_hz, list):
            object.__setattr__(self, "frequencies_hz", tuple(self.frequencies_hz))

    @classmethod
    def sitar_yaman_11(cls, sa_hz: float) -> TarafConfig:
        """Standard 11-string *taraf* tuning in Raga Yaman (tonic ``sa_hz``)."""
        sa = validate_range("sa_hz", sa_hz, MIN_STRING_FREQ_HZ, MAX_STRING_FREQ_HZ)
        ratios = (
            15.0 / 16.0,
            1.0,
            9.0 / 8.0,
            5.0 / 4.0,
            45.0 / 32.0,
            3.0 / 2.0,
            5.0 / 3.0,
            15.0 / 8.0,
            2.0,
            9.0 / 4.0,
            5.0 / 2.0,
        )
        return cls(
            frequencies_hz=tuple(sa * r for r in ratios),
            bridge_admittance=0.08,
            decay=0.9988,
            damping=0.24,
            output_gain=0.40,
        )

    @classmethod
    def sitar_bhairav_13(cls, sa_hz: float) -> TarafConfig:
        """Standard 13-string *taraf* tuning in Raga Bhairav (tonic ``sa_hz``)."""
        sa = validate_range("sa_hz", sa_hz, MIN_STRING_FREQ_HZ, MAX_STRING_FREQ_HZ)
        ratios = (
            5.0 / 6.0,
            15.0 / 16.0,
            1.0,
            16.0 / 15.0,
            5.0 / 4.0,
            4.0 / 3.0,
            3.0 / 2.0,
            8.0 / 5.0,
            15.0 / 8.0,
            2.0,
            32.0 / 15.0,
            5.0 / 2.0,
            8.0 / 3.0,
        )
        return cls(
            frequencies_hz=tuple(sa * r for r in ratios),
            bridge_admittance=0.08,
            decay=0.9988,
            damping=0.24,
            output_gain=0.40,
        )

    @classmethod
    def sarod_15(cls, sa_hz: float) -> TarafConfig:
        """Standard 15-string *taraf* tuning for Sarod (tonic ``sa_hz``)."""
        sa = validate_range("sa_hz", sa_hz, MIN_STRING_FREQ_HZ, MAX_STRING_FREQ_HZ)
        ratios = (
            3.0 / 4.0,
            5.0 / 6.0,
            15.0 / 16.0,
            1.0,
            9.0 / 8.0,
            6.0 / 5.0,
            5.0 / 4.0,
            4.0 / 3.0,
            45.0 / 32.0,
            3.0 / 2.0,
            8.0 / 5.0,
            5.0 / 3.0,
            9.0 / 5.0,
            15.0 / 8.0,
            2.0,
        )
        return cls(
            frequencies_hz=tuple(sa * r for r in ratios),
            bridge_admittance=0.075,
            decay=0.9982,
            damping=0.18,
            output_gain=0.35,
        )

    def validate(self, sample_rate_hz: float) -> TarafConfig:
        """Validate and defensively copy all fields fail-closed."""
        sr = validate_sample_rate(sample_rate_hz)
        if isinstance(
            self.frequencies_hz, str | bytes | bytearray | memoryview
        ) or not isinstance(self.frequencies_hz, Sequence):
            raise IndianInstrumentError.out_of_range(
                "frequencies_hz", "frequencies_hz must be a sequence of floats"
            )
        validate_taraf_count(len(self.frequencies_hz))
        freqs_raw = list(self.frequencies_hz)
        freqs = tuple(
            validate_frequency("taraf_freq_hz", f, sr) for f in freqs_raw
        )
        return TarafConfig(
            frequencies_hz=freqs,
            bridge_admittance=validate_bridge_admittance(self.bridge_admittance),
            decay=validate_range("taraf_decay", self.decay, 0.9, 0.9999),
            damping=validate_range("taraf_damping", self.damping, 0.0, 0.95),
            output_gain=validate_unit_interval("taraf_output_gain", self.output_gain),
        )


class TarafBank:
    """Bank of up to ``MAX_TARAF_STRINGS`` (``16``) sympathetic waveguides."""

    __slots__ = (
        "_strings",
        "_bridge_admittance",
        "_output_gain",
        "_norm_scale",
        "_energies",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        config: TarafConfig,
        seed: int,
    ) -> None:
        """Construct a validated ``TarafBank`` with pre-allocated delay lines."""
        if not isinstance(config, TarafConfig):
            raise IndianInstrumentError.out_of_range(
                "config", "expected TarafConfig"
            )
        validate_u64("seed", seed)
        validated = config.validate(sample_rate_hz)
        count = len(validated.frequencies_hz)
        strings: list[PluckedString] = []
        for idx, freq_hz in enumerate(validated.frequencies_hz):
            params = StringParams(
                freq_hz=freq_hz,
                decay=validated.decay,
                damping=validated.damping,
                pluck_pos=0.12,
                bend_smoothing_seconds=0.0,
                jawari=None,
            )
            str_seed = seed ^ (((idx + 1) * 0x9E37_79B9) & U64_MAX)
            strings.append(PluckedString(sample_rate_hz, params, str_seed))

        self._strings: list[PluckedString] = strings
        self._bridge_admittance: float = validated.bridge_admittance
        self._output_gain: float = validated.output_gain
        self._norm_scale: float = 0.0 if count == 0 else 1.0 / math.sqrt(count)
        self._energies: list[float] = [0.0] * MAX_TARAF_STRINGS

    def len(self) -> int:
        """Number of sympathetic strings in the bank (``0..=MAX_TARAF_STRINGS``)."""
        return self._strings.__len__()

    def __len__(self) -> int:
        return len(self._strings)

    def is_empty(self) -> bool:
        """Whether the bank has zero sympathetic strings."""
        return len(self._strings) == 0

    def bridge_admittance(self) -> float:
        """Return configured passive bridge admittance ``k`` (``|k| < 1.0``)."""
        return self._bridge_admittance

    def set_bridge_admittance(self, k: float) -> None:
        """Update passive bridge admittance (``|k| < 1.0``)."""
        self._bridge_admittance = validate_bridge_admittance(k)

    def pluck_string(self, index: int, velocity: float) -> None:
        """Directly pluck sympathetic string ``index`` (e.g. *jod*/*jhala* brush)."""
        n = len(self._strings)
        if isinstance(index, bool) or not isinstance(index, int):
            raise IndianInstrumentError.out_of_range(
                "taraf_index", "index must be a non-negative integer"
            )
        if index < 0 or index >= n:
            raise IndianInstrumentError.out_of_range(
                "taraf_index",
                f"index {index} out of bounds for {n} taraf strings",
            )
        self._strings[index].pluck(velocity)

    def reset(self) -> None:
        """Reset all sympathetic strings and cached energy meters."""
        for s in self._strings:
            s.reset()
        self._energies = [0.0] * MAX_TARAF_STRINGS

    def clone(self) -> TarafBank:
        """Return an independent deep copy of this ``TarafBank``."""
        dup = TarafBank.__new__(TarafBank)
        dup._strings = [s.clone() for s in self._strings]
        dup._bridge_admittance = self._bridge_admittance
        dup._output_gain = self._output_gain
        dup._norm_scale = self._norm_scale
        dup._energies = list(self._energies)
        return dup

    def string_energy(self, index: int) -> float | None:
        """Return smoothed instantaneous squared energy of string ``index``."""
        if isinstance(index, bool) or not isinstance(index, int):
            return None
        if 0 <= index < len(self._strings):
            return self._energies[index]
        return None

    def delay_line_energy(self, index: int) -> float | None:
        """Return exact instantaneous delay-line energy of string ``index``."""
        if isinstance(index, bool) or not isinstance(index, int):
            return None
        if 0 <= index < len(self._strings):
            return self._strings[index].energy()
        return None

    def process_sample(self, bridge_velocity: float) -> float:
        """Drive bank with one sample of bridge velocity; return mixed output."""
        bv = _validate_finite_raw("bridge_velocity", bridge_velocity)
        if not self._strings:
            return 0.0
        drive = _flush_denormal_unchecked(self._bridge_admittance * bv)
        total = 0.0
        for idx, s in enumerate(self._strings):
            _, out = s.tick_with_excitation(drive)
            self._energies[idx] = _flush_denormal_unchecked(
                0.995 * self._energies[idx] + 0.005 * out * out
            )
            total += out
        res = total * self._norm_scale * self._output_gain
        if not math.isfinite(res):
            raise IndianInstrumentError.non_finite_output()
        return _flush_denormal_unchecked(res)

    def render_block(
        self, bridge_velocities: Sequence[float], output: list[float]
    ) -> None:
        """Drive bank with a block of bridge velocities (transactional on error)."""
        n = validate_output_list(output)
        if isinstance(
            bridge_velocities, str | bytes | bytearray | memoryview
        ) or not isinstance(bridge_velocities, Sequence):
            raise IndianInstrumentError.out_of_range(
                "bridge_velocities",
                "bridge_velocities must be a sequence of floats",
            )
        if len(bridge_velocities) != n:
            raise IndianInstrumentError.length_mismatch(
                "bridge_velocities", n, len(bridge_velocities)
            )
        bv_list = list(bridge_velocities)
        cleaned = [
            _validate_finite_raw("bridge_velocities", v) for v in bv_list
        ]
        for i, v in enumerate(cleaned):
            output[i] = self.process_sample(v)
