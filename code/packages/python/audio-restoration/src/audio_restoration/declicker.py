"""De-Click / De-Pop / De-Crackle (``DeClicker``, ``DeCrackle``, ``AUD03``)."""

from __future__ import annotations

import bisect
from collections import deque
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass

from audio_restoration.error import (
    MAX_CLICK_RUN,
    MAX_CLICK_WINDOW,
    RestorationError,
    WorkBudget,
    finish_output_sample,
    flush_denormal_unchecked,
    validate_finite_range,
    validate_int_no_bool,
    validate_mono_samples_with_budget,
    validate_mutable_sequence_bounds,
    validate_sequence_bounds,
    write_back_inplace,
)

MAX_AR_ORDER: int = 8


@dataclass(frozen=True, slots=True)
class DeClickerConfig:
    """Configuration for ``DeClicker``."""

    threshold_sigma: float = 6.0
    mad_floor: float = 1.0e-4
    window_size: int = 15
    max_click_len: int = 64
    interpolation_mode: str = "hermite"


class _SlidingMedianMad:
    """Sorted sliding window backed by ``collections.deque`` (zero O(N^2) pop)."""

    __slots__ = ("_ring", "_sorted", "_capacity")

    def __init__(self, capacity: int) -> None:
        self._ring: deque[float] = deque()
        self._sorted: list[float] = []
        self._capacity = capacity

    def push(self, val: float) -> None:
        """Push ``val``, evicting oldest element in O(W)."""
        if len(self._ring) == self._capacity:
            old = self._ring.popleft()
            idx = bisect.bisect_left(self._sorted, old)
            if idx < len(self._sorted):
                self._sorted.pop(idx)
        self._ring.append(val)
        bisect.insort(self._sorted, val)

    def median_and_mad(self) -> tuple[float, float]:
        """Compute ``(median, mad)`` in O(W) using two-way outward merge."""
        m = len(self._sorted)
        if m == 0:
            return (0.0, 0.0)
        mid = m // 2
        med = (
            self._sorted[mid]
            if m % 2 == 1
            else 0.5 * (self._sorted[mid - 1] + self._sorted[mid])
        )
        if m % 2 == 1:
            l_idx = mid - 1
            has_l = mid > 0
            r_idx = mid + 1
            picked = 1
        else:
            l_idx = mid - 1
            has_l = True
            r_idx = mid
            picked = 0

        prev_dev = 0.0
        cur_dev = 0.0
        while picked <= mid:
            l_dist = abs(med - self._sorted[l_idx]) if has_l else float("inf")
            r_dist = abs(self._sorted[r_idx] - med) if r_idx < m else float("inf")
            prev_dev = cur_dev
            if l_dist <= r_dist:
                cur_dev = l_dist
                if l_idx == 0:
                    has_l = False
                else:
                    l_idx -= 1
            else:
                cur_dev = r_dist
                r_idx += 1
            picked += 1
        mad = cur_dev if m % 2 == 1 else 0.5 * (prev_dev + cur_dev)
        return (med, mad)


def _median_of(vals: list[float]) -> float:
    s = sorted(vals)
    m = len(s)
    mid = m // 2
    return s[mid] if m % 2 == 1 else 0.5 * (s[mid - 1] + s[mid])


def _fit_ar_levinson(
    context: Sequence[float], order: int, budget: WorkBudget
) -> list[float]:
    """Fit regularized Yule-Walker AR coefficients via Levinson-Durbin (<= 8)."""
    n = len(context)
    p = min(order, max(1, n // 3))
    r = [0.0] * (p + 1)
    for lag in range(p + 1):
        budget.charge(n - lag)
        acc = 0.0
        for i in range(lag, n):
            acc += context[i] * context[i - lag]
        r[lag] = acc
    if r[0] <= 1.0e-18:
        return [0.0] * p
    r[0] *= 1.001

    a = [0.0] * (p + 1)
    e = r[0]
    for k in range(1, p + 1):
        budget.charge(k)
        acc = r[k]
        for j in range(1, k):
            acc -= a[j] * r[k - j]
        refl = max(-0.95, min(0.95, acc / e)) if e > 1.0e-18 else 0.0
        a_next = list(a)
        a_next[k] = refl
        for j in range(1, k):
            a_next[j] = a[j] - refl * a[k - j]
        a = a_next
        e *= max(1.0e-6, 1.0 - refl * refl)
    return a[1:]


def _ar_interpolate_run(
    samples: Sequence[float],
    start: int,
    end: int,
    lo_clamp: float,
    hi_clamp: float,
    budget: WorkBudget,
) -> list[float]:
    """Bidirectional forward/backward AR interpolation across ``[start, end)``."""
    n = len(samples)
    run_len = end - start
    left_ctx = [
        flush_denormal_unchecked(float(samples[i]))
        for i in range(max(0, start - 32), start)
    ]
    right_ctx = [
        flush_denormal_unchecked(float(samples[i]))
        for i in range(end, min(n, end + 32))
    ]
    if len(left_ctx) < 4 or len(right_ctx) < 4:
        y0 = left_ctx[-1]
        y1 = right_ctx[0]
        return [
            y0 + (y1 - y0) * float(k + 1) / float(run_len + 1)
            for k in range(run_len)
        ]

    order = min(MAX_AR_ORDER, len(left_ctx) // 2, len(right_ctx) // 2)
    ar_fwd = _fit_ar_levinson(left_ctx, order, budget)
    ar_bwd = _fit_ar_levinson(list(reversed(right_ctx)), order, budget)

    fwd_hist = list(left_ctx[-order:])
    fwd_pred = [0.0] * run_len
    budget.charge(run_len * order)
    for k in range(run_len):
        val = sum(ar_fwd[j] * fwd_hist[-1 - j] for j in range(len(ar_fwd)))
        val = max(lo_clamp, min(hi_clamp, val))
        fwd_pred[k] = val
        fwd_hist.append(val)

    bwd_hist = list(reversed(right_ctx[:order]))
    bwd_pred = [0.0] * run_len
    budget.charge(run_len * order)
    for k in range(run_len):
        val = sum(ar_bwd[j] * bwd_hist[-1 - j] for j in range(len(ar_bwd)))
        val = max(lo_clamp, min(hi_clamp, val))
        bwd_pred[run_len - 1 - k] = val
        bwd_hist.append(val)

    out = [0.0] * run_len
    for k in range(run_len):
        w = float(k + 1) / float(run_len + 1)
        out[k] = (1.0 - w) * fwd_pred[k] + w * bwd_pred[k]
    return out


class DeClicker:
    """Sliding-window ``O(N)`` De-Click / De-Pop processor (``AUD03``)."""

    __slots__ = ("_config", "_last_repaired_samples")

    def __init__(self, config: DeClickerConfig | None = None) -> None:
        cfg = DeClickerConfig() if config is None else config
        if not isinstance(cfg, DeClickerConfig):
            raise RestorationError.invalid_parameter(
                "config", "must be a DeClickerConfig"
            )
        threshold_sigma = validate_finite_range(
            "threshold_sigma", cfg.threshold_sigma, 2.0, 30.0
        )
        mad_floor = validate_finite_range("mad_floor", cfg.mad_floor, 1.0e-7, 0.1)
        ws = validate_int_no_bool("window_size", cfg.window_size)
        if ws < 0:
            raise RestorationError.invalid_parameter("window_size", "must be >= 5")
        if ws == 0:
            raise RestorationError.zero_dimension("window_size")
        if ws < 5:
            raise RestorationError.invalid_parameter(
                "window_size", f"window_size {ws} must be at least 5"
            )
        if ws > MAX_CLICK_WINDOW:
            raise RestorationError.limit_exceeded(
                "MAX_CLICK_WINDOW", ws, MAX_CLICK_WINDOW
            )
        if ws % 2 == 0:
            raise RestorationError.invalid_parameter(
                "window_size", f"window_size must be odd, got {ws}"
            )
        mcl = validate_int_no_bool("max_click_len", cfg.max_click_len)
        if mcl < 0:
            raise RestorationError.invalid_parameter("max_click_len", "must be >= 1")
        if mcl == 0:
            raise RestorationError.zero_dimension("max_click_len")
        if mcl > MAX_CLICK_RUN:
            raise RestorationError.limit_exceeded(
                "MAX_CLICK_RUN", mcl, MAX_CLICK_RUN
            )
        if cfg.interpolation_mode not in ("hermite", "ar"):
            raise RestorationError.invalid_parameter(
                "interpolation_mode", "must be 'hermite' or 'ar'"
            )

        self._config = DeClickerConfig(
            threshold_sigma=threshold_sigma,
            mad_floor=mad_floor,
            window_size=ws,
            max_click_len=mcl,
            interpolation_mode=cfg.interpolation_mode,
        )
        self._last_repaired_samples = 0

    def config(self) -> DeClickerConfig:
        """Configured parameters."""
        return self._config

    def last_repaired_samples(self) -> int:
        """Number of samples repaired during the most recent call."""
        return self._last_repaired_samples

    def clone(self) -> DeClicker:
        """Return a copy for staged execution."""
        copy = DeClicker(self._config)
        copy._last_repaired_samples = self._last_repaired_samples
        return copy

    def process(self, samples: Sequence[float]) -> list[float]:
        """Process a mono slice, returning a de-clicked buffer."""
        seq = validate_sequence_bounds(samples, "sample")
        out = list(seq)
        budget = WorkBudget()
        self.process_with_budget(out, budget)
        return out

    def process_inplace(self, samples: MutableSequence[float]) -> None:
        """Process a mono slice in-place atomically."""
        buf = validate_mutable_sequence_bounds(samples, "sample")
        budget = WorkBudget()
        self.process_with_budget(buf, budget)

    def process_with_budget(
        self, samples: MutableSequence[float], budget: WorkBudget
    ) -> None:
        """Process a mono slice in-place charging ``budget``."""
        buf = validate_mutable_sequence_bounds(samples, "sample")
        validate_mono_samples_with_budget(buf, "sample", budget)
        n = len(buf)
        if n == 0:
            self._last_repaired_samples = 0
            return
        if n < 5:
            staged = []
            for raw in buf:
                budget.charge(1)
                staged.append(flush_denormal_unchecked(float(raw)))
            write_back_inplace(buf, staged)
            self._last_repaired_samples = 0
            return

        w = self._config.window_size
        half = w // 2
        eff_w = min(w, n)
        win_d = _SlidingMedianMad(eff_w)

        def _diff_at(idx: int) -> float:
            if idx == 0:
                return flush_denormal_unchecked(
                    float(samples[1])
                ) - flush_denormal_unchecked(float(samples[0]))
            return flush_denormal_unchecked(
                float(samples[idx])
            ) - flush_denormal_unchecked(float(samples[idx - 1]))

        for j in range(eff_w):
            budget.charge(1)
            win_d.push(_diff_at(j))

        budget.charge(n)
        flagged = [False] * n
        clean = [flush_denormal_unchecked(float(s)) for s in samples]

        for i in range(n):
            if n <= w or i <= half:
                lo, hi = 0, eff_w - 1
            elif i + half < n:
                hi = i + half
                win_d.push(_diff_at(hi))
                lo = i - half
            else:
                lo, hi = n - eff_w, n - 1

            slope, _ = win_d.median_and_mad()
            m = hi - lo + 1
            budget.charge(m)
            detrended = [clean[j] - slope * float(j - i) for j in range(lo, hi + 1)]
            med = _median_of(detrended)
            mad = _median_of([abs(v - med) for v in detrended])
            scale = 1.4826 * mad + self._config.mad_floor
            if abs(clean[i] - med) > self._config.threshold_sigma * scale:
                flagged[i] = True

        staged = list(clean)
        repaired_count = 0
        idx = 0
        while idx < n:
            budget.charge(1)
            if not flagged[idx]:
                idx += 1
                continue
            start = idx
            while idx < n and flagged[idx]:
                budget.charge(1)
                idx += 1
            end = idx
            run_len = end - start
            if run_len > self._config.max_click_len:
                continue

            if start > 0 and end < n:
                y0 = clean[start - 1]
                y1 = clean[end]
                m0 = (
                    (y0 - clean[start - 2])
                    if (start >= 2 and not flagged[start - 2])
                    else 0.0
                )
                m1 = (
                    (clean[end + 1] - y1)
                    if (end + 1 < n and not flagged[end + 1])
                    else 0.0
                )
                l_span = float(run_len + 1)
                margin = 0.5 * abs(y1 - y0) + max(abs(m0), abs(m1))
                lo_clamp = min(y0, y1) - margin
                hi_clamp = max(y0, y1) + margin

                if self._config.interpolation_mode == "ar":
                    vals = _ar_interpolate_run(
                        clean, start, end, lo_clamp, hi_clamp, budget
                    )
                    for k, val in enumerate(vals):
                        staged[start + k] = finish_output_sample(val)
                        repaired_count += 1
                else:
                    for k in range(run_len):
                        budget.charge(1)
                        t = float(k + 1) / l_span
                        t2 = t * t
                        t3 = t2 * t
                        h00 = 2.0 * t3 - 3.0 * t2 + 1.0
                        h10 = t3 - 2.0 * t2 + t
                        h01 = -2.0 * t3 + 3.0 * t2
                        h11 = t3 - t2
                        raw_v = (
                            h00 * y0
                            + h10 * (l_span * m0)
                            + h01 * y1
                            + h11 * (l_span * m1)
                        )
                        val = max(lo_clamp, min(hi_clamp, raw_v))
                        staged[start + k] = finish_output_sample(val)
                        repaired_count += 1
            elif end < n:
                anchor = finish_output_sample(clean[end])
                budget.charge(run_len)
                for k in range(start, end):
                    staged[k] = anchor
                    repaired_count += 1
            elif start > 0:
                anchor = finish_output_sample(clean[start - 1])
                budget.charge(run_len)
                for k in range(start, end):
                    staged[k] = anchor
                    repaired_count += 1

        write_back_inplace(buf, staged)
        self._last_repaired_samples = repaired_count


@dataclass(frozen=True, slots=True)
class DeCrackleConfig:
    """Configuration for ``DeCrackle`` (dense micro-impulse removal)."""

    threshold_sigma: float = 4.0
    mad_floor: float = 1.0e-4
    window_size: int = 9
    max_crackle_len: int = 3


class DeCrackle:
    """Specialized short-run AR/median impulse suppressor for vinyl crackle."""

    __slots__ = ("_inner",)

    def __init__(self, config: DeCrackleConfig | None = None) -> None:
        cfg = DeCrackleConfig() if config is None else config
        if not isinstance(cfg, DeCrackleConfig):
            raise RestorationError.invalid_parameter(
                "config", "must be a DeCrackleConfig"
            )
        mcl = validate_int_no_bool("max_crackle_len", cfg.max_crackle_len)
        if mcl < 1 or mcl > 8:
            raise RestorationError.invalid_parameter(
                "max_crackle_len", f"{mcl} out of [1, 8]"
            )
        self._inner = DeClicker(
            DeClickerConfig(
                threshold_sigma=cfg.threshold_sigma,
                mad_floor=cfg.mad_floor,
                window_size=cfg.window_size,
                max_click_len=mcl,
                interpolation_mode="ar",
            )
        )

    def last_repaired_samples(self) -> int:
        """Number of crackle samples repaired during the last call."""
        return self._inner.last_repaired_samples()

    def process(self, samples: Sequence[float]) -> list[float]:
        """Process a mono slice, suppressing micro-impulses."""
        return self._inner.process(samples)
