"""Public contract checks, including an independent behavioral oracle."""

import unittest

import neural_probe_trace


def reference_window(capacity: int, outcomes: list[tuple[int, bool]]) -> list[tuple[int, bool]]:
    """A deliberately simple list model, independent of the packed ring."""
    window: list[tuple[int, bool]] = []
    for step, success in outcomes:
        window.append((step, success))
        if len(window) > capacity:
            window.pop(0)
    return window


class ReferenceOracleTests(unittest.TestCase):
    def test_reference_window_keeps_newest_entries_in_order(self) -> None:
        self.assertEqual(
            reference_window(3, [(1, True), (2, False), (3, True), (4, False)]),
            [(2, False), (3, True), (4, False)],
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
        ring = ring_type(64, b"run", b"set")
        expected = reference_window(3, [(1, True), (2, False), (3, True), (4, False)])
        for step, success in [(1, True), (2, False), (3, True), (4, False)]:
            ring.append(step, success)
        self.assertEqual(ring.snapshot(), expected)


if __name__ == "__main__":
    unittest.main()
