"""Fixed native module observations remain partial, not closure receipts."""

import contextlib
import copy
import io
import json
import runpy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_module_projection as data
import test_ver35_use_probe as prior
import ver35_module_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_extern_projection import encode
from test_ver35_use_projection import resolution
from ver35_process import ToolResult


def fixture(case="valid"):
    value = data.fixture()
    inventory = value["use_projection"]["extern_projection"]["inventory"]["definitions"]
    for kind, payload in (("module", {}), ("struct", {}), ("constructor", {"owner": "struct", "form": "function"}), ("const", {})):
        inventory.append({"index": len(inventory), "kind": kind, "parent": 0, "payload": payload})
    child = data.child
    rows = [child("presentation", "type", resolution("external", 1, 100, "module")),
            child("Both", "type", resolution("local", 0, 8, "struct")),
            child("Both", "value", resolution("local", 0, 9, "constructor")),
            child("build_name", "macro", resolution("external", 1, 101, "macro")),
            child("local", "type", resolution("local", 0, 7, "module")),
            child("Byte", "type", resolution("unknown")), child("value_alias"),
            child("MAGIC", "value", resolution("local", 0, 10, "const")),
            child("core", "type", resolution("external", 1, 0, "module"))]
    rows[-3]["reexports"] = [{"kind": "single", "target": resolution("local", 0, 5, "use")}]
    rows[-2]["reexports"] = [{"kind": "glob", "target": resolution("local", 0, 5, "use")}]
    rows[-1]["reexports"] = [{"kind": "extern-crate", "target": resolution("local", 0, 4, "extern_crate")}]
    root = value["modules"][0]
    root.update(ambiguities=[], children=rows)
    value["modules"].append(copy.deepcopy(root) | {"definition": 7, "children": []})
    if case == "std":
        rows.append(child("pretend_pure", "type", resolution("external", 2, 100, "module")))
    if case == "ambiguous":
        for kind in ("module", "module", "function", "function"):
            inventory.append({"index": len(inventory), "kind": kind, "parent": 0, "payload": {}})
        value["modules"].extend(copy.deepcopy(root) | {"definition": index, "children": []} for index in (11, 12))
        root["ambiguities"] = [{"main": child("collision", "value", resolution("local", 0, 13, "function")),
                               "second": child("collision", "value", resolution("local", 0, 14, "function"))}]
    root["children"].sort(key=encode)
    return value


class ModuleDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name") + 1].removeprefix(self.name + "-module-")
            if case == "unsupported":
                output = frame(14, stderr=probe.UNSUPPORTED, artifact=b"")
            elif case == "budget":
                output = frame(15, stderr=probe.BUDGET, artifact=b"")
            elif case == "type-error":
                output = frame(1, stderr=prior.diagnostic(), artifact=b"")
            else:
                value = fixture(case)
                if self.failure == "bytes":
                    value["modules"][0]["children"][0]["resolution"]["crate"] = 999
                elif self.failure == "missing":
                    row = next(row for row in value["modules"][0]["children"] if row["name"] == "presentation")
                    row["name"] = "different"
                    value["modules"][0]["children"].sort(key=encode)
                output = frame(0, artifact=encode(value))
            return ToolResult(0, output, b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class ModuleProbeTests(unittest.TestCase):
    def setUp(self):
        controls = prior.UseProbeTests("test_closed_fixed_roots_use_exact_prior_native_and_tool_bytes")
        controls.setUp()
        self.addCleanup(controls.doCleanups)
        self.arguments = controls.arguments
        self.fixed = {"premises": controls.fixed, "driver": dict(controls.fixed["driver"]),
                      "runtime": {"valid": {"tools": copy.deepcopy(TOOLS)}}}

    def capture(self, failure=None, fixed=None, premise=None):
        fake = ModuleDocker(failure)
        with patch.object(probe.prior, "probe_use_driver", return_value=self.fixed if fixed is None else fixed,
                          side_effect=premise) as passed, patch.object(probe.compiler, "run_trusted_tool", fake), patch.object(
            probe.compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))
        ):
            result = probe.probe_module_driver(**self.arguments, docker="/trusted/docker")
        return result, fake, passed

    def test_six_fixed_roots_reuse_exact_native_and_full_tools_without_source_override(self):
        result, fake, passed = self.capture()
        self.assertEqual(len(fake.snapshots), 6)
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(result["projections"]["ambiguous"]["ambiguity_count"], 1)
        for (case, source), staged in zip(probe.FIXTURES.items(), fake.snapshots, strict=True):
            self.assertEqual(staged["input/module-fixture.rs"], source)
            self.assertEqual(probe.compiler._profile_argv("module-" + case),
                             ("/opt/rust/bin/ver35-definition-driver", "module-fixture"))
        passed.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        with self.assertRaises(TypeError):
            probe.probe_module_driver(**self.arguments, source_override=b"other")

    def test_intended_namespaces_private_module_reexports_primitive_and_ambiguity_refusals(self):
        for case in ("valid", "std", "ambiguous"):
            probe._obligations(probe.modules.decode_module_projection(encode(fixture(case)), profile="fixed-fixture"), case)
        for change in ("tuple", "core", "macro", "private", "primitive", "chain", "std", "ambiguous", "missing-table"):
            case = change if change in ("std", "ambiguous") else "valid"
            value = fixture(case)
            root = value["modules"][0]
            rows = {(row["name"], row["namespace"]): row for row in root["children"]}
            if change == "tuple":
                rows["Both", "type"]["resolution"] = resolution("unknown")
            elif change == "core":
                rows["presentation", "type"]["resolution"]["crate"] = 2
            elif change == "macro":
                rows["build_name", "macro"]["resolution"] = resolution("unknown")
            elif change == "private":
                rows["local", "type"]["visibility"] = {"kind": "public", "module": None}
            elif change == "primitive":
                rows["Byte", "type"]["resolution"] = resolution("external", 1, 200, "type_alias")
            elif change == "chain":
                rows["MAGIC", "value"]["reexports"] = []
            elif change == "std":
                rows["pretend_pure", "type"]["resolution"]["crate"] = 1
            elif change == "ambiguous":
                root["ambiguities"] = []
            else:
                root.update(children=[], children_present=False)
            root["children"].sort(key=encode)
            with self.subTest(change=change), self.assertRaises(probe.ModuleProbeError):
                probe._obligations(probe.modules.decode_module_projection(encode(value), profile="fixed-fixture"), case)

    def test_complete_native_premise_stream_tool_runtime_cleanup_and_correspondence_refusals(self):
        for failure in ("bytes", "missing", "run", "framing", "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.ModuleProbeError):
                self.capture(failure)
        for path in (("driver",), ("premises", "driver")):
            changed = copy.deepcopy(self.fixed)
            target = changed
            for key in path:
                target = target[key]
            target["sha256"] = "0" * 64
            with self.assertRaises(probe.ModuleProbeError):
                self.capture(fixed=changed)
        with self.assertRaises(probe.ModuleProbeError):
            self.capture(premise=probe.prior.UseProbeError("fixed refusal"))
        session = probe.compiler._compiler_session
        for part in ("stream", "tools"):
            def drifted(*args, part=part, **kwargs):
                result = session(*args, **kwargs)
                if part == "stream":
                    result["cases"][args[2][0]]["streams"]["artifact"]["sha256"] = "0" * 64
                else:
                    result["tools"]["unexpected"] = True
                return result
            with patch.object(probe.compiler, "_compiler_session", side_effect=drifted), self.assertRaises(probe.ModuleProbeError):
                self.capture()

    def test_transport_exact_statuses_and_actual_structured_root_type_error(self):
        for case in probe.FIXTURES:
            for wrong in ((139, b"", b"error", b"{}\n"), (0, b"extra", b"", b"{}\n"),
                          (1, b"", b"error[E0308]", b""), (14, b"", probe.UNSUPPORTED, b"extra")):
                with self.assertRaises(probe.compiler.CompilerError):
                    probe.compiler._case("module-" + case, wrong)
        for stderr in (prior.diagnostic("E0433"), prior.diagnostic(level="warning"), prior.diagnostic(child=True)):
            with self.assertRaises(probe.compiler.CompilerError):
                probe.compiler._case("module-type-error", (1, b"", stderr, b""))
        probe.compiler._case("module-type-error", (1, b"", prior.diagnostic(), b""))
        probe.compiler._case("module-unsupported", (14, b"", probe.UNSUPPORTED, b""))
        probe.compiler._case("module-budget", (15, b"", probe.BUDGET, b""))
        with self.assertRaises(probe.compiler.CompilerError):
            probe.compiler._rustc_argv("module-valid")

    def test_fixed_cli_partial_states_and_entry_point(self):
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), str(value))]
        output = io.StringIO()
        with patch.object(probe, "probe_module_driver", side_effect=probe.ModuleProbeError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(probe.main(args), 1)
        self.assertEqual(json.loads(output.getvalue())["eligibility"], "not-evaluated")
        with patch.object(probe, "probe_module_driver", return_value={}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(probe.main(args), 0)
        with patch.object(sys, "argv", [probe.__file__, *args]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(probe.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
