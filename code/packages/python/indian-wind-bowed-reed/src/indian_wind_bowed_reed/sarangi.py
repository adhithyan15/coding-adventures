"""Sarangi — Bowed fretless lute with 3 main gut strings and up to
``MAX_TARAF_STRINGS = 36`` sympathetic strings (`IND03`).

Combines:
- Friedlander/Helmholtz stick-slip bow-string friction interaction across
  3 main gut strings (*Baaj*, *Madhyam*, *Kharaj*)
- Continuous fingernail-slide *meend* and *gamaka*/*murki* expression
- Up to ``MAX_TARAF_STRINGS = 36`` pre-allocated sympathetic *taraf* strings
  coupled passively via a normalized Kelly-Lochbaum scattering bridge
  junction (``|k| < 1``, strictly dissipative when unbowed)
- Passive skin-and-wood belly ``FormantBank`` (``<= MAX_FORMANTS = 16``)
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field

from indian_wind_bowed_reed.bore import (
    DcBlocker,
    FormantBank,
    FormantSpec,
    OnePoleLoss,
    PitchExpression,
    SplitMix64,
    WaveguideDelay,
    _phase_delay_samples,
)
from indian_wind_bowed_reed.error import (
    MAX_FORMANTS,
    MAX_MAIN_STRINGS,
    MAX_TARAF_STRINGS,
    MIN_FREQ_HZ,
    InstrumentError,
    flush_denormal_unchecked,
    safe_soft_clip,
    validate_bridge_coupling,
    validate_frequency_hz,
    validate_non_negative_pole,
    validate_output_list,
    validate_range_finite,
    validate_sample_rate,
    validate_sequence,
    validate_u64,
)


@dataclass(slots=True)
class TarafStringConfig:
    """Configuration for a single sympathetic *taraf* string."""

    freq_hz: float
    damping: float = 0.12
    coupling: float = 0.75

    def validate(self, sample_rate_hz: float) -> TarafStringConfig:
        """Validate and canonicalize all fields against ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        freq_hz = validate_frequency_hz("taraf.freq_hz", self.freq_hz, sr)
        damping = validate_non_negative_pole("taraf.damping", self.damping)
        coupling = validate_bridge_coupling("taraf.coupling", self.coupling)
        return TarafStringConfig(
            freq_hz=freq_hz, damping=damping, coupling=coupling
        )


@dataclass(slots=True)
class SarangiConfig:
    """Configuration for a :class:`Sarangi` bowed fretless lute."""

    sample_rate_hz: float
    main_string_freqs_hz: list[float]
    active_string: int = 0
    bow_force: float = 0.85
    bow_velocity: float = 0.42
    bow_position: float = 0.21
    string_damping: float = 0.04
    bridge_coupling: float = 0.65
    meend_glide_seconds: float = 0.045
    gamaka_rate_hz: float = 5.8
    gamaka_depth_cents: float = 14.0
    taraf_strings: list[TarafStringConfig] = field(default_factory=list)
    body_formants: list[FormantSpec] = field(default_factory=list)
    seed: int = 0x5A2A_0001_0000_0001

    @classmethod
    def default_body_formants_for(
        cls, sample_rate_hz: float
    ) -> list[FormantSpec]:
        """Default skin-and-wood body formants adapted for ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        nyq_safe = min(sr * 0.42, 20_000.0)
        specs = (
            FormantSpec(freq_hz=260.0, bandwidth_hz=85.0, gain=1.15),
            FormantSpec(freq_hz=540.0, bandwidth_hz=130.0, gain=1.35),
            FormantSpec(freq_hz=1_180.0, bandwidth_hz=190.0, gain=1.20),
            FormantSpec(freq_hz=2_350.0, bandwidth_hz=280.0, gain=0.90),
        )
        return [s for s in specs if s.freq_hz <= nyq_safe]

    @classmethod
    def default_for(cls, sample_rate_hz: float) -> SarangiConfig:
        """Sensible default Sarangi configuration with 11 sympathetic strings."""
        sr = validate_sample_rate(sample_rate_hz)
        sa = min(261.625_565_300_598_6, sr * 0.35)
        ratios = (
            1.0,
            9.0 / 8.0,
            5.0 / 4.0,
            4.0 / 3.0,
            3.0 / 2.0,
            5.0 / 3.0,
            15.0 / 8.0,
            2.0,
            2.0 * (9.0 / 8.0),
            2.0 * (5.0 / 4.0),
            2.0 * (3.0 / 2.0),
        )
        nyq_safe = min(sr * 0.42, 20_000.0)
        taraf_strings = [
            TarafStringConfig(
                freq_hz=min(max(sa * r, MIN_FREQ_HZ), nyq_safe),
                damping=0.12,
                coupling=0.75,
            )
            for r in ratios
        ]
        body_formants = cls.default_body_formants_for(sr)
        return cls(
            sample_rate_hz=sr,
            main_string_freqs_hz=[
                sa,
                max(sa * 0.75, MIN_FREQ_HZ),
                max(sa * 0.5, MIN_FREQ_HZ),
            ],
            taraf_strings=taraf_strings,
            body_formants=body_formants,
        )

    def validate(self) -> SarangiConfig:
        """Validate and canonicalize all fields."""
        sr = validate_sample_rate(self.sample_rate_hz)
        main_seq = validate_sequence(
            "main_string_freqs_hz", self.main_string_freqs_hz
        )
        if len(main_seq) != MAX_MAIN_STRINGS:
            raise InstrumentError.invalid_configuration(
                f"main_string_freqs_hz must have exactly {MAX_MAIN_STRINGS} entries"
            )
        main_freqs = [
            validate_frequency_hz("main_string_freqs_hz", f, sr)
            for f in main_seq
        ]
        if isinstance(self.active_string, bool) or not isinstance(
            self.active_string, int
        ):
            raise InstrumentError.out_of_range(
                "active_string",
                f"must be an integer in [0, {MAX_MAIN_STRINGS - 1}]",
            )
        if self.active_string < 0 or self.active_string >= MAX_MAIN_STRINGS:
            raise InstrumentError.invalid_voice_index(
                self.active_string, MAX_MAIN_STRINGS
            )
        bow_force = validate_range_finite("bow_force", self.bow_force, 0.0, 2.0)
        bow_velocity = validate_range_finite(
            "bow_velocity", self.bow_velocity, -2.0, 2.0
        )
        bow_position = validate_range_finite(
            "bow_position", self.bow_position, 0.02, 0.45
        )
        string_damping = validate_non_negative_pole(
            "string_damping", self.string_damping
        )
        bridge_coupling = validate_bridge_coupling(
            "bridge_coupling", self.bridge_coupling
        )
        if bridge_coupling < 0.0:
            raise InstrumentError.out_of_range(
                "bridge_coupling", f"must be >= 0.0, got {bridge_coupling}"
            )
        PitchExpression(
            sr,
            main_freqs[0],
            self.meend_glide_seconds,
            self.gamaka_rate_hz,
            self.gamaka_depth_cents,
        )

        taraf_seq = validate_sequence("taraf_strings", self.taraf_strings)
        if len(taraf_seq) > MAX_TARAF_STRINGS:
            raise InstrumentError.limit_exceeded(
                "MAX_TARAF_STRINGS", len(taraf_seq), MAX_TARAF_STRINGS
            )
        clean_taraf: list[TarafStringConfig] = []
        for t in taraf_seq:
            if not isinstance(t, TarafStringConfig):
                raise InstrumentError.invalid_configuration(
                    "all taraf_strings entries must be TarafStringConfig instances"
                )
            clean_taraf.append(t.validate(sr))

        formant_seq = validate_sequence("body_formants", self.body_formants)
        if len(formant_seq) > MAX_FORMANTS:
            raise InstrumentError.limit_exceeded(
                "MAX_FORMANTS", len(formant_seq), MAX_FORMANTS
            )
        clean_formants: list[FormantSpec] = []
        for spec in formant_seq:
            if not isinstance(spec, FormantSpec):
                raise InstrumentError.invalid_configuration(
                    "all body_formants entries must be FormantSpec instances"
                )
            clean_formants.append(spec.validate(sr))

        seed = validate_u64("seed", self.seed)
        return SarangiConfig(
            sample_rate_hz=sr,
            main_string_freqs_hz=main_freqs,
            active_string=self.active_string,
            bow_force=bow_force,
            bow_velocity=bow_velocity,
            bow_position=bow_position,
            string_damping=string_damping,
            bridge_coupling=bridge_coupling,
            meend_glide_seconds=flush_denormal_unchecked(
                float(self.meend_glide_seconds)
            ),
            gamaka_rate_hz=flush_denormal_unchecked(float(self.gamaka_rate_hz)),
            gamaka_depth_cents=flush_denormal_unchecked(
                float(self.gamaka_depth_cents)
            ),
            taraf_strings=clean_taraf,
            body_formants=clean_formants,
            seed=seed,
        )


class _MainString:
    __slots__ = (
        "nut_out",
        "nut_in",
        "bridge_out",
        "bridge_in",
        "nut_loss",
        "bridge_loss",
        "g_nut",
        "g_bridge",
        "expr",
    )

    def __init__(
        self, cfg: SarangiConfig, base_freq_hz: float, max_delay: int
    ) -> None:
        g_nut = cfg.string_damping
        g_bridge = min(cfg.string_damping * 0.7, 0.9999)
        self.nut_out: WaveguideDelay = WaveguideDelay(max_delay)
        self.nut_in: WaveguideDelay = WaveguideDelay(max_delay)
        self.bridge_out: WaveguideDelay = WaveguideDelay(max_delay)
        self.bridge_in: WaveguideDelay = WaveguideDelay(max_delay)
        self.nut_loss: OnePoleLoss = OnePoleLoss(g_nut)
        self.bridge_loss: OnePoleLoss = OnePoleLoss(g_bridge)
        self.g_nut: float = g_nut
        self.g_bridge: float = g_bridge
        self.expr: PitchExpression = PitchExpression(
            cfg.sample_rate_hz,
            base_freq_hz,
            cfg.meend_glide_seconds,
            cfg.gamaka_rate_hz,
            cfg.gamaka_depth_cents,
        )

    def phase_delay_samples(self, freq_hz: float, sr: float) -> float:
        return _phase_delay_samples(
            self.g_nut, freq_hz, sr
        ) + _phase_delay_samples(self.g_bridge, freq_hz, sr)

    def reset(self) -> None:
        self.nut_out.reset()
        self.nut_in.reset()
        self.bridge_out.reset()
        self.bridge_in.reset()
        self.nut_loss.reset()
        self.bridge_loss.reset()
        self.expr.reset()


class _TarafString:
    __slots__ = (
        "config",
        "delay",
        "loss",
        "last_wave",
        "delay_val",
        "pol",
        "abs_coupling",
        "is_coupled",
    )

    def __init__(
        self, config: TarafStringConfig, max_delay: int, sr: float
    ) -> None:
        self.config: TarafStringConfig = config
        self.delay: WaveguideDelay = WaveguideDelay(max_delay)
        self.loss: OnePoleLoss = OnePoleLoss(config.damping)
        self.last_wave: float = 0.0
        loss_del = _phase_delay_samples(config.damping, config.freq_hz, sr)
        self.delay_val: float = min(
            max(sr / config.freq_hz - loss_del, 1.0),
            float(self.delay.max_delay()),
        )
        self.pol: float = 1.0 if config.coupling >= 0.0 else -1.0
        self.abs_coupling: float = abs(config.coupling)
        self.is_coupled: bool = config.coupling != 0.0

    def reset(self) -> None:
        self.delay.reset()
        self.loss.reset()
        self.last_wave = 0.0


class Sarangi:
    """Bowed fretless Sarangi with 3 main strings and up to 36 *taraf* strings."""

    __slots__ = (
        "_sample_rate_hz",
        "_active_string",
        "_bow_force",
        "_bow_velocity",
        "_bow_position",
        "_bridge_coupling",
        "_main_strings",
        "_taraf_strings",
        "_body_formants",
        "_bridge_dc",
        "_dc_blocker",
        "_rng",
        "_seed",
    )

    def __init__(self, config: SarangiConfig) -> None:
        if not isinstance(config, SarangiConfig):
            raise InstrumentError.invalid_configuration(
                "config must be a SarangiConfig"
            )
        cfg = config.validate()
        max_delay = max(math.ceil(cfg.sample_rate_hz / MIN_FREQ_HZ), 16)
        main_strings = [
            _MainString(cfg, cfg.main_string_freqs_hz[i], max_delay)
            for i in range(MAX_MAIN_STRINGS)
        ]
        taraf_strings = self._build_taraf_list(
            cfg.taraf_strings, cfg.sample_rate_hz, max_delay
        )
        self._sample_rate_hz: float = cfg.sample_rate_hz
        self._active_string: int = cfg.active_string
        self._bow_force: float = cfg.bow_force
        self._bow_velocity: float = cfg.bow_velocity
        self._bow_position: float = cfg.bow_position
        self._bridge_coupling: float = cfg.bridge_coupling
        self._main_strings: list[_MainString] = main_strings
        self._taraf_strings: list[_TarafString] = taraf_strings
        self._body_formants: FormantBank = FormantBank(
            cfg.body_formants, cfg.sample_rate_hz
        )
        self._bridge_dc: DcBlocker = DcBlocker(0.992)
        self._dc_blocker: DcBlocker = DcBlocker(0.995)
        self._rng: SplitMix64 = SplitMix64(cfg.seed)
        self._seed: int = cfg.seed

    @staticmethod
    def _build_taraf_list(
        configs: object, sr: float, max_delay: int
    ) -> list[_TarafString]:
        seq = validate_sequence("taraf_strings", configs)
        if len(seq) > MAX_TARAF_STRINGS:
            raise InstrumentError.limit_exceeded(
                "MAX_TARAF_STRINGS", len(seq), MAX_TARAF_STRINGS
            )
        built: list[_TarafString] = []
        for item in seq:
            if not isinstance(item, TarafStringConfig):
                raise InstrumentError.invalid_configuration(
                    "all taraf_strings entries must be TarafStringConfig instances"
                )
            validated = item.validate(sr)
            t_max = min(
                max(math.ceil(sr / validated.freq_hz) + 8, 16), max_delay
            )
            built.append(_TarafString(validated, t_max, sr))
        return built

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hz."""
        return self._sample_rate_hz

    def active_string(self) -> int:
        """Active bowed main string index (``0..3``)."""
        return self._active_string

    def taraf_count(self) -> int:
        """Number of sympathetic *taraf* strings (``<= MAX_TARAF_STRINGS = 36``)."""
        return len(self._taraf_strings)

    def bridge_coupling(self) -> float:
        """Current global passive bridge coupling in ``[0.0, MAX_BRIDGE_COUPLING]``."""
        return self._bridge_coupling

    def taraf_wave_amplitude(self, index: int) -> float:
        """Read instantaneous sympathetic wave amplitude on *taraf* string ``index``."""
        n = len(self._taraf_strings)
        if isinstance(index, bool) or not isinstance(index, int):
            raise InstrumentError.out_of_range(
                "index", "taraf index must be an integer"
            )
        if index < 0 or index >= n:
            raise InstrumentError.invalid_voice_index(index, n)
        return abs(self._taraf_strings[index].last_wave)

    def select_main_string(self, index: int) -> None:
        """Transactionally select which of the 3 main gut strings is bowed."""
        if isinstance(index, bool) or not isinstance(index, int):
            raise InstrumentError.out_of_range(
                "index", f"must be an integer in [0, {MAX_MAIN_STRINGS - 1}]"
            )
        if index < 0 or index >= MAX_MAIN_STRINGS:
            raise InstrumentError.invalid_voice_index(index, MAX_MAIN_STRINGS)
        self._active_string = index

    def set_bow(self, force: float, velocity: float) -> None:
        """Transactionally set bow force ``[0.0, 2.0]`` and velocity ``[-2.0, 2.0]``."""
        f = validate_range_finite("bow_force", force, 0.0, 2.0)
        v = validate_range_finite("bow_velocity", velocity, -2.0, 2.0)
        self._bow_force = f
        self._bow_velocity = v

    def set_bow_position(self, position: float) -> None:
        """Transactionally set bow position along the string (``[0.02, 0.45]``)."""
        self._bow_position = validate_range_finite(
            "bow_position", position, 0.02, 0.45
        )

    def set_bridge_coupling(self, coupling: float) -> None:
        """Transactionally set passive coupling in ``[0.0, MAX_BRIDGE_COUPLING]``."""
        k = validate_bridge_coupling("bridge_coupling", coupling)
        if k < 0.0:
            raise InstrumentError.out_of_range(
                "bridge_coupling", f"must be >= 0.0, got {k}"
            )
        self._bridge_coupling = k

    def set_target_frequency(self, freq_hz: float) -> None:
        """Transactionally set *meend* target frequency on the active string."""
        self._main_strings[self._active_string].expr.set_target_frequency(
            freq_hz
        )

    def set_meend_cents(self, cents: float) -> None:
        """Transactionally set *meend* bend in cents on the active string."""
        self._main_strings[self._active_string].expr.set_meend_cents(cents)

    def set_gamaka(self, rate_hz: float, depth_cents: float) -> None:
        """Transactionally configure *gamaka* vibrato on the active string."""
        self._main_strings[self._active_string].expr.set_gamaka(
            rate_hz, depth_cents
        )

    def trigger_murki(self, depth_cents: float, duration_seconds: float) -> None:
        """Transactionally trigger a *murki* ornament on the active string."""
        self._main_strings[self._active_string].expr.trigger_murki(
            depth_cents, duration_seconds
        )

    def set_taraf_strings(self, configs: object) -> None:
        """Transactionally reconfigure the sympathetic *taraf* string bank."""
        max_delay = max(math.ceil(self._sample_rate_hz / MIN_FREQ_HZ), 16)
        built = self._build_taraf_list(configs, self._sample_rate_hz, max_delay)
        self._taraf_strings = built

    def reset(self) -> None:
        """Reset all strings, sympathetic bank, body formants, and PRNG state."""
        for s in self._main_strings:
            s.reset()
        for t in self._taraf_strings:
            t.reset()
        self._body_formants.reset()
        self._bridge_dc.reset()
        self._dc_blocker.reset()
        self._rng = SplitMix64(self._seed)

    def process_sample(self) -> float:
        """Synthesize one audio sample."""
        sr = self._sample_rate_hz
        active_idx = self._active_string
        bow_pos = self._bow_position
        bow_force = self._bow_force
        bow_vel = self._bow_velocity
        k_global = self._bridge_coupling

        from_nut = [0.0, 0.0, 0.0]
        from_bridge = [0.0, 0.0, 0.0]
        main_bridge_in = [0.0, 0.0, 0.0]

        for i, s in enumerate(self._main_strings):
            freq_hz = s.expr.next_freq_hz()
            loss_delay = s.phase_delay_samples(freq_hz, sr)
            total_delay = max(sr / freq_hz - loss_delay, 4.0)
            bridge_one_way = max(0.5 * total_delay * bow_pos, 1.0)
            nut_one_way = max(0.5 * total_delay * (1.0 - bow_pos), 1.0)

            from_nut[i] = s.nut_in.read_fractional(nut_one_way)
            from_bridge[i] = s.bridge_in.read_fractional(bridge_one_way)

            at_nut = s.nut_out.read_fractional(nut_one_way)
            nut_reflected = -0.994 * s.nut_loss.process(at_nut)
            s.nut_in.push(nut_reflected)

            at_bridge = s.bridge_out.read_fractional(bridge_one_way)
            main_bridge_in[i] = s.bridge_loss.process(at_bridge)

        n_taraf = len(self._taraf_strings)
        taraf_in = [0.0] * n_taraf

        bridge_loss_adm = 10.0
        main_adm = 0.08
        total_adm = bridge_loss_adm + float(MAX_MAIN_STRINGS) * main_adm
        main_drive_raw = (
            main_bridge_in[0] + main_bridge_in[1] + main_bridge_in[2]
        )
        main_drive = self._bridge_dc.process(main_drive_raw)
        weighted_sum = main_adm * main_drive

        for i, t in enumerate(self._taraf_strings):
            raw = t.delay.read_fractional(t.delay_val)
            damped = t.loss.process(raw)
            y_i = k_global * t.abs_coupling * 0.015
            taraf_in[i] = damped
            total_adm += y_i
            weighted_sum += y_i * (t.pol * damped)

        v_junction = (2.0 * weighted_sum) / total_adm
        if not math.isfinite(v_junction):
            raise InstrumentError.non_finite_output()

        for i, t in enumerate(self._taraf_strings):
            if k_global == 0.0 or not t.is_coupled:
                outgoing = 0.996 * taraf_in[i]
            else:
                outgoing = flush_denormal_unchecked(
                    min(max(taraf_in[i] - t.pol * v_junction, -2.0), 2.0)
                )
            t.last_wave = outgoing
            t.delay.push(outgoing)

        rosin_jitter = self._rng.next_bipolar_f64() * 0.004 * bow_force
        for i, s in enumerate(self._main_strings):
            if k_global == 0.0:
                v_bridge_reflected = -0.992 * main_bridge_in[i]
            else:
                v_bridge_reflected = (v_junction - main_bridge_in[i]) * 0.992
            s.bridge_in.push(safe_soft_clip(v_bridge_reflected))

            if i == active_idx and bow_force > 0.0:
                v_h = from_nut[i] + from_bridge[i]
                v_rel = (bow_vel + rosin_jitter) - v_h
                if not math.isfinite(v_rel):
                    raise InstrumentError.non_finite_output()
                slope = min(max(1.15 - 0.42 * bow_force, 0.30), 1.15)
                x_bow = abs(v_rel * slope) + 0.68
                bow_refl = min(max(math.pow(x_bow, -4), 0.02), 0.98) * (
                    bow_force / (0.18 + bow_force)
                )
                v_delta = bow_refl * v_rel
                nut_push = safe_soft_clip(from_bridge[i] + v_delta)
                bridge_push = safe_soft_clip(from_nut[i] + v_delta)
            else:
                nut_push = safe_soft_clip(from_bridge[i])
                bridge_push = safe_soft_clip(from_nut[i])

            s.nut_out.push(nut_push)
            s.bridge_out.push(bridge_push)

        if n_taraf > 0:
            taraf_avg = sum(t.last_wave for t in self._taraf_strings) / math.sqrt(
                float(n_taraf)
            )
        else:
            taraf_avg = 0.0

        bridge_tap = 0.72 * main_drive + 0.28 * taraf_avg * k_global
        body = self._body_formants.process(bridge_tap)
        mixed = 0.45 * bridge_tap + 0.55 * body
        blocked = self._dc_blocker.process(mixed)
        return safe_soft_clip(blocked * 1.25)

    def render_block(self, output: list[float]) -> None:
        """Render ``len(output)`` samples into a mutable ``list``."""
        n = validate_output_list(output)
        for idx in range(n):
            output[idx] = self.process_sample()
