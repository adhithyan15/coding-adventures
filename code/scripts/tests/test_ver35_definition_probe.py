"""Typed fixture output is structural data; controls cannot authorize releases."""

from __future__ import annotations

import contextlib
import copy
import io
import json
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_driver_build as build_fixtures
import ver35_definition_probe as probe
import ver35_definitions as definitions
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from ver35_process import ToolResult

compiler = probe.compiler


def inventory():
    rows = [{"index": 0, "kind": "module", "parent": None, "payload": {}}]
    kinds = [(kind, {}) for kind in ("struct", "field", "associated_function", "associated_function", "associated_function",
                                    "function", "const", "extern_crate", "use")]
    kinds += [("constructor", {"form": "function", "owner": "struct"}),
              ("impl", {"trait_impl": False}), ("impl", {"trait_impl": True})]
    for kind, payload in kinds:
        rows.append({"index": len(rows), "kind": kind, "parent": 0, "payload": payload})
    return json.dumps(definitions.CONTEXT | {"crate_name": "ver35_definition_fixture", "definitions": rows},
                      sort_keys=True, separators=(",", ":")).encode() + b"\n"


class DefinitionDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            name = argv[argv.index("--name") + 1]
            if name.endswith("definition-driver-valid"):
                artifact = b"{}\n" if self.failure == "inventory" else inventory()
                output = frame(artifact=artifact)
            elif name.endswith("definition-driver-unsupported"):
                output = frame(3, stderr=b"wrong refusal\n" if self.failure == "control" else probe.UNSUPPORTED, artifact=b"")
            elif name.endswith("definition-driver-argument-error"):
                output = frame(4, stderr=b"ver35 definition producer refused\n", artifact=b"")
            else:
                output = frame(1, stderr=b"error[E0308]: deliberate mismatch", artifact=b"")
            return ToolResult(0, output, b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class DefinitionProbeTests(unittest.TestCase):
    def setUp(self):
        self.arguments = {"toolchain": "/trusted", "metadata_pins": "/pins", "support_pins": "/support",
                          "source_sha256": "a" * 64}
        self.built = {"tools": copy.deepcopy(TOOLS), "cases": {
            "trusted-definition-driver-build": compiler._case("trusted-definition-driver-build", (0, b"", b"", ELF))}}

    def capture(self, failure=None, built=None):
        fake = DefinitionDocker(failure)
        with patch.object(probe.builder, "build_definition_driver", return_value=self.built if built is None else built), patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))) as bundle:
            result = probe.probe_definition_driver(**self.arguments, docker="/trusted/docker")
        return result, fake, bundle

    def test_exact_native_and_fixed_inputs_cross_three_separate_roots(self):
        result, fake, bundle = self.capture()
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(result["inventory"]["scope"], "structural-data-only")
        self.assertEqual(len(fake.snapshots), 4)
        for snapshot, (name, fixture), call in zip(fake.snapshots, probe.FIXTURES.items(), bundle.call_args_list):
            self.assertEqual(snapshot["opt/rust/bin/ver35-definition-driver"], ELF)
            self.assertEqual(snapshot["input/definition-fixture.rs"], fixture)
            self.assertEqual(call.kwargs, {"input_files": 2, "input_bytes": len(ELF) + len(fixture)})
            self.assertEqual(result["scripts"][name], compiler._script("definition-driver-" + name))

    def test_profile_commands_are_closed_and_runtime_has_no_bootstrap(self):
        for name in probe.FIXTURES:
            case = "definition-driver-" + name
            arguments = (("unsupported-context",) if name == "argument-error" else ())
            self.assertEqual(compiler._profile_argv(case), ("/opt/rust/bin/ver35-definition-driver", *arguments))
            self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(case))
            self.assertIn("LD_LIBRARY_PATH=", compiler._script(case))
            with self.assertRaises(compiler.CompilerError):
                compiler._rustc_argv(case)
        argv = compiler._rustc_argv("trusted-definition-driver-build")
        self.assertIn("rustc_hir=/input/compiler-metadata/librustc_hir-37dd0a62db566859.rmeta", argv)
        self.assertIn("panic=unwind", argv)
        self.assertEqual(argv[-3:], ("/input/definition-driver.rs", "-o", "/out/definition-driver"))
        with self.assertRaises(TypeError):
            probe.probe_definition_driver(**self.arguments, source_override=b"outside")

    def test_bad_positive_stops_before_negative_and_refusals_are_specific(self):
        for failure in ("inventory", "control", "run", "framing", "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.DefinitionProbeError):
                self.capture(failure)
        for status, stdout, stderr, artifact in ((139, b"", probe.UNSUPPORTED, b""), (3, b"", probe.UNSUPPORTED, inventory()),
                                                (3, b"noise", probe.UNSUPPORTED, b""), (3, b"", b"wrong", b"")):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("definition-driver-unsupported", (status, stdout, stderr, artifact))
        for record in ((0, b"noise", b"", inventory()), (0, b"", b"warning", inventory()), (1, b"", b"", inventory())):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("definition-driver-valid", record)
        for record in ((139, b"", b"error[E0308]", b""), (1, b"", b"wrong", b""), (1, b"", b"error[E0308]", inventory())):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("definition-driver-type-error", record)
        for record in ((139, b"", b"ver35 definition producer refused\n", b""),
                       (4, b"", b"wrong\n", b""), (4, b"", b"ver35 definition producer refused\n", inventory())):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("definition-driver-argument-error", record)

    def test_finite_fixture_obligations_are_separate_from_structure(self):
        value = json.loads(inventory())
        for missing in ("struct", "impl", "constructor", "associated_function"):
            changed = copy.deepcopy(value)
            for row in changed["definitions"]:
                if row["kind"] == missing:
                    row["kind"], row["payload"] = "module", {}
            payload = json.dumps(changed, sort_keys=True, separators=(",", ":")).encode() + b"\n"
            with self.assertRaises(probe.DefinitionProbeError):
                probe._premise(definitions.decode_inventory(payload, profile="fixed-fixture"))

    def test_build_admission_and_runtime_context_disagreement_refuse(self):
        for built in ({}, self.built | {"tools": {}}, self.built | {"cases": {"trusted-definition-driver-build": {}}}):
            with self.assertRaises(probe.DefinitionProbeError):
                self.capture(built=built)
        with patch.object(probe.builder, "build_definition_driver", side_effect=probe.builder.DriverError("fixed")), self.assertRaises(probe.DefinitionProbeError):
            probe.probe_definition_driver(**self.arguments)
        valid = compiler._case("definition-driver-valid", (0, b"", b"", inventory()))
        results = [{"tools": TOOLS, "cases": {"definition-driver-valid": valid}},
                   {"tools": {}, "cases": {}}, {"tools": TOOLS, "cases": {}}, {"tools": TOOLS, "cases": {}}]
        with patch.object(probe.builder, "build_definition_driver", return_value=self.built), patch.object(
            compiler, "_compiler_session", side_effect=results
        ), self.assertRaises(probe.DefinitionProbeError):
            probe.probe_definition_driver(**self.arguments)

    def test_cli_fixed_refusal_and_unqualified_output(self):
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), value)]
        output = io.StringIO()
        with patch.object(probe, "probe_definition_driver", side_effect=probe.DefinitionProbeError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(probe.main(args), 1)
        self.assertNotIn("/trusted", output.getvalue())
        with patch.object(probe, "probe_definition_driver", return_value={"eligibility": "not-evaluated"}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(probe.main(args), 0)


class DefinitionBuildTests(unittest.TestCase):
    def setUp(self):
        fixture = build_fixtures.DriverTests()
        fixture.setUp()
        self.addCleanup(fixture.doCleanups)
        self.source, self.arguments = fixture.source, fixture.arguments

    def test_separate_definition_source_and_build_profile(self):
        fake = build_fixtures.DriverDocker()
        with patch.object(probe.builder, "DEFINITION_SOURCE", self.source), patch.object(compiler, "run_trusted_tool", fake), patch.object(
            probe.builder.linker, "_linker_tools_bundle", return_value=({probe.builder.LLVM_TARGET: b"inert LLVM"}, {})
        ):
            result = probe.builder.build_definition_driver(**self.arguments, docker="/trusted/docker")
        self.assertEqual(set(result["cases"]), {"trusted-definition-driver-build"})
        self.assertEqual(fake.staged["input/definition-driver.rs"], self.source.read_bytes())
        self.assertNotIn("input/fixed-driver.rs", fake.staged)
        self.assertEqual(result["driver_kind"], "typed-local-definition-extractor")

    def test_closed_builder_profiles_and_source_pins(self):
        for profile in (None, True, "outside"):
            with self.assertRaises(probe.builder.DriverError):
                probe.builder._profile(profile)
        with patch.object(probe.builder, "DEFINITION_SOURCE", self.source), patch.object(
            compiler, "_compiler_session", side_effect=AssertionError("must not run")
        ):
            for digest in ("b" * 64, None):
                with self.assertRaises(probe.builder.DriverError):
                    probe.builder.build_definition_driver(**(self.arguments | {"source_sha256": digest}))
        with self.assertRaises(TypeError):
            probe.builder.build_definition_driver(**self.arguments, source_override=b"outside")


if __name__ == "__main__":
    unittest.main()
