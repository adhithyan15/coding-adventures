"""6-Operator Phase Modulation (DX7-style FM) Synthesis Engine.

Implements:
- All 32 classic DX7 routing algorithms (``1..=32``) as strict DAGs (``src > dst``),
- Validated custom ``6x6`` modulation matrix with per-operator self-feedback,
- Per-operator Ratio or Fixed-Hz tuning, cents detune, output level, modulation index,
  velocity sensitivity, key-rate scaling, and 5-stage/ADSR envelope,
- Self-feedback with clamped ``|fb| <= 1.0`` and 2-sample averaging filter
  ``0.5 * (y[n-1] + y[n-2])`` placing a spectral zero at Nyquist to suppress hunting,
- Finite phase wrapping in ``[0.0, TAU)`` with zero ``NaN`` / ``+/-Inf`` / allocation.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field

from synth_fm_wavetable.envelope import OperatorEnvelope, OperatorEnvelopeConfig
from synth_fm_wavetable.error import (
    MAX_DETUNE_CENTS,
    MAX_DX7_ALGORITHMS,
    MAX_FEEDBACK,
    MAX_MOD_INDEX,
    MAX_OP_FIXED_HZ,
    MAX_OP_RATIO,
    NUM_OPERATORS,
    SynthError,
    flush_denormal,
    safe_finite_float,
    validate_bipolar,
    validate_range,
    validate_sample_rate,
    validate_unit,
    wrap_phase,
)

_TAU: float = math.tau


class FreqMode:
    """Operator frequency tuning mode (``Ratio`` or ``FixedHz``)."""

    Ratio: type[FreqModeRatio]
    FixedHz: type[FreqModeFixedHz]

    def validate(self) -> FreqMode:
        """Validate frequency mode parameters and return a clean copy."""
        raise SynthError.invalid_parameter("freq_mode")


@dataclass(frozen=True, slots=True)
class FreqModeRatio(FreqMode):
    """Harmonic/inharmonic multiplier relative to voice pitch (``0.0..=64.0``)."""

    ratio: float = 1.0

    def validate(self) -> FreqModeRatio:
        """Validate ratio in ``[0.0, MAX_OP_RATIO]``."""
        return FreqModeRatio(validate_range("op_ratio", self.ratio, 0.0, MAX_OP_RATIO))


@dataclass(frozen=True, slots=True)
class FreqModeFixedHz(FreqMode):
    """Fixed frequency in Hz independent of MIDI note (``0.0..=190000.0``)."""

    hz: float = 440.0

    def validate(self) -> FreqModeFixedHz:
        """Validate fixed frequency in ``[0.0, MAX_OP_FIXED_HZ]``."""
        return FreqModeFixedHz(
            validate_range("op_fixed_hz", self.hz, 0.0, MAX_OP_FIXED_HZ)
        )


FreqMode.Ratio = FreqModeRatio
FreqMode.FixedHz = FreqModeFixedHz


@dataclass(slots=True)
class FmOperatorConfig:
    """Configuration for one FM operator (``OP1..OP6``)."""

    freq_mode: FreqMode = field(default_factory=lambda: FreqModeRatio(1.0))
    detune_cents: float = 0.0
    level: float = 1.0
    mod_index: float = 2.5
    velocity_sensitivity: float = 0.5
    key_rate_scaling: float = 0.25
    envelope: OperatorEnvelopeConfig = field(default_factory=OperatorEnvelopeConfig)

    def validate(self) -> FmOperatorConfig:
        """Validate all operator parameters and return a defensively copied config."""
        if not isinstance(self.freq_mode, FreqMode):
            raise SynthError.invalid_parameter("freq_mode")
        if not isinstance(self.envelope, OperatorEnvelopeConfig):
            raise SynthError.invalid_parameter("envelope")
        return FmOperatorConfig(
            freq_mode=self.freq_mode.validate(),
            detune_cents=validate_range(
                "detune_cents",
                self.detune_cents,
                -MAX_DETUNE_CENTS,
                MAX_DETUNE_CENTS,
            ),
            level=validate_unit("op_level", self.level),
            mod_index=validate_range("mod_index", self.mod_index, 0.0, MAX_MOD_INDEX),
            velocity_sensitivity=validate_unit(
                "velocity_sensitivity", self.velocity_sensitivity
            ),
            key_rate_scaling=validate_unit("key_rate_scaling", self.key_rate_scaling),
            envelope=self.envelope.validate(),
        )


def _default_custom_matrix() -> list[list[float]]:
    mat = [[0.0] * NUM_OPERATORS for _ in range(NUM_OPERATORS)]
    mat[0][1] = 2.5
    return mat


def _default_carrier_weights() -> list[float]:
    return [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]


def _default_feedback_vec() -> list[float]:
    return [0.0] * NUM_OPERATORS


@dataclass(slots=True)
class CustomFmRouting:
    """Custom ``6x6`` FM routing matrix (``matrix[dst][src]`` in radians)."""

    matrix: list[list[float]] = field(default_factory=_default_custom_matrix)
    carrier_weights: list[float] = field(default_factory=_default_carrier_weights)
    feedback: list[float] = field(default_factory=_default_feedback_vec)

    def validate(self) -> CustomFmRouting:
        """Validate custom matrix, carrier weights, and feedback; copy lists."""
        if (
            not isinstance(self.matrix, list | tuple)
            or len(self.matrix) != NUM_OPERATORS
        ):
            raise SynthError.invalid_parameter("custom_mod_matrix")

        clean_matrix: list[list[float]] = []
        for dst, row in enumerate(self.matrix):
            if not isinstance(row, list | tuple) or len(row) != NUM_OPERATORS:
                raise SynthError.invalid_parameter("custom_mod_matrix")
            clean_row: list[float] = []
            for src, w in enumerate(row):
                field_name = (
                    "custom_mod_matrix" if dst != src else "custom_mod_diag"
                )
                clean_row.append(
                    validate_range(field_name, w, -MAX_MOD_INDEX, MAX_MOD_INDEX)
                )
            clean_matrix.append(clean_row)

        if (
            not isinstance(self.carrier_weights, list | tuple)
            or len(self.carrier_weights) != NUM_OPERATORS
        ):
            raise SynthError.invalid_parameter("carrier_weight")
        clean_weights = [
            validate_unit("carrier_weight", cw) for cw in self.carrier_weights
        ]

        if (
            not isinstance(self.feedback, list | tuple)
            or len(self.feedback) != NUM_OPERATORS
        ):
            raise SynthError.invalid_parameter("custom_feedback")
        clean_feedback = [
            validate_bipolar("custom_feedback", fb) for fb in self.feedback
        ]

        return CustomFmRouting(
            matrix=clean_matrix,
            carrier_weights=clean_weights,
            feedback=clean_feedback,
        )


class FmRouting:
    """FM routing selection: either classic DX7 (``1..=32``) or custom ``6x6``."""

    Dx7: type[FmRoutingDx7]
    Custom: type[FmRoutingCustom]

    def validate(self) -> FmRouting:
        """Validate routing selection and return a defensively copied instance."""
        raise SynthError.invalid_algorithm()


@dataclass(frozen=True, slots=True)
class FmRoutingDx7(FmRouting):
    """Classic DX7 routing algorithm (``1..=32``)."""

    algorithm_id: int = 1

    def validate(self) -> FmRoutingDx7:
        """Validate DX7 algorithm ID in ``1..=32``."""
        if (
            isinstance(self.algorithm_id, bool)
            or not isinstance(self.algorithm_id, int)
            or self.algorithm_id < 1
            or self.algorithm_id > MAX_DX7_ALGORITHMS
        ):
            raise SynthError.invalid_algorithm()
        return FmRoutingDx7(self.algorithm_id)


@dataclass(slots=True)
class FmRoutingCustom(FmRouting):
    """User-defined ``6x6`` modulation matrix with feedback and carrier weights."""

    routing: CustomFmRouting = field(default_factory=CustomFmRouting)

    def validate(self) -> FmRoutingCustom:
        """Validate custom routing matrix and defensively copy nested lists."""
        if not isinstance(self.routing, CustomFmRouting):
            raise SynthError.invalid_parameter("custom_routing")
        return FmRoutingCustom(self.routing.validate())


FmRouting.Dx7 = FmRoutingDx7
FmRouting.Custom = FmRoutingCustom


def _default_fm_operators() -> list[FmOperatorConfig]:
    """Musical electric-piano / bell default operator list for Algorithm 1."""
    ops = [FmOperatorConfig() for _ in range(NUM_OPERATORS)]
    ops[0].level = 0.9
    ops[1].freq_mode = FreqModeRatio(1.0)
    ops[1].mod_index = 2.2
    ops[1].envelope = OperatorEnvelopeConfig.adsr(0.002, 0.35, 0.2, 0.25)

    ops[2].level = 0.7
    ops[3].freq_mode = FreqModeRatio(2.0)
    ops[3].mod_index = 1.8
    ops[3].envelope = OperatorEnvelopeConfig.adsr(0.002, 0.2, 0.1, 0.2)

    ops[4].freq_mode = FreqModeRatio(3.0)
    ops[4].level = 0.5
    ops[4].mod_index = 1.2
    ops[5].freq_mode = FreqModeRatio(7.0)
    ops[5].level = 0.4
    ops[5].mod_index = 1.0
    return ops


@dataclass(slots=True)
class FmPatchConfig:
    """Complete 6-operator FM patch configuration."""

    routing: FmRouting = field(default_factory=lambda: FmRoutingDx7(1))
    feedback: float = 0.2
    operators: list[FmOperatorConfig] = field(default_factory=_default_fm_operators)
    _validated: bool = field(default=False, init=False, repr=False, compare=False)

    def validate(self) -> FmPatchConfig:
        """Validate routing, feedback, and all 6 operators; return a clean copy."""
        if not isinstance(self.routing, FmRouting):
            raise SynthError.invalid_algorithm()
        clean_routing = self.routing.validate()
        clean_feedback = validate_range(
            "fm_feedback", self.feedback, -MAX_FEEDBACK, MAX_FEEDBACK
        )
        if (
            not isinstance(self.operators, list | tuple)
            or len(self.operators) != NUM_OPERATORS
        ):
            raise SynthError.invalid_parameter("operators")
        clean_ops: list[FmOperatorConfig] = []
        for op in self.operators:
            if not isinstance(op, FmOperatorConfig):
                raise SynthError.invalid_parameter("operator_config")
            clean_ops.append(op.validate())
        clean = FmPatchConfig(
            routing=clean_routing,
            feedback=clean_feedback,
            operators=clean_ops,
        )
        clean._validated = True
        return clean


@dataclass(frozen=True, slots=True)
class Dx7Topology:
    """Static topology descriptor for one classic DX7 algorithm (``1..=32``)."""

    carriers_mask: int
    mod_masks: tuple[int, ...]
    feedback_op: int
    carrier_count: int


def _op_bit(op_1_based: int) -> int:
    return 1 << (op_1_based - 1)


def _build_dx7_topology(
    carriers: tuple[int, ...],
    edges: tuple[tuple[int, int], ...],
    feedback_op_1_based: int,
) -> Dx7Topology:
    carriers_mask = 0
    for c in carriers:
        carriers_mask |= _op_bit(c)
    mod_masks = [0] * NUM_OPERATORS
    for src, dst in edges:
        mod_masks[dst - 1] |= _op_bit(src)
    return Dx7Topology(
        carriers_mask=carriers_mask,
        mod_masks=tuple(mod_masks),
        feedback_op=feedback_op_1_based - 1,
        carrier_count=max(1, carriers_mask.bit_count()),
    )


DX7_TOPOLOGIES: tuple[Dx7Topology, ...] = (
    # 1: Carriers {1,3}, 6->5->4->3, 2->1, fb=6
    _build_dx7_topology((1, 3), ((6, 5), (5, 4), (4, 3), (2, 1)), 6),
    # 2: Carriers {1,3}, 6->5->4->3, 2->1, fb=2
    _build_dx7_topology((1, 3), ((6, 5), (5, 4), (4, 3), (2, 1)), 2),
    # 3: Carriers {1,4}, 6->5->4, 3->2->1, fb=6
    _build_dx7_topology((1, 4), ((6, 5), (5, 4), (3, 2), (2, 1)), 6),
    # 4: Carriers {1,4}, 6->5->4, 3->2->1, fb=4
    _build_dx7_topology((1, 4), ((6, 5), (5, 4), (3, 2), (2, 1)), 4),
    # 5: Carriers {1,3,5}, 6->5, 4->3, 2->1, fb=6
    _build_dx7_topology((1, 3, 5), ((6, 5), (4, 3), (2, 1)), 6),
    # 6: Carriers {1,3,5}, 6->5, 4->3, 2->1, fb=5
    _build_dx7_topology((1, 3, 5), ((6, 5), (4, 3), (2, 1)), 5),
    # 7: Carriers {1,3}, 6->5, 5->3, 4->3, 2->1, fb=6
    _build_dx7_topology((1, 3), ((6, 5), (5, 3), (4, 3), (2, 1)), 6),
    # 8: Carriers {1,3}, 6->5, 5->3, 4->3, 2->1, fb=4
    _build_dx7_topology((1, 3), ((6, 5), (5, 3), (4, 3), (2, 1)), 4),
    # 9: Carriers {1,3}, 6->5, 5->3, 4->3, 2->1, fb=2
    _build_dx7_topology((1, 3), ((6, 5), (5, 3), (4, 3), (2, 1)), 2),
    # 10: Carriers {1,4}, 6->4, 5->4, 3->2->1, fb=3
    _build_dx7_topology((1, 4), ((6, 4), (5, 4), (3, 2), (2, 1)), 3),
    # 11: Carriers {1,4}, 6->4, 5->4, 3->2->1, fb=6
    _build_dx7_topology((1, 4), ((6, 4), (5, 4), (3, 2), (2, 1)), 6),
    # 12: Carriers {1,3}, 6->3, 5->3, 4->3, 2->1, fb=2
    _build_dx7_topology((1, 3), ((6, 3), (5, 3), (4, 3), (2, 1)), 2),
    # 13: Carriers {1,3}, 6->3, 5->3, 4->3, 2->1, fb=6
    _build_dx7_topology((1, 3), ((6, 3), (5, 3), (4, 3), (2, 1)), 6),
    # 14: Carriers {1,3}, 6->4, 5->4, 4->3, 2->1, fb=6
    _build_dx7_topology((1, 3), ((6, 4), (5, 4), (4, 3), (2, 1)), 6),
    # 15: Carriers {1,3}, 6->4, 5->4, 4->3, 2->1, fb=2
    _build_dx7_topology((1, 3), ((6, 4), (5, 4), (4, 3), (2, 1)), 2),
    # 16: Carriers {1}, 6->5, 5->3, 4->3, 3->1, 2->1, fb=6
    _build_dx7_topology((1,), ((6, 5), (5, 3), (4, 3), (3, 1), (2, 1)), 6),
    # 17: Carriers {1}, 6->5, 5->3, 4->3, 3->1, 2->1, fb=2
    _build_dx7_topology((1,), ((6, 5), (5, 3), (4, 3), (3, 1), (2, 1)), 2),
    # 18: Carriers {1}, 6->5, 5->4, 4->3, 3->1, 2->1, fb=3
    _build_dx7_topology((1,), ((6, 5), (5, 4), (4, 3), (3, 1), (2, 1)), 3),
    # 19: Carriers {1,4,5}, 6->5, 6->4, 3->2->1, fb=6
    _build_dx7_topology((1, 4, 5), ((6, 5), (6, 4), (3, 2), (2, 1)), 6),
    # 20: Carriers {1,2,4}, 6->4, 5->4, 3->2, 3->1, fb=3
    _build_dx7_topology((1, 2, 4), ((6, 4), (5, 4), (3, 2), (3, 1)), 3),
    # 21: Carriers {1,2,4,5}, 6->5, 6->4, 3->2, 3->1, fb=3
    _build_dx7_topology((1, 2, 4, 5), ((6, 5), (6, 4), (3, 2), (3, 1)), 3),
    # 22: Carriers {1,3,4,5}, 6->5, 6->4, 6->3, 2->1, fb=6
    _build_dx7_topology((1, 3, 4, 5), ((6, 5), (6, 4), (6, 3), (2, 1)), 6),
    # 23: Carriers {1,2,4,5}, 6->5, 6->4, 3->2, fb=6
    _build_dx7_topology((1, 2, 4, 5), ((6, 5), (6, 4), (3, 2)), 6),
    # 24: Carriers {1,2,3,4,5}, 6->5, 6->4, 6->3, fb=6
    _build_dx7_topology((1, 2, 3, 4, 5), ((6, 5), (6, 4), (6, 3)), 6),
    # 25: Carriers {1,2,3,4,5}, 6->5, 6->4, fb=6
    _build_dx7_topology((1, 2, 3, 4, 5), ((6, 5), (6, 4)), 6),
    # 26: Carriers {1,2,4}, 6->4, 5->4, 3->2, fb=6
    _build_dx7_topology((1, 2, 4), ((6, 4), (5, 4), (3, 2)), 6),
    # 27: Carriers {1,2,4}, 6->4, 5->4, 3->2, fb=3
    _build_dx7_topology((1, 2, 4), ((6, 4), (5, 4), (3, 2)), 3),
    # 28: Carriers {1,3,6}, 5->4, 4->3, 2->1, fb=5
    _build_dx7_topology((1, 3, 6), ((5, 4), (4, 3), (2, 1)), 5),
    # 29: Carriers {1,2,3,5}, 6->5, 4->3, fb=6
    _build_dx7_topology((1, 2, 3, 5), ((6, 5), (4, 3)), 6),
    # 30: Carriers {1,2,3,6}, 5->4, 4->3, fb=5
    _build_dx7_topology((1, 2, 3, 6), ((5, 4), (4, 3)), 5),
    # 31: Carriers {1,2,3,4,5}, 6->5, fb=6
    _build_dx7_topology((1, 2, 3, 4, 5), ((6, 5),), 6),
    # 32: Carriers {1,2,3,4,5,6}, additive, fb=6
    _build_dx7_topology((1, 2, 3, 4, 5, 6), (), 6),
)


def dx7_topology(algorithm_id: int) -> Dx7Topology:
    """Look up a validated DX7 topology (``1..=32``)."""
    if (
        isinstance(algorithm_id, bool)
        or not isinstance(algorithm_id, int)
        or algorithm_id < 1
        or algorithm_id > MAX_DX7_ALGORITHMS
    ):
        raise SynthError.invalid_algorithm()
    return DX7_TOPOLOGIES[algorithm_id - 1]


class FmOperatorState:
    """Runtime state of a single FM operator."""

    __slots__ = ("envelope", "phase", "y_prev1", "y_prev2")

    def __init__(self, sample_rate_hz: float, cfg: FmOperatorConfig) -> None:
        if not isinstance(cfg, FmOperatorConfig):
            raise SynthError.invalid_parameter("fm_operator_config")
        self.phase: float = 0.0
        self.y_prev1: float = 0.0
        self.y_prev2: float = 0.0
        self.envelope: OperatorEnvelope = OperatorEnvelope(
            sample_rate_hz, cfg.envelope
        )

    def reset(self) -> None:
        """Reset phase, feedback delays, and envelope."""
        self.phase = 0.0
        self.y_prev1 = 0.0
        self.y_prev2 = 0.0
        self.envelope.reset()

    def clone(self) -> FmOperatorState:
        """Create an independent copy for transactional staging."""
        copy = FmOperatorState.__new__(FmOperatorState)
        copy.phase = self.phase
        copy.y_prev1 = self.y_prev1
        copy.y_prev2 = self.y_prev2
        copy.envelope = self.envelope.clone()
        return copy

    def copy_from(self, other: FmOperatorState) -> None:
        """Copy state from ``other`` into ``self``."""
        if not isinstance(other, FmOperatorState):
            raise SynthError.invalid_parameter("fm_operator_state")
        self.phase = other.phase
        self.y_prev1 = other.y_prev1
        self.y_prev2 = other.y_prev2
        self.envelope.copy_from(other.envelope)


class FmVoice:
    """Complete 6-operator FM / PM voice state."""

    __slots__ = ("_operators", "_sample_rate_hz")

    def __init__(self, sample_rate_hz: float, patch: FmPatchConfig) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(patch, FmPatchConfig):
            raise SynthError.invalid_parameter("fm_patch")
        clean_patch = patch.validate()
        self._sample_rate_hz: float = sr
        self._operators: list[FmOperatorState] = [
            FmOperatorState(sr, op_cfg) for op_cfg in clean_patch.operators
        ]

    def clone(self) -> FmVoice:
        """Create an independent copy for transactional staging."""
        copy = FmVoice.__new__(FmVoice)
        copy._sample_rate_hz = self._sample_rate_hz
        copy._operators = [op.clone() for op in self._operators]
        return copy

    def copy_from(self, other: FmVoice) -> None:
        """Copy state from ``other`` into ``self``."""
        if not isinstance(other, FmVoice):
            raise SynthError.invalid_parameter("fm_voice")
        self._sample_rate_hz = other._sample_rate_hz
        for dst_op, src_op in zip(self._operators, other._operators, strict=True):
            dst_op.copy_from(src_op)

    def apply_patch(self, sample_rate_hz: float, patch: FmPatchConfig) -> None:
        """Update envelope configs and sample rate atomically after validation."""
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(patch, FmPatchConfig):
            raise SynthError.invalid_parameter("fm_patch")
        clean_patch = patch.validate()
        self._sample_rate_hz = sr
        for i, op in enumerate(self._operators):
            op.envelope.set_sample_rate(sr)
            op.envelope.set_config(clean_patch.operators[i].envelope)

    def note_on(self, midi_note: int, patch: FmPatchConfig) -> None:
        """Trigger note-on for all 6 operators with key-rate scaling."""
        if not isinstance(patch, FmPatchConfig):
            raise SynthError.invalid_parameter("fm_patch")
        clean_patch = patch.validate()
        if isinstance(midi_note, bool) or not isinstance(midi_note, int):
            note = 60
        else:
            note = 0 if midi_note < 0 else (127 if midi_note > 127 else midi_note)
        for i, op in enumerate(self._operators):
            op.phase = 0.0
            op.y_prev1 = 0.0
            op.y_prev2 = 0.0
            op.envelope.set_config(clean_patch.operators[i].envelope)
            op.envelope.trigger(note, clean_patch.operators[i].key_rate_scaling)

    def note_off(self) -> None:
        """Trigger release across all 6 operator envelopes."""
        for op in self._operators:
            op.envelope.release()

    def reset(self) -> None:
        """Reset all operator phases, feedback delays, and envelopes immediately."""
        for op in self._operators:
            op.reset()

    def is_active(self) -> bool:
        """Whether any operator envelope remains active."""
        return any(op.envelope.is_active() for op in self._operators)

    def carrier_envelope_level(self, patch: FmPatchConfig) -> float:
        """Maximum instantaneous weighted carrier envelope level in ``[0.0, 1.0]``."""
        if not isinstance(patch, FmPatchConfig):
            raise SynthError.invalid_parameter("fm_patch")
        if not patch._validated:
            patch = patch.validate()
        peak = 0.0
        routing = patch.routing
        if isinstance(routing, FmRoutingDx7):
            alg_id = max(1, min(MAX_DX7_ALGORITHMS, routing.algorithm_id))
            topo = DX7_TOPOLOGIES[alg_id - 1]
            for i, op in enumerate(self._operators):
                if (topo.carriers_mask & (1 << i)) != 0:
                    lvl = op.envelope.current_level() * patch.operators[i].level
                    if lvl > peak:
                        peak = lvl
        elif isinstance(routing, FmRoutingCustom):
            custom = routing.routing
            for i, op in enumerate(self._operators):
                cw = max(0.0, min(1.0, custom.carrier_weights[i]))
                if cw > 0.0:
                    lvl = op.envelope.current_level() * patch.operators[i].level * cw
                    if lvl > peak:
                        peak = lvl
        return max(0.0, min(1.0, flush_denormal(peak)))

    def process_sample(
        self,
        note_hz: float,
        velocity: float,
        mod_index_scale: float,
        patch: FmPatchConfig,
    ) -> float:
        """Render one sample of 6-operator PM/FM audio."""
        if not isinstance(patch, FmPatchConfig):
            raise SynthError.invalid_parameter("fm_patch")
        if not patch._validated:
            patch = patch.validate()
        sr = self._sample_rate_hz
        f_vel = safe_finite_float(velocity)
        vel = max(0.0, min(1.0, f_vel)) if f_vel is not None else 0.0
        f_mod = safe_finite_float(mod_index_scale)
        mod_scale = max(0.0, min(4.0, f_mod)) if f_mod is not None else 1.0
        f_hz = safe_finite_float(note_hz)
        base_hz = f_hz if (f_hz is not None and f_hz > 0.0) else 0.0

        curr_out = [0.0] * NUM_OPERATORS
        op_amps = [0.0] * NUM_OPERATORS

        for i, op_state in enumerate(self._operators):
            cfg = patch.operators[i]
            env_lvl = op_state.envelope.next_sample()
            vel_scale = (
                1.0 - cfg.velocity_sensitivity
            ) + cfg.velocity_sensitivity * vel
            amp = flush_denormal(cfg.level * vel_scale * env_lvl)

            detune_mul = 2.0 ** (cfg.detune_cents / 1200.0)
            if isinstance(cfg.freq_mode, FreqModeRatio):
                op_hz = base_hz * cfg.freq_mode.ratio * detune_mul
            else:
                op_hz = cfg.freq_mode.hz * detune_mul

            if not math.isfinite(op_hz) or op_hz <= 0.0 or op_hz >= 0.495 * sr:
                phase_inc = 0.0
                amp = 0.0
            else:
                phase_inc = _TAU * op_hz / sr

            op_amps[i] = amp
            op_state.phase = wrap_phase(op_state.phase + phase_inc, _TAU)

        routing = patch.routing
        if isinstance(routing, FmRoutingDx7):
            alg_id = max(1, min(MAX_DX7_ALGORITHMS, routing.algorithm_id))
            topo = DX7_TOPOLOGIES[alg_id - 1]
            fb_clamped = max(-MAX_FEEDBACK, min(MAX_FEEDBACK, patch.feedback))

            for i in range(NUM_OPERATORS - 1, -1, -1):
                mod_sum = 0.0
                if i == topo.feedback_op and fb_clamped != 0.0:
                    avg = 0.5 * (
                        self._operators[i].y_prev1 + self._operators[i].y_prev2
                    )
                    mod_sum += fb_clamped * avg

                mask = topo.mod_masks[i]
                for j in range(NUM_OPERATORS):
                    if (mask & (1 << j)) != 0:
                        idx_j = max(
                            0.0,
                            min(
                                MAX_MOD_INDEX,
                                patch.operators[j].mod_index * mod_scale,
                            ),
                        )
                        sig = (
                            curr_out[j] if j > i else self._operators[j].y_prev1
                        )
                        mod_sum += idx_j * sig

                amp_i = op_amps[i]
                if amp_i == 0.0:
                    curr_out[i] = 0.0
                else:
                    curr_out[i] = flush_denormal(
                        amp_i * math.sin(self._operators[i].phase + mod_sum)
                    )

            for op_state, out_i in zip(self._operators, curr_out, strict=True):
                op_state.y_prev2 = op_state.y_prev1
                op_state.y_prev1 = out_i

            total = 0.0
            for i, c in enumerate(curr_out):
                if (topo.carriers_mask & (1 << i)) != 0:
                    total += c
            return flush_denormal(total / float(topo.carrier_count))

        if isinstance(routing, FmRoutingCustom):
            custom = routing.routing
            for i in range(NUM_OPERATORS - 1, -1, -1):
                mod_sum = 0.0
                fb_i = max(-MAX_FEEDBACK, min(MAX_FEEDBACK, custom.feedback[i]))
                if fb_i != 0.0:
                    avg = 0.5 * (
                        self._operators[i].y_prev1 + self._operators[i].y_prev2
                    )
                    mod_sum += fb_i * avg

                row_i = custom.matrix[i]
                for j in range(NUM_OPERATORS):
                    if j == i:
                        continue
                    w = max(
                        -MAX_MOD_INDEX, min(MAX_MOD_INDEX, row_i[j] * mod_scale)
                    )
                    if w != 0.0:
                        sig = (
                            curr_out[j] if j > i else self._operators[j].y_prev1
                        )
                        mod_sum += w * sig

                amp_i = op_amps[i]
                if amp_i == 0.0:
                    curr_out[i] = 0.0
                else:
                    curr_out[i] = flush_denormal(
                        amp_i * math.sin(self._operators[i].phase + mod_sum)
                    )

            for op_state, out_i in zip(self._operators, curr_out, strict=True):
                op_state.y_prev2 = op_state.y_prev1
                op_state.y_prev1 = out_i

            weight_sum = 0.0
            out_sum = 0.0
            for cw_raw, out_i in zip(custom.carrier_weights, curr_out, strict=True):
                cw = max(0.0, min(1.0, cw_raw))
                if cw > 0.0:
                    weight_sum += cw
                    out_sum += cw * out_i
            if weight_sum <= 0.0:
                return 0.0
            return flush_denormal(out_sum / max(1.0, weight_sum))

        return 0.0
