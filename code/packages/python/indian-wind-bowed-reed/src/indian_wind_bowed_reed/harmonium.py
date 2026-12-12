"""Harmonium — Indian hand-pumped free-reed aerophone (`IND03`).

Combines:
- Coupled leaky bellows pressure reservoir (``pump_bellows``, ``set_pump_rate``)
- Switchable **22-Shruti** (just-intonation Bharata ratios) and **12-TET** tuning
- Up to ``MAX_VOICES = 32`` pre-allocated polyphonic voices
- Single / Dual / Triple free-reed bank with subtle reed-beat detune and
  optional octave coupler
- Up to ``MAX_DRONE_STOPS = 4`` independent drone coupler stops
- Passive wooden cabinet ``FormantBank`` (``<= MAX_FORMANTS = 16``, ``|p| < 1``)
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from enum import Enum

from indian_wind_bowed_reed.bore import DcBlocker, FormantBank, FormantSpec
from indian_wind_bowed_reed.error import (
    MAX_DETUNE_CENTS,
    MAX_DRONE_STOPS,
    MAX_FORMANTS,
    MAX_VOICES,
    U64_MAX,
    InstrumentError,
    cents_to_ratio,
    clamp_derived_freq_hz,
    flush_denormal_unchecked,
    safe_soft_clip,
    validate_frequency_hz,
    validate_int_range,
    validate_output_list,
    validate_positive_range_finite,
    validate_range_finite,
    validate_sample_rate,
    validate_sequence,
)

SHRUTI_22_RATIOS: tuple[float, ...] = (
    1.0,  # 0: Sa
    256.0 / 243.0,  # 1: Ati-komal Re
    16.0 / 15.0,  # 2: Komal Re
    10.0 / 9.0,  # 3: Shuddha Re (low)
    9.0 / 8.0,  # 4: Shuddha Re (high)
    32.0 / 27.0,  # 5: Komal Ga (low)
    6.0 / 5.0,  # 6: Komal Ga (high)
    5.0 / 4.0,  # 7: Shuddha Ga (low)
    81.0 / 64.0,  # 8: Shuddha Ga (high)
    4.0 / 3.0,  # 9: Shuddha Ma (low)
    27.0 / 20.0,  # 10: Shuddha Ma (high)
    45.0 / 32.0,  # 11: Tivra Ma (low)
    729.0 / 512.0,  # 12: Tivra Ma (high)
    3.0 / 2.0,  # 13: Pa
    128.0 / 81.0,  # 14: Komal Dha (low)
    8.0 / 5.0,  # 15: Komal Dha (high)
    5.0 / 3.0,  # 16: Shuddha Dha (low)
    27.0 / 16.0,  # 17: Shuddha Dha (high)
    16.0 / 9.0,  # 18: Komal Ni (low)
    9.0 / 5.0,  # 19: Komal Ni (high)
    15.0 / 8.0,  # 20: Shuddha Ni (low)
    243.0 / 128.0,  # 21: Shuddha Ni (high)
)
"""Canonical 22-Shruti just-intonation ratios relative to Shadja (``Sa = 1/1``)."""


class TuningSystem(Enum):
    """Pitch tuning system for :class:`Harmonium`."""

    TWELVE_TET = "TwelveTet"
    SHRUTI_22 = "Shruti22"


class ReedBankMode(Enum):
    """Free-reed multiplicity per key voice."""

    SINGLE = "Single"
    DUAL = "Dual"
    TRIPLE = "Triple"


@dataclass(slots=True)
class DroneStop:
    """Configuration for one of the 4 independent drone coupler stops."""

    enabled: bool = False
    degree: int = 0
    octave_offset: int = 0
    gain: float = 0.0

    def validate(self, tuning: TuningSystem) -> DroneStop:
        """Validate drone stop parameters against ``tuning``."""
        if not isinstance(tuning, TuningSystem):
            raise InstrumentError.invalid_configuration(
                "tuning must be a TuningSystem"
            )
        if not isinstance(self.enabled, bool):
            raise InstrumentError.invalid_configuration(
                "drone_stop.enabled must be a bool"
            )
        max_deg = 12 if tuning is TuningSystem.TWELVE_TET else 22
        if isinstance(self.degree, bool) or not isinstance(self.degree, int):
            raise InstrumentError.out_of_range(
                "drone_stop.degree", f"must be an integer in [0, {max_deg - 1}]"
            )
        if self.degree < 0 or self.degree >= max_deg:
            raise InstrumentError.out_of_range(
                "drone_stop.degree", f"must be < {max_deg}, got {self.degree}"
            )
        octave_offset = validate_int_range(
            "drone_stop.octave_offset", self.octave_offset, -3, 3
        )
        gain = validate_range_finite("drone_stop.gain", self.gain, 0.0, 1.0)
        return DroneStop(
            enabled=self.enabled,
            degree=self.degree,
            octave_offset=octave_offset,
            gain=gain,
        )


@dataclass(slots=True)
class HarmoniumConfig:
    """Configuration for a :class:`Harmonium` free-reed synthesizer."""

    sample_rate_hz: float
    sa_freq_hz: float
    tuning: TuningSystem = TuningSystem.SHRUTI_22
    reed_mode: ReedBankMode = ReedBankMode.DUAL
    reed_detune_cents: float = 4.5
    octave_coupler: bool = False
    bellows_capacity: float = 1.0
    bellows_leak_rate: float = 0.45
    box_formants: list[FormantSpec] = field(default_factory=list)
    box_mix: float = 0.55

    @classmethod
    def default_box_formants_for(
        cls, sample_rate_hz: float
    ) -> list[FormantSpec]:
        """Default wooden box formants adapted for ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        nyq_safe = min(sr * 0.42, 20_000.0)
        specs = (
            FormantSpec(freq_hz=220.0, bandwidth_hz=90.0, gain=0.9),
            FormantSpec(freq_hz=490.0, bandwidth_hz=140.0, gain=1.25),
            FormantSpec(freq_hz=1_100.0, bandwidth_hz=210.0, gain=1.10),
            FormantSpec(freq_hz=2_150.0, bandwidth_hz=320.0, gain=0.85),
        )
        return [s for s in specs if s.freq_hz <= nyq_safe]

    @classmethod
    def default_for(cls, sample_rate_hz: float) -> HarmoniumConfig:
        """Sensible default Harmonium configuration tuned to C4 Sa (261.63 Hz)."""
        sr = validate_sample_rate(sample_rate_hz)
        box_formants = cls.default_box_formants_for(sr)
        return cls(
            sample_rate_hz=sr,
            sa_freq_hz=min(261.625_565_300_598_6, sr * 0.40),
            box_formants=box_formants,
        )

    def validate(self) -> HarmoniumConfig:
        """Validate and canonicalize all fields."""
        sr = validate_sample_rate(self.sample_rate_hz)
        sa_freq_hz = validate_frequency_hz("sa_freq_hz", self.sa_freq_hz, sr)
        if not isinstance(self.tuning, TuningSystem):
            raise InstrumentError.invalid_configuration(
                "tuning must be a TuningSystem"
            )
        if not isinstance(self.reed_mode, ReedBankMode):
            raise InstrumentError.invalid_configuration(
                "reed_mode must be a ReedBankMode"
            )
        if not isinstance(self.octave_coupler, bool):
            raise InstrumentError.invalid_configuration(
                "octave_coupler must be a bool"
            )
        reed_detune_cents = validate_range_finite(
            "reed_detune_cents", self.reed_detune_cents, 0.0, MAX_DETUNE_CENTS
        )
        bellows_capacity = validate_positive_range_finite(
            "bellows_capacity", self.bellows_capacity, 0.1, 4.0
        )
        bellows_leak_rate = validate_positive_range_finite(
            "bellows_leak_rate", self.bellows_leak_rate, 0.01, 5.0
        )
        box_mix = validate_range_finite("box_mix", self.box_mix, 0.0, 1.0)

        seq = validate_sequence("box_formants", self.box_formants)
        if len(seq) > MAX_FORMANTS:
            raise InstrumentError.limit_exceeded(
                "MAX_FORMANTS", len(seq), MAX_FORMANTS
            )
        clean_formants: list[FormantSpec] = []
        for spec in seq:
            if not isinstance(spec, FormantSpec):
                raise InstrumentError.invalid_configuration(
                    "all box_formants entries must be FormantSpec instances"
                )
            clean_formants.append(spec.validate(sr))

        return HarmoniumConfig(
            sample_rate_hz=sr,
            sa_freq_hz=sa_freq_hz,
            tuning=self.tuning,
            reed_mode=self.reed_mode,
            reed_detune_cents=reed_detune_cents,
            octave_coupler=self.octave_coupler,
            bellows_capacity=bellows_capacity,
            bellows_leak_rate=bellows_leak_rate,
            box_formants=clean_formants,
            box_mix=box_mix,
        )


class _HarmoniumVoice:
    __slots__ = (
        "active",
        "releasing",
        "degree",
        "octave_offset",
        "base_freq_hz",
        "velocity",
        "envelope",
        "age",
        "phases",
    )

    def __init__(self) -> None:
        self.reset()

    def reset(self) -> None:
        self.active: bool = False
        self.releasing: bool = False
        self.degree: int = 0
        self.octave_offset: int = 0
        self.base_freq_hz: float = 261.625_565_300_598_6
        self.velocity: float = 0.0
        self.envelope: float = 0.0
        self.age: int = 0
        self.phases: list[float] = [0.0, 0.0, 0.0, 0.0]


class _DroneSlot:
    __slots__ = ("stop", "freq_hz", "phases")

    def __init__(self) -> None:
        self.stop: DroneStop = DroneStop()
        self.freq_hz: float = 261.625_565_300_598_6
        self.phases: list[float] = [0.0, 0.0, 0.0]


class Harmonium:
    """Polyphonic hand-pumped Indian Harmonium synthesizer."""

    __slots__ = (
        "_sample_rate_hz",
        "_sa_freq_hz",
        "_tuning",
        "_reed_mode",
        "_reed_detune_cents",
        "_octave_coupler",
        "_bellows_capacity",
        "_bellows_leak_rate",
        "_bellows_pressure",
        "_pump_rate",
        "_box_mix",
        "_voices",
        "_drones",
        "_box_formants",
        "_dc_blocker",
        "_note_counter",
    )

    def __init__(self, config: HarmoniumConfig) -> None:
        if not isinstance(config, HarmoniumConfig):
            raise InstrumentError.invalid_configuration(
                "config must be a HarmoniumConfig"
            )
        cfg = config.validate()
        self._sample_rate_hz: float = cfg.sample_rate_hz
        self._sa_freq_hz: float = cfg.sa_freq_hz
        self._tuning: TuningSystem = cfg.tuning
        self._reed_mode: ReedBankMode = cfg.reed_mode
        self._reed_detune_cents: float = cfg.reed_detune_cents
        self._octave_coupler: bool = cfg.octave_coupler
        self._bellows_capacity: float = cfg.bellows_capacity
        self._bellows_leak_rate: float = cfg.bellows_leak_rate
        self._bellows_pressure: float = 0.0
        self._pump_rate: float = 0.0
        self._box_mix: float = cfg.box_mix
        self._voices: list[_HarmoniumVoice] = [
            _HarmoniumVoice() for _ in range(MAX_VOICES)
        ]
        self._drones: list[_DroneSlot] = [
            _DroneSlot() for _ in range(MAX_DRONE_STOPS)
        ]
        self._box_formants: FormantBank = FormantBank(
            cfg.box_formants, cfg.sample_rate_hz
        )
        self._dc_blocker: DcBlocker = DcBlocker(0.995)
        self._note_counter: int = 0

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hz."""
        return self._sample_rate_hz

    def bellows_pressure(self) -> float:
        """Current bellows pressure in ``[0.0, 1.5]``."""
        return self._bellows_pressure

    def tuning(self) -> TuningSystem:
        """Active tuning system (``SHRUTI_22`` or ``TWELVE_TET``)."""
        return self._tuning

    def drone_stop(self, index: int) -> DroneStop:
        """Inspect one of the ``MAX_DRONE_STOPS = 4`` drone stop configurations."""
        if isinstance(index, bool) or not isinstance(index, int):
            raise InstrumentError.out_of_range(
                "index", f"must be an integer in [0, {MAX_DRONE_STOPS - 1}]"
            )
        if index < 0 or index >= MAX_DRONE_STOPS:
            raise InstrumentError.invalid_voice_index(index, MAX_DRONE_STOPS)
        s = self._drones[index].stop
        return DroneStop(
            enabled=s.enabled,
            degree=s.degree,
            octave_offset=s.octave_offset,
            gain=s.gain,
        )

    def active_voice_count(self) -> int:
        """Count of currently sounding voices (``<= MAX_VOICES = 32``)."""
        return sum(1 for v in self._voices if v.active)

    def tuning_freq_hz(self, degree: int, octave_offset: int) -> float:
        """Compute clamped frequency in Hz for ``(degree, octave_offset)``."""
        oct_off = validate_int_range("octave_offset", octave_offset, -3, 3)
        if isinstance(degree, bool) or not isinstance(degree, int):
            raise InstrumentError.out_of_range(
                "degree", "degree must be a non-negative integer"
            )
        if self._tuning is TuningSystem.TWELVE_TET:
            if degree < 0 or degree >= 12:
                raise InstrumentError.out_of_range(
                    "degree", f"TwelveTet degree must be < 12, got {degree}"
                )
            ratio = math.pow(2.0, float(degree) / 12.0)
        else:
            if degree < 0 or degree >= 22:
                raise InstrumentError.out_of_range(
                    "degree", f"Shruti22 degree must be < 22, got {degree}"
                )
            ratio = SHRUTI_22_RATIOS[degree]
        oct_mult = math.pow(2.0, oct_off)
        return clamp_derived_freq_hz(
            self._sa_freq_hz * ratio * oct_mult, self._sample_rate_hz
        )

    def set_tuning(self, tuning: TuningSystem) -> None:
        """Switch tuning and retune or deactivate out-of-domain slots."""
        if not isinstance(tuning, TuningSystem):
            raise InstrumentError.invalid_configuration(
                "tuning must be a TuningSystem"
            )
        self._tuning = tuning
        for v in self._voices:
            if not v.active:
                continue
            try:
                v.base_freq_hz = self.tuning_freq_hz(v.degree, v.octave_offset)
            except InstrumentError:
                v.active = False
                v.releasing = False
                v.envelope = 0.0
        for d in self._drones:
            deg = d.stop.degree
            oct_off = d.stop.octave_offset
            try:
                d.freq_hz = self.tuning_freq_hz(deg, oct_off)
            except InstrumentError:
                d.stop.enabled = False
                d.stop.degree = 0
                try:
                    d.freq_hz = self.tuning_freq_hz(0, oct_off)
                except InstrumentError:
                    d.freq_hz = self._sa_freq_hz

    def set_reed_bank(
        self, mode: ReedBankMode, detune_cents: float, octave_coupler: bool
    ) -> None:
        """Transactionally set reed bank multiplicity and detune."""
        if not isinstance(mode, ReedBankMode):
            raise InstrumentError.invalid_configuration(
                "mode must be a ReedBankMode"
            )
        if not isinstance(octave_coupler, bool):
            raise InstrumentError.invalid_configuration(
                "octave_coupler must be a bool"
            )
        detune = validate_range_finite(
            "reed_detune_cents", detune_cents, 0.0, MAX_DETUNE_CENTS
        )
        self._reed_mode = mode
        self._reed_detune_cents = detune
        self._octave_coupler = octave_coupler

    def pump_bellows(self, impulse: float) -> None:
        """Add an instantaneous bellows hand-pump impulse (``[0.0, 1.5]``)."""
        imp = validate_range_finite("bellows_impulse", impulse, 0.0, 1.5)
        self._bellows_pressure = flush_denormal_unchecked(
            min(self._bellows_pressure + imp, 1.5)
        )

    def set_pump_rate(self, rate: float) -> None:
        """Set continuous bellows pumping rate (``[0.0, 4.0]``)."""
        self._pump_rate = validate_range_finite("pump_rate", rate, 0.0, 4.0)

    def set_drone_stop(self, index: int, stop: DroneStop) -> None:
        """Transactionally configure one of the ``MAX_DRONE_STOPS = 4`` drone stops."""
        if isinstance(index, bool) or not isinstance(index, int):
            raise InstrumentError.out_of_range(
                "index", f"must be an integer in [0, {MAX_DRONE_STOPS - 1}]"
            )
        if index < 0 or index >= MAX_DRONE_STOPS:
            raise InstrumentError.invalid_voice_index(index, MAX_DRONE_STOPS)
        if not isinstance(stop, DroneStop):
            raise InstrumentError.invalid_configuration(
                "stop must be a DroneStop"
            )
        validated = stop.validate(self._tuning)
        freq_hz = self.tuning_freq_hz(validated.degree, validated.octave_offset)
        self._drones[index].stop = validated
        self._drones[index].freq_hz = freq_hz

    def note_on(
        self, degree: int, octave_offset: int, velocity: float
    ) -> None:
        """Transactionally press a harmonium key with deterministic age stealing."""
        vel = validate_range_finite("velocity", velocity, 0.0, 1.0)
        freq_hz = self.tuning_freq_hz(degree, octave_offset)

        if vel == 0.0:
            self._release_matching_voice(degree, octave_offset)
            return

        self._note_counter = (self._note_counter + 1) & U64_MAX
        age = self._note_counter

        target_idx: int | None = None
        for idx, v in enumerate(self._voices):
            if v.active and v.degree == degree and v.octave_offset == octave_offset:
                target_idx = idx
                break
        if target_idx is None:
            for idx, v in enumerate(self._voices):
                if not v.active:
                    target_idx = idx
                    break
        if target_idx is None:
            target_idx = min(
                range(len(self._voices)), key=lambda idx: self._voices[idx].age
            )

        slot = self._voices[target_idx]
        slot.active = True
        slot.releasing = False
        slot.degree = degree
        slot.octave_offset = octave_offset
        slot.base_freq_hz = freq_hz
        slot.velocity = vel
        slot.age = age

    def note_off(self, degree: int, octave_offset: int) -> None:
        """Release a sounding key cleanly (validates parameters transactionally)."""
        self.tuning_freq_hz(degree, octave_offset)
        self._release_matching_voice(degree, octave_offset)

    def _release_matching_voice(self, degree: int, octave_offset: int) -> None:
        for v in self._voices:
            if v.active and v.degree == degree and v.octave_offset == octave_offset:
                v.releasing = True

    def reset(self) -> None:
        """Silence all keys, drones, bellows, and cabinet filter state."""
        for v in self._voices:
            v.reset()
        for d in self._drones:
            d.phases[:] = [0.0, 0.0, 0.0]
        self._bellows_pressure = 0.0
        self._pump_rate = 0.0
        self._box_formants.reset()
        self._dc_blocker.reset()
        self._note_counter = 0

    @staticmethod
    def _eval_free_reed(
        phases: list[float], idx: int, freq_hz: float, sr: float, pressure: float
    ) -> float:
        phase = (phases[idx] + freq_hz / sr) % 1.0
        phases[idx] = phase
        w = 2.0 * math.pi * phase
        s1 = math.sin(w)
        s2 = math.sin(2.0 * w)
        s3 = math.sin(3.0 * w)
        brightness = min(max(pressure * 0.75, 0.0), 1.0)
        raw = s1 + 0.40 * brightness * s2 + 0.22 * brightness * s3
        return flush_denormal_unchecked(raw * 0.62)

    def process_sample(self) -> float:
        """Synthesize one audio sample."""
        sr = self._sample_rate_hz
        detune_ratio_pos = cents_to_ratio(self._reed_detune_cents)
        detune_ratio_neg = cents_to_ratio(-self._reed_detune_cents)
        dual_pos = cents_to_ratio(0.5 * self._reed_detune_cents)
        dual_neg = cents_to_ratio(-0.5 * self._reed_detune_cents)

        active_voices = float(sum(1 for v in self._voices if v.active))
        active_drones = float(
            sum(1 for d in self._drones if d.stop.enabled and d.stop.gain > 0.0)
        )
        air_load = active_voices * 0.09 + active_drones * 0.06

        drain = (self._bellows_leak_rate + air_load) * self._bellows_pressure
        next_pressure = min(
            max(
                self._bellows_pressure
                + (self._pump_rate - drain) / (sr * self._bellows_capacity),
                0.0,
            ),
            1.5,
        )
        self._bellows_pressure = flush_denormal_unchecked(next_pressure)

        p_eff = self._bellows_pressure
        attack_step = min(1.0 / (0.012 * sr), 1.0)
        release_step = min(1.0 / (0.045 * sr), 1.0)

        mix = 0.0

        for voice in self._voices:
            if not voice.active:
                continue
            if voice.releasing:
                voice.envelope = flush_denormal_unchecked(
                    max(voice.envelope - release_step, 0.0)
                )
                if voice.envelope == 0.0:
                    voice.active = False
                    voice.releasing = False
                    continue
            else:
                voice.envelope = min(voice.envelope + attack_step, 1.0)

            f0 = clamp_derived_freq_hz(voice.base_freq_hz, sr)
            if self._reed_mode is ReedBankMode.SINGLE:
                reed_sum = self._eval_free_reed(voice.phases, 0, f0, sr, p_eff)
            elif self._reed_mode is ReedBankMode.DUAL:
                fp = clamp_derived_freq_hz(f0 * dual_pos, sr)
                fn = clamp_derived_freq_hz(f0 * dual_neg, sr)
                reed_sum = 0.5 * (
                    self._eval_free_reed(voice.phases, 0, fp, sr, p_eff)
                    + self._eval_free_reed(voice.phases, 1, fn, sr, p_eff)
                )
            else:
                fp = clamp_derived_freq_hz(f0 * detune_ratio_pos, sr)
                fn = clamp_derived_freq_hz(f0 * detune_ratio_neg, sr)
                reed_sum = (
                    self._eval_free_reed(voice.phases, 0, f0, sr, p_eff)
                    + self._eval_free_reed(voice.phases, 1, fp, sr, p_eff)
                    + self._eval_free_reed(voice.phases, 2, fn, sr, p_eff)
                ) / 3.0

            if self._octave_coupler:
                f_sub = clamp_derived_freq_hz(f0 * 0.5, sr)
                coupled = 0.72 * reed_sum + 0.28 * self._eval_free_reed(
                    voice.phases, 3, f_sub, sr, p_eff
                )
            else:
                coupled = reed_sum

            mix += coupled * voice.envelope * voice.velocity * p_eff

        for drone in self._drones:
            if not drone.stop.enabled or drone.stop.gain == 0.0:
                continue
            f0 = clamp_derived_freq_hz(drone.freq_hz, sr)
            f_det = clamp_derived_freq_hz(f0 * dual_pos, sr)
            d_sig = 0.5 * (
                self._eval_free_reed(drone.phases, 0, f0, sr, p_eff)
                + self._eval_free_reed(drone.phases, 1, f_det, sr, p_eff)
            )
            mix += d_sig * drone.stop.gain * p_eff

        if not math.isfinite(mix):
            raise InstrumentError.non_finite_output()

        scaled = mix * 0.35
        box_res = self._box_formants.process(scaled)
        out = (1.0 - self._box_mix) * scaled + self._box_mix * box_res
        blocked = self._dc_blocker.process(out)
        return safe_soft_clip(blocked)

    def render_block(self, output: list[float]) -> None:
        """Render ``len(output)`` samples into a mutable ``list``."""
        n = validate_output_list(output)
        for idx in range(n):
            output[idx] = self.process_sample()
