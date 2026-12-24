"""Unit tests for audio-time-pitch (AUD02)."""

from __future__ import annotations

import math

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_time_pitch import (
    MAX_CHANNELS,
    MAX_SAMPLE_AMPLITUDE,
    SUBNORMAL_THRESHOLD,
    BeatAnchor,
    PhaseVocoder,
    PhaseVocoderConfig,
    PitchShifter,
    PitchShifterConfig,
    TimePitchConfig,
    TimePitchMode,
    TimePitchProcessor,
    VarispeedResampler,
    WindowType,
    WsolaConfig,
    WsolaTimeStretcher,
    beat_sync_warp,
    measure_peak_frequency_hz,
    tempo_ramp_warp,
    varispeed_ramp,
    varispeed_resample,
)


def _sine_wave(freq: float, sr: float, frames: int, amp: float = 0.5) -> list[float]:
    return [
        amp * math.sin(2.0 * math.pi * freq * float(i) / sr) for i in range(frames)
    ]


def test_wsola_stretch_preserves_pitch_and_streaming_16ch() -> None:
    sr = 48_000.0
    frames = 12_000
    sig = _sine_wave(440.0, sr, frames)
    out = WsolaTimeStretcher.render_offline(
        WsolaConfig(
            sample_rate_hz=sr,
            channels=1,
            time_ratio=2.0,
            frame_size=512,
            search_window=128,
        ),
        sig,
    )
    assert len(out) == 2 * frames
    measured = measure_peak_frequency_hz(out[2048:-2048], sr, 1024)
    assert abs(measured - 440.0) <= 6.0

    # 16-channel streaming with dynamic ratio change + reset
    ch = MAX_CHANNELS
    n_f = 1_024
    inter = [
        0.25 * math.sin(2.0 * math.pi * (220.0 + 20.0 * c) * f / sr)
        for f in range(n_f)
        for c in range(ch)
    ]
    proc = WsolaTimeStretcher(
        WsolaConfig(
            sample_rate_hz=sr,
            channels=ch,
            time_ratio=1.5,
            frame_size=256,
            search_window=64,
        )
    )
    assert proc.config().channels == ch
    streamed: list[float] = []
    step = 300 * ch
    for i in range(0, len(inter), step):
        streamed.extend(proc.process(inter[i : i + step]))
    assert proc.total_in_frames() == n_f
    streamed.extend(proc.flush())
    assert len(streamed) == round(n_f * 1.5) * ch
    for s in streamed:
        assert math.isfinite(s)
        assert s == 0.0 or abs(s) >= SUBNORMAL_THRESHOLD
        assert abs(s) <= MAX_SAMPLE_AMPLITUDE
        assert not (s == 0.0 and math.copysign(1.0, s) == -1.0)

    proc.set_time_ratio(0.5)
    proc.reset()
    assert proc.total_in_frames() == 0 and proc.total_out_frames() == 0
    assert proc.flush() == []


def test_phase_vocoder_pitch_stretch_transient_and_formant() -> None:
    sr = 48_000.0
    frames = 12_000
    sig = _sine_wave(440.0, sr, frames)

    out_pitch = TimePitchProcessor.render_offline(
        TimePitchConfig(
            mode=TimePitchMode.PHASE_VOCODER,
            sample_rate_hz=sr,
            channels=1,
            time_ratio=1.0,
            pitch_semitones=12.0,
            frame_size=1024,
            phase_locking=True,
            transient_reset=True,
        ),
        sig,
    )
    assert len(out_pitch) == frames
    measured = measure_peak_frequency_hz(out_pitch[2048:-2048], sr, 1024)
    assert abs(measured - 880.0) <= 10.0

    # Non-locked mode + alternate window types + 0.5x shrink
    for wt in (WindowType.RECTANGULAR, WindowType.HAMMING, WindowType.BLACKMAN):
        out_w = PhaseVocoder.render_offline(
            PhaseVocoderConfig(
                sample_rate_hz=sr,
                channels=1,
                time_ratio=0.75,
                pitch_semitones=0.0,
                frame_size=512,
                window=wt,
                phase_locking=False,
            ),
            sig[:4096],
        )
        assert len(out_w) == round(4096 * 0.75)

    # Formant-preserving pitch shifter on a rich harmonic + formant-shaped signal
    # Fundamental 200 Hz with a strong 2000 Hz formant resonance
    voiced = [
        0.3 * math.sin(2.0 * math.pi * 200.0 * i / sr)
        + 0.45 * math.sin(2.0 * math.pi * 2000.0 * i / sr)
        for i in range(6_000)
    ]
    shifter = PitchShifter(
        PitchShifterConfig(
            sample_rate_hz=sr,
            channels=1,
            pitch_semitones=5.0,
            frame_size=512,
            formant_preserving=True,
            cepstral_order=24,
        )
    )
    shifted = shifter.process(voiced)
    shifted.extend(shifter.flush())
    assert len(shifted) == len(voiced)
    shifter.set_pitch_semitones(-3.0)
    shifter.reset()
    shifted2 = PitchShifter.render_offline(
        PitchShifterConfig(sample_rate_hz=sr, pitch_semitones=-3.0, frame_size=512),
        voiced[:2048],
    )
    assert len(shifted2) == 2048

    # Transient preservation
    burst = [0.0] * 4096
    for i in range(2048, 2112):
        burst[i] = 0.9 * math.exp(-float(i - 2048) / 16.0)
    out_t = PhaseVocoder.render_offline(
        PhaseVocoderConfig(
            sample_rate_hz=sr,
            time_ratio=1.5,
            frame_size=256,
            transient_reset=True,
            transient_threshold=2.0,
        ),
        burst,
    )
    assert len(out_t) == 6144
    assert max(abs(x) for x in out_t) > 0.2


def test_unified_processor_wav_and_warping() -> None:
    sr = 48_000.0
    sig = _sine_wave(440.0, sr, 4_800, 0.4)

    proc = TimePitchProcessor(
        TimePitchConfig(
            mode=TimePitchMode.PHASE_VOCODER,
            sample_rate_hz=sr,
            time_ratio=1.25,
            pitch_semitones=2.0,
            frame_size=512,
        )
    )
    assert proc.mode() is TimePitchMode.PHASE_VOCODER
    y = proc.process(sig[:2400])
    assert proc.total_in_frames() == 2400
    y.extend(proc.process(sig[2400:]))
    y.extend(proc.flush())
    assert len(y) == 6000
    assert proc.total_out_frames() == 0
    proc.reset()

    wav = TimePitchProcessor.render_offline_wav(
        TimePitchConfig(
            mode=TimePitchMode.WSOLA,
            sample_rate_hz=sr,
            time_ratio=1.25,
            frame_size=512,
            search_window=128,
        ),
        sig,
    )
    assert wav[:4] == b"RIFF" and wav[8:12] == b"WAVE"

    # Varispeed resampling & ramp
    vs = VarispeedResampler(sr, 1, 2.0)
    assert vs.speed_ratio() == 2.0
    out_vs = vs.process(_sine_wave(440.0, sr, 4_000))
    assert len(out_vs) == 2_000
    f_vs = measure_peak_frequency_hz(out_vs[256:-256], sr, 512)
    assert abs(f_vs - 880.0) <= 15.0
    vs.set_speed_ratio(0.5)
    out_slow = varispeed_resample(
        _sine_wave(440.0, sr, 2_000), 1, 0.5, sample_rate_hz=sr
    )
    assert len(out_slow) == 4_000
    out_ramp = varispeed_ramp(sig, 1, 0.8, 1.5, sample_rate_hz=sr)
    assert 3_000 < len(out_ramp) < 5_500

    # Tempo ramp warp & beat-sync warp
    tr_out = tempo_ramp_warp(sig, 1, 0.8, 1.6, sample_rate_hz=sr, frame_size=256)
    assert 4_000 < len(tr_out) < 7_500

    anchors = [
        BeatAnchor(0, 0),
        BeatAnchor(2_400, 3_600),
        BeatAnchor(4_800, 4_800),
    ]
    bs_out = beat_sync_warp(sig, 1, anchors, sample_rate_hz=sr, frame_size=256)
    assert len(bs_out) == 4_800


def register_tests(suite: Suite) -> None:
    """Register all unit tests."""
    register_module_tests(suite, "unit", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
