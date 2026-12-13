"""A sealed native role cannot inherit a legacy receipt or invented journal."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_loader_probe as journals
import test_ver35_statement_probe as build_data
import ver35_bundled_loader_probe as probe
from test_ver35_compiler_probe import frame
from test_ver35_driver_probe import TOOL
from ver35_process import ToolResult

compiler = probe.compiler


class LoaderDocker(journals.LoaderDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure in ("denial-budget", "read-premise", "schema", "source-budget-status"):
            self.calls.append((argv, kwargs))
            name = argv[argv.index("--name")+1].removeprefix(self.name+"-loader-")
            if name == "source-budget":
                return ToolResult(0, frame(1, stderr=probe.prior.REFUSAL, artifact=b""), b"")
            value = journals.journal(self.staged, name)
            if self.failure == "denial-budget" and name == "text-denied":
                value["budget_exceeded"] = True
                value["requests"] += [{"index": index, "operation": "exists", "target": "other", "result": "absent",
                                       "length": None, "sha256": None} for index in range(len(value["requests"]), probe.loader.MAX_REQUESTS)]
            elif self.failure == "read-premise" and name == "valid":
                value["requests"] = []
            elif self.failure == "schema":
                value["schema"] = "invented"
            status = 0 if name == "valid" else 1
            return ToolResult(0, frame(status, stderr=b"" if status == 0 else b"inert compiler error", artifact=journals.data.encode(value)), b"")
        return super().__call__(argv, **kwargs)


class BundledLoaderTests(unittest.TestCase):
    def setUp(self):
        self.fixture = build_data.StatementProbeTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.built, self.arguments, self.root = self.fixture.built, self.fixture.arguments, self.fixture.root

    def capture(self, failure=None, tools=None):
        fake = LoaderDocker(failure)
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.builder, "build_bundled_definition_driver", return_value=self.built) as owned, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=tools or (lambda *_a, **_k: (dict(build_data.RUNTIME), copy.deepcopy(build_data.TOOLS)))):
            result = probe.probe_bundled_loader(**self.arguments, docker="/trusted/docker")
        return result, fake, owned

    def test_seven_original_maps_stage_the_verified_new_role_at_only_the_fixed_loader_alias(self):
        result, fake, owned = self.capture()
        owned.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 7)
        self.assertEqual(result["driver"], self.built["driver"])
        self.assertEqual(result["source_bundle"], self.built["source_bundle"])
        self.assertTrue(result["journals"]["budget"]["budget_exceeded"])
        self.assertNotIn("source-budget", result["journals"])
        self.assertEqual(result["native_coverage"], "not-measured")
        self.assertEqual(result["physical_read_observation"], "not-established")
        self.assertEqual(result["eligibility"], "not-evaluated")
        for staged, (name, raw) in zip(fake.snapshots, probe.prior.FIXTURES.items(), strict=True):
            self.assertEqual(staged["input/source-fixture.rs"], raw)
            self.assertEqual(staged["input/source_module.rs"], probe.prior.MODULE)
            self.assertEqual(staged["input/ver35-denied.rs"], probe.prior.DENIED)
            self.assertEqual(probe._identity(staged["opt/rust/bin/ver35-definition-driver"]), self.built["driver"])
            self.assertNotIn("opt/rust/bin/ver35-bundled-definition-driver", staged)
            self.assertEqual(result["scripts"][name], compiler._script("loader-"+name))
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 7)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_source_before_tools_and_no_public_source_native_fixture_or_profile_override(self):
        with patch.object(probe.builder, "build_bundled_definition_driver", side_effect=AssertionError("before tools")), self.assertRaises(probe.BundledLoaderError):
            probe.probe_bundled_loader(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        for key in ("source_path", "source_sha256", "source_override", "native_override", "report_override", "profile", "fixture", "command"):
            with self.assertRaises(TypeError):
                probe.probe_bundled_loader(**self.arguments, **{key: "other"})
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.builder, "build_bundled_definition_driver", side_effect=probe.builder.BundledBuildError("private_marker")), self.assertRaises(probe.BundledLoaderError) as error:
            probe.probe_bundled_loader(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))

    def test_build_schema_source_role_native_elf_status_stream_and_ids_re_admitted(self):
        saved = copy.deepcopy(self.built)
        for mode in ("schema", "driver_kind", "source_bundle", "tools", "cases", "invocations", "driver", "status", "projection", "stream"):
            self.built = copy.deepcopy(saved)
            if mode in ("schema", "driver_kind", "source_bundle", "tools", "cases", "invocations", "driver"):
                self.built[mode] = {} if type(self.built[mode]) is dict else "other"
            else:
                row = self.built["cases"][probe.builder.PRODUCTION]
                if mode == "status":
                    row["returncode"] = False
                elif mode == "projection":
                    row["native_projection"]["length"] = 1
                else:
                    row["streams"]["artifact"]["sha256"] = "0"*64
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before loader roots")), self.assertRaises(probe.BundledLoaderError):
                self.capture()
        self.built = saved

    def test_valid_journals_must_still_show_preloaded_reads_intended_denials_and_budget(self):
        for failure in ("bytes", "denial", "false-budget", "unexpected-denial", "denial-budget", "read-premise", "schema", "source-budget-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledLoaderError):
                self.capture(failure)
        # An independently well-formed budget packet with the flag cleared
        # remains data; the owner must reject its missing intended witness.
        staged = {"input/source-fixture.rs": probe.prior.FIXTURES["budget"], "input/source_module.rs": probe.prior.MODULE}
        packet = journals.journal(staged, "budget")
        packet["budget_exceeded"] = False
        probe.loader.decode_loader_journal(journals.data.encode(packet), profile="fixed-fixture", sources={"/"+name: raw for name, raw in staged.items()})
        staged["input/source-fixture.rs"] = probe.prior.FIXTURES["text-denied"]
        packet = journals.journal(staged, "text-denied")
        packet["requests"] += [{"index": index, "operation": "exists", "target": "other", "result": "absent",
                                "length": None, "sha256": None} for index in range(len(packet["requests"]), probe.loader.MAX_REQUESTS)]
        packet["budget_exceeded"] = True
        admitted = probe.loader.decode_loader_journal(journals.data.encode(packet), profile="fixed-fixture", sources={"/"+name: raw for name, raw in staged.items()})
        self.assertTrue(admitted.budget_exceeded)

    def test_runtime_shape_argv_status_stream_and_actual_staged_catalog_re_admitted(self):
        original = compiler._compiler_session
        for mode in ("type", "extra", "tools", "shared-tools", "cases", "argv", "status", "stream"):
            def drift(*args, mode=mode, **kwargs):
                value = original(*args, **kwargs)
                case = "loader-valid"
                if mode == "type":
                    return None
                if mode == "extra":
                    value["authority"] = "invented"
                elif mode in ("tools", "cases"):
                    value[mode] = {}
                elif mode == "shared-tools":
                    value["tools"][TOOL]["sha256"] = "0"*64
                elif mode == "argv":
                    value["invocations"][case] = ["unreviewed"]
                elif mode == "status":
                    value["cases"][case]["returncode"] = False
                else:
                    value["cases"][case]["streams"]["artifact"]["sha256"] = "0"*64
                return value
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.BundledLoaderError):
                self.capture()
        for selected in (1, 2):
            count = 0

            def tools(*_a, selected=selected, **_k):
                nonlocal count
                count += 1
                payloads, identities = dict(build_data.RUNTIME), copy.deepcopy(build_data.TOOLS)
                if count == selected:
                    payloads["usr/bin/cc"] = b"inert trusted cc"
                    identities["/usr/bin/cc"] = copy.deepcopy(self.built["tools"]["/usr/bin/cc"])
                return payloads, identities
            with self.subTest(selected=selected), self.assertRaises(probe.BundledLoaderError):
                self.capture(tools=tools)
        for failure in ("run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledLoaderError):
                self.capture(failure)


if __name__ == "__main__":
    unittest.main()
