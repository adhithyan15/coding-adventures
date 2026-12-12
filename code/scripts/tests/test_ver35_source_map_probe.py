"""Fixed native/source contexts and specific refusals, no input execution."""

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
import test_ver35_source_map as data
import ver35_source_map_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from ver35_process import ToolResult

compiler = probe.compiler


def packet():
    _, value = data.fixture(values=(probe.ROOT, probe.MODULE))
    return data.encode(value)


class SourceDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "export-status", "framing"):
            self.calls.append((argv, kwargs))
            name = argv[argv.index("--name") + 1].removeprefix(self.name + "-source-map-")
            if name == "valid":
                payload = packet()
                if self.failure == "source-drift":
                    value = json.loads(payload)
                    value["files"][0]["raw_sha256"] = "a" * 64
                    payload = data.encode(value)
                output = frame(artifact=b"{}\n" if self.failure == "packet" else payload)
            elif name in ("unsupported", "hash-control"):
                output = frame(7, stderr=b"wrong" if self.failure == "control" else probe.UNSUPPORTED, artifact=b"")
            elif name == "byte-budget":
                output = frame(8, stderr=b"wrong" if self.failure == "budget" else probe.BUDGET, artifact=b"")
            else:
                output = frame(1, stderr=b"error[E0308]: deliberate mismatch", artifact=b"")
            return ToolResult(0, output, b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class SourceProbeTests(unittest.TestCase):
    def setUp(self):
        self.arguments = {"toolchain": "/trusted", "metadata_pins": "/pins", "support_pins": "/support", "source_sha256": "a" * 64}
        identity = {"sha256": hashlib.sha256(ELF).hexdigest(), "length": len(ELF)}
        self.fixed = {"driver": dict(identity), "inventory_fixtures": {"driver": dict(identity),
                      "build": {"tools": copy.deepcopy(TOOLS), "cases": {"trusted-definition-driver-build":
                          compiler._case("trusted-definition-driver-build", (0, b"", b"", ELF))}}},
                      "runtime": {"valid": {"tools": copy.deepcopy(TOOLS)}}}

    def capture(self, failure=None, fixed=None, bundle=None):
        fake = SourceDocker(failure)
        with patch.object(probe.mir, "probe_typed_mir", return_value=self.fixed if fixed is None else fixed) as premise, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=bundle or (lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS)))) as tools:
            result = probe.probe_source_map(**self.arguments, docker="/trusted/docker")
        return result, fake, premise, tools

    def test_same_fixture_tested_native_and_exact_sources_reach_five_separate_roots(self):
        result, fake, premise, tools = self.capture()
        premise.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 5)
        self.assertEqual(result["source_map"]["local_source_correspondence"], "matched-data-only")
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["build_receipt"], "not-authenticated")
        for snapshot, (name, sources), call in zip(fake.snapshots, probe.FIXTURES.items(), tools.call_args_list, strict=True):
            self.assertEqual(snapshot["opt/rust/bin/ver35-definition-driver"], ELF)
            for path, raw in sources.items():
                self.assertEqual(snapshot[path.lstrip("/")], raw)
                self.assertEqual(result["fixtures"][name][path]["sha256"], hashlib.sha256(raw).hexdigest())
            self.assertEqual(call.kwargs, {"input_files": len(sources) + 1,
                                          "input_bytes": len(ELF) + sum(map(len, sources.values()))})
        self.assertTrue(probe.ROOT.startswith(b"\xef\xbb\xbf"))
        self.assertIn(b"\r\n", probe.ROOT)
        self.assertEqual(len(probe.FIXTURES["byte-budget"]["/input/source-fixture.rs"]), 8 * 1024 * 1024 + 1)

    def test_closed_runtime_modes_preserve_ordinary_limits_and_no_bootstrap(self):
        for name in probe.FIXTURES:
            case = "source-map-" + name
            mode = "source-hash-control" if name == "hash-control" else "source-fixture"
            self.assertEqual(compiler._profile_argv(case), ("/opt/rust/bin/ver35-definition-driver", mode))
            self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(case))
            self.assertEqual(compiler._frame_limits(case), (compiler.MAX_FRAME, compiler.MAX_CAPTURE))
            with self.assertRaises(compiler.CompilerError):
                compiler._rustc_argv(case)
        with self.assertRaises(TypeError):
            probe.probe_source_map(**self.arguments, source_override=b"outside")

    def test_frame_transport_is_not_receiver_and_all_specific_controls_refuse_drift(self):
        # Transport success alone is insufficient: the application refuses {}.
        compiler._case("source-map-valid", (0, b"", b"", b"{}\n"))
        for failure in ("packet", "source-drift", "control", "budget", "run", "framing", "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.SourceProbeError):
                self.capture(failure)
        for case, status, diagnostic in (("source-map-unsupported", 7, probe.UNSUPPORTED),
                                         ("source-map-hash-control", 7, probe.UNSUPPORTED),
                                         ("source-map-byte-budget", 8, probe.BUDGET)):
            for wrong in ((4, b"", diagnostic, b""), (139, b"", diagnostic, b""), (status, b"noise", diagnostic, b""),
                          (status, b"", b"wrong", b""), (status, b"", diagnostic, packet())):
                with self.assertRaises(compiler.CompilerError):
                    compiler._case(case, wrong)
        for wrong in ((1, b"", b"wrong", b""), (139, b"", b"error[E0308]", b""), (1, b"noise", b"error[E0308]", b""),
                      (1, b"", b"error[E0308]", packet())):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("source-map-type-error", wrong)
        for wrong in ((1, b"", b"", packet()), (0, b"noise", b"", packet()), (0, b"", b"warning", packet()),
                      (0, b"", b"", b""), (0, b"", b"", b"x" * (64 * 1024 + 1))):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("source-map-valid", wrong)

    def test_failed_premises_native_identity_projection_and_tools_cannot_pass(self):
        with patch.object(probe.mir, "probe_typed_mir", side_effect=probe.mir.MirDriverError("fixed refusal")), self.assertRaises(probe.SourceProbeError):
            probe.probe_source_map(**self.arguments)
        for field in ("driver", "inventory_fixtures"):
            changed = copy.deepcopy(self.fixed)
            changed[field] = {}
            with self.assertRaises(probe.SourceProbeError):
                self.capture(fixed=changed)
        for field in ("driver", "build"):
            changed = copy.deepcopy(self.fixed)
            changed["inventory_fixtures"][field] = {}
            with self.assertRaises(probe.SourceProbeError):
                self.capture(fixed=changed)
        changed = copy.deepcopy(self.fixed)
        changed["runtime"]["valid"]["tools"] = {}
        with self.assertRaises(probe.SourceProbeError):
            self.capture(fixed=changed)
        changed = copy.deepcopy(self.fixed)
        changed["inventory_fixtures"]["build"]["cases"]["trusted-definition-driver-build"]["native_projection"] = {}
        with self.assertRaises(probe.SourceProbeError):
            self.capture(fixed=changed)
        def drift(*_args, **_kwargs):
            return dict(RUNTIME), {}
        with self.assertRaises(probe.SourceProbeError):
            self.capture(bundle=drift)

    def test_cli_fixed_refusals_keep_raw_data_and_paths_private(self):
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), value)]
        output = io.StringIO()
        with patch.object(probe, "probe_source_map", side_effect=probe.SourceProbeError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(probe.main(args), 1)
        self.assertNotIn("/trusted", output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["semantic_completeness"], "not-established")
        with patch.object(probe, "probe_source_map", return_value={"diagnostic_only": True}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(probe.main(args), 0)
        with patch.object(sys, "argv", [probe.__file__, *args[:-1], "invalid"]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(probe.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
