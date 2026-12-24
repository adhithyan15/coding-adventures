"""Self-contained pure-Python STFT, radix-2 FFT, Bluestein FFT, and windows.

Provides deterministic, zero-dependency, zero-recursion (**CWE-674**)
spectral analysis matching ``dsp-fft`` and ``dsp-stft``:

- Analysis windows: ``WindowType.RECTANGULAR``, ``HAMMING``, ``HANN``, and
  ``BLACKMAN`` using symmetric sampling across ``[0, n_fft - 1]``.
- Power-of-two lengths use iterative decimation-in-time Cooley-Tukey radix-2.
- Non-power-of-two lengths use Bluestein's chirp-z convolution mapped onto
  power-of-two length ``M = next_pow2(2 * N - 1)``.
- Strict-mode STFT framing: ``num_frames = 1 + (len(signal) - n_fft) // hop``.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from enum import Enum

from audio_waveform_peaks.error import (
    PeaksError,
    validate_int_no_bool,
    validate_sequence_bounds,
)

DSP_STFT_MAX_FFT_LEN: int = 1 << 20
DSP_STFT_MAX_SAMPLES: int = 1 << 24
DSP_STFT_MAX_FRAMES: int = 1 << 20


class WindowType(Enum):
    """Analysis window shapes for STFT processing matching ``dsp_stft``."""

    RECTANGULAR = "rectangular"
    HAMMING = "hamming"
    HANN = "hann"
    BLACKMAN = "blackman"


def build_window(window: WindowType, n_fft: int) -> list[float]:
    """Build a symmetric analysis window of length ``n_fft``."""
    if not isinstance(window, WindowType):
        raise PeaksError.invalid_parameter(
            "window", f"expected WindowType, got {type(window).__name__}"
        )
    nf = validate_int_no_bool("n_fft", n_fft)
    if nf <= 0:
        raise PeaksError.zero_division("build_window (n_fft == 0)")
    if nf > DSP_STFT_MAX_FFT_LEN:
        raise PeaksError.limit_exceeded(
            "DSP_STFT_MAX_FFT_LEN", nf, DSP_STFT_MAX_FFT_LEN
        )
    if nf == 1:
        return [1.0]
    if window is WindowType.RECTANGULAR:
        return [1.0] * nf

    m = float(nf - 1)
    out = [0.0] * nf
    if window is WindowType.HAMMING:
        factor = 2.0 * math.pi / m
        for n in range(nf):
            out[n] = max(0.0, 0.54 - 0.46 * math.cos(factor * float(n)))
        return out
    if window is WindowType.HANN:
        factor = 2.0 * math.pi / m
        for n in range(nf):
            out[n] = max(0.0, 0.5 * (1.0 - math.cos(factor * float(n))))
        return out
    factor2 = 2.0 * math.pi / m
    factor4 = 4.0 * math.pi / m
    for n in range(nf):
        fn = float(n)
        out[n] = max(
            0.0,
            0.42
            - 0.5 * math.cos(factor2 * fn)
            + 0.08 * math.cos(factor4 * fn),
        )
    return out


def _bit_reverse_perm(n: int) -> list[int]:
    bits = n.bit_length() - 1
    perm = [0] * n
    for i in range(n):
        rev = 0
        x = i
        for _ in range(bits):
            rev = (rev << 1) | (x & 1)
            x >>= 1
        perm[i] = rev
    return perm


def _build_radix2_twiddles(
    n: int, inverse: bool
) -> list[tuple[int, list[float], list[float]]]:
    sign = 1.0 if inverse else -1.0
    stages: list[tuple[int, list[float], list[float]]] = []
    size = 2
    while size <= n:
        half = size // 2
        angle_step = sign * (2.0 * math.pi / float(size))
        wr_list = [0.0] * half
        wi_list = [0.0] * half
        for k in range(half):
            angle = angle_step * float(k)
            wr_list[k] = math.cos(angle)
            wi_list[k] = math.sin(angle)
        stages.append((size, wr_list, wi_list))
        size <<= 1
    return stages


def _radix2_inplace(
    re: list[float],
    im: list[float],
    inverse: bool,
    perm: list[int] | None = None,
    stages: list[tuple[int, list[float], list[float]]] | None = None,
) -> None:
    n = len(re)
    if n <= 1:
        return
    p = perm if perm is not None else _bit_reverse_perm(n)
    for i in range(n):
        j = p[i]
        if i < j:
            re[i], re[j] = re[j], re[i]
            im[i], im[j] = im[j], im[i]

    tw_stages = (
        stages if stages is not None else _build_radix2_twiddles(n, inverse)
    )
    for size, wr_list, wi_list in tw_stages:
        half = size // 2
        for start in range(0, n, size):
            for k in range(half):
                even_idx = start + k
                odd_idx = even_idx + half
                wr = wr_list[k]
                wi = wi_list[k]
                o_re = re[odd_idx]
                o_im = im[odd_idx]
                t_re = wr * o_re - wi * o_im
                t_im = wr * o_im + wi * o_re
                e_re = re[even_idx]
                e_im = im[even_idx]
                re[even_idx] = e_re + t_re
                im[even_idx] = e_im + t_im
                re[odd_idx] = e_re - t_re
                im[odd_idx] = e_im - t_im

    if inverse:
        inv_n = 1.0 / float(n)
        for i in range(n):
            re[i] *= inv_n
            im[i] *= inv_n


def _next_power_of_two(x: int) -> int:
    if x <= 1:
        return 1
    return 1 << (x - 1).bit_length()


def _prepare_bluestein_tables(
    n: int,
) -> tuple[
    int,
    list[float],
    list[float],
    list[float],
    list[float],
    list[int],
    list[tuple[int, list[float], list[float]]],
    list[tuple[int, list[float], list[float]]],
]:
    conv_len = 2 * n - 1
    m = _next_power_of_two(conv_len)
    if m > DSP_STFT_MAX_FFT_LEN:
        raise PeaksError.stft_failure(
            f"Bluestein convolution length {m} exceeds "
            f"MAX_FFT_LEN ({DSP_STFT_MAX_FFT_LEN})"
        )

    chirp_re = [0.0] * n
    chirp_im = [0.0] * n
    two_n = 2 * n
    for k in range(n):
        rem = (k * k) % two_n
        angle = -math.pi * float(rem) / float(n)
        chirp_re[k] = math.cos(angle)
        chirp_im[k] = math.sin(angle)

    b_re = [0.0] * m
    b_im = [0.0] * m
    for k in range(n):
        b_re[k] = chirp_re[k]
        b_im[k] = -chirp_im[k]
    for k in range(1, n):
        idx = m - k
        b_re[idx] = chirp_re[k]
        b_im[idx] = -chirp_im[k]

    perm = _bit_reverse_perm(m)
    fwd_stages = _build_radix2_twiddles(m, False)
    inv_stages = _build_radix2_twiddles(m, True)
    _radix2_inplace(b_re, b_im, False, perm, fwd_stages)
    return m, chirp_re, chirp_im, b_re, b_im, perm, fwd_stages, inv_stages


def _bluestein_real_forward(
    frame: Sequence[float],
    tables: tuple[
        int,
        list[float],
        list[float],
        list[float],
        list[float],
        list[int],
        list[tuple[int, list[float], list[float]]],
        list[tuple[int, list[float], list[float]]],
    ],
) -> tuple[list[float], list[float]]:
    n = len(frame)
    m, chirp_re, chirp_im, b_re, b_im, perm, fwd_stages, inv_stages = tables
    a_re = [0.0] * m
    a_im = [0.0] * m
    for k in range(n):
        x = frame[k]
        a_re[k] = x * chirp_re[k]
        a_im[k] = x * chirp_im[k]

    _radix2_inplace(a_re, a_im, False, perm, fwd_stages)
    c_re = [0.0] * m
    c_im = [0.0] * m
    for k in range(m):
        ar = a_re[k]
        ai = a_im[k]
        br = b_re[k]
        bi = b_im[k]
        c_re[k] = ar * br - ai * bi
        c_im[k] = ar * bi + ai * br
    _radix2_inplace(c_re, c_im, True, perm, inv_stages)

    bins = n // 2 + 1
    out_re = [0.0] * bins
    out_im = [0.0] * bins
    for k in range(bins):
        cr = chirp_re[k]
        ci = chirp_im[k]
        vr = c_re[k]
        vi = c_im[k]
        out_re[k] = cr * vr - ci * vi
        out_im[k] = cr * vi + ci * vr
    return out_re, out_im


def rfft_scalar(signal: Sequence[float]) -> list[float]:
    """Compute forward real-input FFT returning ``2 * (N // 2 + 1)`` floats."""
    seq = validate_sequence_bounds(
        signal, "DSP_STFT_MAX_FFT_LEN", DSP_STFT_MAX_FFT_LEN
    )
    n = len(seq)
    if n == 0:
        raise PeaksError.stft_failure("rfft input must be at least 1 sample")

    buf = [0.0] * n
    for i, raw in enumerate(seq):
        if isinstance(raw, bool) or not isinstance(raw, int | float):
            raise PeaksError.stft_failure("rfft input contains non-numeric value")
        try:
            fx = float(raw)
        except OverflowError as exc:
            raise PeaksError.stft_failure("rfft input overflows float") from exc
        if not math.isfinite(fx):
            raise PeaksError.stft_failure(
                "rfft input contains non-finite float"
            )
        buf[i] = fx

    bins = n // 2 + 1
    if n == 1:
        return [buf[0], 0.0]

    if (n & (n - 1)) == 0:
        re = buf
        im = [0.0] * n
        _radix2_inplace(re, im, False)
        out = [0.0] * (bins * 2)
        for k in range(bins):
            if not math.isfinite(re[k]) or not math.isfinite(im[k]):
                raise PeaksError.stft_failure(
                    "FFT output overflowed to non-finite float"
                )
            out[2 * k] = re[k]
            out[2 * k + 1] = im[k]
        return out

    tables = _prepare_bluestein_tables(n)
    out_re, out_im = _bluestein_real_forward(buf, tables)
    out = [0.0] * (bins * 2)
    for k in range(bins):
        if not math.isfinite(out_re[k]) or not math.isfinite(out_im[k]):
            raise PeaksError.stft_failure(
                "Bluestein FFT output overflowed to non-finite float"
            )
        out[2 * k] = out_re[k]
        out[2 * k + 1] = out_im[k]
    return out


def stft(
    signal: Sequence[float],
    n_fft: int,
    hop_length: int,
    window: WindowType,
) -> list[float]:
    """Compute strict-mode STFT returning ``[num_frames * (n_fft // 2 + 1) * 2]``."""
    seq = validate_sequence_bounds(
        signal, "DSP_STFT_MAX_SAMPLES", DSP_STFT_MAX_SAMPLES
    )
    nf = validate_int_no_bool("n_fft", n_fft)
    hop = validate_int_no_bool("hop_length", hop_length)
    if nf <= 0:
        raise PeaksError.zero_division("stft (n_fft == 0)")
    if hop <= 0:
        raise PeaksError.zero_division("stft (hop_length == 0)")
    if not isinstance(window, WindowType):
        raise PeaksError.invalid_parameter(
            "window", f"expected WindowType, got {type(window).__name__}"
        )

    n = len(seq)
    if n == 0:
        raise PeaksError.stft_failure("STFT signal must be non-empty")
    if nf > DSP_STFT_MAX_FFT_LEN:
        raise PeaksError.stft_failure(
            f"n_fft {nf} exceeds MAX_FFT_LEN {DSP_STFT_MAX_FFT_LEN}"
        )
    if n < nf:
        raise PeaksError.stft_failure(
            f"signal length {n} < n_fft {nf} (strict-mode framing)"
        )

    num_frames = 1 + (n - nf) // hop
    if num_frames > DSP_STFT_MAX_FRAMES:
        raise PeaksError.stft_failure(
            f"num_frames {num_frames} exceeds MAX_FRAMES {DSP_STFT_MAX_FRAMES}"
        )
    bins = nf // 2 + 1
    out_len = num_frames * bins * 2
    if out_len > DSP_STFT_MAX_SAMPLES:
        raise PeaksError.stft_failure(
            f"output length {out_len} exceeds MAX_SAMPLES {DSP_STFT_MAX_SAMPLES}"
        )

    clean_sig = [0.0] * n
    for i, raw in enumerate(seq):
        if isinstance(raw, bool) or not isinstance(raw, int | float):
            raise PeaksError.stft_failure("signal contains non-numeric value")
        try:
            fx = float(raw)
        except OverflowError as exc:
            raise PeaksError.stft_failure("rfft input overflows float") from exc
        if not math.isfinite(fx):
            raise PeaksError.stft_failure(
                "signal contains non-finite floats (NaN or Inf)"
            )
        clean_sig[i] = fx

    win = build_window(window, nf)
    out = [0.0] * out_len

    # Fast closed-form path for N = 2 (power-of-two radix-2 butterfly of size 2)
    if nf == 2:
        w0 = win[0]
        w1 = win[1]
        for m in range(num_frames):
            base_in = m * hop
            x0 = clean_sig[base_in] * w0
            x1 = clean_sig[base_in + 1] * w1
            dc = x0 + x1
            nyq = x0 - x1
            if not math.isfinite(dc) or not math.isfinite(nyq):
                raise PeaksError.stft_failure(
                    "per-frame FFT output overflowed to non-finite float"
                )
            base_out = m * 4
            out[base_out] = dc
            out[base_out + 2] = nyq
        return out

    is_pow2 = (nf & (nf - 1)) == 0
    if is_pow2:
        perm = _bit_reverse_perm(nf)
        stages = _build_radix2_twiddles(nf, False)
        re = [0.0] * nf
        im = [0.0] * nf
        for m in range(num_frames):
            base_in = m * hop
            for k in range(nf):
                re[k] = clean_sig[base_in + k] * win[k]
                im[k] = 0.0
            _radix2_inplace(re, im, False, perm, stages)
            base_out = m * bins * 2
            for k in range(bins):
                rk = re[k]
                ik = im[k]
                if not math.isfinite(rk) or not math.isfinite(ik):
                    raise PeaksError.stft_failure(
                        "per-frame FFT output overflowed to non-finite float"
                    )
                out[base_out + 2 * k] = rk
                out[base_out + 2 * k + 1] = ik
        return out

    tables = _prepare_bluestein_tables(nf)
    windowed = [0.0] * nf
    for m in range(num_frames):
        base_in = m * hop
        for k in range(nf):
            windowed[k] = clean_sig[base_in + k] * win[k]
        out_re, out_im = _bluestein_real_forward(windowed, tables)
        base_out = m * bins * 2
        for k in range(bins):
            rk = out_re[k]
            ik = out_im[k]
            if not math.isfinite(rk) or not math.isfinite(ik):
                raise PeaksError.stft_failure(
                    "per-frame FFT output overflowed to non-finite float"
                )
            out[base_out + 2 * k] = rk
            out[base_out + 2 * k + 1] = ik
    return out
