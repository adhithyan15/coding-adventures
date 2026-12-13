"""Owned statement witnesses cannot infer SDK effects or accept missing tags."""

from __future__ import annotations

import base64
import copy
import dataclasses
import importlib.util
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_bundled_driver_build as build_data
import test_ver35_callee_context_probe as context_data
import test_ver35_mir_statements as statement_data
import ver35_statement_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_mir_projection import encode
from test_ver35_mir_refusal import good
from test_ver35_rust_diagnostics import encode as diagnostic
from ver35_process import ToolResult

compiler = probe.compiler


def packet(name="valid", failure=None):
    nested = context_data.packet(name if name in probe.prior.ALIASES else "valid")
    if name in ("pointer", "intrinsic"):
        nested["callees"]["definitions"] = []
        nested["callees"]["mir"]["external_crates"] = []
        for body in nested["callees"]["mir"]["bodies"]:
            for block in body["blocks"]:
                if block["callee"] is not None:
                    block["callee"] = {"kind": "function-pointer", "instance": "not-resolved"}
    rows = copy.deepcopy(statement_data.fixture()["bodies"][0]["blocks"][0]["statements"])
    if name == "sdk-copy":
        for row in rows:
            if row["kind"] == "intrinsic":
                row.update(kind="nop", intrinsic=None)
    bodies = []
    for body in nested["callees"]["mir"]["bodies"]:
        blocks = []
        for block in body["blocks"]:
            selected = copy.deepcopy(rows) if not bodies and not blocks else []
            block["statement_count"] = len(selected)
            blocks.append({"index": block["index"], "statements": selected})
        bodies.append({"owner": body["owner"], "local_count": 2, "blocks": blocks})
    value = probe.statements.CONTEXT | {"context": nested, "bodies": bodies}
    if failure == "alias":
        nested["extern_projection"]["bindings"][1]["alias"] = "other"
    elif failure in ("pointer", "cast") and name == "pointer":
        for row in bodies[0]["blocks"][0]["statements"]:
            if row["rvalue"] == ("raw-ptr" if failure == "pointer" else "cast"):
                row["rvalue"] = "ref"
    elif failure == "intrinsic" and name == "intrinsic":
        for row in bodies[0]["blocks"][0]["statements"]:
            if row["intrinsic"] == "copy-non-overlapping":
                row["intrinsic"] = "assume"
    elif failure == "sdk-intrinsic" and name == "sdk-copy":
        bodies[0]["blocks"][0]["statements"][0].update(kind="intrinsic", rvalue=None, intrinsic="assume", local=None)
    elif failure == "assignment":
        for row in bodies[0]["blocks"][0]["statements"]:
            if row["kind"] == "assign":
                row.update(kind="nop", rvalue=None)
    elif failure == "rows":
        bodies[0]["blocks"][0]["statements"] = []
        nested["callees"]["mir"]["bodies"][0]["blocks"][0]["statement_count"] = 0
    elif failure == "inventory":
        nested["extern_projection"]["inventory"]["definitions"].append({"index": 10, "kind": "module", "parent": 0, "payload": {}})
    return value


class StatementDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            name = argv[argv.index("--name")+1].removeprefix(self.name+"-statement-categories-")
            if "statement-categories-"+name in compiler.STATEMENT_POSITIVES:
                values = (0, b"", b"", encode(packet(name, self.failure)))
            elif name == "type-error":
                row = good()
                if self.failure == "span":
                    row["spans"][0]["file_name"] = "/input/other.rs"
                values = (1, b"", diagnostic(row), b"")
            else:
                budget = name == "definition-budget"
                values = (6 if budget else 5, b"", b"ver35 definition budget exceeded\n" if budget else b"ver35 MIR projection unsupported\n", b"")
            return ToolResult(0, frame(*values), b"")
        value = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return value


class StatementProbeTests(unittest.TestCase):
    def setUp(self):
        fixture = build_data.BundledBuildTests()
        fixture.setUp()
        self.addCleanup(fixture.doCleanups)
        fixture.payloads |= dict(RUNTIME)
        fixture.tools = {"/"+name: build_data.identity(raw) for name, raw in fixture.payloads.items()}
        self.built = fixture.run_build()[0]
        self.arguments, self.root = dict(fixture.arguments), fixture.source.root

    def run_probe(self, failure=None, tool_bundle=None):
        fake = StatementDocker(failure)
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.builder, "build_bundled_definition_driver", return_value=self.built) as owned, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=tool_bundle or (lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS)))):
            result = probe.probe_bundled_statements(**self.arguments, docker="/trusted/docker")
        return result, fake, owned

    def test_ten_controls_bind_sources_aliases_sensitive_witnesses_and_sdk_unknowns(self):
        result, fake, owned = self.run_probe()
        self.assertEqual(len(result["runtime"]), 10)
        self.assertEqual(len(result["observations"]), 7)
        self.assertEqual(result["observations"]["std"]["policy_outcome"], "expected-known-std-refusal")
        self.assertEqual(result["observations"]["pointer"]["statements"]["context"]["callees"]["external_definition_count"], 0)
        self.assertEqual(result["observations"]["sdk-copy"]["sdk_body_effects"], "not-projected")
        self.assertEqual(result["observations"]["sdk-copy"]["statements"]["intrinsic_categories"]["copy-non-overlapping"], 0)
        for name in ("core-alias", "self-alias", "valid", "pointer", "sdk-copy", "intrinsic"):
            observed = result["observations"][name]
            self.assertEqual(observed["policy_outcome"], "baseline-satisfied-data-only")
            self.assertEqual(observed["import_policy"]["projection"], observed["statements"]["context"]["extern_projection"]["identity"])
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["native_coverage"], "not-measured")
        self.assertEqual(result["refusal"]["source_predicate"], "ver35-fixed-mir-refusal-data-v1")
        owned.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 10)
        for staged, (name, raw) in zip(fake.snapshots, probe.FIXTURES.items(), strict=True):
            self.assertEqual(staged["input/mir-fixture.rs"], raw)
            self.assertEqual(build_data.identity(staged["opt/rust/bin/ver35-bundled-definition-driver"]), result["driver"])
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_owned_source_build_role_native_stream_and_projection_drift_refuse_before_runtime(self):
        original = copy.deepcopy(self.built)
        for mode in ("schema", "kind", "instrumented", "source", "tools", "case", "argv", "driver", "projection", "stream", "status", "stdout", "missing"):
            self.built = copy.deepcopy(original)
            native = self.built["cases"][probe.builder.PRODUCTION]
            if mode == "schema":
                self.built["schema"] = "legacy"
            elif mode == "kind":
                self.built["driver_kind"] = "legacy"
            elif mode == "instrumented":
                self.built["instrumentation_request"] = "instrumented"
            elif mode == "source":
                self.built["source_bundle"]["identity"]["sha256"] = "b"*64
            elif mode == "tools":
                self.built["tools"] = {}
            elif mode == "case":
                self.built["cases"] = {}
            elif mode == "argv":
                self.built["invocations"] = {}
            elif mode == "driver":
                self.built["driver"]["sha256"] = "b"*64
            elif mode == "projection":
                native["native_projection"]["length"] = 1
            elif mode == "stream":
                native["streams"]["artifact"]["sha256"] = "b"*64
            elif mode == "status":
                native["returncode"] = False
            elif mode == "stdout":
                raw = b"unexpected"
                native["streams"]["stdout"] = build_data.identity(raw) | {"base64": base64.b64encode(raw).decode("ascii")}
            else:
                self.built = {}
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before runtime")), self.assertRaises(probe.StatementProbeError):
                self.run_probe()
        self.built = original
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.builder, "build_bundled_definition_driver", side_effect=probe.builder.BundledBuildError("private_marker")), self.assertRaises(probe.StatementProbeError):
            probe.probe_bundled_statements(**self.arguments)
        with patch.object(probe.builder, "build_bundled_definition_driver", side_effect=AssertionError("before build")), self.assertRaises(probe.StatementProbeError):
            probe.probe_bundled_statements(**(self.arguments | {"source_bundle_sha256": "invalid"}))

    def test_complete_positive_packets_then_missing_sensitive_or_context_obligations_refuse(self):
        for name, failure in (("valid", "rows"), ("valid", "assignment"), ("valid", "alias"), ("pointer", "pointer"),
                              ("pointer", "cast"), ("sdk-copy", "sdk-intrinsic"), ("intrinsic", "intrinsic")):
            probe.statements.decode_statements(encode(packet(name, failure)))
            with self.subTest(name=name, failure=failure), self.assertRaises(probe.StatementProbeError):
                self.run_probe(failure)
        for failure in ("inventory", "span", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.StatementProbeError):
                self.run_probe(failure)

    def test_disabled_or_unrelated_policy_cannot_stand_in_for_known_outcomes(self):
        normal = probe.check_core_imports(probe.statements.decode_statements(encode(packet())).context.extern_projection.canonical)
        with patch.object(probe, "check_core_imports", return_value=normal), self.assertRaises(probe.StatementProbeError):
            self.run_probe()
        with patch.object(probe, "check_core_imports", side_effect=probe.ImportPolicyError("unrelated")), self.assertRaises(probe.StatementProbeError):
            self.run_probe()

    def test_runtime_roles_argv_catalog_subset_case_metadata_and_source_refusal_are_rechecked(self):
        original = compiler._compiler_session
        for mode in ("root", "tools", "subset", "catalog", "cases", "argv", "case-extra", "span"):
            count = 0

            def drift(*args, mode=mode, **kwargs):
                nonlocal count
                value = original(*args, **kwargs)
                case = args[2][0]
                count += 1
                if mode == "root":
                    return None
                if mode == "tools":
                    value["tools"] = {}
                elif mode == "subset":
                    next(iter(value["tools"].values()))["sha256"] = "b"*64
                elif mode == "catalog" and count == 2:
                    # Still a valid build subset, but not the same complete
                    # selected runtime catalog as the first owned fixture.
                    value["tools"]["/usr/bin/cc"] = copy.deepcopy(self.built["tools"]["/usr/bin/cc"])
                elif mode == "cases":
                    value["cases"] = {}
                elif mode == "argv":
                    value["invocations"] = {}
                elif mode == "case-extra":
                    value["cases"][case]["invented"] = True
                elif mode == "span" and case.endswith("type-error"):
                    row = good()
                    row["spans"][0]["file_name"] = "/input/other.rs"
                    raw = diagnostic(row)
                    value["cases"][case]["streams"]["stderr"] = build_data.identity(raw) | {"base64": base64.b64encode(raw).decode("ascii")}
                return value
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.StatementProbeError):
                self.run_probe()
        count = 0

        def selected(*_args, **_kwargs):
            nonlocal count
            count += 1
            payloads, tools = dict(RUNTIME), copy.deepcopy(TOOLS)
            if count == 2:
                payloads["usr/bin/cc"] = b"inert trusted cc"
                tools["/usr/bin/cc"] = copy.deepcopy(self.built["tools"]["/usr/bin/cc"])
            return payloads, tools

        # Both actual staged catalogs independently satisfy the build subset;
        # changing the selected authority between fixtures still refuses.
        with self.assertRaisesRegex(probe.StatementProbeError, "tool catalogs differ"):
            self.run_probe(tool_bundle=selected)

    def test_closed_status_modes_feature_scope_and_no_public_override(self):
        self.assertEqual(len(compiler.STATEMENT_RUNS), 10)
        for case in compiler.STATEMENT_RUNS:
            self.assertEqual(compiler._profile_argv(case), ("/opt/rust/bin/ver35-bundled-definition-driver", "statement-categories-fixture"))
            self.assertEqual("RUSTC_BOOTSTRAP=1" in compiler._script(case), case == "statement-categories-intrinsic")
            with self.assertRaises(compiler.CompilerError):
                compiler._rustc_argv(case)
            for mode in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage", "callee-coverage"):
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture=mode)
        for case, values in (("statement-categories-valid", (0, b"", b"", encode(packet()))),
                             ("statement-categories-type-error", (1, b"", diagnostic(good()), b"")),
                             ("statement-categories-unsupported", (5, b"", b"ver35 MIR projection unsupported\n", b"")),
                             ("statement-categories-definition-budget", (6, b"", b"ver35 definition budget exceeded\n", b""))):
            compiler._case(case, values)
            for slot, wrong in ((0, True), (1, b"unexpected"), (2, b"unrelated"), (3, b"invalid")):
                changed = list(values)
                changed[slot] = wrong
                with self.assertRaises(compiler.CompilerError):
                    compiler._case(case, changed)
        with self.assertRaises(TypeError):
            probe.probe_bundled_statements(**self.arguments, source_override=b"other")

    def test_pure_refusal_wrapper_retains_frozen_source_predicate_without_backend(self):
        name = "ver35_statement_refusal_pure_test"
        spec = importlib.util.spec_from_file_location(name, probe.refusal.__file__)
        module = importlib.util.module_from_spec(spec)
        sys.modules[name] = module
        self.addCleanup(sys.modules.pop, name, None)
        payload = diagnostic(good())
        with patch("builtins.open", side_effect=AssertionError("no file")), patch("pathlib.Path.resolve", side_effect=AssertionError("no resolution")), patch(
            "os.open", side_effect=AssertionError("no file")
        ), patch("subprocess.Popen", side_effect=AssertionError("no process")):
            spec.loader.exec_module(module)
            value = module.require_statement_type_error(payload)
        self.assertEqual(value.describe()["source_predicate"], "ver35-fixed-mir-refusal-data-v1")
        self.assertEqual(value.describe()["eligibility"], "not-evaluated")
        with self.assertRaises(dataclasses.FrozenInstanceError):
            value.start = 0
        with self.assertRaises(module.StatementRefusalError) as error:
            module.require_statement_type_error(b"private_marker")
        self.assertNotIn("private_marker", str(error.exception))


if __name__ == "__main__":
    unittest.main()
