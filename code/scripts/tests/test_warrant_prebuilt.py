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

    def test_cargo_local_path_overrides_are_rejected(self):
        with self.assertRaisesRegex(d174.GateError, "path overrides"):
            d174._reject_target_overrides({"paths": ["../replacement-crate"]}, {})

    def test_target_flag_and_d174_environment_overrides_in_config_are_refused(self):
        with self.assertRaisesRegex(d174.GateError, "build.rustflags"):
            d174._reject_target_overrides({"build": {"rustflags": ["--target", "wasm32"]}}, {})
        for key in ("WARRANT_EVIDENCE_OUT", "VOS_D174_PRIVATE_DIR", "CARGO_TARGET_X_RUNNER"):
            with self.subTest(key=key), self.assertRaises(d174.GateError):
                d174._reject_target_overrides({"env": {key: "value"}}, {})

    def test_profile_debug_uses_test_then_inherited_dev_settings(self):
        config = {"profile": {"dev": {"debug": "line-tables-only"}}}
        self.assertEqual(d174._debug_value(config, {}, {}), "line-tables-only")
        self.assertEqual(
            d174._debug_value(config, {}, {"CARGO_PROFILE_TEST_DEBUG": "false"}),
            0,
        )
        self.assertEqual(
            d174._debug_value(
                {"profile": {}},
                {"profile": {"test": {"debug": False}}},
                {"CARGO_PROFILE_DEV_DEBUG": "line-tables-only"},
            ),
            0,
        )
        self.assertEqual(
            d174._debug_value({}, {}, {"CARGO_PROFILE_TEST_DEBUG": "line-directives-only"}),
            "line-directives-only",
        )
        with self.assertRaisesRegex(d174.GateError, "package-specific"):
            d174._debug_value(
                {"profile": {"test": {"package": {"vos-sched-fp-bitmap": {"debug": False}}}}},
                {},
                {},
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

    def test_package_local_cargo_config_is_part_of_effective_layers(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            cargo_home = root / "cargo-home"
            package = root / "project" / "crate"
            cargo_home.mkdir()
            (package / ".cargo").mkdir(parents=True)
            (package / ".cargo" / "config.toml").write_text(
                '[profile.test]\ndebug = "line-directives-only"\n'
            )
            config, loaded = d174._cargo_config(package, {"CARGO_HOME": str(cargo_home)})
            self.assertEqual(config["profile"]["test"]["debug"], "line-directives-only")
            self.assertIn(package / ".cargo" / "config.toml", loaded)

    def test_compiler_or_runner_overrides_from_cargo_env_are_refused(self):
        for key in (
            "CARGO_BUILD_RUSTC",
            "CARGO_BUILD_RUSTC_WRAPPER",
            "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
        ):
            with self.subTest(key=key), self.assertRaises(d174.GateError):
                d174._reject_target_overrides({}, {key: "rustc-wrapper"})
        with self.assertRaisesRegex(d174.GateError, r"Cargo \[env\]"):
            d174._reject_target_overrides({"env": {"RUSTC_WRAPPER": "wrapper"}}, {})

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
        event["package_id"] = f"path+{d174.PACKAGE.resolve().as_uri()}#0.1.0"
        event["profile"]["opt_level"] = 3
        with self.assertRaises(d174.GateError):
            d174._artifact_event(event, {"debug": 2, "package_version": "0.1.0"})
        event["profile"]["opt_level"] = "3"
        event["profile"]["debuginfo"] = True
        with self.assertRaises(d174.GateError):
            d174._artifact_event(event, {"debug": 1, "package_version": "0.1.0"})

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

    def test_cargo_json_rejects_duplicate_keys_and_nonfinite_numbers(self):
        for raw in (b'{"reason":"x","reason":"y"}', b'{"reason":NaN}'):
            with self.subTest(raw=raw), self.assertRaises(d174.GateError):
                d174._json_object(raw)

    def test_positive_stderr_is_bounded_and_bailout_is_fatal(self):
        d174._validate_positive_stderr(b"diagnostic\n")
        with self.assertRaisesRegex(d174.GateError, "bailout"):
            d174._validate_positive_stderr(b"Bail out! fail\n")
        with self.assertRaisesRegex(d174.GateError, "1 MiB"):
            d174._validate_positive_stderr(b"x" * (1024 * 1024 + 1))

    def test_private_handoff_is_complete_before_it_becomes_visible(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            path = root / "ready.json"
            original_link = d174.os.link

            def inspect_then_link(source, destination):
                self.assertFalse(path.exists())
                self.assertEqual(pathlib.Path(source).read_bytes(), b'{"nonce":"n"}\n')
                original_link(source, destination)

            with mock.patch.object(d174.os, "link", side_effect=inspect_then_link):
                d174._write_once(path, {"nonce": "n"})
            self.assertEqual(path.read_bytes(), b'{"nonce":"n"}\n')
            with self.assertRaises(FileExistsError):
                d174._write_once(path, {"nonce": "other"})

    def test_package_lease_serializes_and_dirty_fence_refuses_restart(self):
        if os.name == "nt":
            self.skipTest("native Windows lease backend has its own tests")
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            (root / ".git").mkdir()
            package = root / "component"
            package.mkdir()
            lease = d174._PackageLease(root, package, {"TMPDIR": "/tmp/a"}, deadline=d174.time.monotonic() + 30)
            with self.assertRaisesRegex(d174.GateError, "another D174 lifecycle"):
                d174._PackageLease(root, package, {"TMPDIR": "/tmp/b"}, deadline=d174.time.monotonic() + 30)
            lease.mark_dirty()
            lock_path = lease.path
            lease.close()
            self.assertTrue(lock_path.is_file())
            with self.assertRaisesRegex(d174.GateError, "DIRTY"):
                d174._PackageLease(root, package, {}, deadline=d174.time.monotonic() + 30)

    def test_orderly_failure_can_reset_dirty_only_after_quiescence(self):
        if os.name == "nt":
            self.skipTest("native Windows lease backend has its own tests")
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            (root / ".git").mkdir()
            package = root / "component"
            package.mkdir()
            lease = d174._PackageLease(root, package, {}, deadline=d174.time.monotonic() + 30)
            lease.mark_dirty()
            lease.reset_idle(all_trees_quiescent=True)
            lease.close()
            lease = d174._PackageLease(root, package, {}, deadline=d174.time.monotonic() + 30)
            lease.mark_dirty()
            lease.reset_idle(all_trees_quiescent=True)
            lease.close()
            reopened = d174._PackageLease(root, package, {}, deadline=d174.time.monotonic() + 30)
            reopened.close()

    def test_git_common_dir_handles_linked_worktree_and_rejects_overrides(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            common = root / "main" / ".git"
            gitdir = common / "worktrees" / "linked"
            gitdir.mkdir(parents=True)
            worktree = root / "linked"
            worktree.mkdir()
            (worktree / ".git").write_text("gitdir: ../main/.git/worktrees/linked\n")
            (gitdir / "commondir").write_text("../..\n")
            self.assertEqual(d174._git_common_directory(worktree, {}), common)
            with self.assertRaisesRegex(d174.GateError, "GIT_DIR"):
                d174._git_common_directory(worktree, {"GIT_DIR": str(common)})

    @unittest.skipIf(os.name == "nt", "native Windows identity is covered by lease tests")
    def test_package_key_collapses_filesystem_aliases(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            package = root / "component"
            package.mkdir()
            alias = root / "component-alias"
            alias.symlink_to(package, target_is_directory=True)
            self.assertEqual(d174._canonical_package_key(package), d174._canonical_package_key(alias))

    @unittest.skipIf(os.name == "nt", "POSIX symlink test")
    def test_lease_directory_reparse_or_symlink_is_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            (root / ".git").mkdir()
            package = root / "component"
            package.mkdir()
            target = root / "outside"
            target.mkdir()
            (root / ".git" / "vos-d174-locks").symlink_to(target, target_is_directory=True)
            with self.assertRaises(d174.GateError):
                d174._PackageLease(root, package, {}, deadline=d174.time.monotonic() + 30)

    @unittest.skipIf(os.name == "nt", "POSIX metadata permissions test")
    def test_lease_rejects_writable_git_namespace_parent(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            git = root / ".git"
            git.mkdir()
            package = root / "component"
            package.mkdir()
            os.chmod(root, 0o777)
            try:
                with self.assertRaisesRegex(d174.GateError, "namespace parent"):
                    d174._PackageLease(root, package, {}, deadline=d174.time.monotonic() + 30)
            finally:
                os.chmod(root, 0o700)

    @unittest.skipIf(os.name == "nt", "POSIX directory identity test")
    def test_lease_rechecks_common_directory_name_before_state_change(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            git = root / ".git"
            git.mkdir()
            package = root / "component"
            package.mkdir()
            lease = d174._PackageLease(root, package, {}, deadline=d174.time.monotonic() + 30)
            moved = root / ".git-moved"
            git.rename(moved)
            git.mkdir()
            try:
                with self.assertRaisesRegex(d174.GateError, "common Git metadata directory was replaced"):
                    lease.mark_dirty()
            finally:
                lease.close()

    @unittest.skipIf(os.name == "nt", "competing process test uses POSIX pipes")
    def test_package_lease_contends_across_processes(self):
        import select
        import subprocess

        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            (root / ".git").mkdir()
            package = root / "component"
            package.mkdir()
            module_path = pathlib.Path(d174.__file__).resolve()
            child = subprocess.Popen(
                [
                    sys.executable,
                    "-E",
                    "-s",
                    "-S",
                    "-c",
                    "import pathlib,sys,time;sys.path.insert(0,sys.argv[1]);import warrant_prebuilt as d;r=pathlib.Path(sys.argv[2]);p=pathlib.Path(sys.argv[3]);l=d._PackageLease(r,p,{},deadline=time.monotonic()+20);print('READY',flush=True);time.sleep(10);l.close()",
                    str(module_path.parent),
                    str(root),
                    str(package),
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
            )
            try:
                ready, _, _ = select.select([child.stdout], [], [], 5)
                self.assertTrue(ready, "lease holder failed to start")
                self.assertEqual(child.stdout.readline().strip(), "READY")
                with self.assertRaisesRegex(d174.GateError, "another D174 lifecycle"):
                    d174._PackageLease(root, package, {}, deadline=d174.time.monotonic() + 30)
            finally:
                child.terminate()
                child.communicate(timeout=5)


class WindowsLaunchFailure(unittest.TestCase):
    def test_windows_supervisor_uses_atomic_job_spawner_and_fails_closed(self):
        class Stream:
            def close(self):
                pass

        class Job:
            _handle = 7
            _kernel32 = object()

            def __init__(self):
                self.closed = False

            def terminate(self):
                pass

            def close(self):
                self.closed = True

        job = Job()
        cwd = pathlib.Path.cwd()
        executable = sys.executable
        module = mock.Mock()
        module.spawn_in_job.side_effect = OSError("atomic Job creation refused")
        with (
            mock.patch.object(d174.os, "name", "nt"),
            mock.patch.dict(sys.modules, {"warrant_process_windows": module}),
            mock.patch.object(d174, "_windows_guard", return_value=job),
            mock.patch.object(d174, "_job_active_count", return_value=0),
            mock.patch.object(d174.subprocess, "Popen", side_effect=AssertionError("no fallback Popen")),
        ):
            result = d174._run_windows(
                [executable],
                cwd=cwd,
                env={},
                deadline=d174.time.monotonic() + 10,
            )
        module.spawn_in_job.assert_called_once()
        self.assertIn("atomic Job creation refused", result[3] or "")
        self.assertTrue(job.closed)


if __name__ == "__main__":
    unittest.main()
