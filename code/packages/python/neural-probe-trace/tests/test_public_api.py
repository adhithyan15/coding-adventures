"""Public contract checks, including an independent behavioral oracle."""

import struct
import unittest

import neural_probe_trace


def reference_capacity(budget: int, probes: int) -> int:
    """Compute capacity from the published wire equation, not package code."""
    slot_bytes = 8 + (probes + 7) // 8
    return max(
        capacity
        for capacity in range(1, 65536)
        if 2 * (52 + capacity * slot_bytes) <= budget
    )


def reference_window(capacity: int, outcomes: list[tuple[int, int]]) -> list[tuple[int, int]]:
    """A deliberately simple list model, independent of the packed ring."""
    window: list[tuple[int, bool]] = []
    for step, success in outcomes:
        window.append((step, success))
        if len(window) > capacity:
            window.pop(0)
    return window


def reference_encode(
    budget: int,
    probes: int,
    run_id: bytes,
    probe_set_id: bytes,
    entries: list[tuple[int, int]],
) -> bytes:
    """Encode the v1 wire image directly as the test's independent oracle."""
    capacity = reference_capacity(budget, probes)
    count = len(entries)
    head = count % capacity
    header = struct.pack(
        "<4sBBHIHHHH16s16s",
        b"NPRG", 1, 0, 0, budget, probes, capacity, head, count,
        run_id, probe_set_id,
    )
    slots = bytearray()
    for index in range(capacity):
        if index < count:
            step, bits = entries[index]
            slots.extend(struct.pack("<Q", step))
            slots.extend(bits.to_bytes((probes + 7) // 8, "little"))
        else:
            slots.extend(bytes(8 + (probes + 7) // 8))
    return header + slots


def reference_decode(wire: bytes) -> tuple[int, int, bytes, bytes, list[tuple[int, int]]]:
    """Decode only the reference encoder's canonical nonwrapped test fixture."""
    header_size = struct.calcsize("<4sBBHIHHHH16s16s")
    magic, version, flags, reserved, budget, probes, capacity, head, count, run_id, probe_id = (
        struct.unpack("<4sBBHIHHHH16s16s", wire[:header_size])
    )
    if magic != b"NPRG" or version != 1 or flags or reserved:
        raise ValueError("invalid reference header")
    if capacity != reference_capacity(budget, probes) or head != count % capacity:
        raise ValueError("invalid reference capacity or head")
    slot_width = 8 + (probes + 7) // 8
    if len(wire) != header_size + capacity * slot_width:
        raise ValueError("invalid reference wire length")
    entries = []
    for index in range(capacity):
        offset = header_size + index * slot_width
        step = struct.unpack("<Q", wire[offset : offset + 8])[0]
        bits = int.from_bytes(wire[offset + 8 : offset + slot_width], "little")
        if index < count:
            entries.append((step, bits))
        elif step or bits:
            raise ValueError("nonzero unused reference slot")
    return budget, probes, run_id, probe_id, entries


class ReferenceOracleTests(unittest.TestCase):
    def test_reference_window_keeps_newest_entries_in_order(self) -> None:
        self.assertEqual(
            reference_window(3, [(1, 0b101), (2, 0), (3, 0b111), (4, 1)]),
            [(2, 0), (3, 0b111), (4, 1)],
        )

    def test_reference_wire_round_trip_and_budget_formula(self) -> None:
        run_id, probe_id = b"r" * 16, b"p" * 16
        budget, probes = 256, 3
        entries = [(1, 0b101), (4, 0b011)]
        wire = reference_encode(budget, probes, run_id, probe_id, entries)
        self.assertEqual(len(wire), 52 + reference_capacity(budget, probes) * 9)
        self.assertEqual(
            reference_decode(wire), (budget, probes, run_id, probe_id, entries)
        )


class PublicApiTests(unittest.TestCase):
    def test_public_ring_and_decoder_are_exported(self) -> None:
        self.assertTrue(
            hasattr(neural_probe_trace, "ProbeRing"),
            "the public ProbeRing API must be exported",
        )
        self.assertTrue(
            callable(getattr(neural_probe_trace, "decode", None)),
            "the public decode function must be exported",
        )

    def test_ring_appends_and_overwrites_oldest_entry(self) -> None:
        ring_type = getattr(neural_probe_trace, "ProbeRing", None)
        self.assertIsNotNone(ring_type, "the public ProbeRing API must be exported")
        ring = ring_type(256, 3, b"r" * 16, b"p" * 16)
        outcomes = [(1, b"\x05"), (2, b"\x02"), (3, b"\x07"), (4, b"\x01")]
        expected = reference_window(8, [(step, int.from_bytes(bits, "little")) for step, bits in outcomes])
        for step, bits in outcomes:
            ring.append(step, bits)
        self.assertEqual(list(ring.iter_entries()), [(step, bits.to_bytes(1, "little")) for step, bits in expected])


if __name__ == "__main__":
    unittest.main()
