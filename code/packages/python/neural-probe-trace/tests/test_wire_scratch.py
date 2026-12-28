"""Measure operation scratch separately from the two reserved wire buffers."""

import gc
import sys
import tracemalloc
import unittest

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
    sys.implementation.name == "cpython", "CPython allocation diagnostic"
)
class WireScratchTests(unittest.TestCase):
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


class WireIdentityTests(unittest.TestCase):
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
