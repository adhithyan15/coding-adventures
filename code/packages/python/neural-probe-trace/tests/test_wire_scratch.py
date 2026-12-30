"""Measure operation scratch separately from the two reserved wire buffers."""

import cProfile
import dis
import gc
import sys
import tracemalloc
import unittest
from types import FrameType

from test_public_api import reference_encode

from neural_probe_trace import ProbeRing, decode

RUN = b"r" * 16
PROBES = b"p" * 16
RESTART = b"n" * 16
RESTART_PROBES = b"q" * 16
SCRATCH_SLACK = 16 * 1024


def budget(capacity: int, probes: int) -> int:
    return 2 * (52 + capacity * (8 + (probes + 7) // 8))


@unittest.skipUnless(
    sys.implementation.name == "cpython", "CPython scratch and call diagnostics"
)
class WireScratchTests(unittest.TestCase):
    def test_append_advances_bounded_head_and_saturates_count(self) -> None:
        minimum_calls: list[int] = []
        previous_profile = sys.getprofile()
        append_code = ProbeRing.append.__code__

        def profile(frame: FrameType, event: str, argument: object) -> None:
            if event == "c_call" and frame.f_code is append_code and argument is min:
                minimum_calls.append(frame.f_lineno)

        cases = [
            (3, [(4, 1)], [(4, 1)]),
            (3, [(4, 1), (5, 2)], [(4, 1), (5, 2)]),
            (3, [(4, 1), (5, 2), (6, 3)], [(4, 1), (5, 2), (6, 3)]),
            (3, [(4, 1), (5, 2), (6, 3), (7, 4)], [(5, 2), (6, 3), (7, 4)]),
            (1, [(4, 1)], [(4, 1)]),
        ]
        try:
            sys.setprofile(profile)
            for capacity, appends, expected_entries in cases:
                ring = ProbeRing(budget(capacity, 8), 8, RUN, PROBES)
                for step, bitmap in appends:
                    ring.append(step, bitmap)
                expected = reference_encode(
                    budget(capacity, 8), 8, RUN, PROBES, appends
                )
                actual = bytearray(len(expected))
                self.assertEqual(ring.encode_into(actual), len(expected))
                self.assertEqual(actual, expected)
                self.assertEqual(
                    list(ring.iter_entries()),
                    [(step, bytes([bitmap])) for step, bitmap in expected_entries],
                )
                if capacity == 1:
                    self.assertIsNone(ring.reset(RESTART, RESTART_PROBES))
                    ring.append(0, 0)
                    reset_expected = reference_encode(
                        budget(capacity, 8), 8, RESTART, RESTART_PROBES, [(0, 0)]
                    )
                    ring.encode_into(actual)
                    self.assertEqual(actual, reset_expected)
        finally:
            sys.setprofile(previous_profile)

        self.assertEqual(minimum_calls, [])

    def test_integer_append_does_not_build_a_shifted_bitmap_bound(self) -> None:
        append_code = ProbeRing.append.__code__
        shifts = {
            instruction.offset
            for instruction in dis.get_instructions(append_code)
            if instruction.opname == "BINARY_OP" and instruction.argrepr == "<<"
        }
        limit = budget(2, 256)
        ring = ProbeRing(limit, 256, RUN, PROBES)
        bitmap = (1 << 256) - 1
        expected = reference_encode(limit, 256, RUN, PROBES, [(3, bitmap)])
        append_opcodes = []
        current_frame = sys._getframe()
        previous_opcodes = current_frame.f_trace_opcodes
        previous_trace = sys.gettrace()

        def trace_append(frame: FrameType, event: str, argument: object):
            if frame.f_code is not append_code:
                return None
            if event == "call":
                frame.f_trace_lines = False
                frame.f_trace_opcodes = True
            elif event == "opcode":
                append_opcodes.append(frame.f_lasti)
            return trace_append

        # CPython 3.12 needs a frame with opcode tracing enabled first.
        current_frame.f_trace_opcodes = True
        try:
            sys.settrace(trace_append)
            ring.append(3, bitmap)
        finally:
            sys.settrace(previous_trace)
            current_frame.f_trace_opcodes = previous_opcodes

        exported = bytearray(len(expected))
        self.assertEqual(ring.encode_into(exported), len(expected))
        self.assertEqual(exported, expected)
        self.assertTrue(append_opcodes)
        self.assertTrue(shifts.isdisjoint(append_opcodes))

    def test_integer_bitmap_bounds_leave_ring_unchanged_on_refusal(self) -> None:
        class IntSubclass(int):
            pass

        for probes in (1, 9, 256):
            with self.subTest(probes=probes):
                limit = budget(2, probes)
                maximum = (1 << probes) - 1
                ring = ProbeRing(limit, probes, RUN, PROBES)
                ring.append(3, maximum)
                expected = reference_encode(limit, probes, RUN, PROBES, [(3, maximum)])
                exported = bytearray(len(expected))
                for invalid, message in (
                    (-1, "bits outside probe_count"),
                    (maximum + 1, "bits outside probe_count"),
                    (True, "in-range integer or exact-width bytes"),
                    (IntSubclass(maximum), "in-range integer or exact-width bytes"),
                ):
                    with self.assertRaisesRegex(ValueError, message):
                        ring.append(7, invalid)
                    ring.encode_into(exported)
                    self.assertEqual(exported, expected)
                ring.append(7, 0)
                ring.encode_into(exported)
                self.assertEqual(
                    exported,
                    reference_encode(
                        limit, probes, RUN, PROBES, [(3, maximum), (7, 0)]
                    ),
                )

    def test_iteration_uses_one_initial_slot_offset(self) -> None:
        slot_offset = ProbeRing._slot_offset.__code__
        for probes, capacity, count in (
            (256, 8, 0),
            (1, 1, 4),
            (9, 8, 5),
            (9, 8, 8),
            (9, 8, 11),
            (255, 17, 57),
        ):
            with self.subTest(probes=probes, capacity=capacity, count=count):
                limit = budget(capacity, probes)
                ring = ProbeRing(limit, probes, RUN, PROBES)
                entries = [(3 * i, i % (1 << probes)) for i in range(count)]
                for step, bitmap in entries:
                    ring.append(step, bitmap)
                calls = 0

                def profile(frame: FrameType, event: str, _arg: object) -> None:
                    nonlocal calls
                    if event == "call" and frame.f_code is slot_offset:
                        calls += 1

                previous_profile = sys.getprofile()
                sys.setprofile(profile)
                try:
                    actual = list(ring.iter_entries())
                finally:
                    sys.setprofile(previous_profile)

                self.assertEqual(
                    actual,
                    [
                        (step, bitmap.to_bytes((probes + 7) // 8, "little"))
                        for step, bitmap in entries[-capacity:]
                    ],
                )
                wire = bytearray(ring.retained_bytes)
                ring.encode_into(wire)
                self.assertEqual(
                    wire, reference_encode(limit, probes, RUN, PROBES, entries)
                )
                self.assertLessEqual(calls, 1)

    def test_decode_scans_empty_wide_slots_without_python_iteration(self) -> None:
        wire = reference_encode(budget(9, 256), 256, RUN, PROBES, [])
        for source in (wire, bytearray(wire)):
            with self.subTest(source=type(source).__name__):
                bitmap_iterations = 0

                def profile(frame: FrameType, event: str, argument: object) -> None:
                    nonlocal bitmap_iterations
                    if (
                        event == "c_call"
                        and argument is any
                        and frame.f_globals.get("__name__") == "neural_probe_trace.ring"
                    ):
                        bitmap_iterations += 1

                previous_profile = sys.getprofile()
                sys.setprofile(profile)
                try:
                    ring = decode(source)
                finally:
                    sys.setprofile(previous_profile)

                exported = bytearray(len(wire))
                self.assertEqual(ring.encode_into(exported), len(wire))
                self.assertEqual(exported, wire)
                self.assertEqual(list(ring.iter_entries()), [])
                self.assertEqual(bitmap_iterations, 0)

    def test_decode_does_not_unpack_unused_slots(self) -> None:
        # Profile only decode, so the independent encoder's work is excluded.
        for entries in ([], [(0, 1), (9, 2), (12, 4)]):
            wire = reference_encode(budget(4096, 256), 256, RUN, PROBES, entries)
            for source in (wire, bytearray(wire)):
                with self.subTest(count=len(entries), source=type(source).__name__):
                    profile = cProfile.Profile()
                    ring = profile.runcall(decode, source)
                    step_reads = sum(
                        entry.callcount
                        for entry in profile.getstats()
                        if entry.code == "<built-in method _struct.unpack_from>"
                    )
                    exported = bytearray(len(wire))
                    self.assertEqual(ring.encode_into(exported), len(wire))
                    self.assertEqual(exported, wire)
                    self.assertEqual(
                        list(ring.iter_entries()),
                        [
                            (step, bitmap.to_bytes(32, "little"))
                            for step, bitmap in entries
                        ],
                    )
                    self.assertLessEqual(step_reads, len(entries))

    def test_large_decode_uses_one_batch_reader_per_occupied_span(self) -> None:
        capacity = 40
        for probes in (1, 8, 9, 255, 256):
            for count, expected_spans in ((32, 1), (40, 1), (47, 2)):
                entries = [
                    (step * 3 + 1, (1 << probes) - 1 if step % 2 else 0)
                    for step in range(count)
                ]
                wire = reference_encode(
                    budget(capacity, probes), probes, RUN, PROBES, entries
                )
                for source_type in (bytes, bytearray):
                    with self.subTest(
                        probes=probes, count=count, source=source_type.__name__
                    ):
                        profile = cProfile.Profile()
                        ring = profile.runcall(decode, source_type(wire))
                        calls = {
                            entry.code: entry.callcount for entry in profile.getstats()
                        }
                        exported = bytearray(len(wire))
                        self.assertEqual(ring.encode_into(exported), len(wire))
                        self.assertEqual(exported, wire)
                        self.assertEqual(
                            list(ring.iter_entries()),
                            [
                                (step, bitmap.to_bytes((probes + 7) // 8, "little"))
                                for step, bitmap in entries[-capacity:]
                            ],
                        )
                        self.assertEqual(
                            calls.get("<built-in method _struct.unpack_from>", 0), 0
                        )
                        self.assertEqual(
                            calls.get(
                                "<method 'iter_unpack' of '_struct.Struct' objects>", 0
                            ),
                            expected_spans,
                        )

    def test_decode_copies_wire_without_writing_an_empty_header(self) -> None:
        wire = reference_encode(budget(2, 9), 9, RUN, PROBES, [(3, 1), (7, 2), (9, 4)])
        for source in (wire, bytearray(wire)):
            with self.subTest(source=type(source).__name__):
                header_writes = 0

                def profile(frame: FrameType, event: str, argument: object) -> None:
                    nonlocal header_writes
                    if (
                        event == "call"
                        and frame.f_code is ProbeRing._write_header.__code__
                    ):
                        header_writes += 1

                previous_profile = sys.getprofile()
                sys.setprofile(profile)
                try:
                    ring = decode(source)
                finally:
                    sys.setprofile(previous_profile)

                if isinstance(source, bytearray):
                    source[0] = 0
                exported = bytearray(len(wire))
                self.assertEqual(ring.encode_into(exported), len(wire))
                self.assertEqual(exported, wire)
                self.assertEqual(
                    list(ring.iter_entries()), [(7, b"\x02\x00"), (9, b"\x04\x00")]
                )
                self.assertEqual(header_writes, 0)

    def test_constructor_and_reset_still_write_canonical_headers(self) -> None:
        limit = budget(2, 9)
        expected = reference_encode(limit, 9, RUN, PROBES, [])
        ring = ProbeRing(limit, 9, RUN, PROBES)
        exported = bytearray(len(expected))
        ring.encode_into(exported)
        self.assertEqual(exported, expected)
        ring.append(3, 1)
        ring.reset(RESTART, RESTART_PROBES)
        ring.encode_into(exported)
        self.assertEqual(
            exported, reference_encode(limit, 9, RESTART, RESTART_PROBES, [])
        )

    def test_reset_scrubs_only_occupied_slot_chunks(self) -> None:
        code = ProbeRing.reset.__code__
        slice_stores = {
            instruction.offset
            for instruction in dis.get_instructions(code)
            if instruction.opname in ("STORE_SLICE", "STORE_SUBSCR")
        }
        limit = budget(4096, 256)
        empty_wire = reference_encode(limit, 256, RESTART, RESTART_PROBES, [])
        for count in (0, 3, 27):
            with self.subTest(count=count):
                entries = [(step, (1 << 256) - 1) for step in range(count)]
                ring = decode(reference_encode(limit, 256, RUN, PROBES, entries))
                writes = 0
                observed_opcodes = 0

                def trace_reset(frame: FrameType, event: str, argument: object):
                    nonlocal writes, observed_opcodes
                    if frame.f_code is not code:
                        return None
                    if event == "call":
                        frame.f_trace_lines = False
                        frame.f_trace_opcodes = True
                    elif event == "opcode":
                        observed_opcodes += 1
                        if frame.f_lasti in slice_stores:
                            writes += 1
                    return trace_reset

                current_frame = sys._getframe()
                previous_opcodes = current_frame.f_trace_opcodes
                previous_trace = sys.gettrace()
                # CPython 3.12 requires a frame with opcode tracing enabled
                # before installing the trace function.
                current_frame.f_trace_opcodes = True
                try:
                    sys.settrace(trace_reset)
                    result = ring.reset(RESTART, RESTART_PROBES)
                finally:
                    sys.settrace(previous_trace)
                    current_frame.f_trace_opcodes = previous_opcodes

                self.assertIsNone(result)
                exported = bytearray(len(empty_wire))
                ring.encode_into(exported)
                self.assertEqual(exported, empty_wire)
                self.assertEqual(list(ring.iter_entries()), [])
                self.assertGreater(observed_opcodes, 0)
                # An occupied slot takes 40 bytes at 256 probes, and each
                # clearing chunk spans at most 1,024 bytes.
                self.assertEqual(writes, (count * 40 + 1023) // 1024)

    def test_reset_peak_does_not_grow_with_wire_size(self) -> None:
        peaks = []
        for capacity in (64, 65_535):
            ring = ProbeRing(budget(capacity, 256), 256, RUN, PROBES)
            ring.append(19, (1 << 256) - 1)
            gc.collect()
            tracemalloc.start()
            try:
                ring.reset(RESTART, RESTART_PROBES)
                peaks.append(tracemalloc.get_traced_memory()[1])
            finally:
                tracemalloc.stop()
        self.assertLess(peaks[1], peaks[0] + SCRATCH_SLACK, f"reset peaks: {peaks}")

    def test_decode_peak_excludes_one_required_output_buffer(self) -> None:
        scratch = []
        for capacity in (64, 65_535):
            wire = reference_encode(
                budget(capacity, 256), 256, RUN, PROBES, [(19, (1 << 256) - 1)]
            )
            wire_view = memoryview(wire)
            gc.collect()
            tracemalloc.start()
            try:
                ring = decode(wire_view)
                peak = tracemalloc.get_traced_memory()[1]
            finally:
                tracemalloc.stop()
            self.assertEqual(ring.retained_bytes, len(wire))
            scratch.append(peak - len(wire))
        self.assertLess(
            scratch[1], scratch[0] + SCRATCH_SLACK, f"decode excess peaks: {scratch}"
        )

    def test_refused_exact_bytes_peak_excludes_retained_ring(self) -> None:
        peaks = []
        for capacity in (8, 1024):
            wire = reference_encode(budget(capacity, 256), 256, RUN, PROBES, [])
            # Keep the header and length canonical and fail at the final slot.
            malformed = wire[:-1] + b"\x01"
            self.assertIs(type(malformed), bytes)
            gc.collect()
            tracemalloc.start()
            try:
                with self.assertRaisesRegex(ValueError, "unoccupied slot"):
                    decode(malformed)
                peaks.append(tracemalloc.get_traced_memory()[1])
            finally:
                tracemalloc.stop()
        self.assertLess(
            peaks[1], peaks[0] + SCRATCH_SLACK, f"immutable refusal peaks: {peaks}"
        )

    def test_public_reset_avoids_full_header_rewrite(self) -> None:
        limit = budget(3, 9)
        empty = ProbeRing(limit, 9, RUN, PROBES)
        partial = ProbeRing(limit, 9, RUN, PROBES)
        partial.append(8, 1)
        partial.append(11, 2)
        wrapped = ProbeRing(limit, 9, RUN, PROBES)
        for step, bitmap in ((20, 1), (30, 2), (40, 3), (50, 4), (60, 5)):
            wrapped.append(step, bitmap)
        decoded = decode(
            reference_encode(
                limit, 9, RUN, PROBES, [(4, 1), (7, 2), (9, 3), (12, 4), (15, 5)]
            )
        )
        cases = (empty, partial, wrapped, decoded)
        reset_wire = reference_encode(limit, 9, RESTART, RESTART_PROBES, [])
        restarted_wire = reference_encode(limit, 9, RESTART, RESTART_PROBES, [(0, 5)])
        header_code = ProbeRing._write_header.__code__
        header_calls: list[int] = []

        def observe(frame: FrameType, event: str, _argument: object) -> None:
            if event == "call" and frame.f_code is header_code:
                header_calls.append(frame.f_lineno)

        previous_profile = sys.getprofile()
        try:
            sys.setprofile(observe)
            for ring in cases:
                self.assertIsNone(ring.reset(RESTART, RESTART_PROBES))
                exported = bytearray(ring.retained_bytes)
                self.assertEqual(ring.encode_into(exported), len(reset_wire))
                self.assertEqual(exported, reset_wire)
                ring.append(0, 5)
                self.assertEqual(ring.encode_into(exported), len(restarted_wire))
                self.assertEqual(exported, restarted_wire)
                self.assertEqual(list(ring.iter_entries()), [(0, b"\x05\x00")])
        finally:
            sys.setprofile(previous_profile)

        self.assertEqual(header_calls, [])

    def test_short_decode_advances_slots_without_repeated_modulo(self) -> None:
        from test_public_api import reference_decode

        from neural_probe_trace.ring import _validate_slots

        probes = 9
        limit = budget(5, probes)
        entry_shapes = (
            [],
            [(4, 1)],
            [(3, 1), (9, 2), (14, 4)],
            [(1, 1), (5, 2), (8, 3), (11, 4), (16, 5)],
            [
                (1, 1),
                (5, 2),
                (8, 3),
                (11, 4),
                (16, 5),
                (19, 6),
                (25, 7),
            ],
        )
        inputs = []
        for entries in entry_shapes:
            wire = reference_encode(limit, probes, RUN, PROBES, entries)
            expected_entries = reference_decode(wire)[4]
            for source in (wire, bytearray(wire)):
                inputs.append((source, wire, expected_entries))

        scan_code = _validate_slots.__code__
        modulo_offsets = {
            instruction.offset
            for instruction in dis.get_instructions(scan_code)
            if instruction.opname == "BINARY_OP" and instruction.argrepr == "%"
        }
        scan_calls = 0
        modulo_events = 0
        decoded = []

        def trace(frame: FrameType, event: str, _argument: object):
            nonlocal scan_calls, modulo_events
            if frame.f_code is not scan_code:
                return trace
            if event == "call":
                scan_calls += 1
                frame.f_trace_lines = False
                frame.f_trace_opcodes = True
            elif event == "opcode" and frame.f_lasti in modulo_offsets:
                modulo_events += 1
            return trace

        current_frame = sys._getframe()
        previous_opcodes = current_frame.f_trace_opcodes
        previous_trace = sys.gettrace()
        current_frame.f_trace_opcodes = True
        try:
            sys.settrace(trace)
            for source, _wire, _expected_entries in inputs:
                decoded.append(decode(source))
        finally:
            sys.settrace(previous_trace)
            current_frame.f_trace_opcodes = previous_opcodes

        self.assertEqual(scan_calls, len(inputs))
        self.assertLessEqual(
            modulo_events,
            2 * scan_calls,
            "short occupied-slot scanning executed a repeated modulo",
        )
        for ring, (_source, wire, expected_entries) in zip(
            decoded, inputs, strict=True
        ):
            exported = bytearray(len(wire))
            self.assertEqual(ring.encode_into(exported), len(wire))
            self.assertEqual(exported, wire)
            self.assertEqual(
                list(ring.iter_entries()),
                [
                    (step, bits.to_bytes((probes + 7) // 8, "little"))
                    for step, bits in expected_entries
                ],
            )


class WireIdentityTests(unittest.TestCase):
    def test_yielded_bitmap_survives_overwrite_and_reset(self) -> None:
        ring = ProbeRing(budget(2, 255), 255, RUN, PROBES)
        bits = (1 << 254) | 3
        ring.append(3, bits)
        ring.append(5, 0)
        iterator = ring.iter_entries()

        step, retained = next(iterator)
        self.assertEqual(step, 3)
        self.assertIs(type(retained), bytes)
        ring.append(7, 1)
        with self.assertRaisesRegex(RuntimeError, "changed during iteration"):
            next(iterator)
        ring.reset(RESTART, RESTART_PROBES)
        self.assertEqual(retained, bits.to_bytes(32, "little"))
        self.assertEqual(list(ring.iter_entries()), [])

    def test_immutable_and_readonly_alias_keep_exact_wrapped_wire(self) -> None:
        wire = reference_encode(
            budget(2, 255), 255, RUN, PROBES, [(1, 1), (7, 3), (10, 2)]
        )
        mutable = bytearray(wire)
        with memoryview(mutable).toreadonly() as alias:
            copied = decode(alias)
            self.assertEqual(alias.nbytes, len(wire))
        mutable[-1] = 255
        for ring in (decode(wire), copied):
            with self.subTest(ring=ring):
                exported = bytearray(len(wire))
                self.assertEqual(ring.encode_into(exported), len(wire))
                self.assertEqual(exported, wire)
                self.assertEqual(
                    list(ring.iter_entries()),
                    [(7, (3).to_bytes(32, "little")), (10, (2).to_bytes(32, "little"))],
                )

    def test_decode_checks_bitmap_boundaries_in_both_ownership_paths(self) -> None:
        bits = (1 << 254) | 1
        wire = reference_encode(budget(4, 255), 255, RUN, PROBES, [(0, bits)])
        last_occupied_byte = 52 + 8 + 31
        first_empty_byte = 52 + 40 + 8
        alterations = (
            (last_occupied_byte, 0x80, "occupied bitmap has nonzero unused bits"),
            (first_empty_byte, 1, "unoccupied slot"),
            (len(wire) - 1, 1, "unoccupied slot"),
        )
        for source_type in (bytes, bytearray):
            with self.subTest(source=source_type.__name__):
                ring = decode(source_type(wire))
                self.assertEqual(
                    list(ring.iter_entries()), [(0, bits.to_bytes(32, "little"))]
                )
                for offset, mask, error in alterations:
                    with self.subTest(offset=offset):
                        malformed = bytearray(wire)
                        malformed[offset] |= mask
                        with self.assertRaisesRegex(ValueError, error):
                            decode(source_type(malformed))

    def test_wrapped_decode_preserves_first_error_across_span_boundary(self) -> None:
        capacity = 40
        probes = 9
        slot_bytes = 10
        header_bytes = 52
        entries = [(step, 1) for step in range(capacity + 7)]
        wire = reference_encode(budget(capacity, probes), probes, RUN, PROBES, entries)
        last_of_first_span = header_bytes + (capacity - 1) * slot_bytes
        wrapped_start = header_bytes

        for source_type in (bytes, bytearray):
            with self.subTest(source=source_type.__name__):
                malformed = bytearray(wire)
                duplicate_step = (39).to_bytes(8, "little")
                malformed[wrapped_start : wrapped_start + 8] = duplicate_step
                malformed[wrapped_start + slot_bytes - 1] = 0x80
                with self.assertRaisesRegex(
                    ValueError, "^occupied step IDs are not strictly increasing$"
                ):
                    decode(source_type(malformed))
                malformed[last_of_first_span + slot_bytes - 1] = 0x80
                with self.assertRaisesRegex(
                    ValueError, "^occupied bitmap has nonzero unused bits$"
                ):
                    decode(source_type(malformed))

    def test_large_decode_refusal_releases_caller_buffer(self) -> None:
        capacity = 64
        probes = 9
        entries = [(step, 1) for step in range(capacity + 3)]
        wire = bytearray(
            reference_encode(budget(capacity, probes), probes, RUN, PROBES, entries)
        )
        wire[-1] = 0x80
        try:
            decode(wire)
        except ValueError as retained_error:
            self.assertEqual(
                str(retained_error), "occupied bitmap has nonzero unused bits"
            )
            wire.extend(bytes(1))
        else:
            self.fail("noncanonical bitmap was accepted")

    def test_decode_checks_every_padding_byte_after_occupied_slots(self) -> None:
        probes = 255
        entries = [(3, 1), (9, 2)]
        wire = reference_encode(budget(4, probes), probes, RUN, PROBES, entries)
        first_unused_step = 52 + len(entries) * 40
        for source_type in (bytes, bytearray):
            for offset in (first_unused_step, first_unused_step + 7, len(wire) - 1):
                with self.subTest(source=source_type.__name__, offset=offset):
                    malformed = bytearray(wire)
                    malformed[offset] = 0x80
                    with self.assertRaisesRegex(
                        ValueError, "^unoccupied slot is not zero padded$"
                    ):
                        decode(source_type(malformed))

                    # When both regions fail, occupied validation comes first.
                    malformed[first_unused_step - 1] = 0x80
                    with self.assertRaisesRegex(
                        ValueError, "^occupied bitmap has nonzero unused bits$"
                    ):
                        decode(source_type(malformed))

    def test_near_and_max_capacity_keep_canonical_v1_bytes(self) -> None:
        for capacity, probes in ((65_534, 255), (65_535, 256)):
            with self.subTest(capacity=capacity, probes=probes):
                limit = budget(capacity, probes)
                expected = reference_encode(
                    limit, probes, RUN, PROBES, [(19, (1 << probes) - 1)]
                )
                source = bytearray(expected)
                ring = decode(memoryview(source))
                self.assertEqual(ring.capacity, capacity)
                self.assertEqual(
                    ring.retained_bytes + ring.export_reservation_bytes, limit
                )
                source[-1] = 255
                exported = bytearray(len(expected))
                self.assertEqual(ring.encode_into(exported), len(expected))
                self.assertEqual(exported, expected)
                self.assertIsNone(ring.reset(RESTART, RESTART_PROBES))
                ring.encode_into(exported)
                self.assertEqual(
                    exported,
                    reference_encode(limit, probes, RESTART, RESTART_PROBES, []),
                )
                ring.append(0, 0)
                self.assertEqual(list(ring.iter_entries()), [(0, bytes(32))])
