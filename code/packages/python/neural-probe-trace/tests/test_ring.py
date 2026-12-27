"""Contract tests for bounded storage, validation, and canonical decoding."""

from __future__ import annotations

import random
import struct
import tracemalloc
import unittest

from neural_probe_trace import ProbeRing, decode


def make_ring(capacity: int = 2, probes: int = 3) -> ProbeRing:
    width = (probes + 7) // 8
    budget = 2 * (52 + capacity * (8 + width))
    return ProbeRing(budget, probes, b"r" * 16, b"p" * 16)


class RingBehaviorTests(unittest.TestCase):
    def test_empty_and_full_iteration_and_wire_round_trip(self) -> None:
        ring = make_ring()
        self.assertEqual(list(ring.iter_entries()), [])
        ring.append(4, 5)
        ring.append(8, b"\x02")
        self.assertEqual(list(ring.iter_entries()), [(4, b"\x05"), (8, b"\x02")])
        wire = bytearray(ring.retained_bytes)
        self.assertEqual(ring.encode_into(wire), len(wire))
        loaded = decode(wire)
        self.assertEqual(list(loaded.iter_entries()), list(ring.iter_entries()))
        self.assertEqual(loaded.capacity, ring.capacity)

    def test_wraps_multiple_times_and_keeps_chronological_order(self) -> None:
        ring = make_ring()
        for step in range(1, 12):
            ring.append(step, step % 8)
        self.assertEqual(list(ring.iter_entries()), [(10, b"\x02"), (11, b"\x03")])

    def test_reset_reuses_storage_and_clears_step_cursor(self) -> None:
        ring = make_ring()
        before = ring._buffer
        ring.append(99, 5)
        self.assertIsNone(ring.reset(b"x" * 16, b"y" * 16))
        self.assertIs(ring._buffer, before)
        self.assertEqual(list(ring.iter_entries()), [])
        ring.append(1, 2)
        self.assertEqual(list(ring.iter_entries()), [(1, b"\x02")])

    def test_invalid_reset_is_atomic(self) -> None:
        ring = make_ring()
        ring.append(5, 3)
        prior = bytes(ring._buffer)
        with self.assertRaises(ValueError):
            ring.reset(b"short", b"z" * 16)
        self.assertEqual(bytes(ring._buffer), prior)

    def test_budget_formula_and_one_over_capacity(self) -> None:
        ring = make_ring(4, 9)
        self.assertEqual(ring.capacity, 4)
        self.assertLessEqual(
            ring.retained_bytes + ring.export_reservation_bytes, ring.budget_bytes
        )
        too_small = 2 * (52 + 4 * (8 + 2)) - 1
        self.assertEqual(ProbeRing(too_small, 9, b"r" * 16, b"p" * 16).capacity, 3)


class RejectInvalidTests(unittest.TestCase):
    def test_seeded_property_stream_matches_independent_list_model(self) -> None:
        rng = random.Random(84721)
        ring = make_ring(7, 13)
        model: list[tuple[int, bytes]] = []
        for step in range(500):
            bits = rng.randrange(1 << 13)
            packed = bits.to_bytes(2, "little")
            ring.append(step, packed)
            model.append((step, packed))
            model = model[-ring.capacity :]
            self.assertEqual(list(ring.iter_entries()), model)
            wire = bytearray(ring.retained_bytes)
            ring.encode_into(wire)
            self.assertEqual(list(decode(wire).iter_entries()), model)

    def test_decode_type_header_boundaries_and_head_count_controls(self) -> None:
        with self.assertRaises(ValueError):
            decode(object())  # type: ignore[arg-type]
        ring = make_ring()
        wire = bytearray(ring.retained_bytes)
        ring.encode_into(wire)
        for offset, value in [(12, 0), (14, 0), (16, 0xFFFF), (18, 1)]:
            malformed = bytearray(wire)
            struct.pack_into("<H", malformed, offset, value)
            with self.subTest(offset=offset), self.assertRaises(ValueError):
                decode(malformed)
        with self.assertRaises(ValueError):
            ProbeRing(100, 3, b"r" * 16, b"p" * 16)

    def test_decode_rejects_noncontiguous_view(self) -> None:
        ring = make_ring()
        wire = bytearray(ring.retained_bytes * 2)
        with self.assertRaises(ValueError):
            decode(memoryview(wire)[::2])

    def test_strict_constructor_values(self) -> None:
        for args in [
            (True, 2, b"r" * 16, b"p" * 16),
            (128, True, b"r" * 16, b"p" * 16),
            (128, 0, b"r" * 16, b"p" * 16),
            (128, 257, b"r" * 16, b"p" * 16),
            (128, 2, bytearray(b"r" * 16), b"p" * 16),
            (128, 2, b"r", b"p" * 16),
        ]:
            with self.subTest(args=args), self.assertRaises(ValueError):
                ProbeRing(*args)

    def test_append_rejects_bad_step_bitmap_and_reorder_without_mutation(self) -> None:
        ring = make_ring()
        ring.append(4, 3)
        prior = bytes(ring._buffer)
        for step, bitmap in [
            (True, 1),
            (4, 2),
            (-1, 2),
            (1 << 64, 2),
            (5, 8),
            (5, b""),
            (5, b"\x88"),
        ]:
            with self.subTest(step=step, bitmap=bitmap), self.assertRaises(ValueError):
                ring.append(step, bitmap)
            self.assertEqual(bytes(ring._buffer), prior)

    def test_encode_into_requires_exact_writable_contiguous_buffer(self) -> None:
        ring = make_ring()
        for buffer in [
            bytearray(ring.retained_bytes - 1),
            bytearray(ring.retained_bytes + 1),
            bytes(ring.retained_bytes),
        ]:
            with self.subTest(size=len(buffer)), self.assertRaises(ValueError):
                ring.encode_into(buffer)

    def test_decode_rejects_version_padding_length_and_header_controls(self) -> None:
        ring = make_ring()
        ring.append(7, 1)
        wire = bytearray(ring.retained_bytes)
        ring.encode_into(wire)
        mutations = []
        wrong_version = bytearray(wire)
        wrong_version[4] = 2
        mutations.append(wrong_version)
        bad_padding = bytearray(wire)
        bad_padding[52 + 8] = 0x80
        mutations.append(bad_padding)
        wrong_capacity = bytearray(wire)
        struct.pack_into("<H", wrong_capacity, 14, ring.capacity + 1)
        mutations.append(wrong_capacity)
        for malformed in [*mutations, wire[:-1], wire + b"x"]:
            with self.subTest(length=len(malformed)), self.assertRaises(ValueError):
                decode(malformed)

    def test_decode_checks_step_order_and_zero_unused_slots(self) -> None:
        ring = make_ring(3)
        ring.append(2, 1)
        ring.append(4, 2)
        wire = bytearray(ring.retained_bytes)
        ring.encode_into(wire)
        bad_step = bytearray(wire)
        struct.pack_into("<Q", bad_step, 52, 4)
        with self.assertRaises(ValueError):
            decode(bad_step)
        bad_unused = bytearray(wire)
        bad_unused[52 + 9] = 1
        with self.assertRaises(ValueError):
            decode(bad_unused)


class BoundedLongStreamTests(unittest.TestCase):
    def test_growth_streams_keep_one_fixed_ring_buffer(self) -> None:
        for steps in (1_000, 100_000, 1_000_000):
            ring = make_ring(32, 16)
            owned_id = id(ring._buffer)
            size = len(ring._buffer)
            for step in range(steps):
                ring.append(step, step & 0xFFFF)
            self.assertEqual(id(ring._buffer), owned_id)
            self.assertEqual(len(ring._buffer), size)
            self.assertLessEqual(
                ring.retained_bytes + ring.export_reservation_bytes, ring.budget_bytes
            )
            self.assertEqual(ring._count, ring.capacity)

    def test_peak_python_overhead_measured_separately_from_wire_payload(self) -> None:
        tracemalloc.start()
        ring = make_ring(64, 24)
        for step in range(10_000):
            ring.append(step, step & ((1 << 24) - 1))
        peak = tracemalloc.get_traced_memory()[1]
        tracemalloc.stop()
        self.assertGreater(peak, ring.retained_bytes)
        self.assertLess(peak, 256 * 1024)


if __name__ == "__main__":
    unittest.main()
