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


def reference_window(
    capacity: int, outcomes: list[tuple[int, int]]
) -> list[tuple[int, int]]:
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
    total_appends = len(entries)
    entries = entries[-capacity:]
    count = len(entries)
    head = total_appends % capacity
    header = struct.pack(
        "<4sBBHIHHHH16s16s",
        b"NPRG",
        1,
        0,
        0,
        budget,
        probes,
        capacity,
        head,
        count,
        run_id,
        probe_set_id,
    )
    slots = bytearray()
    physical: list[tuple[int, int] | None] = [None] * capacity
    oldest = (head - count) % capacity
    for offset, entry in enumerate(entries):
        physical[(oldest + offset) % capacity] = entry
    for entry in physical:
        if entry is not None:
            step, bits = entry
            slots.extend(struct.pack("<Q", step))
            slots.extend(bits.to_bytes((probes + 7) // 8, "little"))
        else:
            slots.extend(bytes(8 + (probes + 7) // 8))
    return header + slots


def reference_decode(
    wire: bytes,
) -> tuple[int, int, bytes, bytes, list[tuple[int, int]]]:
    """Decode the oracle fixture using the wire's physical head mapping."""
    header_size = struct.calcsize("<4sBBHIHHHH16s16s")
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
        run_id,
        probe_id,
    ) = struct.unpack("<4sBBHIHHHH16s16s", wire[:header_size])
    if magic != b"NPRG" or version != 1 or flags or reserved:
        raise ValueError("invalid reference header")
    if capacity != reference_capacity(budget, probes) or (
        count < capacity and head != count
    ):
        raise ValueError("invalid reference capacity or head")
    slot_width = 8 + (probes + 7) // 8
    if len(wire) != header_size + capacity * slot_width:
        raise ValueError("invalid reference wire length")
    physical: list[tuple[int, int] | None] = []
    for index in range(capacity):
        offset = header_size + index * slot_width
        step = struct.unpack("<Q", wire[offset : offset + 8])[0]
        bits = int.from_bytes(wire[offset + 8 : offset + slot_width], "little")
        if index < capacity:
            physical.append((step, bits) if step or bits else None)
    oldest = (head - count) % capacity
    entries = []
    for offset in range(count):
        entry = physical[(oldest + offset) % capacity]
        if entry is None:
            raise ValueError("zero occupied reference slot")
        entries.append(entry)
    occupied = {(oldest + offset) % capacity for offset in range(count)}
    if any(
        entry is not None
        for index, entry in enumerate(physical)
        if index not in occupied
    ):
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
        budget, probes = 140, 3
        entries = [(1, 0b001), (2, 0b010), (3, 0b101)]
        wire = reference_encode(budget, probes, run_id, probe_id, entries)
        self.assertEqual(len(wire), 52 + reference_capacity(budget, probes) * 9)
        self.assertEqual(
            wire.hex(),
            "4e505247010000008c0000000300020001000200"
            "72727272727272727272727272727272"
            "70707070707070707070707070707070"
            "030000000000000005020000000000000002",
        )
        self.assertEqual(
            reference_decode(wire), (budget, probes, run_id, probe_id, entries[-2:])
        )

    def test_reference_oracle_rejects_bad_header_and_wire_length(self) -> None:
        wire = reference_encode(140, 3, b"r" * 16, b"p" * 16, [(1, 1)])
        bad_flags = bytearray(wire)
        bad_flags[5] = 1
        with self.assertRaises(ValueError):
            reference_decode(bytes(bad_flags))
        with self.assertRaises(ValueError):
            reference_decode(wire[:-1])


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
        ring = ring_type(140, 3, b"r" * 16, b"p" * 16)
        outcomes = [
            (1, b"\x01"),
            (2, b"\x02"),
            (3, b"\x05"),
            (4, b"\x07"),
            (5, b"\x04"),
        ]
        capacity = reference_capacity(140, 3)
        expected = reference_window(
            capacity,
            [(step, int.from_bytes(bits, "little")) for step, bits in outcomes],
        )
        for step, bits in outcomes:
            ring.append(step, bits)
        self.assertEqual(
            list(ring.iter_entries()),
            [(step, bits.to_bytes(1, "little")) for step, bits in expected],
        )

    def test_iteration_rejects_overwrite_after_first_advance(self) -> None:
        ring = neural_probe_trace.ProbeRing(158, 3, b"r" * 16, b"p" * 16)
        for step in (1, 2, 3):
            ring.append(step, step)
        pending = ring.iter_entries()
        self.assertEqual(next(pending), (1, b"\x01"))

        ring.append(4, 4)
        ring.append(5, 5)
        # The next physical slot was overwritten with step 5.
        with self.assertRaisesRegex(
            RuntimeError, "probe ring changed during iteration"
        ):
            next(pending)
        self.assertEqual(
            list(ring.iter_entries()), [(3, b"\x03"), (4, b"\x04"), (5, b"\x05")]
        )

    def test_iteration_rejects_same_identity_reset_with_restored_last_step(
        self,
    ) -> None:
        run_id, probe_id = b"r" * 16, b"p" * 16
        ring = neural_probe_trace.ProbeRing(140, 3, run_id, probe_id)
        ring.append(1, 1)
        ring.append(2, 2)
        pending = ring.iter_entries()
        self.assertEqual(next(pending), (1, b"\x01"))

        ring.reset(run_id, probe_id)
        ring.append(1, 4)
        ring.append(2, 5)
        # Restoring the same cursors and last step does not revive the iterator.
        with self.assertRaisesRegex(
            RuntimeError, "probe ring changed during iteration"
        ):
            next(pending)
        self.assertEqual(list(ring.iter_entries()), [(1, b"\x04"), (2, b"\x05")])

    def test_unstarted_iteration_captures_current_window(self) -> None:
        run_id, probe_id = b"r" * 16, b"p" * 16
        ring = neural_probe_trace.ProbeRing(140, 3, run_id, probe_id)
        ring.append(1, 1)
        pending = ring.iter_entries()
        ring.reset(run_id, probe_id)
        ring.append(7, 5)
        self.assertEqual(next(pending), (7, b"\x05"))
        ring.append(8, 6)
        with self.assertRaises(StopIteration):
            next(pending)

    def test_iteration_survives_rejected_mutations(self) -> None:
        run_id, probe_id = b"r" * 16, b"p" * 16
        ring = neural_probe_trace.ProbeRing(140, 3, run_id, probe_id)
        ring.append(1, 1)
        ring.append(2, 2)
        pending = ring.iter_entries()
        self.assertEqual(next(pending), (1, b"\x01"))
        with self.assertRaises(ValueError):
            ring.append(2, 3)
        with self.assertRaises(ValueError):
            ring.append(3, 8)
        with self.assertRaises(ValueError):
            ring.reset(run_id, b"short")
        self.assertEqual(list(pending), [(2, b"\x02")])

    def test_encode_into_releases_caller_buffer_after_caught_size_error(self) -> None:
        run_id, probe_id = b"r" * 16, b"p" * 16
        ring = neural_probe_trace.ProbeRing(140, 3, run_id, probe_id)
        expected = reference_encode(140, 3, run_id, probe_id, [])
        caller_buffer = bytearray(len(expected) + 1)

        held_error = None
        try:
            ring.encode_into(caller_buffer)
        except ValueError as error:
            held_error = error
        else:
            self.fail("wrong-sized caller buffer must be refused")

        # Keep the exception and its traceback alive while resizing.
        self.assertIn("buffer must be writable", str(held_error))
        del caller_buffer[-1:]
        self.assertEqual(ring.encode_into(caller_buffer), len(expected))
        self.assertEqual(bytes(caller_buffer), expected)


    def test_decode_releases_caller_buffer_after_caught_validation_errors(self) -> None:
        wire = reference_encode(122, 1, b"r" * 16, b"p" * 16, [])
        cases = (
            (wire[:51], "wire image is truncated or noncontiguous"),
            # The final byte belongs to the only unoccupied slot.
            (wire[:-1] + b"\x01", "unoccupied slot is not zero padded"),
        )
        for invalid_wire, message in cases:
            with self.subTest(message=message):
                caller_buffer = bytearray(invalid_wire)
                try:
                    neural_probe_trace.decode(caller_buffer)
                except ValueError as error:
                    retained_error = error
                else:
                    self.fail("invalid wire image must be refused")

                # Keep the exception and its traceback alive while resizing.
                self.assertEqual(str(retained_error), message)
                self.assertIsNotNone(retained_error.__traceback__)
                caller_buffer.append(0)


class DecodeBudgetCeilingTests(unittest.TestCase):
    def test_reader_ceiling_checks_declared_budget_independent_of_wire_size(
        self,
    ) -> None:
        run_id, probe_id = b"r" * 16, b"p" * 16
        equal_wire = reference_encode(122, 1, run_id, probe_id, [])
        over_wire = reference_encode(123, 1, run_id, probe_id, [])
        self.assertEqual(len(equal_wire), 61)
        self.assertEqual(len(over_wire), len(equal_wire))

        exact = neural_probe_trace.decode(equal_wire, max_budget_bytes=122)
        self.assertEqual(exact.budget_bytes, 122)
        with self.assertRaises(ValueError):
            neural_probe_trace.decode(over_wire, max_budget_bytes=122)

        # Omitting the independent reader ceiling keeps legacy decode behavior.
        self.assertEqual(neural_probe_trace.decode(over_wire).budget_bytes, 123)

    def test_reader_ceiling_requires_a_strict_u32_integer(self) -> None:
        wire = reference_encode(122, 1, b"r" * 16, b"p" * 16, [])
        for ceiling in (True, False, -1, 1 << 32, 122.0, "122"):
            with self.subTest(ceiling=ceiling), self.assertRaises(ValueError):
                neural_probe_trace.decode(wire, max_budget_bytes=ceiling)


if __name__ == "__main__":
    unittest.main()
