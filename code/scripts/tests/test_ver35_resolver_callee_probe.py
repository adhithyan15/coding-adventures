"""One owned resolver build and exact new callee controls keep old entry behavior."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_mir_callee_probe as callee_entry
import test_ver35_resolver_fixture_probe as resolver_entry
import ver35_resolver_callee_probe as probe
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from test_ver35_mir_projection import encode

compiler = probe.compiler


class ResolverCalleeTests(unittest.TestCase):
    def setUp(self):
        owner = resolver_entry.ResolverFixtureTests()
        owner.setUp()
        self.reference = owner.run_probe()[0]
        self.arguments = dict(owner.arguments)
        self.built = probe._views(self.reference)[-1]["build"]
        self.mir = probe._views(self.reference)[-2]
        self.mir["runtime"]["valid"]["cases"] = {"typed-mir-valid": compiler._case(
            "typed-mir-valid", (0, b"", b"", encode(callee_entry.fixture()["mir"])))}

    def run_probe(self, failure=None):
        fake = callee_entry.CalleeDocker(failure)
        with patch.object(probe.prior, "probe_resolver_fixture_json", return_value=self.reference) as owned, patch.object(
            compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))
        ), patch.object(compiler, "run_trusted_tool", fake):
            result = probe.probe_resolver_callees(**self.arguments, docker="/trusted/docker")
        return result, fake, owned

    def test_one_owned_pipeline_then_exact_four_roots_retains_prior_and_unknowns(self):
        before = copy.deepcopy(self.reference)
        result, fake, owned = self.run_probe()
        owned.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(result["resolver_fixtures"], before)
        self.assertEqual(len(fake.snapshots), 4)
        for snapshot, source in zip(fake.snapshots, probe.callee.FIXTURES.values(), strict=True):
            self.assertEqual(snapshot, dict(RUNTIME) | {"opt/rust/bin/ver35-definition-driver": ELF, "input/mir-fixture.rs": source})
        self.assertEqual(result["projection"]["unresolved_function_pointers"], 1)
        self.assertEqual(result["projection"]["external_definition_count"], 2)
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["instance_resolution"], "not-resolved")
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])
        with self.assertRaises(TypeError):
            probe.probe_resolver_callees(**self.arguments, report_override={})

    def test_all_nine_original_ids_source_build_projection_and_roles_are_bound(self):
        original = copy.deepcopy(self.reference)
        for index in range(9):
            self.reference = copy.deepcopy(original)
            probe._views(self.reference)[index]["driver"]["sha256"] = "b"*64
            with self.subTest(index=index), self.assertRaises(probe.ResolverCalleeError):
                self.run_probe()
        for mode in ("source", "schema", "build", "projection", "json-runtime", "json-refusal", "primary-refusal", "missing"):
            self.reference = copy.deepcopy(original)
            views = probe._views(self.reference)
            built = views[-1]["build"]
            if mode == "source":
                built["source"]["sha256"] = "b"*64
            elif mode == "schema":
                self.reference["schema"] = "other"
            elif mode == "build":
                built["schema"] = "other"
            elif mode == "projection":
                built["cases"]["trusted-definition-driver-build"]["native_projection"]["length"] = 1
            elif mode == "primary-refusal":
                views[1]["refusals"] = {}
            elif mode == "missing":
                self.reference = {}
            else:
                self.reference["runtime" if mode == "json-runtime" else "refusals"] = {}
            with self.subTest(mode=mode), self.assertRaises(probe.ResolverCalleeError):
                self.run_probe()

    def test_all_ten_catalogs_must_agree_before_runtime(self):
        catalogs = [view["runtime"]["valid"] for view in probe._views(self.reference)[2:]] + list(self.reference["runtime"].values())
        self.assertEqual(len(catalogs), 10)
        for index, run in enumerate(catalogs):
            saved = run["tools"]
            run["tools"] = {}
            with patch.object(compiler, "_compiler_session", side_effect=AssertionError("before tools")), self.subTest(index=index), self.assertRaises(
                probe.ResolverCalleeError
            ):
                self.run_probe()
            run["tools"] = saved

    def test_fixed_helper_admits_only_exact_native_three_or_ten_catalogs_and_original_mir(self):
        catalogs = tuple(copy.deepcopy(TOOLS) for _ in range(10))
        old_mir = encode(callee_entry.fixture()["mir"])
        for driver, selected, packet, built in ((bytearray(ELF), catalogs, old_mir, self.built),
                (ELF+b"drift", catalogs, old_mir, self.built), (ELF, list(catalogs), old_mir, self.built),
                (ELF, (), old_mir, self.built), (ELF, catalogs[:9], old_mir, self.built), (ELF, catalogs[:4], old_mir, self.built),
                (ELF, ({},)*10, old_mir, self.built), (ELF, (None,)*10, old_mir, self.built),
                (ELF, catalogs[:9]+({"drift": {}},), old_mir, self.built), (ELF, catalogs, b"invalid", self.built),
                (ELF, catalogs, old_mir, self.built | {"schema": "other"})):
            with patch.object(compiler, "_compiler_session", side_effect=AssertionError("before tools")), self.assertRaises(probe.callee.MirCalleeProbeError):
                probe.callee._run_controls(toolchain="/trusted", built=built, driver=driver, old_mir=packet, tool_catalogs=selected, docker="/trusted/docker")

    def test_fixed_runtime_and_parent_lifecycle_errors_remain_refusals(self):
        for failure in ("packet", "span", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.ResolverCalleeError):
                self.run_probe(failure)
        with patch.object(probe.prior, "probe_resolver_fixture_json", side_effect=probe.prior.ResolverFixtureError("fixed")), self.assertRaises(
            probe.ResolverCalleeError
        ):
            probe.probe_resolver_callees(**self.arguments)

    def test_new_runtime_catalog_must_match_even_after_transport_succeeds(self):
        original = compiler._compiler_session

        def drift(*args, **kwargs):
            result = original(*args, **kwargs)
            result["tools"] = {}
            return result

        with patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.ResolverCalleeError):
            self.run_probe()

    def test_original_public_callee_entry_missing_catalog_refuses_without_api_expansion(self):
        old = callee_entry.MirCalleeProbeTests()
        old.setUp()
        del old.reference["runtime"]["tools"]
        with self.assertRaises(probe.callee.MirCalleeProbeError):
            old.run_probe()
        with self.assertRaises(TypeError):
            probe.callee.probe_mir_callees(**self.arguments, native_override=ELF)


if __name__ == "__main__":
    unittest.main()
