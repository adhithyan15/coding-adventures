"""Tanpura continuous drone synthesizer (``IND02``).

Supports 4-string (*Pa-Sa-Sa-Sa*, *Ma-Sa-Sa-Sa*, *Ni-Sa-Sa-Sa*), 5-string, and
custom tunings up to ``MAX_STRINGS`` (``32``). A sample-accurate cyclic pluck
scheduler triggers strings sequentially at ``pluck_interval_seconds``, feeding
*jawari* bridges with *jiva* thread shimmer and a passive *tumbi* resonator.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass, field
from typing import ClassVar

from indian_plucked_drone.error import (
    MAX_CONTROL_SECONDS,
    MAX_STRING_FREQ_HZ,
    MIN_STRING_FREQ_HZ,
    U64_MAX,
    IndianInstrumentError,
    SplitMix64,
    _clamp_finite,
    _validate_finite_raw,
    validate_frequency,
    validate_output_list,
    validate_range,
    validate_sample_rate,
    validate_string_count,
    validate_u64,
    validate_unit_interval,
)
from indian_plucked_drone.instruments import ModalBodyResonator
from indian_plucked_drone.jawari import JawariConfig
from indian_plucked_drone.waveguide import PluckedString, StringParams

_VALID_TUNING_KINDS = frozenset(
    {"PaSaSaSa", "MaSaSaSa", "NiSaSaSa", "FiveStringPaSaSaSa", "Custom"}
)


@dataclass(frozen=True, slots=True)
class TanpuraTuning:
    """Traditional Tanpura tuning schemes relative to tonic ``sa_hz``."""

    kind: str
    custom_freqs: tuple[float, ...] = ()

    PA_SA_SA_SA: ClassVar[TanpuraTuning]
    MA_SA_SA_SA: ClassVar[TanpuraTuning]
    NI_SA_SA_SA: ClassVar[TanpuraTuning]
    FIVE_STRING_PA_SA_SA_SA: ClassVar[TanpuraTuning]

    def __post_init__(self) -> None:
        if not isinstance(self.kind, str) or self.kind not in _VALID_TUNING_KINDS:
            raise IndianInstrumentError.out_of_range(
                "tuning", f"unknown tuning kind {self.kind!r}"
            )
        if isinstance(
            self.custom_freqs, str | bytes | bytearray | memoryview
        ) or not isinstance(self.custom_freqs, Sequence):
            raise IndianInstrumentError.out_of_range(
                "tanpura_strings", "custom frequencies must be a sequence"
            )
        if self.kind == "Custom":
            validate_string_count("tanpura_strings", len(self.custom_freqs))
            clean_freqs: list[float] = []
            for f in self.custom_freqs:
                raw_f = _validate_finite_raw("tanpura_freq_hz", f)
                if raw_f == 0.0:
                    raise IndianInstrumentError.zero_division("tanpura_freq_hz")
                clean_freqs.append(
                    validate_range(
                        "tanpura_freq_hz",
                        raw_f,
                        MIN_STRING_FREQ_HZ,
                        MAX_STRING_FREQ_HZ,
                    )
                )
            object.__setattr__(self, "custom_freqs", tuple(clean_freqs))
        else:
            if len(self.custom_freqs) != 0:
                raise IndianInstrumentError.out_of_range(
                    "tanpura_strings",
                    "custom frequencies must be empty for preset tunings",
                )
            object.__setattr__(self, "custom_freqs", ())

    @classmethod
    def custom(cls, frequencies_hz: Sequence[float]) -> TanpuraTuning:
        """Create a custom Tanpura tuning from an explicit sequence of Hz values."""
        if isinstance(
            frequencies_hz, str | bytes | bytearray | memoryview
        ) or not isinstance(frequencies_hz, Sequence):
            raise IndianInstrumentError.out_of_range(
                "tanpura_strings", "custom frequencies must be a sequence"
            )
        validate_string_count("tanpura_strings", len(frequencies_hz))
        return cls(kind="Custom", custom_freqs=tuple(frequencies_hz))

    def resolve_frequencies(self, sa_hz: float) -> list[float]:
        """Resolve string fundamental frequencies in Hz for tonic ``sa_hz``."""
        raw_sa = _validate_finite_raw("sa_hz", sa_hz)
        if raw_sa == 0.0:
            raise IndianInstrumentError.zero_division("sa_hz")
        sa = validate_range(
            "sa_hz", raw_sa, MIN_STRING_FREQ_HZ, MAX_STRING_FREQ_HZ
        )
        if self.kind == "PaSaSaSa":
            return [sa * 0.75, sa, sa, sa * 0.5]
        if self.kind == "MaSaSaSa":
            return [sa * (2.0 / 3.0), sa, sa, sa * 0.5]
        if self.kind == "NiSaSaSa":
            return [sa * (15.0 / 16.0), sa, sa, sa * 0.5]
        if self.kind == "FiveStringPaSaSaSa":
            return [sa * 0.75, sa, sa, sa * (15.0 / 16.0), sa * 0.5]
        return list(self.custom_freqs)


TanpuraTuning.PA_SA_SA_SA = TanpuraTuning("PaSaSaSa")
TanpuraTuning.MA_SA_SA_SA = TanpuraTuning("MaSaSaSa")
TanpuraTuning.NI_SA_SA_SA = TanpuraTuning("NiSaSaSa")
TanpuraTuning.FIVE_STRING_PA_SA_SA_SA = TanpuraTuning("FiveStringPaSaSaSa")


@dataclass(frozen=True, slots=True)
class TanpuraConfig:
    """Configuration for ``TanpuraSynth``."""

    sa_hz: float = 130.81
    tuning: TanpuraTuning = field(default_factory=lambda: TanpuraTuning.PA_SA_SA_SA)
    pluck_interval_seconds: float = 0.70
    pluck_velocity: float = 0.78
    jawari: JawariConfig = field(default_factory=JawariConfig.tanpura)
    body_resonance: float = 0.40
    seed: int = 0x7A4B_0001

    @classmethod
    def default(cls) -> TanpuraConfig:
        """Return default 4-string *Pa-Sa-Sa-Sa* Tanpura configuration."""
        return cls.new(130.81, TanpuraTuning.PA_SA_SA_SA)

    @classmethod
    def new(cls, sa_hz: float, tuning: TanpuraTuning) -> TanpuraConfig:
        """Create a default Tanpura configuration for ``sa_hz`` and ``tuning``."""
        sa = validate_range("sa_hz", sa_hz, MIN_STRING_FREQ_HZ, MAX_STRING_FREQ_HZ)
        if not isinstance(tuning, TanpuraTuning):
            raise IndianInstrumentError.out_of_range(
                "tuning", "expected TanpuraTuning"
            )
        return cls(
            sa_hz=sa,
            tuning=tuning,
            pluck_interval_seconds=0.70,
            pluck_velocity=0.78,
            jawari=JawariConfig.tanpura(),
            body_resonance=0.40,
            seed=0x7A4B_0001,
        )


class TanpuraSynth:
    """Continuous-cycle Tanpura synthesizer with *jawari* and *jiva* shimmer."""

    __slots__ = (
        "_sample_rate_hz",
        "_strings",
        "_body",
        "_pluck_interval_samples",
        "_samples_until_next_pluck",
        "_next_string_index",
        "_pluck_velocity",
        "_auto_cycle",
        "_norm_scale",
        "_rng",
    )

    def __init__(self, sample_rate_hz: float, config: TanpuraConfig) -> None:
        """Construct a validated ``TanpuraSynth``."""
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, TanpuraConfig):
            raise IndianInstrumentError.out_of_range(
                "config", "expected TanpuraConfig"
            )
        if not isinstance(config.tuning, TanpuraTuning):
            raise IndianInstrumentError.out_of_range(
                "tuning", "expected TanpuraTuning"
            )
        if not isinstance(config.jawari, JawariConfig):
            raise IndianInstrumentError.out_of_range(
                "jawari", "expected JawariConfig"
            )
        validate_frequency("sa_hz", config.sa_hz, sr)
        freqs = config.tuning.resolve_frequencies(config.sa_hz)
        validate_string_count("tanpura_strings", len(freqs))
        for f in freqs:
            validate_frequency("tanpura_string_freq_hz", f, sr)

        interval = validate_range(
            "pluck_interval_seconds",
            config.pluck_interval_seconds,
            0.05,
            MAX_CONTROL_SECONDS,
        )
        vel = validate_unit_interval("pluck_velocity", config.pluck_velocity)
        jawari = config.jawari.validate()
        body_res = validate_unit_interval("body_resonance", config.body_resonance)
        validate_u64("seed", config.seed)

        max_freq = min(sr * 0.45, MAX_STRING_FREQ_HZ)
        strings: list[PluckedString] = []
        for i, freq_hz in enumerate(freqs):
            detune_ratio = 1.0007 if (len(freqs) >= 4 and i == 2) else 1.0
            f_eff = min(
                max(freq_hz * detune_ratio, MIN_STRING_FREQ_HZ), max_freq
            )
            s_seed = config.seed ^ (((i + 1) * 0x9E37_79B9) & U64_MAX)
            strings.append(
                PluckedString(
                    sr,
                    StringParams(
                        freq_hz=f_eff,
                        decay=0.9986,
                        damping=0.14,
                        pluck_pos=0.11,
                        bend_smoothing_seconds=0.0,
                        jawari=jawari,
                    ),
                    s_seed,
                )
            )

        body = ModalBodyResonator.tanpura_tumbi(sr, body_res)
        pluck_interval_samples = max(1, round(interval * sr))
        norm_scale = 1.0 / math.sqrt(len(strings))

        self._sample_rate_hz: float = sr
        self._strings: list[PluckedString] = strings
        self._body: ModalBodyResonator = body
        self._pluck_interval_samples: int = pluck_interval_samples
        self._samples_until_next_pluck: int = 0
        self._next_string_index: int = 0
        self._pluck_velocity: float = vel
        self._auto_cycle: bool = True
        self._norm_scale: float = norm_scale
        self._rng: SplitMix64 = SplitMix64(config.seed ^ 0xCAFE_BABE)

    def string_count(self) -> int:
        """Return number of drone strings."""
        return len(self._strings)

    def next_string_index(self) -> int:
        """Return index of the next string to be plucked in the cycle."""
        return self._next_string_index

    def set_auto_cycle(self, enabled: bool) -> None:
        """Enable or disable the automatic cyclic pluck scheduler."""
        if not isinstance(enabled, bool):
            raise IndianInstrumentError.out_of_range(
                "enabled", "enabled must be a bool"
            )
        self._auto_cycle = enabled

    def trigger_next_pluck(self) -> int:
        """Trigger the next string in the drone cycle manually."""
        idx = self._next_string_index
        micro_var = 0.92 + 0.08 * self._rng.next_unit()
        vel = _clamp_finite(self._pluck_velocity * micro_var, 0.0, 1.0)
        self._strings[idx].pluck(vel, None, 0.75)
        self._next_string_index = (idx + 1) % len(self._strings)
        return idx

    def total_string_energy(self) -> float:
        """Return sum of squared delay-line energies across all drone strings."""
        return sum(s.energy() for s in self._strings)

    def reset(self) -> None:
        """Reset all strings, body resonator, and cyclic pluck scheduler."""
        for s in self._strings:
            s.reset()
        self._body.reset()
        self._samples_until_next_pluck = 0
        self._next_string_index = 0

    def clone(self) -> TanpuraSynth:
        """Return an independent deep copy of this ``TanpuraSynth``."""
        dup = TanpuraSynth.__new__(TanpuraSynth)
        dup._sample_rate_hz = self._sample_rate_hz
        dup._strings = [s.clone() for s in self._strings]
        dup._body = self._body.clone()
        dup._pluck_interval_samples = self._pluck_interval_samples
        dup._samples_until_next_pluck = self._samples_until_next_pluck
        dup._next_string_index = self._next_string_index
        dup._pluck_velocity = self._pluck_velocity
        dup._auto_cycle = self._auto_cycle
        dup._norm_scale = self._norm_scale
        dup._rng = self._rng.clone()
        return dup

    def process_sample(self) -> float:
        """Render one Tanpura audio sample."""
        if self._auto_cycle:
            if self._samples_until_next_pluck == 0:
                self.trigger_next_pluck()
                self._samples_until_next_pluck = self._pluck_interval_samples
            else:
                self._samples_until_next_pluck -= 1

        total = 0.0
        for s in self._strings:
            total += s.process_sample()
        mix = total * self._norm_scale * 0.9
        return _clamp_finite(self._body.process_sample(mix), -1.0, 1.0)

    def render_block(self, output: list[float]) -> None:
        """Render a block of Tanpura samples (transactional on error)."""
        n = validate_output_list(output)
        for i in range(n):
            output[i] = self.process_sample()

    def sample_rate_hz(self) -> float:
        """Return configured sample rate in Hz."""
        return self._sample_rate_hz
