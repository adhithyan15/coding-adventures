"""Adversarial and fixture tests for VOS-D174's bounded pilot helpers."""
from __future__ import annotations

import ctypes
import json
import os
import pathlib
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))

import warrant_prebuilt as d174
import warrant_prebuilt_runner as runner

REFERENCE_MANIFEST = (
    pathlib.Path(__file__).resolve().parent
    / "fixtures"
    / "d174-vos-sched-fp-bitmap"
    / "test-manifest.json"
)
REFERENCE_MANIFEST_SHA256 = "0470265162ccc5bec8ed627b2532183c738cbdeb4a94fb7f7527aa36cb91999d"
REFERENCE_BINDINGS_SHA256 = "ef2ad9c08dd7fa74080c6197ea9350d1665f98921c24360243d935ae643f52d0"


class CargoConfigBoundary(unittest.TestCase):
    def test_d216_windows_sysroot_pin_requires_a_fixed_drive(self):
        candidate = pathlib.Path("/tmp/d174-sysroot/lib")
        with mock.patch.object(d174, "_windows_drive_type", return_value=3) as drive_type:
            d174._check_windows_fixed_drive_anchor(candidate)
        drive_type.assert_called_once_with(candidate.anchor)

        for drive_type_value in (None, 0, 1, 2, 4, 5, 6):
            with (
                self.subTest(drive_type=drive_type_value),
                mock.patch.object(
                    d174, "_windows_drive_type", return_value=drive_type_value
                ),
                self.assertRaisesRegex(d174.GateError, "requires a fixed drive"),
            ):
                d174._check_windows_fixed_drive_anchor(candidate)

        with (
            mock.patch.object(d174, "_windows_drive_type", side_effect=OSError("query failed")),
            self.assertRaisesRegex(d174.GateError, "cannot verify.*drive type"),
        ):
            d174._check_windows_fixed_drive_anchor(candidate)

    def test_refused_windows_path_reports_only_first_refused_added_entry(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            target = root / "target"
            target_deps = target / "debug" / "deps"
            target_deps.mkdir(parents=True)
            outside = root / "outside"
            outside.mkdir()
            after = root / "after"
            after.mkdir()
            runtime = root / "rust" / "lib"
            runtime.mkdir(parents=True)
            baseline = {"PATH": "/inherited"}
            actual = {
                "PATH": os.pathsep.join(
                    ("/inherited", str(target_deps), str(outside), str(after))
                )
            }
            with mock.patch.object(d174.sys, "platform", "win32"):
                with self.assertRaises(d174.GateError) as caught:
                    d174._validate_runner_environment(
                        baseline, actual, target, runtime_libdir=runtime
                    )
                message = str(caught.exception)
                self.assertIn("refused Windows PATH entry 2", message)
                self.assertIn(f"path={json.dumps(str(outside), ensure_ascii=True)}", message)
                self.assertIn("under_target=False", message)
                self.assertIn("equals_runtime_dir=False", message)
                self.assertIn("reparse_or_invalid=false", message)
                self.assertNotIn(
                    f"path={json.dumps(str(after), ensure_ascii=True)}", message
                )

                # An accepted target-local addition does not create a refusal
                # diagnostic or alter the existing allowlist behavior.
                d174._validate_runner_environment(
                    baseline,
                    {"PATH": os.pathsep.join(("/inherited", str(target_deps)))},
                    target,
                    runtime_libdir=runtime,
                )

    def test_refused_windows_ld_library_path_reports_only_first_refused_added_entry(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            target = root / "target"
            target_deps = target / "debug" / "deps"
            target_deps.mkdir(parents=True)
            tail = target / "debug" / "tail-secret"
            tail.mkdir(parents=True)
            runtime = root / "rust" / "lib"
            runtime.mkdir(parents=True)
            rejected = (
                root
                / "outside"
                / ("雪" * 70)
                / ("middle-" + "é" * 65)
                / ("layer-" + "尾" * 65)
                / ("last-" + "c" * 80)
            )
            rejected.mkdir(parents=True)
            rejected_text = str(rejected)
            self.assertGreater(len(rejected_text), 320)

            inherited_path = str(target_deps)
            baseline = {
                "PATH": "INHERITED_PATH_SECRET",
                "LD_LIBRARY_PATH": inherited_path,
                "API_TOKEN": "UNRELATED_ENV_SECRET",
            }
            actual = {
                **baseline,
                "LD_LIBRARY_PATH": os.pathsep.join(
                    (inherited_path, rejected_text, str(tail))
                ),
            }
            with mock.patch.object(d174.sys, "platform", "win32"):
                with self.assertRaises(d174.GateError) as caught:
                    d174._validate_runner_environment(
                        baseline, actual, target, runtime_libdir=runtime
                    )

                rendered, byte_count, digest = d174._bounded_path_preview(rejected_text)
                message = str(caught.exception)
                self.assertEqual(
                    message,
                    f"refused Windows LD_LIBRARY_PATH entry 1: path={rendered}; "
                    f"under_target=False; equals_runtime_dir=False; "
                    f"reparse_or_invalid=false; sysroot_lib_candidate=false; "
                    f"original_utf8_bytes={byte_count}; "
                    f"original_sha256={digest}",
                )
                self.assertLessEqual(len(rendered.encode("ascii")), 4096)
                self.assertEqual(byte_count, len(rejected_text.encode("utf-8")))
                self.assertEqual(
                    digest,
                    d174.hashlib.sha256(rejected_text.encode("utf-8")).hexdigest(),
                )
                self.assertEqual(
                    json.loads(rendered),
                    rejected_text[:160] + "...<truncated>..." + rejected_text[-160:],
                )
                for secret in (
                    "INHERITED_PATH_SECRET",
                    "UNRELATED_ENV_SECRET",
                    str(tail),
                    inherited_path,
                ):
                    self.assertNotIn(secret, message)

                # Existing target-local and exact-runtime additions remain accepted.
                d174._validate_runner_environment(
                    baseline,
                    {
                        **baseline,
                        "LD_LIBRARY_PATH": os.pathsep.join(
                            (inherited_path, str(target / "debug"), str(runtime))
                        ),
                    },
                    target,
                    runtime_libdir=runtime,
                )

            with mock.patch.object(d174.sys, "platform", "linux"):
                with self.assertRaises(d174.GateError) as non_windows:
                    d174._validate_runner_environment(
                        baseline, actual, target, runtime_libdir=runtime
                    )
                self.assertEqual(
                    str(non_windows.exception),
                    "Cargo added a runner search path outside the target tree and "
                    "pinned toolchain (ld_library_path)",
                )

    def test_windows_sysroot_lib_candidate_is_refusal_only_context(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            target = root / "target"
            target.mkdir()
            sysroot = root / "toolchain"
            sysroot.mkdir()
            sysroot_lib = sysroot / "lib"
            sysroot_lib.mkdir()
            outside = root / "outside"
            outside.mkdir()
            baseline = {
                "PATH": "INHERITED_PATH_SECRET",
                "LD_LIBRARY_PATH": "INHERITED_LD_SECRET",
                "OTHER_SECRET": "UNRELATED_SECRET",
            }

            with mock.patch.object(d174.sys, "platform", "win32"):
                self.assertTrue(
                    d174._is_windows_sysroot_lib_candidate(str(sysroot_lib), sysroot)
                )
                self.assertFalse(
                    d174._is_windows_sysroot_lib_candidate(str(outside), sysroot)
                )
                self.assertFalse(
                    d174._is_windows_sysroot_lib_candidate(
                        f"{sysroot}{os.sep}.{os.sep}lib", sysroot
                    )
                )
                self.assertFalse(
                    d174._is_windows_sysroot_lib_candidate(
                        str(sysroot_lib).swapcase(), sysroot
                    )
                )
                self.assertFalse(
                    d174._is_windows_sysroot_lib_candidate(str(sysroot_lib), None)
                )
                alias_candidate = f"{sysroot}{os.sep}.{os.sep}lib"
                with self.assertRaises(d174.GateError) as alias_refusal:
                    d174._validate_runner_environment(
                        baseline,
                        {
                            **baseline,
                            "LD_LIBRARY_PATH": (
                                baseline["LD_LIBRARY_PATH"]
                                + os.pathsep
                                + alias_candidate
                            ),
                        },
                        target,
                        sysroot=sysroot,
                    )
                self.assertNotIn("sysroot_lib_candidate=true", str(alias_refusal.exception))

                original_baseline = dict(baseline)
                messages = []
                for candidate, expected_hint, candidate_sysroot in (
                    (str(sysroot_lib), "true", sysroot),
                    (str(outside), "false", sysroot),
                    (str(outside), "false", None),
                ):
                    actual = {
                        **baseline,
                        "LD_LIBRARY_PATH": (
                            baseline["LD_LIBRARY_PATH"] + os.pathsep + candidate
                        ),
                    }
                    with self.assertRaises(d174.GateError) as caught:
                        d174._validate_runner_environment(
                            baseline,
                            actual,
                            target,
                            sysroot=candidate_sysroot,
                        )
                    message = str(caught.exception)
                    messages.append(message)
                    self.assertIn(
                        "refused Windows LD_LIBRARY_PATH entry 1:", message
                    )
                    self.assertIn(
                        f"sysroot_lib_candidate={expected_hint}", message
                    )
                    for secret in (
                        "INHERITED_PATH_SECRET",
                        "INHERITED_LD_SECRET",
                        "UNRELATED_SECRET",
                    ):
                        self.assertNotIn(secret, message)
                self.assertEqual(
                    [message.split(": path=", 1)[0] for message in messages],
                    ["refused Windows LD_LIBRARY_PATH entry 1"] * 3,
                )
                self.assertEqual(baseline, original_baseline)

                if os.name == "nt":
                    # Windows itself resolves case aliases, but the diagnostic
                    # candidate comparison must remain ordinal and fail closed.
                    case_variant = str(sysroot_lib).swapcase()
                    with self.assertRaises(d174.GateError) as caught:
                        d174._validate_runner_environment(
                            baseline,
                            {
                                **baseline,
                                "LD_LIBRARY_PATH": (
                                    baseline["LD_LIBRARY_PATH"]
                                    + os.pathsep
                                    + case_variant
                                ),
                            },
                            target,
                            sysroot=sysroot,
                        )
                    self.assertIn("sysroot_lib_candidate=false", str(caught.exception))

                real_lib = sysroot / "real-lib"
                real_lib.mkdir()
                sysroot_lib.rmdir()
                if os.name == "nt":
                    import _winapi

                    _winapi.CreateJunction(str(real_lib), str(sysroot_lib))
                else:
                    sysroot_lib.symlink_to(real_lib, target_is_directory=True)
                self.assertFalse(
                    d174._is_windows_sysroot_lib_candidate(str(sysroot_lib), sysroot)
                )
                with self.assertRaisesRegex(d174.GateError, "link or reparse point"):
                    d174._validate_runner_environment(
                        baseline,
                        {
                            **baseline,
                            "LD_LIBRARY_PATH": (
                                baseline["LD_LIBRARY_PATH"]
                                + os.pathsep
                                + str(sysroot_lib)
                            ),
                        },
                        target,
                        sysroot=sysroot,
                    )


    def test_bounded_path_preview_escapes_and_hashes_truncated_values(self):
        short = 'C:\\runner\\"child"\n雪'
        rendered, byte_count, digest = d174._bounded_path_preview(short)
        self.assertEqual(json.loads(rendered), short)
        self.assertLessEqual(len(rendered.encode("ascii")), 4096)
        self.assertIsNone(byte_count)
        self.assertIsNone(digest)

        long = "C:\\" + ("é" * 400) + "\\tail"
        rendered, byte_count, digest = d174._bounded_path_preview(long)
        self.assertLessEqual(len(rendered.encode("ascii")), 4096)
        preview = json.loads(rendered)
        self.assertEqual(preview, long[:160] + "...<truncated>..." + long[-160:])
        raw = long.encode("utf-8")
        self.assertEqual(byte_count, len(raw))
        self.assertEqual(digest, d174.hashlib.sha256(raw).hexdigest())

    def test_native_host_inputs_have_no_target_or_runner_override(self):
        config, paths = d174._cargo_config(d174.PACKAGE, dict(os.environ))
        self.assertTrue(paths)
        d174._reject_target_overrides(config, {})

    def test_build_target_presence_is_rejected_even_when_empty(self):
        for name in ("CARGO_BUILD_TARGET", "cargo_build_target"):
            with self.subTest(name=name), self.assertRaises(d174.GateError):
                d174._reject_target_overrides({}, {name: ""})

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

    def test_workspace_patch_and_dependency_indirection_are_refused(self):
        with self.assertRaisesRegex(d174.GateError, "workspace dependency-source"):
            d174._reject_workspace_source_overrides({"patch": {"crates-io": {}}})
        with self.assertRaisesRegex(d174.GateError, "workspace dependency indirection"):
            d174._reject_workspace_source_overrides({"workspace": {"dependencies": {"x": "1"}}})

    def test_workspace_membership_is_exact_for_the_bitmap_pilot(self):
        workspace = d174._parse_toml(d174.WORKSPACE / "Cargo.toml")
        d174._validate_workspace_membership(workspace)
        broken = {"workspace": {"resolver": "1", "members": ["vos-sched-fp-bitmap"]}}
        with self.assertRaisesRegex(d174.GateError, "membership or resolver"):
            d174._validate_workspace_membership(broken)

    def test_layered_rustflags_and_profile_override_flags_are_refused(self):
        merged = {}
        d174._deep_merge(merged, {"build": {"rustflags": ["-Copt-level=0"]}})
        d174._deep_merge(merged, {"build": {"rustflags": []}})
        with self.assertRaisesRegex(d174.GateError, "build.rustflags"):
            d174._reject_target_overrides(merged, {})
        for key in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS", "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS"):
            with self.subTest(key=key), self.assertRaises(d174.GateError):
                d174._reject_target_overrides({}, {key: "-Coverflow-checks=no"})

    def test_subject_target_layout_refuses_build_and_external_target_sources(self):
        document = d174._parse_toml(d174.PACKAGE / "Cargo.toml")
        d174._validate_closed_cargo_targets(d174.PACKAGE / "Cargo.toml", document, subject=True)
        mutated = json.loads(json.dumps(document))
        mutated["test"][0]["path"] = "../outside/warrant_evidence.rs"
        with self.assertRaisesRegex(d174.GateError, "closed D174 target roster"):
            d174._validate_closed_cargo_targets(d174.PACKAGE / "Cargo.toml", mutated, subject=True)
        mutated = json.loads(json.dumps(document))
        mutated["lib"]["path"] = "../outside/lib.rs"
        with self.assertRaisesRegex(d174.GateError, "library source path"):
            d174._validate_closed_cargo_targets(d174.PACKAGE / "Cargo.toml", mutated, subject=True)
        mutated = json.loads(json.dumps(document))
        mutated["package"]["build"] = "../outside/build.rs"
        with self.assertRaisesRegex(d174.GateError, "build-script"):
            d174._validate_closed_cargo_targets(d174.PACKAGE / "Cargo.toml", mutated, subject=True)
        with tempfile.TemporaryDirectory() as temporary:
            fake = pathlib.Path(temporary).resolve(strict=True)
            (fake / "build.rs").write_text("fn main() {}\n")
            with self.assertRaisesRegex(d174.GateError, "build.rs execution"):
                d174._validate_closed_cargo_targets(
                    fake / "Cargo.toml",
                    {"package": {"name": "fake", "version": "0.1.0"}},
                    subject=False,
                )

    @unittest.skipIf(os.name == "nt", "symlink alias test is POSIX-only")
    def test_inherited_loader_search_entries_cannot_change_through_a_link_alias(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            target = root / "target"
            (target / "debug" / "deps").mkdir(parents=True)
            original = root / "original"
            other = root / "other"
            original.mkdir()
            other.mkdir()
            alias = root / "alias"
            alias.symlink_to(other, target_is_directory=True)
            d174._validate_runner_environment(
                {"LD_LIBRARY_PATH": str(original)},
                {"LD_LIBRARY_PATH": str(original)},
                target,
            )
            with self.assertRaises(d174.GateError):
                d174._validate_runner_environment(
                    {"LD_LIBRARY_PATH": str(original)},
                    {"LD_LIBRARY_PATH": str(alias / ".." / "original")},
                    target,
                )

    def test_windows_target_tree_membership_handles_drive_and_unc_roots(self):
        target = pathlib.PureWindowsPath(r"D:\build\target")
        self.assertTrue(
            d174._is_target_tree_path(
                pathlib.PureWindowsPath(r"D:\build\target\debug\deps"), target
            )
        )
        self.assertFalse(
            d174._is_target_tree_path(
                pathlib.PureWindowsPath(r"D:\build\target-cache"), target
            )
        )
        self.assertFalse(
            d174._is_target_tree_path(
                pathlib.PureWindowsPath(r"C:\hostedtoolcache\rust\lib"), target
            )
        )
        self.assertFalse(
            d174._is_target_tree_path(
                pathlib.PureWindowsPath(r"\\server\share\target\deps"), target
            )
        )
        unc_target = pathlib.PureWindowsPath(r"\\server\share\build\target")
        self.assertTrue(
            d174._is_target_tree_path(
                pathlib.PureWindowsPath(r"\\server\share\build\target\deps"),
                unc_target,
            )
        )
        self.assertFalse(
            d174._is_target_tree_path(
                pathlib.PureWindowsPath(r"\\server\other-share\build\target\deps"),
                unc_target,
            )
        )

    @unittest.skipUnless(
        os.name == "nt", "native cross-volume containment requires Windows"
    )
    def test_native_cross_drive_runtime_pin_is_separate_from_target_membership(self):
        with tempfile.TemporaryDirectory(dir=d174.PACKAGE) as temporary:
            target = pathlib.Path(temporary).resolve(strict=True) / "target"
            deps = target / "debug" / "deps"
            deps.mkdir(parents=True)
            runtime = pathlib.Path(sys.executable).resolve(strict=True).parent
            if (
                not target.drive
                or not runtime.drive
                or target.drive.casefold() == runtime.drive.casefold()
            ):
                self.skipTest(
                    "the Windows runner does not provide distinct target/runtime volumes"
                )

            target_entry = str(deps)
            exact_runtime = str(runtime)
            self.assertTrue(
                d174._is_target_tree_path(
                    deps.resolve(strict=True), target.resolve(strict=True)
                )
            )
            self.assertFalse(
                d174._is_target_tree_path(runtime, target.resolve(strict=True))
            )

            d174._validate_runner_environment(
                {"PATH": ""},
                {"PATH": os.pathsep.join((target_entry, exact_runtime))},
                target,
                runtime,
            )
            with self.assertRaises(d174.GateError) as caught:
                d174._validate_runner_environment(
                    {"PATH": ""},
                    {"PATH": os.pathsep.join((target_entry, str(runtime.parent)))},
                    target,
                    runtime,
                )
            message = str(caught.exception)
            self.assertIn("refused Windows PATH entry 2", message)
            self.assertIn(
                f"path={json.dumps(str(runtime.parent), ensure_ascii=True)}", message
            )
            self.assertIn("under_target=False", message)
            self.assertIn("equals_runtime_dir=False", message)
            self.assertIn("reparse_or_invalid=false", message)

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

    def test_uncreated_cargo_target_dir_is_kept_as_an_absolute_prospective_path(self):
        with tempfile.TemporaryDirectory() as temporary:
            prospective = pathlib.Path(temporary).resolve(strict=True) / "not-created" / "target"
            target = d174._artifact_target_dir({}, {"CARGO_TARGET_DIR": str(prospective)})
            self.assertEqual(target, prospective)
            self.assertFalse(target.exists())
            d174._check_existing_ancestors(target)

    def test_duplicate_or_recursive_config_input_fails_closed(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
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
            root = pathlib.Path(temporary).resolve(strict=True)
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

    def test_local_graph_refuses_new_path_dependency(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            app, first, second = (root / name for name in ("app", "first", "second"))
            for package, name in ((app, "app"), (first, "first"), (second, "second")):
                package.mkdir()
                (package / "Cargo.toml").write_text(
                    f'[package]\nname = "{name}"\nversion = "0.1.0"\n'
                )
            (app / "Cargo.toml").write_text(
                '[package]\nname="app"\nversion="0.1.0"\n'
                '[dependencies]\nfirst={path="../first"}\n'
            )
            (first / "Cargo.toml").write_text(
                '[package]\nname="first"\nversion="0.1.0"\n'
                '[dependencies]\nsecond={path="../second"}\n'
            )
            expected = {"first": first, "second": second}
            self.assertEqual(
                [row[0] for row in d174._local_dependency_packages(app / "Cargo.toml", expected_roots=expected)],
                ["first", "second"],
            )
            extra = root / "extra"
            extra.mkdir()
            (extra / "Cargo.toml").write_text(
                '[package]\nname="extra"\nversion="0.1.0"\n'
            )
            (first / "Cargo.toml").write_text(
                '[package]\nname="first"\nversion="0.1.0"\n'
                '[dependencies]\nsecond={path="../second"}\nextra={path="../extra"}\n'
            )
            with self.assertRaisesRegex(d174.GateError, "unsupported local Cargo dependency"):
                d174._local_dependency_packages(app / "Cargo.toml", expected_roots=expected)
            (first / "Cargo.toml").write_text(
                '[package]\nname="first"\nversion="0.1.0"\n'
                '[dependencies]\nsecond="0.1"\n'
            )
            with self.assertRaisesRegex(d174.GateError, "non-path Cargo dependency source"):
                d174._local_dependency_packages(app / "Cargo.toml", expected_roots=expected)

    def test_cargo_path_package_ids_and_subject_manifest_match_metadata(self):
        observed_subjects = []
        original = d174._validate_closed_cargo_targets

        def capture(manifest, document, *, subject):
            observed_subjects.append((manifest, subject))
            return original(manifest, document, subject=subject)

        with mock.patch.object(d174, "_validate_closed_cargo_targets", side_effect=capture):
            rows = d174._local_dependency_packages()
        self.assertIn((d174.PACKAGE / "Cargo.toml", True), observed_subjects)
        self.assertTrue(any(subject for _manifest, subject in observed_subjects))
        ids = {d174._cargo_package_id(name, root, version) for name, root, _manifest, version in rows}
        self.assertIn(
            f"path+{(d174.WORKSPACE / 'sha256').resolve().as_uri()}#coding_adventures_sha256@0.1.0",
            ids,
        )
        self.assertIn(
            f"path+{(d174.WORKSPACE / 'vos-sched-contract').resolve().as_uri()}#0.1.0",
            ids,
        )
        self.assertEqual(
            d174._cargo_package_id("vos-sched-fp-bitmap", d174.PACKAGE, "0.1.0"),
            f"path+{d174.PACKAGE.resolve().as_uri()}#0.1.0",
        )

    @unittest.skipIf(os.name == "nt", "symlink component test is POSIX-only")
    def test_local_dependency_resolution_does_not_hide_symlink_components(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            base = root / "app"
            base.mkdir()
            dependency = root / "dependency"
            dependency.mkdir()
            alias = root / "alias"
            alias.symlink_to(dependency, target_is_directory=True)
            self.assertEqual(d174._resolve_local_dependency(base, "../dependency"), dependency)
            with self.assertRaisesRegex(d174.GateError, "link or reparse"):
                d174._resolve_local_dependency(base, "../alias")

    def test_runner_accepts_only_target_local_cargo_search_path_additions(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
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
            refusal = (
                "refused Windows LD_LIBRARY_PATH entry 1:"
                if sys.platform == "win32"
                else "outside the target tree"
            )
            with self.assertRaisesRegex(d174.GateError, refusal):
                d174._validate_runner_environment(
                    baseline,
                    {
                        "PATH": "/usr/bin",
                        "LD_LIBRARY_PATH": f"{outside}{os.pathsep}/usr/lib",
                    },
                    target,
                    runtime_libdir,
                )

    def test_windows_rustc_path_lines_are_exact_ordered_and_bound_to_host(self):
        host = "x86_64-pc-windows-msvc"
        sysroot = r"C:\Users\runneradmin\.rustup\toolchains\1.100.0-x86_64-pc-windows-msvc"
        target_lib = sysroot + rf"\lib\rustlib\{host}\lib"
        for raw in (
            f"{sysroot}\n{target_lib}\n".encode(),
            f"{sysroot}\r\n{target_lib}\r\n".encode(),
            f"{sysroot}\n{target_lib}".encode(),
            f"C:\\\nC:\\altlib\\rustlib\\{host}\\lib\n".encode(),
        ):
            parsed = d174._parse_windows_rustc_lines(raw, host)
            if raw.startswith(b"C:\\\n"):
                self.assertEqual(
                    parsed,
                    ("C:\\", rf"C:\altlib\rustlib\{host}\lib"),
                )
            else:
                self.assertEqual(parsed, (sysroot, target_lib))

        bad_outputs = (
            b"",
            f"{sysroot}\n".encode(),
            f"{target_lib}\n{sysroot}\n".encode(),
            f"{sysroot}\n{sysroot}\\lib\\rustlib\\other-host\\lib\n".encode(),
            f"{sysroot}\nD:\\other\\rustlib\\{host}\\lib\n".encode(),
            f"{sysroot}\\..\\other\n{target_lib}\n".encode(),
            f"{sysroot}\\\\bin\n{target_lib}\n".encode(),
            f"{sysroot}\\\n{target_lib}\n".encode(),
            f"{sysroot}\n{target_lib}\nextra\n".encode(),
            f"{sysroot}\n{target_lib}\n\n".encode(),
            f"{sysroot}\n{target_lib}\rX".encode(),
            f"{sysroot}\n{target_lib}\n".encode()[:-1] + b"\xff\n",
            f"C:relative\n{target_lib}\n".encode(),
            f"\\\\server\\share\\toolchain\n{target_lib}\n".encode(),
            f"\\\\?\\C:\\toolchain\n{target_lib}\n".encode(),
            f"C:/toolchain\n{target_lib}\n".encode(),
            f"C:\\Rust\\toolchain\nC:\\rust\\toolchain\\lib\\rustlib\\{host}\\lib\n".encode(),
        )
        for raw in bad_outputs:
            with self.subTest(raw=raw), self.assertRaises(d174.GateError):
                d174._parse_windows_rustc_lines(raw, host)

    @unittest.skipUnless(os.name == "nt", "native Windows directory identity checks")
    def test_windows_rustc_paths_require_canonical_reparse_free_directories(self):
        host = "x86_64-pc-windows-msvc"
        with tempfile.TemporaryDirectory(dir=d174.PACKAGE) as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            sysroot = root / "toolchain"
            target_lib = sysroot / "lib64" / "rustlib" / host / "lib"
            sysroot_bin = sysroot / "bin"
            sysroot_lib = sysroot / "lib"
            target_lib.mkdir(parents=True)
            sysroot_bin.mkdir()
            sysroot_lib.mkdir()
            raw = f"{sysroot}\n{target_lib}\n".encode()
            parsed_root, parsed_target, parsed_bin, parsed_lib = (
                d174._parse_windows_rustc_paths(raw, host)
            )
            self.assertEqual(parsed_root, sysroot)
            self.assertEqual(parsed_target, target_lib)
            self.assertEqual(parsed_bin, sysroot_bin)
            self.assertEqual(parsed_lib, sysroot / "lib")
            for drive_type in (None, 2, 4):
                with mock.patch.object(d174, "_windows_drive_type", return_value=drive_type):
                    _root, _runtime, _bin, unsafe_lib = d174._parse_windows_rustc_paths(
                        raw, host
                    )
                self.assertIsNone(unsafe_lib, f"drive type {drive_type} must not authorize D216")
            with (
                mock.patch.object(d174, "_no_link_component", return_value=False),
                self.assertRaisesRegex(d174.GateError, "drive anchor is a link or reparse"),
            ):
                d174._parse_windows_rustc_paths(raw, host)

            # The root prefix comparison is byte/case sensitive even on a
            # case-insensitive Windows filesystem.
            alternate_case_root = str(sysroot).swapcase()
            alternate_case_target = (
                alternate_case_root + rf"\lib64\rustlib\{host}\lib"
            )
            with self.assertRaisesRegex(d174.GateError, "outside its reported sysroot"):
                d174._parse_windows_rustc_lines(
                    f"{sysroot}\n{alternate_case_target}\n".encode(), host
                )
            with self.assertRaisesRegex(d174.GateError, "canonical path spelling"):
                d174._parse_windows_rustc_paths(
                    f"{alternate_case_root}\n{alternate_case_target}\n".encode(),
                    host,
                )

            sysroot_bin.rmdir()
            parsed_root, parsed_target, parsed_bin, parsed_lib = d174._parse_windows_rustc_paths(
                raw, host
            )
            self.assertEqual(parsed_root, sysroot)
            self.assertEqual(parsed_target, target_lib)
            self.assertIsNone(parsed_bin)
            self.assertEqual(parsed_lib, sysroot / "lib")

            real_bin = sysroot / "real-bin"
            real_bin.mkdir()
            import _winapi

            _winapi.CreateJunction(str(real_bin), str(sysroot_bin))
            _parsed_root, _parsed_target, parsed_bin, parsed_lib = d174._parse_windows_rustc_paths(
                raw, host
            )
            self.assertIsNone(parsed_bin)
            self.assertEqual(parsed_lib, sysroot / "lib")

            alias_root = root / "toolchain-alias"
            _winapi.CreateJunction(str(sysroot), str(alias_root))
            alias_target = alias_root / "lib64" / "rustlib" / host / "lib"
            with self.assertRaisesRegex(d174.GateError, "link or reparse"):
                d174._parse_windows_rustc_paths(
                    f"{alias_root}\n{alias_target}\n".encode(), host
                )

    @unittest.skipUnless(os.name == "nt", "native Windows short-name alias checks")
    def test_windows_rustc_paths_reject_short_name_aliases(self):
        import ctypes
        import ntpath

        with tempfile.TemporaryDirectory(dir=d174.PACKAGE) as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            sysroot = root / "toolchain-with-a-long-name"
            target_lib = sysroot / "lib" / "rustlib" / "x86_64-pc-windows-msvc" / "lib"
            target_lib.mkdir(parents=True)
            (sysroot / "bin").mkdir()
            get_short_path_name = ctypes.windll.kernel32.GetShortPathNameW
            buffer = ctypes.create_unicode_buffer(32768)
            length = get_short_path_name(str(sysroot), buffer, len(buffer))
            if not length or buffer.value == str(sysroot):
                self.skipTest("the Windows volume does not expose an 8.3 short-name alias")
            short_root = buffer.value
            short_target = ntpath.join(
                short_root, "lib", "rustlib", "x86_64-pc-windows-msvc", "lib"
            )
            with self.assertRaisesRegex(d174.GateError, "canonical path spelling"):
                d174._parse_windows_rustc_paths(
                    f"{short_root}\n{short_target}\n".encode(),
                    "x86_64-pc-windows-msvc",
                )

    def test_host_facts_uses_one_bounded_combined_windows_path_query(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            rustc = root / "rustc.exe"
            cargo = root / "cargo.exe"
            rustc.write_text("tool placeholder\n")
            cargo.write_text("tool placeholder\n")
            sysroot = root / "toolchain"
            sysroot_lib = sysroot / "lib"
            runtime_libdir = sysroot / "lib" / "rustlib" / "x86_64-pc-windows-msvc" / "lib"
            sysroot_bin = sysroot / "bin"
            runtime_libdir.mkdir(parents=True)
            sysroot_bin.mkdir()
            # The runtime libdir creates the sysroot/lib parent used for the
            # optional D216 pin.
            outputs = [
                b"rustc 1.100.0\nhost: x86_64-pc-windows-msvc\nrelease: 1.100.0\n",
                b"cargo 1.100.0\n",
                b"checked paths\n",
            ]
            calls = []

            def run_guarded(argv, **kwargs):
                calls.append((list(argv), kwargs))
                return 0, outputs[len(calls) - 1], b"", None, False, False, True

            with (
                mock.patch.object(d174.sys, "platform", "win32"),
                mock.patch.object(d174.shutil, "which", side_effect=[str(rustc), str(cargo)]),
                mock.patch.object(
                    d174,
                    "_parse_windows_rustc_paths",
                    return_value=(sysroot, runtime_libdir, sysroot_bin, sysroot_lib),
                ) as parse_paths,
            ):
                facts = d174._host_facts(
                    {"PATH": str(root)},
                    {},
                    deadline=d174.time.monotonic() + 60,
                    run_guarded=run_guarded,
                )
            self.assertEqual(len(calls), 3)
            self.assertEqual(
                calls[2][0][1:],
                [
                    "--print",
                    "sysroot",
                    "--print",
                    "target-libdir",
                    "--target",
                    "x86_64-pc-windows-msvc",
                ],
            )
            self.assertLessEqual(calls[2][1]["max_bytes"], 64 * 1024)
            self.assertEqual(parse_paths.call_args.args, (b"checked paths\n", "x86_64-pc-windows-msvc"))
            self.assertEqual(facts["sysroot"], str(sysroot))
            self.assertEqual(facts["runtime_libdir"], str(runtime_libdir))
            self.assertEqual(facts["sysroot_bindir"], str(sysroot_bin))
            self.assertEqual(facts["sysroot_libdir"], str(sysroot_lib))

    def test_windows_sysroot_lib_pin_is_exact_and_closed(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            target = root / "target"
            target.mkdir()
            sysroot = root / "toolchain"
            pin = sysroot / "lib"
            pin.mkdir(parents=True)
            runtime = sysroot / "lib64" / "rustlib" / "x86_64-pc-windows-msvc" / "lib"
            runtime.mkdir(parents=True)
            sibling = root / "sibling"
            sibling.mkdir()
            child = pin / "child"
            child.mkdir()
            outside = root / "outside"
            outside.mkdir()
            baseline = {"PATH": "/inherited", "LD_LIBRARY_PATH": ""}
            host = "x86_64-pc-windows-msvc"

            with (
                mock.patch.object(d174.sys, "platform", "win32"),
                mock.patch.object(d174, "_windows_drive_type", return_value=3),
            ):
                d174._validate_runner_environment(
                    baseline,
                    {"PATH": "/inherited", "LD_LIBRARY_PATH": str(pin)},
                    target,
                    runtime_libdir=runtime,
                    sysroot_libdir=pin,
                    sysroot=sysroot,
                    host=host,
                )
                with self.assertRaisesRegex(d174.GateError, "repeated the pinned sysroot library"):
                    d174._validate_runner_environment(
                        baseline,
                        {"PATH": "/inherited", "LD_LIBRARY_PATH": os.pathsep.join((str(pin), str(pin)))},
                        target,
                        runtime_libdir=runtime,
                        sysroot_libdir=pin,
                        sysroot=sysroot,
                        host=host,
                    )

                # An inherited exact pin is preserved; Cargo cannot append a
                # second copy consumed after the unchanged baseline sequence.
                inherited_pin = {"PATH": "/inherited", "LD_LIBRARY_PATH": str(pin)}
                d174._validate_runner_environment(
                    inherited_pin,
                    inherited_pin,
                    target,
                    runtime_libdir=runtime,
                    sysroot_libdir=pin,
                    sysroot=sysroot,
                    host=host,
                )
                with self.assertRaisesRegex(d174.GateError, "repeated the pinned sysroot library"):
                    d174._validate_runner_environment(
                        inherited_pin,
                        {"PATH": "/inherited", "LD_LIBRARY_PATH": os.pathsep.join((str(pin), str(pin)))},
                        target,
                        runtime_libdir=runtime,
                        sysroot_libdir=pin,
                        sysroot=sysroot,
                        host=host,
                    )

                for bad_host, key, entry in (
                    ("aarch64-pc-windows-msvc", "LD_LIBRARY_PATH", str(pin)),
                    (host, "ld_library_path", str(pin)),
                    (host, "LD_LIBRARY_PATH", str(sibling)),
                    (host, "LD_LIBRARY_PATH", str(child)),
                    (host, "LD_LIBRARY_PATH", str(outside)),
                ):
                    with self.subTest(host=bad_host, key=key, entry=entry), self.assertRaises(d174.GateError):
                        d174._validate_runner_environment(
                            baseline,
                            {"PATH": "/inherited", key: entry},
                            target,
                            runtime_libdir=runtime,
                            sysroot_libdir=pin,
                            sysroot=sysroot,
                            host=bad_host,
                        )

                alias = root / "toolchain-lib-alias"
                if os.name == "nt":
                    import _winapi

                    _winapi.CreateJunction(str(pin), str(alias))
                else:
                    alias.symlink_to(pin, target_is_directory=True)
                with self.assertRaises(d174.GateError):
                    d174._validate_runner_environment(
                        baseline,
                        {"PATH": "/inherited", "LD_LIBRARY_PATH": str(alias)},
                        target,
                        runtime_libdir=runtime,
                        sysroot_libdir=alias,
                        sysroot=sysroot,
                        host=host,
                    )

                for environment in (
                    {"PATH": "/inherited", "LD_LIBRARY_PATH": "", "ld_library_path": ""},
                    {"PATH": "/inherited", "LD_LIBRARY_PATH": "", "Ld_Library_Path": ""},
                ):
                    with self.subTest(environment=environment), self.assertRaisesRegex(
                        d174.GateError, "casefold-colliding LD_LIBRARY_PATH"
                    ):
                        d174._validate_runner_environment(
                            baseline,
                        environment,
                            target,
                            sysroot_libdir=pin,
                            sysroot=sysroot,
                            host=host,
                        )
                with self.assertRaisesRegex(
                    d174.GateError, "approved Windows environment has casefold-colliding"
                ):
                    d174._validate_runner_environment(
                        {
                            "PATH": "/inherited",
                            "LD_LIBRARY_PATH": "",
                            "ld_library_path": "",
                        },
                        baseline,
                        target,
                        runtime_libdir=runtime,
                        sysroot_libdir=pin,
                        sysroot=sysroot,
                        host=host,
                    )

                # The exact new pin is also checked when the runner receipt
                # is replayed, with the same environment and native facts.
                executable = root / "warrant_evidence.exe"
                executable.write_bytes(b"fixture")
                ready = {
                    "argv": [],
                    "cwd": str(root),
                    "environment": {"PATH": "/inherited", "LD_LIBRARY_PATH": str(pin)},
                    "executable": str(executable.absolute()),
                    "nonce": "a" * 64,
                    "runner_started_monotonic": 1.0,
                    "executable_size": 7,
                    "executable_sha256": d174.hashlib.sha256(b"fixture").hexdigest(),
                }
                d174._validate_ready(
                    ready,
                    nonce="a" * 64,
                    package=root,
                    executable=executable,
                    env_snapshot=baseline,
                    target_dir=target,
                    runtime_libdir=runtime,
                    sysroot_libdir=pin,
                    sysroot_bindir=None,
                    sysroot=sysroot,
                    host=host,
                    artifact_size=7,
                    artifact_sha256=d174.hashlib.sha256(b"fixture").hexdigest(),
                )
                ready["environment"]["LD_LIBRARY_PATH"] = str(pin.parent / "outside")
                with self.assertRaises(d174.GateError):
                    d174._validate_ready(
                        ready,
                        nonce="a" * 64,
                        package=root,
                        executable=executable,
                        env_snapshot=baseline,
                        target_dir=target,
                        runtime_libdir=runtime,
                        sysroot_libdir=pin,
                        sysroot_bindir=None,
                        sysroot=sysroot,
                        host=host,
                        artifact_size=7,
                        artifact_sha256=d174.hashlib.sha256(b"fixture").hexdigest(),
                    )

    def test_d216_negative_case_table_replays_at_both_validation_boundaries(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            target = root / "target"
            target.mkdir()
            sysroot = root / "toolchain"
            pin = sysroot / "lib"
            pin.mkdir(parents=True)
            runtime = sysroot / "lib64" / "rustlib" / "x86_64-pc-windows-msvc" / "lib"
            runtime.mkdir(parents=True)
            sibling = root / "sibling"
            sibling.mkdir()
            child = pin / "child"
            child.mkdir()
            outside = root / "outside"
            outside.mkdir()
            alias = root / "pin-alias"
            if os.name == "nt":
                import _winapi

                _winapi.CreateJunction(str(pin), str(alias))
            else:
                alias.symlink_to(pin, target_is_directory=True)

            host = "x86_64-pc-windows-msvc"
            baseline = {"PATH": "/inherited", "LD_LIBRARY_PATH": ""}
            inherited_pin = {"PATH": "/inherited", "LD_LIBRARY_PATH": str(pin)}
            cases = (
                ("sibling", baseline, {"PATH": "/inherited", "LD_LIBRARY_PATH": str(sibling)}, host, pin),
                ("child", baseline, {"PATH": "/inherited", "LD_LIBRARY_PATH": str(child)}, host, pin),
                ("outside", baseline, {"PATH": "/inherited", "LD_LIBRARY_PATH": str(outside)}, host, pin),
                ("alias", baseline, {"PATH": "/inherited", "LD_LIBRARY_PATH": str(alias)}, host, pin),
                ("wrong host", baseline, {"PATH": "/inherited", "LD_LIBRARY_PATH": str(pin)}, "aarch64-pc-windows-msvc", pin),
                ("wrong key", baseline, {"PATH": "/inherited", "ld_library_path": str(pin)}, host, pin),
                ("duplicate", baseline, {"PATH": "/inherited", "LD_LIBRARY_PATH": os.pathsep.join((str(pin), str(pin)))}, host, pin),
                ("baseline pin plus extra", inherited_pin, {"PATH": "/inherited", "LD_LIBRARY_PATH": os.pathsep.join((str(pin), str(pin)))}, host, pin),
                ("actual key collision", baseline, {"PATH": "/inherited", "LD_LIBRARY_PATH": "", "ld_library_path": str(pin)}, host, pin),
                ("baseline key collision", {"PATH": "/inherited", "LD_LIBRARY_PATH": "", "ld_library_path": ""}, {"PATH": "/inherited", "LD_LIBRARY_PATH": ""}, host, pin),
            )
            executable = root / "warrant_evidence.exe"
            executable.write_bytes(b"fixture")
            digest = d174.hashlib.sha256(b"fixture").hexdigest()

            def validate_ready(expected, actual, candidate_host, candidate_pin):
                ready = {
                    "argv": [],
                    "cwd": str(root),
                    "environment": actual,
                    "executable": str(executable.absolute()),
                    "nonce": "b" * 64,
                    "runner_started_monotonic": 1.0,
                    "executable_size": 7,
                    "executable_sha256": digest,
                }
                d174._validate_ready(
                    ready,
                    nonce="b" * 64,
                    package=root,
                    executable=executable,
                    env_snapshot=expected,
                    target_dir=target,
                    runtime_libdir=runtime,
                    sysroot_libdir=candidate_pin,
                    sysroot_bindir=None,
                    sysroot=sysroot,
                    host=candidate_host,
                    artifact_size=7,
                    artifact_sha256=digest,
                )

            with (
                mock.patch.object(d174.sys, "platform", "win32"),
                mock.patch.object(d174, "_windows_drive_type", return_value=3),
            ):
                for label, expected, actual, candidate_host, candidate_pin in cases:
                    with self.subTest(boundary="runner", case=label), self.assertRaises(d174.GateError):
                        d174._validate_runner_environment(
                            expected,
                            actual,
                            target,
                            runtime_libdir=runtime,
                            sysroot_libdir=candidate_pin,
                            sysroot=sysroot,
                            host=candidate_host,
                        )
                    with self.subTest(boundary="ready", case=label), self.assertRaises(d174.GateError):
                        validate_ready(expected, actual, candidate_host, candidate_pin)

    def test_d216_ready_revalidation_rejects_pin_changed_to_non_directory(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            target = root / "target"
            target.mkdir()
            sysroot = root / "toolchain"
            pin = sysroot / "lib"
            pin.mkdir(parents=True)
            runtime = sysroot / "lib64" / "rustlib" / "x86_64-pc-windows-msvc" / "lib"
            runtime.mkdir(parents=True)
            baseline = {"PATH": "/inherited", "LD_LIBRARY_PATH": ""}
            actual = {"PATH": "/inherited", "LD_LIBRARY_PATH": str(pin)}
            executable = root / "warrant_evidence.exe"
            executable.write_bytes(b"fixture")
            digest = d174.hashlib.sha256(b"fixture").hexdigest()

            with (
                mock.patch.object(d174.sys, "platform", "win32"),
                mock.patch.object(d174, "_windows_drive_type", return_value=3),
            ):
                d174._validate_runner_environment(
                    baseline,
                    actual,
                    target,
                    runtime_libdir=runtime,
                    sysroot_libdir=pin,
                    sysroot=sysroot,
                    host="x86_64-pc-windows-msvc",
                )
                pin.rmdir()
                pin.write_text("replaced by a regular file\n", encoding="utf-8")
                ready = {
                    "argv": [],
                    "cwd": str(root),
                    "environment": actual,
                    "executable": str(executable.absolute()),
                    "nonce": "c" * 64,
                    "runner_started_monotonic": 1.0,
                    "executable_size": 7,
                    "executable_sha256": digest,
                }
                with self.assertRaises(d174.GateError):
                    d174._validate_ready(
                        ready,
                        nonce="c" * 64,
                        package=root,
                        executable=executable,
                        env_snapshot=baseline,
                        target_dir=target,
                        runtime_libdir=runtime,
                        sysroot_libdir=pin,
                        sysroot_bindir=None,
                        sysroot=sysroot,
                        host="x86_64-pc-windows-msvc",
                        artifact_size=7,
                        artifact_sha256=digest,
                    )

    @unittest.skipUnless(os.name == "nt", "native Windows junction revalidation")
    def test_d216_ready_revalidation_rejects_pin_changed_to_junction(self):
        with tempfile.TemporaryDirectory(dir=d174.PACKAGE) as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            target = root / "target"
            target.mkdir()
            sysroot = root / "toolchain"
            pin = sysroot / "lib"
            pin.mkdir(parents=True)
            runtime = sysroot / "lib64" / "rustlib" / "x86_64-pc-windows-msvc" / "lib"
            runtime.mkdir(parents=True)
            baseline = {"PATH": str(root), "LD_LIBRARY_PATH": ""}
            actual = {"PATH": str(root), "LD_LIBRARY_PATH": str(pin)}
            executable = root / "warrant_evidence.exe"
            executable.write_bytes(b"fixture")
            digest = d174.hashlib.sha256(b"fixture").hexdigest()
            d174._validate_runner_environment(
                baseline,
                actual,
                target,
                runtime_libdir=runtime,
                sysroot_libdir=pin,
                sysroot=sysroot,
                host="x86_64-pc-windows-msvc",
            )
            pin.rmdir()
            real = sysroot / "real-lib"
            real.mkdir()
            import _winapi

            _winapi.CreateJunction(str(real), str(pin))
            ready = {
                "argv": [],
                "cwd": str(root),
                "environment": actual,
                "executable": str(executable.absolute()),
                "nonce": "d" * 64,
                "runner_started_monotonic": 1.0,
                "executable_size": 7,
                "executable_sha256": digest,
            }
            with self.assertRaises(d174.GateError):
                d174._validate_ready(
                    ready,
                    nonce="d" * 64,
                    package=root,
                    executable=executable,
                    env_snapshot=baseline,
                    target_dir=target,
                    runtime_libdir=runtime,
                    sysroot_libdir=pin,
                    sysroot_bindir=None,
                    sysroot=sysroot,
                    host="x86_64-pc-windows-msvc",
                    artifact_size=7,
                    artifact_sha256=digest,
                )

    def test_windows_path_admits_one_exact_sysroot_bin_and_keeps_other_paths_closed(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            target = root / "target"
            target_deps = target / "debug" / "deps"
            target_deps.mkdir(parents=True)
            inherited = root / "inherited"
            inherited.mkdir()
            sysroot = root / "toolchain"
            sysroot_bin = sysroot / "bin"
            sysroot_bin.mkdir(parents=True)
            outside = root / "outside"
            outside.mkdir()
            baseline = {"PATH": str(inherited), "LD_LIBRARY_PATH": ""}

            with mock.patch.object(d174.sys, "platform", "win32"):
                d174._validate_runner_environment(
                    baseline,
                    {
                        "PATH": os.pathsep.join(
                            (str(inherited), str(target_deps), str(sysroot_bin))
                        ),
                        "LD_LIBRARY_PATH": "",
                    },
                    target,
                    sysroot_bindir=sysroot_bin,
                )
                with self.assertRaisesRegex(d174.GateError, "repeated the pinned sysroot bin"):
                    d174._validate_runner_environment(
                        baseline,
                        {
                            "PATH": os.pathsep.join(
                                (str(inherited), str(sysroot_bin), str(sysroot_bin))
                            ),
                            "LD_LIBRARY_PATH": "",
                        },
                        target,
                        sysroot_bindir=sysroot_bin,
                    )
                for candidate in (
                    f"{sysroot_bin.parent}{os.sep}.{os.sep}bin",
                    str(outside),
                ):
                    with self.subTest(candidate=candidate), self.assertRaises(d174.GateError):
                        d174._validate_runner_environment(
                            baseline,
                            {"PATH": os.pathsep.join((str(inherited), candidate)), "LD_LIBRARY_PATH": ""},
                            target,
                            sysroot_bindir=sysroot_bin,
                        )
                with self.assertRaisesRegex(d174.GateError, "refused Windows LD_LIBRARY_PATH entry 1:"):
                    d174._validate_runner_environment(
                        baseline,
                        {
                            "PATH": str(inherited),
                            "LD_LIBRARY_PATH": str(sysroot_bin),
                        },
                        target,
                        sysroot_bindir=sysroot_bin,
                    )
                with self.assertRaises(d174.GateError):
                    d174._validate_runner_environment(
                        baseline,
                        {
                            "PATH": os.pathsep.join((str(inherited), str(sysroot_bin))),
                            "LD_LIBRARY_PATH": "",
                        },
                        target,
                    )

            alias = root / "toolchain-link"
            if os.name == "nt":
                import _winapi

                _winapi.CreateJunction(str(sysroot_bin), str(alias))
            else:
                alias.symlink_to(sysroot_bin, target_is_directory=True)
            with (
                mock.patch.object(d174.sys, "platform", "win32"),
                self.assertRaisesRegex(d174.GateError, "link or reparse"),
            ):
                d174._validate_runner_environment(
                    baseline,
                    {"PATH": os.pathsep.join((str(inherited), str(alias))), "LD_LIBRARY_PATH": ""},
                    target,
                    sysroot_bindir=alias,
                )

    @unittest.skipUnless(sys.platform == "linux", "Linux rustc path facts are POSIX-only")
    def test_linux_rustc_path_facts_are_strict_and_ordered(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            sysroot = root / "toolchain"
            target_lib = sysroot / "lib" / "rustlib" / "x86_64-unknown-linux-gnu" / "lib"
            target_lib.mkdir(parents=True)
            facts = (
                f"{sysroot}\n{target_lib}\n".encode(),
                f"{sysroot}\r\n{target_lib}\r\n".encode(),
            )
            for raw in facts:
                with self.subTest(raw=raw[-2:]):
                    parsed_root, parsed_target, parsed_sysroot_lib = (
                        d174._parse_linux_rustc_paths(raw, "x86_64-unknown-linux-gnu")
                    )
                    self.assertEqual(parsed_root, sysroot)
                    self.assertEqual(parsed_target, target_lib)
                    self.assertEqual(parsed_sysroot_lib, sysroot / "lib")

            bad_outputs = (
                b"",
                f"{sysroot}\n".encode(),
                f"{target_lib}\n{sysroot}\n".encode(),
                f"{sysroot}\n{sysroot / 'lib' / 'rustlib' / 'other-host' / 'lib'}\n".encode(),
                f"{sysroot}\n{target_lib}\nextra\n".encode(),
                f"{sysroot}\n{target_lib}\n\n".encode(),
                f"{sysroot}/../toolchain\n{target_lib}\n".encode(),
                f"{sysroot}//lib\n{target_lib}\n".encode(),
                f"{sysroot}/./lib\n{target_lib}\n".encode(),
                f"{sysroot}/\n{target_lib}\n".encode(),
                f"{sysroot}\n{target_lib}\n".encode()[:-1] + b"\rX",
                b"/bad/\xff\n/bad\n",
            )
            outside_target = (
                root
                / "outside"
                / "rustlib"
                / "x86_64-unknown-linux-gnu"
                / "lib"
            )
            outside_target.mkdir(parents=True)
            bad_outputs += (f"{sysroot}\n{outside_target}\n".encode(),)
            for raw in bad_outputs:
                with self.subTest(raw=raw), self.assertRaises(d174.GateError):
                    d174._parse_linux_rustc_paths(raw, "x86_64-unknown-linux-gnu")

            alias = root / "toolchain-alias"
            alias.symlink_to(sysroot, target_is_directory=True)
            with self.assertRaisesRegex(d174.GateError, "link or reparse"):
                d174._parse_linux_rustc_paths(
                    f"{alias}\n{target_lib}\n".encode(),
                    "x86_64-unknown-linux-gnu",
                )

            # Rust supports installations whose target libdir is under lib64
            # while the optional Rustup sysroot/lib entry is absent.
            alternate_root = root / "alternate-toolchain"
            alternate_target = (
                alternate_root / "lib64" / "rustlib" / "x86_64-unknown-linux-gnu" / "lib"
            )
            alternate_target.mkdir(parents=True)
            parsed_root, parsed_target, parsed_sysroot_lib = d174._parse_linux_rustc_paths(
                f"{alternate_root}\n{alternate_target}".encode(),
                "x86_64-unknown-linux-gnu",
            )
            self.assertEqual(parsed_root, alternate_root)
            self.assertEqual(parsed_target, alternate_target)
            self.assertIsNone(parsed_sysroot_lib)

            # A filesystem root is a canonical absolute sysroot spelling too.
            parsed_root, parsed_target, _parsed_sysroot_lib = d174._parse_linux_rustc_paths(
                f"/\n{target_lib}".encode(), "x86_64-unknown-linux-gnu"
            )
            self.assertEqual(parsed_root, pathlib.Path("/"))
            self.assertEqual(parsed_target, target_lib)

            with self.assertRaises(d174.GateError):
                d174._parse_linux_rustc_paths(
                    f"{sysroot}\n{target_lib}\r".encode(),
                    "x86_64-unknown-linux-gnu",
                )

    @unittest.skipUnless(sys.platform == "linux", "combined rustc path query is Linux-only")
    def test_host_facts_uses_one_bounded_combined_linux_path_query(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            rustc = root / "rustc"
            cargo = root / "cargo"
            rustc.write_text("tool placeholder\n")
            cargo.write_text("tool placeholder\n")
            sysroot = root / "toolchain"
            target_lib = sysroot / "lib" / "rustlib" / "x86_64-unknown-linux-gnu" / "lib"
            target_lib.mkdir(parents=True)
            outputs = [
                b"rustc 1.100.0\nhost: x86_64-unknown-linux-gnu\nrelease: 1.100.0\n",
                b"cargo 1.100.0\n",
                f"{sysroot}\n{target_lib}\n".encode(),
            ]
            calls = []

            def run_guarded(argv, **kwargs):
                calls.append((list(argv), kwargs))
                return 0, outputs[len(calls) - 1], b"", None, False, False, True

            with mock.patch.object(
                d174.shutil, "which", side_effect=[str(rustc), str(cargo)]
            ):
                facts = d174._host_facts(
                    {"PATH": str(root)},
                    {},
                    deadline=d174.time.monotonic() + 60,
                    run_guarded=run_guarded,
                )
            self.assertEqual(len(calls), 3)
            argv = calls[2][0]
            self.assertEqual(
                argv[1:],
                [
                    "--print",
                    "sysroot",
                    "--print",
                    "target-libdir",
                    "--target",
                    "x86_64-unknown-linux-gnu",
                ],
            )
            self.assertLessEqual(calls[2][1]["max_bytes"], 64 * 1024)
            self.assertEqual(facts["sysroot"], str(sysroot))
            self.assertEqual(facts["sysroot_libdir"], str(sysroot / "lib"))

    @unittest.skipUnless(sys.platform == "linux", "Linux rustc loader policy is Linux-only")
    def test_linux_rustup_sysroot_lib_is_one_exact_optional_loader_addition(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            target = root / "target"
            deps = target / "debug" / "deps"
            deps.mkdir(parents=True)
            sysroot = root / "rust"
            sysroot_lib = sysroot / "lib"
            runtime = sysroot_lib / "rustlib" / "host" / "lib"
            runtime.mkdir(parents=True)
            sibling = root / "sibling"
            sibling.mkdir()
            child = sysroot_lib / "child"
            child.mkdir()
            baseline = {"PATH": "/usr/bin", "LD_LIBRARY_PATH": "/usr/lib"}

            def validate(ld: str, *, path: str = "/usr/bin") -> None:
                d174._validate_runner_environment(
                    baseline,
                    {"PATH": path, "LD_LIBRARY_PATH": ld},
                    target,
                    runtime,
                    sysroot_lib,
                )

            validate(f"{deps}{os.pathsep}{runtime}{os.pathsep}{sysroot_lib}{os.pathsep}/usr/lib")
            validate(f"{deps}{os.pathsep}{runtime}{os.pathsep}/usr/lib")
            rejects = (
                f"{sysroot_lib}{os.pathsep}{sysroot_lib}{os.pathsep}/usr/lib",
                f"{sibling}{os.pathsep}/usr/lib",
                f"{child}{os.pathsep}/usr/lib",
                f"{sysroot_lib}/.{os.pathsep}/usr/lib",
                f"{sysroot_lib}/{os.pathsep}/usr/lib",
            )
            for ld in rejects:
                with self.subTest(ld=ld), self.assertRaises(d174.GateError):
                    validate(ld)
            with self.assertRaises(d174.GateError):
                validate(f"{sysroot_lib}{os.pathsep}/usr/lib", path=f"{sysroot_lib}:/usr/bin")
            with self.assertRaises(d174.GateError):
                d174._validate_runner_environment(
                    {"DYLD_LIBRARY_PATH": "/usr/lib"},
                    {"DYLD_LIBRARY_PATH": f"{sysroot_lib}:/usr/lib"},
                    target,
                    runtime,
                    sysroot_lib,
                )
            with self.assertRaisesRegex(d174.GateError, "changed an approved"):
                d174._validate_runner_environment(
                    {"LD_LIBRARY_PATH": f"/usr/lib{os.pathsep}/opt/lib"},
                    {"LD_LIBRARY_PATH": f"/opt/lib{os.pathsep}/usr/lib"},
                    target,
                    runtime,
                    sysroot_lib,
                )
            with self.assertRaises(d174.GateError):
                d174._validate_runner_environment(
                    baseline,
                    {
                        "PATH": "/usr/bin",
                        "ld_library_path": f"{sysroot_lib}{os.pathsep}/usr/lib",
                    },
                    target,
                    runtime,
                    sysroot_lib,
                )

            # If the exact derived directory is already accepted inside the
            # target tree, it consumes none of the separate sysroot exception.
            overlap_root = target / "rust-toolchain"
            overlap_lib = overlap_root / "lib"
            overlap_runtime = overlap_lib / "rustlib" / "host" / "lib"
            overlap_runtime.mkdir(parents=True)
            overlap_ld = os.pathsep.join(
                (str(overlap_lib), str(overlap_lib), "/usr/lib")
            )
            d174._validate_runner_environment(
                baseline,
                {"PATH": "/usr/bin", "LD_LIBRARY_PATH": overlap_ld},
                target,
                overlap_runtime,
                overlap_lib,
            )


class ArtifactAndInputIdentity(unittest.TestCase):
    def reference_manifest_inputs(self):
        raw = d174._read_file(REFERENCE_MANIFEST, d174.MAX_MANIFEST_BYTES)
        self.assertEqual(
            d174.hashlib.sha256(raw).hexdigest(), REFERENCE_MANIFEST_SHA256
        )
        manifest = json.loads(raw)
        source_files = d174._source_files(d174.PACKAGE / "src")
        source_sha = d174._source_digest(source_files)
        spec_bytes = d174._read_file(d174.SPEC, 16 * 1024 * 1024)
        spec_sha = d174.hashlib.sha256(spec_bytes).hexdigest()
        bindings_bytes = d174._read_file(
            d174.PACKAGE / "evidence.bindings", d174.MAX_INVENTORY_BYTES
        )
        self.assertEqual(manifest["source_sha256"], source_sha)
        self.assertEqual(manifest["spec_sha256"], spec_sha)
        self.assertEqual(
            d174.hashlib.sha256(bindings_bytes).hexdigest(),
            REFERENCE_BINDINGS_SHA256,
        )
        return raw, manifest, source_sha, spec_sha

    def test_runner_sizes_must_be_exact_json_integers(self):
        self.assertTrue(d174._exact_size_matches(7, 7))
        for value in (7.0, True, "7"):
            with self.subTest(value=value):
                self.assertFalse(d174._exact_size_matches(value, 7))

    @unittest.skipIf(os.name == "nt", "native Windows file identity is covered by lease tests")
    def test_same_bytes_manifest_replacement_changes_identity(self):
        with tempfile.TemporaryDirectory() as temporary:
            manifest = pathlib.Path(temporary).resolve(strict=True) / "manifest.json"
            manifest.write_bytes(b"{}\n")
            raw, identity = d174._read_file_with_identity(manifest, 16)
            digest = d174.hashlib.sha256(raw).hexdigest()
            old = manifest.with_suffix(".old")
            manifest.rename(old)
            manifest.write_bytes(b"{}\n")
            with (
                mock.patch.object(d174, "MANIFEST", manifest),
                self.assertRaisesRegex(d174.GateError, "bytes or file identity changed"),
            ):
                d174._check_manifest_identity(digest, identity)

    def test_source_digest_matches_the_checked_manifest_framing(self):
        _raw, manifest, source_sha, _spec_sha = self.reference_manifest_inputs()
        self.assertEqual(source_sha, manifest["source_sha256"])

    def test_real_checked_manifest_matches_real_warrant_positive_roster(self):
        raw, manifest, source_sha, spec_sha = self.reference_manifest_inputs()
        ids = [row["id"] for row in manifest["tests"]]
        tap = "TAP version 14\n1..73\n" + "".join(
            f"ok {index} - {test_id}\n" for index, test_id in enumerate(ids, 1)
        )
        parsed_ids = d174._validate_positive_tap(tap.encode("ascii"))
        parsed, digest = d174._validate_manifest(
            raw,
            parsed_ids,
            source_sha=source_sha,
            spec_sha=spec_sha,
        )
        self.assertEqual(parsed["module"], d174.MODULE)
        self.assertEqual(digest, d174.hashlib.sha256(raw).hexdigest())

    def test_positive_tap_rejects_malformed_or_non_ascii_roster_points(self):
        for suffix in ("ok 74 - extra\n", "ok ١ - unicode\n", "1..73x\n"):
            with self.subTest(suffix=suffix):
                malformed = ("TAP version 14\n1..73\n" + suffix).encode("utf-8")
                with self.assertRaises(d174.GateError):
                    d174._validate_positive_tap(malformed)

    def test_positive_tap_rejects_a_well_formed_but_unapproved_roster(self):
        _raw, manifest, _source_sha, _spec_sha = self.reference_manifest_inputs()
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
            "filenames": [str(d174.PACKAGE / "target" / "warrant_evidence")],
        }
        facts = {
            "debug": 2,
            "package_version": "0.1.0",
            "local_package_ids": {event["package_id"]},
        }
        event_with_target_secret = json.loads(json.dumps(event))
        event_with_target_secret["target"]["environment"] = {"SECRET": "no"}
        with self.assertRaisesRegex(d174.GateError, "unrecognized fields"):
            d174._admit_cargo_event(event_with_target_secret, facts)
        event_with_profile_secret = json.loads(json.dumps(event))
        event_with_profile_secret["profile"]["environment"] = {"SECRET": "no"}
        with self.assertRaisesRegex(d174.GateError, "unrecognized fields"):
            d174._admit_cargo_event(event_with_profile_secret, facts)

        self.assertEqual(
            d174._artifact_event(event, facts),
            pathlib.Path(event["executable"]),
        )
        safe_record = d174._admit_cargo_event(event, facts)[2]
        self.assertIsInstance(safe_record, bytes)
        safe_event = d174._json_object(safe_record)
        self.assertEqual(safe_event["filenames"], [event["executable"]])
        self.assertNotIn("environment", safe_event["target"])
        self.assertNotIn("edition", safe_event["target"])
        event_with_edition = json.loads(json.dumps(event))
        event_with_edition["target"]["edition"] = "2021"
        projected_with_edition = d174._json_object(
            d174._admit_cargo_event(event_with_edition, facts)[2]
        )
        self.assertEqual(projected_with_edition["target"]["edition"], "2021")
        event["features"] = []
        with self.assertRaises(d174.GateError):
            d174._artifact_event(event, facts)
        event["features"] = ["ghost"]
        event["filenames"] = [event["executable"]]
        event["package_id"] = f"path+{d174.PACKAGE.resolve().as_uri()}#9.9.9"
        with self.assertRaises(d174.GateError):
            d174._artifact_event(event, facts)
        event["package_id"] = f"path+{d174.PACKAGE.resolve().as_uri()}#0.1.0"
        facts["local_package_ids"] = {event["package_id"]}
        event["profile"]["opt_level"] = 3
        with self.assertRaises(d174.GateError):
            d174._artifact_event(event, facts)
        event["profile"]["opt_level"] = "3"
        event["profile"]["debuginfo"] = True
        facts["debug"] = 1
        with self.assertRaises(d174.GateError):
            d174._artifact_event(event, facts)

    def test_cargo_runner_rejects_permit_numeric_coercion(self):
        for size in (7.0, True):
            with self.subTest(size=size), tempfile.TemporaryDirectory() as temporary:
                directory = pathlib.Path(temporary).resolve(strict=True)
                permit = {
                    "decision": "launch",
                    "executable_size": size,
                    "executable_sha256": "a" * 64,
                    "nonce": "n" * 64,
                }
                (directory / "permit.json").write_text(json.dumps(permit))
                with mock.patch.object(runner.sys, "argv", ["runner", "/tmp/test-binary"]):
                    self.assertFalse(
                        runner._wait_permit(
                            directory,
                            "n" * 64,
                            d174.time.monotonic() + 2,
                            7,
                            "a" * 64,
                        )
                    )

    def test_cargo_diagnostic_admission_rejects_untrusted_or_environment_events(self):
        facts = {"local_package_ids": {"path+file:///repo/local#0.1.0"}}
        self.assertEqual(
            d174._admit_cargo_event(
                {
                    "reason": "compiler-message",
                    "package_id": "path+file:///repo/local#0.1.0",
                    "message": {"rendered": "possibly private compiler prose"},
                },
                facts,
            ),
            ("compiler-message", None, None),
        )
        for event in (
            {"reason": "build-script-executed", "env": [["SECRET", "value"]]},
            {"reason": "build-finished", "success": True, "env": [["SECRET", "value"]]},
            {"reason": "future-event", "payload": "unreviewed"},
        ):
            with self.subTest(event=event), self.assertRaises(d174.GateError):
                d174._admit_cargo_event(event, facts)

    def test_artifact_rejects_missing_or_malformed_filename_list(self):
        executable = str(d174.PACKAGE / "target" / "warrant_evidence")
        event = {
            "reason": "compiler-artifact",
            "package_id": f"path+{d174.PACKAGE.resolve().as_uri()}#0.1.0",
            "manifest_path": str((d174.PACKAGE / "Cargo.toml").resolve()),
            "target": {
                "name": "warrant_evidence",
                "src_path": str((d174.PACKAGE / "tests" / "warrant_evidence.rs").resolve()),
                "kind": ["test"], "crate_types": ["bin"], "test": True,
            },
            "profile": {
                "opt_level": "3", "debuginfo": 2, "debug_assertions": True,
                "overflow_checks": True, "test": True,
            },
            "features": ["ghost"], "fresh": False, "executable": executable,
        }
        facts = {"debug": 2, "package_version": "0.1.0", "local_package_ids": {event["package_id"]}}
        for filenames in (None, [executable, executable], [3], [executable, "x" * (d174.MAX_PATH_BYTES + 1)]):
            with self.subTest(filenames=filenames), self.assertRaises(d174.GateError):
                candidate = dict(event)
                candidate["filenames"] = filenames
                d174._artifact_event(candidate, facts)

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

    def test_inventory_tree_and_byte_budgets_fail_closed(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            tree = root / "tree"
            tree.mkdir()
            (tree / "a").write_bytes(b"a")
            (tree / "b").write_bytes(b"b")
            with (
                mock.patch.object(d174, "MAX_INVENTORY_FILES", 1),
                self.assertRaisesRegex(d174.GateError, "4,096 entries"),
            ):
                list(d174._tree_entries(tree, entries_seen=[0], label="bounded test tree"))
            with (
                mock.patch.object(d174, "MAX_INVENTORY_BYTES", 1),
                self.assertRaisesRegex(d174.GateError, "file exceeds 0 bytes"),
            ):
                d174._inventory_digest([tree / "a", tree / "b"])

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
            root = pathlib.Path(temporary).resolve(strict=True)
            path = root / "ready.json"
            publisher_name = "rename" if os.name == "nt" else "link"
            original_publish = getattr(d174.os, publisher_name)

            def inspect_then_publish(source, destination):
                self.assertFalse(path.exists())
                self.assertEqual(pathlib.Path(source).read_bytes(), b'{"nonce":"n"}\n')
                original_publish(source, destination)

            with mock.patch.object(d174.os, publisher_name, side_effect=inspect_then_publish):
                d174._write_once(path, {"nonce": "n"})
            self.assertEqual(path.read_bytes(), b'{"nonce":"n"}\n')
            with self.assertRaises(FileExistsError):
                d174._write_once(path, {"nonce": "other"})

    def test_diagnostic_retention_copies_only_bounded_outputs_not_handoff_receipts(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            common = root / ".git"
            if os.name == "nt":
                import warrant_lease_windows as windows_lease

                native = windows_lease._Native()
                user = native.user_sid()
                with native.creation_security(user) as security:
                    native.mkdir(common, security, exclusive=True)
                common_handle = native.open(common, directory=True)
                try:
                    windows_lease._common_policy(native.security(common_handle), user)
                finally:
                    native.close_handle(common_handle)
            else:
                common.mkdir()
            package = root / "component"
            package.mkdir()
            lease = d174._PackageLease(root, package, {}, deadline=d174.time.monotonic() + 30)
            handoff = lease.create_private_run_directory()
            diagnostic = lease.create_private_run_directory()
            d174._write_private_bytes(handoff.path, "cargo.jsonl", b'{"reason":"compiler-artifact"}\n')
            d174._write_private_bytes(handoff.path, "stdout.tap", b"TAP version 14\n")
            d174._write_private_bytes(handoff.path, "ready.json", b'{"environment":{"SECRET":"no"}}')
            d174._write_private_bytes(handoff.path, "permit.json", b'{"decision":"launch"}')
            d174._write_private_bytes(handoff.path, "result.json", b'{"environment":{"SECRET":"no"}}')
            d174._write_private_bytes(
                diagnostic.path,
                "status.json",
                b'{"schema":"vos-d174-diagnostics-v1","capture_complete":false,"not_a_receipt":true}\n',
            )
            d174._retain_diagnostic_bundle(
                diagnostic,
                handoff.path,
                summary={"phase_outcomes": {"cc08_exit": 0}, "not_a_receipt": True},
                deadline=d174.time.monotonic() + 30,
            )
            self.assertTrue((diagnostic.path / "cargo.jsonl").is_file())
            self.assertTrue((diagnostic.path / "stdout.tap").is_file())
            self.assertTrue((diagnostic.path / "summary.json").is_file())
            self.assertTrue(
                json.loads((diagnostic.path / "status.json").read_text())["capture_complete"]
            )
            for private_receipt in ("ready.json", "permit.json", "result.json"):
                self.assertFalse((diagnostic.path / private_receipt).exists())
            self.assertNotIn(
                b"SECRET",
                b"".join(path.read_bytes() for path in diagnostic.path.iterdir()),
            )
            handoff.cleanup(all_trees_quiescent=True)
            diagnostic.cleanup(all_trees_quiescent=True)
            handoff.close()
            diagnostic.close()
            lease.reset_idle(all_trees_quiescent=True)
            lease.close()

    def test_incomplete_diagnostic_capture_does_not_read_handoff(self):
        class Diagnostic:
            def __init__(self, path):
                self.path = path

            def verify_name(self):
                return None

        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            handoff = root / "handoff"
            diagnostic = root / "diagnostic"
            handoff.mkdir()
            diagnostic.mkdir()
            (handoff / "cargo.jsonl").write_bytes(b"must not be read")
            d174._retain_diagnostic_bundle(
                Diagnostic(diagnostic),
                handoff,
                summary=None,
                deadline=d174.time.monotonic() + 30,
                safe_to_copy=False,
            )
            self.assertFalse((diagnostic / "cargo.jsonl").exists())
            status = json.loads((diagnostic / "status.json").read_text())
            self.assertFalse(status["capture_complete"])
            self.assertTrue(status["not_a_receipt"])

    def test_diagnostic_stage_budget_is_charged_before_capture_write(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = pathlib.Path(temporary).resolve(strict=True)
            with (
                mock.patch.object(d174, "MAX_DIAGNOSTIC_BYTES", 4),
                self.assertRaisesRegex(d174.GateError, "staged D174 diagnostic"),
            ):
                d174._write_diagnostic_handoff_bytes(directory, "control-01.tap", b"12345")
            self.assertFalse((directory / "control-01.tap").exists())

    def test_owner_close_after_deadline_is_a_gate_failure(self):
        class Lease:
            def reset_idle(self, *, all_trees_quiescent):
                self.reset = all_trees_quiescent

            def close(self):
                self.closed = True
                clock[0] = 101

        class Diagnostic:
            def close(self):
                self.closed = True

        clock = [0]
        lease = Lease()
        diagnostic = Diagnostic()
        with (
            mock.patch.object(d174.time, "monotonic", side_effect=lambda: clock[0]),
            self.assertRaisesRegex(d174.GateError, "deadline expired"),
        ):
            d174._close_owner_resources(
                lease,
                [diagnostic],
                all_trees_quiescent=True,
                deadline=100,
            )
        self.assertTrue(lease.closed)
        self.assertTrue(diagnostic.closed)

    def test_owner_close_error_remains_a_gate_failure(self):
        class Lease:
            def reset_idle(self, *, all_trees_quiescent):
                pass

            def close(self):
                raise OSError("injected lease close failure")

        class Diagnostic:
            def close(self):
                self.closed = True

        diagnostic = Diagnostic()
        with (
            mock.patch.object(d174.time, "monotonic", return_value=1),
            self.assertRaisesRegex(OSError, "lease close failure"),
        ):
            d174._close_owner_resources(
                Lease(),
                [diagnostic],
                all_trees_quiescent=True,
                deadline=10,
            )
        self.assertTrue(diagnostic.closed)

    def test_diagnostic_bundle_limit_leaves_explicit_incomplete_status(self):
        class Diagnostic:
            def __init__(self, path):
                self.path = path

            def verify_name(self):
                return None

        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            handoff = root / "handoff"
            diagnostic = root / "diagnostic"
            handoff.mkdir()
            diagnostic.mkdir()
            (diagnostic / "status.json").write_text(
                '{"schema":"vos-d174-diagnostics-v1","capture_complete":false,"not_a_receipt":true}\n'
            )
            (handoff / "cargo.jsonl").write_bytes(b"too large")
            with (
                mock.patch.object(d174, "MAX_DIAGNOSTIC_BYTES", 4),
                self.assertRaises(d174.GateError),
            ):
                d174._retain_diagnostic_bundle(
                    Diagnostic(diagnostic),
                    handoff,
                    summary=None,
                    deadline=d174.time.monotonic() + 30,
                )
            self.assertFalse(
                json.loads((diagnostic / "status.json").read_text())["capture_complete"]
            )

    def test_package_lease_serializes_and_dirty_fence_refuses_restart(self):
        if os.name == "nt":
            self.skipTest("native Windows lease backend has its own tests")
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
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
            root = pathlib.Path(temporary).resolve(strict=True)
            (root / ".git").mkdir()
            package = root / "component"
            package.mkdir()
            lease = d174._PackageLease(root, package, {}, deadline=d174.time.monotonic() + 30)
            lease.mark_dirty()
            lease.reset_idle(all_trees_quiescent=False)
            lease.close()
            with self.assertRaisesRegex(d174.GateError, "DIRTY"):
                d174._PackageLease(root, package, {}, deadline=d174.time.monotonic() + 30)
            other_package = root / "other-component"
            other_package.mkdir()
            lease = d174._PackageLease(root, other_package, {}, deadline=d174.time.monotonic() + 30)
            lease.mark_dirty()
            lease.reset_idle(all_trees_quiescent=True)
            lease.close()
            reopened = d174._PackageLease(root, other_package, {}, deadline=d174.time.monotonic() + 30)
            reopened.close()

    @unittest.skipIf(os.name == "nt", "native Windows private directory is covered by lease tests")
    def test_private_run_directory_is_lease_owned_and_kept_when_quiescence_is_unknown(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
            (root / ".git").mkdir()
            package = root / "component"
            package.mkdir()
            lease = d174._PackageLease(root, package, {}, deadline=d174.time.monotonic() + 30)
            lease.mark_dirty()
            private = lease.create_private_run_directory()
            private.verify_name()
            marker = private.path / "positive.tap"
            marker.write_bytes(b"retained\n")
            private.cleanup(all_trees_quiescent=False)
            self.assertEqual(marker.read_bytes(), b"retained\n")
            private.cleanup(all_trees_quiescent=True)
            private.close()
            self.assertFalse(private.path.exists())
            lease.reset_idle(all_trees_quiescent=True)
            lease.close()

    def test_git_common_dir_handles_linked_worktree_and_rejects_overrides(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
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
            root = pathlib.Path(temporary).resolve(strict=True)
            package = root / "component"
            package.mkdir()
            alias = root / "component-alias"
            alias.symlink_to(package, target_is_directory=True)
            self.assertEqual(d174._canonical_package_key(package), d174._canonical_package_key(alias))

    @unittest.skipIf(os.name == "nt", "POSIX symlink test")
    def test_lease_directory_reparse_or_symlink_is_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary).resolve(strict=True)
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
            root = pathlib.Path(temporary).resolve(strict=True)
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
            root = pathlib.Path(temporary).resolve(strict=True)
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
            root = pathlib.Path(temporary).resolve(strict=True)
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


class RawByteDescriptors(unittest.TestCase):
    RAW = b"LF\nCRLF\r\nNUL\0CTRLZ\x1aHIGH\xff"

    def test_identity_reader_preserves_physical_bytes_and_limit(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = pathlib.Path(temporary).resolve(strict=True) / "source.bin"
            path.write_bytes(self.RAW)
            data, _identity = d174._read_file_with_identity(path, len(self.RAW))
            self.assertEqual(data, self.RAW)
            self.assertEqual(path.stat().st_size, len(self.RAW))

    def test_private_writer_preserves_bytes_and_physical_size_cap(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = pathlib.Path(temporary).resolve(strict=True)
            path = directory / "control-01.tap"
            with mock.patch.object(d174, "MAX_DIAGNOSTIC_BYTES", len(self.RAW)):
                d174._write_diagnostic_handoff_bytes(directory, path.name, self.RAW)
            self.assertEqual(path.stat().st_size, len(self.RAW))
            self.assertEqual(path.read_bytes(), self.RAW)

    def test_cargo_jsonl_append_preserves_bytes_and_physical_size_cap(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = pathlib.Path(temporary).resolve(strict=True)
            path = directory / "cargo.jsonl"
            expected = self.RAW + b"\n"
            with mock.patch.object(d174, "MAX_DIAGNOSTIC_BYTES", len(expected)):
                descriptor = d174._open_binary_descriptor(
                    path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600
                )
                try:
                    d174._append_diagnostic_cargo_record(
                        descriptor, directory, self.RAW
                    )
                    os.fsync(descriptor)
                finally:
                    os.close(descriptor)
            self.assertEqual(path.stat().st_size, len(expected))
            self.assertEqual(path.read_bytes(), expected)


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


class WindowsJobCompletion(unittest.TestCase):
    def run_windows_with_counts(
        self,
        counts,
        *,
        release_error=None,
        stream_error=None,
        callback_error=None,
        poll_error=None,
        unsignalled=False,
        pipe_stuck=False,
        late_after_query=None,
        late_after_poll=None,
        late_offset=0,
        duration=2,
        clock_holder=None,
        stream_bytes=b"",
        max_bytes=d174.MAX_JSON_BYTES,
        kill_error=None,
        kill_no_signal=False,
        wait_signal_on_first=False,
        wait_error=None,
        wait_errors=None,
        terminate_error=None,
        terminate_errors=None,
        process=None,
    ):
        stream_pending = [len(stream_bytes)]

        class Stream:
            closed = False

            def fileno(self):
                return 3

            def close(self):
                self.closed = True

        class PipeKernel:
            class Peek:
                def __call__(self, _handle, _buffer, _size, _read, available, _total):
                    if stream_error is not None:
                        raise stream_error
                    available._obj.value = stream_pending[0]
                    return stream_pending[0] > 0 or pipe_stuck

            def __init__(self):
                self.PeekNamedPipe = self.Peek()

        class Job:
            _handle = 7
            _kernel32 = PipeKernel()

            def __init__(self):
                self.closed = False
                self.terminated = False
                self.terminate_calls = 0

            def terminate(self):
                self.terminate_calls += 1
                self.terminated = True
                if terminate_errors:
                    error = terminate_errors.pop(0)
                    if error is not None:
                        raise error
                elif terminate_error is not None:
                    raise terminate_error

            def close(self):
                self.closed = True

        class Process:
            def __init__(self):
                self.pid = 99
                self.stdout = Stream()
                self.stderr = Stream()
                self.returncode = None if unsignalled else 0
                self.released = False
                self.release_calls = 0
                self.poll_errors = [poll_error] if poll_error is not None else []
                self.poll_calls = 0
                self.wait_calls = 0
                self.kill_calls = 0

            def poll(self):
                self.poll_calls += 1
                if self.poll_errors:
                    raise self.poll_errors.pop(0)
                if self.poll_calls == late_after_poll:
                    clock["late"] = True
                return self.returncode

            def wait(self, timeout=None):
                self.wait_calls += 1
                if wait_errors:
                    error = wait_errors.pop(0)
                    if error is not None:
                        raise error
                if wait_error is not None:
                    raise wait_error
                if self.returncode is None and wait_signal_on_first and self.wait_calls == 1:
                    self.returncode = 1
                if self.returncode is None and (
                    kill_error is not None or self.wait_calls > 1
                ):
                    # Model a root that signals after the direct termination
                    # call failed, before the existing wait returns.
                    self.returncode = 1
                return self.returncode

            def kill(self):
                self.kill_calls += 1
                if kill_error is not None:
                    raise kill_error
                if not kill_no_signal:
                    self.returncode = 1

            def release_signalled_process_handle(self):
                self.release_calls += 1
                if release_error is not None:
                    raise release_error
                self.released = True

            def close(self):
                self.stdout.close()
                self.stderr.close()

        job = Job()
        process = Process() if process is None else process
        observed = iter(counts)
        last = counts[-1] if counts and isinstance(counts[-1], tuple) else (1, 0)
        query_calls = 0
        job.query_release_states = []
        original_monotonic = d174.time.monotonic
        run_deadline = original_monotonic() + duration
        self.last_run_start = original_monotonic()
        self.last_run_deadline = run_deadline
        clock = clock_holder if clock_holder is not None else {"late": False}

        def query(_job):
            nonlocal query_calls
            query_calls += 1
            try:
                result = next(observed)
            except StopIteration:
                result = last
            if isinstance(result, BaseException):
                raise result
            if query_calls == late_after_query:
                clock["late"] = True
            job.query_calls = query_calls
            job.query_release_states.append(process.released)
            return result

        def monotonic():
            if clock["late"]:
                return run_deadline + late_offset
            return original_monotonic()

        fake_msvcrt = type("Msvcrt", (), {"get_osfhandle": staticmethod(lambda fd: fd)})
        fake_process_module = mock.Mock(spawn_in_job=mock.Mock(return_value=process))
        cwd = pathlib.Path.cwd()

        def on_stdout(_chunk):
            if callback_error is not None:
                raise callback_error

        def read_stream(_fd, count):
            available = min(count, stream_pending[0])
            stream_pending[0] = 0
            return stream_bytes[:available]

        with (
            mock.patch.object(d174.os, "name", "nt"),
            mock.patch.object(d174.time, "monotonic", side_effect=monotonic),
            mock.patch.dict(
                sys.modules,
                {
                    "msvcrt": fake_msvcrt,
                    "warrant_process_windows": fake_process_module,
                },
            ),
            mock.patch.object(d174.ctypes, "get_last_error", return_value=109, create=True),
            mock.patch.object(d174, "_windows_guard", return_value=job),
            mock.patch.object(d174, "_job_process_counts", side_effect=query),
            mock.patch.object(d174.os, "read", side_effect=read_stream),
        ):
            result = d174._run_windows(
                [sys.executable],
                cwd=cwd,
                env={},
                deadline=run_deadline,
                max_bytes=max_bytes,
                on_stdout=on_stdout if callback_error is not None else None,
            )
        return result, job, process

    def member_image_report(self, query_image, events=None):
        class ProcessIds(ctypes.Structure):
            _fields_ = [
                ("assigned", ctypes.c_uint32),
                ("listed", ctypes.c_uint32),
                ("pids", ctypes.c_size_t * d174.MAX_JOB_DIAGNOSTIC_PIDS),
            ]

        calls = []
        if events is None:
            events = []

        def record(*event):
            calls.append(event)
            events.append(event)

        def query_job(_job, _info_class, out, _size, returned):
            record = ctypes.cast(out, ctypes.POINTER(ProcessIds)).contents
            record.assigned = 1
            record.listed = 1
            record.pids[0] = 222
            ctypes.cast(returned, ctypes.POINTER(ctypes.c_uint32)).contents.value = (
                ProcessIds.pids.offset + ctypes.sizeof(ctypes.c_size_t)
            )
            return 1

        def is_in_job(handle, _job, member):
            record("member", handle)
            ctypes.cast(member, ctypes.POINTER(ctypes.c_int)).contents.value = 1
            return 1

        def query_image_recording(handle, flags, buffer, length):
            record("image", handle)
            return query_image(handle, flags, buffer, length)

        def wait(handle, _timeout):
            record("state", handle)
            return 258

        kernel = type(
            "Kernel",
            (),
            {
                "QueryInformationJobObject": mock.Mock(side_effect=query_job),
                "OpenProcess": mock.Mock(return_value=1222),
                "IsProcessInJob": mock.Mock(side_effect=is_in_job),
                "QueryFullProcessImageNameW": mock.Mock(side_effect=query_image_recording),
                "WaitForSingleObject": mock.Mock(side_effect=wait),
                "CloseHandle": mock.Mock(
                    side_effect=lambda handle: (record("close", handle) or 1)
                ),
            },
        )()
        job = type("Job", (), {"_handle": 7, "_kernel32": kernel})()
        report = d174._job_process_diagnostic(
            job, root_pid=99, deadline=d174.time.monotonic() + 10
        )
        return report, calls, kernel

    def native_job_count_error(self, error_code):
        kernel = type(
            "Kernel",
            (),
            {"QueryInformationJobObject": mock.Mock(return_value=0)},
        )()
        job = type("Job", (), {"_handle": 7, "_kernel32": kernel})()
        with (
            mock.patch.object(
                d174.ctypes, "get_last_error", return_value=error_code, create=True
            ),
            self.assertRaises(d174._WindowsApiError) as caught,
        ):
            d174._job_process_counts(job)
        return caught.exception

    def test_initial_quiescent_snapshot_allows_prior_completed_children(self):
        completion = d174._WindowsJobCompletion()
        self.assertEqual(completion.observe_initial(3, 0), "normal")

    def test_initial_live_additional_process_is_never_rescued_by_later_exit(self):
        completion = d174._WindowsJobCompletion()
        with self.assertRaisesRegex(d174.GateError, "total=2 active=1"):
            completion.observe_initial(2, 1)
        # Classification is sticky; a later zero count cannot erase the
        # evidence that a second process was live at the root's exit boundary.
        self.assertEqual(completion.initial, (2, 1))
        self.assertIsNone(completion.mode)

    def test_sole_root_accounting_lag_requires_release_then_real_zero(self):
        completion = d174._WindowsJobCompletion()
        self.assertEqual(completion.observe_initial(1, 1), "root-only-lag")
        with self.assertRaisesRegex(d174.GateError, "before root-handle release"):
            completion.observe_after_release(1, 0)
        completion.release_root()
        self.assertFalse(completion.observe_after_release(1, 1))
        self.assertTrue(completion.observe_after_release(1, 0))

    def test_changed_or_invalid_settling_counts_refuse(self):
        for total, active in ((2, 0), (2, 1), (0, 0), (1, 2)):
            with self.subTest(total=total, active=active):
                completion = d174._WindowsJobCompletion()
                completion.observe_initial(1, 1)
                completion.release_root()
                with self.assertRaises(d174.GateError):
                    completion.observe_after_release(total, active)

    def test_timeout_or_query_error_cannot_become_success(self):
        completion = d174._WindowsJobCompletion()
        completion.observe_initial(1, 1)
        completion.release_root()
        with self.assertRaises(d174.GateError):
            completion.observe_after_release(1, 2)
        self.assertEqual(completion.mode, "root-only-lag")

    def run_inner_supervisor(self, *, host_exits):
        """Run the inner supervisor over the real launcher and its real teardown.

        Only the Win32 calls are modelled. The console host outlives
        ``ClosePseudoConsole`` until it is waited for, as ``conhost.exe`` may.
        In the nested layout it belongs to the outer Job, not the inner one, so
        the inner counts are a quiescent ``(1, 0)`` either way (issue #22888).
        """
        import warrant_process_windows as wp
        from test_warrant_process_windows import Kernel

        class Stream:
            def fileno(self):
                return 3

            def close(self):
                pass

        kernel = Kernel()
        kernel.host_exits = host_exits
        inner = wp._Process(kernel, [r"C:\test.exe"], Stream(), Stream())
        inner.released = False  # The helper records this on every process.
        wp._create_in_job(
            kernel, 900, [10, 11, 12], inner, "test.exe", "C:\\", b"env"
        )
        kernel.signaled, kernel.exit_code = True, 0  # The test binary exited.
        self.assertTrue(kernel.host_running)  # Its console host has not.
        result, _job, _process = self.run_windows_with_counts(
            [(1, 0)], process=inner
        )
        return result, kernel

    def test_inner_supervisor_waits_so_outer_job_sees_only_the_root(self):
        (code, _out, _err, error, timed_out, overflow, clean), kernel = (
            self.run_inner_supervisor(host_exits=True)
        )
        self.assertEqual(
            (code, error, timed_out, overflow, clean), (0, None, False, False, True)
        )
        self.assertEqual(
            kernel.events, ["close_pseudo_console", "wait_console_host"]
        )
        # The inner supervisor's process is the outer root. When it exits, the
        # outer Job's only possible straggler is the console host.
        outer_active = int(kernel.host_running)
        self.assertEqual(
            d174._WindowsJobCompletion().observe_initial(3, outer_active), "normal"
        )

    def test_inner_supervisor_refuses_when_console_host_never_exits(self):
        result, kernel = self.run_inner_supervisor(host_exits=False)
        self.assertIn("conhost.exe) did not exit within 5000 ms", result[3] or "")
        self.assertFalse(result[6])
        self.assertEqual(kernel.host_waits, [5000])  # One bounded wait.
        self.assertTrue(kernel.host_running)

    def test_outer_rule_still_refuses_a_lingering_console_host(self):
        # The counts reported by job 159863079538: conhost.exe alone survived.
        with self.assertRaisesRegex(
            d174.GateError, "additional active processes.*total=3 active=1"
        ):
            d174._WindowsJobCompletion().observe_initial(3, 1)

    def test_initial_live_descendant_refusal_stays_uncertain_after_cleanup(self):
        result, job, _process = self.run_windows_with_counts([(2, 1), (2, 0), (2, 0)])
        self.assertIn("total=2 active=1", result[3] or "")
        self.assertIn("Job members=unavailable", result[3] or "")
        self.assertFalse(result[6])
        self.assertTrue(job.terminated)

    def test_observed_three_process_snapshot_refuses_with_image_error_five(self):
        def query_image(_handle, _flags, _buffer, _length):
            return 0

        with mock.patch.object(
            d174.ctypes, "get_last_error", return_value=5, create=True
        ):
            member_report, _calls, _kernel = self.member_image_report(query_image)
        self.assertIn(
            "pid=222 member=yes image_status=query_failed image=unavailable "
            "image_error=5 state=running",
            member_report,
        )

        with mock.patch.object(
            d174, "_job_process_diagnostic", return_value=member_report
        ) as diagnostic:
            result, job, _process = self.run_windows_with_counts(
                [(3, 1), (3, 0), (3, 0)]
            )
        self.assertIn("total=3 active=1", result[3] or "")
        self.assertIn("image_error=5 state=running", result[3] or "")
        self.assertFalse(result[6])
        self.assertTrue(job.terminated)
        diagnostic.assert_called_once()

    def test_member_snapshot_checks_job_membership_before_identity_or_state(self):
        class ProcessIds(ctypes.Structure):
            _fields_ = [
                ("assigned", ctypes.c_uint32),
                ("listed", ctypes.c_uint32),
                ("pids", ctypes.c_size_t * d174.MAX_JOB_DIAGNOSTIC_PIDS),
            ]

        calls = []

        def query_job(_job, info_class, out, _size, returned):
            self.assertEqual(info_class, 3)
            record = ctypes.cast(out, ctypes.POINTER(ProcessIds)).contents
            record.assigned = 2
            record.listed = 2
            record.pids[0] = 111
            record.pids[1] = 222
            ctypes.cast(returned, ctypes.POINTER(ctypes.c_uint32)).contents.value = (
                ProcessIds.pids.offset + 2 * ctypes.sizeof(ctypes.c_size_t)
            )
            calls.append(("snapshot",))
            return 1

        def is_in_job(handle, _job, member):
            calls.append(("member", handle))
            ctypes.cast(member, ctypes.POINTER(ctypes.c_int)).contents.value = int(handle == 1222)
            return 1

        def query_image(handle, _flags, buffer, length):
            calls.append(("image", handle))
            value = "C:\\private\\worker ; pid=999 member=yes image=spoof.exe"
            for index, char in enumerate(value):
                buffer[index] = char
            buffer[len(value)] = "\0"
            ctypes.cast(length, ctypes.POINTER(ctypes.c_uint32)).contents.value = len(value)
            return 1

        kernel = type(
            "Kernel",
            (),
            {
                "QueryInformationJobObject": mock.Mock(side_effect=query_job),
                "OpenProcess": mock.Mock(side_effect=lambda _access, _inherit, pid: pid + 1000),
                "IsProcessInJob": mock.Mock(side_effect=is_in_job),
                "QueryFullProcessImageNameW": mock.Mock(side_effect=query_image),
                "WaitForSingleObject": mock.Mock(
                    side_effect=lambda handle, _timeout: (calls.append(("state", handle)) or 0)
                ),
                "CloseHandle": mock.Mock(
                    side_effect=lambda handle: (calls.append(("close", handle)) or 1)
                ),
            },
        )()
        job = type("Job", (), {"_handle": 7, "_kernel32": kernel})()

        report = d174._job_process_diagnostic(
            job, root_pid=99, deadline=d174.time.monotonic() + 10
        )

        self.assertIn("root_pid=99; truncated=false", report)
        self.assertIn("pid=111 member=no image=unavailable state=unavailable", report)
        self.assertNotIn("pid=111 member=no image_status=", report)
        self.assertIn(
            "pid=222 member=yes image_status=ok "
            "image=worker___pid_999_member_yes_image_spoof.exe state=signalled",
            report,
        )
        self.assertNotIn(" ; pid=999", report)
        self.assertEqual(
            [call for call in calls if call[0] in ("image", "state")],
            [("image", 1222), ("state", 1222)],
        )
        self.assertEqual([call for call in calls if call[0] == "close"], [("close", 1111), ("close", 1222)])

    def test_member_image_query_failure_reports_immediate_error_code(self):
        calls = []

        def query_image(_handle, _flags, _buffer, _length):
            calls.append(("image",))
            return 0

        def get_last_error():
            calls.append(("last_error",))
            return 1234

        with mock.patch.object(d174.ctypes, "get_last_error", side_effect=get_last_error, create=True):
            report, call_order, kernel = self.member_image_report(query_image, calls)
        self.assertIn(
            "pid=222 member=yes image_status=query_failed image=unavailable image_error=1234",
            report,
        )
        self.assertLess(calls.index(("image",)), calls.index(("last_error",)))
        self.assertLess(calls.index(("last_error",)), calls.index(("state", 1222)))
        self.assertEqual(call_order[-1], ("close", 1222))
        kernel.CloseHandle.assert_called_once_with(1222)

        for saved_error, expected in (
            (-1, "4294967295"),
            (-(1 << 31), "2147483648"),
            (-(1 << 31) - 1, "unavailable"),
            (True, "unavailable"),
            (1 << 32, "unavailable"),
        ):
            with self.subTest(saved_error=saved_error):
                with mock.patch.object(
                    d174.ctypes, "get_last_error", return_value=saved_error, create=True
                ):
                    report, _call_order, _kernel = self.member_image_report(query_image)
                self.assertIn(f"image_error={expected}", report)

    def test_member_image_success_never_reads_stale_last_error(self):
        def query_image(_handle, _flags, buffer, length):
            value = "C:\\trusted\\worker.exe"
            for index, char in enumerate(value):
                buffer[index] = char
            buffer[len(value)] = "\0"
            ctypes.cast(length, ctypes.POINTER(ctypes.c_uint32)).contents.value = len(value)
            return 1

        with mock.patch.object(
            d174.ctypes,
            "get_last_error",
            side_effect=AssertionError("success must not read stale last-error"),
            create=True,
        ) as get_last_error:
            report, _calls, _kernel = self.member_image_report(query_image)
        self.assertIn("image_status=ok image=worker.exe", report)
        get_last_error.assert_not_called()

    def test_member_image_success_rejects_invalid_lengths_and_empty_basename(self):
        for reported_length in (0, 32_768, 32_769):
            with self.subTest(reported_length=reported_length):
                def query_image(_handle, _flags, _buffer, length, size=reported_length):
                    ctypes.cast(length, ctypes.POINTER(ctypes.c_uint32)).contents.value = (
                        size
                    )
                    return 1

                report, _calls, _kernel = self.member_image_report(query_image)
                self.assertIn("image_status=invalid_length", report)

        def empty_basename(_handle, _flags, buffer, length):
            value = "C:\\trusted\\"
            for index, char in enumerate(value):
                buffer[index] = char
            buffer[len(value)] = "\0"
            ctypes.cast(length, ctypes.POINTER(ctypes.c_uint32)).contents.value = len(value)
            return 1

        report, _calls, _kernel = self.member_image_report(empty_basename)
        self.assertIn("image_status=empty_basename image=unavailable", report)

    def test_member_image_python_exception_is_bounded(self):
        def query_image(_handle, _flags, _buffer, _length):
            raise RuntimeError("private image query details")

        report, _calls, _kernel = self.member_image_report(query_image)
        self.assertIn("image_status=inspection_error image=unavailable", report)
        self.assertNotIn("private image query details", report)

    def test_member_image_finishing_at_deadline_is_omitted_without_state_query(self):
        original_monotonic = d174.time.monotonic
        start = original_monotonic()
        deadline = start + 10
        clock = {"late": False}

        def monotonic():
            return deadline if clock["late"] else start

        def query_image(_handle, _flags, buffer, length):
            value = "C:\\private\\late.exe"
            for index, char in enumerate(value):
                buffer[index] = char
            buffer[len(value)] = "\0"
            ctypes.cast(length, ctypes.POINTER(ctypes.c_uint32)).contents.value = len(value)
            clock["late"] = True
            return 1

        with mock.patch.object(d174.time, "monotonic", side_effect=monotonic):
            report, calls, kernel = self.member_image_report(query_image)
        self.assertIn("image=unavailable image_status=omitted_deadline", report)
        self.assertNotIn("late.exe", report)
        self.assertNotIn("state", [call[0] for call in calls])
        kernel.WaitForSingleObject.assert_not_called()
        kernel.CloseHandle.assert_called_once_with(1222)

    def test_overflow_with_verified_cleanup_keeps_existing_success_result(self):
        result, _job, _process = self.run_windows_with_counts(
            [(1, 0)], stream_bytes=b"x" * 129, max_bytes=128
        )
        self.assertTrue(result[5])
        self.assertTrue(result[6])
        self.assertIsNone(result[3])

    def test_successful_job_termination_skips_redundant_root_kill(self):
        result, job, process = self.run_windows_with_counts(
            [(1, 0), (1, 0)],
            stream_bytes=b"x" * 129,
            max_bytes=128,
            unsignalled=True,
            wait_signal_on_first=True,
            kill_error=PermissionError("direct root kill must not run"),
        )
        self.assertTrue(result[5])
        self.assertTrue(result[6])
        self.assertIsNone(result[3])
        self.assertEqual(job.terminate_calls, 1)
        self.assertEqual(process.kill_calls, 0)
        self.assertEqual(process.wait_calls, 1)
        self.assertEqual(process.returncode, 1)

    def test_successful_job_termination_timeout_stays_sticky_after_late_zero(self):
        result, job, process = self.run_windows_with_counts(
            [(1, 0), (1, 0)],
            stream_bytes=b"x" * 129,
            max_bytes=128,
            unsignalled=True,
            wait_error=d174.subprocess.TimeoutExpired(sys.executable, 1),
        )
        self.assertTrue(result[5])
        self.assertFalse(result[6])
        self.assertIn("D210 cleanup_stage=root_wait_timeout", result[3] or "")
        self.assertIn("job_active_latest=0 job_active_final=0", result[3] or "")
        self.assertEqual(job.terminate_calls, 1)
        self.assertEqual(process.returncode, 1)
        self.assertEqual(process.kill_calls, 1)  # Existing post-timeout cleanup only.

    def test_exception_teardown_skips_root_kill_after_job_termination(self):
        result, job, process = self.run_windows_with_counts(
            [(1, 0)],
            stream_error=OSError("bounded pipe read failed"),
            unsignalled=True,
            wait_signal_on_first=True,
            kill_error=PermissionError("direct root kill must not run"),
        )
        self.assertFalse(result[6])
        self.assertIn("bounded pipe read failed", result[3] or "")
        self.assertEqual(job.terminate_calls, 1)
        self.assertEqual(process.kill_calls, 0)
        self.assertEqual(process.returncode, 1)

    def test_forced_teardown_releases_cached_root_before_job_zero_checks(self):
        result, job, process = self.run_windows_with_counts(
            [(1, 0), (1, 0), (1, 0)],
            stream_bytes=b"x" * 129,
            max_bytes=128,
        )
        self.assertTrue(result[5])
        self.assertTrue(result[6])
        self.assertIsNone(result[3])
        self.assertEqual(process.returncode, 0)
        self.assertEqual(process.release_calls, 1)
        self.assertEqual(job.query_release_states, [False, True, True])

    def test_forced_teardown_does_not_release_without_cached_exit(self):
        result, job, process = self.run_windows_with_counts(
            [(1, 0), (1, 0)],
            stream_bytes=b"x" * 129,
            max_bytes=128,
            unsignalled=True,
            kill_no_signal=True,
            wait_error=OSError("root wait failed"),
        )
        self.assertTrue(result[5])
        self.assertFalse(result[6])
        self.assertIn("D210 cleanup_stage=root_wait_error", result[3] or "")
        self.assertEqual(process.returncode, None)
        self.assertEqual(process.release_calls, 0)
        self.assertEqual(job.query_release_states, [False, False])

    def test_forced_teardown_release_failure_stays_sticky_after_job_zero(self):
        result, job, process = self.run_windows_with_counts(
            [(1, 0), (1, 0), (1, 0)],
            stream_bytes=b"x" * 129,
            max_bytes=128,
            release_error=OSError("process handle close failed"),
        )
        self.assertTrue(result[5])
        self.assertFalse(result[6])
        self.assertIn("D210 cleanup_stage=root_handle_release_error", result[3] or "")
        self.assertIn("job_active_latest=0 job_active_final=0", result[3] or "")
        self.assertEqual(process.release_calls, 1)
        self.assertEqual(job.query_release_states, [False, False, False])

    def test_forced_overflow_does_not_accept_interrupted_root_only_settling(self):
        result, job, process = self.run_windows_with_counts(
            [(1, 1), (1, 0), (1, 0)],
            stream_bytes=b"x" * 129,
            max_bytes=128,
        )
        self.assertTrue(result[5])
        self.assertFalse(result[6])
        self.assertIn("D210 cleanup_stage=completion_refusal", result[3] or "")
        self.assertEqual(process.release_calls, 1)
        self.assertEqual(job.query_release_states, [False, True, True])

    def test_overflow_cleanup_latches_first_failure_even_after_root_and_job_zero(self):
        kill_error = OSError("direct termination failed")
        kill_error.winerror = 5
        result, _job, process = self.run_windows_with_counts(
            [(1, 0), (1, 0)],
            stream_bytes=b"x" * 129,
            max_bytes=128,
            unsignalled=True,
            kill_error=kill_error,
            terminate_error=OSError("job termination failed"),
        )
        self.assertTrue(result[5])
        self.assertFalse(result[6])
        self.assertEqual(process.returncode, 1)
        self.assertIn("D210 cleanup_stage=root_kill_error", result[3] or "")
        self.assertIn("job_termination=fallback", result[3] or "")
        self.assertIn("winerror=5", result[3] or "")
        self.assertIn("root_wait=signalled root_exit=1", result[3] or "")
        self.assertIn("job_active_latest=0 job_active_final=0", result[3] or "")
        self.assertNotIn("direct termination failed", result[3] or "")

    def test_overflow_interrupted_root_only_settling_is_sticky(self):
        result, _job, _process = self.run_windows_with_counts(
            [(1, 1), (1, 0), (1, 0)],
            stream_bytes=b"x" * 129,
            max_bytes=128,
        )
        self.assertTrue(result[5])
        self.assertFalse(result[6])
        self.assertIn("D210 cleanup_stage=completion_refusal", result[3] or "")
        self.assertIn("job_active_latest=0 job_active_final=0", result[3] or "")

    def test_overflow_cleanup_reports_query_error_and_unknown_final_count(self):
        result, _job, _process = self.run_windows_with_counts(
            [(1, 0), OSError("private query detail"), OSError("private query detail")],
            stream_bytes=b"x" * 129,
            max_bytes=128,
        )
        self.assertTrue(result[5])
        self.assertFalse(result[6])
        self.assertIn("D210 cleanup_stage=job_count_query_error", result[3] or "")
        self.assertIn("job_active_latest=0 job_active_final=unknown", result[3] or "")
        self.assertNotIn("private query detail", result[3] or "")

    def test_d210_only_reports_source_tagged_win32_error_codes(self):
        for error, expected in (
            (self.native_job_count_error(5), "5"),
            (self.native_job_count_error(-1), "4294967295"),
            (OSError(5, "ordinary errno is not a Win32 tag"), None),
        ):
            with self.subTest(error=error):
                result, _job, _process = self.run_windows_with_counts(
                    [(1, 0), error, (1, 0)],
                    stream_bytes=b"x" * 129,
                    max_bytes=128,
                )
                self.assertTrue(result[5])
                self.assertFalse(result[6])
                if expected is None:
                    self.assertNotIn("winerror=", result[3] or "")
                else:
                    self.assertIn(f"winerror={expected}", result[3] or "")

        if os.name == "nt":
            permission_error = OSError(None, "TerminateProcess failed", None, 5)
        else:
            permission_error = PermissionError("TerminateProcess failed")
            permission_error.winerror = 5
        result, _job, _process = self.run_windows_with_counts(
            [(1, 0), (1, 0)],
            stream_bytes=b"x" * 129,
            max_bytes=128,
            unsignalled=True,
            kill_error=permission_error,
            terminate_error=OSError("Job termination failed"),
        )
        self.assertIn("winerror=5", result[3] or "")

    @unittest.skipUnless(os.name == "nt", "Windows OSError maps Win32 error 5 natively")
    def test_native_windows_process_oserror_retains_mapped_winerror(self):
        error = OSError(None, "TerminateProcess failed", None, 5)
        self.assertIsInstance(error, PermissionError)
        self.assertEqual(
            d174._known_win32_error_code(error, source="process"), 5
        )

    def test_overflow_cleanup_reports_final_nonzero_without_requerying(self):
        result, _job, _process = self.run_windows_with_counts(
            [(1, 0), (1, 1), (1, 1)],
            stream_bytes=b"x" * 129,
            max_bytes=128,
            late_after_query=2,
            late_offset=10,
        )
        self.assertTrue(result[5])
        self.assertFalse(result[6])
        self.assertIn("D210 cleanup_stage=final_job_active", result[3] or "")
        self.assertIn("job_active_latest=1 job_active_final=1", result[3] or "")

    def test_second_wait_oserror_uses_original_outer_cleanup_path(self):
        result, job, process = self.run_windows_with_counts(
            [(1, 0), (1, 0), (1, 0), (1, 0)],
            stream_bytes=b"x" * 129,
            max_bytes=128,
            unsignalled=True,
            kill_no_signal=True,
            wait_errors=[
                d174.subprocess.TimeoutExpired(sys.executable, 1),
                OSError("second wait failed"),
            ],
            terminate_errors=[OSError("first Job termination fallback"), None],
        )
        self.assertTrue(result[5])
        self.assertFalse(result[6])
        self.assertTrue((result[3] or "").startswith("Windows process supervision failed: second wait failed"))
        self.assertIn("D210 cleanup_stage=root_wait_timeout", result[3] or "")
        self.assertIn("job_termination=succeeded_and_fallback", result[3] or "")
        self.assertEqual(job.terminate_calls, 2)
        self.assertEqual(process.wait_calls, 3)
        self.assertEqual(job.query_calls, 2)

    def test_supervision_exception_accessor_cannot_interrupt_cleanup(self):
        class ForeignError(RuntimeError):
            @property
            def winerror(self):
                raise AssertionError("diagnostic must not inspect this property")

        result, job, _process = self.run_windows_with_counts(
            [(1, 0), (1, 0)],
            stream_bytes=b"x" * 129,
            max_bytes=128,
            unsignalled=True,
            terminate_errors=[ForeignError("foreign supervision failure"), None],
        )
        self.assertTrue(result[5])
        self.assertFalse(result[6])
        self.assertTrue((result[3] or "").startswith("Windows process supervision failed: foreign supervision failure"))
        self.assertIn("D210 cleanup_stage=supervision_exception", result[3] or "")
        self.assertIn("job_termination=succeeded_and_fallback", result[3] or "")
        self.assertNotIn("winerror=", result[3] or "")
        self.assertEqual(job.terminate_calls, 2)

    def test_member_snapshot_is_fixed_cap_and_reports_truncation(self):
        class ProcessIds(ctypes.Structure):
            _fields_ = [
                ("assigned", ctypes.c_uint32),
                ("listed", ctypes.c_uint32),
                ("pids", ctypes.c_size_t * d174.MAX_JOB_DIAGNOSTIC_PIDS),
            ]

        def query_job(_job, _info_class, out, _size, returned):
            record = ctypes.cast(out, ctypes.POINTER(ProcessIds)).contents
            record.assigned = d174.MAX_JOB_DIAGNOSTIC_PIDS + 1
            record.listed = d174.MAX_JOB_DIAGNOSTIC_PIDS
            for index in range(record.listed):
                record.pids[index] = index + 1
            ctypes.cast(returned, ctypes.POINTER(ctypes.c_uint32)).contents.value = ctypes.sizeof(
                ProcessIds
            )
            return 1

        kernel = type(
            "Kernel",
            (),
            {
                "QueryInformationJobObject": mock.Mock(side_effect=query_job),
                "OpenProcess": mock.Mock(return_value=0),
                "IsProcessInJob": mock.Mock(return_value=0),
                "QueryFullProcessImageNameW": mock.Mock(return_value=0),
                "WaitForSingleObject": mock.Mock(return_value=258),
                "CloseHandle": mock.Mock(return_value=1),
            },
        )()
        job = type("Job", (), {"_handle": 7, "_kernel32": kernel})()
        report = d174._job_process_diagnostic(
            job, root_pid=99, deadline=d174.time.monotonic() + 10
        )
        self.assertIn("truncated=true omitted=1", report)
        self.assertEqual(kernel.OpenProcess.call_count, d174.MAX_JOB_DIAGNOSTIC_PIDS)

    def test_member_snapshot_reports_more_data_without_reusing_partial_ids(self):
        kernel = type(
            "Kernel",
            (),
            {
                "QueryInformationJobObject": mock.Mock(return_value=0),
                "OpenProcess": mock.Mock(),
            },
        )()
        job = type("Job", (), {"_handle": 7, "_kernel32": kernel})()
        with mock.patch.object(d174.ctypes, "get_last_error", return_value=234, create=True):
            report = d174._job_process_diagnostic(
                job, root_pid=99, deadline=d174.time.monotonic() + 10
            )
        self.assertIn("truncated=true omitted=unknown", report)
        kernel.OpenProcess.assert_not_called()

    def test_member_snapshot_rejects_query_error_and_short_buffer(self):
        failure_kernel = type(
            "Kernel",
            (),
            {
                "QueryInformationJobObject": mock.Mock(return_value=0),
                "OpenProcess": mock.Mock(),
            },
        )()
        failure_job = type("Job", (), {"_handle": 7, "_kernel32": failure_kernel})()
        with mock.patch.object(d174.ctypes, "get_last_error", return_value=5, create=True):
            report = d174._job_process_diagnostic(
                failure_job, root_pid=99, deadline=d174.time.monotonic() + 10
            )
        self.assertIn("Job members=unavailable", report)
        failure_kernel.OpenProcess.assert_not_called()

        class ProcessIds(ctypes.Structure):
            _fields_ = [
                ("assigned", ctypes.c_uint32),
                ("listed", ctypes.c_uint32),
                ("pids", ctypes.c_size_t * d174.MAX_JOB_DIAGNOSTIC_PIDS),
            ]

        def short_query(_job, _info_class, out, _size, returned):
            record = ctypes.cast(out, ctypes.POINTER(ProcessIds)).contents
            record.assigned = 1
            record.listed = 1
            record.pids[0] = 123
            ctypes.cast(returned, ctypes.POINTER(ctypes.c_uint32)).contents.value = (
                ProcessIds.pids.offset
            )
            return 1

        short_kernel = type(
            "Kernel",
            (),
            {
                "QueryInformationJobObject": mock.Mock(side_effect=short_query),
                "OpenProcess": mock.Mock(),
            },
        )()
        short_job = type("Job", (), {"_handle": 7, "_kernel32": short_kernel})()
        report = d174._job_process_diagnostic(
            short_job, root_pid=99, deadline=d174.time.monotonic() + 10
        )
        self.assertIn("malformed snapshot", report)
        short_kernel.OpenProcess.assert_not_called()

    def test_member_snapshot_skips_native_query_after_deadline(self):
        kernel = type("Kernel", (), {"QueryInformationJobObject": mock.Mock()})()
        job = type("Job", (), {"_handle": 7, "_kernel32": kernel})()
        report = d174._job_process_diagnostic(job, root_pid=99, deadline=d174.time.monotonic() - 1)
        self.assertEqual(report, "Job members=omitted(deadline)")
        kernel.QueryInformationJobObject.assert_not_called()

    def test_pid_snapshot_only_runs_for_valid_refused_initial_counts(self):
        diagnostic = mock.Mock(return_value="Job members=bounded test snapshot")
        with mock.patch.object(d174, "_job_process_diagnostic", side_effect=diagnostic):
            result, _job, _process = self.run_windows_with_counts([(2, 1)])
        self.assertIn("Job members=bounded test snapshot", result[3] or "")
        diagnostic.assert_called_once()
        self.assertLessEqual(
            diagnostic.call_args.kwargs["deadline"], self.last_run_start + 5.0
        )

        for counts in (
            [OSError("accounting query failed")],
            [KeyboardInterrupt()],
            [(1, 1), (2, 0), (2, 0)],
            [(1, 2)],
        ):
            with self.subTest(counts=counts):
                diagnostic.reset_mock()
                with mock.patch.object(d174, "_job_process_diagnostic", side_effect=diagnostic):
                    self.run_windows_with_counts(counts)
                diagnostic.assert_not_called()

    def test_slow_pid_snapshot_cannot_extend_command_deadline(self):
        clock = {"late": False}

        def slow_snapshot(_job, *, root_pid, deadline):
            self.assertEqual(root_pid, 99)
            self.assertEqual(deadline, self.last_run_deadline)
            clock["late"] = True
            return "Job members=omitted(deadline)"

        with mock.patch.object(d174, "_job_process_diagnostic", side_effect=slow_snapshot):
            result, job, _process = self.run_windows_with_counts(
                [(2, 1)], late_offset=10, clock_holder=clock
            )
        self.assertTrue(result[4])
        self.assertFalse(result[6])
        self.assertTrue(job.terminated)

    def test_changed_settling_counts_stay_uncertain_after_cleanup(self):
        result, job, process = self.run_windows_with_counts(
            [(1, 1), (2, 0), (2, 0), (2, 0)]
        )
        self.assertIn("total=2 active=0", result[3] or "")
        self.assertTrue(process.released)
        self.assertFalse(result[6])
        self.assertTrue(job.terminated)

    def test_accounting_query_error_stays_uncertain_after_cleanup(self):
        result, job, _process = self.run_windows_with_counts(
            [OSError("accounting query failed"), (1, 0), (1, 0)]
        )
        self.assertIn("accounting query failed", result[3] or "")
        self.assertFalse(result[6])
        self.assertTrue(job.terminated)

    def test_root_handle_release_error_stays_uncertain_after_cleanup(self):
        result, job, process = self.run_windows_with_counts(
            [(1, 1), (1, 0), (1, 0)], release_error=OSError("root close failed")
        )
        self.assertIn("root close failed", result[3] or "")
        self.assertFalse(process.released)
        self.assertFalse(result[6])
        self.assertTrue(job.terminated)

    def test_previously_completed_job_children_follow_normal_eof_path(self):
        result, _job, _process = self.run_windows_with_counts([(3, 0)])
        self.assertEqual(result[0], 0)
        self.assertIsNone(result[3])
        self.assertTrue(result[6])

    def test_root_only_lag_settles_to_zero_after_handle_release(self):
        result, _job, process = self.run_windows_with_counts(
            [(1, 1), (1, 1), (1, 0)]
        )
        self.assertEqual(result[0], 0)
        self.assertTrue(process.released)
        self.assertIsNone(result[3])
        self.assertTrue(result[6])

    def test_timeout_while_root_lag_settles_stays_uncertain(self):
        result, job, process = self.run_windows_with_counts(
            [(1, 1), *([(1, 1)] * 100), (1, 0), (1, 0)], duration=0.2
        )
        self.assertTrue(result[4])
        self.assertTrue(process.released)
        self.assertFalse(result[6])
        self.assertTrue(job.terminated)

    def test_stream_error_during_root_lag_stays_uncertain_after_cleanup(self):
        result, job, _process = self.run_windows_with_counts(
            [(1, 1), (1, 0), (1, 0)], stream_error=OSError("pipe query failed")
        )
        self.assertIn("pipe query failed", result[3] or "")
        self.assertFalse(result[6])
        self.assertTrue(job.terminated)

    def test_root_only_zero_observed_at_deadline_is_too_late(self):
        for offset in (0, 0.001):
            with self.subTest(offset=offset):
                result, job, process = self.run_windows_with_counts(
                    [(1, 1), (1, 0), (1, 0)],
                    late_after_query=2,
                    late_offset=offset,
                )
                self.assertTrue(result[4])
                self.assertIn("at or after the deadline", result[3] or "")
                self.assertIn("latest successful total=1 active=0", result[3] or "")
                self.assertTrue(process.released)
                self.assertFalse(result[6])
                self.assertTrue(job.terminated)

    def test_normal_eof_observed_at_deadline_is_too_late(self):
        for offset in (0, 0.001):
            with self.subTest(offset=offset):
                result, job, _process = self.run_windows_with_counts(
                    [(2, 0), (2, 0), (2, 0)],
                    late_after_poll=2,
                    late_offset=offset,
                )
                self.assertTrue(result[4])
                self.assertIn("at or after the deadline", result[3] or "")
                self.assertIn("initial total=2 active=0", result[3] or "")
                self.assertFalse(result[6])
                self.assertTrue(job.terminated)

    def test_root_not_signalled_by_deadline_stays_uncertain_after_cleanup(self):
        result, job, _process = self.run_windows_with_counts(
            [(1, 0), (1, 0)], unsignalled=True, duration=0.05
        )
        self.assertTrue(result[4])
        self.assertIn("no Windows Job accounting snapshot succeeded", result[3] or "")
        self.assertFalse(result[6])
        self.assertTrue(job.terminated)

    def test_first_process_poll_error_stays_uncertain_after_cleanup(self):
        result, job, _process = self.run_windows_with_counts(
            [(1, 0), (1, 0)], poll_error=OSError("WaitForSingleObject failed")
        )
        self.assertIn("WaitForSingleObject failed", result[3] or "")
        self.assertIn("no Windows Job accounting snapshot succeeded", result[3] or "")
        self.assertFalse(result[6])
        self.assertTrue(job.terminated)

    def test_normal_snapshot_pipe_error_stays_uncertain_after_cleanup(self):
        result, job, _process = self.run_windows_with_counts(
            [(2, 0), (2, 0), (2, 0)], stream_error=OSError("normal pipe failed")
        )
        self.assertIn("initial total=2 active=0", result[3] or "")
        self.assertIn("normal pipe failed", result[3] or "")
        self.assertFalse(result[6])
        self.assertTrue(job.terminated)

    def test_normal_snapshot_without_pipe_eof_at_deadline_stays_uncertain(self):
        result, job, _process = self.run_windows_with_counts(
            [(2, 0), (2, 0), (2, 0)], pipe_stuck=True, duration=0.05
        )
        self.assertTrue(result[4])
        self.assertIn("initial total=2 active=0", result[3] or "")
        self.assertFalse(result[6])
        self.assertTrue(job.terminated)

    def test_orderly_callback_refusal_before_accounting_can_reap_cleanly(self):
        result, job, _process = self.run_windows_with_counts(
            [(1, 0), (1, 0)],
            unsignalled=True,
            callback_error=d174.GateError("invalid Cargo record"),
        )
        self.assertIn("invalid Cargo record", result[3] or "")
        self.assertTrue(result[6])
        self.assertTrue(job.terminated)

    def test_callback_refusal_during_root_lag_stays_uncertain(self):
        result, job, _process = self.run_windows_with_counts(
            [(1, 1), (1, 0), (1, 0)],
            callback_error=d174.GateError("invalid Cargo record"),
        )
        self.assertIn("invalid Cargo record", result[3] or "")
        self.assertFalse(result[6])
        self.assertTrue(job.terminated)


if __name__ == "__main__":
    unittest.main()
