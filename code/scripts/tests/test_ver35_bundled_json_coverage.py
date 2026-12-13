"""Own finite export inputs; agreeing JSON/LCOV never authenticates effects."""

from __future__ import annotations

import copy
import json
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_bundled_native_coverage as prior
import ver35_bundled_json_coverage as probe
from test_ver35_compiler_probe import frame
from test_ver35_driver_probe import TOOL
from ver35_coverage_frame import CoverageFrame
from ver35_process import ToolResult

compiler = probe.compiler


def summary(lines, functions, regions):
    def metric(count, covered, percent, *, complement=False):
        value = {"count": count, "covered": covered, "percent": percent}
        return value | {"notcovered": count-covered} if complement else value
    return {"lines": metric(*lines), "functions": metric(*functions), "instantiations": metric(*functions),
            "regions": metric(*regions, complement=True), "branches": metric(0, 0, 0, complement=True),
            "mcdc": metric(0, 0, 0, complement=True)}


def json_report(*, changed=False):
    # Match the existing original eight processing frames' literal LCOV data.
    # Unequal group/unique line counts retain the original overlap premise.
    files = []
    for name, count, metrics in (("main.rs", int(changed), summary((2, 1, 50), (2, 1, 50), (3, 1, 33.3333))),
                                  ("statements.rs", 1, summary((1, 1, 100), (1, 1, 100), (1, 1, 100)))):
        files.append({"filename": "/input/producer-src/"+name, "branches": [], "expansions": [], "mcdc_records": [],
                      "segments": [[1, 1, count, True, True, False]], "summary": metrics})
    return json.dumps({"type": "llvm.coverage.json.export", "version": "3.1.0", "data": [{"files": files,
                      "totals": summary((3, 2, 66.6667), (3, 2, 66.6667), (4, 2, 50))}]}, separators=(",", ":")).encode()


class JSONDocker(prior.ProcessingDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run":
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-")
            if case == probe.CASE and self.failure not in ("run", "framing", "export-status"):
                self.calls.append((argv, kwargs))
                raw = json_report(changed=self.failure == "json-drift")
                if self.failure == "json-malformed":
                    raw = b"private_marker"
                elif self.failure in ("json-max", "json-over"):
                    raw += b" "*(512*1024-len(raw)+int(self.failure == "json-over"))
                return ToolResult(0, frame(stdout=raw, artifact=b""), b"")
        return super().__call__(argv, **kwargs)


class BundledJSONTests(unittest.TestCase):
    def setUp(self):
        self.owner = prior.BundledMeasurementTests()
        self.owner.setUp()
        self.addCleanup(self.owner.doCleanups)
        self.arguments = dict(self.owner.arguments)

    def measure(self, failure=None, *, captured=None, tools=None):
        fake = JSONDocker(failure)
        with patch.object(probe.sources, "ROOT", self.owner.fixture.root), patch.object(probe.base, "snapshot_llvm_tools", return_value=prior.SNAPSHOT) as llvm, patch.object(
            probe.base.capture, "probe_statement_coverage", return_value=self.owner.captured if captured is None else captured
        ) as capture, patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", side_effect=tools or (lambda *_a, **_k: (dict(self.owner.payloads), copy.deepcopy(self.owner.tools)))
        ):
            value = probe.probe_bundled_json_coverage(**self.arguments, docker="/trusted/docker")
        return value, fake, llvm, capture

    def test_five_fresh_processing_roots_hold_identical_export_inputs_and_old_packets(self):
        value, fake, llvm, capture = self.measure()
        llvm.assert_called_once_with("/trusted-llvm-pins", artifact_root="/trusted-llvm")
        capture.assert_called_once_with(**self.owner.fixture.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 5)
        versioned, merged, *exports = fake.snapshots
        self.assertNotIn("input/merged.profdata", versioned)
        for name in probe.base.capture.production.FIXTURES:
            self.assertEqual(merged["input/profiles/statement-categories-"+name+".profraw"], prior.captured_data.OPAQUE)
        self.assertEqual(merged["input/profiles/valid.profraw"], prior.captured_data.OPAQUE)
        self.assertEqual(merged["input/profiles/malformed.profraw"], b"\0")
        self.assertNotIn("input/profiles/missing.profraw", merged)
        for staged in exports:
            self.assertEqual(staged["input/merged.profdata"], prior.MERGED)
            self.assertEqual(staged["input/bundled-definition-driver.coverage"], prior.captured_data.INSTRUMENTED)
            for name in ("main.rs", "statements.rs", "manifest.json"):
                self.assertEqual(staged["input/producer-src/"+name], (self.owner.fixture.root/name).read_bytes())
        self.assertEqual(exports[0], exports[1])
        self.assertEqual(exports[1], exports[2])
        self.assertEqual(value["exports"][probe.base.EXPORTS[0]]["cases"][probe.base.EXPORTS[0]]["streams"]["stdout"]["base64"],
                         prior.captured_data.stream(prior.report())["base64"])
        self.assertEqual(value["json_lines"]["file_line_correspondence"], "exact-ordered-data-only")
        self.assertEqual(value["lines"]["unique_file_lines"]["found"], 2)
        self.assertEqual(value["coverage"]["reported_function_group_line_coverage"]["found"], 3)
        for key in ("mapping_completeness", "effect_closure", "production_artifact_coverage"):
            self.assertEqual(value[key], "not-established")
        self.assertEqual(value["scope"], "two-source-producer-ten-statement-fixtures-only")
        self.assertEqual(value["eligibility"], "not-evaluated")
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 9)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_one_new_closed_standard_command_and_original_lcov_commands_unchanged(self):
        expected = ("/opt/coverage/bin/llvm-cov", "export", "--format=text", "--skip-functions",
                    "--instr-profile=/input/merged.profdata", "/input/bundled-definition-driver.coverage",
                    "/input/producer-src/main.rs", "/input/producer-src/statements.rs")
        self.assertEqual(compiler._profile_argv(probe.CASE), expected)
        self.assertEqual(compiler.PROFILES[probe.CASE], ("/input/producer-src/main.rs", "/out/unused-bundled-coverage-artifact"))
        script = compiler._script(probe.CASE)
        self.assertIn(" ".join(expected), script)
        self.assertNotIn("RUSTC_BOOTSTRAP", script)
        for case, option in zip(probe.base.EXPORTS, ("--summary-only", "--skip-functions"), strict=True):
            self.assertEqual(compiler._profile_argv(case), (expected[0], "export", "--format=lcov", option, *expected[4:]))
        for mode in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage", "callee-coverage",
                     "statement-coverage", "statement-extra-coverage", "bundled-loader-coverage", "bundled-resolver-coverage",
                     "bundled-extractor-coverage", "bundled-callee-coverage"):
            with self.subTest(mode=mode), self.assertRaises(compiler.CompilerError):
                compiler._script(probe.CASE, capture=mode)

    def test_transport_only_byte_bound_status_and_empty_stream_guards(self):
        for payload in (b"x", b"x"*(512*1024)):
            compiler._case(probe.CASE, (0, payload, b"", b""))
        for status, stdout, stderr, artifact in ((0, b"", b"", b""), (0, b"x"*(512*1024+1), b"", b""),
                                                 (1, b"x", b"", b""), (False, b"x", b"", b""),
                                                 (0, b"x", b"error", b""), (0, b"x", b"", b"artifact")):
            with self.subTest(status=status, length=len(stdout)), self.assertRaises(compiler.CompilerError):
                compiler._case(probe.CASE, (status, stdout, stderr, artifact))
        self.measure("json-max")

    def test_source_llvm_before_tools_and_override_surface_closed(self):
        with patch.object(compiler, "_compiler_session", side_effect=AssertionError("source first")), self.assertRaises(probe.BundledJSONError):
            probe.probe_bundled_json_coverage(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        with patch.object(probe.sources, "ROOT", self.owner.fixture.root), patch.object(probe.base, "snapshot_llvm_tools", side_effect=probe.base.LLVMToolsError("private_marker")), patch.object(
            compiler, "_compiler_session", side_effect=AssertionError("LLVM first")
        ), self.assertRaises(probe.BundledJSONError) as error:
            probe.probe_bundled_json_coverage(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))
        for key in ("source_path", "native_override", "profile_override", "report_override", "command", "capture", "fixture"):
            with self.subTest(key=key), self.assertRaises(TypeError):
                probe.probe_bundled_json_coverage(**self.arguments, **{key: "other"})

    def test_inherited_complete_original_contexts_are_readmitted(self):
        for mode in ("source", "native", "metadata", "profile", "argv", "status"):
            captured = copy.deepcopy(self.owner.captured)
            if mode == "source":
                captured["source_bundle"]["total_length"] += 1
            elif mode == "native":
                captured["driver"]["sha256"] = "0"*64
            elif mode == "metadata":
                captured["build"]["metadata"] = {}
            elif mode == "profile":
                captured["runtime"]["valid"]["coverage_profiles"]["statement-categories-valid"]["raw_profile"]["sha256"] = "0"*64
            elif mode == "argv":
                captured["runtime"]["valid"]["invocations"]["statement-categories-valid"] = []
            else:
                captured["runtime"]["valid"]["cases"]["statement-categories-valid"]["returncode"] = False
            with self.subTest(mode=mode), self.assertRaises(probe.BundledJSONError):
                self.measure(captured=captured)

    def test_independently_valid_changed_ordinary_peer_cannot_join_original(self):
        captured = copy.deepcopy(self.owner.captured)
        run = captured["runtime"]["valid"]
        case = "statement-categories-valid"
        packet = prior.captured_data.original.packet()
        packet["bodies"][0]["local_count"] = 3
        artifact = prior.captured_data.original.encode(packet)
        run["cases"][case] = compiler._case(case, (0, b"", b"", artifact))
        opaque = probe._stream(run["coverage_profiles"][case]["raw_profile"], 512*1024)
        run["coverage_profiles"][case]["diagnostic"] = CoverageFrame(0, b"", b"", artifact, opaque).describe()
        probe.base.capture._case(run, case)
        with self.assertRaises(probe.BundledJSONError):
            self.measure(captured=captured)

    def test_selected_tools_must_match_at_merge_and_every_export(self):
        for changed_stage in (2, 3, 4, 5):
            calls = 0

            def tools(*_args, _changed_stage=changed_stage, **_kwargs):
                nonlocal calls
                calls += 1
                catalog = copy.deepcopy(self.owner.tools)
                if calls == _changed_stage:
                    catalog.pop(TOOL)
                return dict(self.owner.payloads), catalog

            with self.subTest(stage=changed_stage), self.assertRaises(probe.BundledJSONError):
                self.measure(tools=tools)

    def test_original_normalized_summary_json_drift_and_lifecycle_failures_refuse(self):
        for failure in ("summary-drift", "malformed-export", "control", "json-drift", "json-malformed", "json-over",
                        "run", "framing", "export-status", "rm", "image-rm-status", "remaining", "identity", "ps"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledJSONError) as error:
                self.measure(failure)
            self.assertNotIn("private_marker", str(error.exception))

    def test_later_source_path_replacement_does_not_replace_retained_export_bytes(self):
        original = compiler._compiler_session
        retained = {name: (self.owner.fixture.root/name).read_bytes() for name in ("main.rs", "statements.rs", "manifest.json")}
        changed = False

        def replace(*args, **kwargs):
            nonlocal changed
            if not changed and args[2] == probe.base.MERGE_CASES:
                changed = True
                for name in retained:
                    (self.owner.fixture.root/name).write_bytes(b"later inert replacement")
            return original(*args, **kwargs)

        # Capture has already retained/admitted its complete original context.
        # A replacement before a real fresh capture would instead refuse.
        with patch.object(compiler, "_compiler_session", side_effect=replace):
            _, fake, _, _ = self.measure()
        self.assertTrue(changed)
        for staged in fake.snapshots[2:]:
            for name, raw in retained.items():
                self.assertEqual(staged["input/producer-src/"+name], raw)


if __name__ == "__main__":
    unittest.main()
