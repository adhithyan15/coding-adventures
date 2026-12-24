"""Mid-Side Stereo Imager and Sidechain Auto-Duck (``AUD05``).

- ``MidSideImager``: Exact ``M = (L + R) * 0.5``, ``S = (L - R) * 0.5``,
  bounded ``width in [0.0, 2.0]``, optional LR4 mono-bass crossover below
  ``mono_below_hz`` (with matched all-pass phase compensation on ``M``), and
  bit-clean identity reconstruction when ``width == 1.0`` and
  ``mono_below_hz is None``.
- ``AutoDuck``: Sidechain envelope follower (``threshold_db``,
  ``duck_db in [0.0, 48.0]``, ``attack_ms``, ``release_ms``, ``hold_ms``)
  ducking a multi-channel target bed smoothly from an external control signal.
"""

from __future__ import annotations

from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass

from audio_mastering_fx.error import (
    MAX_WORK_BUDGET,
    SUBNORMAL_THRESHOLD,
    BiquadCoeffs,
    BiquadState,
    MasteringError,
    WorkBudget,
    begin_block_budget,
    canonicalize_sample,
    db_to_linear,
    flush_denormal_unchecked,
    linear_to_db_floored,
    ms_to_samples,
    time_constant_coeff,
    validate_channels,
    validate_finite,
    validate_mutable_block_samples,
    validate_mutable_block_shape,
    validate_positive_nonzero,
    validate_range,
    validate_readonly_block_samples,
    validate_readonly_block_shape,
    validate_sample,
    validate_sample_rate,
    write_back_block_inplace,
)
from audio_mastering_fx.multiband import (
    MAX_ATTACK_MS,
    MAX_CROSSOVER_NYQUIST_RATIO,
    MAX_RELEASE_MS,
    MAX_THRESHOLD_DB,
    MIN_CROSSOVER_HZ,
    MIN_THRESHOLD_DB,
    design_butterworth_trio,
)

MIN_MS_WIDTH: float = 0.0
MAX_MS_WIDTH: float = 2.0
MIN_DUCK_DB: float = 0.0
MAX_DUCK_DB: float = 48.0
MAX_HOLD_MS: float = 10_000.0


def encode_mid_side(left: float, right: float) -> tuple[float, float]:
    """Exact Mid-Side encode: ``M = (L + R) * 0.5``, ``S = (L - R) * 0.5``."""
    l_val = validate_sample(left)
    r_val = validate_sample(right)
    m = canonicalize_sample((l_val + r_val) * 0.5)
    s = canonicalize_sample((l_val - r_val) * 0.5)
    return m, s


def decode_mid_side(mid: float, side: float) -> tuple[float, float]:
    """Exact Mid-Side decode: ``L = M + S``, ``R = M - S``."""
    m = validate_sample(mid)
    s = validate_sample(side)
    l_val = canonicalize_sample(m + s)
    r_val = canonicalize_sample(m - s)
    return l_val, r_val


@dataclass(frozen=True, slots=True)
class MidSideImagerConfig:
    """Configuration for ``MidSideImager``."""

    width: float = 1.0
    mono_below_hz: float | None = None


def _validate_ms_config(
    sr: float, config: object
) -> tuple[MidSideImagerConfig, tuple[BiquadCoeffs, BiquadCoeffs] | None]:
    if not isinstance(config, MidSideImagerConfig):
        raise MasteringError.out_of_range(
            "config", "must be a MidSideImagerConfig"
        )
    width = validate_range("width", config.width, MIN_MS_WIDTH, MAX_MS_WIDTH)
    if config.mono_below_hz is None:
        return MidSideImagerConfig(width=width, mono_below_hz=None), None
    max_hz = MAX_CROSSOVER_NYQUIST_RATIO * sr
    f = validate_range(
        "mono_below_hz", config.mono_below_hz, MIN_CROSSOVER_HZ, max_hz
    )
    _lp, hp, ap = design_butterworth_trio(sr, f)
    return MidSideImagerConfig(width=width, mono_below_hz=f), (hp, ap)


class MidSideImager:
    """Stereo Mid-Side Imager with optional LR4 mono-bass crossover."""

    __slots__ = (
        "_sample_rate_hz",
        "_config",
        "_mono_xover",
        "_side_hp_state",
        "_mid_ap_state",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        config: MidSideImagerConfig | None = None,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        cfg_in = MidSideImagerConfig() if config is None else config
        clean, xover = _validate_ms_config(sr, cfg_in)
        self._sample_rate_hz: float = sr
        self._config: MidSideImagerConfig = clean
        self._mono_xover: tuple[BiquadCoeffs, BiquadCoeffs] | None = xover
        self._side_hp_state: tuple[BiquadState, BiquadState] = (
            BiquadState(),
            BiquadState(),
        )
        self._mid_ap_state: BiquadState = BiquadState()

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def config(self) -> MidSideImagerConfig:
        """Current validated configuration."""
        return self._config

    def clone(self) -> MidSideImager:
        """Return an independent deep copy of this imager."""
        copy = MidSideImager(self._sample_rate_hz, self._config)
        copy._side_hp_state = (
            self._side_hp_state[0].clone(),
            self._side_hp_state[1].clone(),
        )
        copy._mid_ap_state = self._mid_ap_state.clone()
        return copy

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, MidSideImager):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._config == other._config
            and self._mono_xover == other._mono_xover
            and self._side_hp_state == other._side_hp_state
            and self._mid_ap_state == other._mid_ap_state
        )

    def set_config(self, config: MidSideImagerConfig) -> None:
        """Atomically update configuration (leaving filter state untouched on err)."""
        clean, xover = _validate_ms_config(self._sample_rate_hz, config)
        if clean.mono_below_hz != self._config.mono_below_hz:
            self._side_hp_state = (BiquadState(), BiquadState())
            self._mid_ap_state = BiquadState()
        self._config = clean
        self._mono_xover = xover

    def reset(self) -> None:
        """Reset internal mono-bass filter memory."""
        self._side_hp_state[0].reset()
        self._side_hp_state[1].reset()
        self._mid_ap_state.reset()

    def process_block(
        self, channels: Sequence[MutableSequence[float]]
    ) -> None:
        """Process a stereo ``[L, R]`` block in-place."""
        budget = WorkBudget.default_max()
        self.process_block_with_budget(channels, budget)

    def process_block_with_budget(
        self,
        channels: Sequence[MutableSequence[float]],
        budget: WorkBudget,
    ) -> None:
        """Process a stereo ``[L, R]`` block in-place against ``WorkBudget``."""
        if not isinstance(budget, WorkBudget):
            raise MasteringError.out_of_range("budget", "must be a WorkBudget")
        frames = validate_mutable_block_shape(2, channels)
        upfront = 2 * frames
        total_est = upfront + frames
        if total_est > budget.remaining() or total_est > MAX_WORK_BUDGET:
            budget.fail_exhausted(total_est)
        begin_block_budget(2, frames, frames)
        budget.charge(upfront)
        validate_mutable_block_samples(channels)

        if self._config.width == 1.0 and self._mono_xover is None:
            budget.charge(frames)
            staged_out = [
                [canonicalize_sample(float(s)) for s in ch] for ch in channels
            ]
            write_back_block_inplace(channels, staged_out)
            return

        trial = self.clone()
        staged_l = [flush_denormal_unchecked(float(s)) for s in channels[0]]
        staged_r = [flush_denormal_unchecked(float(s)) for s in channels[1]]
        width = trial._config.width

        for f in range(frames):
            budget.charge(1)
            l_val = staged_l[f]
            r_val = staged_r[f]
            m_raw = (l_val + r_val) * 0.5
            s_raw = (l_val - r_val) * 0.5
            if trial._mono_xover is not None:
                hp, ap = trial._mono_xover
                m = trial._mid_ap_state.process(ap, m_raw)
                s1 = trial._side_hp_state[0].process(hp, s_raw)
                s_filtered = trial._side_hp_state[1].process(hp, s1)
            else:
                m = m_raw
                s_filtered = s_raw
            s_scaled = s_filtered * width
            staged_l[f] = canonicalize_sample(m + s_scaled)
            staged_r[f] = canonicalize_sample(m - s_scaled)

        write_back_block_inplace(channels, (staged_l, staged_r))
        self._side_hp_state = trial._side_hp_state
        self._mid_ap_state = trial._mid_ap_state


@dataclass(frozen=True, slots=True)
class AutoDuckConfig:
    """Configuration for ``AutoDuck``."""

    threshold_db: float = -24.0
    duck_db: float = 12.0
    attack_ms: float = 5.0
    release_ms: float = 150.0
    hold_ms: float = 20.0


@dataclass(frozen=True, slots=True)
class AutoDuckTelemetry:
    """Telemetry returned by ``AutoDuck.process_block``."""

    max_attenuation_db: float
    sidechain_peak: float

    def __post_init__(self) -> None:
        object.__setattr__(
            self,
            "max_attenuation_db",
            validate_finite("max_attenuation_db", self.max_attenuation_db),
        )
        object.__setattr__(
            self,
            "sidechain_peak",
            validate_finite("sidechain_peak", self.sidechain_peak),
        )


def _validate_duck_config(
    sr: float, config: object
) -> tuple[AutoDuckConfig, float, float, int]:
    if not isinstance(config, AutoDuckConfig):
        raise MasteringError.out_of_range("config", "must be an AutoDuckConfig")
    threshold_db = validate_range(
        "threshold_db", config.threshold_db, MIN_THRESHOLD_DB, MAX_THRESHOLD_DB
    )
    duck_db = validate_range("duck_db", config.duck_db, MIN_DUCK_DB, MAX_DUCK_DB)
    attack_ms = validate_positive_nonzero(
        "attack_ms", config.attack_ms, SUBNORMAL_THRESHOLD, MAX_ATTACK_MS
    )
    release_ms = validate_positive_nonzero(
        "release_ms", config.release_ms, SUBNORMAL_THRESHOLD, MAX_RELEASE_MS
    )
    hold_ms = validate_range("hold_ms", config.hold_ms, 0.0, MAX_HOLD_MS)
    hold_frames = ms_to_samples("hold_ms", hold_ms, MAX_HOLD_MS, sr)
    clean_cfg = AutoDuckConfig(
        threshold_db=threshold_db,
        duck_db=duck_db,
        attack_ms=attack_ms,
        release_ms=release_ms,
        hold_ms=hold_ms,
    )
    return (
        clean_cfg,
        time_constant_coeff(attack_ms, sr),
        time_constant_coeff(release_ms, sr),
        hold_frames,
    )


class AutoDuck:
    """Sidechain-triggered Auto-Duck envelope follower (``AUD05``)."""

    __slots__ = (
        "_sample_rate_hz",
        "_channels",
        "_config",
        "_attack_coeff",
        "_release_coeff",
        "_hold_frames",
        "_hold_remaining",
        "_envelope_db",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        config: AutoDuckConfig | None = None,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        cfg_in = AutoDuckConfig() if config is None else config
        clean_cfg, atk, rel, hold_frames = _validate_duck_config(sr, cfg_in)
        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._config: AutoDuckConfig = clean_cfg
        self._attack_coeff: float = atk
        self._release_coeff: float = rel
        self._hold_frames: int = hold_frames
        self._hold_remaining: int = 0
        self._envelope_db: float = 0.0

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured target bed channel count."""
        return self._channels

    def config(self) -> AutoDuckConfig:
        """Current validated configuration."""
        return self._config

    def hold_frames(self) -> int:
        """Hold duration converted to discrete frames."""
        return self._hold_frames

    def clone(self) -> AutoDuck:
        """Return an independent deep copy of this processor."""
        copy = AutoDuck(self._sample_rate_hz, self._channels, self._config)
        copy._hold_remaining = self._hold_remaining
        copy._envelope_db = self._envelope_db
        return copy

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, AutoDuck):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._config == other._config
            and self._hold_frames == other._hold_frames
            and self._hold_remaining == other._hold_remaining
            and self._envelope_db == other._envelope_db
        )

    def set_config(self, config: AutoDuckConfig) -> None:
        """Atomically update configuration."""
        clean_cfg, atk, rel, hold_frames = _validate_duck_config(
            self._sample_rate_hz, config
        )
        self._config = clean_cfg
        self._attack_coeff = atk
        self._release_coeff = rel
        self._hold_frames = hold_frames
        self._hold_remaining = min(self._hold_remaining, hold_frames)

    def reset(self) -> None:
        """Reset hold timer and attenuation envelope to idle ``0.0 dB``."""
        self._hold_remaining = 0
        self._envelope_db = 0.0

    def process_block(
        self,
        target: Sequence[MutableSequence[float]],
        sidechain: Sequence[Sequence[float]],
    ) -> AutoDuckTelemetry:
        """Process ``target`` bed in-place driven by external ``sidechain``."""
        budget = WorkBudget.default_max()
        return self.process_block_with_budget(target, sidechain, budget)

    def process_block_with_budget(
        self,
        target: Sequence[MutableSequence[float]],
        sidechain: Sequence[Sequence[float]],
        budget: WorkBudget,
    ) -> AutoDuckTelemetry:
        """Process ``target`` bed in-place against a shared ``WorkBudget``."""
        if not isinstance(budget, WorkBudget):
            raise MasteringError.out_of_range("budget", "must be a WorkBudget")
        frames = validate_mutable_block_shape(self._channels, target)
        sc_ch, _ = validate_readonly_block_shape(None, frames, sidechain)

        total_ch = self._channels + sc_ch
        upfront = self._channels * frames
        inner_est = total_ch * frames
        total_est = upfront + inner_est
        if total_est > budget.remaining() or total_est > MAX_WORK_BUDGET:
            budget.fail_exhausted(total_est)
        begin_block_budget(self._channels, frames, inner_est)
        budget.charge(upfront)
        validate_mutable_block_samples(target)
        validate_readonly_block_samples(sidechain)

        trial = self.clone()
        staged_out = [
            [flush_denormal_unchecked(float(s)) for s in ch] for ch in target
        ]
        max_attenuation_db = 0.0
        sidechain_peak = 0.0

        for f in range(frames):
            budget.charge(total_ch)
            sc_frame_peak = 0.0
            for sc in sidechain:
                a = abs(flush_denormal_unchecked(float(sc[f])))
                if a > sc_frame_peak:
                    sc_frame_peak = a
            if sc_frame_peak > sidechain_peak:
                sidechain_peak = sc_frame_peak

            sc_db = linear_to_db_floored(sc_frame_peak)
            if sc_db > trial._config.threshold_db:
                trial._hold_remaining = trial._hold_frames
                target_atten_db = -trial._config.duck_db
            elif trial._hold_remaining > 0:
                trial._hold_remaining -= 1
                target_atten_db = -trial._config.duck_db
            else:
                target_atten_db = 0.0

            coeff = (
                trial._attack_coeff
                if target_atten_db < trial._envelope_db
                else trial._release_coeff
            )
            trial._envelope_db = flush_denormal_unchecked(
                coeff * trial._envelope_db + (1.0 - coeff) * target_atten_db
            )
            if trial._envelope_db < max_attenuation_db:
                max_attenuation_db = trial._envelope_db

            lin_gain = db_to_linear(trial._envelope_db)
            for ch_buf in staged_out:
                ch_buf[f] = canonicalize_sample(ch_buf[f] * lin_gain)

        write_back_block_inplace(target, staged_out)
        self._hold_remaining = trial._hold_remaining
        self._envelope_db = trial._envelope_db

        return AutoDuckTelemetry(
            max_attenuation_db=flush_denormal_unchecked(max_attenuation_db),
            sidechain_peak=flush_denormal_unchecked(sidechain_peak),
        )
