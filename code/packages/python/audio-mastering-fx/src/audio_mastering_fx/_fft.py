"""Self-contained iterative radix-2 real-input FFT/IFFT for ``audio_mastering_fx``.

Supports power-of-two lengths ``N`` up to ``2 * MAX_CONVOLVER_BLOCK_SIZE = 8192``
with zero external dependencies, zero recursion (**CWE-674**), and optional
``WorkBudget`` charging (**CWE-400**).
"""

from __future__ import annotations

import math
from collections.abc import Sequence

from audio_mastering_fx.error import (
    MAX_FFT_SIZE,
    MasteringError,
    WorkBudget,
    validate_int_no_bool,
)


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


def _radix2_inplace(
    re: list[float], im: list[float], inverse: bool, budget: WorkBudget | None
) -> None:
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
    if isinstance(signal, (str, bytes, bytearray, memoryview)) or not isinstance(
        signal, Sequence
    ):
        raise MasteringError.shape_mismatch("rfft signal must be a float sequence")
    n = len(signal)
    if n < 2 or n > MAX_FFT_SIZE or (n & (n - 1)) != 0:
        raise MasteringError.out_of_range(
            "fft_size",
            f"rfft length {n} must be a power of two in [2, {MAX_FFT_SIZE}]",
        )
    re = [0.0] * n
    im = [0.0] * n
    for i, x in enumerate(signal):
        if isinstance(x, bool) or not isinstance(x, int | float):
            raise MasteringError.non_finite_input("signal")
        fx = float(x)
        if not math.isfinite(fx):
            raise MasteringError.non_finite_input("signal")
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
    if isinstance(
        half_spectrum, (str, bytes, bytearray, memoryview)
    ) or not isinstance(half_spectrum, Sequence):
        raise MasteringError.shape_mismatch(
            "irfft half_spectrum must be a float sequence"
        )
    n = validate_int_no_bool("output_length", output_length)
    if n < 2 or n > MAX_FFT_SIZE or (n & (n - 1)) != 0:
        raise MasteringError.out_of_range(
            "fft_size",
            f"irfft length {n} must be a power of two in [2, {MAX_FFT_SIZE}]",
        )
    bins = n // 2 + 1
    if len(half_spectrum) != bins * 2:
        raise MasteringError.shape_mismatch(
            f"irfft half_spectrum length {len(half_spectrum)} != {bins * 2}"
        )
    re = [0.0] * n
    im = [0.0] * n
    for k in range(bins):
        raw_r = half_spectrum[2 * k]
        raw_i = half_spectrum[2 * k + 1]
        if (
            isinstance(raw_r, bool)
            or isinstance(raw_i, bool)
            or not isinstance(raw_r, int | float)
            or not isinstance(raw_i, int | float)
        ):
            raise MasteringError.non_finite_output()
        rk = float(raw_r)
        ik = float(raw_i)
        if not math.isfinite(rk) or not math.isfinite(ik):
            raise MasteringError.non_finite_output()
        re[k] = rk
        im[k] = ik
    for k in range(1, n // 2):
        dst = n - k
        re[dst] = re[k]
        im[dst] = -im[k]
    _radix2_inplace(re, im, True, budget)
    return re
