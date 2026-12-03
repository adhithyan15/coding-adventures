"""Physical models for Mridangam, Pakhawaj, Ghatam, Kanjira, and Dholak (`IND04`)."""

from __future__ import annotations

import math
from dataclasses import dataclass, replace
from enum import Enum

from indian_percussion.error import (
    PercussionError,
    cents_to_ratio,
    clamp_float,
    flush_denormal_unchecked,
    safe_soft_clip,
    validate_coupling,
    validate_frequency_hz,
    validate_output_list,
    validate_sample_rate,
    validate_u64,
    validate_unit,
)
from indian_percussion.modal import (
    HelmholtzCavity,
    ModalBank,
    ModeSpec,
    SplitMix64,
    StrikeExcitation,
)

BARREL_TREBLE_SPECS: tuple[ModeSpec, ...] = (
    ModeSpec(ratio=1.00, gain=1.05, decay_seconds=0.46),
    ModeSpec(ratio=2.00, gain=0.90, decay_seconds=0.38),
    ModeSpec(ratio=3.00, gain=0.65, decay_seconds=0.28),
    ModeSpec(ratio=4.00, gain=0.42, decay_seconds=0.20),
    ModeSpec(ratio=5.00, gain=0.25, decay_seconds=0.14),
    ModeSpec(ratio=1.52, gain=0.48, decay_seconds=0.30),
    ModeSpec(ratio=2.51, gain=0.34, decay_seconds=0.18),
)

BARREL_BASS_SPECS: tuple[ModeSpec, ...] = (
    ModeSpec(ratio=1.00, gain=1.25, decay_seconds=0.60),
    ModeSpec(ratio=1.48, gain=0.58, decay_seconds=0.34),
    ModeSpec(ratio=2.02, gain=0.46, decay_seconds=0.25),
    ModeSpec(ratio=2.75, gain=0.26, decay_seconds=0.13),
    ModeSpec(ratio=3.60, gain=0.15, decay_seconds=0.08),
)

GHATAM_SHELL_SPECS: tuple[ModeSpec, ...] = (
    ModeSpec(ratio=1.00, gain=0.85, decay_seconds=0.24),
    ModeSpec(ratio=2.76, gain=0.95, decay_seconds=0.20),
    ModeSpec(ratio=4.18, gain=0.72, decay_seconds=0.16),
    ModeSpec(ratio=5.92, gain=0.55, decay_seconds=0.12),
    ModeSpec(ratio=7.64, gain=0.38, decay_seconds=0.09),
    ModeSpec(ratio=9.35, gain=0.24, decay_seconds=0.06),
)

KANJIRA_MEMBRANE_SPECS: tuple[ModeSpec, ...] = (
    ModeSpec(ratio=1.00, gain=1.15, decay_seconds=0.32),
    ModeSpec(ratio=1.59, gain=0.72, decay_seconds=0.22),
    ModeSpec(ratio=2.14, gain=0.50, decay_seconds=0.16),
    ModeSpec(ratio=2.65, gain=0.34, decay_seconds=0.11),
    ModeSpec(ratio=3.16, gain=0.22, decay_seconds=0.07),
)

KANJIRA_JINGLE_SPECS: tuple[ModeSpec, ...] = (
    ModeSpec(ratio=2.10, gain=0.65, decay_seconds=0.09),
    ModeSpec(ratio=2.92, gain=0.72, decay_seconds=0.075),
    ModeSpec(ratio=3.81, gain=0.60, decay_seconds=0.06),
    ModeSpec(ratio=4.73, gain=0.48, decay_seconds=0.048),
)

DHOLAK_TREBLE_SPECS: tuple[ModeSpec, ...] = (
    ModeSpec(ratio=1.00, gain=1.00, decay_seconds=0.32),
    ModeSpec(ratio=1.72, gain=0.85, decay_seconds=0.24),
    ModeSpec(ratio=2.38, gain=0.62, decay_seconds=0.18),
    ModeSpec(ratio=3.12, gain=0.42, decay_seconds=0.12),
    ModeSpec(ratio=4.05, gain=0.24, decay_seconds=0.08),
)

DHOLAK_BASS_SPECS: tuple[ModeSpec, ...] = (
    ModeSpec(ratio=1.00, gain=1.20, decay_seconds=0.46),
    ModeSpec(ratio=1.56, gain=0.55, decay_seconds=0.26),
    ModeSpec(ratio=2.12, gain=0.38, decay_seconds=0.16),
    ModeSpec(ratio=2.88, gain=0.20, decay_seconds=0.09),
)


class _BarrelDrumCore:
    """Shared double-headed barrel drum core (Mridangam & Pakhawaj)."""

    __slots__ = (
        "_treble_bank",
        "_bass_bank",
        "_cavity",
        "_treble_exc",
        "_bass_exc",
        "_gumki_pressure",
        "_last_bass_bend_cents",
        "_bend_dirty",
    )

    def __init__(
        self,
        sr: float,
        treble_hz: float,
        bass_hz: float,
        cavity_hz: float,
        cavity_coupling: float,
        gumki_pressure: float,
        seed: int,
    ) -> None:
        self._treble_bank: ModalBank = ModalBank.from_specs(
            sr, treble_hz, BARREL_TREBLE_SPECS
        )
        self._bass_bank: ModalBank = ModalBank.from_specs(
            sr, bass_hz, BARREL_BASS_SPECS
        )
        self._cavity: HelmholtzCavity = HelmholtzCavity(
            sr, cavity_hz, 0.45, cavity_coupling, 0.55
        )
        self._treble_exc: StrikeExcitation = StrikeExcitation(sr, seed)
        self._bass_exc: StrikeExcitation = StrikeExcitation(
            sr, seed ^ 0x9E37_79B9_7F4A_7C15
        )
        self._gumki_pressure: float = gumki_pressure
        self._last_bass_bend_cents: float = 0.0
        self._bend_dirty: bool = False

    def clone(self) -> _BarrelDrumCore:
        copy = _BarrelDrumCore.__new__(_BarrelDrumCore)
        copy._treble_bank = self._treble_bank.clone()
        copy._bass_bank = self._bass_bank.clone()
        copy._cavity = self._cavity.clone()
        copy._treble_exc = self._treble_exc.clone()
        copy._bass_exc = self._bass_exc.clone()
        copy._gumki_pressure = self._gumki_pressure
        copy._last_bass_bend_cents = self._last_bass_bend_cents
        copy._bend_dirty = self._bend_dirty
        return copy

    def set_gumki_pressure(self, pressure: float) -> None:
        self._gumki_pressure = validate_unit("gumki_pressure", pressure)
        self._bend_dirty = True

    def sample_rate_hz(self) -> float:
        return self._treble_bank.sample_rate_hz()

    def reset(self) -> None:
        self._treble_bank.reset()
        self._bass_bank.reset()
        self._cavity.reset()
        self._treble_exc.reset()
        self._bass_exc.reset()
        self._last_bass_bend_cents = 0.0
        self._bend_dirty = False

    def max_pole_radius(self) -> float:
        return max(
            self._treble_bank.max_pole_radius(),
            self._bass_bank.max_pole_radius(),
            self._cavity.pole_radius(),
        )

    def trigger_treble(
        self,
        velocity: float,
        weights: list[float],
        decay_scale: float,
        pulse_ms: float,
        noise_amp: float,
        noise_ms: float,
    ) -> None:
        next_bank = self._treble_bank.clone()
        next_bank.set_stroke_weights_in_place(weights, decay_scale)
        next_exc = self._treble_exc.clone()
        next_exc.trigger(velocity, pulse_ms, noise_amp, noise_ms, 0.0, 0.0, 20.0)
        self._treble_bank = next_bank
        self._treble_exc = next_exc

    def trigger_bass(
        self,
        velocity: float,
        weights: list[float],
        decay_scale: float,
        pulse_ms: float,
        noise_amp: float,
        noise_ms: float,
        b_start: float,
        b_end: float,
        b_ms: float,
    ) -> None:
        next_bank = self._bass_bank.clone()
        next_bank.set_stroke_weights_in_place(weights, decay_scale)
        next_exc = self._bass_exc.clone()
        next_exc.trigger(
            velocity, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms
        )
        self._bass_bank = next_bank
        self._bass_exc = next_exc
        self._bend_dirty = True

    def process_sample(self, treble_mix: float, bass_mix: float) -> float:
        t_drive, _ = self._treble_exc.next_step()
        b_drive, contour_cents = self._bass_exc.next_step()
        target_cents = flush_denormal_unchecked(
            clamp_float(
                contour_cents + self._gumki_pressure * 140.0, -1200.0, 1200.0
            )
        )
        if self._bend_dirty or abs(target_cents - self._last_bass_bend_cents) > 0.25:
            ratio = cents_to_ratio(target_cents)
            self._bass_bank.modulate_in_place(ratio, 1.0)
            self._cavity.modulate(math.sqrt(ratio), 1.0)
            self._last_bass_bend_cents = target_cents
            self._bend_dirty = False
        fb = self._cavity.membrane_feedback()
        t_out = self._treble_bank.process_sample_coupled(t_drive, fb * 0.25)
        b_out = self._bass_bank.process_sample_coupled(b_drive, fb)
        cav_out = self._cavity.process_sample(b_out + t_out * 0.2)
        return safe_soft_clip(t_out * treble_mix + (b_out + cav_out) * bass_mix)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, _BarrelDrumCore):
            return NotImplemented
        return (
            self._treble_bank == other._treble_bank
            and self._bass_bank == other._bass_bank
            and self._cavity == other._cavity
            and self._treble_exc == other._treble_exc
            and self._bass_exc == other._bass_exc
            and self._gumki_pressure == other._gumki_pressure
            and self._last_bass_bend_cents == other._last_bass_bend_cents
            and self._bend_dirty == other._bend_dirty
        )


# ============================================================================
# 1. Mridangam
# ============================================================================


class MridangamStroke(Enum):
    """Strokes for the South Indian **Mridangam**."""

    THA = "Tha"
    THOM = "Thom"
    NAM = "Nam"
    DHIN = "Dhin"
    CHAPU = "Chapu"
    GUMKI = "Gumki"
    KI = "Ki"
    TA = "Ta"


@dataclass(frozen=True, slots=True)
class MridangamConfig:
    """Configuration for ``Mridangam``."""

    treble_hz: float = 261.63
    bass_hz: float = 87.31
    cavity_hz: float = 118.0
    cavity_coupling: float = 0.45
    gumki_pressure: float = 0.30
    damping: float = 0.22
    seed: int = 0x1D04_0010

    def validate(self, sample_rate_hz: float) -> MridangamConfig:
        """Validate and canonicalize stored fields against ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        treble_hz = validate_frequency_hz("mridangam.treble_hz", self.treble_hz, sr)
        bass_hz = validate_frequency_hz("mridangam.bass_hz", self.bass_hz, sr)
        cavity_hz = validate_frequency_hz("mridangam.cavity_hz", self.cavity_hz, sr)
        cavity_coupling = validate_coupling(
            "mridangam.cavity_coupling", self.cavity_coupling
        )
        gumki_pressure = validate_unit(
            "mridangam.gumki_pressure", self.gumki_pressure
        )
        damping = validate_unit("mridangam.damping", self.damping)
        seed = validate_u64("mridangam.seed", self.seed)
        return MridangamConfig(
            treble_hz=treble_hz,
            bass_hz=bass_hz,
            cavity_hz=cavity_hz,
            cavity_coupling=cavity_coupling,
            gumki_pressure=gumki_pressure,
            damping=damping,
            seed=seed,
        )


class Mridangam:
    """Physical model of the South Indian **Mridangam**."""

    __slots__ = ("_config", "_core")

    def __init__(self, sample_rate_hz: float, config: MridangamConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, MridangamConfig):
            raise PercussionError.invalid_configuration("expected MridangamConfig")
        cfg = config.validate(sr)
        self._config: MridangamConfig = cfg
        self._core: _BarrelDrumCore = _BarrelDrumCore(
            sr,
            cfg.treble_hz,
            cfg.bass_hz,
            cfg.cavity_hz,
            cfg.cavity_coupling,
            cfg.gumki_pressure,
            cfg.seed,
        )

    def clone(self) -> Mridangam:
        """Return an independent deep copy of this ``Mridangam``."""
        copy = Mridangam.__new__(Mridangam)
        copy._config = self._config
        copy._core = self._core.clone()
        return copy

    def set_gumki_pressure(self, pressure: float) -> None:
        """Update continuous *gumki* bass pressure in ``[0.0, 1.0]``."""
        p = validate_unit("mridangam.gumki_pressure", pressure)
        self._core.set_gumki_pressure(p)
        self._config = replace(self._config, gumki_pressure=p)

    def trigger(self, stroke: MridangamStroke, velocity: float) -> None:
        """Trigger a Mridangam stroke atomically."""
        if not isinstance(stroke, MridangamStroke):
            raise PercussionError.invalid_configuration("expected MridangamStroke")
        vel = validate_unit("velocity", velocity)
        damp = 1.15 - 0.65 * self._config.damping
        next_core = self._core.clone()

        if stroke is MridangamStroke.THA:
            next_core.trigger_bass(
                vel,
                [0.45, 0.38, 0.30, 0.55, 0.40],
                clamp_float(0.14 * damp, 0.02, 8.0),
                2.0,
                0.68,
                5.5,
                0.0,
                0.0,
                20.0,
            )
        elif stroke is MridangamStroke.THOM:
            next_core.trigger_bass(
                vel,
                [1.30, 0.60, 0.45, 0.22, 0.10],
                clamp_float(1.25 * damp, 0.02, 8.0),
                5.2,
                0.18,
                9.0,
                280.0,
                0.0,
                140.0,
            )
        elif stroke is MridangamStroke.GUMKI:
            sweep = 220.0 + self._config.gumki_pressure * 480.0
            next_core.trigger_bass(
                vel,
                [1.35, 0.65, 0.48, 0.24, 0.12],
                clamp_float(1.30 * damp, 0.02, 8.0),
                5.0,
                0.16,
                8.5,
                -160.0,
                sweep,
                160.0,
            )
        elif stroke is MridangamStroke.NAM:
            next_core.trigger_treble(
                vel,
                [0.35, 1.25, 1.00, 0.55, 0.28, 0.30, 0.20],
                clamp_float(0.95 * damp, 0.02, 8.0),
                1.5,
                0.34,
                5.0,
            )
        elif stroke is MridangamStroke.CHAPU:
            next_core.trigger_treble(
                vel,
                [0.30, 1.15, 0.85, 0.45, 0.25, 1.10, 0.72],
                clamp_float(1.35 * damp, 0.02, 8.0),
                1.6,
                0.26,
                5.5,
            )
        elif stroke is MridangamStroke.DHIN:
            next_core.trigger_treble(
                vel,
                [0.95, 1.05, 0.75, 0.40, 0.20, 0.32, 0.18],
                clamp_float(1.15 * damp, 0.02, 8.0),
                1.8,
                0.28,
                5.5,
            )
            next_core.trigger_bass(
                vel,
                [1.25, 0.58, 0.42, 0.20, 0.10],
                clamp_float(1.20 * damp, 0.02, 8.0),
                5.0,
                0.18,
                8.5,
                240.0,
                0.0,
                130.0,
            )
        else:
            next_core.trigger_treble(
                vel,
                [0.30, 0.26, 0.18, 0.10, 0.05, 0.48, 0.36],
                clamp_float(0.16 * damp, 0.02, 8.0),
                1.2,
                0.56,
                4.0,
            )
        self._core = next_core

    def reset(self) -> None:
        """Reset all resonator and excitation state."""
        self._core.reset()

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._core.sample_rate_hz()

    def max_pole_radius(self) -> float:
        """Maximum pole radius across all modes (``< 1.0``)."""
        return self._core.max_pole_radius()

    def process_sample(self) -> float:
        """Advance by one sample."""
        return self._core.process_sample(0.85, 0.90)

    def render_block(self, output: list[float]) -> None:
        """Fill ``output`` with samples (``len(output) <= MAX_BLOCK_SAMPLES``)."""
        count = validate_output_list(output)
        rendered = [self.process_sample() for _ in range(count)]
        output[:] = rendered

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Mridangam):
            return NotImplemented
        return self._config == other._config and self._core == other._core


# ============================================================================
# 2. Pakhawaj
# ============================================================================


class PakhawajStroke(Enum):
    """Strokes for the North Indian **Pakhawaj** barrel drum."""

    TA = "Ta"
    NA = "Na"
    DHIN = "Dhin"
    DHA = "Dha"
    KAT = "Kat"
    THOM = "Thom"
    GE = "Ge"
    TI = "Ti"
    RA = "Ra"
    KI = "Ki"


@dataclass(frozen=True, slots=True)
class PakhawajConfig:
    """Configuration for ``Pakhawaj``."""

    dayan_hz: float = 174.61
    bayan_hz: float = 65.41
    cavity_hz: float = 96.0
    cavity_coupling: float = 0.50
    gumki_pressure: float = 0.25
    damping: float = 0.20
    seed: int = 0x1D04_0020

    def validate(self, sample_rate_hz: float) -> PakhawajConfig:
        """Validate and canonicalize stored fields against ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        dayan_hz = validate_frequency_hz("pakhawaj.dayan_hz", self.dayan_hz, sr)
        bayan_hz = validate_frequency_hz("pakhawaj.bayan_hz", self.bayan_hz, sr)
        cavity_hz = validate_frequency_hz("pakhawaj.cavity_hz", self.cavity_hz, sr)
        cavity_coupling = validate_coupling(
            "pakhawaj.cavity_coupling", self.cavity_coupling
        )
        gumki_pressure = validate_unit(
            "pakhawaj.gumki_pressure", self.gumki_pressure
        )
        damping = validate_unit("pakhawaj.damping", self.damping)
        seed = validate_u64("pakhawaj.seed", self.seed)
        return PakhawajConfig(
            dayan_hz=dayan_hz,
            bayan_hz=bayan_hz,
            cavity_hz=cavity_hz,
            cavity_coupling=cavity_coupling,
            gumki_pressure=gumki_pressure,
            damping=damping,
            seed=seed,
        )


class Pakhawaj:
    """Physical model of the North Indian **Pakhawaj**."""

    __slots__ = ("_config", "_core")

    def __init__(self, sample_rate_hz: float, config: PakhawajConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, PakhawajConfig):
            raise PercussionError.invalid_configuration("expected PakhawajConfig")
        cfg = config.validate(sr)
        self._config: PakhawajConfig = cfg
        self._core: _BarrelDrumCore = _BarrelDrumCore(
            sr,
            cfg.dayan_hz,
            cfg.bayan_hz,
            cfg.cavity_hz,
            cfg.cavity_coupling,
            cfg.gumki_pressure,
            cfg.seed,
        )

    def clone(self) -> Pakhawaj:
        """Return an independent deep copy of this ``Pakhawaj``."""
        copy = Pakhawaj.__new__(Pakhawaj)
        copy._config = self._config
        copy._core = self._core.clone()
        return copy

    def set_gumki_pressure(self, pressure: float) -> None:
        """Update continuous bass *gumki* modulation (``[0.0, 1.0]``)."""
        p = validate_unit("pakhawaj.gumki_pressure", pressure)
        self._core.set_gumki_pressure(p)
        self._config = replace(self._config, gumki_pressure=p)

    def trigger(self, stroke: PakhawajStroke, velocity: float) -> None:
        """Trigger a Pakhawaj stroke atomically."""
        if not isinstance(stroke, PakhawajStroke):
            raise PercussionError.invalid_configuration("expected PakhawajStroke")
        vel = validate_unit("velocity", velocity)
        damp = 1.15 - 0.65 * self._config.damping
        next_core = self._core.clone()

        if stroke in (PakhawajStroke.TA, PakhawajStroke.NA):
            next_core.trigger_treble(
                vel,
                [0.32, 1.25, 0.98, 0.52, 0.25, 0.35, 0.22],
                clamp_float(1.05 * damp, 0.02, 8.0),
                1.8,
                0.35,
                6.0,
            )
        elif stroke in (PakhawajStroke.THOM, PakhawajStroke.GE):
            next_core.trigger_bass(
                vel,
                [1.35, 0.62, 0.48, 0.24, 0.12],
                clamp_float(1.35 * damp, 0.02, 8.0),
                5.8,
                0.20,
                10.0,
                310.0,
                0.0,
                160.0,
            )
        elif stroke in (PakhawajStroke.DHA, PakhawajStroke.DHIN):
            weights = (
                [1.05, 1.00, 0.72, 0.38, 0.18, 0.24, 0.14]
                if stroke is PakhawajStroke.DHIN
                else [0.38, 1.22, 0.95, 0.50, 0.24, 0.34, 0.20]
            )
            next_core.trigger_treble(
                vel,
                weights,
                clamp_float(1.15 * damp, 0.02, 8.0),
                1.9,
                0.32,
                6.0,
            )
            next_core.trigger_bass(
                vel,
                [1.35, 0.60, 0.45, 0.22, 0.11],
                clamp_float(1.32 * damp, 0.02, 8.0),
                5.6,
                0.20,
                10.0,
                290.0,
                0.0,
                155.0,
            )
        elif stroke is PakhawajStroke.KAT:
            next_core.trigger_bass(
                vel,
                [0.40, 0.45, 0.38, 0.58, 0.44],
                clamp_float(0.18 * damp, 0.02, 8.0),
                1.8,
                0.72,
                5.0,
                50.0,
                0.0,
                25.0,
            )
        else:
            next_core.trigger_treble(
                vel,
                [0.34, 0.28, 0.18, 0.10, 0.05, 0.52, 0.40],
                clamp_float(0.17 * damp, 0.02, 8.0),
                1.3,
                0.58,
                4.2,
            )
        self._core = next_core

    def reset(self) -> None:
        """Reset all resonator and excitation state."""
        self._core.reset()

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._core.sample_rate_hz()

    def max_pole_radius(self) -> float:
        """Maximum pole radius across all modes (``< 1.0``)."""
        return self._core.max_pole_radius()

    def process_sample(self) -> float:
        """Advance by one sample."""
        return self._core.process_sample(0.84, 0.95)

    def render_block(self, output: list[float]) -> None:
        """Fill ``output`` with samples (``len(output) <= MAX_BLOCK_SAMPLES``)."""
        count = validate_output_list(output)
        rendered = [self.process_sample() for _ in range(count)]
        output[:] = rendered

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Pakhawaj):
            return NotImplemented
        return self._config == other._config and self._core == other._core


# ============================================================================
# 3. Ghatam
# ============================================================================


class GhatamStroke(Enum):
    """Strokes for the South Indian **Ghatam** (baked clay pot)."""

    THA = "Tha"
    KI = "Ki"
    TA = "Ta"
    NAM = "Nam"
    GUMKI = "Gumki"


@dataclass(frozen=True, slots=True)
class GhatamConfig:
    """Configuration for ``Ghatam``."""

    shell_hz: float = 392.0
    cavity_hz: float = 110.0
    cavity_coupling: float = 0.52
    gumki_pressure: float = 0.25
    damping: float = 0.18
    seed: int = 0x1D04_0030

    def validate(self, sample_rate_hz: float) -> GhatamConfig:
        """Validate and canonicalize stored fields against ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        shell_hz = validate_frequency_hz("ghatam.shell_hz", self.shell_hz, sr)
        cavity_hz = validate_frequency_hz("ghatam.cavity_hz", self.cavity_hz, sr)
        cavity_coupling = validate_coupling(
            "ghatam.cavity_coupling", self.cavity_coupling
        )
        gumki_pressure = validate_unit("ghatam.gumki_pressure", self.gumki_pressure)
        damping = validate_unit("ghatam.damping", self.damping)
        seed = validate_u64("ghatam.seed", self.seed)
        return GhatamConfig(
            shell_hz=shell_hz,
            cavity_hz=cavity_hz,
            cavity_coupling=cavity_coupling,
            gumki_pressure=gumki_pressure,
            damping=damping,
            seed=seed,
        )


class Ghatam:
    """Physical model of the South Indian **Ghatam**."""

    __slots__ = (
        "_config",
        "_shell",
        "_cavity",
        "_excitation",
        "_last_cavity_bend_cents",
        "_bend_dirty",
    )

    def __init__(self, sample_rate_hz: float, config: GhatamConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, GhatamConfig):
            raise PercussionError.invalid_configuration("expected GhatamConfig")
        cfg = config.validate(sr)
        self._config: GhatamConfig = cfg
        self._shell: ModalBank = ModalBank.from_specs(
            sr, cfg.shell_hz, GHATAM_SHELL_SPECS
        )
        self._cavity: HelmholtzCavity = HelmholtzCavity(
            sr, cfg.cavity_hz, 0.36, cfg.cavity_coupling, 0.92
        )
        self._excitation: StrikeExcitation = StrikeExcitation(sr, cfg.seed)
        self._last_cavity_bend_cents: float = 0.0
        self._bend_dirty: bool = False

    def clone(self) -> Ghatam:
        """Return an independent deep copy of this ``Ghatam``."""
        copy = Ghatam.__new__(Ghatam)
        copy._config = self._config
        copy._shell = self._shell.clone()
        copy._cavity = self._cavity.clone()
        copy._excitation = self._excitation.clone()
        copy._last_cavity_bend_cents = self._last_cavity_bend_cents
        copy._bend_dirty = self._bend_dirty
        return copy

    def set_gumki_pressure(self, pressure: float) -> None:
        """Update continuous abdomen-aperture *gumki* pitch occlusion."""
        p = validate_unit("ghatam.gumki_pressure", pressure)
        self._config = replace(self._config, gumki_pressure=p)
        self._bend_dirty = True

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._shell.sample_rate_hz()

    def trigger(self, stroke: GhatamStroke, velocity: float) -> None:
        """Trigger a Ghatam stroke atomically."""
        if not isinstance(stroke, GhatamStroke):
            raise PercussionError.invalid_configuration("expected GhatamStroke")
        vel = validate_unit("velocity", velocity)
        damp = 1.15 - 0.60 * self._config.damping
        base_gumki = -self._config.gumki_pressure * 450.0

        if stroke is GhatamStroke.THA:
            weights = [1.20, 0.65, 0.45, 0.25, 0.14, 0.08]
            decay_scale, pulse_ms, noise_amp, noise_ms = 0.95, 3.2, 0.26, 5.0
            b_start, b_end, b_ms = base_gumki + 90.0, base_gumki, 70.0
        elif stroke is GhatamStroke.KI:
            weights = [0.32, 0.95, 1.15, 0.95, 0.72, 0.52]
            decay_scale, pulse_ms, noise_amp, noise_ms = 0.35, 0.65, 0.48, 2.8
            b_start, b_end, b_ms = base_gumki, base_gumki, 20.0
        elif stroke is GhatamStroke.TA:
            weights = [0.50, 1.15, 0.95, 0.68, 0.45, 0.28]
            decay_scale, pulse_ms, noise_amp, noise_ms = 0.55, 0.85, 0.38, 3.2
            b_start, b_end, b_ms = base_gumki, base_gumki, 25.0
        elif stroke is GhatamStroke.NAM:
            weights = [0.95, 1.05, 0.80, 0.48, 0.26, 0.14]
            decay_scale, pulse_ms, noise_amp, noise_ms = 1.15, 1.4, 0.22, 4.0
            b_start, b_end, b_ms = base_gumki, base_gumki, 30.0
        else:
            weights = [1.25, 0.75, 0.50, 0.30, 0.16, 0.08]
            decay_scale, pulse_ms, noise_amp, noise_ms = 1.25, 3.6, 0.20, 6.0
            b_start = -380.0
            b_end = 260.0 * (1.0 - 0.5 * self._config.gumki_pressure)
            b_ms = 150.0

        next_shell = self._shell.clone()
        next_shell.set_stroke_weights_in_place(
            weights, clamp_float(decay_scale * damp, 0.02, 8.0)
        )
        next_exc = self._excitation.clone()
        next_exc.trigger(vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms)
        self._shell = next_shell
        self._excitation = next_exc
        self._bend_dirty = True

    def reset(self) -> None:
        """Reset ceramic shell, Helmholtz cavity, and excitation state."""
        self._shell.reset()
        self._cavity.reset()
        self._excitation.reset()
        self._last_cavity_bend_cents = 0.0
        self._bend_dirty = False

    def max_pole_radius(self) -> float:
        """Maximum pole radius across shell modes and Helmholtz cavity (``< 1.0``)."""
        return max(self._shell.max_pole_radius(), self._cavity.pole_radius())

    def process_sample(self) -> float:
        """Advance by one sample."""
        drive, contour_cents = self._excitation.next_step()
        cav_cents = flush_denormal_unchecked(
            clamp_float(
                contour_cents - self._config.gumki_pressure * 220.0,
                -1200.0,
                1200.0,
            )
        )
        if self._bend_dirty or abs(cav_cents - self._last_cavity_bend_cents) > 0.25:
            ratio = cents_to_ratio(cav_cents)
            self._cavity.modulate(ratio, 1.0)
            self._last_cavity_bend_cents = cav_cents
            self._bend_dirty = False
        mem = self._shell.process_sample_coupled(
            drive, self._cavity.membrane_feedback()
        )
        cav = self._cavity.process_coupled(drive * 0.45, mem)
        return safe_soft_clip((mem * 0.72 + cav * 0.95) * 0.88)

    def render_block(self, output: list[float]) -> None:
        """Fill ``output`` with samples (``len(output) <= MAX_BLOCK_SAMPLES``)."""
        count = validate_output_list(output)
        rendered = [self.process_sample() for _ in range(count)]
        output[:] = rendered

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Ghatam):
            return NotImplemented
        return (
            self._config == other._config
            and self._shell == other._shell
            and self._cavity == other._cavity
            and self._excitation == other._excitation
            and self._last_cavity_bend_cents == other._last_cavity_bend_cents
            and self._bend_dirty == other._bend_dirty
        )


# ============================================================================
# 4. Kanjira
# ============================================================================


class KanjiraStroke(Enum):
    """Strokes for the South Indian **Kanjira** frame drum."""

    TA = "Ta"
    THA = "Tha"
    KI = "Ki"
    NAM = "Nam"
    GUMKI = "Gumki"


@dataclass(frozen=True, slots=True)
class KanjiraConfig:
    """Configuration for ``Kanjira``."""

    fundamental_hz: float = 110.0
    pitch_bend: float = 0.25
    jingle_mix: float = 0.55
    damping: float = 0.22
    seed: int = 0x1D04_0040

    def validate(self, sample_rate_hz: float) -> KanjiraConfig:
        """Validate and canonicalize stored fields against ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        fundamental_hz = validate_frequency_hz(
            "kanjira.fundamental_hz", self.fundamental_hz, sr
        )
        pitch_bend = validate_unit("kanjira.pitch_bend", self.pitch_bend)
        jingle_mix = validate_unit("kanjira.jingle_mix", self.jingle_mix)
        damping = validate_unit("kanjira.damping", self.damping)
        seed = validate_u64("kanjira.seed", self.seed)
        return KanjiraConfig(
            fundamental_hz=fundamental_hz,
            pitch_bend=pitch_bend,
            jingle_mix=jingle_mix,
            damping=damping,
            seed=seed,
        )


class Kanjira:
    """Physical model of South Indian **Kanjira** (skin + metallic jingle)."""

    __slots__ = (
        "_config",
        "_membrane",
        "_jingles",
        "_excitation",
        "_jingle_rng",
        "_jingle_burst_env",
        "_jingle_burst_decay",
        "_last_bend_cents",
        "_bend_dirty",
    )

    def __init__(self, sample_rate_hz: float, config: KanjiraConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, KanjiraConfig):
            raise PercussionError.invalid_configuration("expected KanjiraConfig")
        cfg = config.validate(sr)
        self._config: KanjiraConfig = cfg
        self._membrane: ModalBank = ModalBank.from_specs(
            sr, cfg.fundamental_hz, KANJIRA_MEMBRANE_SPECS
        )
        self._jingles: ModalBank = ModalBank.from_specs(
            sr, 2_000.0, KANJIRA_JINGLE_SPECS
        )
        self._excitation: StrikeExcitation = StrikeExcitation(sr, cfg.seed)
        self._jingle_rng: SplitMix64 = SplitMix64(cfg.seed ^ 0xA5A5_5A5A_1234_5678)
        self._jingle_burst_env: float = 0.0
        self._jingle_burst_decay: float = clamp_float(
            math.exp(-1.0 / (0.045 * sr)), 0.0, 0.9999
        )
        self._last_bend_cents: float = 0.0
        self._bend_dirty: bool = False

    def clone(self) -> Kanjira:
        """Return an independent deep copy of this ``Kanjira``."""
        copy = Kanjira.__new__(Kanjira)
        copy._config = self._config
        copy._membrane = self._membrane.clone()
        copy._jingles = self._jingles.clone()
        copy._excitation = self._excitation.clone()
        copy._jingle_rng = self._jingle_rng.clone()
        copy._jingle_burst_env = self._jingle_burst_env
        copy._jingle_burst_decay = self._jingle_burst_decay
        copy._last_bend_cents = self._last_bend_cents
        copy._bend_dirty = self._bend_dirty
        return copy

    def set_pitch_bend(self, pitch_bend: float) -> None:
        """Update finger-pressure pitch-bend on the lizard-skin membrane."""
        b = validate_unit("kanjira.pitch_bend", pitch_bend)
        self._config = replace(self._config, pitch_bend=b)
        self._bend_dirty = True

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._membrane.sample_rate_hz()

    def trigger(self, stroke: KanjiraStroke, velocity: float) -> None:
        """Trigger a Kanjira stroke atomically."""
        if not isinstance(stroke, KanjiraStroke):
            raise PercussionError.invalid_configuration("expected KanjiraStroke")
        vel = validate_unit("velocity", velocity)
        damp = 1.15 - 0.65 * self._config.damping
        bend_base = self._config.pitch_bend * 600.0

        if stroke is KanjiraStroke.THA:
            weights = [1.25, 0.70, 0.45, 0.25, 0.14]
            decay_scale, pulse_ms, noise_amp, noise_ms = 1.15, 3.8, 0.22, 7.5
            b_start, b_end, b_ms, j_burst = bend_base + 180.0, bend_base, 110.0, 0.85
        elif stroke is KanjiraStroke.GUMKI:
            weights = [1.30, 0.72, 0.48, 0.28, 0.15]
            decay_scale, pulse_ms, noise_amp, noise_ms = 1.25, 4.0, 0.20, 8.0
            b_start, b_end, b_ms, j_burst = (
                bend_base - 150.0,
                bend_base + 480.0,
                140.0,
                0.95,
            )
        elif stroke is KanjiraStroke.NAM:
            weights = [0.95, 0.90, 0.62, 0.35, 0.20]
            decay_scale, pulse_ms, noise_amp, noise_ms = 0.85, 1.6, 0.34, 5.0
            b_start, b_end, b_ms, j_burst = bend_base, bend_base, 30.0, 0.70
        else:
            weights = [0.45, 0.52, 0.40, 0.30, 0.22]
            decay_scale, pulse_ms, noise_amp, noise_ms = 0.22, 1.0, 0.55, 4.0
            b_start, b_end, b_ms, j_burst = bend_base + 80.0, bend_base, 25.0, 1.00

        next_mem = self._membrane.clone()
        next_mem.set_stroke_weights_in_place(
            weights, clamp_float(decay_scale * damp, 0.02, 8.0)
        )
        next_exc = self._excitation.clone()
        next_exc.trigger(vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms)

        self._membrane = next_mem
        self._excitation = next_exc
        burst_norm = math.sqrt(max(1.0 - self._jingle_burst_decay, 1.0e-5))
        self._jingle_burst_env = flush_denormal_unchecked(
            vel * j_burst * burst_norm * 1.4
        )
        self._bend_dirty = True

    def reset(self) -> None:
        """Reset membrane, jingles, and excitation state."""
        self._membrane.reset()
        self._jingles.reset()
        self._excitation.reset()
        self._jingle_burst_env = 0.0
        self._last_bend_cents = 0.0
        self._bend_dirty = False

    def max_pole_radius(self) -> float:
        """Maximum pole radius across membrane and metallic jingle modes (``< 1.0``)."""
        return max(
            self._membrane.max_pole_radius(), self._jingles.max_pole_radius()
        )

    def process_sample(self) -> float:
        """Advance by one sample."""
        drive, contour_cents = self._excitation.next_step()
        target_cents = flush_denormal_unchecked(
            clamp_float(
                contour_cents + self._config.pitch_bend * 220.0,
                -1200.0,
                1200.0,
            )
        )
        if self._bend_dirty or abs(target_cents - self._last_bend_cents) > 0.25:
            ratio = cents_to_ratio(target_cents)
            self._membrane.modulate_in_place(ratio, 1.0)
            self._last_bend_cents = target_cents
            self._bend_dirty = False
        mem_out = self._membrane.process_sample(drive)
        if self._jingle_burst_env > 0.0:
            jingle_imp = self._jingle_burst_env * self._jingle_rng.next_bipolar()
            self._jingle_burst_env = flush_denormal_unchecked(
                self._jingle_burst_env * self._jingle_burst_decay
            )
        else:
            jingle_imp = 0.0
        jingle_out = self._jingles.process_sample_coupled(jingle_imp, mem_out * 0.25)
        return safe_soft_clip(
            mem_out * 0.85 + jingle_out * self._config.jingle_mix * 0.45
        )

    def render_block(self, output: list[float]) -> None:
        """Fill ``output`` with samples (``len(output) <= MAX_BLOCK_SAMPLES``)."""
        count = validate_output_list(output)
        rendered = [self.process_sample() for _ in range(count)]
        output[:] = rendered

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Kanjira):
            return NotImplemented
        return (
            self._config == other._config
            and self._membrane == other._membrane
            and self._jingles == other._jingles
            and self._excitation == other._excitation
            and self._jingle_rng == other._jingle_rng
            and self._jingle_burst_env == other._jingle_burst_env
            and self._jingle_burst_decay == other._jingle_burst_decay
            and self._last_bend_cents == other._last_bend_cents
            and self._bend_dirty == other._bend_dirty
        )


# ============================================================================
# 5. Dholak
# ============================================================================


class DholakStroke(Enum):
    """Strokes for the North/folk **Dholak** double-headed barrel drum."""

    NA = "Na"
    TA = "Ta"
    TIN = "Tin"
    GE = "Ge"
    DHA = "Dha"
    DHIN = "Dhin"
    KE = "Ke"


@dataclass(frozen=True, slots=True)
class DholakConfig:
    """Configuration for ``Dholak``."""

    chaati_hz: float = 329.63
    dugga_hz: float = 110.0
    cavity_hz: float = 145.0
    cavity_coupling: float = 0.42
    bass_bend: float = 0.30
    damping: float = 0.24
    seed: int = 0x1D04_0050

    def validate(self, sample_rate_hz: float) -> DholakConfig:
        """Validate and canonicalize stored fields against ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        chaati_hz = validate_frequency_hz("dholak.chaati_hz", self.chaati_hz, sr)
        dugga_hz = validate_frequency_hz("dholak.dugga_hz", self.dugga_hz, sr)
        cavity_hz = validate_frequency_hz("dholak.cavity_hz", self.cavity_hz, sr)
        cavity_coupling = validate_coupling(
            "dholak.cavity_coupling", self.cavity_coupling
        )
        bass_bend = validate_unit("dholak.bass_bend", self.bass_bend)
        damping = validate_unit("dholak.damping", self.damping)
        seed = validate_u64("dholak.seed", self.seed)
        return DholakConfig(
            chaati_hz=chaati_hz,
            dugga_hz=dugga_hz,
            cavity_hz=cavity_hz,
            cavity_coupling=cavity_coupling,
            bass_bend=bass_bend,
            damping=damping,
            seed=seed,
        )


class Dholak:
    """Physical model of the folk **Dholak** (*chaati* + *dugga* bass)."""

    __slots__ = (
        "_config",
        "_chaati",
        "_dugga",
        "_cavity",
        "_chaati_exc",
        "_dugga_exc",
        "_last_dugga_bend_cents",
        "_bend_dirty",
    )

    def __init__(self, sample_rate_hz: float, config: DholakConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, DholakConfig):
            raise PercussionError.invalid_configuration("expected DholakConfig")
        cfg = config.validate(sr)
        self._config: DholakConfig = cfg
        self._chaati: ModalBank = ModalBank.from_specs(
            sr, cfg.chaati_hz, DHOLAK_TREBLE_SPECS
        )
        self._dugga: ModalBank = ModalBank.from_specs(
            sr, cfg.dugga_hz, DHOLAK_BASS_SPECS
        )
        self._cavity: HelmholtzCavity = HelmholtzCavity(
            sr, cfg.cavity_hz, 0.38, cfg.cavity_coupling, 0.60
        )
        self._chaati_exc: StrikeExcitation = StrikeExcitation(sr, cfg.seed)
        self._dugga_exc: StrikeExcitation = StrikeExcitation(
            sr, cfg.seed ^ 0x517C_C1B7_2722_0A95
        )
        self._last_dugga_bend_cents: float = 0.0
        self._bend_dirty: bool = False

    def clone(self) -> Dholak:
        """Return an independent deep copy of this ``Dholak``."""
        copy = Dholak.__new__(Dholak)
        copy._config = self._config
        copy._chaati = self._chaati.clone()
        copy._dugga = self._dugga.clone()
        copy._cavity = self._cavity.clone()
        copy._chaati_exc = self._chaati_exc.clone()
        copy._dugga_exc = self._dugga_exc.clone()
        copy._last_dugga_bend_cents = self._last_dugga_bend_cents
        copy._bend_dirty = self._bend_dirty
        return copy

    def set_bass_bend(self, bass_bend: float) -> None:
        """Update continuous *dugga* bass pitch-bend modulation (``[0.0, 1.0]``)."""
        b = validate_unit("dholak.bass_bend", bass_bend)
        self._config = replace(self._config, bass_bend=b)
        self._bend_dirty = True

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._chaati.sample_rate_hz()

    def trigger(self, stroke: DholakStroke, velocity: float) -> None:
        """Trigger a Dholak stroke atomically."""
        if not isinstance(stroke, DholakStroke):
            raise PercussionError.invalid_configuration("expected DholakStroke")
        vel = validate_unit("velocity", velocity)
        damp = 1.15 - 0.65 * self._config.damping
        bend_hi = self._config.bass_bend * 420.0

        next_chaati = self._chaati.clone()
        next_dugga = self._dugga.clone()
        next_cexc = self._chaati_exc.clone()
        next_dexc = self._dugga_exc.clone()

        if stroke in (DholakStroke.NA, DholakStroke.TA):
            next_chaati.set_stroke_weights_in_place(
                [0.30, 1.25, 0.95, 0.55, 0.30],
                clamp_float(0.85 * damp, 0.02, 8.0),
            )
            next_cexc.trigger(vel, 1.2, 0.48, 4.5, 0.0, 0.0, 20.0)
        elif stroke is DholakStroke.TIN:
            next_chaati.set_stroke_weights_in_place(
                [1.05, 1.00, 0.65, 0.35, 0.18],
                clamp_float(1.10 * damp, 0.02, 8.0),
            )
            next_cexc.trigger(vel, 1.6, 0.32, 5.5, 0.0, 0.0, 20.0)
        elif stroke is DholakStroke.GE:
            next_dugga.set_stroke_weights_in_place(
                [1.30, 0.60, 0.38, 0.18],
                clamp_float(1.15 * damp, 0.02, 8.0),
            )
            next_dexc.trigger(
                vel, 4.4, 0.22, 8.0, bend_hi + 160.0, bend_hi * 0.4, 110.0
            )
        elif stroke is DholakStroke.KE:
            next_dugga.set_stroke_weights_in_place(
                [0.32, 0.30, 0.45, 0.40],
                clamp_float(0.14 * damp, 0.02, 8.0),
            )
            next_dexc.trigger(vel, 1.5, 0.70, 4.8, 0.0, 0.0, 20.0)
        else:
            c_weights = (
                [1.00, 1.00, 0.65, 0.35, 0.18]
                if stroke is DholakStroke.DHIN
                else [0.35, 1.22, 0.92, 0.52, 0.28]
            )
            next_chaati.set_stroke_weights_in_place(
                c_weights, clamp_float(1.00 * damp, 0.02, 8.0)
            )
            next_cexc.trigger(vel, 1.4, 0.40, 5.0, 0.0, 0.0, 20.0)
            next_dugga.set_stroke_weights_in_place(
                [1.28, 0.58, 0.36, 0.18],
                clamp_float(1.12 * damp, 0.02, 8.0),
            )
            next_dexc.trigger(
                vel, 4.2, 0.22, 8.0, bend_hi + 140.0, bend_hi * 0.4, 105.0
            )

        self._chaati = next_chaati
        self._dugga = next_dugga
        self._chaati_exc = next_cexc
        self._dugga_exc = next_dexc
        self._bend_dirty = True

    def reset(self) -> None:
        """Reset all heads, cavity, and excitations to silence."""
        self._chaati.reset()
        self._dugga.reset()
        self._cavity.reset()
        self._chaati_exc.reset()
        self._dugga_exc.reset()
        self._last_dugga_bend_cents = 0.0
        self._bend_dirty = False

    def max_pole_radius(self) -> float:
        """Maximum pole radius across *chaati*, *dugga*, and cavity (``< 1.0``)."""
        return max(
            self._chaati.max_pole_radius(),
            self._dugga.max_pole_radius(),
            self._cavity.pole_radius(),
        )

    def process_sample(self) -> float:
        """Advance by one sample."""
        c_drive, _ = self._chaati_exc.next_step()
        d_drive, contour_cents = self._dugga_exc.next_step()
        target_cents = flush_denormal_unchecked(
            clamp_float(
                contour_cents + self._config.bass_bend * 120.0, -1200.0, 1200.0
            )
        )
        if (
            self._bend_dirty
            or abs(target_cents - self._last_dugga_bend_cents) > 0.25
        ):
            ratio = cents_to_ratio(target_cents)
            self._dugga.modulate_in_place(ratio, 1.0)
            self._cavity.modulate(math.sqrt(ratio), 1.0)
            self._last_dugga_bend_cents = target_cents
            self._bend_dirty = False
        fb = self._cavity.membrane_feedback()
        c_out = self._chaati.process_sample_coupled(c_drive, fb * 0.2)
        d_out = self._dugga.process_sample_coupled(d_drive, fb)
        cav_out = self._cavity.process_sample(d_out + c_out * 0.15)
        return safe_soft_clip(c_out * 0.85 + (d_out + cav_out) * 0.90)

    def render_block(self, output: list[float]) -> None:
        """Fill ``output`` with samples (``len(output) <= MAX_BLOCK_SAMPLES``)."""
        count = validate_output_list(output)
        rendered = [self.process_sample() for _ in range(count)]
        output[:] = rendered

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Dholak):
            return NotImplemented
        return (
            self._config == other._config
            and self._chaati == other._chaati
            and self._dugga == other._dugga
            and self._cavity == other._cavity
            and self._chaati_exc == other._chaati_exc
            and self._dugga_exc == other._dugga_exc
            and self._last_dugga_bend_cents == other._last_dugga_bend_cents
            and self._bend_dirty == other._bend_dirty
        )
