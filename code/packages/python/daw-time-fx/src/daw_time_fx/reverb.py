"""8-Channel Unitary Hadamard / Householder FDN Reverb (``FdnReverb``, ``FdnMatrix``).

Mirrors ``daw-time-fx/src/reverb.rs`` (DAW06): 8 mutually prime delay lengths
scaled by sample rate and room size, per-line RT60 decay gains (``g_i < 1.0``),
1-pole high-frequency damping, unitary 8x8 feedback mixing (``Hadamard`` or
``Householder``), optional pre-delay, FTZ denormal flushing, and proved Lyapunov
passive energy decay.
"""

from __future__ import annotations

import enum
import math
from collections.abc import Sequence
from dataclasses import dataclass

from daw_time_fx.error import (
    _F64_MAX,
    FDN_CHANNELS,
    MAX_PRE_DELAY_MS,
    MAX_ROOM_SIZE,
    MAX_RT60_SECONDS,
    MIN_ROOM_SIZE,
    MIN_RT60_SECONDS,
    SUBNORMAL_THRESHOLD,
    RingDelayLine,
    TimeFxError,
    convex_mix,
    finalize_energy_sq,
    flush_denormal,
    lowpass_pole,
    seconds_to_samples_checked,
    validate_block_mutable,
    validate_channels,
    validate_nyquist_freq,
    validate_positive_bounded,
    validate_range,
    validate_sample_rate,
)

_REF_PRIMES_48K: tuple[int, ...] = (1103, 1327, 1559, 1801, 2089, 2411, 2777, 3187)
_INV_SQRT_8: float = math.sqrt(0.5) * 0.5


class FdnMatrix(enum.Enum):
    """Unitary 8x8 feedback scattering matrix topology."""

    HADAMARD = "hadamard"
    HOUSEHOLDER = "householder"
    Hadamard = "hadamard"
    Householder = "householder"


@dataclass(frozen=True)
class FdnReverbConfig:
    """Configuration for ``FdnReverb``."""

    matrix: FdnMatrix = FdnMatrix.HADAMARD
    rt60_seconds: float = 1.8
    room_size: float = 1.0
    damping_hz: float | None = None
    pre_delay_ms: float = 12.0
    mix: float = 0.25


class FdnReverb:
    """8-Channel Unitary Feedback Delay Network Reverb (DAW06)."""

    __slots__ = (
        "_sample_rate_hz",
        "_channels",
        "_config",
        "_delay_lengths",
        "_line_gains",
        "_damping_alpha",
        "_pre_delay_samples",
        "_pre_delay_lines",
        "_tank_lines",
        "_lp_state",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        config: FdnReverbConfig | None = None,
    ) -> None:
        cfg = FdnReverbConfig() if config is None else config
        if not isinstance(cfg, FdnReverbConfig):
            raise TimeFxError.shape_mismatch("config must be an FdnReverbConfig")
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        damping_hz, pre_delay_cap, clean_cfg = _validate_reverb_config(sr, cfg)

        delay_lengths = _compute_prime_delay_lengths(sr, clean_cfg.room_size)
        line_gains: list[float] = [0.0] * FDN_CHANNELS
        tank_lines: list[RingDelayLine] = []
        for i in range(FDN_CHANNELS):
            d = delay_lengths[i]
            exp_arg = -3.0 * float(d) / (sr * clean_cfg.rt60_seconds)
            g_raw = min(10.0 ** exp_arg, 0.999_999)
            line_gains[i] = 0.0 if g_raw < SUBNORMAL_THRESHOLD else g_raw
            tank_lines.append(RingDelayLine(d))

        pre_delay_lines = [RingDelayLine(pre_delay_cap) for _ in range(ch)]
        damping_alpha = lowpass_pole(damping_hz, sr)
        pre_delay_samples = flush_denormal(clean_cfg.pre_delay_ms * 0.001 * sr)

        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._config: FdnReverbConfig = clean_cfg
        self._delay_lengths: tuple[int, ...] = tuple(delay_lengths)
        self._line_gains: tuple[float, ...] = tuple(line_gains)
        self._damping_alpha: float = damping_alpha
        self._pre_delay_samples: float = pre_delay_samples
        self._pre_delay_lines: list[RingDelayLine] = pre_delay_lines
        self._tank_lines: list[RingDelayLine] = tank_lines
        self._lp_state: list[float] = [0.0] * FDN_CHANNELS

    def clone(self) -> FdnReverb:
        """Return a deep independent copy of this processor."""
        copy_obj = FdnReverb.__new__(FdnReverb)
        copy_obj._sample_rate_hz = self._sample_rate_hz
        copy_obj._channels = self._channels
        copy_obj._config = self._config
        copy_obj._delay_lengths = self._delay_lengths
        copy_obj._line_gains = self._line_gains
        copy_obj._damping_alpha = self._damping_alpha
        copy_obj._pre_delay_samples = self._pre_delay_samples
        copy_obj._pre_delay_lines = [line.clone() for line in self._pre_delay_lines]
        copy_obj._tank_lines = [line.clone() for line in self._tank_lines]
        copy_obj._lp_state = self._lp_state.copy()
        return copy_obj

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, FdnReverb):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._config == other._config
            and self._delay_lengths == other._delay_lengths
            and self._line_gains == other._line_gains
            and self._damping_alpha == other._damping_alpha
            and self._pre_delay_samples == other._pre_delay_samples
            and self._pre_delay_lines == other._pre_delay_lines
            and self._tank_lines == other._tank_lines
            and self._lp_state == other._lp_state
        )

    def reset(self) -> None:
        """Reset pre-delay lines, all 8 FDN tank lines, and damping states to zero."""
        for line in self._pre_delay_lines:
            line.reset()
        for line in self._tank_lines:
            line.reset()
        self._lp_state = [0.0] * FDN_CHANNELS

    def sample_rate_hz(self) -> float:
        return self._sample_rate_hz

    def channels(self) -> int:
        return self._channels

    def config(self) -> FdnReverbConfig:
        return self._config

    def delay_lengths(self) -> tuple[int, ...]:
        """Return the 8 mutually prime delay lengths in samples."""
        return self._delay_lengths

    def line_gains(self) -> tuple[float, ...]:
        """Return the 8 per-line RT60 decay gains."""
        return self._line_gains

    def tank_energy(self) -> float:
        """Compute the exact tank + damping Lyapunov energy ``V[n]``."""
        a = self._damping_alpha
        lp_weight = a / (1.0 - a) if a < 1.0 else 0.0
        total = 0.0
        for i in range(FDN_CHANNELS):
            total += self._tank_lines[i].active_energy_sq(self._delay_lengths[i])
            lp = self._lp_state[i]
            if lp_weight > 0.0 and lp != 0.0:
                total += lp_weight * (lp * lp)
        return finalize_energy_sq(total)

    def process_block(self, channels: Sequence[list[float]]) -> None:
        """Process a multichannel block in-place transactionally."""
        frames, dry_channels = validate_block_mutable(channels, self._channels)
        if frames == 0:
            return

        pre_views = [line.staged_view() for line in self._pre_delay_lines]
        tank_views = [line.staged_view() for line in self._tank_lines]
        next_lp = self._lp_state.copy()
        num_ch = self._channels
        staged_out = [[0.0] * frames for _ in range(num_ch)]

        a = self._damping_alpha
        one_minus_a = 1.0 - a
        mix = self._config.mix
        matrix = self._config.matrix
        pre_delay_samples = self._pre_delay_samples
        delay_lengths = self._delay_lengths
        line_gains = self._line_gains
        inv_sqrt_ch = 1.0 / math.sqrt(float(num_ch))

        for f in range(frames):
            inject = [0.0] * FDN_CHANNELS
            for c in range(num_ch):
                dry = dry_channels[c][f]
                pre = pre_views[c]
                delayed_in = pre.read_fractional(pre_delay_samples, dry)
                pre.push(dry)
                spread = delayed_in * inv_sqrt_ch
                shift = c % 3
                for i in range(FDN_CHANNELS):
                    sign = 1.0 if ((i >> shift) & 1) == 0 else -1.0
                    inject[i] += sign * spread * _INV_SQRT_8

            damped = [0.0] * FDN_CHANNELS
            for i in range(FDN_CHANNELS):
                x_i = tank_views[i].read_int(delay_lengths[i])
                w_i = line_gains[i] * x_i
                y_i = flush_denormal(one_minus_a * w_i + a * next_lp[i])
                next_lp[i] = y_i
                damped[i] = y_i

            scattered = _apply_unitary_matrix(matrix, damped)

            for i in range(FDN_CHANNELS):
                tank_views[i].push(inject[i] + scattered[i])

            for c in range(num_ch):
                dry = dry_channels[c][f]
                wet = _tap_channel_output(damped, c)
                staged_out[c][f] = convex_mix(dry, wet, mix)

        for c in range(num_ch):
            channels[c][:] = staged_out[c]
        for c in range(num_ch):
            self._pre_delay_lines[c].commit_staged(pre_views[c].staged)
        for i in range(FDN_CHANNELS):
            self._tank_lines[i].commit_staged(tank_views[i].staged)
        self._lp_state = next_lp


def _validate_reverb_config(
    sample_rate_hz: float,
    config: FdnReverbConfig,
) -> tuple[float, int, FdnReverbConfig]:
    if not isinstance(config.matrix, FdnMatrix):
        raise TimeFxError.shape_mismatch("matrix must be an FdnMatrix")
    rt60 = validate_positive_bounded(
        "rt60_seconds", config.rt60_seconds, MIN_RT60_SECONDS, MAX_RT60_SECONDS
    )
    room_size = validate_range(
        "room_size", config.room_size, MIN_ROOM_SIZE, MAX_ROOM_SIZE
    )
    damping_hz = (
        min(0.35 * sample_rate_hz, 6_000.0)
        if config.damping_hz is None
        else validate_nyquist_freq("damping_hz", config.damping_hz, sample_rate_hz)
    )
    pre_delay_ms = validate_range(
        "pre_delay_ms", config.pre_delay_ms, 0.0, MAX_PRE_DELAY_MS
    )
    mix = validate_range("mix", config.mix, 0.0, 1.0)
    pre_cap = max(
        seconds_to_samples_checked(
            "pre_delay_ms", pre_delay_ms * 0.001, sample_rate_hz
        ),
        2,
    )
    clean_cfg = FdnReverbConfig(
        matrix=config.matrix,
        rt60_seconds=rt60,
        room_size=room_size,
        damping_hz=None if config.damping_hz is None else damping_hz,
        pre_delay_ms=pre_delay_ms,
        mix=mix,
    )
    return damping_hz, pre_cap, clean_cfg


def _compute_prime_delay_lengths(
    sample_rate_hz: float,
    room_size: float,
) -> list[int]:
    scale = (sample_rate_hz / 48_000.0) * room_size
    out = [0] * FDN_CHANNELS
    min_next = 2
    for i, ref_p in enumerate(_REF_PRIMES_48K):
        scaled = math.floor(float(ref_p) * scale + 0.5)
        candidate = _next_prime(max(scaled, min_next))
        out[i] = candidate
        min_next = candidate + 1
    return out


def _next_prime(n: int) -> int:
    if n <= 2:
        return 2
    if n % 2 == 0:
        n += 1
    while not _is_prime(n):
        n += 2
    return n


def _is_prime(n: int) -> bool:
    if n < 2:
        return False
    if n in (2, 3):
        return True
    if n % 2 == 0 or n % 3 == 0:
        return False
    d = 5
    while d * d <= n:
        if n % d == 0 or n % (d + 2) == 0:
            return False
        d += 6
    return True


def _apply_unitary_matrix(matrix: FdnMatrix, x: list[float]) -> list[float]:
    """Apply selected unitary 8x8 scattering matrix with overflow-safe scaling."""
    max_abs = max(abs(v) for v in x)
    scale = 0.125 if max_abs > 1.0e290 else 1.0
    work = [v * scale for v in x]

    if matrix == FdnMatrix.HADAMARD:
        step = 1
        while step < FDN_CHANNELS:
            i = 0
            while i < FDN_CHANNELS:
                for j in range(i, i + step):
                    a = work[j]
                    b = work[j + step]
                    work[j] = a + b
                    work[j + step] = a - b
                i += step * 2
            step *= 2
        for i in range(FDN_CHANNELS):
            work[i] *= _INV_SQRT_8
    else:
        offset = 0.25 * sum(work)
        for i in range(FDN_CHANNELS):
            work[i] -= offset

    out = [0.0] * FDN_CHANNELS
    for i in range(FDN_CHANNELS):
        if scale < 1.0:
            limit = _F64_MAX * scale
            if work[i] >= limit:
                rescaled = _F64_MAX
            elif work[i] <= -limit:
                rescaled = -_F64_MAX
            else:
                rescaled = work[i] / scale
        else:
            rescaled = work[i]
        out[i] = flush_denormal(rescaled)
    return out


def _tap_channel_output(damped: list[float], channel: int) -> float:
    """Extract a balanced, norm-bounded output tap for caller ``channel``."""
    max_abs = max(abs(v) for v in damped)
    scale = 0.125 if max_abs > 1.0e290 else 1.0
    total = 0.0
    shift_a = channel % 3
    use_b = channel >= 8
    for i, val in enumerate(damped):
        bit_a = (i >> shift_a) & 1
        bit_b = ((i >> 2) & 1) if use_b else 0
        sign = 1.0 if (bit_a ^ bit_b) == 0 else -1.0
        total += sign * (val * scale) * _INV_SQRT_8
    if scale < 1.0:
        limit = _F64_MAX * scale
        if total >= limit:
            out = _F64_MAX
        elif total <= -limit:
            out = -_F64_MAX
        else:
            out = total / scale
    else:
        out = total
    return flush_denormal(out)
