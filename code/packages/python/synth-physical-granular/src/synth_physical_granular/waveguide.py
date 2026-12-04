"""Extended Karplus-Strong and bidirectional digital waveguide models (`SYN03`).

Both models provide:
- Selectable fractional delay tuning: 1st-order ``FractionalDelayMode.THIRAN_ALLPASS``
  (exact sample-by-sample Lyapunov energy passivity at fixed frequency) or
  4-point centered ``FractionalDelayMode.LAGRANGE_CUBIC`` (smooth *meend* glides).
- Bridge 1-pole lowpass damping with strict ``|g| < 1.0`` (``MAX_BRIDGE_GAIN``)
  and passive Lyapunov energy decay via ``total_energy_sq()``.
- Pick-position comb filtering (``pick_position in [0.0, 1.0]``).
- Continuous pitch-bend / *meend* glides (``set_frequency``,
  ``set_pitch_bend_semitones``, and ``process_block_with_freq``).
- Strict transactional ``process_block`` atomicity and FTZ (``1e-30``).
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from enum import Enum

from synth_physical_granular.error import (
    MAX_GLIDE_MS,
    MAX_PLUCK_AMPLITUDE,
    MAX_STRING_DELAY_SAMPLES,
    NYQUIST_GUARD_RATIO,
    U64_MAX,
    RingDelayLine,
    ScaledSqAccum,
    SplitMix64,
    StagedDelayView,
    SynthError,
    flush_coeff,
    flush_denormal,
    lowpass_pole_from_hz,
    ms_to_samples_checked,
    validate_block_frames,
    validate_bridge_gain,
    validate_int_range,
    validate_mutable_float_list,
    validate_nyquist_freq,
    validate_range,
    validate_sample_rate,
    validate_sequence_finite,
)

_MAX_SEMITONE_BEND: float = 48.0


class FractionalDelayMode(Enum):
    """Fractional delay interpolation/filtering mode for string waveguides."""

    THIRAN_ALLPASS = "ThiranAllpass"
    LAGRANGE_CUBIC = "LagrangeCubic"


@dataclass(frozen=True, slots=True)
class KarplusStrongConfig:
    """Configuration for ``KarplusStrongString``."""

    frequency_hz: float = 220.0
    min_frequency_hz: float | None = None
    damping_gain: float = 0.996
    brightness: float = 0.5
    bridge_cutoff_hz: float | None = None
    pick_position: float = 0.25
    fractional_mode: FractionalDelayMode = FractionalDelayMode.THIRAN_ALLPASS
    glide_ms: float = 0.0


@dataclass(frozen=True, slots=True)
class BidirectionalWaveguideConfig:
    """Configuration for ``BidirectionalWaveguide``."""

    frequency_hz: float = 220.0
    min_frequency_hz: float | None = None
    bridge_damping_gain: float = 0.995
    nut_reflection_gain: float = -1.0
    brightness: float = 0.6
    bridge_cutoff_hz: float | None = None
    pick_position: float = 0.25
    pickup_position: float = 0.15
    fractional_mode: FractionalDelayMode = FractionalDelayMode.THIRAN_ALLPASS
    glide_ms: float = 0.0


@dataclass(slots=True)
class _TuningState:
    active_int_delay: int
    frac_delay: float
    thiran_c: float
    total_delay_samples: float

    def clone(self) -> _TuningState:
        return _TuningState(
            active_int_delay=self.active_int_delay,
            frac_delay=self.frac_delay,
            thiran_c=self.thiran_c,
            total_delay_samples=self.total_delay_samples,
        )


@dataclass(slots=True)
class _BiTuningState:
    right_int: int
    left_int: int
    left_frac: float
    d_target: float
    thiran_c: float
    total_delay_samples: float

    def clone(self) -> _BiTuningState:
        return _BiTuningState(
            right_int=self.right_int,
            left_int=self.left_int,
            left_frac=self.left_frac,
            d_target=self.d_target,
            thiran_c=self.thiran_c,
            total_delay_samples=self.total_delay_samples,
        )


def _resolve_min_freq(
    sample_rate_hz: float,
    initial_freq_hz: float,
    min_frequency_hz: float | None,
) -> tuple[float, float, int]:
    hard_floor = max(sample_rate_hz / float(MAX_STRING_DELAY_SAMPLES), 1.0e-5)
    max_hz = NYQUIST_GUARD_RATIO * sample_rate_hz
    init_freq = validate_nyquist_freq(
        "frequency_hz", initial_freq_hz, sample_rate_hz, hard_floor
    )

    if min_frequency_hz is not None:
        min_freq = validate_nyquist_freq(
            "min_frequency_hz", min_frequency_hz, sample_rate_hz, hard_floor
        )
        if min_freq > init_freq:
            raise SynthError.out_of_range(
                "min_frequency_hz",
                f"{min_freq} must be <= frequency_hz ({init_freq})",
            )
    else:
        candidate = max(
            min(10.0, init_freq * 0.5, 0.25 * sample_rate_hz), hard_floor
        )
        min_freq = min(candidate, max_hz * 0.99)

    ratio = sample_rate_hz / min_freq
    if not math.isfinite(ratio):
        raise SynthError.checked_overflow("max_delay_samples")
    raw_max = math.ceil(ratio)
    if raw_max > U64_MAX:
        raise SynthError.checked_overflow("max_delay_samples")
    max_delay_samples = max(raw_max, 4)
    if max_delay_samples > MAX_STRING_DELAY_SAMPLES:
        raise SynthError.limit_exceeded(
            "MAX_STRING_DELAY_SAMPLES", max_delay_samples, MAX_STRING_DELAY_SAMPLES
        )
    return init_freq, min_freq, max_delay_samples


def _resolve_lowpass_pole(
    sample_rate_hz: float,
    brightness: float,
    bridge_cutoff_hz: float | None,
) -> float:
    bright = validate_range("brightness", brightness, 0.0, 1.0)
    if bridge_cutoff_hz is not None:
        min_hz = max(1.0e-6 * sample_rate_hz, 1.0e-4)
        hz = validate_nyquist_freq(
            "bridge_cutoff_hz", bridge_cutoff_hz, sample_rate_hz, min_hz
        )
        return lowpass_pole_from_hz(hz, sample_rate_hz)
    return flush_coeff((1.0 - bright) * 0.90)


def _lowpass_phase_delay(
    sample_rate_hz: float, freq_hz: float, lp_pole: float
) -> float:
    omega = math.tau * freq_hz / sample_rate_hz
    if lp_pole > 0.0 and omega > 1.0e-9:
        phase = math.atan2(lp_pole * math.sin(omega), 1.0 - lp_pole * math.cos(omega))
        return max(phase / omega, 0.0)
    if lp_pole > 0.0:
        return lp_pole / (1.0 - lp_pole)
    return 0.0


def _compute_ks_tuning(
    sample_rate_hz: float,
    freq_hz: float,
    lp_pole: float,
    max_delay_samples: int,
) -> _TuningState:
    period = sample_rate_hz / freq_hz
    d_lp = _lowpass_phase_delay(sample_rate_hz, freq_hz, lp_pole)
    d_target = min(max(period - d_lp, 1.5), float(max_delay_samples))
    d_int = min(max(int(math.floor(d_target - 0.5)), 1), max_delay_samples)
    delta = min(max(d_target - float(d_int), 0.5), 1.5)
    thiran_c = flush_coeff((1.0 - delta) / (1.0 + delta))
    return _TuningState(
        active_int_delay=d_int,
        frac_delay=d_target,
        thiran_c=thiran_c,
        total_delay_samples=period,
    )


def _compute_bi_tuning(
    sample_rate_hz: float,
    freq_hz: float,
    lp_pole: float,
    max_half_delay: int,
) -> _BiTuningState:
    period = sample_rate_hz / freq_hz
    d_lp = _lowpass_phase_delay(sample_rate_hz, freq_hz, lp_pole)
    d_target = min(max(period - d_lp, 1.5), float(max_half_delay * 2))
    right_int = min(max(int(math.floor(d_target * 0.5)), 1), max_half_delay)
    left_total = min(max(d_target - float(right_int), 0.5), float(max_half_delay))
    if left_total >= 1.5:
        left_int = min(int(math.floor(left_total - 0.5)), max_half_delay)
    else:
        left_int = 0
    delta = min(max(left_total - float(left_int), 0.5), 1.5)
    thiran_c = flush_coeff((1.0 - delta) / (1.0 + delta))
    return _BiTuningState(
        right_int=right_int,
        left_int=left_int,
        left_frac=left_total,
        d_target=d_target,
        thiran_c=thiran_c,
        total_delay_samples=period,
    )


def _build_comb_pluck_burst(
    length: int,
    amplitude: float,
    pick_position: float,
    delay_samples: float,
    seed: int,
) -> list[float]:
    n = max(length, 2)
    rng = SplitMix64(seed)
    raw: list[float] = []
    total = 0.0
    for _ in range(n):
        v = rng.next_bipolar()
        raw.append(v)
        total += v
    mean = total / float(n)
    for idx in range(n):
        raw[idx] -= mean

    pick_delay = min(round(pick_position * delay_samples), n)
    out: list[float] = []
    for i in range(n):
        if 0 < pick_delay < n:
            combed = 0.5 * (raw[i] - raw[(i + n - pick_delay) % n])
        else:
            combed = raw[i]
        out.append(flush_coeff(combed * amplitude))
    return out


def _validate_process_inputs(
    output: object,
    excitation: object,
    freq_hz_curve: object,
    sample_rate_hz: float,
    min_frequency_hz: float,
) -> tuple[int, list[float] | None, list[float] | None]:
    out_list = validate_mutable_float_list("output", output)
    frames = validate_block_frames(len(out_list))

    curve_clean: list[float] | None = None
    if freq_hz_curve is not None:
        if not isinstance(freq_hz_curve, list | tuple):
            raise SynthError.shape_mismatch("freq_hz_curve must be a list or tuple")
        if len(freq_hz_curve) != frames:
            raise SynthError.shape_mismatch(
                f"freq_hz_curve len {len(freq_hz_curve)} != output len {frames}"
            )
        curve_copy = list(freq_hz_curve)
        curve_clean = [
            validate_nyquist_freq(
                "freq_hz_curve", f, sample_rate_hz, min_frequency_hz
            )
            for f in curve_copy
        ]

    exc_clean: list[float] | None = None
    if excitation is not None:
        if not isinstance(excitation, list | tuple):
            raise SynthError.shape_mismatch("excitation must be a list or tuple")
        if len(excitation) != frames:
            raise SynthError.shape_mismatch(
                f"excitation len {len(excitation)} != output len {frames}"
            )
        exc_clean = validate_sequence_finite("excitation", list(excitation))

    return frames, exc_clean, curve_clean


_DEFAULT_KS_CONFIG = KarplusStrongConfig()
_DEFAULT_BG_CONFIG = BidirectionalWaveguideConfig()


class KarplusStrongString:
    """Extended Karplus-Strong plucked-string physical model (``SYN03``)."""

    __slots__ = (
        "_sample_rate_hz",
        "_min_frequency_hz",
        "_current_freq_hz",
        "_target_freq_hz",
        "_glide_ratio",
        "_glide_remaining",
        "_damping_gain",
        "_lp_pole",
        "_pick_position",
        "_fractional_mode",
        "_delay",
        "_tuning",
        "_ap_state",
        "_lp_state",
        "_pick_history",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        config: KarplusStrongConfig = _DEFAULT_KS_CONFIG,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, KarplusStrongConfig):
            raise SynthError.out_of_range("config", "expected KarplusStrongConfig")
        if not isinstance(config.fractional_mode, FractionalDelayMode):
            raise SynthError.out_of_range(
                "fractional_mode", "invalid FractionalDelayMode"
            )
        init_freq, min_freq, max_delay_samples = _resolve_min_freq(
            sr, config.frequency_hz, config.min_frequency_hz
        )
        damping_gain = validate_bridge_gain("damping_gain", config.damping_gain)
        lp_pole = _resolve_lowpass_pole(
            sr, config.brightness, config.bridge_cutoff_hz
        )
        pick_position = validate_range(
            "pick_position", config.pick_position, 0.0, 1.0
        )
        ms_to_samples_checked("glide_ms", config.glide_ms, sr, U64_MAX)
        validate_range("glide_ms", config.glide_ms, 0.0, MAX_GLIDE_MS)

        delay = RingDelayLine(max_delay_samples)
        pick_history = RingDelayLine(max_delay_samples)
        tuning = _compute_ks_tuning(sr, init_freq, lp_pole, max_delay_samples)

        self._sample_rate_hz: float = sr
        self._min_frequency_hz: float = min_freq
        self._current_freq_hz: float = init_freq
        self._target_freq_hz: float = init_freq
        self._glide_ratio: float = 1.0
        self._glide_remaining: int = 0
        self._damping_gain: float = damping_gain
        self._lp_pole: float = lp_pole
        self._pick_position: float = pick_position
        self._fractional_mode: FractionalDelayMode = config.fractional_mode
        self._delay: RingDelayLine = delay
        self._tuning: _TuningState = tuning
        self._ap_state: float = 0.0
        self._lp_state: float = 0.0
        self._pick_history: RingDelayLine = pick_history

    @property
    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hz."""
        return self._sample_rate_hz

    @property
    def frequency_hz(self) -> float:
        """Current fundamental frequency in Hz."""
        return self._current_freq_hz

    @property
    def target_frequency_hz(self) -> float:
        """Target fundamental frequency in Hz."""
        return self._target_freq_hz

    @property
    def min_frequency_hz(self) -> float:
        """Configured minimum fundamental frequency in Hz."""
        return self._min_frequency_hz

    @property
    def bridge_gain(self) -> float:
        """Bridge damping gain ``|g| < 1.0``."""
        return self._damping_gain

    @property
    def lowpass_pole(self) -> float:
        """1-pole bridge lowpass pole coefficient."""
        return self._lp_pole

    @property
    def thiran_coeff(self) -> float:
        """Current 1st-order Thiran allpass coefficient ``|c| <= 1/3``."""
        return self._tuning.thiran_c

    def clone(self) -> KarplusStrongString:
        """Return an independent deep copy of this string synthesizer."""
        copy_obj = KarplusStrongString.__new__(KarplusStrongString)
        copy_obj._sample_rate_hz = self._sample_rate_hz
        copy_obj._min_frequency_hz = self._min_frequency_hz
        copy_obj._current_freq_hz = self._current_freq_hz
        copy_obj._target_freq_hz = self._target_freq_hz
        copy_obj._glide_ratio = self._glide_ratio
        copy_obj._glide_remaining = self._glide_remaining
        copy_obj._damping_gain = self._damping_gain
        copy_obj._lp_pole = self._lp_pole
        copy_obj._pick_position = self._pick_position
        copy_obj._fractional_mode = self._fractional_mode
        copy_obj._delay = self._delay.clone()
        copy_obj._tuning = self._tuning.clone()
        copy_obj._ap_state = self._ap_state
        copy_obj._lp_state = self._lp_state
        copy_obj._pick_history = self._pick_history.clone()
        return copy_obj

    def reset(self) -> None:
        """Reset delay memory and filter states to zero."""
        self._delay.reset()
        self._pick_history.reset()
        self._ap_state = 0.0
        self._lp_state = 0.0

    def set_frequency(self, freq_hz: float, glide_ms: float = 0.0) -> None:
        """Set a new target frequency with optional continuous *meend* glide."""
        target = validate_nyquist_freq(
            "frequency_hz", freq_hz, self._sample_rate_hz, self._min_frequency_hz
        )
        glide = validate_range("glide_ms", glide_ms, 0.0, MAX_GLIDE_MS)
        glide_samples = ms_to_samples_checked(
            "glide_ms", glide, self._sample_rate_hz, U64_MAX
        )
        self._target_freq_hz = target
        if glide_samples == 0:
            self._current_freq_hz = target
            self._glide_ratio = 1.0
            self._glide_remaining = 0
            self._tuning = _compute_ks_tuning(
                self._sample_rate_hz,
                target,
                self._lp_pole,
                self._delay.max_delay_samples,
            )
        else:
            self._glide_ratio = (target / self._current_freq_hz) ** (
                1.0 / float(glide_samples)
            )
            self._glide_remaining = glide_samples

    def set_pitch_bend_semitones(
        self, base_freq_hz: float, semitones: float, glide_ms: float = 0.0
    ) -> None:
        """Apply continuous pitch bend in semitones relative to ``base_freq_hz``."""
        base = validate_nyquist_freq(
            "base_freq_hz",
            base_freq_hz,
            self._sample_rate_hz,
            self._min_frequency_hz,
        )
        st = validate_range(
            "semitones", semitones, -_MAX_SEMITONE_BEND, _MAX_SEMITONE_BEND
        )
        bent = base * (2.0 ** (st / 12.0))
        if not math.isfinite(bent):
            raise SynthError.non_finite_output()
        self.set_frequency(bent, glide_ms)

    def set_pick_position(self, pick_position: float) -> None:
        """Update the pick-position comb filter (``0.0..=1.0``)."""
        self._pick_position = validate_range(
            "pick_position", pick_position, 0.0, 1.0
        )

    def set_damping_gain(self, damping_gain: float) -> None:
        """Update bridge damping gain (``|damping_gain| < 1.0``)."""
        self._damping_gain = validate_bridge_gain("damping_gain", damping_gain)

    def pluck(self, amplitude: float, seed: int) -> None:
        """Pluck the string with a deterministic ``SplitMix64`` comb-shaped burst."""
        amp = validate_range(
            "amplitude", amplitude, -MAX_PLUCK_AMPLITUDE, MAX_PLUCK_AMPLITUDE
        )
        clean_seed = validate_int_range("seed", seed, 0, U64_MAX)
        burst = _build_comb_pluck_burst(
            self._tuning.active_int_delay,
            amp,
            self._pick_position,
            self._tuning.total_delay_samples,
            clean_seed,
        )
        self._ap_state = 0.0
        self._lp_state = 0.0
        for sample in burst:
            self._delay.push(sample)

    def pluck_with_excitation(
        self, excitation: list[float] | tuple[float, ...]
    ) -> None:
        """Inject external excitation through the pick-position comb filter."""
        if not isinstance(excitation, list | tuple):
            raise SynthError.shape_mismatch("excitation must be a list or tuple")
        validate_block_frames(len(excitation))
        clean_exc = validate_sequence_finite("excitation", list(excitation))
        staged_delay = self._delay.clone()
        staged_pick = self._pick_history.clone()
        max_d = staged_delay.max_delay_samples
        pick_delay = min(
            round(self._pick_position * self._tuning.total_delay_samples), max_d
        )
        for raw in clean_exc:
            x = flush_denormal(raw)
            staged_pick.push(x)
            if pick_delay > 0:
                combed = 0.5 * x - 0.5 * staged_pick.read_int(pick_delay + 1)
            else:
                combed = x
            prev = staged_delay.read_int(1)
            staged_delay.push(flush_denormal(prev + combed))
        self._delay = staged_delay
        self._pick_history = staged_pick

    def process_block(
        self,
        excitation: list[float] | tuple[float, ...] | None,
        output: list[float],
    ) -> None:
        """Render ``len(output)`` frames, optionally injecting ``excitation``."""
        frames, exc_clean, _ = _validate_process_inputs(
            output,
            excitation,
            None,
            self._sample_rate_hz,
            self._min_frequency_hz,
        )
        if frames == 0:
            return
        self._process_staged(frames, exc_clean, None, output)

    def process_block_with_freq(
        self,
        freq_hz_curve: list[float] | tuple[float, ...],
        excitation: list[float] | tuple[float, ...] | None,
        output: list[float],
    ) -> None:
        """Render ``len(output)`` frames with a per-sample frequency curve."""
        frames, exc_clean, curve_clean = _validate_process_inputs(
            output,
            excitation,
            freq_hz_curve,
            self._sample_rate_hz,
            self._min_frequency_hz,
        )
        if frames == 0:
            return
        self._process_staged(frames, exc_clean, curve_clean, output)

    def _process_staged(
        self,
        frames: int,
        excitation: list[float] | None,
        freq_curve: list[float] | None,
        output: list[float],
    ) -> None:
        out_staged: list[float] = []
        delay_view = StagedDelayView(self._delay)
        pick_view = StagedDelayView(self._pick_history)

        ap_state = self._ap_state
        lp_state = self._lp_state
        current_freq_hz = self._current_freq_hz
        target_freq_hz = self._target_freq_hz
        glide_remaining = self._glide_remaining
        tuning = self._tuning.clone()
        max_d = self._delay.max_delay_samples
        max_nyq = NYQUIST_GUARD_RATIO * self._sample_rate_hz

        for i in range(frames):
            if freq_curve is not None:
                current_freq_hz = freq_curve[i]
                target_freq_hz = freq_curve[i]
                glide_remaining = 0
                tuning = _compute_ks_tuning(
                    self._sample_rate_hz, current_freq_hz, self._lp_pole, max_d
                )
            elif glide_remaining > 0:
                glide_remaining -= 1
                if glide_remaining == 0:
                    current_freq_hz = target_freq_hz
                else:
                    current_freq_hz = min(
                        max(
                            current_freq_hz * self._glide_ratio,
                            self._min_frequency_hz,
                        ),
                        max_nyq,
                    )
                tuning = _compute_ks_tuning(
                    self._sample_rate_hz, current_freq_hz, self._lp_pole, max_d
                )

            if excitation is not None:
                raw_exc = flush_denormal(excitation[i])
                pick_view.push(raw_exc)
                pick_d = min(
                    round(self._pick_position * tuning.total_delay_samples), max_d
                )
                if pick_d > 0:
                    exc_combed = flush_denormal(
                        0.5 * raw_exc - 0.5 * pick_view.read_int(pick_d + 1)
                    )
                else:
                    exc_combed = raw_exc
            else:
                exc_combed = 0.0

            if self._fractional_mode is FractionalDelayMode.THIRAN_ALLPASS:
                x_d = delay_view.read_int(tuning.active_int_delay)
                w = flush_denormal(x_d - tuning.thiran_c * ap_state)
                y_ap = flush_denormal(tuning.thiran_c * w + ap_state)
                ap_state = w
            else:
                y_ap = delay_view.read_lagrange_cubic(tuning.frac_delay)

            if self._lp_pole > 0.0:
                lp_next = flush_denormal(
                    (1.0 - self._lp_pole) * y_ap + self._lp_pole * lp_state
                )
            else:
                lp_next = y_ap
            lp_state = lp_next

            fb = flush_denormal(self._damping_gain * lp_next)
            next_in = flush_denormal(fb + exc_combed)
            delay_view.push(next_in)
            out_staged.append(y_ap)

        self._delay.commit(delay_view.into_staged())
        self._pick_history.commit(pick_view.into_staged())
        self._ap_state = ap_state
        self._lp_state = lp_state
        self._current_freq_hz = current_freq_hz
        self._target_freq_hz = target_freq_hz
        self._glide_remaining = glide_remaining
        if glide_remaining == 0:
            self._glide_ratio = 1.0
        self._tuning = tuning
        output[:] = out_staged

    def total_energy_sq(self) -> float:
        """Return total Lyapunov energy squared stored in delay and filter states."""
        acc = ScaledSqAccum()
        if self._fractional_mode is FractionalDelayMode.THIRAN_ALLPASS:
            active_window = self._tuning.active_int_delay
        else:
            active_window = int(math.floor(self._tuning.frac_delay)) + 2
        self._delay.accumulate_energy(active_window, acc)
        if self._fractional_mode is FractionalDelayMode.THIRAN_ALLPASS:
            w_ap = 1.0 - self._tuning.thiran_c * self._tuning.thiran_c
            acc.add_weighted_sq(w_ap, self._ap_state)
        if self._lp_pole > 0.0:
            w_lp = self._lp_pole / (1.0 - self._lp_pole)
            acc.add_weighted_sq(w_lp, self._lp_state)
        return acc.finish()


class BidirectionalWaveguide:
    """Bidirectional digital waveguide modeling coupled traveling waves (``SYN03``)."""

    __slots__ = (
        "_sample_rate_hz",
        "_min_frequency_hz",
        "_current_freq_hz",
        "_target_freq_hz",
        "_glide_ratio",
        "_glide_remaining",
        "_bridge_damping_gain",
        "_nut_reflection_gain",
        "_lp_pole",
        "_pick_position",
        "_pickup_position",
        "_fractional_mode",
        "_right_line",
        "_left_line",
        "_pick_history",
        "_tuning",
        "_ap_state",
        "_lp_state",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        config: BidirectionalWaveguideConfig = _DEFAULT_BG_CONFIG,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, BidirectionalWaveguideConfig):
            raise SynthError.out_of_range(
                "config", "expected BidirectionalWaveguideConfig"
            )
        if not isinstance(config.fractional_mode, FractionalDelayMode):
            raise SynthError.out_of_range(
                "fractional_mode", "invalid FractionalDelayMode"
            )
        init_freq, min_freq, max_total_delay = _resolve_min_freq(
            sr, config.frequency_hz, config.min_frequency_hz
        )
        bridge_damping_gain = validate_bridge_gain(
            "bridge_damping_gain", config.bridge_damping_gain
        )
        nut_reflection_gain = validate_range(
            "nut_reflection_gain", config.nut_reflection_gain, -1.0, 1.0
        )
        lp_pole = _resolve_lowpass_pole(
            sr, config.brightness, config.bridge_cutoff_hz
        )
        pick_position = validate_range(
            "pick_position", config.pick_position, 0.0, 1.0
        )
        pickup_position = validate_range(
            "pickup_position", config.pickup_position, 0.0, 1.0
        )
        ms_to_samples_checked("glide_ms", config.glide_ms, sr, U64_MAX)
        validate_range("glide_ms", config.glide_ms, 0.0, MAX_GLIDE_MS)

        max_half_delay = max((max_total_delay + 1) // 2, 4)
        right_line = RingDelayLine(max_half_delay)
        left_line = RingDelayLine(max_half_delay)
        pick_history = RingDelayLine(max_total_delay)
        tuning = _compute_bi_tuning(sr, init_freq, lp_pole, max_half_delay)

        self._sample_rate_hz: float = sr
        self._min_frequency_hz: float = min_freq
        self._current_freq_hz: float = init_freq
        self._target_freq_hz: float = init_freq
        self._glide_ratio: float = 1.0
        self._glide_remaining: int = 0
        self._bridge_damping_gain: float = bridge_damping_gain
        self._nut_reflection_gain: float = nut_reflection_gain
        self._lp_pole: float = lp_pole
        self._pick_position: float = pick_position
        self._pickup_position: float = pickup_position
        self._fractional_mode: FractionalDelayMode = config.fractional_mode
        self._right_line: RingDelayLine = right_line
        self._left_line: RingDelayLine = left_line
        self._pick_history: RingDelayLine = pick_history
        self._tuning: _BiTuningState = tuning
        self._ap_state: float = 0.0
        self._lp_state: float = 0.0

    @property
    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hz."""
        return self._sample_rate_hz

    @property
    def frequency_hz(self) -> float:
        """Current fundamental frequency in Hz."""
        return self._current_freq_hz

    @property
    def target_frequency_hz(self) -> float:
        """Target fundamental frequency in Hz."""
        return self._target_freq_hz

    @property
    def bridge_gain(self) -> float:
        """Bridge damping gain ``|g| < 1.0``."""
        return self._bridge_damping_gain

    @property
    def nut_reflection_gain(self) -> float:
        """Nut reflection gain ``|r_nut| <= 1.0``."""
        return self._nut_reflection_gain

    @property
    def lowpass_pole(self) -> float:
        """1-pole bridge lowpass pole coefficient."""
        return self._lp_pole

    @property
    def thiran_coeff(self) -> float:
        """Current 1st-order Thiran allpass coefficient ``|c| <= 1/3``."""
        return self._tuning.thiran_c

    def clone(self) -> BidirectionalWaveguide:
        """Return an independent deep copy of this waveguide."""
        copy_obj = BidirectionalWaveguide.__new__(BidirectionalWaveguide)
        copy_obj._sample_rate_hz = self._sample_rate_hz
        copy_obj._min_frequency_hz = self._min_frequency_hz
        copy_obj._current_freq_hz = self._current_freq_hz
        copy_obj._target_freq_hz = self._target_freq_hz
        copy_obj._glide_ratio = self._glide_ratio
        copy_obj._glide_remaining = self._glide_remaining
        copy_obj._bridge_damping_gain = self._bridge_damping_gain
        copy_obj._nut_reflection_gain = self._nut_reflection_gain
        copy_obj._lp_pole = self._lp_pole
        copy_obj._pick_position = self._pick_position
        copy_obj._pickup_position = self._pickup_position
        copy_obj._fractional_mode = self._fractional_mode
        copy_obj._right_line = self._right_line.clone()
        copy_obj._left_line = self._left_line.clone()
        copy_obj._pick_history = self._pick_history.clone()
        copy_obj._tuning = self._tuning.clone()
        copy_obj._ap_state = self._ap_state
        copy_obj._lp_state = self._lp_state
        return copy_obj

    def reset(self) -> None:
        """Reset both traveling-wave delay lines and filter states to zero."""
        self._right_line.reset()
        self._left_line.reset()
        self._pick_history.reset()
        self._ap_state = 0.0
        self._lp_state = 0.0

    def set_frequency(self, freq_hz: float, glide_ms: float = 0.0) -> None:
        """Set a new target frequency with optional continuous *meend* glide."""
        target = validate_nyquist_freq(
            "frequency_hz", freq_hz, self._sample_rate_hz, self._min_frequency_hz
        )
        glide = validate_range("glide_ms", glide_ms, 0.0, MAX_GLIDE_MS)
        glide_samples = ms_to_samples_checked(
            "glide_ms", glide, self._sample_rate_hz, U64_MAX
        )
        self._target_freq_hz = target
        if glide_samples == 0:
            self._current_freq_hz = target
            self._glide_ratio = 1.0
            self._glide_remaining = 0
            self._tuning = _compute_bi_tuning(
                self._sample_rate_hz,
                target,
                self._lp_pole,
                self._right_line.max_delay_samples,
            )
        else:
            self._glide_ratio = (target / self._current_freq_hz) ** (
                1.0 / float(glide_samples)
            )
            self._glide_remaining = glide_samples

    def set_pitch_bend_semitones(
        self, base_freq_hz: float, semitones: float, glide_ms: float = 0.0
    ) -> None:
        """Apply continuous pitch bend in semitones relative to ``base_freq_hz``."""
        base = validate_nyquist_freq(
            "base_freq_hz",
            base_freq_hz,
            self._sample_rate_hz,
            self._min_frequency_hz,
        )
        st = validate_range(
            "semitones", semitones, -_MAX_SEMITONE_BEND, _MAX_SEMITONE_BEND
        )
        bent = base * (2.0 ** (st / 12.0))
        if not math.isfinite(bent):
            raise SynthError.non_finite_output()
        self.set_frequency(bent, glide_ms)

    def pluck(self, amplitude: float, seed: int) -> None:
        """Pluck the waveguide with a pick-position-shaped traveling-wave excitation."""
        amp = validate_range(
            "amplitude", amplitude, -MAX_PLUCK_AMPLITUDE, MAX_PLUCK_AMPLITUDE
        )
        clean_seed = validate_int_range("seed", seed, 0, U64_MAX)
        r_len = max(self._tuning.right_int, 1)
        l_len = self._tuning.left_int
        total_len = max(r_len + l_len, 2)
        burst = _build_comb_pluck_burst(
            total_len,
            0.5 * amp,
            self._pick_position,
            self._tuning.total_delay_samples,
            clean_seed,
        )
        self._ap_state = 0.0
        self._lp_state = 0.0
        self._right_line.reset()
        self._left_line.reset()
        for s in burst[:r_len]:
            self._right_line.push(s)
        if l_len > 0:
            for s in burst[r_len : r_len + l_len]:
                self._left_line.push(-s)

    def process_block(
        self,
        excitation: list[float] | tuple[float, ...] | None,
        output: list[float],
    ) -> None:
        """Render ``len(output)`` frames, optionally injecting ``excitation``."""
        frames, exc_clean, _ = _validate_process_inputs(
            output,
            excitation,
            None,
            self._sample_rate_hz,
            self._min_frequency_hz,
        )
        if frames == 0:
            return
        self._process_staged(frames, exc_clean, None, output)

    def process_block_with_freq(
        self,
        freq_hz_curve: list[float] | tuple[float, ...],
        excitation: list[float] | tuple[float, ...] | None,
        output: list[float],
    ) -> None:
        """Render ``len(output)`` frames with a per-sample frequency curve."""
        frames, exc_clean, curve_clean = _validate_process_inputs(
            output,
            excitation,
            freq_hz_curve,
            self._sample_rate_hz,
            self._min_frequency_hz,
        )
        if frames == 0:
            return
        self._process_staged(frames, exc_clean, curve_clean, output)

    def _process_staged(
        self,
        frames: int,
        excitation: list[float] | None,
        freq_curve: list[float] | None,
        output: list[float],
    ) -> None:
        out_staged: list[float] = []
        right_view = StagedDelayView(self._right_line)
        left_view = StagedDelayView(self._left_line)
        pick_view = StagedDelayView(self._pick_history)

        ap_state = self._ap_state
        lp_state = self._lp_state
        current_freq_hz = self._current_freq_hz
        target_freq_hz = self._target_freq_hz
        glide_remaining = self._glide_remaining
        tuning = self._tuning.clone()
        max_half = self._right_line.max_delay_samples
        max_pick = self._pick_history.max_delay_samples
        max_nyq = NYQUIST_GUARD_RATIO * self._sample_rate_hz

        for i in range(frames):
            if freq_curve is not None:
                current_freq_hz = freq_curve[i]
                target_freq_hz = freq_curve[i]
                glide_remaining = 0
                tuning = _compute_bi_tuning(
                    self._sample_rate_hz, current_freq_hz, self._lp_pole, max_half
                )
            elif glide_remaining > 0:
                glide_remaining -= 1
                if glide_remaining == 0:
                    current_freq_hz = target_freq_hz
                else:
                    current_freq_hz = min(
                        max(
                            current_freq_hz * self._glide_ratio,
                            self._min_frequency_hz,
                        ),
                        max_nyq,
                    )
                tuning = _compute_bi_tuning(
                    self._sample_rate_hz, current_freq_hz, self._lp_pole, max_half
                )

            if excitation is not None:
                raw_exc = flush_denormal(excitation[i])
                pick_view.push(raw_exc)
                pick_d = min(
                    round(self._pick_position * tuning.total_delay_samples), max_pick
                )
                if pick_d > 0:
                    exc = flush_denormal(
                        0.5 * raw_exc - 0.5 * pick_view.read_int(pick_d + 1)
                    )
                else:
                    exc = raw_exc
            else:
                exc = 0.0

            x_r = right_view.read_int(tuning.right_int)
            if self._fractional_mode is FractionalDelayMode.THIRAN_ALLPASS:
                w = flush_denormal(x_r - tuning.thiran_c * ap_state)
                y_ap = flush_denormal(tuning.thiran_c * w + ap_state)
                ap_state = w
            else:
                if tuning.left_int >= 1:
                    y_ap = x_r
                else:
                    y_ap = right_view.read_lagrange_cubic(tuning.d_target)

            if self._lp_pole > 0.0:
                lp_next = flush_denormal(
                    (1.0 - self._lp_pole) * y_ap + self._lp_pole * lp_state
                )
            else:
                lp_next = y_ap
            lp_state = lp_next

            bridge_reflected = flush_denormal(-self._bridge_damping_gain * lp_next)

            if tuning.left_int > 0:
                if self._fractional_mode is FractionalDelayMode.THIRAN_ALLPASS:
                    x_l = left_view.read_int(tuning.left_int)
                else:
                    x_l = left_view.read_lagrange_cubic(tuning.left_frac)
            else:
                x_l = bridge_reflected

            nut_reflected = flush_denormal(self._nut_reflection_gain * x_l)
            right_in = flush_denormal(nut_reflected + 0.5 * exc)
            left_in = flush_denormal(bridge_reflected + 0.5 * exc)

            pickup_r_tap = min(
                max(round(self._pickup_position * float(tuning.right_int)), 1),
                tuning.right_int,
            )
            pickup_r = right_view.read_int(pickup_r_tap)
            if tuning.left_int > 0:
                l_tap = min(
                    max(
                        round((1.0 - self._pickup_position) * float(tuning.left_int)),
                        1,
                    ),
                    tuning.left_int,
                )
                pickup_l = left_view.read_int(l_tap)
            else:
                pickup_l = bridge_reflected
            out_sample = flush_denormal(pickup_r + pickup_l)

            right_view.push(right_in)
            if tuning.left_int > 0:
                left_view.push(left_in)
            else:
                left_view.push(0.0)
            out_staged.append(out_sample)

        self._right_line.commit(right_view.into_staged())
        self._left_line.commit(left_view.into_staged())
        self._pick_history.commit(pick_view.into_staged())
        self._ap_state = ap_state
        self._lp_state = lp_state
        self._current_freq_hz = current_freq_hz
        self._target_freq_hz = target_freq_hz
        self._glide_remaining = glide_remaining
        if glide_remaining == 0:
            self._glide_ratio = 1.0
        self._tuning = tuning
        output[:] = out_staged

    def total_energy_sq(self) -> float:
        """Return total Lyapunov energy squared across waveguides and filters."""
        acc = ScaledSqAccum()
        if (
            self._fractional_mode is FractionalDelayMode.THIRAN_ALLPASS
            or self._tuning.left_int > 0
        ):
            right_window = self._tuning.right_int
        else:
            right_window = int(math.floor(self._tuning.d_target)) + 2
        self._right_line.accumulate_energy(right_window, acc)

        if self._fractional_mode is FractionalDelayMode.THIRAN_ALLPASS:
            left_window = self._tuning.left_int
        elif self._tuning.left_int > 0:
            left_window = int(math.floor(self._tuning.left_frac)) + 2
        else:
            left_window = 0
        if left_window > 0:
            self._left_line.accumulate_energy(left_window, acc)

        if self._fractional_mode is FractionalDelayMode.THIRAN_ALLPASS:
            w_ap = 1.0 - self._tuning.thiran_c * self._tuning.thiran_c
            acc.add_weighted_sq(w_ap, self._ap_state)
        if self._lp_pole > 0.0:
            w_lp = self._lp_pole / (1.0 - self._lp_pole)
            acc.add_weighted_sq(w_lp, self._lp_state)
        return acc.finish()
