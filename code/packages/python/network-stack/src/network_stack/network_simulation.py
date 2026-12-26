"""A deterministic, virtual-time link for studying unreliable networks.

Unlike :class:`NetworkWire`, this link does not deliver every frame
immediately. Each send can carry an explicit impairment script, so a learner
can reproduce loss, delay, duplicates, and reordering without a real clock,
host sockets, threads, or random choices.

The implementation is deliberately a link only. It knows nothing about TCP,
UDP, IP, or Ethernet; in particular, it never retransmits a lost frame.
"""

from __future__ import annotations

import heapq
from dataclasses import dataclass

MAX_TICK = 2**53 - 1
MAX_SEQUENCE = 2**53 - 1
MAX_COPIES = 65_535
MAX_FRAME_BYTES = 1_048_576
MAX_PENDING_COPIES = 100_000
MAX_PENDING_FRAME_BYTES = 64 * 1_048_576
MAX_TRACE_EVENTS = 1_000_000
MAX_TRACE_FRAME_HEX_BYTES = 64 * 1_048_576


def _tightened(name: str, builtin: int, given: int | None) -> int:
    """The limit in force when a caller asks for ``given``.

    A caller may only *tighten* a built-in safety cap, never loosen it, so the
    answer is the smaller of the two:

    ======  =================
    given   limit in force
    ======  =================
    None    ``builtin``
    10      min(builtin, 10)
    huge    ``builtin``
    0, -1   error
    2.5     error (not an int; neither is ``True``)
    ======  =================
    """
    if given is None:
        return builtin
    if type(given) is not int or given <= 0:
        raise ValueError(f"{name} must be a positive int")
    return min(builtin, given)


def _exact_int(value: object, minimum: int, maximum: int, name: str) -> int:
    """Validate an integer without accepting ``bool`` as an integer."""
    if type(value) is not int or not minimum <= value <= maximum:
        raise ValueError(f"{name} must be an integer in {minimum}..{maximum}")
    return value


@dataclass(frozen=True, slots=True)
class LinkImpairment:
    """Caller-supplied, deterministic behavior for one frame send.

    ``copies`` counts the original transmission plus any duplicates. A drop
    emits no queued copies, although its send still appears in the trace.
    """

    drop: bool = False
    delay: int = 0
    copies: int = 1

    def __post_init__(self) -> None:
        if type(self.drop) is not bool:
            raise ValueError("drop must be a bool")
        _exact_int(self.delay, 0, MAX_TICK, "delay")
        _exact_int(self.copies, 1, MAX_COPIES, "copies")


@dataclass(frozen=True, slots=True)
class SendTrace:
    """An immutable trace record for an accepted send."""

    event: str
    sequence: int
    source: str
    tick: int
    drop: bool
    delay: int
    copies: int


@dataclass(frozen=True, slots=True)
class DeliveryTrace:
    """An immutable trace record for one frame copy returned to a receiver."""

    event: str
    sequence: int
    copy_index: int
    receiver: str
    tick: int
    frame: str


class DeterministicLink:
    """A bounded two-endpoint link with a finite integer virtual clock.

    Ready frames are selected by ``(delivery_tick, send_sequence,
    copy_index)``. Separate endpoint reads prevent traffic in one direction
    from consuming the other direction's events, while a single sequence
    counter gives every send a globally stable order.

    ``NetworkWire`` remains the right choice for existing examples that need
    the original immediate FIFO semantics. This class is opt-in.
    """

    def __init__(
        self,
        *,
        max_pending_copies: int | None = None,
        max_pending_frame_bytes: int | None = None,
        max_trace_events: int | None = None,
        max_trace_frame_hex_bytes: int | None = None,
    ) -> None:
        # Each keyword can only tighten the module's built-in cap.
        self._max_pending_copies = _tightened(
            "max_pending_copies", MAX_PENDING_COPIES, max_pending_copies
        )
        self._max_pending_frame_bytes = _tightened(
            "max_pending_frame_bytes",
            MAX_PENDING_FRAME_BYTES,
            max_pending_frame_bytes,
        )
        self._max_trace_events = _tightened(
            "max_trace_events", MAX_TRACE_EVENTS, max_trace_events
        )
        self._max_trace_frame_hex_bytes = _tightened(
            "max_trace_frame_hex_bytes",
            MAX_TRACE_FRAME_HEX_BYTES,
            max_trace_frame_hex_bytes,
        )
        self._now = 0
        self._next_sequence = 0
        # Separate heaps keep receive selection logarithmic, even with many
        # scripted duplicates. Tuple order is the contract's stable order.
        self._pending: dict[str, list[tuple[int, int, int, bytes]]] = {
            "a": [],
            "b": [],
        }
        self._pending_count = 0
        self._pending_frame_bytes = 0
        self._trace: list[SendTrace | DeliveryTrace] = []
        self._trace_frame_hex_bytes = 0

    @property
    def now(self) -> int:
        """The current virtual tick, initially zero."""
        return self._now

    @property
    def trace(self) -> tuple[SendTrace | DeliveryTrace, ...]:
        """An immutable snapshot of accepted sends and consumed deliveries."""
        return tuple(self._trace)

    @property
    def pending_copies(self) -> int:
        """The number of frame copies currently queued for future receipt."""
        return self._pending_count

    def advance_to(self, tick: int) -> None:
        """Move virtual time forward; advancing to the current tick is valid."""
        target = _exact_int(tick, 0, MAX_TICK, "tick")
        if target < self._now:
            raise ValueError("tick cannot move backwards")
        self._now = target

    def send(
        self,
        endpoint: str,
        frame: bytes,
        impairment: LinkImpairment | None = None,
    ) -> None:
        """Send immutable frame bytes from ``a`` or ``b`` using one script."""
        source = self._validate_endpoint(endpoint)
        if type(frame) is not bytes:
            raise ValueError("frame must be immutable bytes")
        if len(frame) > MAX_FRAME_BYTES:
            raise ValueError(f"frame exceeds {MAX_FRAME_BYTES} bytes")
        script = LinkImpairment() if impairment is None else impairment
        if type(script) is not LinkImpairment:
            raise ValueError("impairment must be a LinkImpairment")

        # Preflight every limit before touching sequence, trace, or queue state.
        delivery_tick = self._now + script.delay
        if delivery_tick > MAX_TICK:
            raise ValueError("delivery tick exceeds the clock limit")
        if self._next_sequence > MAX_SEQUENCE:
            raise ValueError("send sequence limit exhausted")
        if len(self._trace) >= self._max_trace_events:
            raise ValueError("trace event limit exhausted")
        copies_to_queue = 0 if script.drop else script.copies
        pending_bytes = len(frame) * copies_to_queue
        if self._pending_count + copies_to_queue > self._max_pending_copies:
            raise ValueError("pending copy limit exceeded")
        if self._pending_frame_bytes + pending_bytes > self._max_pending_frame_bytes:
            raise ValueError("pending frame byte limit exceeded")

        sequence = self._next_sequence
        self._next_sequence += 1
        self._trace.append(
            SendTrace(
                "send",
                sequence,
                source,
                self._now,
                script.drop,
                script.delay,
                script.copies,
            )
        )
        if not script.drop:
            receiver = "b" if source == "a" else "a"
            queue = self._pending[receiver]
            for copy_index in range(script.copies):
                heapq.heappush(queue, (delivery_tick, sequence, copy_index, frame))
            self._pending_count += copies_to_queue
            self._pending_frame_bytes += pending_bytes

    def send_a(self, frame: bytes, impairment: LinkImpairment | None = None) -> None:
        """Send from endpoint A toward endpoint B."""
        self.send("a", frame, impairment)

    def send_b(self, frame: bytes, impairment: LinkImpairment | None = None) -> None:
        """Send from endpoint B toward endpoint A."""
        self.send("b", frame, impairment)

    def has_data(self, endpoint: str) -> bool:
        """Return whether ``endpoint`` has a frame due at the current tick."""
        receiver = self._validate_endpoint(endpoint)
        queue = self._pending[receiver]
        return bool(queue and queue[0][0] <= self._now)

    def has_data_for_a(self) -> bool:
        """Return whether endpoint A has a frame ready."""
        return self.has_data("a")

    def has_data_for_b(self) -> bool:
        """Return whether endpoint B has a frame ready."""
        return self.has_data("b")

    def receive(self, endpoint: str) -> bytes | None:
        """Consume the earliest ready frame for ``endpoint``, if one exists."""
        receiver = self._validate_endpoint(endpoint)
        queue = self._pending[receiver]
        if not queue or queue[0][0] > self._now:
            return None
        if len(self._trace) >= self._max_trace_events:
            raise ValueError("trace event limit exhausted")
        delivery_tick, sequence, copy_index, frame = queue[0]
        frame_hex_bytes = len(frame) * 2
        hex_total = self._trace_frame_hex_bytes + frame_hex_bytes
        if hex_total > self._max_trace_frame_hex_bytes:
            raise ValueError("trace frame byte limit exceeded")
        heapq.heappop(queue)
        self._pending_count -= 1
        self._pending_frame_bytes -= len(frame)
        self._trace_frame_hex_bytes += frame_hex_bytes
        self._trace.append(
            DeliveryTrace(
                "deliver",
                sequence,
                copy_index,
                receiver,
                delivery_tick,
                frame.hex(),
            )
        )
        return frame

    def receive_a(self) -> bytes | None:
        """Receive the next due frame destined for endpoint A."""
        return self.receive("a")

    def receive_b(self) -> bytes | None:
        """Receive the next due frame destined for endpoint B."""
        return self.receive("b")

    @staticmethod
    def _validate_endpoint(endpoint: str) -> str:
        if type(endpoint) is not str or endpoint not in ("a", "b"):
            raise ValueError("endpoint must be 'a' or 'b'")
        return endpoint
