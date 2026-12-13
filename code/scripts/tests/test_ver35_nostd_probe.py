"""Actual harmless Git/archive admission; fake compiler output never executes."""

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
import test_ver35_export_judge as fixtures
import ver35_nostd_probe as probe
from test_ver35_compiler_probe import ARTIFACT, FakeDocker, frame
from test_ver35_export import core_alloc_fixture
from test_ver35_rust_diagnostics import encode, record, span
from ver35_process import ToolResult

compiler = probe.compiler
SOURCE = (b"#![no_std]\n#![forbid(unsafe_code)]\nmod capabilities;\n"
          b"const _: capabilities::PureCapabilities = capabilities::PureCapabilities;\n")
CODES = {"missing-module": "E0433", "ambient-std": "E0433", "unsafe": "unsafe_code", "allow-override": "E0453"}
SOURCES = probe._sources(SOURCE)
DIAGNOSTICS = {name: encode(record(code, primary=span(len(SOURCES[name]) - len(probe.TRANSFORMS[name][1]) + 1,
                                                    len(SOURCES[name]) - 1))) for name, code in CODES.items()}


class ProbeDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        args = argv[2:]
        if args[0] == "run" and self.failure not in ("run", "export-status", "framing"):
            self.calls.append((argv, kwargs))
            name = args[args.index("--name") + 1].removeprefix(self.name + "-nostd-")
            output = frame(1, stderr=DIAGNOSTICS[name], artifact=b"") if name in DIAGNOSTICS else frame()
            return ToolResult(0, output, b"")
        result = super().__call__(argv, **kwargs)
        if args[0] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class ConstructionTests(unittest.TestCase):
    def setUp(self):
        source, members = core_alloc_fixture()
        source["src/lib.rs"] = members["src/lib.rs"] = SOURCE
        self.fixture = fixtures.JudgeTests("test_real_git_and_archive_correspondence_is_not_eligibility")
        self.fixture.core_alloc = True
        with patch.object(fixtures, "core_alloc_fixture", return_value=(source, members)):
            self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.arguments = self.fixture.arguments | {"toolchain": "/trusted/rust"}

    def capture(self, failure=None, bundle=None):
        fake = ProbeDocker(failure)
        with patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", side_effect=bundle or (lambda *_a, **_k: ({}, {"tool": "fixed"}))
        ):
            result = probe.probe_nostd_codec(**self.arguments, docker="/trusted/docker")
        return result, fake

    def test_six_separate_roots_keep_original_and_probe_contexts_distinct(self):
        before = copy.deepcopy(self.fixture.members)
        result, fake = self.capture()
        self.assertEqual(self.fixture.members, before)
        self.assertEqual(result["source_profile"], "core-alloc-v1")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(result["semantic_completeness"], "not-established")
        self.assertEqual(result["build_receipt"], "not-authenticated")
        self.assertEqual(result["schema"], "ver35-no-std-construction-diagnostic-v2")
        self.assertEqual(result["diagnostic_policy"], "root-code-direct-primary-injected-utf8-bytes-v1")
        self.assertEqual(list(result["probes"]), list(probe.TRANSFORMS))
        self.assertEqual(len(fake.snapshots), 6)
        for name, snapshot in zip(probe.TRANSFORMS, fake.snapshots, strict=True):
            value = snapshot["input/codec/src/lib.rs"]
            self.assertEqual(result["probes"][name]["source"]["sha256"], hashlib.sha256(value).hexdigest())
            for member, payload in before.items():
                if member != "src/lib.rs":
                    self.assertEqual(snapshot["input/codec/" + member], payload)
            argv = result["probes"][name]["runtime"]["invocations"]["nostd-" + name]
            self.assertEqual(argv[argv.index("--crate-name") + 1], "wasm_leb128")
            self.assertEqual(argv[-3:], ["/input/codec/src/lib.rs", "-o", "/out/codec.rlib"])
            self.assertNotIn("RUSTC_BOOTSTRAP", result["probes"][name]["script"])
            self.assertEqual(argv.count("--error-format=json"), 1)
            self.assertFalse(any("cap-lints" in arg or arg.startswith("-A") for arg in argv))
            if name in DIAGNOSTICS:
                matched = result["probes"][name]["structured_refusal"]
                self.assertEqual(matched["code"], CODES[name])
                self.assertEqual(matched["source"], result["probes"][name]["source"])
                self.assertEqual(matched["stderr"]["sha256"], hashlib.sha256(DIAGNOSTICS[name]).hexdigest())
                self.assertGreaterEqual(matched["byte_start"], len(value) - len(probe.TRANSFORMS[name][1]))
            else:
                self.assertNotIn("structured_refusal", result["probes"][name])
        self.assertEqual(fake.snapshots[0]["input/codec/src/lib.rs"], SOURCE)
        self.assertNotIn(b"\nmod capabilities;\n", fake.snapshots[2]["input/codec/src/lib.rs"])
        self.assertIn(b"crate::capabilities::PureCapabilities", fake.snapshots[1]["input/codec/src/lib.rs"])
        runs = [args for args, _ in fake.calls if args[2] == "run"]
        self.assertEqual(len({args[args.index("--name") + 1] for args in runs}), 6)

    def test_correspondence_and_binding_premises_fail_before_compiler_tools(self):
        with patch.object(compiler, "_compiler_session", side_effect=AssertionError("must not run")):
            for change in ({"package": "other"}, {"version": "0.3.0"}, {"source_revision": "bad"}, {"artifact": None}):
                with self.subTest(change=change), self.assertRaises(probe.ConstructionError):
                    probe.probe_nostd_codec(**(self.arguments | change))
            self.fixture.members["src/capabilities.rs"] += b"drift"
            self.fixture.write_artifact()
            with self.assertRaises(probe.ConstructionError):
                probe.probe_nostd_codec(**self.arguments)
        for source in (b"no binding", SOURCE + b"mod capabilities;\n"):
            with self.assertRaises(probe.ConstructionError):
                probe._sources(source)

    def test_compiler_controls_require_the_specific_error_without_output_or_artifact(self):
        for name, diagnostic in DIAGNOSTICS.items():
            case = "nostd-" + name
            compiler._case(case, (1, b"", diagnostic, b""))
            for wrong in ((0, b"", diagnostic, b""), (139, b"", diagnostic, b""),
                          (1, b"extra", diagnostic, b""), (1, b"", diagnostic, ARTIFACT),
                          (1, b"", b"unrelated error", b""), (1, b"", b"warning: unsafe_code", b"")):
                with self.subTest(name=name, wrong=wrong), self.assertRaises(compiler.CompilerError):
                    compiler._case(case, wrong)
        for name in DIAGNOSTICS:
            for fragment in (b"error[E0433]: capabilities `std` unsafe_code usage of an `unsafe` block error[E0453]",
                             encode(record("E0080", message="E0433 E0453 unsafe_code")),
                             encode(record(CODES[name], "warning"))):
                with self.subTest(name=name, fragment=fragment), self.assertRaises(compiler.CompilerError):
                    compiler._case("nostd-" + name, (1, b"", fragment, b""))
        for name in ("positive", "generated-type"):
            with self.assertRaises(compiler.CompilerError):
                compiler._case("nostd-" + name, (1, b"", b"unrelated error", b""))

    def test_positive_failure_tool_drift_and_cleanup_cannot_be_accepted(self):
        for failure in ("run", "export-status", "framing", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.ConstructionError):
                self.capture(failure)
        count = 0
        def drifting(*_args, **_kwargs):
            nonlocal count
            count += 1
            return {}, {"tool": str(count)}
        with self.assertRaises(probe.ConstructionError):
            self.capture(bundle=drifting)
        self.assertEqual(count, 2)
        with patch.object(compiler, "_compiler_session", side_effect=compiler.CompilerError("fixed failure")) as session:
            with self.assertRaises(probe.ConstructionError):
                probe.probe_nostd_codec(**self.arguments)
            self.assertEqual(session.call_count, 1)
            self.assertEqual(session.call_args.args[2], ("nostd-positive",))

    def test_correct_error_code_outside_the_injected_region_cannot_satisfy_control(self):
        for name in DIAGNOSTICS:
            wrong = encode(record(CODES[name], primary=span(0, 1)))
            compiler._case("nostd-" + name, (1, b"", wrong, b""))
            with patch.dict(DIAGNOSTICS, {name: wrong}), self.assertRaises(probe.ConstructionError):
                self.capture()
        for primary in (span() | {"is_primary": False}, span() | {"file_name": "/other"},
                        span() | {"expansion": {"span": span(), "macro_decl_name": "m!", "def_site_span": span()}}):
            with patch.dict(DIAGNOSTICS, {"unsafe": encode(record(primary=primary))}), self.assertRaises(probe.ConstructionError):
                self.capture()

    def test_retained_stream_metadata_is_readmitted_before_source_binding(self):
        session = compiler._compiler_session
        for change in ({"length": 0}, {"sha256": "0" * 64}, {"base64": "!"}, {"extra": True}, None):
            def changed(*args, change=change, **kwargs):
                result = session(*args, **kwargs)
                case = args[2][0]
                if case == "nostd-missing-module":
                    streams = result["cases"][case]["streams"]
                    if change is None:
                        del streams["stderr"]
                    else:
                        streams["stderr"].update(change)
                return result
            with patch.object(compiler, "_compiler_session", side_effect=changed), self.assertRaises(probe.ConstructionError):
                self.capture()

    def test_json_diagnostic_flags_are_closed_to_the_six_construction_cases(self):
        for case in compiler.PROFILES.keys() - compiler.DRIVER_RUNS - compiler.LLVM_VERSION_RUNS.keys() - compiler.LLVM_PROCESS_RUNS:
            self.assertEqual(compiler._rustc_argv(case).count("--error-format=json"), int(case in compiler.NOSTD_CASES))

    def test_later_path_changes_cannot_replace_the_admitted_snapshot(self):
        digest = hashlib.sha256(self.fixture.artifact.read_bytes()).hexdigest()
        def replace(*_args, **_kwargs):
            self.fixture.artifact.write_bytes(b"inert replacement")
            (self.fixture.repo / "code/packages/rust/wasm-leb128/src/lib.rs").write_bytes(b"inert checkout replacement")
            return {}, {"tool": "fixed"}
        result, fake = self.capture(bundle=replace)
        self.assertEqual(result["artifact"]["sha256"], digest)
        self.assertEqual(fake.snapshots[0]["input/codec/src/lib.rs"], SOURCE)

    def test_cli_returns_only_fixed_refusal_without_candidate_bytes_or_paths(self):
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), str(value))]
        output = io.StringIO()
        with patch.object(probe, "probe_nostd_codec", side_effect=probe.ConstructionError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(probe.main(args), 1)
        self.assertNotIn(str(self.fixture.repo), output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["eligibility"], "not-evaluated")
        with patch.object(probe, "probe_nostd_codec", return_value={"diagnostic_only": True}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(probe.main(args), 0)
        with patch.object(sys, "argv", [probe.__file__, *args[:-1], "invalid"]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(probe.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
