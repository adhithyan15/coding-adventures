"""Single-build composition preserves the original three fixed JSON roots."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_fixture_json_probe as original_entry
import test_ver35_resolver_json_probe as resolver_entry
import ver35_resolver_fixture_probe as probe
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF

compiler = probe.fixture.compiler


class ResolverFixtureTests(unittest.TestCase):
    def setUp(self):
        original = resolver_entry.ResolverJSONProbeTests()
        original.setUp()
        self.reference = original.run_probe()[0]
        self.arguments = dict(original.arguments)

    def views(self):
        modules = self.reference["legacy_modules"]
        uses = modules["premises"]
        loader = uses["premises"]
        extern = loader["premises"]
        source = extern["source_fixtures"]
        mir = source["mir_fixtures"]
        return (modules, uses, loader, extern, source, mir, mir["inventory_fixtures"])

    def run_probe(self, failure=None, corrupt_case=None):
        fake = original_entry.FixtureJSONDocker(failure, corrupt_case)
        with patch.object(probe.prior, "probe_resolver_json_refusals", return_value=self.reference) as original, patch.object(
            compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))
        ), patch.object(compiler, "run_trusted_tool", fake):
            result = probe.probe_resolver_fixture_json(**self.arguments, docker="/trusted/docker")
        return result, fake, original

    def test_one_original_pipeline_plus_three_exact_roots_retains_five_stronger_witnesses(self):
        before = copy.deepcopy(self.reference)
        result, fake, original = self.run_probe()
        original.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(result["resolver"], before)
        self.assertEqual(len(fake.snapshots), 3)
        for snapshot, (case, sources) in zip(fake.snapshots, probe.fixture._fixtures(), strict=True):
            self.assertEqual(snapshot, dict(RUNTIME) | {"opt/rust/bin/ver35-definition-driver": ELF} | sources)
            self.assertEqual(result["refusals"][case]["scope"], "fixed-refusal-data-only")
        self.assertEqual(set(result["resolver"]["refusals"]), {"use-type-error", "module-type-error"})
        self.assertEqual(result["producer_origin"], "not-authenticated")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])
        with self.assertRaises(TypeError):
            probe.probe_resolver_fixture_json(**self.arguments, report_override={})

    def test_outer_and_all_seven_original_driver_ids_must_match(self):
        original = copy.deepcopy(self.reference)
        for index in range(8):
            self.reference = copy.deepcopy(original)
            (self.reference, *self.views())[index]["driver"]["sha256"] = "b"*64
            with self.subTest(index=index), self.assertRaises(probe.ResolverFixtureError):
                self.run_probe()

    def test_owned_build_source_schema_projection_and_stronger_parent_roles_are_required(self):
        original = copy.deepcopy(self.reference)
        for mode in ("schema", "refusals", "source", "projection", "build-schema", "missing"):
            self.reference = copy.deepcopy(original)
            built = self.views()[-1]["build"]
            if mode == "schema":
                self.reference["schema"] = "other"
            elif mode == "refusals":
                self.reference["refusals"] = {}
            elif mode == "source":
                built["source"]["sha256"] = "b"*64
            elif mode == "projection":
                built["cases"]["trusted-definition-driver-build"]["native_projection"]["length"] = 1
            elif mode == "build-schema":
                built["schema"] = "other"
            else:
                self.reference = {}
            with self.subTest(mode=mode), self.assertRaises(probe.ResolverFixtureError):
                self.run_probe()
        with patch.object(probe.prior, "probe_resolver_json_refusals", side_effect=probe.prior.ResolverJSONProbeError("fixed")), self.assertRaises(
            probe.ResolverFixtureError
        ):
            probe.probe_resolver_fixture_json(**self.arguments)

    def test_seven_original_catalogs_must_agree_before_any_runtime(self):
        for view in self.views():
            saved = view["runtime"]["valid"]["tools"]
            view["runtime"]["valid"]["tools"] = {}
            with patch.object(compiler, "_compiler_session", side_effect=AssertionError("before runtime")), self.assertRaises(probe.ResolverFixtureError):
                self.run_probe()
            view["runtime"]["valid"]["tools"] = saved

    def test_private_seam_rejects_wrong_native_and_catalog_shape_before_tools(self):
        built = self.views()[-1]["build"]
        good = tuple(copy.deepcopy(TOOLS) for _ in range(7))
        values = ((bytearray(ELF), good, built), (ELF+b"different", good, built),
                  (ELF, list(good), built), (ELF, (), built), (ELF, good[:3], built),
                  (ELF, good+good[:1], built), (ELF, ({},)*7, built), (ELF, (None,)*7, built),
                  (ELF, good[:6]+({"other": {"length": 7, "sha256": "b"*64}},), built),
                  (ELF, good, built | {"schema": "other"}))
        for driver, catalogs, context in values:
            with patch.object(compiler, "_compiler_session", side_effect=AssertionError("before runtime")), self.assertRaises(probe.fixture.FixtureJSONProbeError):
                probe.fixture._run_controls(toolchain="/trusted", built=context, driver=driver, tool_catalogs=catalogs, docker="/trusted/docker")

    def test_old_public_entry_still_refuses_missing_catalog_without_new_api(self):
        old = original_entry.FixtureJSONProbeTests()
        old.setUp()
        del old.fixed["runtime"]["valid"]
        with self.assertRaises(probe.fixture.FixtureJSONProbeError):
            old.run_probe()
        with self.assertRaises(TypeError):
            probe.fixture.probe_fixture_json_refusals(**self.arguments, native_override=ELF)

    def test_each_fixed_root_and_original_lifecycle_refusal_remains_closed(self):
        for case, _ in probe.fixture._fixtures():
            with self.subTest(case=case), self.assertRaises(probe.ResolverFixtureError):
                self.run_probe(corrupt_case=case)
        for failure in ("run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.ResolverFixtureError):
                self.run_probe(failure)
        original = compiler._compiler_session

        def drift(*args, **kwargs):
            result = original(*args, **kwargs)
            result["tools"] = {}
            return result

        with patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.ResolverFixtureError):
            self.run_probe()


if __name__ == "__main__":
    unittest.main()
