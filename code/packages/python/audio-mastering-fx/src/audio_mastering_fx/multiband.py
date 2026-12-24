"""4-Band Linkwitz-Riley (LR4) Multiband Compressor and 4x True-Peak Lookahead
Brickwall Limiter (``AUD05``).

Phase-Aligned 4-Band LR4 Crossover Topology
------------------------------------------
Each crossover frequency ``f_c`` is realized as a 4th-order Linkwitz-Riley
(``LP_2^2``, ``HP_2^2``) pair constructed from cascaded 2nd-order Butterworth
DFII-T biquads (``Q = 1/sqrt(2)``). Because ``LP_4(z) + HP_4(z) = A_c(z)`` is
an exact 2nd-order discrete all-pass sharing the Butterworth denominator,
splitting at ``f_1`` first and compensating each branch with the opposite
outer crossover's all-pass yields::

    input ──► LP4(f1) ──► AP(f2) ──┬──► LP4(f0) ──► Band 0 (Low)
          │                        └──► HP4(f0) ──► Band 1 (Mid1)
          └──► HP4(f1) ──► AP(f0) ──┬──► LP4(f2) ──► Band 2 (Mid2)
                                    └──► HP4(f2) ──► Band 3 (High)

Summing all 4 bands produces ``A_0(z) * A_1(z) * A_2(z)``, an exact all-pass
response with ``|H_sum(e^{jw})| == 1.0`` across ``[0, Nyquist]``.

4x Polyphase True-Peak Lookahead Brickwall Limiter
------------------------------------------------
The self-contained ``LookaheadLimiter`` enforces strict brickwall ceiling
compliance across both sample peaks and 4x ITU-R BS.1770-4 polyphase
interpolated inter-sample peaks using a monotonic ``collections.deque``
lookahead window and closed-form boundary constraint solver.
"""

from __future__ import annotations

import math
from collections import deque
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass

from audio_mastering_fx.error import (
    MAX_WORK_BUDGET,
    MIN_GAIN_DB,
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
    validate_int_no_bool,
    validate_mutable_block_samples,
    validate_mutable_block_shape,
    validate_positive_nonzero,
    validate_range,
    validate_readonly_block_samples,
    validate_readonly_block_shape,
    validate_sample_rate,
    verify_biquad_poles,
    write_back_block_inplace,
)

NUM_MULTIBAND_BANDS: int = 4
MIN_CROSSOVER_HZ: float = 20.0
MAX_CROSSOVER_NYQUIST_RATIO: float = 0.45
MIN_BAND_RATIO: float = 1.0
MAX_BAND_RATIO: float = 20.0
MIN_THRESHOLD_DB: float = -120.0
MAX_THRESHOLD_DB: float = 24.0
MAX_ATTACK_MS: float = 5_000.0
MAX_RELEASE_MS: float = 10_000.0
MIN_MAKEUP_DB: float = -36.0
MAX_MAKEUP_DB: float = 36.0
MAX_KNEE_DB: float = 48.0
MIN_CEILING_DB: float = -60.0
MAX_CEILING_DB: float = 0.0
MAX_LIMITER_LOOKAHEAD_MS: float = 50.0
_LIMITER_CHUNK_FRAMES: int = 65_536
_SQRT_2: float = math.sqrt(2.0)

TRUE_PEAK_PHASES: tuple[tuple[float, float, float, float], ...] = (
    (-0.0703125, 0.8671875, 0.2265625, -0.0234375),
    (-0.0625, 0.5625, 0.5625, -0.0625),
    (-0.0234375, 0.2265625, 0.8671875, -0.0703125),
)


def _eval_polyphase_window_saturating(
    w0: float, w1: float, w2: float, w3: float
) -> float:
    scale = max(abs(w0), abs(w1), abs(w2), abs(w3))
    if scale == 0.0:
        return 0.0
    denom = scale if scale > 1.0e150 else 1.0
    x0 = w0 / denom
    x1 = w1 / denom
    x2 = w2 / denom
    x3 = w3 / denom
    peak = 0.0
    for c0, c1, c2, c3 in TRUE_PEAK_PHASES:
        interp = (c0 * x0 + c1 * x1 + c2 * x2 + c3 * x3) * denom
        ia = abs(interp) if math.isfinite(interp) else float("inf")
        if ia > peak:
            peak = ia
    return peak


def measure_true_peak(channels: Sequence[Sequence[float]]) -> float:
    """Measure exact 4x polyphase true-peak amplitude across channels."""
    ch_count, frames = validate_readonly_block_shape(None, None, channels)
    validate_readonly_block_samples(channels)
    peak = 0.0
    for ch_idx in range(ch_count):
        ch = channels[ch_idx]
        for s in ch:
            a = abs(flush_denormal_unchecked(float(s)))
            if a > peak:
                peak = a
        if frames >= 2:
            for i in range(frames):
                s0 = 0.0 if i == 0 else float(ch[i - 1])
                s1 = float(ch[i])
                s2 = float(ch[i + 1]) if i + 1 < frames else 0.0
                s3 = float(ch[i + 2]) if i + 2 < frames else 0.0
                tp = _eval_polyphase_window_saturating(s0, s1, s2, s3)
                if tp > peak:
                    peak = tp
    return flush_denormal_unchecked(peak)


def _push_sliding_min(
    window: deque[tuple[int, float]],
    sample_idx: int,
    lookahead_frames: int,
    req_gain: float,
) -> float:
    if lookahead_frames == 0:
        return req_gain
    while window and window[-1][1] >= req_gain:
        window.pop()
    window.append((sample_idx, req_gain))
    start = max(0, sample_idx - lookahead_frames)
    while window and window[0][0] < start:
        window.popleft()
    return window[0][1] if window else 1.0


def _update_limiter_envelope(
    envelope: float, target_gain: float, release_coeff: float
) -> float:
    if target_gain <= envelope:
        next_env = target_gain
    else:
        next_env = min(1.0, target_gain + release_coeff * (envelope - target_gain))
    return max(0.0, min(1.0, next_env))


def _constrain_true_peak_gain(a: float, b: float, ceiling: float) -> float:
    if b == 0.0:
        return 1.0
    if abs(a) > ceiling:
        return 0.0
    raw = (ceiling - a) / b if b > 0.0 else (-ceiling - a) / b
    if math.isfinite(raw):
        return max(0.0, min(1.0, raw))
    return 1.0


def _closed_form_channel_gain(
    u: float,
    out_hist: list[float],
    ceiling: float,
    frame_idx: int,
    initial_gain: float,
) -> float:
    abs_u = abs(u)
    if abs_u == 0.0:
        return initial_gain
    g = min(initial_gain, max(0.0, min(1.0, ceiling / abs_u)))
    h0, h1, h2 = out_hist[0], out_hist[1], out_hist[2]
    for c0, c1, c2, c3 in TRUE_PEAK_PHASES:
        g = min(
            g,
            _constrain_true_peak_gain(
                c0 * h0 + c1 * h1 + c2 * h2, c3 * u, ceiling
            ),
        )
        g = min(
            g,
            _constrain_true_peak_gain(c0 * h1 + c1 * h2, c2 * u, ceiling),
        )
        g = min(g, _constrain_true_peak_gain(c0 * h2, c1 * u, ceiling))
        if frame_idx == 1:
            g = min(g, _constrain_true_peak_gain(c1 * h2, c2 * u, ceiling))
        elif frame_idx == 2:
            g = min(
                g,
                _constrain_true_peak_gain(c1 * h1 + c2 * h2, c3 * u, ceiling),
            )
    return max(0.0, min(1.0, g))


@dataclass(frozen=True, slots=True)
class LookaheadLimiterConfig:
    """Configuration for ``LookaheadLimiter``."""

    ceiling_db: float = -1.0
    lookahead_ms: float = 5.0
    release_ms: float = 50.0
    link_channels: bool = True


@dataclass(frozen=True, slots=True)
class LimiterTelemetry:
    """Telemetry returned by ``LookaheadLimiter.process_block``."""

    input_true_peak: float
    output_peak: float
    min_gain_applied: float
    limited_samples: int

    def __post_init__(self) -> None:
        object.__setattr__(
            self,
            "input_true_peak",
            validate_finite("input_true_peak", self.input_true_peak),
        )
        object.__setattr__(
            self, "output_peak", validate_finite("output_peak", self.output_peak)
        )
        object.__setattr__(
            self,
            "min_gain_applied",
            validate_finite("min_gain_applied", self.min_gain_applied),
        )
        ls = validate_int_no_bool("limited_samples", self.limited_samples)
        if ls < 0:
            raise MasteringError.out_of_range("limited_samples", "must be >= 0")


def _validate_limiter_config(
    sr: float, config: object
) -> tuple[LookaheadLimiterConfig, float, int, float]:
    if not isinstance(config, LookaheadLimiterConfig):
        raise MasteringError.out_of_range(
            "config", "must be a LookaheadLimiterConfig"
        )
    if not isinstance(config.link_channels, bool):
        raise MasteringError.out_of_range(
            "link_channels", "must be a bool"
        )
    ceiling_db = validate_range(
        "ceiling_db", config.ceiling_db, MIN_CEILING_DB, MAX_CEILING_DB
    )
    lookahead_ms = validate_range(
        "lookahead_ms", config.lookahead_ms, 0.0, MAX_LIMITER_LOOKAHEAD_MS
    )
    release_ms = validate_range(
        "release_ms", config.release_ms, 0.0, MAX_RELEASE_MS
    )
    ceiling_linear = db_to_linear(ceiling_db)
    if not (0.0 < ceiling_linear <= 1.0):
        raise MasteringError.out_of_range(
            "ceiling_db", f"linear ceiling {ceiling_linear} out of (0.0, 1.0]"
        )
    lookahead_frames = ms_to_samples(
        "lookahead_ms", lookahead_ms, MAX_LIMITER_LOOKAHEAD_MS, sr
    )
    release_coeff = time_constant_coeff(release_ms, sr)
    clean_cfg = LookaheadLimiterConfig(
        ceiling_db=ceiling_db,
        lookahead_ms=lookahead_ms,
        release_ms=release_ms,
        link_channels=config.link_channels,
    )
    return clean_cfg, ceiling_linear, lookahead_frames, release_coeff


class LookaheadLimiter:
    """Self-contained 4x true-peak brickwall lookahead limiter (``AUD05``)."""

    __slots__ = (
        "_sample_rate_hz",
        "_channels",
        "_config",
        "_ceiling_linear",
        "_lookahead_frames",
        "_release_coeff",
        "_delay_lines",
        "_delay_pos",
        "_in_tp_hist",
        "_out_tp_hist",
        "_gain_windows",
        "_gain_envelopes",
        "_sample_counter",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        config: LookaheadLimiterConfig | None = None,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        cfg_in = LookaheadLimiterConfig() if config is None else config
        clean_cfg, ceil_lin, la_frames, rel_coeff = _validate_limiter_config(
            sr, cfg_in
        )
        window_slots = 1 if clean_cfg.link_channels else ch
        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._config: LookaheadLimiterConfig = clean_cfg
        self._ceiling_linear: float = ceil_lin
        self._lookahead_frames: int = la_frames
        self._release_coeff: float = rel_coeff
        self._delay_lines: list[list[float]] = (
            [[0.0] * la_frames for _ in range(ch)] if la_frames > 0 else []
        )
        self._delay_pos: int = 0
        self._in_tp_hist: list[list[float]] = [[0.0, 0.0, 0.0] for _ in range(ch)]
        self._out_tp_hist: list[list[float]] = [[0.0, 0.0, 0.0] for _ in range(ch)]
        self._gain_windows: list[deque[tuple[int, float]]] = [
            deque() for _ in range(window_slots)
        ]
        self._gain_envelopes: list[float] = [1.0] * window_slots
        self._sample_counter: int = 0

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def ceiling_linear(self) -> float:
        """Linear ceiling amplitude in ``(0.0, 1.0]``."""
        return self._ceiling_linear

    def lookahead_frames(self) -> int:
        """Lookahead delay in sample frames."""
        return self._lookahead_frames

    def config(self) -> LookaheadLimiterConfig:
        """Current validated limiter configuration."""
        return self._config

    def clone(self) -> LookaheadLimiter:
        """Return a deep independent copy of this limiter."""
        copy = LookaheadLimiter(self._sample_rate_hz, self._channels, self._config)
        copy._delay_lines = [list(line) for line in self._delay_lines]
        copy._delay_pos = self._delay_pos
        copy._in_tp_hist = [list(h) for h in self._in_tp_hist]
        copy._out_tp_hist = [list(h) for h in self._out_tp_hist]
        copy._gain_windows = [deque(w) for w in self._gain_windows]
        copy._gain_envelopes = list(self._gain_envelopes)
        copy._sample_counter = self._sample_counter
        return copy

    def reset(self) -> None:
        """Reset delay lines, polyphase history, and gain envelopes."""
        for line in self._delay_lines:
            for i in range(len(line)):
                line[i] = 0.0
        self._delay_pos = 0
        for h in self._in_tp_hist:
            h[0] = 0.0
            h[1] = 0.0
            h[2] = 0.0
        for h in self._out_tp_hist:
            h[0] = 0.0
            h[1] = 0.0
            h[2] = 0.0
        for w in self._gain_windows:
            w.clear()
        for i in range(len(self._gain_envelopes)):
            self._gain_envelopes[i] = 1.0
        self._sample_counter = 0

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, LookaheadLimiter):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._config == other._config
            and self._delay_lines == other._delay_lines
            and self._delay_pos == other._delay_pos
            and self._in_tp_hist == other._in_tp_hist
            and self._out_tp_hist == other._out_tp_hist
            and self._gain_windows == other._gain_windows
            and self._gain_envelopes == other._gain_envelopes
            and self._sample_counter == other._sample_counter
        )

    def process_block(
        self, channels: Sequence[MutableSequence[float]]
    ) -> LimiterTelemetry:
        """Process planar audio slices in-place through the brickwall limiter."""
        budget = WorkBudget.default_max()
        return self.process_block_with_budget(channels, budget)

    def process_block_with_budget(
        self,
        channels: Sequence[MutableSequence[float]],
        budget: WorkBudget,
    ) -> LimiterTelemetry:
        """Process planar audio slices in-place against an explicit ``WorkBudget``."""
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
            [flush_denormal_unchecked(float(x)) for x in ch] for ch in channels
        ]
        tel = trial._process_staged(staged_out, frames, budget)
        write_back_block_inplace(channels, staged_out)

        self._delay_lines = trial._delay_lines
        self._delay_pos = trial._delay_pos
        self._in_tp_hist = trial._in_tp_hist
        self._out_tp_hist = trial._out_tp_hist
        self._gain_windows = trial._gain_windows
        self._gain_envelopes = trial._gain_envelopes
        self._sample_counter = trial._sample_counter
        return tel

    def _process_staged(
        self,
        channels: list[list[float]],
        frames: int,
        budget: WorkBudget | None = None,
    ) -> LimiterTelemetry:
        input_true_peak = 0.0
        output_peak = 0.0
        min_gain_applied = 1.0
        limited_samples = 0
        ceiling = self._ceiling_linear
        num_ch = self._channels
        la_frames = self._lookahead_frames
        linked = self._config.link_channels
        ch_tp = [0.0] * num_ch
        out_samples = [0.0] * num_ch

        for f in range(frames):
            if budget is not None:
                budget.charge(num_ch)
            frame_tp = 0.0
            for ch in range(num_ch):
                s = flush_denormal_unchecked(channels[ch][f])
                hist = self._in_tp_hist[ch]
                h0, h1, h2 = hist[0], hist[1], hist[2]
                tp = abs(s)
                tp = max(tp, _eval_polyphase_window_saturating(h0, h1, h2, s))
                tp = max(tp, _eval_polyphase_window_saturating(h1, h2, s, 0.0))
                if f == 1:
                    tp = max(tp, _eval_polyphase_window_saturating(0.0, h2, s, 0.0))
                elif f == 2:
                    tp = max(tp, _eval_polyphase_window_saturating(0.0, h1, h2, s))
                hist[0], hist[1], hist[2] = h1, h2, s
                ch_tp[ch] = tp
                if tp > frame_tp:
                    frame_tp = tp

            if frame_tp > input_true_peak:
                input_true_peak = frame_tp

            for ch in range(num_ch):
                in_s = flush_denormal_unchecked(channels[ch][f])
                if la_frames > 0:
                    line = self._delay_lines[ch]
                    delayed = line[self._delay_pos]
                    line[self._delay_pos] = in_s
                    out_samples[ch] = delayed
                else:
                    out_samples[ch] = in_s

            if linked:
                req_gain = (
                    max(0.0, min(1.0, ceiling / frame_tp))
                    if frame_tp > ceiling
                    else 1.0
                )
                target_gain = _push_sliding_min(
                    self._gain_windows[0],
                    self._sample_counter,
                    la_frames,
                    req_gain,
                )
                env = _update_limiter_envelope(
                    self._gain_envelopes[0], target_gain, self._release_coeff
                )
                self._gain_envelopes[0] = env

                g_frame = env
                for ch in range(num_ch):
                    g_frame = min(
                        g_frame,
                        _closed_form_channel_gain(
                            out_samples[ch],
                            self._out_tp_hist[ch],
                            ceiling,
                            f,
                            g_frame,
                        ),
                    )
                g_frame = max(0.0, min(1.0, g_frame))
                if g_frame < min_gain_applied:
                    min_gain_applied = g_frame

                for ch in range(num_ch):
                    u = out_samples[ch]
                    if g_frame < 1.0 and abs(u) > 0.0:
                        limited_samples += 1
                    scaled = max(-ceiling, min(ceiling, u * g_frame))
                    clean = flush_denormal_unchecked(scaled)
                    channels[ch][f] = clean
                    oh = self._out_tp_hist[ch]
                    oh[0], oh[1], oh[2] = oh[1], oh[2], clean
                    a = abs(clean)
                    if a > output_peak:
                        output_peak = a
            else:
                for ch in range(num_ch):
                    u = out_samples[ch]
                    req_gain = (
                        max(0.0, min(1.0, ceiling / ch_tp[ch]))
                        if ch_tp[ch] > ceiling
                        else 1.0
                    )
                    target_gain = _push_sliding_min(
                        self._gain_windows[ch],
                        self._sample_counter,
                        la_frames,
                        req_gain,
                    )
                    env = _update_limiter_envelope(
                        self._gain_envelopes[ch], target_gain, self._release_coeff
                    )
                    self._gain_envelopes[ch] = env
                    g_ch = _closed_form_channel_gain(
                        u, self._out_tp_hist[ch], ceiling, f, env
                    )
                    g_ch = max(0.0, min(1.0, g_ch))
                    if g_ch < min_gain_applied:
                        min_gain_applied = g_ch
                    if g_ch < 1.0 and abs(u) > 0.0:
                        limited_samples += 1
                    scaled = max(-ceiling, min(ceiling, u * g_ch))
                    clean = flush_denormal_unchecked(scaled)
                    channels[ch][f] = clean
                    oh = self._out_tp_hist[ch]
                    oh[0], oh[1], oh[2] = oh[1], oh[2], clean
                    a = abs(clean)
                    if a > output_peak:
                        output_peak = a

            if la_frames > 0:
                self._delay_pos = (self._delay_pos + 1) % la_frames
            self._sample_counter += 1

        return LimiterTelemetry(
            input_true_peak=flush_denormal_unchecked(input_true_peak),
            output_peak=flush_denormal_unchecked(output_peak),
            min_gain_applied=flush_denormal_unchecked(min_gain_applied),
            limited_samples=limited_samples,
        )


def design_butterworth_trio(
    sample_rate_hz: float, freq_hz: float
) -> tuple[BiquadCoeffs, BiquadCoeffs, BiquadCoeffs]:
    """Design Butterworth 2nd-order LP/HP/AP sharing Jury-checked poles."""
    k = math.tan(math.pi * freq_hz / sample_rate_hz)
    if not math.isfinite(k) or k <= 0.0:
        raise MasteringError.unstable_filter(
            "non-positive bilinear pre-warp tangent"
        )
    k2 = k * k
    sqrt2_k = _SQRT_2 * k
    a0 = 1.0 + sqrt2_k + k2
    if not math.isfinite(a0) or a0 == 0.0:
        raise MasteringError.zero_division("a0")
    inv_a0 = 1.0 / a0
    a1 = 2.0 * (k2 - 1.0) * inv_a0
    a2 = (1.0 - sqrt2_k + k2) * inv_a0
    max_pole_radius = verify_biquad_poles(a1, a2)

    lp = BiquadCoeffs(
        b0=k2 * inv_a0,
        b1=2.0 * k2 * inv_a0,
        b2=k2 * inv_a0,
        a1=a1,
        a2=a2,
        max_pole_radius=max_pole_radius,
    )
    hp = BiquadCoeffs(
        b0=inv_a0,
        b1=-2.0 * inv_a0,
        b2=inv_a0,
        a1=a1,
        a2=a2,
        max_pole_radius=max_pole_radius,
    )
    ap = BiquadCoeffs(
        b0=a2,
        b1=a1,
        b2=1.0,
        a1=a1,
        a2=a2,
        max_pole_radius=max_pole_radius,
    )
    return lp, hp, ap


class _Lr4ChannelState:
    __slots__ = (
        "lp_f1",
        "hp_f1",
        "ap_f2",
        "ap_f0",
        "lp_f0",
        "hp_f0",
        "lp_f2",
        "hp_f2",
    )

    def __init__(self) -> None:
        self.lp_f1 = (BiquadState(), BiquadState())
        self.hp_f1 = (BiquadState(), BiquadState())
        self.ap_f2 = BiquadState()
        self.ap_f0 = BiquadState()
        self.lp_f0 = (BiquadState(), BiquadState())
        self.hp_f0 = (BiquadState(), BiquadState())
        self.lp_f2 = (BiquadState(), BiquadState())
        self.hp_f2 = (BiquadState(), BiquadState())

    def reset(self) -> None:
        for pair in (
            self.lp_f1,
            self.hp_f1,
            self.lp_f0,
            self.hp_f0,
            self.lp_f2,
            self.hp_f2,
        ):
            pair[0].reset()
            pair[1].reset()
        self.ap_f2.reset()
        self.ap_f0.reset()

    def clone(self) -> _Lr4ChannelState:
        st = _Lr4ChannelState()
        st.lp_f1 = (self.lp_f1[0].clone(), self.lp_f1[1].clone())
        st.hp_f1 = (self.hp_f1[0].clone(), self.hp_f1[1].clone())
        st.ap_f2 = self.ap_f2.clone()
        st.ap_f0 = self.ap_f0.clone()
        st.lp_f0 = (self.lp_f0[0].clone(), self.lp_f0[1].clone())
        st.hp_f0 = (self.hp_f0[0].clone(), self.hp_f0[1].clone())
        st.lp_f2 = (self.lp_f2[0].clone(), self.lp_f2[1].clone())
        st.hp_f2 = (self.hp_f2[0].clone(), self.hp_f2[1].clone())
        return st

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, _Lr4ChannelState):
            return NotImplemented
        return (
            self.lp_f1 == other.lp_f1
            and self.hp_f1 == other.hp_f1
            and self.ap_f2 == other.ap_f2
            and self.ap_f0 == other.ap_f0
            and self.lp_f0 == other.lp_f0
            and self.hp_f0 == other.hp_f0
            and self.lp_f2 == other.lp_f2
            and self.hp_f2 == other.hp_f2
        )

    def split_4_bands(
        self,
        x: float,
        c0: tuple[BiquadCoeffs, BiquadCoeffs, BiquadCoeffs],
        c1: tuple[BiquadCoeffs, BiquadCoeffs, BiquadCoeffs],
        c2: tuple[BiquadCoeffs, BiquadCoeffs, BiquadCoeffs],
    ) -> tuple[float, float, float, float]:
        low_mid_1 = self.lp_f1[0].process(c1[0], x)
        low_mid_raw = self.lp_f1[1].process(c1[0], low_mid_1)
        low_mid = self.ap_f2.process(c2[2], low_mid_raw)

        mid_high_1 = self.hp_f1[0].process(c1[1], x)
        mid_high_raw = self.hp_f1[1].process(c1[1], mid_high_1)
        mid_high = self.ap_f0.process(c0[2], mid_high_raw)

        b0 = self.lp_f0[1].process(c0[0], self.lp_f0[0].process(c0[0], low_mid))
        b1 = self.hp_f0[1].process(c0[1], self.hp_f0[0].process(c0[1], low_mid))
        b2 = self.lp_f2[1].process(c2[0], self.lp_f2[0].process(c2[0], mid_high))
        b3 = self.hp_f2[1].process(c2[1], self.hp_f2[0].process(c2[1], mid_high))
        return b0, b1, b2, b3


@dataclass(frozen=True, slots=True)
class BandCompressorConfig:
    """Configuration for one frequency band in ``MultibandCompressor``."""

    threshold_db: float = -18.0
    ratio: float = 3.0
    attack_ms: float = 10.0
    release_ms: float = 100.0
    makeup_db: float = 0.0
    knee_db: float = 4.0
    solo: bool = False
    bypass: bool = False


def _default_bands() -> tuple[
    BandCompressorConfig,
    BandCompressorConfig,
    BandCompressorConfig,
    BandCompressorConfig,
]:
    return (
        BandCompressorConfig(),
        BandCompressorConfig(),
        BandCompressorConfig(),
        BandCompressorConfig(),
    )


@dataclass(frozen=True, slots=True)
class MultibandConfig:
    """Complete configuration for ``MultibandCompressor``."""

    crossover_hz: tuple[float, float, float] = (120.0, 1_000.0, 6_000.0)
    bands: tuple[
        BandCompressorConfig,
        BandCompressorConfig,
        BandCompressorConfig,
        BandCompressorConfig,
    ] = _default_bands()
    ceiling_db: float = 0.0
    limiter_lookahead_ms: float = 0.0
    limiter_release_ms: float = 50.0

    def __post_init__(self) -> None:
        if isinstance(
            self.crossover_hz, (str, bytes, bytearray, memoryview)
        ) or not isinstance(self.crossover_hz, Sequence):
            raise MasteringError.shape_mismatch(
                "crossover_hz must be a 3-element sequence"
            )
        if len(self.crossover_hz) != 3:
            raise MasteringError.shape_mismatch(
                "crossover_hz must have 3 frequencies"
            )
        clean_xover = tuple(
            validate_finite("crossover_hz", f) for f in self.crossover_hz
        )
        if isinstance(
            self.bands, (str, bytes, bytearray, memoryview)
        ) or not isinstance(self.bands, Sequence):
            raise MasteringError.shape_mismatch(
                "bands must be a 4-element sequence"
            )
        if len(self.bands) != NUM_MULTIBAND_BANDS:
            raise MasteringError.shape_mismatch(
                "bands must have 4 BandCompressorConfig entries"
            )
        for b in self.bands:
            if not isinstance(b, BandCompressorConfig):
                raise MasteringError.out_of_range(
                    "bands", "each band must be a BandCompressorConfig"
                )
        object.__setattr__(self, "crossover_hz", clean_xover)
        object.__setattr__(self, "bands", tuple(self.bands))
        object.__setattr__(
            self, "ceiling_db", validate_finite("ceiling_db", self.ceiling_db)
        )
        object.__setattr__(
            self,
            "limiter_lookahead_ms",
            validate_finite("limiter_lookahead_ms", self.limiter_lookahead_ms),
        )
        object.__setattr__(
            self,
            "limiter_release_ms",
            validate_finite("limiter_release_ms", self.limiter_release_ms),
        )


@dataclass(frozen=True, slots=True)
class MultibandTelemetry:
    """Telemetry returned by ``MultibandCompressor.process_block``."""

    band_max_gr_db: tuple[float, float, float, float]
    output_peak: float
    limiter_min_gain: float

    def __post_init__(self) -> None:
        if isinstance(
            self.band_max_gr_db, (str, bytes, bytearray, memoryview)
        ) or not isinstance(self.band_max_gr_db, Sequence):
            raise MasteringError.shape_mismatch(
                "band_max_gr_db must be a 4-element sequence"
            )
        if len(self.band_max_gr_db) != NUM_MULTIBAND_BANDS:
            raise MasteringError.shape_mismatch(
                "band_max_gr_db must have 4 entries"
            )
        clean_gr = tuple(
            validate_finite("band_max_gr_db", v) for v in self.band_max_gr_db
        )
        object.__setattr__(self, "band_max_gr_db", clean_gr)
        object.__setattr__(
            self, "output_peak", validate_finite("output_peak", self.output_peak)
        )
        object.__setattr__(
            self,
            "limiter_min_gain",
            validate_finite("limiter_min_gain", self.limiter_min_gain),
        )


class _BandRuntime:
    __slots__ = ("config", "attack_coeff", "release_coeff", "makeup_linear", "gr_db")

    def __init__(
        self,
        config: BandCompressorConfig,
        attack_coeff: float,
        release_coeff: float,
        makeup_linear: float,
        gr_db: float = 0.0,
    ) -> None:
        self.config = config
        self.attack_coeff = attack_coeff
        self.release_coeff = release_coeff
        self.makeup_linear = makeup_linear
        self.gr_db = gr_db

    def clone(self) -> _BandRuntime:
        return _BandRuntime(
            self.config,
            self.attack_coeff,
            self.release_coeff,
            self.makeup_linear,
            self.gr_db,
        )

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, _BandRuntime):
            return NotImplemented
        return (
            self.config == other.config
            and self.attack_coeff == other.attack_coeff
            and self.release_coeff == other.release_coeff
            and self.makeup_linear == other.makeup_linear
            and self.gr_db == other.gr_db
        )


def _compute_soft_knee_gr_db(
    level_db: float, threshold_db: float, ratio: float, knee_db: float
) -> float:
    if ratio <= 1.0 or level_db <= MIN_GAIN_DB:
        return 0.0
    half_knee = 0.5 * knee_db
    slope = 1.0 - (1.0 / ratio)
    diff = level_db - threshold_db
    if knee_db > 0.0 and abs(diff) < half_knee:
        overshoot = diff + half_knee
        out_db = level_db - slope * (overshoot * overshoot) / (2.0 * knee_db)
    elif diff > 0.0:
        out_db = threshold_db + diff / ratio
    else:
        out_db = level_db
    return flush_denormal_unchecked(min(0.0, out_db - level_db))


def _validate_multiband_config(
    sr: float, config: object
) -> tuple[
    MultibandConfig,
    tuple[
        tuple[BiquadCoeffs, BiquadCoeffs, BiquadCoeffs],
        tuple[BiquadCoeffs, BiquadCoeffs, BiquadCoeffs],
        tuple[BiquadCoeffs, BiquadCoeffs, BiquadCoeffs],
    ],
    list[_BandRuntime],
]:
    if not isinstance(config, MultibandConfig):
        raise MasteringError.out_of_range("config", "must be a MultibandConfig")
    if isinstance(
        config.crossover_hz, (str, bytes, bytearray, memoryview)
    ) or not isinstance(config.crossover_hz, Sequence):
        raise MasteringError.shape_mismatch("crossover_hz must be a 3-element sequence")
    if len(config.crossover_hz) != 3:
        raise MasteringError.shape_mismatch("crossover_hz must have 3 frequencies")

    max_hz = MAX_CROSSOVER_NYQUIST_RATIO * sr
    clean_xover: list[float] = []
    prev = 0.0
    for idx, hz in enumerate(config.crossover_hz):
        f = validate_finite("crossover_hz", hz)
        if f < MIN_CROSSOVER_HZ or f > max_hz:
            raise MasteringError.out_of_range(
                "crossover_hz",
                f"crossover[{idx}]={f} Hz must be in [{MIN_CROSSOVER_HZ}, {max_hz}]",
            )
        if idx > 0 and f <= prev:
            raise MasteringError.out_of_range(
                "crossover_hz",
                f"crossover_hz must be strictly ascending ({prev} >= {f})",
            )
        clean_xover.append(f)
        prev = f

    xover_coeffs = (
        design_butterworth_trio(sr, clean_xover[0]),
        design_butterworth_trio(sr, clean_xover[1]),
        design_butterworth_trio(sr, clean_xover[2]),
    )

    if isinstance(
        config.bands, (str, bytes, bytearray, memoryview)
    ) or not isinstance(config.bands, Sequence):
        raise MasteringError.shape_mismatch("bands must be a 4-element sequence")
    if len(config.bands) != NUM_MULTIBAND_BANDS:
        raise MasteringError.shape_mismatch(
            "bands must have 4 BandCompressorConfig entries"
        )

    clean_band_cfgs: list[BandCompressorConfig] = []
    band_runtimes: list[_BandRuntime] = []
    for b in config.bands:
        if not isinstance(b, BandCompressorConfig):
            raise MasteringError.out_of_range(
                "bands", "each band must be a BandCompressorConfig"
            )
        if not isinstance(b.solo, bool) or not isinstance(b.bypass, bool):
            raise MasteringError.out_of_range(
                "bands", "solo and bypass must be booleans"
            )
        threshold_db = validate_range(
            "threshold_db", b.threshold_db, MIN_THRESHOLD_DB, MAX_THRESHOLD_DB
        )
        ratio = validate_positive_nonzero(
            "ratio", b.ratio, MIN_BAND_RATIO, MAX_BAND_RATIO
        )
        attack_ms = validate_positive_nonzero(
            "attack_ms", b.attack_ms, SUBNORMAL_THRESHOLD, MAX_ATTACK_MS
        )
        release_ms = validate_positive_nonzero(
            "release_ms", b.release_ms, SUBNORMAL_THRESHOLD, MAX_RELEASE_MS
        )
        makeup_db = validate_range(
            "makeup_db", b.makeup_db, MIN_MAKEUP_DB, MAX_MAKEUP_DB
        )
        knee_db = validate_range("knee_db", b.knee_db, 0.0, MAX_KNEE_DB)
        cb = BandCompressorConfig(
            threshold_db=threshold_db,
            ratio=ratio,
            attack_ms=attack_ms,
            release_ms=release_ms,
            makeup_db=makeup_db,
            knee_db=knee_db,
            solo=b.solo,
            bypass=b.bypass,
        )
        clean_band_cfgs.append(cb)
        band_runtimes.append(
            _BandRuntime(
                config=cb,
                attack_coeff=time_constant_coeff(attack_ms, sr),
                release_coeff=time_constant_coeff(release_ms, sr),
                makeup_linear=db_to_linear(makeup_db),
                gr_db=0.0,
            )
        )

    ceiling_db = validate_range(
        "ceiling_db", config.ceiling_db, MIN_CEILING_DB, MAX_CEILING_DB
    )
    limiter_lookahead_ms = validate_range(
        "limiter_lookahead_ms",
        config.limiter_lookahead_ms,
        0.0,
        MAX_LIMITER_LOOKAHEAD_MS,
    )
    limiter_release_ms = validate_positive_nonzero(
        "limiter_release_ms",
        config.limiter_release_ms,
        SUBNORMAL_THRESHOLD,
        MAX_RELEASE_MS,
    )
    clean_cfg = MultibandConfig(
        crossover_hz=(clean_xover[0], clean_xover[1], clean_xover[2]),
        bands=(
            clean_band_cfgs[0],
            clean_band_cfgs[1],
            clean_band_cfgs[2],
            clean_band_cfgs[3],
        ),
        ceiling_db=ceiling_db,
        limiter_lookahead_ms=limiter_lookahead_ms,
        limiter_release_ms=limiter_release_ms,
    )
    return clean_cfg, xover_coeffs, band_runtimes


class MultibandCompressor:
    """4-Band LR4 Multiband Compressor with master 4x true-peak limiter (``AUD05``)."""

    __slots__ = (
        "_sample_rate_hz",
        "_channels",
        "_config",
        "_xover_coeffs",
        "_xover_states",
        "_bands",
        "_limiter",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        config: MultibandConfig | None = None,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        cfg_in = MultibandConfig() if config is None else config
        clean_cfg, xover_coeffs, bands = _validate_multiband_config(sr, cfg_in)
        limiter = LookaheadLimiter(
            sr,
            ch,
            LookaheadLimiterConfig(
                ceiling_db=clean_cfg.ceiling_db,
                lookahead_ms=clean_cfg.limiter_lookahead_ms,
                release_ms=clean_cfg.limiter_release_ms,
                link_channels=True,
            ),
        )
        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._config: MultibandConfig = clean_cfg
        self._xover_coeffs = xover_coeffs
        self._xover_states: list[_Lr4ChannelState] = [
            _Lr4ChannelState() for _ in range(ch)
        ]
        self._bands: list[_BandRuntime] = bands
        self._limiter: LookaheadLimiter = limiter

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def config(self) -> MultibandConfig:
        """Current validated configuration."""
        return self._config

    def max_crossover_pole_radius(self) -> float:
        """Maximum discrete pole radius across all LR4 crossover filters (``< 1.0``)."""
        max_r = 0.0
        for trio in self._xover_coeffs:
            max_r = max(
                max_r,
                trio[0].max_pole_radius,
                trio[1].max_pole_radius,
                trio[2].max_pole_radius,
            )
        return max_r

    def ceiling_linear(self) -> float:
        """Master safety limiter linear ceiling amplitude."""
        return self._limiter.ceiling_linear()

    def clone(self) -> MultibandCompressor:
        """Return an independent deep copy of this processor."""
        copy = MultibandCompressor(self._sample_rate_hz, self._channels, self._config)
        copy._xover_states = [st.clone() for st in self._xover_states]
        copy._bands = [b.clone() for b in self._bands]
        copy._limiter = self._limiter.clone()
        return copy

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, MultibandCompressor):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._config == other._config
            and self._xover_coeffs == other._xover_coeffs
            and self._xover_states == other._xover_states
            and self._bands == other._bands
            and self._limiter == other._limiter
        )

    def set_config(self, config: MultibandConfig) -> None:
        """Atomically replace configuration without mutating state on error."""
        clean_cfg, xover_coeffs, new_bands = _validate_multiband_config(
            self._sample_rate_hz, config
        )
        lim_cfg = LookaheadLimiterConfig(
            ceiling_db=clean_cfg.ceiling_db,
            lookahead_ms=clean_cfg.limiter_lookahead_ms,
            release_ms=clean_cfg.limiter_release_ms,
            link_channels=True,
        )
        if lim_cfg == self._limiter.config():
            next_limiter = self._limiter.clone()
        else:
            next_limiter = LookaheadLimiter(
                self._sample_rate_hz, self._channels, lim_cfg
            )
        for idx, dst in enumerate(new_bands):
            dst.gr_db = self._bands[idx].gr_db
        self._config = clean_cfg
        self._xover_coeffs = xover_coeffs
        self._bands = new_bands
        self._limiter = next_limiter

    def reset(self) -> None:
        """Reset crossover states, band envelopes, and master limiter state."""
        for st in self._xover_states:
            st.reset()
        for b in self._bands:
            b.gr_db = 0.0
        self._limiter.reset()

    def process_block(
        self, channels: Sequence[MutableSequence[float]]
    ) -> MultibandTelemetry:
        """Process planar audio slices in-place with default ``WorkBudget``."""
        budget = WorkBudget.default_max()
        return self.process_block_with_budget(channels, budget)

    def process_block_with_budget(
        self,
        channels: Sequence[MutableSequence[float]],
        budget: WorkBudget,
    ) -> MultibandTelemetry:
        """Process planar audio slices in-place against a shared ``WorkBudget``."""
        if not isinstance(budget, WorkBudget):
            raise MasteringError.out_of_range("budget", "must be a WorkBudget")
        frames = validate_mutable_block_shape(self._channels, channels)
        upfront = self._channels * frames
        inner_est = upfront * (NUM_MULTIBAND_BANDS + 1)
        total_est = upfront + inner_est
        if total_est > budget.remaining() or total_est > MAX_WORK_BUDGET:
            budget.fail_exhausted(total_est)
        begin_block_budget(self._channels, frames, inner_est)
        budget.charge(upfront)
        validate_mutable_block_samples(channels)

        trial = self.clone()
        staged_out = [
            [flush_denormal_unchecked(float(s)) for s in ch] for ch in channels
        ]
        tel = trial._process_staged(staged_out, frames, budget)
        write_back_block_inplace(channels, staged_out)

        self._xover_states = trial._xover_states
        self._bands = trial._bands
        self._limiter = trial._limiter
        return tel

    def _process_staged(
        self,
        channels: list[list[float]],
        frames: int,
        budget: WorkBudget,
    ) -> MultibandTelemetry:
        any_solo = any(b.config.solo for b in self._bands)
        band_max_gr_db = [0.0, 0.0, 0.0, 0.0]
        num_ch = self._channels
        c0, c1, c2 = self._xover_coeffs
        per_ch_bands: list[tuple[float, float, float, float]] = [
            (0.0, 0.0, 0.0, 0.0)
        ] * num_ch
        per_band_gain = [1.0, 1.0, 1.0, 1.0]

        for frame in range(frames):
            for ch in range(num_ch):
                x = flush_denormal_unchecked(channels[ch][frame])
                per_ch_bands[ch] = self._xover_states[ch].split_4_bands(
                    x, c0, c1, c2
                )

            for b_idx, band in enumerate(self._bands):
                budget.charge(num_ch)
                if any_solo and not band.config.solo:
                    per_band_gain[b_idx] = 0.0
                    continue
                if band.config.bypass:
                    per_band_gain[b_idx] = 1.0
                    continue
                peak = 0.0
                for ch in range(num_ch):
                    a = abs(per_ch_bands[ch][b_idx])
                    if a > peak:
                        peak = a
                level_db = linear_to_db_floored(peak)
                target_gr_db = _compute_soft_knee_gr_db(
                    level_db,
                    band.config.threshold_db,
                    band.config.ratio,
                    band.config.knee_db,
                )
                coeff = (
                    band.attack_coeff
                    if target_gr_db < band.gr_db
                    else band.release_coeff
                )
                band.gr_db = flush_denormal_unchecked(
                    coeff * band.gr_db + (1.0 - coeff) * target_gr_db
                )
                if band.gr_db < band_max_gr_db[b_idx]:
                    band_max_gr_db[b_idx] = band.gr_db
                lin_gr = db_to_linear(band.gr_db)
                total_gain = lin_gr * band.makeup_linear
                if not math.isfinite(total_gain):
                    raise MasteringError.non_finite_output()
                per_band_gain[b_idx] = total_gain

            for ch in range(num_ch):
                b_vals = per_ch_bands[ch]
                acc = (
                    b_vals[0] * per_band_gain[0]
                    + b_vals[1] * per_band_gain[1]
                    + b_vals[2] * per_band_gain[2]
                    + b_vals[3] * per_band_gain[3]
                )
                if not math.isfinite(acc):
                    raise MasteringError.non_finite_output()
                channels[ch][frame] = flush_denormal_unchecked(acc)

        output_peak = 0.0
        limiter_min_gain = 1.0
        offset = 0
        while offset < frames:
            chunk_len = min(frames - offset, _LIMITER_CHUNK_FRAMES)
            chunk = [ch[offset : offset + chunk_len] for ch in channels]
            lim_tel = self._limiter._process_staged(chunk, chunk_len, budget)
            for ch_idx in range(num_ch):
                channels[ch_idx][offset : offset + chunk_len] = chunk[ch_idx]
            output_peak = max(output_peak, lim_tel.output_peak)
            limiter_min_gain = min(limiter_min_gain, lim_tel.min_gain_applied)
            offset += chunk_len

        for ch_buf in channels:
            for i in range(frames):
                ch_buf[i] = canonicalize_sample(ch_buf[i])

        return MultibandTelemetry(
            band_max_gr_db=(
                band_max_gr_db[0],
                band_max_gr_db[1],
                band_max_gr_db[2],
                band_max_gr_db[3],
            ),
            output_peak=flush_denormal_unchecked(output_peak),
            limiter_min_gain=flush_denormal_unchecked(limiter_min_gain),
        )
