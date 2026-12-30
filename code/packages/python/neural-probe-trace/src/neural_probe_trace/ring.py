"""A compact, fixed-storage ring for probe outcomes.

The byte budget covers one canonical retained wire image and one equally sized
export/decode reservation. Python object overhead is runtime dependent and is
measured separately; this module never retains an append history.
"""

from __future__ import annotations

import struct
from collections.abc import Iterator

_HEADER = struct.Struct("<4sBBHIHHHH16s16s")
# Head and count follow the v1 header fields through capacity.
_CURSORS = struct.Struct("<HH")
_RESET_HEADER = struct.Struct("<HH16s16s")
_CURSORS_OFFSET = 16
_MAGIC = b"NPRG"
_VERSION = 1
_MAX_CAPACITY = 65535
_MAX_PROBES = 256
_MAX_U32 = (1 << 32) - 1
_MAX_U64 = (1 << 64) - 1
_RESET_ZEROS = bytes(1024)


def _strict_int(value: object, name: str, low: int, high: int) -> int:
    if type(value) is not int or not low <= value <= high:
        raise ValueError(f"{name} must be an integer in {low}..{high}")
    return value


def _identity(value: object, name: str) -> bytes:
    if type(value) is not bytes or len(value) != 16:
        raise ValueError(f"{name} must be exactly 16 bytes")
    return value


def _capacity(budget: int, probes: int) -> int:
    slot_width = 8 + (probes + 7) // 8
    return min(_MAX_CAPACITY, (budget // 2 - _HEADER.size) // slot_width)


class ProbeRing:
    """Ring of fixed-width step IDs and one packed full-probe bitmap per step."""

    def __init__(
        self, budget_bytes: int, probe_count: int, run_id: bytes, probe_set_id: bytes
    ) -> None:
        budget = _strict_int(budget_bytes, "budget_bytes", 0, _MAX_U32)
        probes = _strict_int(probe_count, "probe_count", 1, _MAX_PROBES)
        run = _identity(run_id, "run_id")
        probe_set = _identity(probe_set_id, "probe_set_id")
        capacity = _capacity(budget, probes)
        if capacity < 1:
            raise ValueError(
                "budget_bytes cannot hold one entry and export reservation"
            )
        wire_size = _HEADER.size + capacity * (8 + (probes + 7) // 8)
        self._initialize_storage(budget, probes, capacity, bytearray(wire_size))
        self._write_header(run, probe_set)

    def _initialize_storage(
        self,
        budget: int,
        probes: int,
        capacity: int,
        storage: bytearray,
        *,
        head: int = 0,
        count: int = 0,
        last_step: int | None = None,
    ) -> None:
        self._budget = budget
        self._probes = probes
        self._capacity = capacity
        self._bitmap_width = (probes + 7) // 8
        self._slot_width = 8 + self._bitmap_width
        self._wire_size = len(storage)
        self._buffer = storage
        self._head = head
        self._count = count
        self._last_step = last_step
        self._reset_marker = object()

    @property
    def capacity(self) -> int:
        return self._capacity

    @property
    def retained_bytes(self) -> int:
        return self._wire_size

    @property
    def export_reservation_bytes(self) -> int:
        return self._wire_size

    @property
    def budget_bytes(self) -> int:
        return self._budget

    def _write_header(self, run: bytes, probe_set: bytes) -> None:
        _HEADER.pack_into(
            self._buffer,
            0,
            _MAGIC,
            _VERSION,
            0,
            0,
            self._budget,
            self._probes,
            self._capacity,
            self._head,
            self._count,
            run,
            probe_set,
        )

    def _slot_offset(self, index: int) -> int:
        return _HEADER.size + index * self._slot_width

    def append(self, step_id: int, success_bitmap: bytes | int) -> None:
        step = _strict_int(step_id, "step_id", 0, _MAX_U64)
        if self._last_step is not None and step <= self._last_step:
            raise ValueError("step_id must strictly increase within a run")
        if type(success_bitmap) is int:
            if success_bitmap < 0 or success_bitmap.bit_length() > self._probes:
                raise ValueError("success bitmap has bits outside probe_count")
            bitmap = success_bitmap.to_bytes(self._bitmap_width, "little")
        elif (
            type(success_bitmap) is bytes and len(success_bitmap) == self._bitmap_width
        ):
            bitmap = success_bitmap
            if self._probes % 8 and bitmap[-1] >> (self._probes % 8):
                raise ValueError("success bitmap has nonzero unused bits")
        else:
            raise ValueError(
                "success_bitmap must be an in-range integer or exact-width bytes"
            )
        offset = self._slot_offset(self._head)
        struct.pack_into("<Q", self._buffer, offset, step)
        self._buffer[offset + 8 : offset + self._slot_width] = bitmap
        self._head += 1
        if self._head == self._capacity:
            self._head = 0
        if self._count < self._capacity:
            self._count += 1
        self._last_step = step
        _CURSORS.pack_into(self._buffer, _CURSORS_OFFSET, self._head, self._count)

    def reset(self, run_id: bytes, probe_set_id: bytes) -> None:
        run = _identity(run_id, "run_id")
        probe_set = _identity(probe_set_id, "probe_set_id")
        reset_marker = object()
        if self._count:
            # A partial ring's unused suffix is already zero. With every
            # slot occupied, the prefix spans the entire slot region.
            occupied_end = _HEADER.size + self._count * self._slot_width
            with memoryview(self._buffer) as target:
                chunk_size = len(_RESET_ZEROS)
                for start in range(_HEADER.size, occupied_end, chunk_size):
                    stop = min(start + chunk_size, occupied_end)
                    target[start:stop] = _RESET_ZEROS[: stop - start]
        self._head = 0
        self._count = 0
        self._last_step = None
        _RESET_HEADER.pack_into(
            self._buffer, _CURSORS_OFFSET, 0, 0, run, probe_set
        )
        self._reset_marker = reset_marker

    def iter_entries(self) -> Iterator[tuple[int, bytes]]:
        """Yield the current window, refusing mutations between advances."""
        count = self._count
        position = self._slot_offset((self._head - count) % self._capacity)
        slot_width = self._slot_width
        last_step = self._last_step
        reset_marker = self._reset_marker
        for _ in range(count):
            # Appends advance the last step. Reset can restore the same step
            # later, so each reset also changes the identity marker.
            if reset_marker is not self._reset_marker or last_step != self._last_step:
                raise RuntimeError("probe ring changed during iteration")
            step = struct.unpack_from("<Q", self._buffer, position)[0]
            bitmap = bytes(self._buffer[position + 8 : position + slot_width])
            yield step, bitmap
            position += slot_width
            if position == self._wire_size:
                position = _HEADER.size

    def encode_into(self, buffer: object) -> int:
        with memoryview(buffer) as view:
            if (
                view.readonly
                or not view.c_contiguous
                or view.nbytes != self._wire_size
            ):
                raise ValueError(
                    f"buffer must be writable, contiguous, and exactly "
                    f"{self._wire_size} bytes"
                )
            with view.cast("B") as target:
                target[:] = self._buffer
        return self._wire_size


def _validate_occupied_spans(
    image: bytes | bytearray,
    start: int,
    count: int,
    capacity: int,
    width: int,
    final_byte_bits: int,
) -> int | None:
    # A fixed-width record can skip every bitmap byte except the last one.
    # Keep the previous step across the physical wrap.
    reader = struct.Struct(f"<Q{width - 9}xB")
    first_count = min(count, capacity - start)
    previous: int | None = None
    with memoryview(image) as source:
        for index, length in ((start, first_count), (0, count - first_count)):
            if not length:
                continue
            position = _HEADER.size + index * width
            end = position + length * width
            for step, last_bitmap_byte in reader.iter_unpack(source[position:end]):
                if previous is not None and step <= previous:
                    raise ValueError("occupied step IDs are not strictly increasing")
                if final_byte_bits and last_bitmap_byte >> final_byte_bits:
                    raise ValueError("occupied bitmap has nonzero unused bits")
                previous = step
    return previous


def _validate_slots(
    image: bytes | bytearray,
    head: int,
    count: int,
    capacity: int,
    width: int,
    probes: int,
) -> int | None:
    """Check canonical slots in chronological order and return the last step."""
    start = (head - count) % capacity
    final_byte_bits = probes % 8
    previous: int | None = None
    if count >= 32:
        previous = _validate_occupied_spans(
            image, start, count, capacity, width, final_byte_bits
        )
    elif count:
        position = _HEADER.size + start * width
        wire_end = len(image)
        for _ in range(count):
            step = struct.unpack_from("<Q", image, position)[0]
            if previous is not None and step <= previous:
                raise ValueError("occupied step IDs are not strictly increasing")
            if final_byte_bits and image[position + width - 1] >> final_byte_bits:
                raise ValueError("occupied bitmap has nonzero unused bits")
            previous = step
            position += width
            if position == wire_end:
                position = _HEADER.size
    if count < capacity:
        # The header check enforces head == count for a partial ring. Every
        # unused step and bitmap therefore belongs to the same zero suffix.
        padding_start = _HEADER.size + count * width
        if image.count(b"\x00", padding_start) != len(image) - padding_start:
            raise ValueError("unoccupied slot is not zero padded")
    return previous


def decode(
    data: bytes | bytearray | memoryview, *, max_budget_bytes: int | None = None
) -> ProbeRing:
    """Validate and load one exact canonical v1 wire image.

    ``max_budget_bytes`` optionally limits the declared logical ring budget
    accepted from the image. It is independent of the serialized wire length.
    """
    max_budget = (
        None
        if max_budget_bytes is None
        else _strict_int(max_budget_bytes, "max_budget_bytes", 0, _MAX_U32)
    )
    try:
        view = memoryview(data)
    except TypeError as error:
        raise ValueError("data must be a bytes-like object") from error
    last_step: int | None = None
    with view:
        if not view.c_contiguous or view.nbytes < _HEADER.size:
            raise ValueError("wire image is truncated or noncontiguous")
        with view.cast("B") as raw:
            fields = _HEADER.unpack_from(raw)
            (
                magic,
                version,
                flags,
                reserved,
                budget,
                probes,
                capacity,
                head,
                count,
                _run,
                _probe_set,
            ) = fields
            if magic != _MAGIC or version != _VERSION or flags != 0 or reserved != 0:
                raise ValueError("invalid magic, version, or reserved header field")
            if max_budget is not None and budget > max_budget:
                raise ValueError("declared budget_bytes exceeds max_budget_bytes")
            if not 1 <= probes <= _MAX_PROBES or not 1 <= capacity <= _MAX_CAPACITY:
                raise ValueError("probe_count or capacity is out of range")
            expected_capacity = _capacity(budget, probes)
            if capacity != expected_capacity:
                raise ValueError("capacity does not match byte budget")
            width = 8 + (probes + 7) // 8
            wire_size = _HEADER.size + capacity * width
            if raw.nbytes != wire_size:
                raise ValueError("wire image length does not match its header")
            if (
                head >= capacity
                or count > capacity
                or (count < capacity and head != count)
            ):
                raise ValueError("head or count is invalid")
            # Only exact bytes guarantee the prevalidated slots cannot change
            # before the copy. Even a read-only view can wrap mutable storage.
            if type(data) is bytes:
                last_step = _validate_slots(data, head, count, capacity, width, probes)
            # Copy the contiguous wire image directly into its owned storage.
            storage = bytearray(raw)
    if type(data) is not bytes:
        last_step = _validate_slots(storage, head, count, capacity, width, probes)

    # The validated image already holds the header and both identities.
    ring = ProbeRing.__new__(ProbeRing)
    ring._initialize_storage(
        budget, probes, capacity, storage, head=head, count=count, last_step=last_step
    )
    return ring
