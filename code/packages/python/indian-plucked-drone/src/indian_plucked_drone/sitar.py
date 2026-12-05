"""Sitar physical/waveguide synthesizer (``IND02``).

Architecture
------------
- **Main *baj* melody string**: Plucked waveguide with *jawari* curved-bridge
  nonlinearity and continuous *meend* string-pulling pitch bend up to ``+700``
  cents without fret-step quantization artifacts.
- ***Chikari* rhythmic drone strings**: 2-3 high-pitched rhythmic drone strings.
- **Sympathetic *taraf* bank**: 11-13 (up to ``MAX_TARAF_STRINGS = 16``)
  sympathetic strings coupled passively to the main bridge via ``|k| < 1.0``.
- ***Tumba* / *tabli* body**: Parallel coupled-form modal body resonator.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass

from indian_plucked_drone.error import (
    MAX_STRING_FREQ_HZ,
    MAX_STRINGS,
    MIN_STRING_FREQ_HZ,
    U64_MAX,
    IndianInstrumentError,
    _clamp_finite,
    validate_frequency,
    validate_meend_cents,
    validate_output_list,
    validate_range,
    validate_sample_rate,
    validate_string_count,
    validate_taraf_count,
    validate_u64,
    validate_unit_interval,
)
from indian_plucked_drone.instruments import ModalBodyResonator
from indian_plucked_drone.jawari import JawariConfig
from indian_plucked_drone.taraf import TarafBank, TarafConfig
from indian_plucked_drone.waveguide import PluckedString, StringParams


@dataclass(frozen=True, slots=True)
class SitarConfig:
    """Configuration for ``SitarSynth``."""

    sa_hz: float
    baj_freq_hz: float
    chikari_freqs_hz: Sequence[float]
    taraf: TarafConfig
    jawari: JawariConfig
    body_resonance: float = 0.34
    seed: int = 0x517A_0011

    def __post_init__(self) -> None:
        if isinstance(
            self.chikari_freqs_hz, str | bytes | bytearray | memoryview
        ) or not isinstance(self.chikari_freqs_hz, Sequence):
            raise IndianInstrumentError.out_of_range(
                "chikari_freqs_hz", "chikari_freqs_hz must be a sequence of floats"
            )
        if len(self.chikari_freqs_hz) > MAX_STRINGS:
            raise IndianInstrumentError.limit_exceeded(
                "MAX_STRINGS", len(self.chikari_freqs_hz), MAX_STRINGS
            )
        if isinstance(self.chikari_freqs_hz, list):
            object.__setattr__(
                self, "chikari_freqs_hz", tuple(self.chikari_freqs_hz)
            )

    @classmethod
    def yaman_11(cls, sa_hz: float) -> SitarConfig:
        """Default 11-*taraf* Raga Yaman Sitar preset tuned to ``sa_hz``."""
        sa = validate_range("sa_hz", sa_hz, MIN_STRING_FREQ_HZ, MAX_STRING_FREQ_HZ)
        return cls(
            sa_hz=sa,
            baj_freq_hz=sa,
            chikari_freqs_hz=(sa * 2.0, sa * 3.0, sa * 4.0),
            taraf=TarafConfig.sitar_yaman_11(sa),
            jawari=JawariConfig.sitar(),
            body_resonance=0.34,
            seed=0x517A_0011,
        )

    @classmethod
    def bhairav_13(cls, sa_hz: float) -> SitarConfig:
        """Default 13-*taraf* Raga Bhairav Sitar preset tuned to ``sa_hz``."""
        sa = validate_range("sa_hz", sa_hz, MIN_STRING_FREQ_HZ, MAX_STRING_FREQ_HZ)
        return cls(
            sa_hz=sa,
            baj_freq_hz=sa,
            chikari_freqs_hz=(sa * 2.0, sa * 3.0),
            taraf=TarafConfig.sitar_bhairav_13(sa),
            jawari=JawariConfig.sitar(),
            body_resonance=0.34,
            seed=0x517A_0013,
        )


class SitarSynth:
    """Sitar waveguide synthesizer with *meend*, *chikari*, and *taraf* bank."""

    __slots__ = ("_sample_rate_hz", "_baj", "_chikari", "_taraf", "_body")

    def __init__(self, sample_rate_hz: float, config: SitarConfig) -> None:
        """Construct a validated ``SitarSynth``."""
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, SitarConfig):
            raise IndianInstrumentError.out_of_range(
                "config", "expected SitarConfig"
            )
        if not isinstance(config.taraf, TarafConfig):
            raise IndianInstrumentError.out_of_range(
                "taraf", "expected TarafConfig"
            )
        if not isinstance(config.jawari, JawariConfig):
            raise IndianInstrumentError.out_of_range(
                "jawari", "expected JawariConfig"
            )
        if isinstance(
            config.chikari_freqs_hz, str | bytes | bytearray | memoryview
        ) or not isinstance(config.chikari_freqs_hz, Sequence):
            raise IndianInstrumentError.out_of_range(
                "chikari_freqs_hz", "chikari_freqs_hz must be a sequence of floats"
            )
        if isinstance(
            config.taraf.frequencies_hz, str | bytes | bytearray | memoryview
        ) or not isinstance(config.taraf.frequencies_hz, Sequence):
            raise IndianInstrumentError.out_of_range(
                "frequencies_hz", "taraf frequencies_hz must be a sequence of floats"
            )

        validate_frequency("sa_hz", config.sa_hz, sr)
        chikari_len = len(config.chikari_freqs_hz)
        taraf_len = len(config.taraf.frequencies_hz)
        validate_taraf_count(taraf_len)
        total = 1 + chikari_len + taraf_len
        validate_string_count("sitar_total_strings", total)
        chikari_list = list(config.chikari_freqs_hz)

        validate_u64("seed", config.seed)
        jawari = config.jawari.validate()
        body_res = validate_unit_interval("body_resonance", config.body_resonance)

        baj = PluckedString(
            sr,
            StringParams(
                freq_hz=config.baj_freq_hz,
                decay=0.9968,
                damping=0.20,
                pluck_pos=0.14,
                bend_smoothing_seconds=0.010,
                jawari=jawari,
            ),
            config.seed,
        )

        chikari: list[PluckedString] = []
        for i, f in enumerate(chikari_list):
            c_seed = config.seed ^ (((i + 1) * 0x9E37_79B9) & U64_MAX)
            chikari.append(
                PluckedString(
                    sr,
                    StringParams(
                        freq_hz=f,
                        decay=0.9942,
                        damping=0.22,
                        pluck_pos=0.15,
                        bend_smoothing_seconds=0.0,
                        jawari=jawari,
                    ),
                    c_seed,
                )
            )

        taraf = TarafBank(sr, config.taraf, config.seed ^ 0x517A_FFFF)
        body = ModalBodyResonator.sitar_tumba(sr, body_res)

        self._sample_rate_hz: float = sr
        self._baj: PluckedString = baj
        self._chikari: list[PluckedString] = chikari
        self._taraf: TarafBank = taraf
        self._body: ModalBodyResonator = body

    def pluck_baj(
        self, freq_hz: float, velocity: float, pluck_pos: float
    ) -> None:
        """Pluck the main *baj* string transactionally."""
        freq = validate_frequency("freq_hz", freq_hz, self._sample_rate_hz)
        vel = validate_unit_interval("velocity", velocity)
        pos = validate_range("pluck_pos", pluck_pos, 0.02, 0.5)
        self._baj.set_target_frequency(freq, 0.0)
        self._baj.pluck(vel, pos, 0.84)

    def set_meend_cents(self, cents: float) -> None:
        """Set continuous *meend* string-pull pitch bend in ``[0.0, 700.0]`` cents."""
        c = validate_meend_cents(cents)
        self._baj.set_pitch_bend_cents_bounded(c, 0.0, 700.0)

    def strum_chikari(self, velocity: float) -> None:
        """Strum all *chikari* rhythmic drone strings."""
        vel = validate_unit_interval("velocity", velocity)
        for c in self._chikari:
            c.pluck(vel * 0.72, None, 0.76)

    def pluck_chikari(self, index: int, velocity: float) -> None:
        """Pluck a single *chikari* drone string by index (transactional)."""
        vel = validate_unit_interval("velocity", velocity)
        n = len(self._chikari)
        if isinstance(index, bool) or not isinstance(index, int):
            raise IndianInstrumentError.out_of_range(
                "chikari_index", "index must be a non-negative integer"
            )
        if index < 0 or index >= n:
            raise IndianInstrumentError.out_of_range(
                "chikari_index",
                f"index {index} out of bounds for {n} chikari strings",
            )
        self._chikari[index].pluck(vel, None, 0.76)

    def baj_effective_freq_hz(self) -> float:
        """Return instantaneous effective frequency of the *baj* string in Hz."""
        return self._baj.effective_freq_hz()

    def baj_delay_samples(self) -> float:
        """Return current delay length of the *baj* string in fractional samples."""
        return self._baj.current_delay_samples()

    def taraf(self) -> TarafBank:
        """Return access to the *taraf* sympathetic string bank."""
        return self._taraf

    def taraf_mut(self) -> TarafBank:
        """Return mutable access to the *taraf* sympathetic string bank."""
        return self._taraf

    def total_strings(self) -> int:
        """Return total string count (``1 baj + chikari + taraf``)."""
        return 1 + len(self._chikari) + self._taraf.len()

    def reset(self) -> None:
        """Reset all strings, sympathetic bank, and body resonator."""
        self._baj.reset()
        for c in self._chikari:
            c.reset()
        self._taraf.reset()
        self._body.reset()

    def clone(self) -> SitarSynth:
        """Return an independent deep copy of this ``SitarSynth``."""
        dup = SitarSynth.__new__(SitarSynth)
        dup._sample_rate_hz = self._sample_rate_hz
        dup._baj = self._baj.clone()
        dup._chikari = [c.clone() for c in self._chikari]
        dup._taraf = self._taraf.clone()
        dup._body = self._body.clone()
        return dup

    def process_sample(self) -> float:
        """Render one Sitar audio sample."""
        _, baj_audio = self._baj.tick_with_excitation(0.0)
        chikari_sum = 0.0
        for c in self._chikari:
            chikari_sum += c.process_sample()
        taraf_out = self._taraf.process_sample(baj_audio)
        mix = baj_audio * 0.72 + chikari_sum * 0.16 + taraf_out * 0.42
        return _clamp_finite(self._body.process_sample(mix), -1.0, 1.0)

    def render_block(self, output: list[float]) -> None:
        """Render a block of Sitar samples (transactional on error)."""
        n = validate_output_list(output)
        for i in range(n):
            output[i] = self.process_sample()

    def render_block_with_meend(
        self, meend_cents_curve: Sequence[float], output: list[float]
    ) -> None:
        """Render a block driven by a per-sample *meend* curve (transactional)."""
        n = validate_output_list(output)
        if isinstance(
            meend_cents_curve, str | bytes | bytearray | memoryview
        ) or not isinstance(meend_cents_curve, Sequence):
            raise IndianInstrumentError.out_of_range(
                "meend_cents_curve",
                "meend_cents_curve must be a sequence of floats",
            )
        if len(meend_cents_curve) != n:
            raise IndianInstrumentError.length_mismatch(
                "meend_cents_curve", n, len(meend_cents_curve)
            )
        curve_list = list(meend_cents_curve)
        validated_curve = [validate_meend_cents(c) for c in curve_list]

        for i, cents in enumerate(validated_curve):
            self._baj.set_pitch_bend_immediate_bounded(cents, 0.0, 700.0)
            output[i] = self.process_sample()

    def sample_rate_hz(self) -> float:
        """Return configured sample rate in Hz."""
        return self._sample_rate_hz
