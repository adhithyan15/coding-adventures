"""Band-limited PolyBLEP / PolyBLAMP oscillators with PWM & stereo unison (`SYN01`)."""

from __future__ import annotations

import math
from dataclasses import dataclass
from enum import Enum

from synth_subtractive.error import (
    MAX_DETUNE_CENTS,
    MAX_DUTY_CYCLE,
    MAX_UNISON,
    MIN_DUTY_CYCLE,
    MIN_OSC_FREQ_HZ,
    OSC_NYQUIST_RATIO,
    U64_MASK,
    SplitMix64,
    SynthError,
    flush_coeff,
    flush_denormal,
    validate_mutable_mono_list,
    validate_mutable_stereo_lists,
    validate_osc_frequency,
    validate_range,
    validate_sample_rate,
    validate_u64,
    validate_unison,
    validate_unit,
)

_PI: float = math.pi
_TAU: float = 2.0 * math.pi
_FRAC_1_SQRT_2: float = math.sqrt(0.5)


class OscWaveform(Enum):
    """Oscillator waveform selection."""

    SAW = "Saw"
    SQUARE = "Square"
    TRIANGLE = "Triangle"
    SINE = "Sine"
    SUB_OSC = "SubOsc"
    NOISE = "Noise"


@dataclass
class PolyBlepOscConfig:
    """Configuration for ``PolyBlepOscillator``."""

    waveform: OscWaveform = OscWaveform.SAW
    freq_hz: float = 440.0
    duty_cycle: float = 0.5
    unison_voices: int = 1
    detune_cents: float = 0.0
    stereo_spread: float = 0.5
    seed: int = 0x504F_4C59_424C_4550


def poly_blep(t: float, dt: float) -> float:
    """Evaluate 2-sample PolyBLEP residual at phase ``t`` and ``dt = f/sr``."""
    if dt <= 0.0 or dt >= 0.5:
        return 0.0
    if t < dt:
        x = t / dt
        return x + x - x * x - 1.0
    if t > 1.0 - dt:
        x = (t - 1.0) / dt
        return x * x + x + x + 1.0
    return 0.0


def poly_blamp(t: float, dt: float) -> float:
    """Evaluate 2-sample PolyBLAMP corner residual at phase ``t in [0, 1)``."""
    if dt <= 0.0 or dt >= 0.5:
        return 0.0
    if t < dt:
        x = 1.0 - (t / dt)
        return (dt / 6.0) * x * x * x
    if t > 1.0 - dt:
        x = 1.0 - ((1.0 - t) / dt)
        return (dt / 6.0) * x * x * x
    return 0.0


def _eval_waveform(
    waveform: OscWaveform,
    phase: float,
    sub_phase: float,
    dt: float,
    duty_cycle: float,
    rng: SplitMix64,
) -> float:
    if waveform is OscWaveform.SAW:
        return (2.0 * phase - 1.0) - poly_blep(phase, dt)
    if waveform is OscWaveform.SQUARE:
        naive = 1.0 if phase < duty_cycle else -1.0
        falling = (
            phase - duty_cycle if phase >= duty_cycle else phase + 1.0 - duty_cycle
        )
        return naive + poly_blep(phase, dt) - poly_blep(falling, dt)
    if waveform is OscWaveform.TRIANGLE:
        if phase < 0.25:
            naive = 4.0 * phase
        elif phase < 0.75:
            naive = 2.0 - 4.0 * phase
        else:
            naive = 4.0 * phase - 4.0
        p_top = phase - 0.25 if phase >= 0.25 else phase + 0.75
        p_bot = phase - 0.75 if phase >= 0.75 else phase + 0.25
        return naive - 8.0 * poly_blamp(p_top, dt) + 8.0 * poly_blamp(p_bot, dt)
    if waveform is OscWaveform.SINE:
        return math.sin(_TAU * phase)
    if waveform is OscWaveform.SUB_OSC:
        sub_dt = 0.5 * dt
        naive = 1.0 if sub_phase < 0.5 else -1.0
        falling = sub_phase - 0.5 if sub_phase >= 0.5 else sub_phase + 0.5
        return naive + poly_blep(sub_phase, sub_dt) - poly_blep(falling, sub_dt)
    return rng.next_bipolar_f64()


class _UnisonVoiceState:
    __slots__ = ("freq_ratio", "left_gain", "phase", "right_gain", "rng", "sub_phase")

    def __init__(self, idx: int) -> None:
        self.phase: float = 0.0
        self.sub_phase: float = 0.0
        self.freq_ratio: float = 1.0
        self.left_gain: float = _FRAC_1_SQRT_2
        self.right_gain: float = _FRAC_1_SQRT_2
        self.rng: SplitMix64 = SplitMix64(idx)

    def clone(self) -> _UnisonVoiceState:
        copy = _UnisonVoiceState.__new__(_UnisonVoiceState)
        copy.phase = self.phase
        copy.sub_phase = self.sub_phase
        copy.freq_ratio = self.freq_ratio
        copy.left_gain = self.left_gain
        copy.right_gain = self.right_gain
        copy.rng = self.rng.clone()
        return copy


def _validate_osc_config(config: object, sr: float) -> PolyBlepOscConfig:
    if not isinstance(config, PolyBlepOscConfig):
        raise SynthError.out_of_range("config", "expected PolyBlepOscConfig")
    if not isinstance(config.waveform, OscWaveform):
        raise SynthError.out_of_range("waveform", "expected OscWaveform")
    freq = validate_osc_frequency(config.freq_hz, sr)
    duty = validate_range(
        "duty_cycle", config.duty_cycle, MIN_DUTY_CYCLE, MAX_DUTY_CYCLE
    )
    unison = validate_unison(config.unison_voices)
    detune = validate_range("detune_cents", config.detune_cents, 0.0, MAX_DETUNE_CENTS)
    spread = validate_unit("stereo_spread", config.stereo_spread)
    seed = validate_u64("seed", config.seed)
    return PolyBlepOscConfig(
        waveform=config.waveform,
        freq_hz=freq,
        duty_cycle=duty,
        unison_voices=unison,
        detune_cents=detune,
        stereo_spread=spread,
        seed=seed,
    )


class PolyBlepOscillator:
    """Band-limited PolyBLEP / PolyBLAMP oscillator with up to 8 unison voices."""

    __slots__ = ("_config", "_sample_rate_hz", "_voices")

    def __init__(self, sample_rate_hz: float, config: PolyBlepOscConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        cfg = _validate_osc_config(config, sr)
        self._sample_rate_hz: float = sr
        self._config: PolyBlepOscConfig = cfg
        self._voices: list[_UnisonVoiceState] = [
            _UnisonVoiceState(i) for i in range(MAX_UNISON)
        ]
        self._rebuild_unison_layout()
        self.reset()

    def clone(self) -> PolyBlepOscillator:
        """Return an independent copy of this oscillator."""
        copy = PolyBlepOscillator.__new__(PolyBlepOscillator)
        copy._sample_rate_hz = self._sample_rate_hz
        copy._config = self.config()
        copy._voices = [v.clone() for v in self._voices]
        return copy

    def sample_rate_hz(self) -> float:
        """Return the configured sample rate in Hertz."""
        return self._sample_rate_hz

    def config(self) -> PolyBlepOscConfig:
        """Return a defensive copy of the oscillator configuration."""
        c = self._config
        return PolyBlepOscConfig(
            waveform=c.waveform,
            freq_hz=c.freq_hz,
            duty_cycle=c.duty_cycle,
            unison_voices=c.unison_voices,
            detune_cents=c.detune_cents,
            stereo_spread=c.stereo_spread,
            seed=c.seed,
        )

    def reset(self) -> None:
        """Reset oscillator phases and noise generators deterministically."""
        count = self._config.unison_voices
        for i in range(MAX_UNISON):
            init_phase = float(i) / float(count) if (count > 1 and i < count) else 0.0
            v = self._voices[i]
            v.phase = init_phase
            v.sub_phase = 0.5 * init_phase
            step = (i * 0x9E37_79B9_7F4A_7C15) & U64_MASK
            voice_seed = (self._config.seed + step) & U64_MASK
            v.rng = SplitMix64(voice_seed)

    def set_frequency(self, freq_hz: float) -> None:
        """Update fundamental frequency in Hertz (**CWE-20/369**)."""
        self._config.freq_hz = validate_osc_frequency(freq_hz, self._sample_rate_hz)

    def set_duty_cycle(self, duty_cycle: float) -> None:
        """Update square-wave PWM duty cycle (``0.05..=0.95``) (**CWE-20**)."""
        self._config.duty_cycle = validate_range(
            "duty_cycle", duty_cycle, MIN_DUTY_CYCLE, MAX_DUTY_CYCLE
        )

    def set_waveform(self, waveform: OscWaveform) -> None:
        """Update waveform type without resetting phase continuity."""
        if not isinstance(waveform, OscWaveform):
            raise SynthError.out_of_range("waveform", "expected OscWaveform")
        self._config.waveform = waveform

    def set_unison(
        self, unison_voices: int, detune_cents: float, stereo_spread: float
    ) -> None:
        """Update unison voice count, detune spread, and stereo spread."""
        u = validate_unison(unison_voices)
        d = validate_range("detune_cents", detune_cents, 0.0, MAX_DETUNE_CENTS)
        s = validate_unit("stereo_spread", stereo_spread)
        self._config.unison_voices = u
        self._config.detune_cents = d
        self._config.stereo_spread = s
        self._rebuild_unison_layout()

    def _rebuild_unison_layout(self) -> None:
        n = self._config.unison_voices
        for i in range(MAX_UNISON):
            v = self._voices[i]
            if i >= n:
                v.freq_ratio = 1.0
                v.left_gain = 0.0
                v.right_gain = 0.0
                continue
            if n == 1:
                v.freq_ratio = 1.0
                v.left_gain = _FRAC_1_SQRT_2
                v.right_gain = _FRAC_1_SQRT_2
            else:
                pos = (2.0 * float(i) / float(n - 1)) - 1.0
                cents = pos * (self._config.detune_cents * 0.5)
                ratio = 2.0 ** (cents / 1200.0)
                pan = pos * self._config.stereo_spread
                theta = (pan + 1.0) * 0.25 * _PI
                v.freq_ratio = flush_coeff(ratio)
                v.left_gain = flush_coeff(math.cos(theta))
                v.right_gain = flush_coeff(math.sin(theta))

    def render_frame_modulated(
        self, freq_hz: float, duty_cycle: float
    ) -> tuple[float, float]:
        """Evaluate one stereo frame with externally modulated frequency and duty."""
        n = self._config.unison_voices
        inv_n = 1.0 / float(n)
        max_hz = OSC_NYQUIST_RATIO * self._sample_rate_hz
        inv_sr = 1.0 / self._sample_rate_hz
        wf = self._config.waveform

        sum_l = 0.0
        sum_r = 0.0
        for i in range(n):
            v = self._voices[i]
            voice_freq = max(MIN_OSC_FREQ_HZ, min(max_hz, freq_hz * v.freq_ratio))
            dt = flush_coeff(voice_freq * inv_sr)
            sample = _eval_waveform(wf, v.phase, v.sub_phase, dt, duty_cycle, v.rng)
            sum_l += sample * v.left_gain
            sum_r += sample * v.right_gain

            nxt_phase = v.phase + dt
            if nxt_phase >= 1.0:
                nxt_phase -= 1.0
            v.phase = nxt_phase

            nxt_sub = v.sub_phase + 0.5 * dt
            if nxt_sub >= 1.0:
                nxt_sub -= 1.0
            v.sub_phase = nxt_sub

        return (flush_coeff(sum_l * inv_n), flush_coeff(sum_r * inv_n))

    def next_stereo_sample(self) -> tuple[float, float]:
        """Advance the oscillator by one frame and return ``(left, right)``."""
        left, right = self.render_frame_modulated(
            self._config.freq_hz, self._config.duty_cycle
        )
        return (flush_denormal(left), flush_denormal(right))

    def next_sample(self) -> float:
        """Advance the oscillator by one frame and return a mono equal-power sum."""
        left, right = self.next_stereo_sample()
        return flush_denormal((left + right) * _FRAC_1_SQRT_2)

    def process_block(self, output: object) -> None:
        """Render a mono block into ``output`` transactionally."""
        frames = validate_mutable_mono_list(output, "output")
        if frames == 0:
            return
        staged = self.clone()
        buf = [staged.next_sample() for _ in range(frames)]
        self._voices = staged._voices
        assert isinstance(output, list)
        output[:] = buf

    def render_stereo_block(self, left: object, right: object) -> None:
        """Render a stereo block into distinct ``left`` and ``right`` lists."""
        frames = validate_mutable_stereo_lists(left, right)
        if frames == 0:
            return
        staged = self.clone()
        out_l: list[float] = []
        out_r: list[float] = []
        for _ in range(frames):
            sl, sr = staged.next_stereo_sample()
            out_l.append(sl)
            out_r.append(sr)
        self._voices = staged._voices
        assert isinstance(left, list) and isinstance(right, list)
        left[:] = out_l
        right[:] = out_r
