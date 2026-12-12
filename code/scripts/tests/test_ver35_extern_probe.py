"""Actual identity must survive aliases; finite native fixtures grant no authority."""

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
import test_ver35_extern_projection as data
import ver35_extern_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from ver35_process import ToolResult

compiler = probe.compiler


def projection():
    value = data.fixture()
    value["bindings"][0]["alias"] = "benign"
    value["bindings"][1]["alias"] = "local"
    value["bindings"][2].update({"kind": "external", "alias": "heap", "crate": 3})
    return data.encode(value)


class ExternDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name") + 1].removeprefix(self.name + "-extern-")
            if case == "valid":
                payload = projection()
                if self.failure == "aliases":
                    value = json.loads(payload)
                    value["bindings"][0]["alias"] = "other"
                    payload = data.encode(value)
                output = frame(artifact=b"{}\n" if self.failure == "packet" else payload)
            elif case == "unsupported":
                output = frame(9, stderr=b"wrong" if self.failure == "control" else probe.UNSUPPORTED, artifact=b"")
            else:
                output = frame(1, stderr=b"error[E0308]: deliberate mismatch", artifact=b"")
            return ToolResult(0, output, b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class ExternProbeTests(unittest.TestCase):
    def setUp(self):
        self.arguments = {"toolchain": "/trusted", "metadata_pins": "/pins", "support_pins": "/support", "source_sha256": "a" * 64}
        identity = {"sha256": hashlib.sha256(ELF).hexdigest(), "length": len(ELF)}
        self.fixed = {"driver": dict(identity), "mir_fixtures": {"driver": dict(identity), "inventory_fixtures": {
                      "driver": dict(identity), "build": {"tools": copy.deepcopy(TOOLS), "cases": {"trusted-definition-driver-build":
                          compiler._case("trusted-definition-driver-build", (0, b"", b"", ELF))}}}},
                      "runtime": {"valid": {"tools": copy.deepcopy(TOOLS)}}}

    def capture(self, failure=None, fixed=None):
        fake = ExternDocker(failure)
        with patch.object(probe.source_probe, "probe_source_map", return_value=self.fixed if fixed is None else fixed) as passed, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))) as tools:
            result = probe.probe_extern_driver(**self.arguments, docker="/trusted/docker")
        return result, fake, passed, tools

    def test_same_passed_native_and_exact_closed_sources_reach_three_roots(self):
        result, fake, passed, tools = self.capture()
        passed.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 3)
        self.assertEqual(result["projection"]["resolved_std_binding_count"], 1)
        self.assertEqual(result["projection"]["local_self_count"], 1)
        self.assertEqual(result["projection"]["unresolved_import_count"], 0)
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        for snapshot, (name, source), call in zip(fake.snapshots, probe.FIXTURES.items(), tools.call_args_list, strict=True):
            self.assertEqual(snapshot["opt/rust/bin/ver35-definition-driver"], ELF)
            self.assertEqual(snapshot["input/extern-fixture.rs"], source)
            self.assertEqual(result["fixtures"][name]["sha256"], hashlib.sha256(source).hexdigest())
            self.assertEqual(call.kwargs, {"input_files": 2, "input_bytes": len(ELF) + len(source)})
            self.assertEqual(compiler._profile_argv("extern-" + name), ("/opt/rust/bin/ver35-definition-driver", "extern-fixture"))
            self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script("extern-" + name))
            with self.assertRaises(compiler.CompilerError):
                compiler._rustc_argv("extern-" + name)
        with self.assertRaises(TypeError):
            probe.probe_extern_driver(**self.arguments, source_override=b"outside")

    def test_independent_receiver_and_positive_alias_obligations_are_both_required(self):
        for failure in ("packet", "aliases", "control", "run", "framing", "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.ExternProbeError):
                self.capture(failure)
        for change in ("std", "self", "unresolved"):
            value = json.loads(projection())
            if change == "std":
                value["bindings"][0]["crate"] = 1
            elif change == "self":
                value["bindings"][1].update({"kind": "external", "declared_name": "alloc", "crate": 3})
            else:
                value["bindings"][2].update({"kind": "unresolved", "crate": None})
            parsed = probe.decode_extern_projection(data.encode(value), profile="fixed-fixture")
            with self.assertRaises(probe.ExternProbeError):
                probe._premise(parsed)

    def test_specific_failure_and_transport_controls_never_accept_unrelated_results(self):
        compiler._case("extern-valid", (0, b"", b"", b"{}\n"))
        for wrong in ((0, b"", b"", b""), (1, b"", b"", projection()), (0, b"noise", b"", projection()),
                      (0, b"", b"warning", projection())):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("extern-valid", wrong)
        for status, stdout, stderr, artifact in ((4, b"", probe.UNSUPPORTED, b""), (139, b"", probe.UNSUPPORTED, b""),
                                                 (9, b"noise", probe.UNSUPPORTED, b""), (9, b"", b"wrong", b""),
                                                 (9, b"", probe.UNSUPPORTED, projection())):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("extern-unsupported", (status, stdout, stderr, artifact))
        for wrong in ((1, b"", b"wrong", b""), (139, b"", b"error[E0308]", b""),
                      (1, b"noise", b"error[E0308]", b""), (1, b"", b"error[E0308]", projection())):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("extern-type-error", wrong)

    def test_native_nested_identity_projection_and_runtime_context_refuse_drift(self):
        with patch.object(probe.source_probe, "probe_source_map", side_effect=probe.source_probe.SourceProbeError("fixed refusal")), self.assertRaises(probe.ExternProbeError):
            probe.probe_extern_driver(**self.arguments)
        for path in (("driver",), ("mir_fixtures", "driver"), ("mir_fixtures", "inventory_fixtures", "driver"),
                     ("mir_fixtures", "inventory_fixtures", "build"), ("runtime", "valid", "tools"),
                     ("mir_fixtures", "inventory_fixtures", "build", "cases", "trusted-definition-driver-build", "native_projection")):
            changed = copy.deepcopy(self.fixed)
            node = changed
            for component in path[:-1]:
                node = node[component]
            node[path[-1]] = {}
            with self.assertRaises(probe.ExternProbeError):
                self.capture(fixed=changed)

    def test_cli_fixed_refusal_privacy_and_main_guard(self):
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), value)]
        output = io.StringIO()
        with patch.object(probe, "probe_extern_driver", side_effect=probe.ExternProbeError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(probe.main(args), 1)
        self.assertNotIn("/trusted", output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["eligibility"], "not-evaluated")
        with patch.object(probe, "probe_extern_driver", return_value={"diagnostic_only": True}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(probe.main(args), 0)
        with patch.object(sys, "argv", [probe.__file__, *args[:-1], "invalid"]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(probe.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
