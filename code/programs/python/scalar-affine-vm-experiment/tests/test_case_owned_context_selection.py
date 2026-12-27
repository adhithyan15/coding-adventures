"""Observe case context selection at the public CLI request boundary."""

from __future__ import annotations

import unittest

import test_producer_output_binding as producer
import test_public_cli as cli_tests
from scalar_affine_vm_experiment.lifecycle import compact_bytes


REVISION = "a" * 40


class CaseOwnedContextSelectionTests(unittest.TestCase):
    def test_actual_capture_keeps_module_context_identity_during_requests(self) -> None:
        original = cli_tests._context
        observed: list[tuple[str, object]] = []
        plan, capture, captured = producer.actual_controller(
            source_revision=REVISION,
            context_provider_factory=lambda real_context: real_context,
            context_identity_observer=lambda run_id, current: observed.append((run_id, current)),
        )
        try:
            result = capture(compact_bytes(plan))
            self.assertEqual(len(captured), 1)
            self.assertEqual(len(result), 5)
            self.assertEqual(
                [run_id for run_id, _ in observed],
                ["full-run", "checkpoint-137", "prefix-137", "resumed-run"],
            )
            self.assertTrue(all(current is original for _, current in observed))
        finally:
            capture.close()

    def test_provider_exception_is_observed_before_capture_failure(self) -> None:
        original = cli_tests._context
        observed: list[tuple[str, object]] = []

        class ProviderFailure(RuntimeError):
            pass

        def failing_factory(_real_context):
            def fail(run_id: str) -> str:
                raise ProviderFailure("case provider failed after request")
            return fail

        plan, capture, captured = producer.actual_controller(
            source_revision=REVISION,
            context_provider_factory=failing_factory,
            context_identity_observer=lambda run_id, current: observed.append((run_id, current)),
        )
        try:
            with self.assertRaises(AssertionError) as raised:
                capture(compact_bytes(plan))
            self.assertEqual(captured, [])
            self.assertEqual(len(observed), 1)
            self.assertEqual(observed[0][0], "full-run")
            self.assertTrue(all(current is original for _, current in observed))
            self.assertIn("ProviderFailure", str(raised.exception))
        finally:
            capture.close()


if __name__ == "__main__":
    unittest.main()
