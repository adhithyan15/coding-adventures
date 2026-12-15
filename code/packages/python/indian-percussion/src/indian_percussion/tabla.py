"""Tabla physical model: *Dayan*, coupled *Bayan*, and compound strokes (`IND04`)."""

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
    validate_range_finite,
    validate_sample_rate,
    validate_u64,
    validate_unit,
)
from indian_percussion.modal import (
    HelmholtzCavity,
    ModalBank,
    ModeSpec,
    StrikeExcitation,
)

DAYAN_MODE_SPECS: tuple[ModeSpec, ...] = (
    ModeSpec(ratio=1.00, gain=1.00, decay_seconds=0.38),
    ModeSpec(ratio=2.00, gain=0.72, decay_seconds=0.28),
    ModeSpec(ratio=3.00, gain=0.32, decay_seconds=0.13),
    ModeSpec(ratio=4.00, gain=0.11, decay_seconds=0.055),
    ModeSpec(ratio=5.00, gain=0.04, decay_seconds=0.028),
    ModeSpec(ratio=1.59, gain=0.13, decay_seconds=0.032),
    ModeSpec(ratio=2.92, gain=0.06, decay_seconds=0.020),
)

BAYAN_MODE_SPECS: tuple[ModeSpec, ...] = (
    ModeSpec(ratio=1.00, gain=1.60, decay_seconds=0.52),
    ModeSpec(ratio=1.58, gain=0.28, decay_seconds=0.18),
    ModeSpec(ratio=2.00, gain=0.18, decay_seconds=0.12),
    ModeSpec(ratio=2.68, gain=0.06, decay_seconds=0.045),
    ModeSpec(ratio=3.45, gain=0.03, decay_seconds=0.022),
)


class DayanStroke(Enum):
    """Strokes for the *Dayan* (treble tabla drum)."""

    NA = "Na"
    TA = "Ta"
    TIN = "Tin"
    TUN = "Tun"
    TE = "Te"
    TI = "Ti"
    RE = "Re"


class BayanStroke(Enum):
    """Strokes for the *Bayan* (bass kettle tabla drum)."""

    GE = "Ge"
    GHE = "Ghe"
    KE = "Ke"
    KA = "Ka"
    KAT = "Kat"


class TablaStroke(Enum):
    """Combined *Tabla* strokes spanning single-hand and compound *bols*."""

    NA = "Na"
    TA = "Ta"
    TIN = "Tin"
    TUN = "Tun"
    TE = "Te"
    TI = "Ti"
    RE = "Re"
    GE = "Ge"
    GHE = "Ghe"
    KE = "Ke"
    KA = "Ka"
    KAT = "Kat"
    DHA = "Dha"
    DHIN = "Dhin"
    TIT = "Tit"
    TIRAKIT = "Tirakit"

    @staticmethod
    def dayan(stroke: DayanStroke) -> TablaStroke:
        """Convert a ``DayanStroke`` into the corresponding ``TablaStroke``."""
        if not isinstance(stroke, DayanStroke):
            raise PercussionError.invalid_configuration("expected DayanStroke")
        return TablaStroke(stroke.value)

    @staticmethod
    def bayan(stroke: BayanStroke) -> TablaStroke:
        """Convert a ``BayanStroke`` into the corresponding ``TablaStroke``."""
        if not isinstance(stroke, BayanStroke):
            raise PercussionError.invalid_configuration("expected BayanStroke")
        return TablaStroke(stroke.value)


@dataclass(frozen=True, slots=True)
class DayanConfig:
    """Configuration for the *Dayan* (right-hand loaded *syahi* treble tabla)."""

    fundamental_hz: float = 293.66
    syahi_harmonics: float = 0.85
    damping: float = 0.25
    seed: int = 0x1D04_0001

    def validate(self, sample_rate_hz: float) -> DayanConfig:
        """Validate and canonicalize stored fields against ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        fundamental_hz = validate_frequency_hz(
            "dayan.fundamental_hz", self.fundamental_hz, sr
        )
        syahi_harmonics = validate_unit(
            "dayan.syahi_harmonics", self.syahi_harmonics
        )
        damping = validate_unit("dayan.damping", self.damping)
        seed = validate_u64("dayan.seed", self.seed)
        return DayanConfig(
            fundamental_hz=fundamental_hz,
            syahi_harmonics=syahi_harmonics,
            damping=damping,
            seed=seed,
        )


@dataclass(frozen=True, slots=True)
class BayanConfig:
    """Configuration for the *Bayan* (left-hand kettle bass tabla)."""

    fundamental_hz: float = 82.41
    cavity_hz: float = 96.0
    cavity_coupling: float = 0.55
    heel_pressure: float = 0.25
    damping: float = 0.18
    seed: int = 0x1D04_0002

    def validate(self, sample_rate_hz: float) -> BayanConfig:
        """Validate and canonicalize stored fields against ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        fundamental_hz = validate_frequency_hz(
            "bayan.fundamental_hz", self.fundamental_hz, sr
        )
        cavity_hz = validate_frequency_hz("bayan.cavity_hz", self.cavity_hz, sr)
        cavity_coupling = validate_coupling(
            "bayan.cavity_coupling", self.cavity_coupling
        )
        heel_pressure = validate_unit("bayan.heel_pressure", self.heel_pressure)
        damping = validate_unit("bayan.damping", self.damping)
        seed = validate_u64("bayan.seed", self.seed)
        return BayanConfig(
            fundamental_hz=fundamental_hz,
            cavity_hz=cavity_hz,
            cavity_coupling=cavity_coupling,
            heel_pressure=heel_pressure,
            damping=damping,
            seed=seed,
        )


@dataclass(frozen=True, slots=True)
class TablaConfig:
    """Configuration for a paired *Tabla* (*Dayan* + *Bayan*)."""

    dayan: DayanConfig = DayanConfig()
    bayan: BayanConfig = BayanConfig()
    dayan_level: float = 0.72
    bayan_level: float = 1.25

    def validate(self, sample_rate_hz: float) -> TablaConfig:
        """Validate and canonicalize stored fields against ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(self.dayan, DayanConfig):
            raise PercussionError.invalid_configuration(
                "tabla.dayan must be DayanConfig"
            )
        if not isinstance(self.bayan, BayanConfig):
            raise PercussionError.invalid_configuration(
                "tabla.bayan must be BayanConfig"
            )
        dayan = self.dayan.validate(sr)
        bayan = self.bayan.validate(sr)
        dayan_level = validate_range_finite(
            "tabla.dayan_level", self.dayan_level, 0.0, 2.0
        )
        bayan_level = validate_range_finite(
            "tabla.bayan_level", self.bayan_level, 0.0, 2.0
        )
        return TablaConfig(
            dayan=dayan,
            bayan=bayan,
            dayan_level=dayan_level,
            bayan_level=bayan_level,
        )


class Dayan:
    """Synthesizes the *Dayan* (loaded *syahi* harmonic-series modal membrane)."""

    __slots__ = (
        "_config",
        "_bank",
        "_excitation",
        "_stroke_decay_scale",
        "_last_bend_cents",
        "_bend_dirty",
    )

    def __init__(self, sample_rate_hz: float, config: DayanConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, DayanConfig):
            raise PercussionError.invalid_configuration("expected DayanConfig")
        cfg = config.validate(sr)
        self._config: DayanConfig = cfg
        self._bank: ModalBank = ModalBank.from_specs(
            sr, cfg.fundamental_hz, DAYAN_MODE_SPECS
        )
        self._excitation: StrikeExcitation = StrikeExcitation(sr, cfg.seed)
        self._excitation.set_noise_cutoff_hz(2_200.0)
        self._stroke_decay_scale: float = 1.0
        self._last_bend_cents: float = 0.0
        self._bend_dirty: bool = False

    def clone(self) -> Dayan:
        """Return an independent deep copy of this ``Dayan``."""
        copy = Dayan.__new__(Dayan)
        copy._config = self._config
        copy._bank = self._bank.clone()
        copy._excitation = self._excitation.clone()
        copy._stroke_decay_scale = self._stroke_decay_scale
        copy._last_bend_cents = self._last_bend_cents
        copy._bend_dirty = self._bend_dirty
        return copy

    def trigger(self, stroke: DayanStroke, velocity: float) -> None:
        """Trigger a *Dayan* stroke atomically."""
        if not isinstance(stroke, DayanStroke):
            raise PercussionError.invalid_configuration("expected DayanStroke")
        vel = validate_unit("velocity", velocity)
        h = self._config.syahi_harmonics
        damp_factor = 1.15 - 0.70 * self._config.damping

        if stroke in (DayanStroke.NA, DayanStroke.TA):
            raw_weights = [
                0.48,
                1.05 * h + 0.15,
                0.50 * h,
                0.18 * h,
                0.07 * h,
                0.20,
                0.10,
            ]
            stroke_decay, pulse_ms, noise_amp, noise_ms = 0.85, 2.4, 0.16, 5.0
            b_start, b_end, b_ms = 35.0, 0.0, 18.0
        elif stroke is DayanStroke.TIN:
            raw_weights = [
                0.95,
                1.05 * h + 0.1,
                0.68 * h,
                0.35 * h,
                0.18 * h,
                0.25,
                0.14,
            ]
            stroke_decay, pulse_ms, noise_amp, noise_ms = 1.25, 3.0, 0.11, 7.0
            b_start, b_end, b_ms = 35.0, 0.0, 18.0
        elif stroke is DayanStroke.TUN:
            raw_weights = [
                1.30,
                0.45 * h,
                0.22 * h,
                0.10 * h,
                0.05 * h,
                0.12,
                0.06,
            ]
            stroke_decay, pulse_ms, noise_amp, noise_ms = 1.45, 3.2, 0.08, 6.0
            b_start, b_end, b_ms = 0.0, 0.0, 20.0
        elif stroke in (DayanStroke.TE, DayanStroke.TI):
            raw_weights = [0.32, 0.22, 0.14, 0.08, 0.04, 0.62, 0.48]
            stroke_decay, pulse_ms, noise_amp, noise_ms = 0.14, 1.1, 0.55, 3.5
            b_start, b_end, b_ms = 0.0, 0.0, 20.0
        else:
            raw_weights = [0.26, 0.28, 0.16, 0.09, 0.05, 0.50, 0.38]
            stroke_decay, pulse_ms, noise_amp, noise_ms = 0.18, 1.2, 0.48, 3.8
            b_start, b_end, b_ms = 0.0, 0.0, 20.0

        decay_scale = clamp_float(stroke_decay * damp_factor, 0.02, 8.0)
        next_bank = self._bank.clone()
        next_bank.set_stroke_weights_in_place(raw_weights, decay_scale)
        next_exc = self._excitation.clone()
        next_exc.trigger(vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms)
        self._bank = next_bank
        self._excitation = next_exc
        self._stroke_decay_scale = decay_scale
        self._bend_dirty = True

    def reset(self) -> None:
        """Reset modal and excitation state to silence."""
        self._bank.reset()
        self._excitation.reset()
        self._stroke_decay_scale = 1.0
        self._last_bend_cents = 0.0
        self._bend_dirty = False

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._bank.sample_rate_hz()

    def max_pole_radius(self) -> float:
        """Maximum active modal pole radius (``< 1.0``)."""
        return self._bank.max_pole_radius()

    def process_sample(self) -> float:
        """Advance by one sample."""
        drive, contour_cents = self._excitation.next_step()
        target_cents = flush_denormal_unchecked(
            clamp_float(contour_cents, -1200.0, 1200.0)
        )
        if self._bend_dirty or abs(target_cents - self._last_bend_cents) > 0.25:
            ratio = cents_to_ratio(target_cents)
            self._bank.modulate_in_place(ratio, self._stroke_decay_scale)
            self._last_bend_cents = target_cents
            self._bend_dirty = False
        out = self._bank.process_sample(drive)
        return safe_soft_clip(out * 0.72)

    def render_block(self, output: list[float]) -> None:
        """Fill ``output`` with samples (``len(output) <= MAX_BLOCK_SAMPLES``)."""
        count = validate_output_list(output)
        rendered = [self.process_sample() for _ in range(count)]
        output[:] = rendered

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Dayan):
            return NotImplemented
        return (
            self._config == other._config
            and self._bank == other._bank
            and self._excitation == other._excitation
            and self._stroke_decay_scale == other._stroke_decay_scale
            and self._last_bend_cents == other._last_bend_cents
            and self._bend_dirty == other._bend_dirty
        )


class Bayan:
    """Synthesizes the *Bayan* (bass kettle membrane + Helmholtz cavity + *meend*)."""

    __slots__ = (
        "_config",
        "_bank",
        "_cavity",
        "_excitation",
        "_stroke_decay_scale",
        "_last_bend_cents",
        "_bend_dirty",
    )

    def __init__(self, sample_rate_hz: float, config: BayanConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, BayanConfig):
            raise PercussionError.invalid_configuration("expected BayanConfig")
        cfg = config.validate(sr)
        self._config: BayanConfig = cfg
        self._bank: ModalBank = ModalBank.from_specs(
            sr, cfg.fundamental_hz, BAYAN_MODE_SPECS
        )
        self._cavity: HelmholtzCavity = HelmholtzCavity(
            sr, cfg.cavity_hz, 0.42, cfg.cavity_coupling, 0.65
        )
        self._excitation: StrikeExcitation = StrikeExcitation(sr, cfg.seed)
        self._excitation.set_noise_cutoff_hz(700.0)
        self._stroke_decay_scale: float = 1.0
        self._last_bend_cents: float = 0.0
        self._bend_dirty: bool = False

    def clone(self) -> Bayan:
        """Return an independent deep copy of this ``Bayan``."""
        copy = Bayan.__new__(Bayan)
        copy._config = self._config
        copy._bank = self._bank.clone()
        copy._cavity = self._cavity.clone()
        copy._excitation = self._excitation.clone()
        copy._stroke_decay_scale = self._stroke_decay_scale
        copy._last_bend_cents = self._last_bend_cents
        copy._bend_dirty = self._bend_dirty
        return copy

    def set_heel_pressure(self, heel_pressure: float) -> None:
        """Update continuous heel-pressure pitch-bend / *meend* modulation."""
        p = validate_unit("bayan.heel_pressure", heel_pressure)
        self._config = replace(self._config, heel_pressure=p)
        self._bend_dirty = True

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._bank.sample_rate_hz()

    def trigger(self, stroke: BayanStroke, velocity: float) -> None:
        """Trigger a *Bayan* stroke atomically."""
        if not isinstance(stroke, BayanStroke):
            raise PercussionError.invalid_configuration("expected BayanStroke")
        vel = validate_unit("velocity", velocity)
        damp_factor = 1.15 - 0.65 * self._config.damping

        if stroke is BayanStroke.GE:
            weights = [1.20, 0.52, 0.45, 0.20, 0.10]
            stroke_decay, pulse_ms, noise_amp, noise_ms = 1.15, 8.0, 0.08, 7.0
            b_start, b_end, b_ms = -110.0, 170.0, 140.0
        elif stroke is BayanStroke.GHE:
            weights = [1.35, 0.62, 0.52, 0.25, 0.14]
            stroke_decay, pulse_ms, noise_amp, noise_ms = 1.28, 8.8, 0.10, 8.0
            b_start, b_end, b_ms = -110.0, 170.0, 140.0
        elif stroke in (BayanStroke.KE, BayanStroke.KA):
            weights = [0.24, 0.18, 0.16, 0.42, 0.35]
            stroke_decay, pulse_ms, noise_amp, noise_ms = 0.12, 1.6, 0.65, 5.0
            b_start, b_end, b_ms = 0.0, 0.0, 15.0
        else:
            weights = [0.30, 0.36, 0.28, 0.55, 0.42]
            stroke_decay, pulse_ms, noise_amp, noise_ms = 0.20, 1.4, 0.58, 4.5
            b_start, b_end, b_ms = 60.0, 0.0, 25.0

        decay_scale = clamp_float(stroke_decay * damp_factor, 0.02, 8.0)
        next_bank = self._bank.clone()
        next_bank.set_stroke_weights_in_place(weights, decay_scale)
        next_exc = self._excitation.clone()
        next_exc.trigger(vel, pulse_ms, noise_amp, noise_ms, b_start, b_end, b_ms)
        self._bank = next_bank
        self._excitation = next_exc
        self._stroke_decay_scale = decay_scale
        self._bend_dirty = True

    def reset(self) -> None:
        """Reset membrane, Helmholtz cavity, and excitation state to silence."""
        self._bank.reset()
        self._cavity.reset()
        self._excitation.reset()
        self._stroke_decay_scale = 1.0
        self._last_bend_cents = 0.0
        self._bend_dirty = False

    def max_pole_radius(self) -> float:
        """Maximum active pole radius across membrane and cavity (``< 1.0``)."""
        return max(self._bank.max_pole_radius(), self._cavity.pole_radius())

    def process_sample(self) -> float:
        """Advance by one sample."""
        drive, contour_cents = self._excitation.next_step()
        heel_cents = self._config.heel_pressure * 260.0
        target_cents = flush_denormal_unchecked(
            clamp_float(contour_cents + heel_cents, -1200.0, 1200.0)
        )
        if self._bend_dirty or abs(target_cents - self._last_bend_cents) > 0.25:
            ratio = cents_to_ratio(target_cents)
            self._bank.modulate_in_place(ratio, self._stroke_decay_scale)
            self._cavity.modulate(math.sqrt(ratio), 1.0)
            self._last_bend_cents = target_cents
            self._bend_dirty = False
        mem = self._bank.process_sample_coupled(drive, self._cavity.membrane_feedback())
        cav = self._cavity.process_sample(mem)
        return safe_soft_clip((mem + cav) * 0.92)

    def render_block(self, output: list[float]) -> None:
        """Fill ``output`` with samples (``len(output) <= MAX_BLOCK_SAMPLES``)."""
        count = validate_output_list(output)
        rendered = [self.process_sample() for _ in range(count)]
        output[:] = rendered

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Bayan):
            return NotImplemented
        return (
            self._config == other._config
            and self._bank == other._bank
            and self._cavity == other._cavity
            and self._excitation == other._excitation
            and self._stroke_decay_scale == other._stroke_decay_scale
            and self._last_bend_cents == other._last_bend_cents
            and self._bend_dirty == other._bend_dirty
        )


@dataclass(slots=True)
class _MicroTap:
    remaining_samples: int = 0
    stroke: TablaStroke = TablaStroke.RE
    velocity: float = 0.0
    active: bool = False

    def clone(self) -> _MicroTap:
        return _MicroTap(
            remaining_samples=self.remaining_samples,
            stroke=self.stroke,
            velocity=self.velocity,
            active=self.active,
        )


_DAYAN_STR_MAP: dict[TablaStroke, DayanStroke] = {
    TablaStroke.NA: DayanStroke.NA,
    TablaStroke.TA: DayanStroke.TA,
    TablaStroke.TIN: DayanStroke.TIN,
    TablaStroke.TUN: DayanStroke.TUN,
    TablaStroke.TE: DayanStroke.TE,
    TablaStroke.TI: DayanStroke.TI,
    TablaStroke.RE: DayanStroke.RE,
}

_BAYAN_STR_MAP: dict[TablaStroke, BayanStroke] = {
    TablaStroke.GE: BayanStroke.GE,
    TablaStroke.GHE: BayanStroke.GHE,
    TablaStroke.KE: BayanStroke.KE,
    TablaStroke.KA: BayanStroke.KA,
    TablaStroke.KAT: BayanStroke.KAT,
}


class Tabla:
    """Complete *Tabla* pair combining *Dayan* and *Bayan* with compound strokes."""

    __slots__ = (
        "_sample_rate_hz",
        "_dayan",
        "_bayan",
        "_dayan_level",
        "_bayan_level",
        "_micro_taps",
    )

    def __init__(self, sample_rate_hz: float, config: TablaConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, TablaConfig):
            raise PercussionError.invalid_configuration("expected TablaConfig")
        cfg = config.validate(sr)
        self._sample_rate_hz: float = sr
        self._dayan: Dayan = Dayan(sr, cfg.dayan)
        self._bayan: Bayan = Bayan(sr, cfg.bayan)
        self._dayan_level: float = cfg.dayan_level
        self._bayan_level: float = cfg.bayan_level
        self._micro_taps: list[_MicroTap] = [_MicroTap() for _ in range(4)]

    def clone(self) -> Tabla:
        """Return an independent deep copy of this ``Tabla``."""
        copy = Tabla.__new__(Tabla)
        copy._sample_rate_hz = self._sample_rate_hz
        copy._dayan = self._dayan.clone()
        copy._bayan = self._bayan.clone()
        copy._dayan_level = self._dayan_level
        copy._bayan_level = self._bayan_level
        copy._micro_taps = [t.clone() for t in self._micro_taps]
        return copy

    def set_heel_pressure(self, heel_pressure: float) -> None:
        """Adjust *Bayan* heel pressure (``[0.0, 1.0]``)."""
        self._bayan.set_heel_pressure(heel_pressure)

    def trigger(
        self, stroke: TablaStroke | DayanStroke | BayanStroke, velocity: float
    ) -> None:
        """Trigger a *Tabla* stroke atomically (including compound *bols*)."""
        if isinstance(stroke, DayanStroke):
            resolved = TablaStroke.dayan(stroke)
        elif isinstance(stroke, BayanStroke):
            resolved = TablaStroke.bayan(stroke)
        elif isinstance(stroke, TablaStroke):
            resolved = stroke
        else:
            raise PercussionError.invalid_configuration("expected TablaStroke")

        vel = validate_unit("velocity", velocity)
        next_dayan = self._dayan.clone()
        next_bayan = self._bayan.clone()
        next_taps = [_MicroTap() for _ in range(4)]

        if resolved in _DAYAN_STR_MAP:
            next_dayan.trigger(_DAYAN_STR_MAP[resolved], vel)
        elif resolved in _BAYAN_STR_MAP:
            next_bayan.trigger(_BAYAN_STR_MAP[resolved], vel)
        elif resolved is TablaStroke.DHA:
            next_dayan.trigger(DayanStroke.NA, vel)
            next_bayan.trigger(BayanStroke.GE, vel)
        elif resolved is TablaStroke.DHIN:
            next_dayan.trigger(DayanStroke.TIN, vel)
            next_bayan.trigger(BayanStroke.GE, vel)
        elif resolved is TablaStroke.TIT:
            next_dayan.trigger(DayanStroke.TE, vel)
            delay = max(round(0.045 * self._sample_rate_hz), 1)
            next_taps[0] = _MicroTap(
                remaining_samples=delay,
                stroke=TablaStroke.RE,
                velocity=vel * 0.82,
                active=True,
            )
        elif resolved is TablaStroke.TIRAKIT:
            next_dayan.trigger(DayanStroke.TI, vel)
            step = max(round(0.032 * self._sample_rate_hz), 1)
            next_taps[0] = _MicroTap(
                remaining_samples=step,
                stroke=TablaStroke.RE,
                velocity=vel * 0.80,
                active=True,
            )
            next_taps[1] = _MicroTap(
                remaining_samples=step * 2,
                stroke=TablaStroke.KE,
                velocity=vel * 0.85,
                active=True,
            )
            next_taps[2] = _MicroTap(
                remaining_samples=step * 3,
                stroke=TablaStroke.TA,
                velocity=vel * 0.90,
                active=True,
            )

        self._dayan = next_dayan
        self._bayan = next_bayan
        self._micro_taps = next_taps

    def reset(self) -> None:
        """Reset both heads and pending micro-taps to silence."""
        self._dayan.reset()
        self._bayan.reset()
        self._micro_taps = [_MicroTap() for _ in range(4)]

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def max_pole_radius(self) -> float:
        """Maximum pole radius across *Dayan* and *Bayan* (``< 1.0``)."""
        return max(self._dayan.max_pole_radius(), self._bayan.max_pole_radius())

    def process_sample(self) -> float:
        """Advance by one sample."""
        for tap in self._micro_taps:
            if tap.active:
                if tap.remaining_samples <= 1:
                    tap.active = False
                    if tap.stroke in _DAYAN_STR_MAP:
                        self._dayan.trigger(_DAYAN_STR_MAP[tap.stroke], tap.velocity)
                    elif tap.stroke in _BAYAN_STR_MAP:
                        self._bayan.trigger(_BAYAN_STR_MAP[tap.stroke], tap.velocity)
                else:
                    tap.remaining_samples -= 1
        d = self._dayan.process_sample()
        b = self._bayan.process_sample()
        return safe_soft_clip(d * self._dayan_level + b * self._bayan_level)

    def render_block(self, output: list[float]) -> None:
        """Fill ``output`` with samples (``len(output) <= MAX_BLOCK_SAMPLES``)."""
        count = validate_output_list(output)
        rendered = [self.process_sample() for _ in range(count)]
        output[:] = rendered

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Tabla):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._dayan == other._dayan
            and self._bayan == other._bayan
            and self._dayan_level == other._dayan_level
            and self._bayan_level == other._bayan_level
            and self._micro_taps == other._micro_taps
        )
