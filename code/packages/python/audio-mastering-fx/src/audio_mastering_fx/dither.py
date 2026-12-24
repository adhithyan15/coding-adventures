"""TPDF and 1st/2nd-order Noise-Shaped Dithering (16-bit & 24-bit, ``AUD05``).

Uses an inline deterministic 64-bit SplitMix64 PRNG (zero ``import random``,
zero ambient entropy) to synthesize triangular probability density function
(TPDF) dither and error-feedback noise shaping for 16-bit and 24-bit PCM
quantization targets.
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass
from enum import StrEnum

from audio_mastering_fx.error import (
    MAX_WORK_BUDGET,
    MasteringError,
    WorkBudget,
    begin_block_budget,
    canonicalize_sample,
    flush_denormal_unchecked,
    validate_channels,
    validate_int_no_bool,
    validate_mutable_block_samples,
    validate_mutable_block_shape,
    validate_range,
    write_back_block_inplace,
)

_MASK64: int = 0xFFFF_FFFF_FFFF_FFFF
DEFAULT_DITHER_SEED: int = 0xA0D5_D174_0000_0001
SUPPORTED_DITHER_BIT_DEPTHS: tuple[int, int] = (16, 24)


class DitherMode(StrEnum):
    """Dithering algorithm mode."""

    NONE = "none"
    TPDF = "tpdf"
    NOISE_SHAPED = "noise_shaped"


class _SplitMix64:
    __slots__ = ("state",)

    def __init__(self, seed: int) -> None:
        self.state = seed & _MASK64

    def clone(self) -> _SplitMix64:
        return _SplitMix64(self.state)

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & _MASK64
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & _MASK64
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & _MASK64
        return (z ^ (z >> 31)) & _MASK64

    def unit(self) -> float:
        return float(self.next_u64() >> 11) / float(1 << 53)


@dataclass(frozen=True, slots=True)
class DitherConfig:
    """Configuration for ``DitherProcessor``."""

    bit_depth: int = 16
    mode: DitherMode = DitherMode.TPDF
    noise_shaping_gain: float = 0.5
    seed: int = DEFAULT_DITHER_SEED


def _validate_dither_config(config: object) -> DitherConfig:
    if not isinstance(config, DitherConfig):
        raise MasteringError.out_of_range("config", "must be a DitherConfig")
    bits = validate_int_no_bool("bit_depth", config.bit_depth)
    if bits not in SUPPORTED_DITHER_BIT_DEPTHS:
        raise MasteringError.out_of_range(
            "bit_depth", f"must be 16 or 24, got {bits}"
        )
    if not isinstance(config.mode, DitherMode):
        raise MasteringError.out_of_range("mode", "must be a DitherMode")
    gain = validate_range(
        "noise_shaping_gain", config.noise_shaping_gain, 0.0, 0.9
    )
    seed = validate_int_no_bool("seed", config.seed)
    return DitherConfig(
        bit_depth=bits,
        mode=config.mode,
        noise_shaping_gain=gain,
        seed=seed & _MASK64,
    )


class DitherProcessor:
    """Deterministic 16/24-bit TPDF and Noise-Shaped Dithering processor."""

    __slots__ = ("_channels", "_config", "_lsb", "_max_pos", "_rngs", "_err_hist")

    def __init__(
        self,
        channels: int,
        config: DitherConfig | None = None,
    ) -> None:
        ch = validate_channels(channels)
        cfg_in = DitherConfig() if config is None else config
        clean_cfg = _validate_dither_config(cfg_in)
        full_scale = float(1 << (clean_cfg.bit_depth - 1))
        self._channels: int = ch
        self._config: DitherConfig = clean_cfg
        self._lsb: float = 1.0 / full_scale
        self._max_pos: float = 1.0 - self._lsb
        self._rngs: list[_SplitMix64] = [
            _SplitMix64(clean_cfg.seed + idx * 0x9E37_79B9_7F4A_7C15)
            for idx in range(ch)
        ]
        self._err_hist: list[float] = [0.0] * ch

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def config(self) -> DitherConfig:
        """Current validated dither configuration."""
        return self._config

    def lsb_step(self) -> float:
        """Quantization step size ``2^-(bit_depth - 1)``."""
        return self._lsb

    def clone(self) -> DitherProcessor:
        """Return an independent deep copy."""
        copy = DitherProcessor(self._channels, self._config)
        copy._rngs = [r.clone() for r in self._rngs]
        copy._err_hist = list(self._err_hist)
        return copy

    def reset(self) -> None:
        """Reset PRNG streams and error-feedback history."""
        for idx in range(self._channels):
            self._rngs[idx] = _SplitMix64(
                self._config.seed + idx * 0x9E37_79B9_7F4A_7C15
            )
            self._err_hist[idx] = 0.0

    def process_block(
        self, channels: Sequence[MutableSequence[float]]
    ) -> None:
        """Dither and quantize planar audio slices in-place."""
        budget = WorkBudget.default_max()
        self.process_block_with_budget(channels, budget)

    def process_block_with_budget(
        self,
        channels: Sequence[MutableSequence[float]],
        budget: WorkBudget,
    ) -> None:
        """Dither and quantize planar audio slices against a ``WorkBudget``."""
        if not isinstance(budget, WorkBudget):
            raise MasteringError.out_of_range("budget", "must be a WorkBudget")
        frames = validate_mutable_block_shape(self._channels, channels)
        upfront = self._channels * frames
        total_est = upfront * 2
        if total_est > budget.remaining() or total_est > MAX_WORK_BUDGET:
            budget.fail_exhausted(total_est)
        begin_block_budget(self._channels, frames, upfront)
        budget.charge(upfront)
        validate_mutable_block_samples(channels)

        trial = self.clone()
        staged_out = [
            [flush_denormal_unchecked(float(s)) for s in ch] for ch in channels
        ]
        full_scale = float(1 << (trial._config.bit_depth - 1))
        lsb = trial._lsb
        max_pos = trial._max_pos
        mode = trial._config.mode
        shape_gain = trial._config.noise_shaping_gain

        for ch_idx, ch_buf in enumerate(staged_out):
            rng = trial._rngs[ch_idx]
            err_prev = trial._err_hist[ch_idx]
            for f in range(frames):
                budget.charge(1)
                x = max(-1.0, min(max_pos, ch_buf[f]))
                if mode == DitherMode.NONE:
                    q = math.floor(x * full_scale + 0.5) * lsb
                    err_prev = 0.0
                elif mode == DitherMode.TPDF:
                    dither = (rng.unit() - rng.unit()) * lsb
                    q = math.floor((x + dither) * full_scale + 0.5) * lsb
                    err_prev = 0.0
                else:
                    dither = (rng.unit() - rng.unit()) * lsb
                    shaped_in = x - shape_gain * err_prev
                    q = math.floor((shaped_in + dither) * full_scale + 0.5) * lsb
                    q = max(-1.0, min(max_pos, q))
                    err_prev = flush_denormal_unchecked(q - shaped_in)
                q = max(-1.0, min(max_pos, q))
                ch_buf[f] = canonicalize_sample(q)
            trial._err_hist[ch_idx] = err_prev

        write_back_block_inplace(channels, staged_out)
        self._rngs = trial._rngs
        self._err_hist = trial._err_hist
