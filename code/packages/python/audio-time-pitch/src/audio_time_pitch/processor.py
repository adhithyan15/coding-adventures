"""Unified ``TimePitchProcessor``, WAV export, and peak estimator (``AUD02``)."""

from __future__ import annotations

import math
import struct
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum

from audio_time_pitch._fft import rfft_scalar
from audio_time_pitch.error import (
    MAX_INPUT_FRAMES,
    TimePitchError,
    WorkBudget,
    canonicalize_input_sample,
    checked_interleaved_len,
    checked_output_frames,
    validate_channels,
    validate_frame_size,
    validate_int_no_bool,
    validate_pitch_semitones,
    validate_sample_rate,
    validate_search_window,
    validate_time_ratio,
    validate_transient_threshold,
)
from audio_time_pitch.vocoder import (
    PhaseVocoder,
    PhaseVocoderConfig,
    WindowType,
    build_periodic_window,
)
from audio_time_pitch.wsola import WsolaConfig, WsolaTimeStretcher

PCM_MAX_CHANNELS: int = 8
PCM_MAX_SAMPLE_RATE_HZ: float = 192_000.0
PCM_MAX_SAMPLES: int = 2_880_000
PCM_MAX_DURATION_SECONDS: float = 60.0
PCM_MAX_WAV_BYTES: int = 67_108_864
_PCM16_MIN: int = -32_768
_PCM16_MAX: int = 32_767


class TimePitchMode(Enum):
    """Processing algorithm selected by ``TimePitchProcessor``."""

    WSOLA = "Wsola"
    PHASE_VOCODER = "PhaseVocoder"


@dataclass(frozen=True, slots=True)
class TimePitchConfig:
    """Unified configuration for ``TimePitchProcessor``."""

    mode: TimePitchMode = TimePitchMode.WSOLA
    sample_rate_hz: float = 48_000.0
    channels: int = 1
    time_ratio: float = 1.0
    pitch_semitones: float = 0.0
    frame_size: int = 1_024
    search_window: int = 256
    window: WindowType = WindowType.HANN
    phase_locking: bool = True
    transient_reset: bool = True
    transient_threshold: float = 2.5
    formant_preserving: bool = False
    cepstral_order: int = 32

    def validate(self) -> TimePitchConfig:
        """Validate configuration upfront."""
        if not isinstance(self.mode, TimePitchMode):
            raise TimePitchError.invalid_parameter("mode", "must be a TimePitchMode")
        if not isinstance(self.window, WindowType):
            raise TimePitchError.invalid_parameter("window", "must be a WindowType")
        if not isinstance(self.phase_locking, bool):
            raise TimePitchError.invalid_parameter("phase_locking", "must be a bool")
        if not isinstance(self.transient_reset, bool):
            raise TimePitchError.invalid_parameter("transient_reset", "must be a bool")
        if not isinstance(self.formant_preserving, bool):
            raise TimePitchError.invalid_parameter(
                "formant_preserving", "must be a bool"
            )
        co = validate_int_no_bool("cepstral_order", self.cepstral_order)
        if co < 4 or co > 128:
            raise TimePitchError.out_of_range(
                "cepstral_order", f"{co} out of [4, 128]"
            )
        sr = validate_sample_rate(self.sample_rate_hz)
        ch = validate_channels(self.channels)
        ratio = validate_time_ratio(self.time_ratio)
        pitch = validate_pitch_semitones(self.pitch_semitones)
        fs = validate_frame_size(self.frame_size)
        sw = validate_search_window(self.search_window)
        tt = validate_transient_threshold(self.transient_threshold)
        if self.mode is TimePitchMode.WSOLA and pitch != 0.0:
            raise TimePitchError.invalid_parameter(
                "pitch_semitones",
                "WSOLA mode does not support pitch shifting; use PhaseVocoder",
            )
        return TimePitchConfig(
            mode=self.mode,
            sample_rate_hz=sr,
            channels=ch,
            time_ratio=ratio,
            pitch_semitones=pitch,
            frame_size=fs,
            search_window=sw,
            window=self.window,
            phase_locking=self.phase_locking,
            transient_reset=self.transient_reset,
            transient_threshold=tt,
            formant_preserving=self.formant_preserving,
            cepstral_order=co,
        )


def _quantize_pcm16(sample: float) -> int:
    bounded = min(1.0, max(-1.0, sample))
    if bounded >= 0.0:
        raw = int(round(bounded * _PCM16_MAX))
    else:
        raw = int(round(bounded * abs(_PCM16_MIN)))
    return max(_PCM16_MIN, min(_PCM16_MAX, raw))


class TimePitchProcessor:
    """Unified streaming-safe time-stretching and pitch-shifting processor."""

    __slots__ = ("_mode", "_inner")

    def __init__(self, config: TimePitchConfig) -> None:
        if not isinstance(config, TimePitchConfig):
            raise TimePitchError.invalid_parameter(
                "config", "must be a TimePitchConfig"
            )
        v = config.validate()
        self._mode = v.mode
        if v.mode is TimePitchMode.WSOLA:
            self._inner: WsolaTimeStretcher | PhaseVocoder = WsolaTimeStretcher(
                WsolaConfig(
                    sample_rate_hz=v.sample_rate_hz,
                    channels=v.channels,
                    time_ratio=v.time_ratio,
                    frame_size=v.frame_size,
                    search_window=v.search_window,
                )
            )
        else:
            self._inner = PhaseVocoder(
                PhaseVocoderConfig(
                    sample_rate_hz=v.sample_rate_hz,
                    channels=v.channels,
                    time_ratio=v.time_ratio,
                    pitch_semitones=v.pitch_semitones,
                    frame_size=v.frame_size,
                    window=v.window,
                    phase_locking=v.phase_locking,
                    transient_reset=v.transient_reset,
                    transient_threshold=v.transient_threshold,
                    formant_preserving=v.formant_preserving,
                    cepstral_order=v.cepstral_order,
                )
            )

    def mode(self) -> TimePitchMode:
        """Active processing mode."""
        return self._mode

    def total_in_frames(self) -> int:
        """Total input frames accepted since construction / ``reset``."""
        return self._inner.total_in_frames()

    def total_out_frames(self) -> int:
        """Total output frames emitted since construction / ``reset``."""
        return self._inner.total_out_frames()

    def process(self, input_samples: Sequence[float]) -> list[float]:
        """Process interleaved audio frames; leaves state unchanged on error."""
        return self._inner.process(input_samples)

    def flush(self) -> list[float]:
        """Flush buffered audio at end of stream."""
        return self._inner.flush()

    def reset(self) -> None:
        """Reset streaming buffers and cursors."""
        self._inner.reset()

    @classmethod
    def render_offline(
        cls, config: TimePitchConfig, input_samples: Sequence[float]
    ) -> list[float]:
        """Single-shot offline rendering helper."""
        if not isinstance(config, TimePitchConfig):
            raise TimePitchError.invalid_parameter(
                "config", "must be a TimePitchConfig"
            )
        v = config.validate()
        if v.mode is TimePitchMode.WSOLA:
            return WsolaTimeStretcher.render_offline(
                WsolaConfig(
                    sample_rate_hz=v.sample_rate_hz,
                    channels=v.channels,
                    time_ratio=v.time_ratio,
                    frame_size=v.frame_size,
                    search_window=v.search_window,
                ),
                input_samples,
            )
        return PhaseVocoder.render_offline(
            PhaseVocoderConfig(
                sample_rate_hz=v.sample_rate_hz,
                channels=v.channels,
                time_ratio=v.time_ratio,
                pitch_semitones=v.pitch_semitones,
                frame_size=v.frame_size,
                window=v.window,
                phase_locking=v.phase_locking,
                transient_reset=v.transient_reset,
                transient_threshold=v.transient_threshold,
                formant_preserving=v.formant_preserving,
                cepstral_order=v.cepstral_order,
            ),
            input_samples,
        )

    @classmethod
    def render_offline_wav(
        cls, config: TimePitchConfig, input_samples: Sequence[float]
    ) -> bytes:
        """Render offline and serialize as canonical 16-bit PCM RIFF/WAVE bytes."""
        if not isinstance(config, TimePitchConfig):
            raise TimePitchError.invalid_parameter(
                "config", "must be a TimePitchConfig"
            )
        v = config.validate()
        if isinstance(input_samples, (str, bytes, bytearray)) or not isinstance(
            input_samples, Sequence
        ):
            raise TimePitchError.shape_mismatch("input must be a sequence of floats")
        if len(input_samples) % v.channels != 0:
            raise TimePitchError.shape_mismatch(
                f"input length {len(input_samples)} not divisible by {v.channels}"
            )
        input_frames = len(input_samples) // v.channels
        if input_frames == 0:
            raise TimePitchError.pcm_export_error(
                "cannot export empty audio buffer to WAV"
            )
        if v.channels > PCM_MAX_CHANNELS:
            raise TimePitchError.pcm_export_error(
                f"channels {v.channels} exceeds MAX_CHANNELS ({PCM_MAX_CHANNELS})"
            )
        if v.sample_rate_hz > PCM_MAX_SAMPLE_RATE_HZ:
            raise TimePitchError.pcm_export_error(
                f"sample rate {v.sample_rate_hz} exceeds {PCM_MAX_SAMPLE_RATE_HZ}"
            )
        sr_int = round(v.sample_rate_hz)
        if abs(v.sample_rate_hz - float(sr_int)) > 1.0e-9:
            raise TimePitchError.pcm_export_error(
                f"sample_rate_hz {v.sample_rate_hz} must be integer-valued for WAV"
            )
        est_out = checked_output_frames(input_frames, v.time_ratio)
        est_samples = checked_interleaved_len(est_out, v.channels)
        if est_samples > PCM_MAX_SAMPLES:
            raise TimePitchError.pcm_export_error(
                f"estimated sample count {est_samples} exceeds {PCM_MAX_SAMPLES}"
            )
        est_dur = float(est_samples) / v.sample_rate_hz
        if est_dur > PCM_MAX_DURATION_SECONDS:
            raise TimePitchError.pcm_export_error(
                f"estimated duration {est_dur:.3f}s exceeds {PCM_MAX_DURATION_SECONDS}s"
            )
        data_bytes = est_samples * 2
        if 44 + data_bytes > PCM_MAX_WAV_BYTES:
            raise TimePitchError.pcm_export_error(
                f"estimated WAV size exceeds {PCM_MAX_WAV_BYTES} bytes"
            )

        rendered = cls.render_offline(v, input_samples)
        out_samples = len(rendered)
        actual_data_bytes = out_samples * 2
        block_align = v.channels * 2
        header = struct.pack(
            "<4sI4s4sIHHIIHH4sI",
            b"RIFF",
            36 + actual_data_bytes,
            b"WAVE",
            b"fmt ",
            16,
            1,
            v.channels,
            sr_int,
            sr_int * block_align,
            block_align,
            16,
            b"data",
            actual_data_bytes,
        )
        pcm = [_quantize_pcm16(s) for s in rendered]
        return header + struct.pack(f"<{len(pcm)}h", *pcm)


def measure_peak_frequency_hz(
    signal: Sequence[float],
    sample_rate_hz: float,
    n_fft: int,
) -> float:
    """Estimate dominant spectral peak frequency in Hz via STFT + parabolic interp."""
    sr = validate_sample_rate(sample_rate_hz)
    nf = validate_frame_size(n_fft)
    if isinstance(signal, (str, bytes, bytearray)) or not isinstance(signal, Sequence):
        raise TimePitchError.shape_mismatch("signal must be a sequence of floats")
    if len(signal) > MAX_INPUT_FRAMES:
        raise TimePitchError.limit_exceeded(
            "MAX_INPUT_FRAMES", len(signal), MAX_INPUT_FRAMES
        )
    if len(signal) < nf:
        raise TimePitchError.invalid_parameter(
            "signal", f"signal length {len(signal)} < n_fft {nf}"
        )

    budget = WorkBudget()
    budget.charge(len(signal))
    clean = [canonicalize_input_sample(s) for s in signal]

    hop = max(1, nf // 2)
    win = build_periodic_window(WindowType.HANN, nf)
    bins = nf // 2 + 1
    avg_mag = [0.0] * bins
    num_frames = 0
    pos = 0
    while pos + nf <= len(clean):
        budget.charge(nf)
        frame = [clean[pos + i] * win[i] for i in range(nf)]
        spec = rfft_scalar(frame, budget)
        budget.charge(bins)
        for k in range(bins):
            avg_mag[k] += math.hypot(spec[2 * k], spec[2 * k + 1])
        num_frames += 1
        pos += hop

    if num_frames == 0:
        raise TimePitchError.invalid_parameter("signal", "no STFT frames produced")

    best_k = 1
    best_mag = -1.0
    budget.charge(bins)
    for k in range(1, bins):
        if avg_mag[k] > best_mag:
            best_mag = avg_mag[k]
            best_k = k

    delta = 0.0
    if 0 < best_k < bins - 1:
        y_l = avg_mag[best_k - 1]
        y_c = avg_mag[best_k]
        y_r = avg_mag[best_k + 1]
        denom = y_l - 2.0 * y_c + y_r
        if abs(denom) > 1.0e-20:
            delta = max(-0.5, min(0.5, 0.5 * (y_l - y_r) / denom))

    return (float(best_k) + delta) * sr / float(nf)
