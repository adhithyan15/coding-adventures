"""Stronger span data must belong to fresh, closed seven-view premises."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_definition_coverage as builds
import ver35_resolver_json_probe as probe
from test_ver35_driver_probe import TOOLS
from test_ver35_linker_probe import ELF
from test_ver35_native_coverage_probe import stream
from test_ver35_resolver_refusal import CASES, good
from test_ver35_rust_diagnostics import encode, record

compiler = probe.compiler


class ResolverJSONProbeTests(unittest.TestCase):
    def setUp(self):
        fixture = builds.DefinitionCoverageTests()
        fixture.setUp()
        shared = {"driver": probe._identity(ELF), "runtime": {"valid": {"tools": copy.deepcopy(TOOLS)}}}
        inventory = copy.deepcopy(shared) | {"build": fixture.production_build}
        mir = copy.deepcopy(shared) | {"inventory_fixtures": inventory}
        source = copy.deepcopy(shared) | {"mir_fixtures": mir}
        extern = copy.deepcopy(shared) | {"source_fixtures": source}
        loader = copy.deepcopy(shared) | {"premises": extern}
        uses = copy.deepcopy(shared) | {"premises": loader, "fixtures": {"type-error": probe._identity(probe.refusal.USE_ROOT)}}
        self.fixed = copy.deepcopy(shared) | {"premises": uses, "fixtures": {"type-error": probe._identity(probe.refusal.MODULE_ROOT)}}
        for owner, context in ((uses, CASES[0]), (self.fixed, CASES[1])):
            case = context[0]
            owner["runtime"]["type-error"] = {"tools": copy.deepcopy(TOOLS),
                "cases": {case: compiler._case(case, (1, b"", encode(good(context)), b""))},
                "invocations": {case: list(compiler._profile_argv(case))}}
        self.arguments = {"toolchain": "/trusted", "metadata_pins": "/pins", "support_pins": "/support", "source_sha256": "a"*64}

    def views(self):
        uses = self.fixed["premises"]
        loader = uses["premises"]
        extern = loader["premises"]
        source = extern["source_fixtures"]
        mir = source["mir_fixtures"]
        return (self.fixed, uses, loader, extern, source, mir, mir["inventory_fixtures"])

    def run_probe(self):
        with patch.object(probe.prior, "probe_module_driver", return_value=self.fixed) as original:
            result = probe.probe_resolver_json_refusals(**self.arguments, docker="/trusted/docker")
        return result, original

    def test_one_owned_pipeline_yields_two_stronger_controls_without_rewriting_old_frames(self):
        before = copy.deepcopy(self.fixed)
        self.views()[-1]["build"]["tools"]["/build-only/development"] = {"length": 7, "sha256": "b"*64}
        result, original = self.run_probe()
        original.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(result["legacy_modules"]["runtime"], before["runtime"])
        self.assertEqual(set(result["refusals"]), {"use-type-error", "module-type-error"})
        for case, _, _, region in CASES:
            value = result["refusals"][case]
            self.assertEqual((value["byte_start"], value["byte_end"]), region)
            self.assertEqual(value["schema"], "ver35-fixed-resolver-refusal-data-v1")
            self.assertEqual(value["scope"], "fixed-refusal-data-only")
        self.assertEqual(result["source_correspondence"], "owned-fixed-fixtures")
        self.assertEqual(result["producer_origin"], "not-authenticated")
        self.assertEqual(result["eligibility"], "not-evaluated")
        with self.assertRaises(TypeError):
            probe.probe_resolver_json_refusals(**self.arguments, report_override={})

    def test_all_seven_native_ids_and_independent_source_digest_must_match(self):
        original = copy.deepcopy(self.fixed)
        for index in range(7):
            self.fixed = copy.deepcopy(original)
            self.views()[index]["driver"]["sha256"] = "b"*64
            with self.subTest(index=index), self.assertRaises(probe.ResolverJSONProbeError):
                self.run_probe()
        self.fixed = copy.deepcopy(original)
        self.views()[-1]["build"]["source"]["sha256"] = "b"*64
        with self.assertRaises(probe.ResolverJSONProbeError):
            self.run_probe()

    def test_build_role_schema_projection_stream_and_required_keys_are_readmitted(self):
        original = copy.deepcopy(self.fixed)
        for mode in ("schema", "kind", "projection", "stream", "missing"):
            self.fixed = copy.deepcopy(original)
            built = self.views()[-1]["build"]
            if mode == "schema":
                built["schema"] = "other"
            elif mode == "kind":
                built["driver_kind"] = "other"
            elif mode == "projection":
                built["cases"]["trusted-definition-driver-build"]["native_projection"]["length"] = 1
            elif mode == "stream":
                built["cases"]["trusted-definition-driver-build"]["streams"]["artifact"]["sha256"] = "b"*64
            else:
                self.fixed = {}
            with self.subTest(mode=mode), self.assertRaises(probe.ResolverJSONProbeError):
                self.run_probe()
        with patch.object(probe.prior, "probe_module_driver", side_effect=probe.prior.ModuleProbeError("fixed")), self.assertRaises(probe.ResolverJSONProbeError):
            probe.probe_resolver_json_refusals(**self.arguments)

    def test_each_fixed_root_descriptor_must_correspond(self):
        for owner in self.views()[:2]:
            saved = owner["fixtures"]["type-error"]
            owner["fixtures"]["type-error"] = probe._identity(b"other source")
            with self.assertRaisesRegex(probe.ResolverJSONProbeError, "fixed source identities"):
                self.run_probe()
            owner["fixtures"]["type-error"] = saved

    def test_all_seven_catalogs_and_selected_build_subset_must_match(self):
        for view in self.views():
            saved = view["runtime"]["valid"]["tools"]
            view["runtime"]["valid"]["tools"] = {}
            with self.assertRaisesRegex(probe.ResolverJSONProbeError, "runtime context"):
                self.run_probe()
            view["runtime"]["valid"]["tools"] = saved
        built = self.views()[-1]["build"]
        built["tools"][next(iter(TOOLS))]["sha256"] = "b"*64
        with self.assertRaisesRegex(probe.ResolverJSONProbeError, "runtime context"):
            self.run_probe()

    def test_exact_case_invocation_status_and_empty_streams_are_separate(self):
        for owner, context in ((self.fixed, CASES[1]), (self.fixed["premises"], CASES[0])):
            original = copy.deepcopy(owner["runtime"]["type-error"])
            for mode in ("case", "argv", "status", "bool-status", "stdout", "artifact", "stderr-identity", "missing"):
                runtime = copy.deepcopy(original)
                owner["runtime"]["type-error"] = runtime
                row = runtime["cases"][context[0]]
                if mode == "case":
                    runtime["cases"]["other"] = copy.deepcopy(row)
                elif mode == "argv":
                    runtime["invocations"][context[0]] = ["unreviewed-mode"]
                elif mode == "status":
                    row["returncode"] = 139
                elif mode == "bool-status":
                    row["returncode"] = True
                elif mode in ("stdout", "artifact"):
                    row["streams"][mode] = stream(b"unexpected")
                elif mode == "stderr-identity":
                    row["streams"]["stderr"]["sha256"] = "b"*64
                else:
                    del row["streams"]["stderr"]
                with self.subTest(case=context[0], mode=mode), self.assertRaises(probe.ResolverJSONProbeError):
                    self.run_probe()
            owner["runtime"]["type-error"] = original

    def test_code_only_pass_can_still_fail_the_stronger_owned_primary_witness(self):
        for owner, context in ((self.fixed, CASES[1]), (self.fixed["premises"], CASES[0])):
            row = good(context)
            row["spans"][0]["byte_start"] = 0
            case = context[0]
            # The older transport accepts this root code. The new owner must
            # independently refuse its wrong literal region after re-admission.
            owner["runtime"]["type-error"]["cases"][case] = compiler._case(case, (1, b"", encode(row), b""))
            with self.assertRaises(probe.ResolverJSONProbeError):
                self.run_probe()
            owner["runtime"]["type-error"]["cases"][case] = compiler._case(case, (1, b"", encode(good(context)), b""))
        owner = self.fixed["premises"]
        owner["runtime"]["type-error"]["cases"]["use-type-error"]["streams"]["stderr"] = stream(encode(record("E0433")))
        with self.assertRaises(probe.ResolverJSONProbeError):
            self.run_probe()


if __name__ == "__main__":
    unittest.main()
