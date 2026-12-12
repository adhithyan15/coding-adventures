"""Low-Frequency Oscillator (LFO) with tempo sync & deterministic S&H (`DAW01`)."""

from __future__ import annotations

import math
from dataclasses import dataclass
from enum import Enum

from daw_envelope_lfo.curve import SplitMix64
from daw_envelope_lfo.error import (
    MAX_BPM,
    MIN_BPM,
    U64_MAX,
    EnvelopeLfoError,
    _flush_denormal_unchecked,
    _validate_finite_raw,
    validate_block_len,
    validate_int_range,
    validate_sample_rate,
    validate_unit_interval,
)


class LfoWaveform(Enum):
    """LFO waveform shapes."""

    SINE = "Sine"
    TRIANGLE = "Triangle"
    SAW_UP = "SawUp"
    SAW_DOWN = "SawDown"
    SQUARE = "Square"
    SAMPLE_AND_HOLD = "SampleAndHold"


class TempoDivision(Enum):
    """Musical beat divisions for tempo-synced LFO rates."""

    WHOLE = "Whole"
    HALF = "Half"
    QUARTER = "Quarter"
    EIGHTH = "Eighth"
    SIXTEENTH = "Sixteenth"
    THIRTY_SECOND = "ThirtySecond"
    DOTTED_HALF = "DottedHalf"
    DOTTED_QUARTER = "DottedQuarter"
    DOTTED_EIGHTH = "DottedEighth"
    TRIPLET_QUARTER = "TripletQuarter"
    TRIPLET_EIGHTH = "TripletEighth"

    def beats_per_cycle(self) -> float:
        """Return duration of one LFO cycle in quarter-note beats."""
        table = {
            TempoDivision.WHOLE: 4.0,
            TempoDivision.HALF: 2.0,
            TempoDivision.QUARTER: 1.0,
            TempoDivision.EIGHTH: 0.5,
            TempoDivision.SIXTEENTH: 0.25,
            TempoDivision.THIRTY_SECOND: 0.125,
            TempoDivision.DOTTED_HALF: 3.0,
            TempoDivision.DOTTED_QUARTER: 1.5,
            TempoDivision.DOTTED_EIGHTH: 0.75,
            TempoDivision.TRIPLET_QUARTER: 2.0 / 3.0,
            TempoDivision.TRIPLET_EIGHTH: 1.0 / 3.0,
        }
        return table[self]


@dataclass(frozen=True, slots=True)
class LfoRateHz:
    """Free-running LFO rate in Hertz."""

    hz: float


@dataclass(frozen=True, slots=True)
class LfoRateTempoSync:
    """Tempo-synced LFO rate."""

    bpm: float
    division: TempoDivision = TempoDivision.QUARTER


LfoRate = LfoRateHz | LfoRateTempoSync


class LfoPolarity(Enum):
    """LFO output range mapping."""

    BIPOLAR = "Bipolar"
    UNIPOLAR = "Unipolar"


@dataclass(frozen=True, slots=True)
class LfoConfig:
    """Configuration for ``LfoEngine``."""

    waveform: LfoWaveform = LfoWaveform.SINE
    rate: LfoRate = LfoRateHz(1.0)
    phase_offset: float = 0.0
    polarity: LfoPolarity = LfoPolarity.BIPOLAR
    seed: int = 0x4441_5730_315F_4C46


class LfoEngine:
    """Sample-accurate LFO generator."""

    def __init__(self, sample_rate_hz: float, config: LfoConfig) -> None:
        rate_hz = validate_sample_rate(sample_rate_hz)
        if not isinstance(config, LfoConfig):
            raise EnvelopeLfoError.out_of_range("config", "expected LfoConfig")
        if not isinstance(config.waveform, LfoWaveform):
            raise EnvelopeLfoError.out_of_range("waveform", "invalid LfoWaveform")
        if not isinstance(config.polarity, LfoPolarity):
            raise EnvelopeLfoError.out_of_range("polarity", "invalid LfoPolarity")
        seed = validate_int_range("seed", config.seed, 0, U64_MAX)
        phase_offset = validate_unit_interval("phase_offset", config.phase_offset)
        freq, clean_rate = self._resolve_frequency(rate_hz, config.rate)

        self._sample_rate_hz: float = rate_hz
        self._config: LfoConfig = LfoConfig(
            waveform=config.waveform,
            rate=clean_rate,
            phase_offset=phase_offset,
            polarity=config.polarity,
            seed=seed,
        )
        self._frequency_hz: float = freq
        self._phase_inc: float = freq / rate_hz
        self._phase: float = 0.0 if phase_offset >= 1.0 else phase_offset
        self._rng: SplitMix64 = SplitMix64(seed)
        self._sh_value: float = self._rng.next_bipolar_f64()

    @staticmethod
    def _resolve_frequency(
        sample_rate_hz: float, rate: LfoRate
    ) -> tuple[float, LfoRate]:
        nyquist = sample_rate_hz * 0.5
        if isinstance(rate, LfoRateHz):
            h = _validate_finite_raw("frequency_hz", rate.hz)
            if h < 0.0 or h > nyquist:
                raise EnvelopeLfoError.out_of_range(
                    "frequency_hz", f"must be in [0.0, {nyquist}], got {h}"
                )
            clean_h = _flush_denormal_unchecked(h)
            return clean_h, LfoRateHz(clean_h)
        if isinstance(rate, LfoRateTempoSync):
            if not isinstance(rate.division, TempoDivision):
                raise EnvelopeLfoError.out_of_range(
                    "division", "invalid TempoDivision"
                )
            b = _validate_finite_raw("bpm", rate.bpm)
            if b == 0.0:
                raise EnvelopeLfoError.zero_division("bpm")
            if b < MIN_BPM or b > MAX_BPM:
                raise EnvelopeLfoError.out_of_range(
                    "bpm", f"must be in [{MIN_BPM}, {MAX_BPM}], got {b}"
                )
            beats = rate.division.beats_per_cycle()
            f = (b / 60.0) / beats
            if not math.isfinite(f) or f > nyquist:
                raise EnvelopeLfoError.out_of_range(
                    "bpm",
                    f"derived LFO frequency {f} Hz exceeds Nyquist {nyquist} Hz",
                )
            return f, LfoRateTempoSync(bpm=b, division=rate.division)
        raise EnvelopeLfoError.out_of_range(
            "rate", "expected LfoRateHz or LfoRateTempoSync"
        )

    def set_rate(self, rate: LfoRate) -> None:
        """Update the LFO rate (Hz or tempo-synced)."""
        freq, clean_rate = self._resolve_frequency(self._sample_rate_hz, rate)
        self._config = LfoConfig(
            waveform=self._config.waveform,
            rate=clean_rate,
            phase_offset=self._config.phase_offset,
            polarity=self._config.polarity,
            seed=self._config.seed,
        )
        self._frequency_hz = freq
        self._phase_inc = freq / self._sample_rate_hz

    def set_sample_rate(self, sample_rate_hz: float) -> None:
        """Update the sample rate and recompute phase increment."""
        rate_hz = validate_sample_rate(sample_rate_hz)
        freq, clean_rate = self._resolve_frequency(rate_hz, self._config.rate)
        self._sample_rate_hz = rate_hz
        self._config = LfoConfig(
            waveform=self._config.waveform,
            rate=clean_rate,
            phase_offset=self._config.phase_offset,
            polarity=self._config.polarity,
            seed=self._config.seed,
        )
        self._frequency_hz = freq
        self._phase_inc = freq / rate_hz

    def reset_phase(self) -> None:
        """Reset phase to ``phase_offset`` and re-seed Sample-and-Hold state."""
        self._phase = (
            0.0 if self._config.phase_offset >= 1.0 else self._config.phase_offset
        )
        self._rng = SplitMix64(self._config.seed)
        self._sh_value = self._rng.next_bipolar_f64()

    def phase(self) -> float:
        """Return current normalized phase in ``[0.0, 1.0)``."""
        return self._phase

    def frequency_hz(self) -> float:
        """Return effective LFO frequency in Hertz."""
        return self._frequency_hz

    def next_sample(self) -> float:
        """Evaluate the current sample and advance phase by one sample interval."""
        p = self._phase
        wf = self._config.waveform
        if wf is LfoWaveform.SINE:
            bipolar = math.sin(math.tau * p)
        elif wf is LfoWaveform.TRIANGLE:
            if p < 0.25:
                bipolar = 4.0 * p
            elif p < 0.75:
                bipolar = 2.0 - 4.0 * p
            else:
                bipolar = 4.0 * p - 4.0
        elif wf is LfoWaveform.SAW_UP:
            bipolar = 2.0 * p - 1.0
        elif wf is LfoWaveform.SAW_DOWN:
            bipolar = 1.0 - 2.0 * p
        elif wf is LfoWaveform.SQUARE:
            bipolar = 1.0 if p < 0.5 else -1.0
        else:
            bipolar = self._sh_value

        if self._config.polarity is LfoPolarity.BIPOLAR:
            out = min(max(bipolar, -1.0), 1.0)
        else:
            out = min(max(0.5 * (bipolar + 1.0), 0.0), 1.0)

        next_p = self._phase + self._phase_inc
        if next_p >= 1.0:
            self._phase = next_p - math.floor(next_p)
            if wf is LfoWaveform.SAMPLE_AND_HOLD:
                self._sh_value = self._rng.next_bipolar_f64()
        else:
            self._phase = next_p

        return _flush_denormal_unchecked(out)

    def process_block(self, output: list[float]) -> None:
        """Fill ``output`` with LFO samples, bounded by ``MAX_BLOCK_FRAMES``."""
        if not isinstance(output, list):
            raise EnvelopeLfoError.out_of_range(
                "output", "output must be a mutable list"
            )
        validate_block_len(len(output))
        for i in range(len(output)):
            output[i] = self.next_sample()
