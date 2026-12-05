"""Channel strips, constant-power panning, solo logic, and aux sends (`DAW02`)."""

from __future__ import annotations

import math
from dataclasses import dataclass
from enum import Enum

from daw_mixer.block import AudioBlock
from daw_mixer.error import (
    MAX_BUSES,
    MAX_SENDS,
    U64_MAX,
    MixerError,
    db_to_linear,
    flush_denormal_unchecked,
    validate_finite,
    validate_gain_linear,
    validate_pan,
)

_FRAC_1_SQRT_2: float = math.sqrt(0.5)
_FRAC_PI_4: float = math.pi / 4.0


class SoloMode(Enum):
    """Solo behavior policy when toggling solo on a ``ChannelStrip``."""

    EXCLUSIVE = "Exclusive"
    MULTI = "Multi"


@dataclass(frozen=True, slots=True)
class AuxSend:
    """Aux send routing tap from a strip or bus into another bus."""

    bus_index: int
    level_linear: float
    pre_fader: bool

    def __post_init__(self) -> None:
        if (
            isinstance(self.bus_index, bool)
            or not isinstance(self.bus_index, int)
            or self.bus_index < 0
            or self.bus_index > U64_MAX
        ):
            raise MixerError.invalid_routing(
                f"aux send bus_index {self.bus_index!r} must be a non-negative u64"
            )
        if self.bus_index >= MAX_BUSES:
            raise MixerError.invalid_routing(
                f"aux send bus_index {self.bus_index} >= MAX_BUSES ({MAX_BUSES})"
            )
        if not isinstance(self.pre_fader, bool):
            raise MixerError.out_of_range("pre_fader", "pre_fader must be a bool")
        level = validate_gain_linear(self.level_linear)
        object.__setattr__(self, "level_linear", level)

    @classmethod
    def new(cls, bus_index: int, level_linear: float, pre_fader: bool) -> AuxSend:
        """Create a validated ``AuxSend`` from a linear send level."""
        return cls(bus_index=bus_index, level_linear=level_linear, pre_fader=pre_fader)

    @classmethod
    def new_db(cls, bus_index: int, level_db: float, pre_fader: bool) -> AuxSend:
        """Create a validated ``AuxSend`` from a dBFS send level."""
        level = db_to_linear(level_db)
        return cls(bus_index=bus_index, level_linear=level, pre_fader=pre_fader)


def constant_power_gains(pan: float) -> tuple[float, float]:
    """Compute constant-power stereo panning gains ``(left, right)``.

    Uses the ``-3 dB`` equal-power law:
    ``theta = (pan + 1) * pi / 4``, ``left = cos(theta)``, ``right = sin(theta)``.
    """
    p = validate_pan(pan)
    if p == -1.0:
        return (1.0, 0.0)
    if p == 0.0:
        return (_FRAC_1_SQRT_2, _FRAC_1_SQRT_2)
    if p == 1.0:
        return (0.0, 1.0)
    theta = (p + 1.0) * _FRAC_PI_4
    left = flush_denormal_unchecked(min(max(math.cos(theta), 0.0), 1.0))
    right = flush_denormal_unchecked(min(max(math.sin(theta), 0.0), 1.0))
    return (left, right)


def channel_pan_gain(
    pan_gains: tuple[float, float], channel: int, total_channels: int
) -> float:
    """Per-channel pan multiplier for mono, stereo, or multichannel blocks."""
    if total_channels <= 1:
        return 1.0
    if channel % 2 == 0:
        if channel + 1 == total_channels:
            return _FRAC_1_SQRT_2
        return pan_gains[0]
    return pan_gains[1]


class ChannelStrip:
    """Studio mixer channel strip with gain, mute, solo, polarity, pan, and sends."""

    __slots__ = (
        "_gain_linear",
        "_mute",
        "_solo",
        "_polarity_invert",
        "_pan",
        "_target_bus",
        "_sends",
    )

    def __init__(self, target_bus: int = 0) -> None:
        """Construct a unity-gain, centered ``ChannelStrip``."""
        _validate_bus_target(target_bus, "target_bus")
        self._gain_linear: float = 1.0
        self._mute: bool = False
        self._solo: bool = False
        self._polarity_invert: bool = False
        self._pan: float = 0.0
        self._target_bus: int = target_bus
        self._sends: list[AuxSend] = []

    @classmethod
    def new(cls, target_bus: int = 0) -> ChannelStrip:
        """Construct a ``ChannelStrip`` routed to ``target_bus``."""
        return cls(target_bus)

    def clone(self) -> ChannelStrip:
        """Return a deep copy of this ``ChannelStrip``."""
        dup = ChannelStrip(self._target_bus)
        dup._gain_linear = self._gain_linear
        dup._mute = self._mute
        dup._solo = self._solo
        dup._polarity_invert = self._polarity_invert
        dup._pan = self._pan
        dup._sends = list(self._sends)
        return dup

    def gain_linear(self) -> float:
        """Current linear fader gain (``[0.0, MAX_GAIN_LINEAR]``)."""
        return self._gain_linear

    def is_muted(self) -> bool:
        """Whether the strip is muted."""
        return self._mute

    def is_soloed(self) -> bool:
        """Whether the strip is soloed."""
        return self._solo

    def is_polarity_inverted(self) -> bool:
        """Whether phase polarity is inverted (``-1.0`` multiplier)."""
        return self._polarity_invert

    def pan(self) -> float:
        """Current pan position in ``[-1.0, 1.0]``."""
        return self._pan

    def target_bus(self) -> int:
        """Destination bus index."""
        return self._target_bus

    def sends(self) -> list[AuxSend]:
        """Return a copy of configured aux sends on this strip."""
        return list(self._sends)

    def set_gain_linear(self, gain: float) -> None:
        """Set linear fader gain (``[0.0, MAX_GAIN_LINEAR]``)."""
        self._gain_linear = validate_gain_linear(gain)

    def set_gain_db(self, db: float) -> None:
        """Set fader gain in dBFS (``[MIN_GAIN_DB, MAX_GAIN_DB]``)."""
        self._gain_linear = db_to_linear(db)

    def set_mute(self, mute: bool) -> None:
        """Set mute flag."""
        if not isinstance(mute, bool):
            raise MixerError.out_of_range("mute", "mute must be a bool")
        self._mute = mute

    def set_solo(self, solo: bool) -> None:
        """Set solo flag directly on this strip."""
        if not isinstance(solo, bool):
            raise MixerError.out_of_range("solo", "solo must be a bool")
        self._solo = solo

    def set_polarity_invert(self, invert: bool) -> None:
        """Set polarity inversion flag (``True`` multiplies samples by ``-1.0``)."""
        if not isinstance(invert, bool):
            raise MixerError.out_of_range(
                "polarity_invert", "polarity_invert must be a bool"
            )
        self._polarity_invert = invert

    def set_pan(self, pan: float) -> None:
        """Set stereo/multichannel pan in ``[-1.0, 1.0]``."""
        self._pan = validate_pan(pan)

    def set_target_bus(self, target_bus: int) -> None:
        """Retarget main strip output bus (``0..MAX_BUSES``)."""
        _validate_bus_target(target_bus, "target_bus")
        self._target_bus = target_bus

    def add_send(self, send: AuxSend) -> None:
        """Attach a validated ``AuxSend`` to this strip, bounded by ``MAX_SENDS``."""
        if not isinstance(send, AuxSend):
            raise MixerError.out_of_range("send", "expected AuxSend")
        if len(self._sends) >= MAX_SENDS:
            raise MixerError.limit_exceeded(
                "MAX_SENDS", len(self._sends) + 1, MAX_SENDS
            )
        clean = AuxSend.new(send.bus_index, send.level_linear, send.pre_fader)
        self._sends.append(clean)

    def is_audible(self, any_solo: bool) -> bool:
        """Evaluate whether the strip's post-fader path is audible."""
        if not isinstance(any_solo, bool):
            raise MixerError.out_of_range("any_solo", "any_solo must be a bool")
        if any_solo:
            return self._solo and not self._mute
        return not self._mute

    def process_into(
        self,
        input_block: AudioBlock,
        any_solo: bool,
        output: AudioBlock,
    ) -> None:
        """Process ``input_block`` atomically into ``output``."""
        if not isinstance(input_block, AudioBlock) or not isinstance(
            output, AudioBlock
        ):
            raise MixerError.out_of_range("block", "expected AudioBlock")
        input_block.check_compatible(output)
        for s in input_block._samples:
            validate_finite("sample", s)

        channels = input_block.channels()
        frames = input_block.frames()
        pan_gains = constant_power_gains(self._pan)
        polarity = -1.0 if self._polarity_invert else 1.0
        audible = self.is_audible(any_solo)

        if not audible or self._gain_linear == 0.0:
            output.clear()
            return

        ch_gains: list[float] = []
        for ch in range(channels):
            g = polarity * self._gain_linear * channel_pan_gain(pan_gains, ch, channels)
            if not math.isfinite(g):
                raise MixerError.non_finite_output()
            ch_gains.append(g)

        rendered: list[float] = []
        for ch, g in enumerate(ch_gains):
            start = ch * frames
            for s in input_block._samples[start : start + frames]:
                v = s * g
                if not math.isfinite(v):
                    raise MixerError.non_finite_output()
                rendered.append(flush_denormal_unchecked(v))

        output._samples = rendered

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, ChannelStrip):
            return NotImplemented
        return (
            self._gain_linear == other._gain_linear
            and self._mute == other._mute
            and self._solo == other._solo
            and self._polarity_invert == other._polarity_invert
            and self._pan == other._pan
            and self._target_bus == other._target_bus
            and self._sends == other._sends
        )


def _validate_bus_target(bus_idx: int, field: str) -> None:
    if (
        isinstance(bus_idx, bool)
        or not isinstance(bus_idx, int)
        or bus_idx < 0
        or bus_idx > U64_MAX
    ):
        raise MixerError.invalid_routing(
            f"{field} {bus_idx!r} must be a non-negative u64"
        )
    if bus_idx >= MAX_BUSES:
        raise MixerError.invalid_routing(
            f"{field} {bus_idx} >= MAX_BUSES ({MAX_BUSES})"
        )
