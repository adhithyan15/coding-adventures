"""Adversarial and fixture tests for VOS-D174's bounded pilot helpers."""
from __future__ import annotations

import json
import os
import pathlib
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))

import warrant_prebuilt as d174


class CargoConfigBoundary(unittest.TestCase):
    def test_native_host_inputs_have_no_target_or_runner_override(self):
        config, paths = d174._cargo_config(d174.PACKAGE, dict(os.environ))
        self.assertTrue(paths)
        d174._reject_target_overrides(config, {})

    def test_build_target_presence_is_rejected_even_when_empty(self):
        with self.assertRaises(d174.GateError):
            d174._reject_target_overrides({}, {"CARGO_BUILD_TARGET": ""})

    def test_configured_host_runner_is_rejected(self):
        config = {"target": {"x86_64-unknown-linux-gnu": {"runner": ["python", "wrap.py"]}}}
        with self.assertRaises(d174.GateError):
            d174._reject_target_overrides(config, {})

    def test_config_target_is_rejected(self):
        with self.assertRaises(d174.GateError):
            d174._reject_target_overrides({"build": {"target": "wasm32-unknown-unknown"}}, {})

    def test_profile_debug_uses_test_then_inherited_dev_settings(self):
        config = {"profile": {"dev": {"debug": "line-tables-only"}}}
        self.assertEqual(d174._debug_value(config, {}, {}), "line-tables-only")
        self.assertEqual(
            d174._debug_value(config, {}, {"CARGO_PROFILE_TEST_DEBUG": "false"}),
            0,
        )

    def test_duplicate_or_recursive_config_input_fails_closed(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            cargo_home = root / "cargo-home"
            project = root / "project"
            cargo_home.mkdir()
            (project / ".cargo").mkdir(parents=True)
            (cargo_home / "config.toml").write_text('include = ["../project/.cargo/config.toml"]\n')
            (project / ".cargo" / "config.toml").write_text('include = ["../../cargo-home/config.toml"]\n')
            with self.assertRaises(d174.GateError):
                d174._cargo_config(project, {"CARGO_HOME": str(cargo_home)})

    def test_runner_accepts_only_target_local_cargo_search_path_additions(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            target = root / "target"
            target_deps = target / "debug" / "deps"
            target_deps.mkdir(parents=True)
            runtime_libdir = root / "rust" / "lib" / "rustlib" / "host" / "lib"
            runtime_libdir.mkdir(parents=True)
            outside = root / "outside"
            outside.mkdir()
            baseline = {"PATH": "/usr/bin", "LD_LIBRARY_PATH": "/usr/lib"}
            d174._validate_runner_environment(
                baseline,
                {
                    "PATH": "/usr/bin",
                    "LD_LIBRARY_PATH": f"{target_deps}{os.pathsep}{runtime_libdir}{os.pathsep}/usr/lib",
                },
                target,
                runtime_libdir,
            )
            with self.assertRaisesRegex(d174.GateError, "outside the target tree"):
                d174._validate_runner_environment(
                    baseline,
                    {
                        "PATH": "/usr/bin",
                        "LD_LIBRARY_PATH": f"{outside}{os.pathsep}/usr/lib",
                    },
                    target,
                    runtime_libdir,
                )


class ArtifactAndInputIdentity(unittest.TestCase):
    def test_source_digest_matches_the_checked_manifest_framing(self):
        files = d174._source_files(d174.PACKAGE / "src")
        manifest = json.loads(d174._read_file(d174.MANIFEST, d174.MAX_MANIFEST_BYTES))
        self.assertEqual(d174._source_digest(files), manifest["source_sha256"])

    def test_real_checked_manifest_matches_real_warrant_positive_roster(self):
        source_files = d174._source_files(d174.PACKAGE / "src")
        source_sha = d174._source_digest(source_files)
        spec_bytes = d174._read_file(d174.SPEC, 16 * 1024 * 1024)
        spec_sha = d174.hashlib.sha256(spec_bytes).hexdigest()
        manifest = json.loads(d174._read_file(d174.MANIFEST, d174.MAX_MANIFEST_BYTES))
        ids = [row["id"] for row in manifest["tests"]]
        tap = "TAP version 14\n1..73\n" + "".join(
            f"ok {index} - {test_id}\n" for index, test_id in enumerate(ids, 1)
        )
        parsed_ids = d174._validate_positive_tap(tap.encode("ascii"))
        parsed, digest = d174._validate_manifest(
            d174._read_file(d174.MANIFEST, d174.MAX_MANIFEST_BYTES),
            parsed_ids,
            source_sha=source_sha,
            spec_sha=spec_sha,
        )
        self.assertEqual(parsed["module"], d174.MODULE)
        self.assertEqual(digest, d174.hashlib.sha256(d174._read_file(d174.MANIFEST, d174.MAX_MANIFEST_BYTES)).hexdigest())

    def test_positive_tap_rejects_malformed_or_non_ascii_roster_points(self):
        for suffix in ("ok 74 - extra\n", "ok ١ - unicode\n", "1..73x\n"):
            with self.subTest(suffix=suffix):
                malformed = ("TAP version 14\n1..73\n" + suffix).encode("utf-8")
                with self.assertRaises(d174.GateError):
                    d174._validate_positive_tap(malformed)

    def test_positive_tap_rejects_a_well_formed_but_unapproved_roster(self):
        manifest = json.loads(d174._read_file(d174.MANIFEST, d174.MAX_MANIFEST_BYTES))
        ids = [row["id"] for row in manifest["tests"]]
        ids[0] = "warrant/vos_sched_fp_bitmap/example/unapproved_claim"
        tap = "TAP version 14\n1..73\n" + "".join(
            f"ok {index} - {test_id}\n" for index, test_id in enumerate(ids, 1)
        )
        with self.assertRaisesRegex(d174.GateError, "reviewed closed bitmap roster"):
            d174._validate_positive_tap(tap.encode("ascii"))

    def test_artifact_requires_exact_manifest_target_profile_and_features(self):
        event = {
            "reason": "compiler-artifact",
            "package_id": f"path+{d174.PACKAGE.resolve().as_uri()}#0.1.0",
            "manifest_path": str((d174.PACKAGE / "Cargo.toml").resolve()),
            "target": {
                "name": "warrant_evidence",
                "src_path": str((d174.PACKAGE / "tests" / "warrant_evidence.rs").resolve()),
                "kind": ["test"],
                "crate_types": ["bin"],
                "test": True,
            },
            "profile": {
                "opt_level": "3",
                "debuginfo": 2,
                "debug_assertions": True,
                "overflow_checks": True,
                "test": True,
            },
            "features": ["ghost"],
            "fresh": False,
            "executable": str(d174.PACKAGE / "target" / "warrant_evidence"),
        }
        self.assertEqual(
            d174._artifact_event(event, {"debug": 2, "package_version": "0.1.0"}),
            pathlib.Path(event["executable"]),
        )
        event["features"] = []
        with self.assertRaises(d174.GateError):
            d174._artifact_event(event, {"debug": 2, "package_version": "0.1.0"})
        event["features"] = ["ghost"]
        event["package_id"] = f"path+{d174.PACKAGE.resolve().as_uri()}#9.9.9"
        with self.assertRaises(d174.GateError):
            d174._artifact_event(event, {"debug": 2, "package_version": "0.1.0"})

    def test_inventory_pins_local_compiled_dependencies_and_windows_guard(self):
        paths = set(d174._inventory_paths(d174._source_files(d174.PACKAGE / "src"), []))
        for relative in (
            "vos-sched-contract/src/lib.rs",
            "test-bootstrap/src/manifest.rs",
            "test-bootstrap/src/run.rs",
            "sha256/src/lib.rs",
            "zeroize/src/lib.rs",
        ):
            self.assertIn(d174.WORKSPACE / relative, paths)
        self.assertNotIn(d174.MANIFEST, paths)
        self.assertIn(d174.SCRIPT.with_name("adj_stdlib_provenance.py"), paths)

    def test_json_depth_cap_is_enforced_before_json_decoder(self):
        self.assertGreater(d174._json_depth(b"[" * 65 + b"0" + b"]" * 65), d174.MAX_JSON_DEPTH)
        with self.assertRaises(d174.GateError):
            d174._json_object(b"[" * 65 + b"0" + b"]" * 65)


class WindowsLaunchFailure(unittest.TestCase):
    def test_assignment_failure_terminates_unassigned_suspended_process(self):
        class Stream:
            def fileno(self):
                return 1

            def close(self):
                pass

        class Process:
            def __init__(self):
                self.stdout = Stream()
                self.stderr = Stream()
                self.returncode = None
                self.killed = False

            def poll(self):
                return self.returncode

            def kill(self):
                self.killed = True
                self.returncode = 1

            def wait(self, timeout=None):
                if self.returncode is None:
                    raise d174.subprocess.TimeoutExpired("fake", timeout)
                return self.returncode

        class Job:
            def __init__(self):
                self._kernel32 = object()
                self.closed = False

            def assign(self, _process):
                raise OSError("simulated assignment refusal")

            def resume(self, _process):
                raise AssertionError("a refused process must not resume")

            def terminate(self):
                raise OSError("not assigned to this job")

            def close(self):
                self.closed = True

        process = Process()
        job = Job()
        cwd = pathlib.Path.cwd()
        with (
            mock.patch.object(d174.os, "name", "nt"),
            mock.patch.object(d174.subprocess, "CREATE_NEW_PROCESS_GROUP", 1, create=True),
            mock.patch.object(d174.subprocess, "CREATE_NO_WINDOW", 2, create=True),
            mock.patch.object(d174.subprocess, "Popen", return_value=process),
            mock.patch.object(d174, "_windows_guard", return_value=job),
            mock.patch.object(d174, "_job_active_count", return_value=0),
        ):
            result = d174._run_windows(
                ["fake.exe"],
                cwd=cwd,
                env={},
                deadline=d174.time.monotonic() + 10,
            )
        self.assertTrue(process.killed)
        self.assertTrue(job.closed)
        self.assertIn("simulated assignment refusal", result[3] or "")
        self.assertTrue(result[6])


if __name__ == "__main__":
    unittest.main()
