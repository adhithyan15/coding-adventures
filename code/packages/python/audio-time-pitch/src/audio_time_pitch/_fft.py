"""Self-contained iterative radix-2 real-input FFT/IFFT (zero external deps).

Uses iterative Cooley-Tukey decimation-in-time (**CWE-674** zero recursion)
with conjugate-symmetric half-spectrum layout ``[re_0, im_0, ..., re_{N/2}, im_{N/2}]``
matching ``dsp_fft::rfft_scalar`` / ``irfft_scalar``.
"""

from __future__ import annotations

import math
from collections.abc import Sequence

from audio_time_pitch.error import (
    MAX_FRAME_SIZE,
    TimePitchError,
    WorkBudget,
)


def _bit_reverse_perm(n: int) -> list[int]:
    """Compute bit-reversal permutation indices for power-of-two ``n``."""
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


def _radix2_inplace(
    re: list[float], im: list[float], inverse: bool, budget: WorkBudget | None
) -> None:
    """Iterative Cooley-Tukey radix-2 complex FFT/IFFT on power-of-two arrays."""
    n = len(re)
    if n <= 1:
        return
    perm = _bit_reverse_perm(n)
    for i in range(n):
        j = perm[i]
        if i < j:
            re[i], re[j] = re[j], re[i]
            im[i], im[j] = im[j], im[i]

    sign = 1.0 if inverse else -1.0
    size = 2
    while size <= n:
        half = size // 2
        angle_step = sign * (2.0 * math.pi / float(size))
        w_step_re = math.cos(angle_step)
        w_step_im = math.sin(angle_step)
        if budget is not None:
            budget.charge(n)
        for start in range(0, n, size):
            w_re = 1.0
            w_im = 0.0
            for k in range(half):
                even_idx = start + k
                odd_idx = even_idx + half
                o_re = re[odd_idx]
                o_im = im[odd_idx]
                t_re = w_re * o_re - w_im * o_im
                t_im = w_re * o_im + w_im * o_re
                e_re = re[even_idx]
                e_im = im[even_idx]
                re[even_idx] = e_re + t_re
                im[even_idx] = e_im + t_im
                re[odd_idx] = e_re - t_re
                im[odd_idx] = e_im - t_im
                next_w_re = w_re * w_step_re - w_im * w_step_im
                w_im = w_re * w_step_im + w_im * w_step_re
                w_re = next_w_re
        size <<= 1

    if inverse:
        inv_n = 1.0 / float(n)
        for i in range(n):
            re[i] *= inv_n
            im[i] *= inv_n


def rfft_scalar(
    signal: Sequence[float], budget: WorkBudget | None = None
) -> list[float]:
    """Compute forward real-input FFT returning ``2 * (N // 2 + 1)`` floats."""
    n = len(signal)
    if n < 2 or n > MAX_FRAME_SIZE or (n & (n - 1)) != 0:
        raise TimePitchError.dsp_backend_error(
            f"rfft length {n} must be power of two in [2, {MAX_FRAME_SIZE}]"
        )
    re = [0.0] * n
    im = [0.0] * n
    for i, x in enumerate(signal):
        fx = float(x)
        if not math.isfinite(fx):
            raise TimePitchError.dsp_backend_error("non-finite rfft input")
        re[i] = fx
    _radix2_inplace(re, im, False, budget)
    bins = n // 2 + 1
    out = [0.0] * (bins * 2)
    for k in range(bins):
        out[2 * k] = re[k]
        out[2 * k + 1] = im[k]
    return out


def irfft_scalar(
    half_spectrum: Sequence[float],
    output_length: int,
    budget: WorkBudget | None = None,
) -> list[float]:
    """Compute inverse real-input FFT from ``2 * (N // 2 + 1)`` half-spectrum."""
    n = output_length
    if n < 2 or n > MAX_FRAME_SIZE or (n & (n - 1)) != 0:
        raise TimePitchError.dsp_backend_error(
            f"irfft length {n} must be power of two in [2, {MAX_FRAME_SIZE}]"
        )
    bins = n // 2 + 1
    if len(half_spectrum) != bins * 2:
        raise TimePitchError.dsp_backend_error(
            f"irfft half_spectrum length {len(half_spectrum)} != {bins * 2}"
        )
    re = [0.0] * n
    im = [0.0] * n
    for k in range(bins):
        rk = float(half_spectrum[2 * k])
        ik = float(half_spectrum[2 * k + 1])
        if not math.isfinite(rk) or not math.isfinite(ik):
            raise TimePitchError.dsp_backend_error("non-finite irfft input")
        re[k] = rk
        im[k] = ik
    for k in range(1, n // 2):
        dst = n - k
        re[dst] = re[k]
        im[dst] = -im[k]
    _radix2_inplace(re, im, True, budget)
    return re
