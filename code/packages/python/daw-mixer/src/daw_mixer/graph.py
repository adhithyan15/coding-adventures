"""Acyclic aux/submix bus routing graph (``StudioMixer``, `DAW02`)."""

from __future__ import annotations

import math
from collections import deque
from collections.abc import Sequence

from daw_mixer.block import AudioBlock
from daw_mixer.error import (
    MAX_BUSES,
    MAX_SENDS,
    MAX_STRIPS,
    U64_MAX,
    MixerError,
    checked_sample_count,
    db_to_linear,
    flush_denormal_unchecked,
    validate_finite,
    validate_gain_linear,
    validate_pan,
    validate_sample_rate,
)
from daw_mixer.limiter import SafetyLimiter, SafetyLimiterConfig
from daw_mixer.strip import AuxSend, ChannelStrip, SoloMode, channel_pan_gain

_FRAC_PI_2: float = math.pi / 2.0
_F64_EPSILON: float = 2.220446049250313e-16


class Bus:
    """Routing and processing bus inside ``StudioMixer``."""

    __slots__ = (
        "_gain_linear",
        "_mute",
        "_polarity_invert",
        "_pan",
        "_parent_bus",
        "_sends",
        "_limiter",
    )

    def __init__(self, parent_bus: int | None = None) -> None:
        """Construct a unity-gain, centered ``Bus``."""
        self._gain_linear: float = 1.0
        self._mute: bool = False
        self._polarity_invert: bool = False
        self._pan: float = 0.0
        self._parent_bus: int | None = parent_bus
        self._sends: list[AuxSend] = []
        self._limiter: SafetyLimiter | None = None

    def clone(self) -> Bus:
        """Return a deep copy of this ``Bus``."""
        dup = Bus(self._parent_bus)
        dup._gain_linear = self._gain_linear
        dup._mute = self._mute
        dup._polarity_invert = self._polarity_invert
        dup._pan = self._pan
        dup._sends = list(self._sends)
        dup._limiter = self._limiter.clone() if self._limiter is not None else None
        return dup

    def gain_linear(self) -> float:
        """Current linear bus fader gain."""
        return self._gain_linear

    def is_muted(self) -> bool:
        """Whether this bus is muted."""
        return self._mute

    def is_polarity_inverted(self) -> bool:
        """Whether bus polarity is inverted."""
        return self._polarity_invert

    def pan(self) -> float:
        """Current bus pan in ``[-1.0, 1.0]``."""
        return self._pan

    def parent_bus(self) -> int | None:
        """Optional parent bus index (``None`` for root / Master output buses)."""
        return self._parent_bus

    def sends(self) -> list[AuxSend]:
        """Return a copy of configured bus-to-bus aux sends."""
        return list(self._sends)

    def limiter(self) -> SafetyLimiter | None:
        """Optional safety limiter attached to this bus."""
        return self._limiter

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Bus):
            return NotImplemented
        return (
            self._gain_linear == other._gain_linear
            and self._mute == other._mute
            and self._polarity_invert == other._polarity_invert
            and self._pan == other._pan
            and self._parent_bus == other._parent_bus
            and self._sends == other._sends
            and self._limiter == other._limiter
        )


class StudioMixer:
    """Studio mixer combining strips, acyclic bus routing, and safety limiting."""

    __slots__ = (
        "_channels",
        "_frames",
        "_sample_rate_hz",
        "_buses",
        "_strips",
        "_topo_order",
    )

    def __init__(
        self,
        channels: int,
        frames: int,
        sample_rate_hz: float,
        bus_count: int,
    ) -> None:
        """Construct a ``StudioMixer`` with ``bus_count`` (``1..=MAX_BUSES``) buses."""
        checked_sample_count(channels, frames)
        sr = validate_sample_rate(sample_rate_hz)

        if isinstance(bus_count, bool) or not isinstance(bus_count, int):
            raise MixerError.out_of_range("bus_count", "bus_count must be an integer")
        if bus_count <= 0:
            raise MixerError.out_of_range("bus_count", "bus_count must be >= 1")
        if bus_count > U64_MAX:
            raise MixerError.checked_overflow("bus_count")
        if bus_count > MAX_BUSES:
            raise MixerError.limit_exceeded("MAX_BUSES", bus_count, MAX_BUSES)

        buses = [Bus(None if i == 0 else 0) for i in range(bus_count)]
        topo_order = self._kahn_toposort(buses)
        if topo_order is None:
            raise MixerError.cycle_detected(0, 0)

        self._channels: int = channels
        self._frames: int = frames
        self._sample_rate_hz: float = sr
        self._buses: list[Bus] = buses
        self._strips: list[ChannelStrip] = []
        self._topo_order: list[int] = topo_order

    @classmethod
    def new(
        cls,
        channels: int,
        frames: int,
        sample_rate_hz: float,
        bus_count: int,
    ) -> StudioMixer:
        """Construct a ``StudioMixer`` (alias for ``StudioMixer(...)``)."""
        return cls(channels, frames, sample_rate_hz, bus_count)

    def channels(self) -> int:
        """Block channel count."""
        return self._channels

    def frames(self) -> int:
        """Block frame count."""
        return self._frames

    def sample_rate_hz(self) -> float:
        """Sample rate in Hertz."""
        return self._sample_rate_hz

    def buses(self) -> list[Bus]:
        """Return copies of configured buses (``0..bus_count``)."""
        return [b.clone() for b in self._buses]

    def strips(self) -> list[ChannelStrip]:
        """Return copies of configured channel strips (``0..strip_count``)."""
        return [s.clone() for s in self._strips]

    def topo_order(self) -> list[int]:
        """Return copy of current iterative Kahn topological order of bus indices."""
        return list(self._topo_order)

    def total_sends(self) -> int:
        """Total number of aux sends across all strips and buses (``<= MAX_SENDS``)."""
        strip_sends = sum(len(s._sends) for s in self._strips)
        bus_sends = sum(len(b._sends) for b in self._buses)
        return strip_sends + bus_sends

    def add_strip(self, strip: ChannelStrip) -> int:
        """Add a ``ChannelStrip`` after validating strip/bus/send bounds."""
        if not isinstance(strip, ChannelStrip):
            raise MixerError.out_of_range("strip", "expected ChannelStrip")
        if len(self._strips) >= MAX_STRIPS:
            raise MixerError.limit_exceeded(
                "MAX_STRIPS", len(self._strips) + 1, MAX_STRIPS
            )
        self._validate_bus_index(strip.target_bus())
        for send in strip._sends:
            self._validate_bus_index(send.bus_index)
        new_total_sends = self.total_sends() + len(strip._sends)
        if new_total_sends > MAX_SENDS:
            raise MixerError.limit_exceeded("MAX_SENDS", new_total_sends, MAX_SENDS)

        idx = len(self._strips)
        self._strips.append(strip.clone())
        return idx

    def strip(self, strip_idx: int) -> ChannelStrip:
        """Return a copy of the strip at ``strip_idx``."""
        idx = self._validate_strip_index(strip_idx)
        return self._strips[idx].clone()

    def set_strip_gain_linear(self, strip_idx: int, gain: float) -> None:
        """Set linear fader gain on strip ``strip_idx``."""
        idx = self._validate_strip_index(strip_idx)
        self._strips[idx].set_gain_linear(gain)

    def set_strip_gain_db(self, strip_idx: int, db: float) -> None:
        """Set dBFS fader gain on strip ``strip_idx``."""
        idx = self._validate_strip_index(strip_idx)
        self._strips[idx].set_gain_db(db)

    def set_strip_mute(self, strip_idx: int, mute: bool) -> None:
        """Set mute flag on strip ``strip_idx``."""
        idx = self._validate_strip_index(strip_idx)
        self._strips[idx].set_mute(mute)

    def set_strip_polarity_invert(self, strip_idx: int, invert: bool) -> None:
        """Set polarity inversion on strip ``strip_idx``."""
        idx = self._validate_strip_index(strip_idx)
        self._strips[idx].set_polarity_invert(invert)

    def set_strip_pan(self, strip_idx: int, pan: float) -> None:
        """Set constant-power pan on strip ``strip_idx``."""
        idx = self._validate_strip_index(strip_idx)
        self._strips[idx].set_pan(pan)

    def set_strip_target_bus(self, strip_idx: int, target_bus: int) -> None:
        """Retarget strip ``strip_idx`` to ``target_bus``."""
        idx = self._validate_strip_index(strip_idx)
        bus = self._validate_bus_index(target_bus)
        self._strips[idx].set_target_bus(bus)

    def add_strip_send(self, strip_idx: int, send: AuxSend) -> None:
        """Add an ``AuxSend`` to strip ``strip_idx``."""
        idx = self._validate_strip_index(strip_idx)
        if not isinstance(send, AuxSend):
            raise MixerError.out_of_range("send", "expected AuxSend")
        self._validate_bus_index(send.bus_index)
        current_sends = self.total_sends()
        if current_sends >= MAX_SENDS:
            raise MixerError.limit_exceeded("MAX_SENDS", current_sends + 1, MAX_SENDS)
        self._strips[idx].add_send(send)

    def set_strip_solo(self, strip_idx: int, solo: bool, mode: SoloMode) -> None:
        """Toggle solo on ``strip_idx`` using ``SoloMode``."""
        idx = self._validate_strip_index(strip_idx)
        if not isinstance(solo, bool):
            raise MixerError.out_of_range("solo", "solo must be a bool")
        if not isinstance(mode, SoloMode):
            raise MixerError.out_of_range("mode", "expected SoloMode")
        if solo and mode == SoloMode.EXCLUSIVE:
            for s in self._strips:
                s.set_solo(False)
        self._strips[idx].set_solo(solo)

    def set_bus_gain_linear(self, bus_idx: int, gain: float) -> None:
        """Configure linear gain on bus ``bus_idx``."""
        idx = self._validate_bus_index(bus_idx)
        self._buses[idx]._gain_linear = validate_gain_linear(gain)

    def set_bus_gain_db(self, bus_idx: int, db: float) -> None:
        """Configure dBFS gain on bus ``bus_idx``."""
        idx = self._validate_bus_index(bus_idx)
        self._buses[idx]._gain_linear = db_to_linear(db)

    def set_bus_mute(self, bus_idx: int, mute: bool) -> None:
        """Set mute flag on bus ``bus_idx``."""
        idx = self._validate_bus_index(bus_idx)
        if not isinstance(mute, bool):
            raise MixerError.out_of_range("mute", "mute must be a bool")
        self._buses[idx]._mute = mute

    def set_bus_polarity_invert(self, bus_idx: int, invert: bool) -> None:
        """Set polarity inversion on bus ``bus_idx``."""
        idx = self._validate_bus_index(bus_idx)
        if not isinstance(invert, bool):
            raise MixerError.out_of_range(
                "polarity_invert", "polarity_invert must be a bool"
            )
        self._buses[idx]._polarity_invert = invert

    def set_bus_pan(self, bus_idx: int, pan: float) -> None:
        """Set pan on bus ``bus_idx``."""
        idx = self._validate_bus_index(bus_idx)
        self._buses[idx]._pan = validate_pan(pan)

    def set_bus_limiter(
        self, bus_idx: int, config: SafetyLimiterConfig | None
    ) -> None:
        """Attach or remove a ``SafetyLimiter`` on bus ``bus_idx``."""
        idx = self._validate_bus_index(bus_idx)
        limiter = (
            SafetyLimiter(self._channels, self._sample_rate_hz, config)
            if config is not None
            else None
        )
        self._buses[idx]._limiter = limiter

    def set_bus_parent(self, bus_idx: int, parent_bus: int | None) -> None:
        """Set ``parent_bus`` for ``bus_idx`` atomically, rejecting any cycle."""
        idx = self._validate_bus_index(bus_idx)
        p_idx: int | None = None
        if parent_bus is not None:
            p_idx = self._validate_bus_index(parent_bus)
            if p_idx == idx:
                raise MixerError.cycle_detected(idx, p_idx)

        candidate = [b.clone() for b in self._buses]
        candidate[idx]._parent_bus = p_idx
        order = self._kahn_toposort(candidate)
        if order is None:
            raise MixerError.cycle_detected(
                idx, p_idx if p_idx is not None else idx
            )
        self._buses = candidate
        self._topo_order = order

    def add_bus_send(self, source_bus: int, send: AuxSend) -> None:
        """Add an aux send from ``source_bus`` to ``send.bus_index`` atomically."""
        src = self._validate_bus_index(source_bus)
        if not isinstance(send, AuxSend):
            raise MixerError.out_of_range("send", "expected AuxSend")
        self._validate_bus_index(send.bus_index)
        current_sends = self.total_sends()
        if current_sends >= MAX_SENDS:
            raise MixerError.limit_exceeded("MAX_SENDS", current_sends + 1, MAX_SENDS)
        clean = AuxSend.new(send.bus_index, send.level_linear, send.pre_fader)
        if src == clean.bus_index:
            raise MixerError.cycle_detected(src, clean.bus_index)

        candidate = [b.clone() for b in self._buses]
        candidate[src]._sends.append(clean)
        order = self._kahn_toposort(candidate)
        if order is None:
            raise MixerError.cycle_detected(src, clean.bus_index)
        self._buses = candidate
        self._topo_order = order

    def process(
        self, strip_inputs: Sequence[AudioBlock], out_master: AudioBlock
    ) -> None:
        """Render all strips through the bus graph and copy Master to ``out_master``."""
        self._validate_block_geometry(out_master)
        bus_blocks = self.process_with_bus_outputs(strip_inputs)
        out_master.copy_from(bus_blocks[0])

    def process_with_bus_outputs(
        self, strip_inputs: Sequence[AudioBlock]
    ) -> list[AudioBlock]:
        """Render all strips through the bus graph and return every bus buffer."""
        total_sends = self.total_sends()
        if total_sends > MAX_SENDS:
            raise MixerError.limit_exceeded("MAX_SENDS", total_sends, MAX_SENDS)
        if not isinstance(strip_inputs, Sequence) or isinstance(
            strip_inputs, str | bytes | bytearray
        ):
            raise MixerError.out_of_range(
                "strip_inputs", "strip_inputs must be a sequence of AudioBlock"
            )
        if len(strip_inputs) != len(self._strips):
            raise MixerError.dimension_mismatch(
                f"{len(self._strips)} strip input blocks",
                f"{len(strip_inputs)} strip input blocks",
            )
        for blk in strip_inputs:
            self._validate_block_geometry(blk)
            for s in blk._samples:
                validate_finite("sample", s)

        bus_count = len(self._buses)
        bus_blocks = [
            AudioBlock(self._channels, self._frames, self._sample_rate_hz)
            for _ in range(bus_count)
        ]

        any_solo = any(s.is_soloed() for s in self._strips)
        scratch = AudioBlock(self._channels, self._frames, self._sample_rate_hz)

        # 1. Render every channel strip into its target bus and pre/post aux sends.
        for strip, input_blk in zip(self._strips, strip_inputs, strict=True):
            self._validate_bus_index(strip.target_bus())
            for send in strip._sends:
                self._validate_bus_index(send.bus_index)

            if any(s.pre_fader for s in strip._sends):
                pol = -1.0 if strip.is_polarity_inverted() else 1.0
                scratch.clear()
                scratch.accumulate_from(input_blk, pol)
                for send in strip._sends:
                    if send.pre_fader and send.level_linear > 0.0:
                        bus_blocks[send.bus_index].accumulate_from(
                            scratch, send.level_linear
                        )

            strip.process_into(input_blk, any_solo, scratch)
            bus_blocks[strip.target_bus()].accumulate_from(scratch, 1.0)
            for send in strip._sends:
                if not send.pre_fader and send.level_linear > 0.0:
                    bus_blocks[send.bus_index].accumulate_from(
                        scratch, send.level_linear
                    )

        # 2. Evaluate buses iteratively in Kahn topological order.
        bus_limiters: list[SafetyLimiter | None] = [
            b._limiter.clone() if b._limiter is not None else None for b in self._buses
        ]

        for u in self._topo_order:
            bus = self._buses[u]
            if any(s.pre_fader for s in bus._sends):
                pol = -1.0 if bus._polarity_invert else 1.0
                scratch.clear()
                scratch.accumulate_from(bus_blocks[u], pol)
                for send in bus._sends:
                    if send.pre_fader and send.level_linear > 0.0:
                        bus_blocks[send.bus_index].accumulate_from(
                            scratch, send.level_linear
                        )

            self._apply_bus_stage(bus, bus_blocks[u], scratch)
            limiter = bus_limiters[u]
            if limiter is not None:
                limiter.process_block(scratch)
            bus_blocks[u].copy_from(scratch)

            for send in bus._sends:
                if not send.pre_fader and send.level_linear > 0.0:
                    bus_blocks[send.bus_index].accumulate_from(
                        scratch, send.level_linear
                    )

            if bus._parent_bus is not None:
                bus_blocks[bus._parent_bus].accumulate_from(scratch, 1.0)

        for bus, lim in zip(self._buses, bus_limiters, strict=True):
            bus._limiter = lim

        return bus_blocks

    @staticmethod
    def _apply_bus_stage(
        bus: Bus, input_block: AudioBlock, output: AudioBlock
    ) -> None:
        if bus._mute or bus._gain_linear == 0.0:
            output.clear()
            return
        channels = input_block.channels()
        frames = input_block.frames()
        pan_gains = _bus_balance_gains(bus._pan)
        polarity = -1.0 if bus._polarity_invert else 1.0

        ch_gains: list[float] = []
        for ch in range(channels):
            pan_mul = (
                1.0
                if bus._pan == 0.0
                else channel_pan_gain(pan_gains, ch, channels)
            )
            g = polarity * bus._gain_linear * pan_mul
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

    def _validate_bus_index(self, bus_idx: int) -> int:
        if (
            isinstance(bus_idx, bool)
            or not isinstance(bus_idx, int)
            or bus_idx < 0
            or bus_idx > U64_MAX
        ):
            raise MixerError.invalid_routing(
                f"bus index {bus_idx!r} must be a non-negative u64"
            )
        if bus_idx >= len(self._buses):
            raise MixerError.invalid_routing(
                f"bus index {bus_idx} >= bus_count ({len(self._buses)})"
            )
        return bus_idx

    def _validate_strip_index(self, strip_idx: int) -> int:
        if (
            isinstance(strip_idx, bool)
            or not isinstance(strip_idx, int)
            or strip_idx < 0
            or strip_idx > U64_MAX
        ):
            raise MixerError.out_of_range(
                "strip_idx", f"strip_idx {strip_idx!r} must be a non-negative u64"
            )
        if strip_idx >= len(self._strips):
            raise MixerError.out_of_range(
                "strip_idx", f"strip {strip_idx} >= {len(self._strips)}"
            )
        return strip_idx

    def _validate_block_geometry(self, block: AudioBlock) -> None:
        if not isinstance(block, AudioBlock):
            raise MixerError.out_of_range("block", "expected AudioBlock")
        if block.channels() != self._channels or block.frames() != self._frames:
            raise MixerError.dimension_mismatch(
                f"{self._channels}ch x {self._frames}fr",
                f"{block.channels()}ch x {block.frames()}fr",
            )
        if abs(block.sample_rate_hz() - self._sample_rate_hz) > _F64_EPSILON:
            raise MixerError.dimension_mismatch(
                f"{self._sample_rate_hz} Hz", f"{block.sample_rate_hz()} Hz"
            )

    @staticmethod
    def _kahn_toposort(buses: list[Bus]) -> list[int] | None:
        """Iterative Kahn topological sort over bus parent and send edges."""
        n = len(buses)
        in_degree = [0] * n
        outgoing: list[list[int]] = [[] for _ in range(n)]

        for src, bus in enumerate(buses):
            if bus._parent_bus is not None:
                parent = bus._parent_bus
                if parent >= n or parent == src:
                    return None
                outgoing[src].append(parent)
                in_degree[parent] += 1
            for send in bus._sends:
                dst = send.bus_index
                if dst >= n or dst == src:
                    return None
                outgoing[src].append(dst)
                in_degree[dst] += 1

        queue: deque[int] = deque(
            node for node, deg in enumerate(in_degree) if deg == 0
        )
        order: list[int] = []
        while queue:
            u = queue.popleft()
            order.append(u)
            for v in outgoing[u]:
                in_degree[v] -= 1
                if in_degree[v] == 0:
                    queue.append(v)

        return order if len(order) == n else None


def _bus_balance_gains(pan: float) -> tuple[float, float]:
    """Unity-center (0 dB) stereo/multichannel balance law for buses."""
    p = validate_pan(pan)
    if p == 0.0:
        return (1.0, 1.0)
    if p == -1.0:
        return (1.0, 0.0)
    if p == 1.0:
        return (0.0, 1.0)
    if p < 0.0:
        right = flush_denormal_unchecked(
            min(max(math.sin((p + 1.0) * _FRAC_PI_2), 0.0), 1.0)
        )
        return (1.0, right)
    left = flush_denormal_unchecked(min(max(math.cos(p * _FRAC_PI_2), 0.0), 1.0))
    return (left, 1.0)
