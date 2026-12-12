"""Fixed native use controls must preserve identities and explicit unknowns."""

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
import test_ver35_extern_projection as data
import test_ver35_loader_probe as loader_tests
import test_ver35_use_projection as uses
import ver35_use_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from ver35_process import ToolResult


def fixture(case="valid"):
    value = uses.fixture()
    inventory = value["extern_projection"]["inventory"]["definitions"]
    inventory[:] = inventory[:1]
    value["extern_projection"].update(bindings=[], external_crates=[{"index": 1, "name": "core", "stable_crate_id": "1" * 16}])
    for kind in ("struct", "constructor", "const", "function"):
        index = len(inventory)
        payload = {"owner": "struct", "form": "function"} if kind == "constructor" else {}
        inventory.append({"index": index, "kind": kind, "parent": 0, "payload": payload})
    rows = []
    def add(alias, kind="single", **resolutions):
        index = len(inventory)
        inventory.append({"index": index, "kind": "use", "parent": 0, "payload": {}})
        rows.append({"definition": index, "kind": kind, "alias": alias,
                     "namespaces": {key: resolutions.get(key, uses.resolution()) for key in probe.uses.NAMESPACES}})
    add("presentation", type=uses.resolution("external", 1, 100, "module"))
    add("Both", type=uses.resolution("local", 0, 1, "struct"), value=uses.resolution("local", 0, 2, "constructor"))
    add(None, "glob", **{key: uses.resolution("unknown") for key in probe.uses.NAMESPACES})
    add(None, "nested", **{key: uses.resolution("unknown") for key in probe.uses.NAMESPACES})
    add("magic", value=uses.resolution("local", 0, 3, "const"))
    add("value_alias", value=uses.resolution("local", 0, 4, "function"))
    add(None, "glob", type=uses.resolution("local", 0, 0, "module"))
    add("build_name", macro=uses.resolution("external", 1, 101, "macro"))
    if case == "std":
        value["extern_projection"]["external_crates"].append({"index": 2, "name": "std", "stable_crate_id": "2" * 16})
        add("pretend_pure", type=uses.resolution("external", 2, 100, "module"))
    if case == "unknown":
        add("Byte", type=uses.resolution("unknown"))
    value["uses"] = rows
    return value


def diagnostic(code="E0308", level="error", *, child=False):
    record = {"$message_type": "diagnostic", "message": "inert", "code": {"code": code, "explanation": None},
              "level": level, "spans": [], "children": [], "rendered": "error[E0308]"}
    if child:
        nested = dict(record)
        del nested["$message_type"]
        record.update(code=None, children=[nested])
    return json.dumps(record).encode() + b"\n"


class UseDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name") + 1].removeprefix(self.name + "-use-")
            if case == "unsupported":
                output = frame(12, stderr=probe.UNSUPPORTED, artifact=b"")
            elif case == "budget":
                output = frame(13, stderr=probe.BUDGET, artifact=b"")
            elif case == "type-error":
                output = frame(1, stderr=diagnostic(), artifact=b"")
            else:
                value = fixture(case)
                if self.failure == "bytes":
                    value["uses"][0]["namespaces"]["type"]["crate"] = 999
                elif self.failure == "missing":
                    value["uses"][0]["alias"] = "different"
                output = frame(0, artifact=data.encode(value))
            return ToolResult(0, output, b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class UseProbeTests(unittest.TestCase):
    def setUp(self):
        loader = loader_tests.LoaderProbeTests("test_all_seven_fixed_sources_and_passed_driver_reach_isolated_roots")
        loader.setUp()
        self.addCleanup(loader.doCleanups)
        self.arguments = loader.arguments
        self.fixed = {"premises": loader.fixed, "driver": dict(loader.fixed["driver"])}

    def capture(self, failure=None, fixed=None, premise=None):
        fake = UseDocker(failure)
        with patch.object(probe.prior, "probe_source_loader", return_value=self.fixed if fixed is None else fixed,
                          side_effect=premise) as passed, patch.object(probe.compiler, "run_trusted_tool", fake), patch.object(
            probe.compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))
        ):
            result = probe.probe_use_driver(**self.arguments, docker="/trusted/docker")
        return result, fake, passed

    def test_closed_fixed_roots_use_exact_prior_native_and_tool_bytes(self):
        result, fake, passed = self.capture()
        self.assertEqual(len(fake.snapshots), 6)
        self.assertEqual(list(result["runtime"]), list(probe.FIXTURES))
        self.assertEqual(result["projections"]["unknown"]["unknown_namespace_count"], 7)
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        for (case, source), staged in zip(probe.FIXTURES.items(), fake.snapshots, strict=True):
            self.assertEqual(staged["input/use-fixture.rs"], source)
            self.assertEqual(probe.compiler._profile_argv("use-" + case), ("/opt/rust/bin/ver35-definition-driver", "use-fixture"))
            self.assertNotIn("RUSTC_BOOTSTRAP", probe.compiler._script("use-" + case))
        passed.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        with self.assertRaises(TypeError):
            probe.probe_use_driver(**self.arguments, source_override=b"other")

    def test_alias_namespace_target_kind_crate_and_unknown_obligations_are_distinct(self):
        for case in ("valid", "std", "unknown"):
            probe._obligations(probe.uses.decode_use_projection(data.encode(fixture(case)), profile="fixed-fixture"), case)
        for alias, namespace in (("presentation", "type"), ("Both", "type"), ("Both", "value"),
                                 ("magic", "value"), ("value_alias", "value"), ("build_name", "macro")):
            value = fixture()
            row = next(row for row in value["uses"] if row["alias"] == alias)
            row["namespaces"][namespace] = uses.resolution("unknown")
            with self.subTest(alias=alias, namespace=namespace), self.assertRaises(probe.UseProbeError):
                probe._obligations(probe.uses.decode_use_projection(data.encode(value), profile="fixed-fixture"), "valid")
        for case, mutate in (("valid", lambda v: v["uses"][3].update(kind="glob")),
                             ("valid", lambda v: v["uses"][-2].update(kind="nested", namespaces={key: uses.resolution() for key in probe.uses.NAMESPACES})),
                             ("valid", lambda v: v["uses"][2]["namespaces"].update(type=uses.resolution("external", 1, 111, "module"))),
                             ("std", lambda v: v["extern_projection"]["external_crates"][1].update(name="core")),
                             ("unknown", lambda v: v["uses"][-1]["namespaces"].update(type=uses.resolution("external", 1, 999, "type_alias")))):
            value = fixture(case)
            mutate(value)
            with self.assertRaises(probe.UseProbeError):
                probe._obligations(probe.uses.decode_use_projection(data.encode(value), profile="fixed-fixture"), case)
        value = fixture()
        value["uses"][0]["alias"] = "Both"
        with self.assertRaises(probe.UseProbeError):
            probe._obligations(probe.uses.decode_use_projection(data.encode(value), profile="fixed-fixture"), "valid")
        value = fixture("unknown")
        value["uses"][-1]["namespaces"].update(type=uses.resolution("external", 1, 999, "type_alias"),
                                               macro=uses.resolution("unknown"))
        with self.assertRaises(probe.UseProbeError):
            probe._obligations(probe.uses.decode_use_projection(data.encode(value), profile="fixed-fixture"), "unknown")

    def test_premise_native_stream_tool_runtime_cleanup_and_correspondence_refusals(self):
        for failure in ("bytes", "missing", "run", "framing", "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.UseProbeError):
                self.capture(failure)
        changed = copy.deepcopy(self.fixed)
        changed["driver"]["sha256"] = "0" * 64
        with self.assertRaises(probe.UseProbeError):
            self.capture(fixed=changed)
        with self.assertRaises(probe.UseProbeError):
            self.capture(premise=probe.prior.LoaderProbeError("fixed refusal"))
        session = probe.compiler._compiler_session
        for part in ("stream", "tools"):
            def drifted(*args, part=part, **kwargs):
                result = session(*args, **kwargs)
                if part == "stream":
                    result["cases"][args[2][0]]["streams"]["artifact"]["sha256"] = "0" * 64
                else:
                    result["tools"]["unexpected"] = True
                return result
            with patch.object(probe.compiler, "_compiler_session", side_effect=drifted), self.assertRaises(probe.UseProbeError):
                self.capture()

    def test_transport_refusals_are_exact_and_type_error_requires_actual_root_code(self):
        for case in probe.FIXTURES:
            for wrong in ((139, b"", b"error", b"{}\n"), (0, b"extra", b"", b"{}\n"),
                          (1, b"", b"error[E0308]", b""), (12, b"", probe.UNSUPPORTED, b"extra")):
                with self.assertRaises(probe.compiler.CompilerError):
                    probe.compiler._case("use-" + case, wrong)
        for stderr in (diagnostic("E0433"), diagnostic(level="warning"), diagnostic(child=True)):
            with self.assertRaises(probe.compiler.CompilerError):
                probe.compiler._case("use-type-error", (1, b"", stderr, b""))
        probe.compiler._case("use-type-error", (1, b"", diagnostic(), b""))
        probe.compiler._case("use-budget", (13, b"", probe.BUDGET, b""))
        probe.compiler._case("use-unsupported", (12, b"", probe.UNSUPPORTED, b""))
        with self.assertRaises(probe.compiler.CompilerError):
            probe.compiler._rustc_argv("use-valid")

    def test_cli_fixed_partial_states_and_entry_point(self):
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), str(value))]
        output = io.StringIO()
        with patch.object(probe, "probe_use_driver", side_effect=probe.UseProbeError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(probe.main(args), 1)
        self.assertEqual(json.loads(output.getvalue())["eligibility"], "not-evaluated")
        with patch.object(probe, "probe_use_driver", return_value={}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(probe.main(args), 0)
        with patch.object(sys, "argv", [probe.__file__, *args]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(probe.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
