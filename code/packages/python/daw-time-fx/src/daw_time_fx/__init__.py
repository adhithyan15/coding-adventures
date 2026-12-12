"""DAW06 Studio Time & Modulation FX (``daw-time-fx``).

Pure Python, zero-dependency DSP processors for digital audio workstations:
- ``TapeDelay``, ``TapeDelayConfig``, ``DelayMode``
- ``Chorus``, ``ChorusConfig``
- ``ThroughZeroFlanger``, ``ThroughZeroFlangerConfig``
- ``Phaser``, ``PhaserConfig``
- ``FdnReverb``, ``FdnReverbConfig``, ``FdnMatrix``
"""

from __future__ import annotations

from daw_time_fx.chorus import Chorus, ChorusConfig
from daw_time_fx.delay import DelayMode, TapeDelay, TapeDelayConfig
from daw_time_fx.error import (
    FDN_CHANNELS,
    MAX_BLOCK_FRAMES,
    MAX_CHANNELS,
    MAX_CHORUS_BASE_DELAY_MS,
    MAX_DELAY_SECONDS,
    MAX_DRIVE,
    MAX_FEEDBACK,
    MAX_FLANGER_DELAY_MS,
    MAX_LFO_RATE_HZ,
    MAX_MOD_DEPTH_MS,
    MAX_PRE_DELAY_MS,
    MAX_ROOM_SIZE,
    MAX_RT60_SECONDS,
    MAX_SAMPLE_RATE_HZ,
    MAX_STAGES,
    MAX_VOICES,
    MIN_ROOM_SIZE,
    MIN_RT60_SECONDS,
    MIN_SAMPLE_RATE_HZ,
    NYQUIST_GUARD_RATIO,
    SUBNORMAL_THRESHOLD,
    TimeFxError,
    flush_denormal,
    seconds_to_samples_checked,
    validate_channels,
    validate_feedback,
    validate_finite,
    validate_nyquist_freq,
    validate_positive_bounded,
    validate_range,
    validate_sample_rate,
)
from daw_time_fx.flanger import ThroughZeroFlanger, ThroughZeroFlangerConfig
from daw_time_fx.phaser import Phaser, PhaserConfig
from daw_time_fx.reverb import FdnMatrix, FdnReverb, FdnReverbConfig

__all__ = [
    "FDN_CHANNELS",
    "MAX_BLOCK_FRAMES",
    "MAX_CHANNELS",
    "MAX_CHORUS_BASE_DELAY_MS",
    "MAX_DELAY_SECONDS",
    "MAX_DRIVE",
    "MAX_FEEDBACK",
    "MAX_FLANGER_DELAY_MS",
    "MAX_LFO_RATE_HZ",
    "MAX_MOD_DEPTH_MS",
    "MAX_PRE_DELAY_MS",
    "MAX_ROOM_SIZE",
    "MAX_RT60_SECONDS",
    "MAX_SAMPLE_RATE_HZ",
    "MAX_STAGES",
    "MAX_VOICES",
    "MIN_ROOM_SIZE",
    "MIN_RT60_SECONDS",
    "MIN_SAMPLE_RATE_HZ",
    "NYQUIST_GUARD_RATIO",
    "SUBNORMAL_THRESHOLD",
    "Chorus",
    "ChorusConfig",
    "DelayMode",
    "FdnMatrix",
    "FdnReverb",
    "FdnReverbConfig",
    "Phaser",
    "PhaserConfig",
    "TapeDelay",
    "TapeDelayConfig",
    "ThroughZeroFlanger",
    "ThroughZeroFlangerConfig",
    "TimeFxError",
    "flush_denormal",
    "seconds_to_samples_checked",
    "validate_channels",
    "validate_feedback",
    "validate_finite",
    "validate_nyquist_freq",
    "validate_positive_bounded",
    "validate_range",
    "validate_sample_rate",
]
