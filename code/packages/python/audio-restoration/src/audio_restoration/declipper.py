"""Peak De-Clip (``DeClipper``, ``AUD03``) supporting cubic Hermite and
regularized Least-Squares (LS) dome restoration.
"""

from __future__ import annotations

from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass

from audio_restoration.error import (
    MAX_CLIP_RUN,
    MAX_CLIP_THRESHOLD,
    MIN_CLIP_THRESHOLD,
    RestorationError,
    WorkBudget,
    db_to_linear_clamped,
    finish_output_sample,
    flush_denormal_unchecked,
    validate_finite_range,
    validate_int_no_bool,
    validate_mono_samples_with_budget,
    validate_mutable_sequence_bounds,
    validate_sequence_bounds,
    write_back_inplace,
)


@dataclass(frozen=True, slots=True)
class DeClipperConfig:
    """Configuration for ``DeClipper``."""

    threshold: float = 0.98
    max_clip_run: int = MAX_CLIP_RUN
    gain_headroom_db: float = 0.0
    method: str = "hermite"


def _ls_smooth_dome(
    y0: float,
    y1: float,
    m0: float,
    m1: float,
    run_len: int,
    sign_pos: bool,
    floor_thresh: float,
    base_hi: float,
    budget: WorkBudget,
) -> list[float]:
    """Solve smoothness-minimizing 2nd-difference least-squares dome with anchors.

    Minimizes sum((u_{k+1} - 2 u_k + u_{k-1})^2) subject to fixed boundary
    anchors (y_{-1}=y0-m0, y_0=y0, y_{L+1}=y1, y_{L+2}=y1+m1) via bounded
    Gauss-Seidel relaxation (no recursion, strictly bounded iterations).
    """
    l_span = float(run_len + 1)
    u = [
        y0 + (y1 - y0) * float(k + 1) / l_span
        for k in range(run_len)
    ]
    # Extended vector with 2 fixed anchors on each side:
    # ext[0] = y0 - m0, ext[1] = y0, ext[2..2+run_len] = u,
    # ext[2+run_len] = y1, ext[3+run_len] = y1 + m1
    ext = [y0 - m0, y0, *u, y1, y1 + m1]
    iters = min(64, max(16, run_len * 4))
    for _ in range(iters):
        budget.charge(run_len)
        for idx in range(2, 2 + run_len):
            # Minimum biharmonic (second-difference) stencil:
            # 6 u_i = 4(u_{i-1} + u_{i+1}) - (u_{i-2} + u_{i+2})
            val = (
                4.0 * (ext[idx - 1] + ext[idx + 1]) - (ext[idx - 2] + ext[idx + 2])
            ) / 6.0
            if sign_pos:
                val = max(floor_thresh, min(base_hi, val))
            else:
                val = max(-base_hi, min(-floor_thresh, val))
            ext[idx] = val
    return ext[2 : 2 + run_len]


class DeClipper:
    """Bounded cubic Hermite / Least-Squares De-Clipper (``AUD03``)."""

    __slots__ = ("_config", "_post_gain", "_last_repaired_samples")

    def __init__(self, config: DeClipperConfig | None = None) -> None:
        cfg = DeClipperConfig() if config is None else config
        if not isinstance(cfg, DeClipperConfig):
            raise RestorationError.invalid_parameter(
                "config", "must be a DeClipperConfig"
            )
        threshold = validate_finite_range(
            "threshold", cfg.threshold, MIN_CLIP_THRESHOLD, MAX_CLIP_THRESHOLD
        )
        mcr = validate_int_no_bool("max_clip_run", cfg.max_clip_run)
        if mcr < 0:
            raise RestorationError.invalid_parameter("max_clip_run", "must be >= 1")
        if mcr == 0:
            raise RestorationError.zero_dimension("max_clip_run")
        if mcr > MAX_CLIP_RUN:
            raise RestorationError.limit_exceeded(
                "MAX_CLIP_RUN", mcr, MAX_CLIP_RUN
            )
        gain_headroom_db = validate_finite_range(
            "gain_headroom_db", cfg.gain_headroom_db, -24.0, 0.0
        )
        if cfg.method not in ("hermite", "ls"):
            raise RestorationError.invalid_parameter(
                "method", "must be 'hermite' or 'ls'"
            )
        self._config = DeClipperConfig(
            threshold=threshold,
            max_clip_run=mcr,
            gain_headroom_db=gain_headroom_db,
            method=cfg.method,
        )
        self._post_gain = db_to_linear_clamped(gain_headroom_db)
        self._last_repaired_samples = 0

    def config(self) -> DeClipperConfig:
        """Configured parameters."""
        return self._config

    def last_repaired_samples(self) -> int:
        """Number of samples reconstructed during the last successful call."""
        return self._last_repaired_samples

    def clone(self) -> DeClipper:
        """Return a copy for staged execution."""
        copy = DeClipper(self._config)
        copy._last_repaired_samples = self._last_repaired_samples
        return copy

    def process(self, samples: Sequence[float]) -> list[float]:
        """Process a mono slice, returning a de-clipped buffer (atomic on error)."""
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

        thresh = self._config.threshold
        budget.charge(n)
        staged = [flush_denormal_unchecked(float(s)) for s in buf]
        orig_clean = list(staged)
        repaired = 0
        idx = 0

        while idx < n:
            budget.charge(1)
            s = staged[idx]
            if abs(s) < thresh:
                idx += 1
                continue
            sign_pos = s >= 0.0
            start = idx
            while (
                idx < n
                and abs(staged[idx]) >= thresh
                and (staged[idx] >= 0.0) == sign_pos
            ):
                budget.charge(1)
                idx += 1
            end = idx
            run_len = end - start
            if run_len > self._config.max_clip_run or start == 0 or end >= n:
                continue

            y0 = orig_clean[start - 1]
            y1 = orig_clean[end]
            m0 = (
                (y0 - orig_clean[start - 2])
                if (start >= 2 and abs(orig_clean[start - 2]) < thresh)
                else 0.0
            )
            m1 = (
                (orig_clean[end + 1] - y1)
                if (end + 1 < n and abs(orig_clean[end + 1]) < thresh)
                else 0.0
            )

            l_span = float(run_len + 1)
            max_delta = 0.5 * l_span * (abs(m0) + abs(m1))
            run_peak = max([thresh] + [abs(staged[j]) for j in range(start, end)])
            base_hi = max(abs(y0), abs(y1), run_peak) + max_delta

            if self._config.method == "ls":
                dome = _ls_smooth_dome(
                    y0, y1, m0, m1, run_len, sign_pos, thresh, base_hi, budget
                )
                for k, val in enumerate(dome):
                    staged[start + k] = val
                    repaired += 1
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
                    raw = (
                        h00 * y0
                        + h10 * (l_span * m0)
                        + h01 * y1
                        + h11 * (l_span * m1)
                    )
                    orig = staged[start + k]
                    if sign_pos:
                        floor = orig if (m0 > 0.0 and m1 < 0.0) else -base_hi
                        constrained = max(floor, min(base_hi, raw))
                    else:
                        ceil = orig if (m0 < 0.0 and m1 > 0.0) else base_hi
                        constrained = max(-base_hi, min(ceil, raw))
                    staged[start + k] = constrained
                    repaired += 1

        apply_gain = abs(self._post_gain - 1.0) > 1.0e-15
        budget.charge(n)
        final_out = [
            finish_output_sample(
                staged[i] * self._post_gain if apply_gain else staged[i]
            )
            for i in range(n)
        ]
        write_back_inplace(buf, final_out)
        self._last_repaired_samples = repaired
