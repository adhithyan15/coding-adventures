"""One owned context must preserve unknowns and catch disabled import policy."""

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
import test_ver35_resolver_callee_probe as prior_entry
import ver35_callee_context_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_mir_callees import fixture as callee_fixture
from test_ver35_mir_projection import encode
from test_ver35_mir_refusal import good
from test_ver35_rust_diagnostics import encode as diagnostic
from ver35_process import ToolResult

compiler = probe.compiler


def packet(name="valid"):
    # A synthetic single-context inventory, not joined live observations.
    callee = callee_fixture("installed-codec")
    snapshot = callee["mir"]
    snapshot["inventory"]["definitions"][6]["kind"] = "const"
    snapshot["bodies"][0]["blocks"][7]["callee"] = {"kind": "function-pointer", "instance": "not-resolved"}
    for body in snapshot["bodies"]:
        for block in body["blocks"]:
            if block["callee"] is not None and block["callee"].get("crate", 0) > 0:
                block["callee"]["crate"] = 1
    snapshot["external_crates"] = [{"index": 1, "stable_crate_id": "1"*16}]
    for row in callee["definitions"]:
        row.update(crate=1, stable_crate_id="1"*16)
    callee["definitions"].sort(key=lambda row: (row["crate"], row["index"]))
    rows = snapshot["inventory"]["definitions"]
    for kind in ("extern_crate", "extern_crate", "use"):
        rows.append({"index": len(rows), "kind": kind, "parent": 0, "payload": {}})
    crates = [{"index": 1, "name": "core", "stable_crate_id": "1"*16},
              {"index": 2, "name": "compiler_builtins", "stable_crate_id": "2"*16}]
    declared, alias = probe.ALIASES[name]
    if name == "std":
        crates.append({"index": 3, "name": "std", "stable_crate_id": "3"*16})
    intended = {"definition": 8, "declared_name": declared, "alias": alias,
                "kind": "local-self" if name == "self-alias" else "external", "crate": 0 if name == "self-alias" else 3 if name == "std" else 1}
    imports = probe.context.externs.CONTEXT | {"profile": "core-alloc-v1", "crate_name": "wasm_leb128",
        "inventory": copy.deepcopy(snapshot["inventory"]), "external_crates": crates, "bindings": [
            {"definition": 7, "kind": "external", "declared_name": "core", "alias": "core", "crate": 1}, intended]}
    return probe.context.CONTEXT | {"callees": callee, "extern_projection": imports}


class ContextDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            name = argv[argv.index("--name")+1].removeprefix(self.name+"-callee-context-")
            if name in probe.ALIASES:
                value = packet(name)
                if self.failure == "alias":
                    value["extern_projection"]["bindings"][1]["alias"] = "other"
                elif self.failure == "implicit":
                    value["extern_projection"]["bindings"][0]["alias"] = "other"
                elif self.failure == "resolved":
                    value["extern_projection"]["bindings"][1]["crate"] = 2
                elif self.failure == "obligations":
                    value["callees"]["mir"]["bodies"][0]["blocks"][7]["callee"] = {
                        "kind": "definition", "crate": 0, "index": 1, "generic_arguments": "not-projected", "instance": "not-resolved"}
                elif self.failure == "empty":
                    value["callees"]["definitions"] = []
                    value["callees"]["mir"]["external_crates"] = []
                    for body in value["callees"]["mir"]["bodies"]:
                        for block in body["blocks"]:
                            if block["callee"] is not None:
                                block["callee"] = {"kind": "function-pointer", "instance": "not-resolved"}
                    probe.context.decode_context(encode(value))
                elif self.failure == "declarations":
                    rows = value["callees"]["mir"]["inventory"]["definitions"]
                    rows.append({"index": len(rows), "kind": "extern_crate", "parent": 0, "payload": {}})
                    value["extern_projection"]["inventory"] = copy.deepcopy(value["callees"]["mir"]["inventory"])
                    value["extern_projection"]["bindings"].append({"definition": rows[-1]["index"], "kind": "external",
                                                                "declared_name": "core", "alias": "other_core", "crate": 1})
                    probe.context.decode_context(encode(value))
                elif self.failure == "std-reference" and name == "std":
                    snapshot = value["callees"]["mir"]
                    blocks = snapshot["bodies"][0]["blocks"]
                    blocks.append({"index": len(blocks), "statement_count": 0, "terminator": "call", "successors": [0],
                                   "callee": {"kind": "definition", "crate": 3, "index": 77,
                                              "generic_arguments": "not-projected", "instance": "not-resolved"}})
                    snapshot["external_crates"].append({"index": 3, "stable_crate_id": "3"*16})
                    value["callees"]["definitions"].append({"crate": 3, "index": 77, "definition_kind": "function",
                                                          "stable_crate_id": "3"*16, "local_path_hash": "3"*16})
                    probe.context.decode_context(encode(value))
                elif self.failure == "inventory":
                    rows = value["extern_projection"]["inventory"]["definitions"]
                    rows.append({"index": len(rows), "kind": "module", "parent": 0, "payload": {}})
                values = (0, b"", b"", encode(value))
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


class CalleeContextProbeTests(unittest.TestCase):
    def setUp(self):
        fixture = prior_entry.ResolverCalleeTests()
        fixture.setUp()
        self.fixed = fixture.run_probe()[0]
        probe.prior._views(self.fixed["resolver_fixtures"])[-2]["fixtures"] = {name: probe._identity(raw) for name, raw in probe.ORIGINAL_MIR.items()}
        self.arguments = dict(fixture.arguments)

    def run_probe(self, failure=None):
        fake = ContextDocker(failure)
        with patch.object(probe.prior, "probe_resolver_callees", return_value=self.fixed) as owned, patch.object(
            compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))
        ), patch.object(compiler, "run_trusted_tool", fake):
            result = probe.probe_callee_context(**self.arguments, docker="/trusted/docker")
        return result, fake, owned

    def test_seven_fixed_roots_own_each_alias_policy_and_preserve_unknowns(self):
        result, fake, owned = self.run_probe()
        owned.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 7)
        for snapshot, raw in zip(fake.snapshots, probe.FIXTURES.values(), strict=True):
            self.assertEqual(snapshot["input/mir-fixture.rs"], raw)
        for name, value in result["contexts"].items():
            self.assertEqual(value["policy_outcome"], "expected-known-std-refusal" if name == "std" else "baseline-satisfied-data-only")
            self.assertEqual(value["context"]["callees"]["unresolved_function_pointers"], 1)
            self.assertEqual(value["context"]["callees"]["unavailable_function_count"], 1)
        self.assertEqual(result["refusal"]["case"], "callee-context-type-error")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_ten_native_ids_source_roles_and_original_four_source_ids_are_bound(self):
        original = copy.deepcopy(self.fixed)
        for index in range(10):
            self.fixed = copy.deepcopy(original)
            (self.fixed, *probe.prior._views(self.fixed["resolver_fixtures"]))[index]["driver"]["sha256"] = "b"*64
            with self.subTest(index=index), self.assertRaises(probe.ContextProbeError):
                self.run_probe()
        for mode in ("schema", "cases", "source", "build", "projection", "fixture", "missing"):
            self.fixed = copy.deepcopy(original)
            views = probe.prior._views(self.fixed["resolver_fixtures"])
            built = views[-1]["build"]
            if mode == "schema":
                self.fixed["schema"] = "other"
            elif mode == "cases":
                self.fixed["runtime"] = {}
            elif mode == "source":
                built["source"]["sha256"] = "b"*64
            elif mode == "build":
                built["schema"] = "other"
            elif mode == "projection":
                built["cases"]["trusted-definition-driver-build"]["native_projection"]["length"] = 1
            elif mode == "fixture":
                views[-2]["fixtures"]["valid"]["sha256"] = "b"*64
            else:
                self.fixed = {}
            with self.subTest(mode=mode), self.assertRaises(probe.ContextProbeError):
                self.run_probe()

    def test_fourteen_catalogs_must_agree_and_new_runtime_catalog_is_rechecked(self):
        views = probe.prior._views(self.fixed["resolver_fixtures"])
        runs = [view["runtime"]["valid"] for view in views[2:]]+list(views[0]["runtime"].values())+list(self.fixed["runtime"].values())
        self.assertEqual(len(runs), 14)
        for run in runs:
            saved = run["tools"]
            run["tools"] = {}
            with patch.object(compiler, "_compiler_session", side_effect=AssertionError("before runtime")), self.assertRaises(probe.ContextProbeError):
                self.run_probe()
            run["tools"] = saved
        original = compiler._compiler_session

        def drift(*args, **kwargs):
            value = original(*args, **kwargs)
            value["tools"] = {}
            return value

        with patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.ContextProbeError):
            self.run_probe()

    def test_alias_body_context_source_and_original_lifecycle_refusals_are_not_policy_success(self):
        for failure in ("alias", "implicit", "resolved", "obligations", "empty", "declarations", "std-reference", "inventory", "span", "run", "framing",
                        "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.ContextProbeError):
                self.run_probe(failure)
        with patch.object(probe.prior, "probe_resolver_callees", side_effect=probe.prior.ResolverCalleeError("fixed")), self.assertRaises(probe.ContextProbeError):
            probe.probe_callee_context(**self.arguments)

    def test_disabled_policy_and_unrelated_policy_failure_cannot_pass_controls(self):
        normal = probe.check_core_imports(probe.context.decode_context(encode(packet())).extern_projection.canonical)
        with patch.object(probe, "check_core_imports", return_value=normal), self.assertRaises(probe.ContextProbeError):
            self.run_probe()
        with patch.object(probe, "check_core_imports", side_effect=probe.ImportPolicyError("unrelated")), self.assertRaises(probe.ContextProbeError):
            self.run_probe()

    def test_artifact_and_source_predicate_are_rechecked_after_transport(self):
        original = compiler._compiler_session
        for mode in ("artifact", "source"):
            def drift(*args, mode=mode, **kwargs):
                result = original(*args, **kwargs)
                case = args[2][0]
                if mode == "artifact" and case == "callee-context-valid":
                    value = packet()
                    value["extern_projection"]["external_crates"][0]["stable_crate_id"] = "9"*16
                    raw, stream = encode(value), "artifact"
                elif mode == "source" and case == "callee-context-type-error":
                    value = good()
                    value["spans"][0]["file_name"] = "/input/other.rs"
                    raw, stream = diagnostic(value), "stderr"
                else:
                    return result
                result["cases"][case]["streams"][stream] = probe._identity(raw) | {"base64": base64.b64encode(raw).decode("ascii")}
                return result
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.ContextProbeError):
                self.run_probe()

    def test_pure_refusal_wrapper_import_and_fixed_errors_acquire_no_backend(self):
        name = "ver35_context_refusal_pure_test"
        spec = importlib.util.spec_from_file_location(name, probe.refusal.__file__)
        module = importlib.util.module_from_spec(spec)
        sys.modules[name] = module
        self.addCleanup(sys.modules.pop, name, None)
        payload = diagnostic(good())
        with patch("builtins.open", side_effect=AssertionError("no file")), patch(
            "pathlib.Path.resolve", side_effect=AssertionError("no resolution")
        ), patch("os.open", side_effect=AssertionError("no file")), patch("subprocess.Popen", side_effect=AssertionError("no process")):
            spec.loader.exec_module(module)
            self.assertEqual(module.require_context_type_error(payload).describe()["eligibility"], "not-evaluated")
        with self.assertRaises(probe.refusal.ContextRefusalError) as error:
            probe.refusal.require_context_type_error(b"private_marker")
        self.assertNotIn("private_marker", str(error.exception))

    def test_closed_modes_and_exact_status_output_and_source_data(self):
        for case in compiler.CALLEE_CONTEXT_RUNS | {compiler.CALLEE_CONTEXT_INSTALLED_CASE}:
            self.assertEqual(compiler._profile_argv(case)[1], "callee-context-installed" if case.endswith("installed") else "callee-context-fixture")
            with self.assertRaises(compiler.CompilerError):
                compiler._rustc_argv(case)
            for mode in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage", "callee-coverage"):
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture=mode)
        for case, values in (("callee-context-valid", (0, b"", b"", encode(packet()))),
                ("callee-context-installed", (0, b"", b"", encode(packet()))),
                ("callee-context-type-error", (1, b"", diagnostic(good()), b"")),
                ("callee-context-unsupported", (5, b"", b"ver35 MIR projection unsupported\n", b"")),
                ("callee-context-definition-budget", (6, b"", b"ver35 definition budget exceeded\n", b""))):
            compiler._case(case, values)
            for slot, wrong in ((0, 139), (1, b"unexpected"), (2, b"unrelated"), (3, b"invalid")):
                changed = list(values)
                changed[slot] = wrong
                with self.subTest(case=case, slot=slot), self.assertRaises(compiler.CompilerError):
                    compiler._case(case, changed)
        value = probe.refusal.require_context_type_error(diagnostic(good()))
        self.assertEqual(value.describe()["producer_origin"], "not-authenticated")
        self.assertEqual(value.describe()["source_predicate"], "ver35-fixed-mir-refusal-data-v1")
        with self.assertRaises(dataclasses.FrozenInstanceError):
            value.start = 0
        with self.assertRaises(TypeError):
            probe.probe_callee_context(**self.arguments, source_override=b"other")


if __name__ == "__main__":
    unittest.main()
