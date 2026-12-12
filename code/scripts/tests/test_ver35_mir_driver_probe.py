"""Fixed native MIR composition remains partial unauthenticated structure."""

from __future__ import annotations

import contextlib
import copy
import hashlib
import io
import json
import runpy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_mir_projection as fixtures
import ver35_mir_driver_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from ver35_process import ToolResult

compiler = probe.compiler


def projection():
    value = fixtures.fixture()
    rows = value["inventory"]["definitions"]
    for kind in ("associated_function", "associated_function", "associated_function", "const"):
        rows.append({"index": len(rows), "kind": kind, "parent": 0, "payload": {}})
    for owner in (7, 8):
        value["bodies"].append({"owner": owner, "blocks": [{"index": 0, "statement_count": 0,
                                  "terminator": "return", "successors": [], "callee": None}]})
    blocks = value["bodies"][0]["blocks"]
    blocks.append({"index": len(blocks), "statement_count": 0, "terminator": "call", "successors": [],
                   "callee": {"kind": "function-pointer", "instance": "not-resolved"}})
    value["unavailable_functions"] = [3, 9]
    value["unprojected_mir_keys"] = [4, 6, 10]
    return fixtures.encode(value)


class MirDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "export-status", "framing"):
            self.calls.append((argv, kwargs))
            name = argv[argv.index("--name") + 1]
            if name.endswith("typed-mir-valid"):
                output = frame(artifact=b"{}\n" if self.failure == "projection" else projection())
            elif name.endswith("typed-mir-unsupported"):
                output = frame(5, stderr=b"wrong" if self.failure == "control" else probe.UNSUPPORTED, artifact=b"")
            elif name.endswith("typed-mir-definition-budget"):
                output = frame(6, stderr=b"wrong" if self.failure == "budget-control" else probe.DEFINITION_BUDGET, artifact=b"")
            else:
                output = frame(1, stderr=b"error[E0308]: deliberate mismatch", artifact=b"")
            return ToolResult(0, output, b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class MirDriverTests(unittest.TestCase):
    def setUp(self):
        self.arguments = {"toolchain": "/trusted", "metadata_pins": "/pins", "support_pins": "/support", "source_sha256": "a" * 64}
        self.fixed = {"driver": {"sha256": hashlib.sha256(ELF).hexdigest(), "length": len(ELF)},
                      "build": {"tools": copy.deepcopy(TOOLS), "cases": {"trusted-definition-driver-build":
                          compiler._case("trusted-definition-driver-build", (0, b"", b"", ELF))}},
                      "runtime": {"valid": {"tools": copy.deepcopy(TOOLS)}}}

    def capture(self, failure=None, fixed=None):
        fake = MirDocker(failure)
        with patch.object(probe.inventory_probe, "probe_definition_driver", return_value=self.fixed if fixed is None else fixed) as premise, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))):
            result = probe.probe_typed_mir(**self.arguments, docker="/trusted/docker")
        return result, fake, premise

    def test_exact_native_and_three_separate_fixed_roots_follow_inventory_premises(self):
        result, fake, premise = self.capture()
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(result["projection"]["scope"], "structural-data-only")
        self.assertEqual(len(fake.snapshots), 4)
        premise.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        for snapshot, (name, fixture) in zip(fake.snapshots, probe.FIXTURES.items()):
            self.assertEqual(snapshot["opt/rust/bin/ver35-definition-driver"], ELF)
            self.assertEqual(snapshot["input/mir-fixture.rs"], fixture)
            self.assertEqual(result["scripts"][name], compiler._script("typed-mir-" + name))

    def test_new_profiles_are_fixed_native_modes_without_bootstrap(self):
        for name in probe.FIXTURES:
            case = "typed-mir-" + name
            self.assertEqual(compiler._profile_argv(case), ("/opt/rust/bin/ver35-definition-driver", "mir-fixture"))
            self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(case))
            self.assertEqual(compiler._frame_limits(case), (compiler.MAX_FRAME, compiler.MAX_CAPTURE))
            with self.assertRaises(compiler.CompilerError):
                compiler._rustc_argv(case)
        with self.assertRaises(TypeError):
            probe.probe_typed_mir(**self.arguments, source_override=b"outside")

    def test_specific_refusals_format_and_teardown_fail_closed(self):
        for failure in ("projection", "control", "budget-control", "run", "framing", "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.MirDriverError):
                self.capture(failure)
        for record in ((139, b"", probe.UNSUPPORTED, b""), (5, b"", b"wrong", b""), (5, b"", probe.UNSUPPORTED, projection()),
                       (5, b"noise", probe.UNSUPPORTED, b"")):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("typed-mir-unsupported", record)
        for record in ((1, b"", b"wrong", b""), (139, b"", b"error[E0308]", b""), (1, b"", b"error[E0308]", projection())):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("typed-mir-type-error", record)
        for record in ((1, b"", b"", projection()), (0, b"noise", b"", projection()), (0, b"", b"warning", projection())):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("typed-mir-valid", record)

    def test_failed_build_or_changed_native_or_runtime_never_create_a_pass(self):
        for change in ({}, self.fixed | {"driver": {}}, self.fixed | {"runtime": {"valid": {"tools": {}}}}):
            with self.assertRaises(probe.MirDriverError):
                self.capture(fixed=change)
        with patch.object(probe.inventory_probe, "probe_definition_driver", side_effect=probe.inventory_probe.DefinitionProbeError("fixed refusal")), self.assertRaises(probe.MirDriverError):
            probe.probe_typed_mir(**self.arguments)

    def test_finite_obligations_are_distinct_from_generic_structure(self):
        for category in ("function-pointer", "associated_function", "const"):
            value = json.loads(projection())
            if category == "function-pointer":
                value["bodies"][0]["blocks"][-1]["callee"] = {"kind": "definition", "crate": 0, "index": 1,
                                                                         "generic_arguments": "not-projected", "instance": "not-resolved"}
            elif category == "associated_function":
                for row in value["inventory"]["definitions"]:
                    if row["kind"] == category:
                        row["kind"] = "function"
            else:
                value["inventory"]["definitions"][-1]["kind"] = "field"
            parsed = probe.decode_projection(fixtures.encode(value), profile="fixed-fixture")
            with self.assertRaises(probe.MirDriverError):
                probe._premise(parsed)

    def test_cli_fixed_refusal_privacy_and_main_guard(self):
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), value)]
        output = io.StringIO()
        with patch.object(probe, "probe_typed_mir", side_effect=probe.MirDriverError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(probe.main(args), 1)
        self.assertNotIn("/trusted", output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["semantic_completeness"], "not-established")
        with patch.object(probe, "probe_typed_mir", return_value={"eligibility": "not-evaluated"}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(probe.main(args), 0)
        with patch.object(sys, "argv", [probe.__file__, *args[:-1], "invalid"]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(probe.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)

    def test_native_definition_budget_control_is_fixed_bounded_and_specific(self):
        source = probe.FIXTURES["definition-budget"]
        self.assertEqual(source.count(b"pub u32"), 4097)
        self.assertLess(len(source), 64 * 1024)
        compiler._case("typed-mir-definition-budget", (6, b"", probe.DEFINITION_BUDGET, b""))
        for record in ((4, b"", b"ver35 definition producer refused\n", b""),
                       (6, b"", b"wrong", b""), (139, b"", probe.DEFINITION_BUDGET, b""),
                       (6, b"noise", probe.DEFINITION_BUDGET, b""), (6, b"", probe.DEFINITION_BUDGET, projection())):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("typed-mir-definition-budget", record)


if __name__ == "__main__":
    unittest.main()
