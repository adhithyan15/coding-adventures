"""Observe case context selection at the public CLI request boundary."""

from __future__ import annotations

import itertools
import json
import os
import unittest
from pathlib import Path

import test_producer_output_binding as producer
import test_public_cli as cli_tests

from scalar_affine_vm_experiment.lifecycle import compact_bytes

REVISION = "a" * 40
OTHER_REVISION = "b" * 40
RUN_IDS = ("full-run", "checkpoint-137", "prefix-137", "resumed-run")


def context_bytes(run_id: str, revision: str) -> str:
    document = json.loads(cli_tests._context(run_id))
    document["source_revision"] = revision
    return compact_bytes(document).decode("utf-8")


def case_with_provider(provider, revision: str):
    case = cli_tests.PublicLifecycleCliTests(
        "test_train_resume_and_offline_inference_match_independent_oracles"
    )
    case.bind_context_provider(provider, revision)
    return case


class CaseOwnedContextSelectionTests(unittest.TestCase):
    @unittest.skipUnless(
        cli_tests.HAS_POSIX_PINNED_FILESYSTEM,
        "actual producer capture requires POSIX pinned-directory reads",
    )
    def test_actual_capture_keeps_module_context_identity_during_requests(self) -> None:
        original = cli_tests._context
        observed: list[tuple[str, object]] = []
        plan, capture, captured = producer.actual_controller(
            source_revision=os.environ["NN59_LOCAL_SOURCE_REVISION"],
            context_provider_factory=lambda real_context: real_context,
            context_identity_observer=lambda run_id, current: observed.append((run_id, current)),
        )
        try:
            result = capture(compact_bytes(plan))
            self.assertEqual(len(captured), 1)
            self.assertEqual(len(result), 5)
            self.assertEqual(
                [run_id for run_id, _ in observed],
                list(RUN_IDS),
            )
            self.assertTrue(all(current is original for _, current in observed))
            self.assertIs(cli_tests._context, original)
        finally:
            capture.close()

    @unittest.skipUnless(
        cli_tests.HAS_POSIX_PINNED_FILESYSTEM,
        "actual producer capture requires POSIX pinned-directory reads",
    )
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
            source_revision=os.environ["NN59_LOCAL_SOURCE_REVISION"],
            context_provider_factory=failing_factory,
            context_identity_observer=lambda run_id, current: observed.append((run_id, current)),
        )
        try:
            with self.assertRaises(AssertionError) as raised:
                capture(compact_bytes(plan))
            self.assertEqual(captured, [])
            self.assertEqual(len(observed), 1)
            self.assertEqual(observed[0][0], "full-run")
            self.assertIn("ProviderFailure", str(raised.exception))
            self.assertTrue(all(current is original for _, current in observed))
            self.assertIs(cli_tests._context, original)
        finally:
            capture.close()

    def test_two_case_providers_remain_isolated_across_all_generated_orders(self) -> None:
        calls: tuple[list[str], list[str]] = ([], [])

        def provider_for(index: int, revision: str):
            def provide(run_id: str) -> str:
                calls[index].append(run_id)
                return context_bytes(run_id, revision)
            return provide

        first = case_with_provider(provider_for(0, REVISION), REVISION)
        second = case_with_provider(provider_for(1, OTHER_REVISION), OTHER_REVISION)
        for order in itertools.permutations(RUN_IDS):
            for run_id in order:
                for case, expected_revision in ((first, REVISION), (second, OTHER_REVISION)):
                    observed = json.loads(case._context(run_id))
                    self.assertEqual(observed["run_id"], run_id)
                    self.assertEqual(observed["source_revision"], expected_revision)
        generated_requests = [run_id for order in itertools.permutations(RUN_IDS) for run_id in order]
        self.assertEqual(calls[0], generated_requests)
        self.assertEqual(calls[1], generated_requests)

    def test_default_profiles_and_nonowned_ids_keep_their_context_path(self) -> None:
        ordinary = cli_tests.PublicLifecycleCliTests(
            "test_train_resume_and_offline_inference_match_independent_oracles"
        )
        self.assertEqual(ordinary._context("full-run"), cli_tests._context("full-run"))

        root = Path(__file__).resolve().parent
        profile = cli_tests.InstalledCliProfile(
            root / "python.exe",
            root,
            (root / "data.jsonl", root / "config.json", root / "graph.json"),
            OTHER_REVISION,
            "Python 3.13.17",
            root / "captures",
        )
        installed = cli_tests.PublicLifecycleCliTests(
            "test_train_resume_and_offline_inference_match_independent_oracles"
        )
        installed.execution_profile = profile
        self.assertEqual(installed._context("full-run"), cli_tests._context("full-run", profile))

        provider_calls: list[str] = []
        case = case_with_provider(
            lambda run_id: provider_calls.append(run_id) or context_bytes(run_id, REVISION),
            REVISION,
        )
        self.assertEqual(case._context("negative-sidecar"), cli_tests._context("negative-sidecar"))
        self.assertEqual(provider_calls, [])

    def test_bad_provider_values_are_refused_before_cli_invocation(self) -> None:
        wrong_revision = context_bytes("full-run", OTHER_REVISION)
        wrong_identity = context_bytes("resumed-run", REVISION)
        wrong_format_doc = json.loads(context_bytes("full-run", REVISION))
        wrong_format_doc["format"] = "NN59-context-other"
        wrong_format = compact_bytes(wrong_format_doc).decode("utf-8")
        wrong_revision_type_doc = json.loads(context_bytes("full-run", REVISION))
        wrong_revision_type_doc["source_revision"] = 17
        wrong_revision_type = compact_bytes(wrong_revision_type_doc).decode("utf-8")
        extra_key_doc = json.loads(context_bytes("full-run", REVISION))
        extra_key_doc["unowned"] = "extra"
        extra_key = compact_bytes(extra_key_doc).decode("utf-8")
        long_context = " " * 4097
        cases = (
            (lambda _run_id: 7, TypeError, "text"),
            (lambda _run_id: "\ud800", ValueError, "invalid UTF-8"),
            (lambda _run_id: "{", ValueError, "invalid JSON"),
            (lambda _run_id: " " + context_bytes("full-run", REVISION), ValueError, "noncanonical"),
            (lambda _run_id: "[]", ValueError, "noncanonical"),
            (lambda _run_id: wrong_format, ValueError, "wrong context identity"),
            (lambda _run_id: wrong_identity, ValueError, "wrong context identity"),
            (lambda _run_id: wrong_revision, ValueError, "wrong source revision"),
            (lambda _run_id: wrong_revision_type, ValueError, "wrong source revision"),
            (lambda _run_id: extra_key, ValueError, "noncanonical"),
            (lambda _run_id: long_context, ValueError, "4096-byte"),
        )
        for provider, error_type, message in cases:
            case = case_with_provider(provider, REVISION)
            with (
                self.subTest(error=error_type.__name__, message=message),
                self.assertRaisesRegex(error_type, message),
            ):
                case._context("full-run")

        unbound = cli_tests.PublicLifecycleCliTests(
            "test_train_resume_and_offline_inference_match_independent_oracles"
        )
        with self.assertRaisesRegex(TypeError, "callable"):
            unbound.bind_context_provider(7, REVISION)
        with self.assertRaisesRegex(TypeError, "revision must be text"):
            unbound.bind_context_provider(lambda _run_id: "{}", 7)

        class ProviderFailure(RuntimeError):
            pass

        def fail(_run_id: str) -> str:
            raise ProviderFailure("provider failure remains visible")

        case = case_with_provider(fail, REVISION)
        with self.assertRaisesRegex(ProviderFailure, "remains visible"):
            case._context("full-run")


if __name__ == "__main__":
    unittest.main()
