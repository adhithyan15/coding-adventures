"""Uniformly Partitioned FFT Overlap-Save Convolution Reverb (``AUD05``).

Uses ``rfft_scalar`` and ``irfft_scalar`` (``N_fft = 2 * block_size``) for
``O(N log N)`` partitioned frequency-domain convolution with zero naive
``O(N^2)`` inner time-domain loops:

- ``MAX_IR_SAMPLES = 960_000``
- ``MAX_PARTITIONS = 512``
- ``block_size`` power of two in ``[64, 4096]``
- ``wet_dry in [0.0, 1.0]``
- ``ir_gain_norm: bool`` (L2 energy normalization when enabled)

Supports arbitrary frame lengths (including non-multiples of ``block_size``)
with zero algorithmic latency via non-destructive tail evaluation, and commits
channel states atomically on ``process_block``.
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass

from audio_mastering_fx._fft import irfft_scalar, rfft_scalar
from audio_mastering_fx.error import (
    MAX_CONVOLVER_BLOCK_SIZE,
    MAX_IR_SAMPLES,
    MAX_PARTITIONS,
    MAX_WORK_BUDGET,
    MIN_CONVOLVER_BLOCK_SIZE,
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
    validate_sample,
    validate_sample_rate,
    write_back_block_inplace,
)


@dataclass(frozen=True, slots=True)
class ConvolutionConfig:
    """Configuration for ``ConvolutionReverb``."""

    block_size: int = 1_024
    wet_dry: float = 0.35
    ir_gain_norm: bool = True


def _validate_convolution_config(config: object) -> ConvolutionConfig:
    if not isinstance(config, ConvolutionConfig):
        raise MasteringError.out_of_range(
            "config", "must be a ConvolutionConfig"
        )
    if not isinstance(config.ir_gain_norm, bool):
        raise MasteringError.out_of_range(
            "ir_gain_norm", "must be a bool"
        )
    b = validate_int_no_bool("block_size", config.block_size)
    if (
        b < MIN_CONVOLVER_BLOCK_SIZE
        or b > MAX_CONVOLVER_BLOCK_SIZE
        or (b & (b - 1)) != 0
    ):
        raise MasteringError.out_of_range(
            "block_size",
            f"block_size must be a power of two in "
            f"[{MIN_CONVOLVER_BLOCK_SIZE}, {MAX_CONVOLVER_BLOCK_SIZE}], got {b}",
        )
    wet_dry = validate_range("wet_dry", config.wet_dry, 0.0, 1.0)
    return ConvolutionConfig(
        block_size=b, wet_dry=wet_dry, ir_gain_norm=config.ir_gain_norm
    )


class _IrBank:
    __slots__ = (
        "block_size",
        "fft_size",
        "half_len",
        "num_partitions",
        "ir_len",
        "spectra",
        "scales",
    )

    def __init__(
        self,
        block_size: int,
        fft_size: int,
        half_len: int,
        num_partitions: int,
        ir_len: int,
        spectra: list[list[list[float]]],
        scales: list[float],
    ) -> None:
        self.block_size = block_size
        self.fft_size = fft_size
        self.half_len = half_len
        self.num_partitions = num_partitions
        self.ir_len = ir_len
        self.spectra = spectra
        self.scales = scales


class _ChannelConvolverState:
    __slots__ = ("input_buf", "fill_pos", "fdl", "fdl_head")

    def __init__(
        self, block_size: int, half_len: int, num_partitions: int
    ) -> None:
        self.input_buf: list[float] = [0.0] * (block_size * 2)
        self.fill_pos: int = 0
        self.fdl: list[list[float]] = [
            [0.0] * half_len for _ in range(num_partitions)
        ]
        self.fdl_head: int = 0

    def reset(self) -> None:
        for i in range(len(self.input_buf)):
            self.input_buf[i] = 0.0
        self.fill_pos = 0
        for slot in self.fdl:
            for i in range(len(slot)):
                slot[i] = 0.0
        self.fdl_head = 0

    def clone(self) -> _ChannelConvolverState:
        copy = _ChannelConvolverState.__new__(_ChannelConvolverState)
        copy.input_buf = list(self.input_buf)
        copy.fill_pos = self.fill_pos
        copy.fdl = [list(slot) for slot in self.fdl]
        copy.fdl_head = self.fdl_head
        return copy

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, _ChannelConvolverState):
            return NotImplemented
        return (
            self.input_buf == other.input_buf
            and self.fill_pos == other.fill_pos
            and self.fdl == other.fdl
            and self.fdl_head == other.fdl_head
        )


def _accumulate_complex_spectrum(
    accum: list[float], x_spec: list[float], h_spec: list[float]
) -> None:
    bins = len(accum) // 2
    for k in range(bins):
        re_idx = 2 * k
        im_idx = re_idx + 1
        xr = x_spec[re_idx]
        xi = x_spec[im_idx]
        hr = h_spec[re_idx]
        hi = h_spec[im_idx]
        accum[re_idx] += xr * hr - xi * hi
        accum[im_idx] += xr * hi + xi * hr


class ConvolutionReverb:
    """Uniformly Partitioned FFT Overlap-Save Convolution Reverb (``AUD05``)."""

    __slots__ = (
        "_sample_rate_hz",
        "_channels",
        "_config",
        "_ir_bank",
        "_channel_states",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        impulse_response: Sequence[Sequence[float]],
        config: ConvolutionConfig | None = None,
    ) -> None:
        budget = WorkBudget.default_max()
        self._init_with_budget(
            sample_rate_hz, channels, impulse_response, config, budget
        )

    @classmethod
    def new_with_budget(
        cls,
        sample_rate_hz: float,
        channels: int,
        impulse_response: Sequence[Sequence[float]],
        config: ConvolutionConfig | None,
        budget: WorkBudget,
    ) -> ConvolutionReverb:
        """Construct a ``ConvolutionReverb`` against an explicit ``WorkBudget``."""
        obj = cls.__new__(cls)
        obj._init_with_budget(
            sample_rate_hz, channels, impulse_response, config, budget
        )
        return obj

    def _init_with_budget(
        self,
        sample_rate_hz: float,
        channels: int,
        impulse_response: Sequence[Sequence[float]],
        config: ConvolutionConfig | None,
        budget: WorkBudget,
    ) -> None:
        if not isinstance(budget, WorkBudget):
            raise MasteringError.out_of_range("budget", "must be a WorkBudget")
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        cfg_in = ConvolutionConfig() if config is None else config
        valid_cfg = _validate_convolution_config(cfg_in)

        if isinstance(
            impulse_response, (str, bytes, bytearray, memoryview)
        ) or not isinstance(impulse_response, Sequence):
            raise MasteringError.shape_mismatch(
                "impulse_response must be a sequence of channel sequences"
            )
        if len(impulse_response) == 0:
            raise MasteringError.zero_dimension("impulse_response")
        if len(impulse_response) != 1 and len(impulse_response) != ch:
            raise MasteringError.shape_mismatch(
                f"expected 1 (mono) or {ch} IR channels, got {len(impulse_response)}"
            )
        for idx, ir_ch in enumerate(impulse_response):
            if isinstance(
                ir_ch, (str, bytes, bytearray, memoryview)
            ) or not isinstance(ir_ch, Sequence):
                raise MasteringError.shape_mismatch(
                    f"impulse_response[{idx}] must be a float sequence"
                )
        ir_len = len(impulse_response[0])
        if ir_len == 0:
            raise MasteringError.zero_dimension("ir_len")
        if ir_len > MAX_IR_SAMPLES:
            raise MasteringError.limit_exceeded(
                "MAX_IR_SAMPLES", ir_len, MAX_IR_SAMPLES
            )
        for idx, ir_ch in enumerate(impulse_response):
            if len(ir_ch) != ir_len:
                raise MasteringError.shape_mismatch(
                    f"IR channel {idx} length {len(ir_ch)} does not match "
                    f"channel 0 length {ir_len}"
                )

        b = valid_cfg.block_size
        num_partitions = (ir_len + b - 1) // b
        if num_partitions > MAX_PARTITIONS:
            raise MasteringError.limit_exceeded(
                "MAX_PARTITIONS", num_partitions, MAX_PARTITIONS
            )

        fft_size = b * 2
        ir_ch_count = len(impulse_response)
        init_fft_per_part = fft_size * (fft_size.bit_length() - 1)
        init_sample_scan = ir_ch_count * ir_len
        init_fft_work = ir_ch_count * num_partitions * init_fft_per_part
        total_init_est = init_sample_scan + init_fft_work
        if total_init_est > MAX_WORK_BUDGET or total_init_est > budget.remaining():
            budget.fail_exhausted(total_init_est)
        budget.charge(init_sample_scan)

        for ir_ch in impulse_response:
            for s in ir_ch:
                validate_sample(s)

        half_bins = fft_size // 2 + 1
        half_len = half_bins * 2
        spectra: list[list[list[float]]] = []
        scales: list[float] = []
        time_pad = [0.0] * fft_size

        for ir_ch in impulse_response:
            if valid_cfg.ir_gain_norm:
                energy = 0.0
                for s in ir_ch:
                    clean = flush_denormal_unchecked(float(s))
                    energy += clean * clean
                scale = (
                    1.0 / math.sqrt(energy)
                    if energy > 0.0 and math.isfinite(energy)
                    else 0.0
                )
            else:
                scale = 1.0
            if not math.isfinite(scale):
                raise MasteringError.non_finite_output()
            scales.append(scale)

            ch_parts: list[list[float]] = []
            for p in range(num_partitions):
                budget.charge(init_fft_per_part)
                for idx in range(fft_size):
                    time_pad[idx] = 0.0
                start = p * b
                end = min(start + b, ir_len)
                for j, src_idx in enumerate(range(start, end)):
                    time_pad[j] = (
                        flush_denormal_unchecked(float(ir_ch[src_idx])) * scale
                    )
                spec = rfft_scalar(time_pad, None)
                ch_parts.append(spec)
            spectra.append(ch_parts)

        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._config: ConvolutionConfig = valid_cfg
        self._ir_bank: _IrBank = _IrBank(
            block_size=b,
            fft_size=fft_size,
            half_len=half_len,
            num_partitions=num_partitions,
            ir_len=ir_len,
            spectra=spectra,
            scales=scales,
        )
        self._channel_states: list[_ChannelConvolverState] = [
            _ChannelConvolverState(b, half_len, num_partitions)
            for _ in range(ch)
        ]

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def config(self) -> ConvolutionConfig:
        """Current validated configuration."""
        return self._config

    def num_partitions(self) -> int:
        """Number of uniform FFT partitions (``1..=MAX_PARTITIONS``)."""
        return self._ir_bank.num_partitions

    def ir_len(self) -> int:
        """Impulse-response length in samples (``1..=MAX_IR_SAMPLES``)."""
        return self._ir_bank.ir_len

    def ir_scale(self, idx: int) -> float | None:
        """Applied IR gain normalization factor for IR channel ``idx``."""
        i = validate_int_no_bool("idx", idx)
        if i < 0 or i >= len(self._ir_bank.scales):
            return None
        return self._ir_bank.scales[i]

    def set_wet_dry(self, wet_dry: float) -> None:
        """Atomically update ``wet_dry`` mix (``[0.0, 1.0]``)."""
        w = validate_range("wet_dry", wet_dry, 0.0, 1.0)
        self._config = ConvolutionConfig(
            block_size=self._config.block_size,
            wet_dry=w,
            ir_gain_norm=self._config.ir_gain_norm,
        )

    def reset(self) -> None:
        """Reset all frequency delay lines and overlap buffers."""
        for st in self._channel_states:
            st.reset()

    def clone(self) -> ConvolutionReverb:
        """Return an independent deep copy sharing the immutable IR bank."""
        copy = ConvolutionReverb.__new__(ConvolutionReverb)
        copy._sample_rate_hz = self._sample_rate_hz
        copy._channels = self._channels
        copy._config = self._config
        copy._ir_bank = self._ir_bank
        copy._channel_states = [st.clone() for st in self._channel_states]
        return copy

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, ConvolutionReverb):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._config == other._config
            and self._ir_bank.spectra == other._ir_bank.spectra
            and self._ir_bank.scales == other._ir_bank.scales
            and self._channel_states == other._channel_states
        )

    def process_block(
        self, channels: Sequence[MutableSequence[float]]
    ) -> None:
        """Convolve planar audio slices in-place with default ``WorkBudget``."""
        budget = WorkBudget.default_max()
        self.process_block_with_budget(channels, budget)

    def process_block_with_budget(
        self,
        channels: Sequence[MutableSequence[float]],
        budget: WorkBudget,
    ) -> None:
        """Convolve planar audio slices in-place against a shared ``WorkBudget``."""
        if not isinstance(budget, WorkBudget):
            raise MasteringError.out_of_range("budget", "must be a WorkBudget")
        frames = validate_mutable_block_shape(self._channels, channels)
        if frames == 0:
            return

        b = self._ir_bank.block_size
        fft_size = self._ir_bank.fft_size
        bins = b + 1
        fft_work = 2 * fft_size * (fft_size.bit_length() - 1)
        num_parts = self._ir_bank.num_partitions
        num_ch = self._channels

        total_passes = 0
        for st in self._channel_states:
            total_fill = st.fill_pos + frames
            passes = (total_fill + b - 1) // b
            total_passes += passes

        upfront = num_ch * frames
        per_pass = num_parts * bins + fft_work
        inner_work_est = total_passes * per_pass
        total_est = upfront + inner_work_est
        if total_est > budget.remaining() or total_est > MAX_WORK_BUDGET:
            budget.fail_exhausted(total_est)
        begin_block_budget(num_ch, frames, inner_work_est)
        budget.charge(upfront)
        validate_mutable_block_samples(channels)

        trial_states = [st.clone() for st in self._channel_states]
        staged_out = [[0.0] * frames for _ in range(num_ch)]
        self._run_convolution_staged(
            trial_states, channels, staged_out, frames, budget
        )
        write_back_block_inplace(channels, staged_out)
        self._channel_states = trial_states

    def _run_convolution_staged(
        self,
        states: list[_ChannelConvolverState],
        dry_channels: Sequence[Sequence[float]],
        staged_out: list[list[float]],
        frames: int,
        budget: WorkBudget,
    ) -> None:
        b = self._ir_bank.block_size
        fft_size = self._ir_bank.fft_size
        bins = b + 1
        fft_work = 2 * fft_size * (fft_size.bit_length() - 1)
        half_len = self._ir_bank.half_len
        num_parts = self._ir_bank.num_partitions
        wet_mix = self._config.wet_dry
        dry_mix = 1.0 - wet_mix
        accum_spec = [0.0] * half_len

        for ch in range(self._channels):
            ir_ch_idx = 0 if len(self._ir_bank.spectra) == 1 else ch
            ir_parts = self._ir_bank.spectra[ir_ch_idx]
            st = states[ch]
            dry = dry_channels[ch]
            out = staged_out[ch]

            frame_idx = 0
            while frame_idx < frames:
                take = min(b - st.fill_pos, frames - frame_idx)
                for i in range(take):
                    st.input_buf[b + st.fill_pos + i] = flush_denormal_unchecked(
                        float(dry[frame_idx + i])
                    )
                start_in_block = st.fill_pos
                st.fill_pos += take

                if st.fill_pos == b:
                    budget.charge(fft_work)
                    cur_spec = rfft_scalar(st.input_buf, None)
                    st.fdl[st.fdl_head] = cur_spec

                    for idx in range(half_len):
                        accum_spec[idx] = 0.0
                    for p, ir_p in enumerate(ir_parts):
                        budget.charge(bins)
                        slot = (st.fdl_head + num_parts - p) % num_parts
                        _accumulate_complex_spectrum(
                            accum_spec, st.fdl[slot], ir_p
                        )

                    y_full = irfft_scalar(accum_spec, fft_size, None)
                    for i in range(take):
                        wet = y_full[b + start_in_block + i]
                        dry_s = flush_denormal_unchecked(float(dry[frame_idx + i]))
                        mixed = dry_mix * dry_s + wet_mix * wet
                        out[frame_idx + i] = canonicalize_sample(mixed)

                    st.input_buf[:b] = st.input_buf[b:fft_size]
                    st.fill_pos = 0
                    st.fdl_head = (st.fdl_head + 1) % num_parts
                else:
                    budget.charge(fft_work)
                    for idx in range(b + st.fill_pos, fft_size):
                        st.input_buf[idx] = 0.0
                    cur_spec = rfft_scalar(st.input_buf, None)

                    for idx in range(half_len):
                        accum_spec[idx] = 0.0
                    budget.charge(bins)
                    _accumulate_complex_spectrum(
                        accum_spec, cur_spec, ir_parts[0]
                    )
                    for p in range(1, num_parts):
                        budget.charge(bins)
                        slot = (st.fdl_head + num_parts - p) % num_parts
                        _accumulate_complex_spectrum(
                            accum_spec, st.fdl[slot], ir_parts[p]
                        )

                    y_full = irfft_scalar(accum_spec, fft_size, None)
                    for i in range(take):
                        wet = y_full[b + start_in_block + i]
                        dry_s = flush_denormal_unchecked(float(dry[frame_idx + i]))
                        mixed = dry_mix * dry_s + wet_mix * wet
                        out[frame_idx + i] = canonicalize_sample(mixed)

                frame_idx += take
