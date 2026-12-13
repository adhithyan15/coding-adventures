"""Sealed resolver roles retain original observations and unresolved namespaces."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_module_probe as module_data
import test_ver35_statement_probe as build_data
import test_ver35_use_probe as use_data
import ver35_bundled_resolver_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import TOOL
from ver35_process import ToolResult

compiler = probe.compiler


class ResolverDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-")
            family, _, name = case.partition("-")
            adapter = probe.uses if family == "use" else probe.modules
            if name in ("unsupported", "budget"):
                status = (12 if family == "use" else 14)+int(name == "budget")
                values = (status, b"", adapter.BUDGET if name == "budget" else adapter.UNSUPPORTED, b"")
            elif name == "type-error":
                values = (1, b"", use_data.diagnostic(), b"")
            else:
                value = use_data.fixture(name) if family == "use" else module_data.fixture(name)
                if self.failure == "missing-use" and case == "use-valid":
                    value["uses"][0]["alias"] = "different"
                if self.failure == "missing-module" and case == "module-valid":
                    rows = value["modules"][0]["children"]
                    next(row for row in rows if row["name"] == "presentation")["name"] = "different"
                    rows.sort(key=module_data.encode)
                if self.failure == "bad-projection":
                    value["schema"] = "invented"
                values = (0, b"", b"", module_data.encode(value))
            return ToolResult(0, frame(*values), b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class BundledResolverTests(unittest.TestCase):
    def setUp(self):
        self.fixture = build_data.StatementProbeTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.built, self.arguments, self.root = self.fixture.built, self.fixture.arguments, self.fixture.root

    def capture(self, failure=None, tools=None):
        fake = ResolverDocker(failure)
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.builder, "build_bundled_definition_driver", return_value=self.built) as owned, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=tools or (lambda *_a, **_k: (dict(build_data.RUNTIME), copy.deepcopy(build_data.TOOLS)))):
            result = probe.probe_bundled_resolver(**self.arguments, docker="/trusted/docker")
        return result, fake, owned

    def test_twelve_fixed_sources_stage_only_the_verified_native_alias_and_own_observations(self):
        result, fake, owned = self.capture()
        owned.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 12)
        self.assertEqual(result["driver"], self.built["driver"])
        self.assertEqual(result["source_bundle"], self.built["source_bundle"])
        self.assertEqual(result["native_coverage"], "not-measured")
        self.assertEqual(result["import_policy"], "not-evaluated-for-resolver-fixtures")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["projections"]["use"]["unknown"]["unknown_namespace_count"], 7)
        self.assertEqual(result["projections"]["module"]["ambiguous"]["ambiguity_count"], 1)
        inputs = [(family, name, raw) for family, fixtures in probe.FIXTURES.items() for name, raw in fixtures.items()]
        for staged, (family, name, raw) in zip(fake.snapshots, inputs, strict=True):
            self.assertEqual(staged["input/"+family+"-fixture.rs"], raw)
            self.assertEqual(probe._identity(staged["opt/rust/bin/ver35-definition-driver"]), self.built["driver"])
            self.assertNotIn("opt/rust/bin/ver35-bundled-definition-driver", staged)
            self.assertEqual(result["scripts"][family][name], compiler._script(family+"-"+name))
            self.assertNotIn("RUSTC_BOOTSTRAP", result["scripts"][family][name])
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 12)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_source_before_tools_no_public_override_and_private_errors_stay_fixed(self):
        with patch.object(probe.builder, "build_bundled_definition_driver", side_effect=AssertionError("before tools")), self.assertRaises(probe.BundledResolverError):
            probe.probe_bundled_resolver(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        for key in ("source_path", "source_sha256", "source_override", "native_override", "report_override", "fixture", "profile", "command"):
            with self.assertRaises(TypeError):
                probe.probe_bundled_resolver(**self.arguments, **{key: "other"})
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.builder, "build_bundled_definition_driver", side_effect=probe.builder.BundledBuildError("private_marker")), self.assertRaises(probe.BundledResolverError) as error:
            probe.probe_bundled_resolver(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))

    def test_proper_source_set_build_native_elf_status_context_and_streams_are_re_admitted(self):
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
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before runtime")), self.assertRaises(probe.BundledResolverError):
                self.capture()
        self.built = saved

    def test_valid_but_unintended_use_and_module_packets_cannot_replace_their_own_witness(self):
        value = use_data.fixture()
        value["uses"][0]["alias"] = "different"
        probe.uses.uses.decode_use_projection(module_data.encode(value), profile="fixed-fixture")
        value = module_data.fixture()
        rows = value["modules"][0]["children"]
        next(row for row in rows if row["name"] == "presentation")["name"] = "different"
        rows.sort(key=module_data.encode)
        probe.modules.modules.decode_module_projection(module_data.encode(value), profile="fixed-fixture")
        for failure in ("missing-use", "missing-module", "bad-projection"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledResolverError):
                self.capture(failure)

    def test_runtime_shape_case_argv_boolean_status_stream_and_actual_catalog_drift_refuse(self):
        original = compiler._compiler_session
        for mode in ("type", "extra", "tools", "shared-tools", "cases", "argv", "status", "stream"):
            def drift(*args, mode=mode, **kwargs):
                value = original(*args, **kwargs)
                case = "use-valid"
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

            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.BundledResolverError):
                self.capture()
        for selected in (1, 2, 7):
            count = 0

            def tools(*_a, selected=selected, **_k):
                nonlocal count
                count += 1
                payloads, identities = dict(build_data.RUNTIME), copy.deepcopy(build_data.TOOLS)
                if count == selected:
                    payloads["usr/bin/cc"] = b"inert trusted cc"
                    identities["/usr/bin/cc"] = copy.deepcopy(self.built["tools"]["/usr/bin/cc"])
                return payloads, identities

            with self.subTest(selected=selected), self.assertRaises(probe.BundledResolverError):
                self.capture(tools=tools)
        for failure in ("run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledResolverError):
                self.capture(failure)


if __name__ == "__main__":
    unittest.main()
