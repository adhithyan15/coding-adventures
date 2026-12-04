"""Modal body resonators and Sarod, Veena, and Santoor synthesizers (``IND02``).

All body resonators use parallel coupled-form 2D Givens-rotation damped
resonators (``<= MAX_MODES = 32``) whose Euclidean norm decays strictly by
``r < 1.0`` per sample, guaranteeing unconditional passivity across
``[8000, 384000]`` Hz without depending on external filter packages.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum

from indian_plucked_drone.error import (
    MAX_CONTROL_SECONDS,
    MAX_MODES,
    MAX_STRING_FREQ_HZ,
    MAX_STRINGS,
    MAX_TARAF_STRINGS,
    MIN_STRING_FREQ_HZ,
    U64_MAX,
    IndianInstrumentError,
    _clamp_finite,
    _flush_denormal_unchecked,
    _validate_finite_raw,
    validate_frequency,
    validate_mode_count,
    validate_output_list,
    validate_range,
    validate_sample_rate,
    validate_string_count,
    validate_u64,
    validate_unit_interval,
)
from indian_plucked_drone.jawari import JawariConfig
from indian_plucked_drone.taraf import TarafBank, TarafConfig
from indian_plucked_drone.waveguide import PluckedString, StringParams


class VeenaVariant(Enum):
    """Veena instrument variant selecting *tumbi* gourd resonance characteristics."""

    RUDRA = "Rudra"
    SARASWATI = "Saraswati"


@dataclass(frozen=True, slots=True)
class ModalSpec:
    """Specification for one damped modal resonance in ``ModalBodyResonator``."""

    freq_hz: float
    decay_radius: float
    gain: float


class _CoupledMode:
    """Single 2D Givens-rotation damped coupled-form modal resonator."""

    __slots__ = ("_cos_w", "_sin_w", "_radius", "_input_scale", "_u", "_v")

    def __init__(self, sample_rate_hz: float, spec: ModalSpec) -> None:
        if not isinstance(spec, ModalSpec):
            raise IndianInstrumentError.out_of_range(
                "spec", "expected ModalSpec"
            )
        freq = validate_frequency("mode_freq_hz", spec.freq_hz, sample_rate_hz)
        radius = validate_range("mode_decay_radius", spec.decay_radius, 0.01, 0.9995)
        gain = validate_unit_interval("mode_gain", spec.gain)
        w = 2.0 * math.pi * freq / sample_rate_hz
        self._cos_w: float = math.cos(w)
        self._sin_w: float = math.sin(w)
        self._radius: float = radius
        self._input_scale: float = gain * (1.0 - radius)
        self._u: float = 0.0
        self._v: float = 0.0

    def tick(self, x: float) -> float:
        rot_u = self._cos_w * self._u - self._sin_w * self._v
        rot_v = self._sin_w * self._u + self._cos_w * self._v
        next_u = self._radius * rot_u + self._input_scale * x
        next_v = self._radius * rot_v
        if not math.isfinite(next_u) or not math.isfinite(next_v):
            raise IndianInstrumentError.non_finite_output()
        self._u = _flush_denormal_unchecked(next_u)
        self._v = _flush_denormal_unchecked(next_v)
        return self._u

    def reset(self) -> None:
        self._u = 0.0
        self._v = 0.0

    def clone(self) -> _CoupledMode:
        dup = _CoupledMode.__new__(_CoupledMode)
        dup._cos_w = self._cos_w
        dup._sin_w = self._sin_w
        dup._radius = self._radius
        dup._input_scale = self._input_scale
        dup._u = self._u
        dup._v = self._v
        return dup


class ModalBodyResonator:
    """Passive parallel coupled-form modal body resonator (``<= MAX_MODES``)."""

    __slots__ = ("_modes", "_dry_mix", "_wet_mix", "_norm_scale")

    def __init__(
        self,
        sample_rate_hz: float,
        specs: Sequence[ModalSpec],
        dry_mix: float,
        wet_mix: float,
    ) -> None:
        """Construct a validated ``ModalBodyResonator`` with up to 32 modes."""
        sr = validate_sample_rate(sample_rate_hz)
        if isinstance(specs, str | bytes | bytearray | memoryview) or not isinstance(
            specs, Sequence
        ):
            raise IndianInstrumentError.out_of_range(
                "specs", "specs must be a sequence of ModalSpec"
            )
        validate_mode_count(len(specs))
        specs_list = list(specs)
        dry = validate_unit_interval("dry_mix", dry_mix)
        wet = validate_unit_interval("wet_mix", wet_mix)

        modes = [_CoupledMode(sr, spec) for spec in specs_list]
        self._modes: list[_CoupledMode] = modes
        self._dry_mix: float = dry
        self._wet_mix: float = wet
        self._norm_scale: float = 0.0 if not modes else 1.0 / math.sqrt(len(modes))

    @classmethod
    def new(
        cls,
        sample_rate_hz: float,
        specs: Sequence[ModalSpec],
        dry_mix: float,
        wet_mix: float,
    ) -> ModalBodyResonator:
        """Construct a validated ``ModalBodyResonator``."""
        return cls(sample_rate_hz, specs, dry_mix, wet_mix)

    @staticmethod
    def _clamp_specs_to_sr(
        sr: float, raw: tuple[tuple[float, float, float], ...]
    ) -> list[ModalSpec]:
        max_f = sr * 0.42
        return [
            ModalSpec(freq_hz=f, decay_radius=r, gain=g)
            for f, r, g in raw
            if 25.0 <= f <= max_f
        ][:MAX_MODES]

    @classmethod
    def tanpura_tumbi(
        cls, sample_rate_hz: float, wet_mix: float
    ) -> ModalBodyResonator:
        """Hollow *tumbi* gourd body preset for Tanpura."""
        sr = validate_sample_rate(sample_rate_hz)
        specs = cls._clamp_specs_to_sr(
            sr,
            (
                (115.0, 0.992, 0.55),
                (195.0, 0.990, 0.50),
                (285.0, 0.986, 0.42),
                (430.0, 0.980, 0.35),
                (680.0, 0.972, 0.25),
                (1120.0, 0.960, 0.18),
            ),
        )
        return cls(sr, specs, 0.72, wet_mix)

    @classmethod
    def sitar_tumba(
        cls, sample_rate_hz: float, wet_mix: float
    ) -> ModalBodyResonator:
        """Sitar *tumba* gourd and *tabli* soundboard modal preset."""
        sr = validate_sample_rate(sample_rate_hz)
        specs = cls._clamp_specs_to_sr(
            sr,
            (
                (135.0, 0.990, 0.48),
                (245.0, 0.988, 0.50),
                (390.0, 0.983, 0.42),
                (640.0, 0.978, 0.32),
                (980.0, 0.970, 0.24),
                (1520.0, 0.962, 0.18),
            ),
        )
        return cls(sr, specs, 0.76, wet_mix)

    @classmethod
    def sarod_chamra(
        cls, sample_rate_hz: float, wet_mix: float
    ) -> ModalBodyResonator:
        """Warm lower-brightness *chamra* goatskin + wood cavity preset for Sarod."""
        sr = validate_sample_rate(sample_rate_hz)
        specs = cls._clamp_specs_to_sr(
            sr,
            (
                (145.0, 0.986, 0.58),
                (235.0, 0.982, 0.52),
                (340.0, 0.976, 0.40),
                (510.0, 0.968, 0.28),
                (760.0, 0.955, 0.16),
            ),
        )
        return cls(sr, specs, 0.74, wet_mix)

    @classmethod
    def veena_tumbi(
        cls, sample_rate_hz: float, variant: VeenaVariant, wet_mix: float
    ) -> ModalBodyResonator:
        """Deep hollow *tumbi* gourd preset for Rudra / Saraswati Veena."""
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(variant, VeenaVariant):
            raise IndianInstrumentError.out_of_range(
                "variant", "expected VeenaVariant"
            )
        if variant is VeenaVariant.RUDRA:
            raw = (
                (98.0, 0.994, 0.65),
                (165.0, 0.992, 0.58),
                (260.0, 0.988, 0.46),
                (385.0, 0.982, 0.34),
                (570.0, 0.975, 0.24),
                (890.0, 0.965, 0.16),
                (1320.0, 0.955, 0.12),
            )
        else:
            raw = (
                (122.0, 0.992, 0.58),
                (210.0, 0.989, 0.52),
                (330.0, 0.984, 0.44),
                (510.0, 0.978, 0.34),
                (790.0, 0.970, 0.24),
                (1240.0, 0.960, 0.16),
                (1850.0, 0.950, 0.11),
            )
        specs = cls._clamp_specs_to_sr(sr, raw)
        return cls(sr, specs, 0.70, wet_mix)

    @classmethod
    def santoor_box(
        cls, sample_rate_hz: float, wet_mix: float
    ) -> ModalBodyResonator:
        """Bright wooden trapezoid box-zither modal preset for Santoor."""
        sr = validate_sample_rate(sample_rate_hz)
        specs = cls._clamp_specs_to_sr(
            sr,
            (
                (240.0, 0.982, 0.42),
                (420.0, 0.978, 0.46),
                (690.0, 0.972, 0.42),
                (1080.0, 0.965, 0.34),
                (1640.0, 0.955, 0.25),
                (2420.0, 0.945, 0.18),
            ),
        )
        return cls(sr, specs, 0.78, wet_mix)

    def mode_count(self) -> int:
        """Return number of active resonant modes (``0..=MAX_MODES``)."""
        return len(self._modes)

    def reset(self) -> None:
        """Reset all modal states to ``0.0``."""
        for m in self._modes:
            m.reset()

    def clone(self) -> ModalBodyResonator:
        """Return an independent deep copy of this ``ModalBodyResonator``."""
        dup = ModalBodyResonator.__new__(ModalBodyResonator)
        dup._modes = [m.clone() for m in self._modes]
        dup._dry_mix = self._dry_mix
        dup._wet_mix = self._wet_mix
        dup._norm_scale = self._norm_scale
        return dup

    def process_sample(self, input_sample: float) -> float:
        """Process one input sample through the parallel modal bank."""
        x = _clamp_finite(_validate_finite_raw("input", input_sample), -4.0, 4.0)
        total = 0.0
        for m in self._modes:
            total += m.tick(x)
        wet = total * self._norm_scale * self._wet_mix
        out = self._dry_mix * x + wet
        if not math.isfinite(out):
            raise IndianInstrumentError.non_finite_output()
        return _flush_denormal_unchecked(out)


# ============================================================================
# Sarod
# ============================================================================


@dataclass(frozen=True, slots=True)
class SarodConfig:
    """Configuration for ``SarodSynth``."""

    sa_hz: float
    baj_freq_hz: float
    chikari_freqs_hz: Sequence[float]
    taraf: TarafConfig
    jawari: JawariConfig
    java_crispness: float = 0.72
    body_resonance: float = 0.42
    seed: int = 0x5A20_D001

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
    def new(cls, sa_hz: float) -> SarodConfig:
        """Default Sarod preset tuned to ``sa_hz`` (e.g. ``196.0`` Hz G3)."""
        sa = validate_range("sa_hz", sa_hz, MIN_STRING_FREQ_HZ, MAX_STRING_FREQ_HZ)
        return cls(
            sa_hz=sa,
            baj_freq_hz=sa,
            chikari_freqs_hz=(sa * 2.0, sa * 3.0),
            taraf=TarafConfig.sarod_15(sa),
            jawari=JawariConfig.sarod(),
            java_crispness=0.72,
            body_resonance=0.42,
            seed=0x5A20_D001,
        )


class SarodSynth:
    """Fretless Sarod waveguide synthesizer with *java* transient and *chamra* body."""

    __slots__ = (
        "_sample_rate_hz",
        "_baj",
        "_chikari",
        "_taraf",
        "_body",
        "_warmth_lp",
        "_warmth_coeff",
        "_java_crispness",
        "_java_env",
        "_java_decay",
    )

    def __init__(self, sample_rate_hz: float, config: SarodConfig) -> None:
        """Construct a validated ``SarodSynth``."""
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, SarodConfig):
            raise IndianInstrumentError.out_of_range(
                "config", "expected SarodConfig"
            )
        validate_frequency("sa_hz", config.sa_hz, sr)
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

        chikari_len = len(config.chikari_freqs_hz)
        taraf_len = len(config.taraf.frequencies_hz)
        total_strings = 1 + chikari_len + taraf_len
        validate_string_count("sarod_total_strings", total_strings)
        if taraf_len > MAX_TARAF_STRINGS:
            raise IndianInstrumentError.limit_exceeded(
                "MAX_TARAF_STRINGS", taraf_len, MAX_TARAF_STRINGS
            )
        chikari_list = list(config.chikari_freqs_hz)

        validate_u64("seed", config.seed)
        java_crispness = validate_unit_interval(
            "java_crispness", config.java_crispness
        )
        body_res = validate_unit_interval("body_resonance", config.body_resonance)
        jawari = config.jawari.validate()

        baj = PluckedString(
            sr,
            StringParams(
                freq_hz=config.baj_freq_hz,
                decay=0.9958,
                damping=0.34,
                pluck_pos=0.12,
                bend_smoothing_seconds=0.015,
                jawari=jawari,
            ),
            config.seed,
        )

        chikari: list[PluckedString] = []
        for i, f in enumerate(chikari_list):
            c_seed = config.seed ^ (((i + 10) * 0x517C_C1B7) & U64_MAX)
            chikari.append(
                PluckedString(
                    sr,
                    StringParams(
                        freq_hz=f,
                        decay=0.9935,
                        damping=0.28,
                        pluck_pos=0.16,
                        bend_smoothing_seconds=0.0,
                        jawari=jawari,
                    ),
                    c_seed,
                )
            )

        taraf = TarafBank(sr, config.taraf, config.seed ^ 0xA5A5_1234)
        body = ModalBodyResonator.sarod_chamra(sr, body_res)

        cutoff = min(2_800.0, sr * 0.4)
        warmth_coeff = math.exp(-2.0 * math.pi * cutoff / sr)
        java_decay = math.exp(-1.0 / (0.004 * sr))

        self._sample_rate_hz: float = sr
        self._baj: PluckedString = baj
        self._chikari: list[PluckedString] = chikari
        self._taraf: TarafBank = taraf
        self._body: ModalBodyResonator = body
        self._warmth_lp: float = 0.0
        self._warmth_coeff: float = warmth_coeff
        self._java_crispness: float = java_crispness
        self._java_env: float = 0.0
        self._java_decay: float = java_decay

    def pluck_baj(
        self, freq_hz: float, velocity: float, glide_seconds: float
    ) -> None:
        """Pluck the fretless *baj* string with *java* plectrum transient."""
        freq = validate_frequency("freq_hz", freq_hz, self._sample_rate_hz)
        vel = validate_unit_interval("velocity", velocity)
        glide = validate_range(
            "glide_seconds", glide_seconds, 0.0, MAX_CONTROL_SECONDS
        )
        self._baj.set_target_frequency(freq, glide)
        self._baj.pluck(vel, None, 0.68)
        self._baj.inject_transient(0.28 * vel * self._java_crispness)
        self._java_env = min(
            self._java_env + 0.35 * vel * self._java_crispness, 0.6
        )

    def glide_to(self, freq_hz: float, glide_seconds: float) -> None:
        """Glide the fretless *baj* string smoothly without re-plucking."""
        self._baj.set_target_frequency(freq_hz, glide_seconds)

    def set_meend_cents(self, cents: float) -> None:
        """Set continuous *meend* pitch bend in ``[-700.0, 700.0]`` cents."""
        self._baj.set_pitch_bend_cents_bounded(cents, -700.0, 700.0)

    def strum_chikari(self, velocity: float) -> None:
        """Strum all *chikari* rhythmic drone strings."""
        vel = validate_unit_interval("velocity", velocity)
        for c in self._chikari:
            c.pluck(vel * 0.75, None, 0.62)

    def baj_effective_freq_hz(self) -> float:
        """Return current effective pitch of the *baj* string in Hz."""
        return self._baj.effective_freq_hz()

    def taraf(self) -> TarafBank:
        """Return access to the *taraf* sympathetic bank."""
        return self._taraf

    def taraf_mut(self) -> TarafBank:
        """Return mutable access to the *taraf* sympathetic bank."""
        return self._taraf

    def reset(self) -> None:
        """Reset all strings, sympathetic bank, and body resonance."""
        self._baj.reset()
        for c in self._chikari:
            c.reset()
        self._taraf.reset()
        self._body.reset()
        self._warmth_lp = 0.0
        self._java_env = 0.0

    def clone(self) -> SarodSynth:
        """Return an independent deep copy of this ``SarodSynth``."""
        dup = SarodSynth.__new__(SarodSynth)
        dup._sample_rate_hz = self._sample_rate_hz
        dup._baj = self._baj.clone()
        dup._chikari = [c.clone() for c in self._chikari]
        dup._taraf = self._taraf.clone()
        dup._body = self._body.clone()
        dup._warmth_lp = self._warmth_lp
        dup._warmth_coeff = self._warmth_coeff
        dup._java_crispness = self._java_crispness
        dup._java_env = self._java_env
        dup._java_decay = self._java_decay
        return dup

    def process_sample(self) -> float:
        """Render one Sarod audio sample."""
        _, baj_audio = self._baj.tick_with_excitation(0.0)
        chikari_sum = 0.0
        for c in self._chikari:
            chikari_sum += c.process_sample()
        taraf_out = self._taraf.process_sample(baj_audio)

        java_click = self._java_env * 0.18
        self._java_env = _flush_denormal_unchecked(self._java_env * self._java_decay)

        raw_mix = (
            baj_audio * 0.72
            + chikari_sum * 0.20
            + taraf_out * 0.35
            + java_click
        )
        body_out = self._body.process_sample(raw_mix)
        warmth = (1.0 - self._warmth_coeff) * body_out + (
            self._warmth_coeff * self._warmth_lp
        )
        self._warmth_lp = _flush_denormal_unchecked(warmth)
        return _clamp_finite(self._warmth_lp, -1.0, 1.0)

    def render_block(self, output: list[float]) -> None:
        """Render a block of Sarod audio samples (transactional on error)."""
        n = validate_output_list(output)
        for i in range(n):
            output[i] = self.process_sample()

    def sample_rate_hz(self) -> float:
        """Return configured sample rate in Hz."""
        return self._sample_rate_hz


# ============================================================================
# Rudra / Saraswati Veena
# ============================================================================


@dataclass(frozen=True, slots=True)
class VeenaConfig:
    """Configuration for ``VeenaSynth``."""

    variant: VeenaVariant
    sa_hz: float
    melody_freq_hz: float
    tala_freqs_hz: Sequence[float]
    jawari: JawariConfig
    gamaka_rate_hz: float = 4.5
    gamaka_depth_cents: float = 45.0
    body_resonance: float = 0.55
    seed: int = 0xBEE4_A001

    def __post_init__(self) -> None:
        if isinstance(
            self.tala_freqs_hz, str | bytes | bytearray | memoryview
        ) or not isinstance(self.tala_freqs_hz, Sequence):
            raise IndianInstrumentError.out_of_range(
                "tala_freqs_hz", "tala_freqs_hz must be a sequence of floats"
            )
        if len(self.tala_freqs_hz) > MAX_STRINGS:
            raise IndianInstrumentError.limit_exceeded(
                "MAX_STRINGS", len(self.tala_freqs_hz), MAX_STRINGS
            )
        if isinstance(self.tala_freqs_hz, list):
            object.__setattr__(self, "tala_freqs_hz", tuple(self.tala_freqs_hz))

    @classmethod
    def new(cls, variant: VeenaVariant, sa_hz: float) -> VeenaConfig:
        """Preset for Rudra or Saraswati Veena tuned to ``sa_hz``."""
        if not isinstance(variant, VeenaVariant):
            raise IndianInstrumentError.out_of_range(
                "variant", "expected VeenaVariant"
            )
        sa = validate_range("sa_hz", sa_hz, MIN_STRING_FREQ_HZ, MAX_STRING_FREQ_HZ)
        return cls(
            variant=variant,
            sa_hz=sa,
            melody_freq_hz=sa,
            tala_freqs_hz=(sa * 1.5, sa * 2.0, sa),
            jawari=JawariConfig.veena(),
            gamaka_rate_hz=4.5,
            gamaka_depth_cents=45.0,
            body_resonance=0.55,
            seed=0xBEE4_A001,
        )


class VeenaSynth:
    """Rudra / Saraswati Veena synthesizer with *gamaka* and *tumbi* body."""

    __slots__ = (
        "_sample_rate_hz",
        "_variant",
        "_melody",
        "_tala",
        "_body",
        "_gamaka_rate_hz",
        "_gamaka_depth_cents",
        "_gamaka_phase",
        "_base_bend_cents",
    )

    def __init__(self, sample_rate_hz: float, config: VeenaConfig) -> None:
        """Construct a validated ``VeenaSynth``."""
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, VeenaConfig):
            raise IndianInstrumentError.out_of_range(
                "config", "expected VeenaConfig"
            )
        if not isinstance(config.variant, VeenaVariant):
            raise IndianInstrumentError.out_of_range(
                "variant", "expected VeenaVariant"
            )
        validate_frequency("sa_hz", config.sa_hz, sr)
        if isinstance(
            config.tala_freqs_hz, str | bytes | bytearray | memoryview
        ) or not isinstance(config.tala_freqs_hz, Sequence):
            raise IndianInstrumentError.out_of_range(
                "tala_freqs_hz", "tala_freqs_hz must be a sequence of floats"
            )
        validate_string_count("veena_total_strings", 1 + len(config.tala_freqs_hz))
        tala_list = list(config.tala_freqs_hz)

        if not isinstance(config.jawari, JawariConfig):
            raise IndianInstrumentError.out_of_range(
                "jawari", "expected JawariConfig"
            )
        validate_u64("seed", config.seed)

        gamaka_rate_hz = validate_range(
            "gamaka_rate_hz", config.gamaka_rate_hz, 0.0, 25.0
        )
        gamaka_depth_cents = validate_range(
            "gamaka_depth_cents", config.gamaka_depth_cents, 0.0, 700.0
        )
        body_res = validate_unit_interval("body_resonance", config.body_resonance)
        jawari = config.jawari.validate()

        melody = PluckedString(
            sr,
            StringParams(
                freq_hz=config.melody_freq_hz,
                decay=0.9972,
                damping=0.24,
                pluck_pos=0.18,
                bend_smoothing_seconds=0.0,
                jawari=jawari,
            ),
            config.seed,
        )

        tala: list[PluckedString] = []
        for i, f in enumerate(tala_list):
            t_seed = config.seed ^ (((i + 1) * 0x9E37_79B9) & U64_MAX)
            tala.append(
                PluckedString(
                    sr,
                    StringParams(
                        freq_hz=f,
                        decay=0.9960,
                        damping=0.26,
                        pluck_pos=0.16,
                        bend_smoothing_seconds=0.0,
                        jawari=jawari,
                    ),
                    t_seed,
                )
            )

        body = ModalBodyResonator.veena_tumbi(sr, config.variant, body_res)

        self._sample_rate_hz: float = sr
        self._variant: VeenaVariant = config.variant
        self._melody: PluckedString = melody
        self._tala: list[PluckedString] = tala
        self._body: ModalBodyResonator = body
        self._gamaka_rate_hz: float = gamaka_rate_hz
        self._gamaka_depth_cents: float = gamaka_depth_cents
        self._gamaka_phase: float = 0.0
        self._base_bend_cents: float = 0.0

    def variant(self) -> VeenaVariant:
        """Return configured Veena variant."""
        return self._variant

    def set_gamaka(self, rate_hz: float, depth_cents: float) -> None:
        """Configure *gamaka* rate (``[0, 25]`` Hz) and depth (``[0, 700]`` cents)."""
        rate = validate_range("gamaka_rate_hz", rate_hz, 0.0, 25.0)
        depth = validate_range("gamaka_depth_cents", depth_cents, 0.0, 700.0)
        self._gamaka_rate_hz = rate
        self._gamaka_depth_cents = depth

    def set_base_deflection_cents(self, cents: float) -> None:
        """Set steady upward string deflection bias in ``[0.0, 700.0]`` cents."""
        self._base_bend_cents = validate_range(
            "base_deflection_cents", cents, 0.0, 700.0
        )

    def pluck_melody(self, freq_hz: float, velocity: float) -> None:
        """Pluck the main Veena string at ``freq_hz`` (transactional)."""
        freq = validate_frequency("freq_hz", freq_hz, self._sample_rate_hz)
        vel = validate_unit_interval("velocity", velocity)
        self._melody.set_target_frequency(freq, 0.0)
        self._melody.pluck(vel, None, 0.70)

    def strum_tala(self, velocity: float) -> None:
        """Strum *tala* drone strings."""
        vel = validate_unit_interval("velocity", velocity)
        for s in self._tala:
            s.pluck(vel * 0.7, None, 0.60)

    def effective_melody_freq_hz(self) -> float:
        """Return current effective melody pitch in Hz."""
        return self._melody.effective_freq_hz()

    def body_mode_count(self) -> int:
        """Return number of modes in the *tumbi* body resonator."""
        return self._body.mode_count()

    def reset(self) -> None:
        """Reset all strings, *gamaka* phase, and *tumbi* resonator."""
        self._melody.reset()
        for s in self._tala:
            s.reset()
        self._body.reset()
        self._gamaka_phase = 0.0

    def clone(self) -> VeenaSynth:
        """Return an independent deep copy of this ``VeenaSynth``."""
        dup = VeenaSynth.__new__(VeenaSynth)
        dup._sample_rate_hz = self._sample_rate_hz
        dup._variant = self._variant
        dup._melody = self._melody.clone()
        dup._tala = [s.clone() for s in self._tala]
        dup._body = self._body.clone()
        dup._gamaka_rate_hz = self._gamaka_rate_hz
        dup._gamaka_depth_cents = self._gamaka_depth_cents
        dup._gamaka_phase = self._gamaka_phase
        dup._base_bend_cents = self._base_bend_cents
        return dup

    def process_sample(self) -> float:
        """Render one Veena audio sample."""
        lfo = 0.5 * (1.0 - math.cos(2.0 * math.pi * self._gamaka_phase))
        total_cents = _clamp_finite(
            self._base_bend_cents + self._gamaka_depth_cents * lfo, 0.0, 700.0
        )
        self._melody.set_pitch_bend_immediate_bounded(total_cents, 0.0, 700.0)
        self._gamaka_phase += self._gamaka_rate_hz / self._sample_rate_hz
        if self._gamaka_phase >= 1.0:
            self._gamaka_phase -= math.floor(self._gamaka_phase)

        melody_out = self._melody.process_sample()
        tala_sum = 0.0
        for s in self._tala:
            tala_sum += s.process_sample()
        mix = melody_out * 0.78 + tala_sum * 0.18
        return _clamp_finite(self._body.process_sample(mix), -1.0, 1.0)

    def render_block(self, output: list[float]) -> None:
        """Render a block of Veena samples (transactional on error)."""
        n = validate_output_list(output)
        for i in range(n):
            output[i] = self.process_sample()

    def sample_rate_hz(self) -> float:
        """Return configured sample rate in Hz."""
        return self._sample_rate_hz


# ============================================================================
# Santoor
# ============================================================================


@dataclass(frozen=True, slots=True)
class SantoorCourse:
    """Specification for one multi-string course on a ``SantoorSynth``."""

    freq_hz: float
    strings_in_course: int
    detune_cents: float


@dataclass(frozen=True, slots=True)
class SantoorConfig:
    """Configuration for ``SantoorSynth``."""

    courses: Sequence[SantoorCourse]
    dual_strike_delay_seconds: float = 0.0028
    dual_strike_ratio: float = 0.48
    body_resonance: float = 0.36
    seed: int = 0x5A47_0001

    def __post_init__(self) -> None:
        if isinstance(
            self.courses, str | bytes | bytearray | memoryview
        ) or not isinstance(self.courses, Sequence):
            raise IndianInstrumentError.out_of_range(
                "courses", "courses must be a sequence of SantoorCourse"
            )
        if len(self.courses) > MAX_STRINGS:
            raise IndianInstrumentError.limit_exceeded(
                "MAX_STRINGS", len(self.courses), MAX_STRINGS
            )
        if isinstance(self.courses, list):
            object.__setattr__(self, "courses", tuple(self.courses))

    @classmethod
    def standard_10_courses(cls, sa_hz: float) -> SantoorConfig:
        """Standard 10-course triple-string Kashmiri Santoor preset (30 strings)."""
        sa = validate_range("sa_hz", sa_hz, MIN_STRING_FREQ_HZ, MAX_STRING_FREQ_HZ)
        ratios = (
            1.0,
            9.0 / 8.0,
            5.0 / 4.0,
            4.0 / 3.0,
            3.0 / 2.0,
            5.0 / 3.0,
            15.0 / 8.0,
            2.0,
            9.0 / 4.0,
            5.0 / 2.0,
        )
        courses = tuple(
            SantoorCourse(
                freq_hz=sa * r, strings_in_course=3, detune_cents=3.0
            )
            for r in ratios
        )
        return cls(
            courses=courses,
            dual_strike_delay_seconds=0.0028,
            dual_strike_ratio=0.48,
            body_resonance=0.36,
            seed=0x5A47_0001,
        )


class _CourseSlot:
    __slots__ = (
        "start_idx",
        "count",
        "pending_bounce_samples",
        "pending_bounce_velocity",
    )

    def __init__(self, start_idx: int, count: int) -> None:
        self.start_idx: int = start_idx
        self.count: int = count
        self.pending_bounce_samples: int | None = None
        self.pending_bounce_velocity: float = 0.0

    def clone(self) -> _CourseSlot:
        dup = _CourseSlot(self.start_idx, self.count)
        dup.pending_bounce_samples = self.pending_bounce_samples
        dup.pending_bounce_velocity = self.pending_bounce_velocity
        return dup


class SantoorSynth:
    """Hammered box-zither Santoor synthesizer with multi-course detune shimmer."""

    __slots__ = (
        "_sample_rate_hz",
        "_strings",
        "_courses",
        "_body",
        "_dual_strike_samples",
        "_dual_strike_ratio",
        "_norm_scale",
    )

    def __init__(self, sample_rate_hz: float, config: SantoorConfig) -> None:
        """Construct a validated ``SantoorSynth``."""
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, SantoorConfig):
            raise IndianInstrumentError.out_of_range(
                "config", "expected SantoorConfig"
            )
        if isinstance(
            config.courses, str | bytes | bytearray | memoryview
        ) or not isinstance(config.courses, Sequence):
            raise IndianInstrumentError.out_of_range(
                "courses", "courses must be a sequence of SantoorCourse"
            )
        if len(config.courses) == 0:
            raise IndianInstrumentError.empty_input("courses")
        if len(config.courses) > MAX_STRINGS:
            raise IndianInstrumentError.limit_exceeded(
                "MAX_STRINGS", len(config.courses), MAX_STRINGS
            )
        courses_raw = list(config.courses)

        dual_delay = validate_range(
            "dual_strike_delay_seconds",
            config.dual_strike_delay_seconds,
            0.0005,
            0.02,
        )
        dual_ratio = validate_range(
            "dual_strike_ratio", config.dual_strike_ratio, 0.0, 0.8
        )
        body_res = validate_unit_interval("body_resonance", config.body_resonance)
        validate_u64("seed", config.seed)

        total_strings = 0
        validated_courses: list[SantoorCourse] = []
        for c in courses_raw:
            if not isinstance(c, SantoorCourse):
                raise IndianInstrumentError.out_of_range(
                    "courses", "expected SantoorCourse"
                )
            if (
                isinstance(c.strings_in_course, bool)
                or not isinstance(c.strings_in_course, int)
                or c.strings_in_course <= 0
                or c.strings_in_course > 4
            ):
                raise IndianInstrumentError.out_of_range(
                    "strings_in_course",
                    f"must be in [1, 4], got {c.strings_in_course!r}",
                )
            freq_hz = validate_frequency("course_freq_hz", c.freq_hz, sr)
            detune_cents = validate_range(
                "detune_cents", c.detune_cents, 0.0, 25.0
            )
            total_strings += c.strings_in_course
            validated_courses.append(
                SantoorCourse(
                    freq_hz=freq_hz,
                    strings_in_course=c.strings_in_course,
                    detune_cents=detune_cents,
                )
            )
        validate_string_count("santoor_total_strings", total_strings)

        max_freq = min(sr * 0.45, MAX_STRING_FREQ_HZ)
        strings: list[PluckedString] = []
        courses: list[_CourseSlot] = []
        seed_counter = 1

        for c in validated_courses:
            start_idx = len(strings)
            n = c.strings_in_course
            for i in range(n):
                if n == 1:
                    offset_cents = 0.0
                else:
                    norm = (float(i) / float(n - 1)) * 2.0 - 1.0
                    offset_cents = norm * c.detune_cents
                f = min(
                    max(
                        c.freq_hz * math.pow(2.0, offset_cents / 1200.0),
                        MIN_STRING_FREQ_HZ,
                    ),
                    max_freq,
                )
                s_seed = config.seed ^ ((seed_counter * 0x9E37_79B9) & U64_MAX)
                strings.append(
                    PluckedString(
                        sr,
                        StringParams(
                            freq_hz=f,
                            decay=0.9922,
                            damping=0.08,
                            pluck_pos=0.22,
                            bend_smoothing_seconds=0.0,
                            jawari=None,
                        ),
                        s_seed,
                    )
                )
                seed_counter += 1
            courses.append(_CourseSlot(start_idx=start_idx, count=n))

        body = ModalBodyResonator.santoor_box(sr, body_res)
        dual_strike_samples = max(1, round(dual_delay * sr))
        norm_scale = 1.0 / max(math.sqrt(total_strings), 1.0)

        self._sample_rate_hz: float = sr
        self._strings: list[PluckedString] = strings
        self._courses: list[_CourseSlot] = courses
        self._body: ModalBodyResonator = body
        self._dual_strike_samples: int = dual_strike_samples
        self._dual_strike_ratio: float = dual_ratio
        self._norm_scale: float = norm_scale

    def course_count(self) -> int:
        """Return number of multi-string courses."""
        return len(self._courses)

    def total_strings(self) -> int:
        """Return total physical strings across all courses (``<= MAX_STRINGS``)."""
        return len(self._strings)

    def strike_course(self, course_index: int, velocity: float) -> None:
        """Strike a course with *mezrab* mallet excitation (transactional)."""
        vel = validate_unit_interval("velocity", velocity)
        course_len = len(self._courses)
        if isinstance(course_index, bool) or not isinstance(course_index, int):
            raise IndianInstrumentError.out_of_range(
                "course_index", "course_index must be a non-negative integer"
            )
        if course_index < 0 or course_index >= course_len:
            raise IndianInstrumentError.out_of_range(
                "course_index",
                f"index {course_index} out of bounds for {course_len} courses",
            )
        slot = self._courses[course_index]
        for s in self._strings[slot.start_idx : slot.start_idx + slot.count]:
            s.pluck(vel, 0.24, 0.92)
            s.inject_transient(0.22 * vel)
        if self._dual_strike_ratio > 0.0 and vel > 0.0:
            slot.pending_bounce_samples = self._dual_strike_samples
            slot.pending_bounce_velocity = vel * self._dual_strike_ratio

    def reset(self) -> None:
        """Reset all courses, pending bounces, and box resonator."""
        for s in self._strings:
            s.reset()
        for c in self._courses:
            c.pending_bounce_samples = None
            c.pending_bounce_velocity = 0.0
        self._body.reset()

    def clone(self) -> SantoorSynth:
        """Return an independent deep copy of this ``SantoorSynth``."""
        dup = SantoorSynth.__new__(SantoorSynth)
        dup._sample_rate_hz = self._sample_rate_hz
        dup._strings = [s.clone() for s in self._strings]
        dup._courses = [c.clone() for c in self._courses]
        dup._body = self._body.clone()
        dup._dual_strike_samples = self._dual_strike_samples
        dup._dual_strike_ratio = self._dual_strike_ratio
        dup._norm_scale = self._norm_scale
        return dup

    def process_sample(self) -> float:
        """Render one Santoor audio sample."""
        for c in self._courses:
            rem = c.pending_bounce_samples
            if rem is not None:
                if rem == 0:
                    bvel = c.pending_bounce_velocity
                    for s in self._strings[c.start_idx : c.start_idx + c.count]:
                        s.pluck(bvel, 0.18, 0.95)
                    c.pending_bounce_samples = None
                else:
                    c.pending_bounce_samples = rem - 1

        total = 0.0
        for s in self._strings:
            total += s.process_sample()
        mixed = total * self._norm_scale * 1.6
        return _clamp_finite(self._body.process_sample(mixed), -1.0, 1.0)

    def render_block(self, output: list[float]) -> None:
        """Render a block of Santoor samples (transactional on error)."""
        n = validate_output_list(output)
        for i in range(n):
            output[i] = self.process_sample()

    def sample_rate_hz(self) -> float:
        """Return configured sample rate in Hz."""
        return self._sample_rate_hz
