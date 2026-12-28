"""Public v1 header identity ownership and wire parity controls."""

import gc
import sys
import tracemalloc
import unittest

from test_public_api import reference_encode

from neural_probe_trace import ProbeRing, decode

RUN = b"r" * 16
PROBE = b"p" * 16
RESET_RUN = b"n" * 16
RESET_PROBE = b"q" * 16
BUDGET = 140
COUNT = 512


def encode(ring: ProbeRing) -> bytearray:
    wire = bytearray(ring.retained_bytes)
    assert ring.encode_into(wire) == len(wire)
    return wire


class HeaderIdentityTests(unittest.TestCase):
    def test_header_matches_reference_through_append_wrap_decode_and_reset(
        self,
    ) -> None:
        ring = ProbeRing(BUDGET, 3, RUN, PROBE)
        ring.consumer_label = "example"
        outcomes = []
        self.assertEqual(encode(ring), reference_encode(BUDGET, 3, RUN, PROBE, []))
        for step, bits in ((1, 7), (2, 0), (3, 2)):
            ring.append(step, bits)
            outcomes.append((step, bits))
            wire = reference_encode(BUDGET, 3, RUN, PROBE, outcomes)
            self.assertEqual(encode(ring), wire)
            self.assertEqual(encode(decode(wire)), wire)

        with self.assertRaises(ValueError):
            ring.reset(RESET_RUN, b"short")
        self.assertEqual(encode(ring), wire)
        restored = decode(wire)
        restored.append(4, 1)
        self.assertEqual(
            encode(restored),
            reference_encode(BUDGET, 3, RUN, PROBE, [*outcomes, (4, 1)]),
        )
        for target in (ring, restored):
            self.assertIsNone(target.reset(RESET_RUN, RESET_PROBE))
            self.assertEqual(
                encode(target), reference_encode(BUDGET, 3, RESET_RUN, RESET_PROBE, [])
            )
            target.append(0, 0)
            self.assertEqual(
                encode(target),
                reference_encode(BUDGET, 3, RESET_RUN, RESET_PROBE, [(0, 0)]),
            )
        self.assertEqual(ring.consumer_label, "example")

    @unittest.skipUnless(
        sys.implementation.name == "cpython", "CPython retained-allocation diagnostic"
    )
    def test_distinct_equal_id_objects_do_not_remain_owned_by_rings(self) -> None:
        def batch(distinct: bool) -> tuple[list[ProbeRing], int]:
            gc.collect()
            tracemalloc.start()
            try:
                rings = [
                    ProbeRing(BUDGET, 3, bytes(bytearray(RUN)), bytes(bytearray(PROBE)))
                    if distinct
                    else ProbeRing(BUDGET, 3, RUN, PROBE)
                    for _ in range(COUNT)
                ]
                return rings, tracemalloc.get_traced_memory()[0]
            finally:
                tracemalloc.stop()

        unique = bytes(bytearray(RUN))
        self.assertEqual(unique, RUN)
        self.assertIsNot(unique, RUN)
        for _ in range(32):
            ProbeRing(BUDGET, 3, RUN, PROBE)
        shared_rings, shared = batch(False)
        distinct_rings, distinct = batch(True)
        wire = reference_encode(BUDGET, 3, RUN, PROBE, [])
        for ring in [*shared_rings, *distinct_rings]:
            self.assertEqual(encode(ring), wire)
        self.assertLess(
            abs(distinct - shared),
            8 * 1024,
            f"retained CPython bytes: shared={shared}, distinct={distinct}",
        )
