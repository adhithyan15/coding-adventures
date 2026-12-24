"""WSOLA (Waveform-Similarity Overlap-Add) time-stretcher (``AUD02``).

Per-channel, deterministic, iterative (**CWE-674** safe), streaming-safe WSOLA
supporting ``1..=MAX_CHANNELS`` (``16``) interleaved channels, ``time_ratio`` in
``[0.25, 4.0]``, bounded similarity search window (``<= MAX_SEARCH_WINDOW``),
periodic Hann COLA analysis/synthesis, shared per-call ``WorkBudget``, and
atomic rollback on error.
"""

from __future__ import annotations

import math
from collections import deque
from collections.abc import Sequence
from dataclasses import dataclass

from audio_time_pitch.error import (
    MAX_BUFFERED_INPUT_FRAMES,
    MAX_OUTPUT_FRAMES,
    MAX_TIME_RATIO,
    TimePitchError,
    WorkBudget,
    canonicalize_output_sample,
    checked_output_frames,
    checked_projected_output_frames,
    deinterleave_and_validate,
    flush_denormal,
    interleave_canonical_output,
    validate_channels,
    validate_frame_size,
    validate_sample_rate,
    validate_search_window,
    validate_time_ratio,
)


@dataclass(frozen=True, slots=True)
class WsolaConfig:
    """Configuration for ``WsolaTimeStretcher``."""

    sample_rate_hz: float = 48_000.0
    channels: int = 1
    time_ratio: float = 1.0
    frame_size: int = 1_024
    search_window: int = 256

    def validate(self) -> WsolaConfig:
        """Validate configuration bounds upfront (**CWE-20/369/400**)."""
        return WsolaConfig(
            sample_rate_hz=validate_sample_rate(self.sample_rate_hz),
            channels=validate_channels(self.channels),
            time_ratio=validate_time_ratio(self.time_ratio),
            frame_size=validate_frame_size(self.frame_size),
            search_window=validate_search_window(self.search_window),
        )


class _WsolaChannelState:
    __slots__ = (
        "in_buf",
        "in_base",
        "next_a_pos",
        "ola_buf",
        "ola_norm",
        "ref_overlap",
        "initialized",
    )

    def __init__(self, frame_size: int) -> None:
        hs = frame_size // 2
        self.in_buf: deque[float] = deque()
        self.in_base: int = 0
        self.next_a_pos: float = 0.0
        self.ola_buf: list[float] = [0.0] * frame_size
        self.ola_norm: list[float] = [0.0] * frame_size
        self.ref_overlap: list[float] = [0.0] * hs
        self.initialized: bool = False

    def clone(self, frame_size: int, budget: WorkBudget) -> _WsolaChannelState:
        budget.charge(len(self.in_buf) + frame_size * 2)
        st = _WsolaChannelState(frame_size)
        st.in_buf = deque(self.in_buf)
        st.in_base = self.in_base
        st.next_a_pos = self.next_a_pos
        st.ola_buf = list(self.ola_buf)
        st.ola_norm = list(self.ola_norm)
        st.ref_overlap = list(self.ref_overlap)
        st.initialized = self.initialized
        return st

    def reset(self) -> None:
        self.in_buf.clear()
        self.in_base = 0
        self.next_a_pos = 0.0
        self.ola_buf = [0.0] * len(self.ola_buf)
        self.ola_norm = [0.0] * len(self.ola_norm)
        self.ref_overlap = [0.0] * len(self.ref_overlap)
        self.initialized = False


def _build_periodic_hann(frame_size: int) -> list[float]:
    nf = float(frame_size)
    return [
        0.5 * (1.0 - math.cos(2.0 * math.pi * float(n) / nf))
        for n in range(frame_size)
    ]


def _trim_consumed_input(
    state: _WsolaChannelState, search_window: int, budget: WorkBudget
) -> None:
    a_next = max(0, round(state.next_a_pos))
    keep_from = max(0, a_next - search_window)
    if keep_from > state.in_base:
        drop_count = min(keep_from - state.in_base, len(state.in_buf))
        if drop_count > 0:
            budget.charge(drop_count)
            for _ in range(drop_count):
                state.in_buf.popleft()
            state.in_base += drop_count


def _run_wsola_channel_hops(
    state: _WsolaChannelState,
    window: list[float],
    frame_size: int,
    search_window: int,
    time_ratio: float,
    allow_edge_search: bool,
    budget: WorkBudget,
) -> list[float]:
    hs = frame_size // 2
    ha_f = float(hs) / time_ratio
    emitted: list[float] = []

    while True:
        budget.charge(1)
        a_nom_global = max(0, round(state.next_a_pos))
        if a_nom_global < state.in_base:
            break
        a_nom_local = a_nom_global - state.in_base
        required_end = (
            a_nom_local + frame_size
            if allow_edge_search
            else a_nom_local + search_window + frame_size
        )
        if len(state.in_buf) < required_end:
            break

        if not state.initialized:
            budget.charge(hs)
            for i in range(hs):
                emitted.append(canonicalize_output_sample(state.in_buf[i]))
            budget.charge(hs)
            for i in range(hs):
                idx = hs + i
                sample = state.in_buf[idx]
                state.ola_buf[i] = sample * window[idx]
                state.ola_norm[i] = window[idx]
                state.ref_overlap[i] = sample
            for i in range(hs, frame_size):
                state.ola_buf[i] = 0.0
                state.ola_norm[i] = 0.0
            state.initialized = True
            state.next_a_pos += ha_f
            _trim_consumed_input(state, search_window, budget)
            continue

        max_valid_start = len(state.in_buf) - frame_size
        min_cand = max(0, a_nom_local - search_window)
        max_cand = min(a_nom_local + search_window, max_valid_start)
        if min_cand > max_cand:
            break

        budget.charge(hs)
        e_ref = 0.0
        for r in state.ref_overlap:
            e_ref += r * r

        best_cand = max(min_cand, min(max_cand, a_nom_local))
        best_score = -math.inf
        best_dist = 1 << 62

        buf = state.in_buf
        # Materialize the bounded candidate window into a flat list once per hop
        # to eliminate O(N) deque random indexing in the inner NCC loop.
        win_end = min(len(buf), max_cand + frame_size)
        win_len = max(0, win_end - min_cand)
        budget.charge(win_len)
        win_flat = [buf[idx] for idx in range(min_cand, win_end)]
        ref = state.ref_overlap
        for cand in range(min_cand, max_cand + 1):
            budget.charge(1 + hs)
            base_off = cand - min_cand
            num = 0.0
            e_cand = 0.0
            for k in range(hs):
                c_val = win_flat[base_off + k]
                r_val = ref[k]
                num += c_val * r_val
                e_cand += c_val * c_val
            if e_ref <= 1.0e-24 and e_cand <= 1.0e-24:
                score = 1.0
            else:
                denom = math.sqrt(e_cand * e_ref)
                if denom <= 1.0e-24 or not math.isfinite(denom):
                    score = 0.0
                else:
                    score = num / denom
            dist = abs(cand - a_nom_local)
            if (
                score > best_score + 1.0e-12
                or (abs(score - best_score) <= 1.0e-12 and dist < best_dist)
            ):
                best_score = score
                best_cand = cand
                best_dist = dist

        cand_off = best_cand - min_cand
        budget.charge(frame_size)
        for i in range(frame_size):
            w_val = win_flat[cand_off + i]
            state.ola_buf[i] += w_val * window[i]
            state.ola_norm[i] += window[i]

        budget.charge(hs)
        for i in range(hs):
            norm = state.ola_norm[i]
            sample = state.ola_buf[i] / norm if norm > 1.0e-12 else state.ola_buf[i]
            emitted.append(canonicalize_output_sample(sample))

        budget.charge(hs)
        for i in range(hs):
            state.ola_buf[i] = state.ola_buf[hs + i]
            state.ola_norm[i] = state.ola_norm[hs + i]
            state.ola_buf[hs + i] = 0.0
            state.ola_norm[hs + i] = 0.0

        nat_off = cand_off + hs
        budget.charge(hs)
        for i in range(hs):
            if nat_off + i < win_len:
                state.ref_overlap[i] = win_flat[nat_off + i]
            else:
                state.ref_overlap[i] = 0.0

        state.next_a_pos += ha_f
        _trim_consumed_input(state, search_window, budget)

    return emitted


class WsolaTimeStretcher:
    """Streaming-safe, per-channel WSOLA time-stretcher (``AUD02``)."""

    __slots__ = (
        "_config",
        "_window",
        "_channels_state",
        "_total_in_frames",
        "_total_out_frames",
        "_target_out_frames_f",
    )

    def __init__(self, config: WsolaConfig) -> None:
        if not isinstance(config, WsolaConfig):
            raise TimePitchError.invalid_parameter("config", "must be a WsolaConfig")
        validated = config.validate()
        self._config = validated
        self._window = _build_periodic_hann(validated.frame_size)
        self._channels_state = [
            _WsolaChannelState(validated.frame_size) for _ in range(validated.channels)
        ]
        self._total_in_frames = 0
        self._total_out_frames = 0
        self._target_out_frames_f = 0.0

    def config(self) -> WsolaConfig:
        """Return active validated configuration."""
        return self._config

    def total_in_frames(self) -> int:
        """Total input frames accepted since construction / ``reset``."""
        return self._total_in_frames

    def total_out_frames(self) -> int:
        """Total output frames emitted since construction / ``reset``."""
        return self._total_out_frames

    def set_time_ratio(self, ratio: float) -> None:
        """Atomically update ``time_ratio`` and re-price buffered input."""
        r = validate_time_ratio(ratio)
        unconsumed_in = (
            float(self._total_in_frames) - self._channels_state[0].next_a_pos
        )
        self._target_out_frames_f = float(self._total_out_frames) + unconsumed_in * r
        self._config = WsolaConfig(
            sample_rate_hz=self._config.sample_rate_hz,
            channels=self._config.channels,
            time_ratio=r,
            frame_size=self._config.frame_size,
            search_window=self._config.search_window,
        )

    def reset(self) -> None:
        """Reset all streaming buffers and cursors."""
        for st in self._channels_state:
            st.reset()
        self._total_in_frames = 0
        self._total_out_frames = 0
        self._target_out_frames_f = 0.0

    def process(self, input_samples: Sequence[float]) -> list[float]:
        """Process interleaved samples; state remains unchanged on any error."""
        return self._process_with_budget(input_samples, WorkBudget())

    def _process_with_budget(
        self, input_samples: Sequence[float], budget: WorkBudget
    ) -> list[float]:
        ch_count = self._config.channels
        if isinstance(input_samples, (str, bytes, bytearray)) or not isinstance(
            input_samples, Sequence
        ):
            raise TimePitchError.shape_mismatch("input must be a sequence of floats")
        if len(input_samples) % ch_count != 0:
            raise TimePitchError.shape_mismatch(
                f"input length {len(input_samples)} not divisible by {ch_count}"
            )
        input_frames = len(input_samples) // ch_count
        checked_output_frames(input_frames, self._config.time_ratio)
        if input_frames == 0:
            return []

        buffered_before = len(self._channels_state[0].in_buf)
        projected_buf = buffered_before + input_frames
        if projected_buf > MAX_BUFFERED_INPUT_FRAMES:
            raise TimePitchError.limit_exceeded(
                "MAX_BUFFERED_INPUT_FRAMES", projected_buf, MAX_BUFFERED_INPUT_FRAMES
            )
        checked_projected_output_frames(
            projected_buf, self._config.time_ratio, MAX_TIME_RATIO
        )

        planar = deinterleave_and_validate(input_samples, ch_count, budget)

        next_states = [
            st.clone(self._config.frame_size, budget) for st in self._channels_state
        ]
        ch_outputs: list[list[float]] = []
        for c, st in enumerate(next_states):
            budget.charge(1)
            st.in_buf.extend(planar[c])
            emitted = _run_wsola_channel_hops(
                st,
                self._window,
                self._config.frame_size,
                self._config.search_window,
                self._config.time_ratio,
                False,
                budget,
            )
            ch_outputs.append(emitted)

        out_frames = len(ch_outputs[0]) if ch_outputs else 0
        for ch_out in ch_outputs:
            if len(ch_out) != out_frames:
                raise TimePitchError.shape_mismatch(
                    "channel output frame mismatch in WSOLA"
                )

        out = interleave_canonical_output(ch_outputs, out_frames, ch_count, budget)
        self._channels_state = next_states
        self._total_in_frames += input_frames
        self._target_out_frames_f += float(input_frames) * self._config.time_ratio
        self._total_out_frames += out_frames
        return out

    def flush(self) -> list[float]:
        """Flush remaining buffered audio at end of stream; atomic on error."""
        return self._flush_with_budget(WorkBudget())

    def _flush_with_budget(self, budget: WorkBudget) -> list[float]:
        if self._total_in_frames == 0 and not self._channels_state[0].in_buf:
            return []

        target_total = max(0, round(self._target_out_frames_f))
        remaining_frames = max(0, target_total - self._total_out_frames)
        if remaining_frames > MAX_OUTPUT_FRAMES:
            raise TimePitchError.limit_exceeded(
                "MAX_OUTPUT_FRAMES", remaining_frames, MAX_OUTPUT_FRAMES
            )

        ch_count = self._config.channels
        frame_size = self._config.frame_size
        hs = frame_size // 2
        search_window = self._config.search_window
        next_states = [st.clone(frame_size, budget) for st in self._channels_state]
        ch_outputs: list[list[float]] = []

        for st in next_states:
            budget.charge(1)
            out_ch = _run_wsola_channel_hops(
                st,
                self._window,
                frame_size,
                search_window,
                self._config.time_ratio,
                True,
                budget,
            )
            while len(out_ch) < remaining_frames:
                budget.charge(1)
                a_nom_global = max(0, round(st.next_a_pos))
                a_nom_local = max(0, a_nom_global - st.in_base)
                needed = a_nom_local + search_window + frame_size
                if len(st.in_buf) < needed:
                    pad = needed - len(st.in_buf)
                    budget.charge(pad)
                    st.in_buf.extend([0.0] * pad)
                hop_out = _run_wsola_channel_hops(
                    st,
                    self._window,
                    frame_size,
                    search_window,
                    self._config.time_ratio,
                    True,
                    budget,
                )
                if not hop_out:
                    need = remaining_frames - len(out_ch)
                    take = min(need, hs)
                    for i in range(take):
                        budget.charge(1)
                        sample = (
                            st.ola_buf[i] / st.ola_norm[i]
                            if st.ola_norm[i] > 1.0e-12
                            else st.ola_buf[i]
                        )
                        out_ch.append(canonicalize_output_sample(sample))
                    if take < need:
                        out_ch.extend([0.0] * (need - take))
                    break
                out_ch.extend(hop_out)
            del out_ch[remaining_frames:]
            ch_outputs.append(out_ch)

        out = interleave_canonical_output(
            ch_outputs, remaining_frames, ch_count, budget
        )
        for st in next_states:
            st.reset()
        self._channels_state = next_states
        self._total_in_frames = 0
        self._total_out_frames = 0
        self._target_out_frames_f = 0.0
        _ = flush_denormal(0.0)
        return out

    @classmethod
    def render_offline(
        cls, config: WsolaConfig, input_samples: Sequence[float]
    ) -> list[float]:
        """Single-shot offline WSOLA rendering with upfront bounds checking."""
        if not isinstance(config, WsolaConfig):
            raise TimePitchError.invalid_parameter("config", "must be a WsolaConfig")
        validated = config.validate()
        ch_count = validated.channels
        if isinstance(input_samples, (str, bytes, bytearray)) or not isinstance(
            input_samples, Sequence
        ):
            raise TimePitchError.shape_mismatch("input must be a sequence of floats")
        if len(input_samples) % ch_count != 0:
            raise TimePitchError.shape_mismatch(
                f"input length {len(input_samples)} not divisible by {ch_count}"
            )
        input_frames = len(input_samples) // ch_count
        checked_output_frames(input_frames, validated.time_ratio)
        if input_frames == 0:
            return []
        proc = cls(validated)
        out = proc.process(input_samples)
        out.extend(proc.flush())
        return out
