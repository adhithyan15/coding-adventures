"""Fixed trusted source/inert metadata and fake guest compilation; no host execution."""

from __future__ import annotations

import contextlib
import hashlib
import io
import json
import runpy
import sys
import unittest
from dataclasses import replace
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_compiler_metadata as metadata_fixtures
import test_ver35_compiler_probe as compiler_fixtures
import test_ver35_compiler_support as support_fixtures
import ver35_driver_build as driver
from test_ver35_compiler_probe import VERSION, FakeDocker, frame
from test_ver35_linker_probe import ELF
from ver35_process import ToolResult

compiler = driver.compiler


class DriverDocker(FakeDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "export-status", "framing"):
            self.calls.append((argv, kwargs))
            if self.failure == "native-status":
                return ToolResult(0, frame(1, stderr=b"fixed build refusal", artifact=b""), b"")
            return ToolResult(0, frame(artifact=b"not ELF" if self.failure == "native-format" else ELF), b"")
        return super().__call__(argv, **kwargs)


class DriverTests(unittest.TestCase):
    def setUp(self):
        self.metadata = metadata_fixtures.MetadataTests()
        self.metadata.setUp()
        self.addCleanup(self.metadata.doCleanups)
        self.support = support_fixtures.CompilerSupportTests()
        self.support.setUp()
        self.addCleanup(self.support.doCleanups)
        self.source = self.metadata.work / "fixed-driver.rs"
        self.source.write_bytes(b"// inert trusted driver fixture\nfn main() {}\n")
        selected = patch.object(driver, "SOURCE", self.source)
        selected.start()
        self.addCleanup(selected.stop)
        self.arguments = {"toolchain": "/trusted/rust", "metadata_pins": self.metadata.pins, "support_pins": self.support.pins,
                          "source_sha256": hashlib.sha256(self.source.read_bytes()).hexdigest()}

    def build(self, failure=None):
        fake = DriverDocker(failure)
        with patch.object(compiler, "run_trusted_tool", fake), patch.object(
            driver.linker, "_linker_tools_bundle", return_value=({"usr/bin/cc": b"inert trusted tool", driver.LLVM_TARGET: b"inert trusted LLVM"}, {})
        ) as tools:
            result = driver.build_fixed_driver(**self.arguments, docker="/trusted/docker")
        return result, fake, tools

    def test_admitted_source_and_metadata_are_reserved_staged_and_bound(self):
        result, fake, tools = self.build()
        self.assertEqual(result["schema"], driver.SCHEMA)
        self.assertEqual(result["driver_kind"], "fixed-candidate-free-probe")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(result["build_receipt"], "not-authenticated")
        self.assertEqual(result["source_correspondence"], "not-established")
        self.assertEqual(result["source"]["sha256"], self.arguments["source_sha256"])
        snapshot = self.metadata.capture()
        self.assertEqual(result["metadata"], snapshot.describe())
        support = self.support.capture()
        self.assertEqual(result["support"], support.describe())
        self.assertEqual(fake.staged["input/fixed-driver.rs"], self.source.read_bytes())
        for asset in snapshot.assets:
            directory = "opt/rust/lib/" if asset.filename == "librustc_driver-62d0ff9ea62999cc.rmeta" else "input/compiler-metadata/"
            self.assertEqual(fake.staged[directory + asset.filename], asset.payload)
        for asset in support.assets:
            self.assertEqual(fake.staged["input/compiler-metadata/" + asset.filename], asset.payload)
        self.assertNotIn("input/compiler-metadata/librustc_driver-62d0ff9ea62999cc.so", fake.staged)
        self.assertEqual(fake.staged[driver.LLVM_ALIAS], driver.LLVM_SCRIPT)
        self.assertEqual(result["llvm_linker_input"]["sha256"], hashlib.sha256(driver.LLVM_SCRIPT).hexdigest())
        self.assertEqual(tools.call_args.kwargs, {"input_files": 256,
                         "input_bytes": len(self.source.read_bytes()) + len(driver.LLVM_SCRIPT)
                         + sum(len(asset.payload) for asset in (*snapshot.assets, *support.assets)),
                         "profile": "trusted-driver-build"})
        self.assertEqual(set(result["cases"]), {"trusted-driver-build"})
        self.assertEqual(result["cases"]["trusted-driver-build"]["native_projection"]["sha256"], hashlib.sha256(ELF).hexdigest())
        runs = [(args, kwargs) for args, kwargs in fake.calls if args[2] == "run"]
        self.assertEqual(len(runs), 1)
        self.assertEqual(runs[0][1]["max_output"], 12 * 1024 * 1024)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_unknown_source_hash_and_metadata_drift_refuse_before_tools(self):
        with patch.object(compiler, "_compiler_session", side_effect=AssertionError("must not build")):
            for source_hash in (None, "A" * 64, "a" * 64, "invalid"):
                with self.subTest(source_hash=source_hash), self.assertRaises(driver.DriverError):
                    driver.build_fixed_driver(**(self.arguments | {"source_sha256": source_hash}))
            self.support.pins.write_bytes(b"inert invalid support policy")
            with self.assertRaises(driver.DriverError):
                driver.build_fixed_driver(**self.arguments)
            self.support.write()
            self.source.write_bytes(b"inert source drift")
            with self.assertRaises(driver.DriverError):
                driver.build_fixed_driver(**self.arguments)
            self.source.write_bytes(b"// inert trusted driver fixture\nfn main() {}\n")
            self.metadata.pins.write_bytes(b"invalid metadata policy")
            with self.assertRaises(driver.DriverError):
                driver.build_fixed_driver(**self.arguments)
        with self.assertRaises(TypeError):
            driver.build_fixed_driver(**self.arguments, source_override="not allowed")

    def test_snapshot_bytes_survive_later_path_replacement(self):
        source = self.source.read_bytes()
        snapshot = self.metadata.capture()
        support = self.support.capture()
        original = compiler._compiler_session

        def session(*args, **kwargs):
            self.source.write_bytes(b"inert later source replacement")
            (self.metadata.root / snapshot.assets[0].filename).write_bytes(b"inert later metadata replacement")
            (self.support.root / support.assets[0].filename).write_bytes(b"inert later support replacement")
            return original(*args, **kwargs)

        with patch.object(compiler, "_compiler_session", side_effect=session):
            _, fake, _ = self.build()
        self.assertEqual(fake.staged["input/fixed-driver.rs"], source)
        self.assertEqual(fake.staged["input/compiler-metadata/" + snapshot.assets[0].filename], snapshot.assets[0].payload)
        self.assertEqual(fake.staged["input/compiler-metadata/" + support.assets[0].filename], support.assets[0].payload)

    def test_staging_collision_and_final_profile_limits_refuse(self):
        snapshot = self.metadata.capture()
        repeated = replace(snapshot, assets=(*snapshot.assets, snapshot.assets[0]))
        with self.assertRaises(compiler.CompilerError):
            driver._stage("/not-read", lambda *args: self.fail("no tools"), repeated, self.support.capture(), self.source.read_bytes())
        for initial, limits in [({driver.LLVM_TARGET: b"inert", "input/fixed-driver.rs": b"collision"}, (384, 1024 * 1024 * 1024)),
                                ({driver.LLVM_TARGET: b"inert"}, (1, 1024 * 1024 * 1024)),
                                ({driver.LLVM_TARGET: b"inert"}, (384, 1)), ({}, (384, 1024 * 1024 * 1024))]:
            with self.subTest(initial=initial), patch.object(driver.linker, "_linker_tools_bundle", return_value=(initial, {})), patch.object(
                compiler, "_bundle_limits", return_value=limits
            ), self.assertRaises(compiler.CompilerError):
                driver._stage("/trusted", lambda *args: self.fail("no tool"), snapshot, self.support.capture(), self.source.read_bytes())

    def test_fixed_invocation_and_bootstrap_are_confined_to_trusted_build(self):
        argv = compiler._rustc_argv("trusted-driver-build")
        self.assertEqual(argv[-3:], ("/input/fixed-driver.rs", "-o", "/out/fixed-driver"))
        self.assertEqual(argv[argv.index("--crate-name") + 1], "ver35_fixed_driver")
        for flag in ("--crate-type=bin", "prefer-dynamic", "linker=/usr/bin/cc", "linker-features=-lld", "link-arg=-fuse-ld=bfd"):
            self.assertIn(flag, argv)
        self.assertIn("rustc_driver=/opt/rust/lib/librustc_driver-62d0ff9ea62999cc.rmeta", argv)
        self.assertIn("rustc_driver=/opt/rust/lib/librustc_driver-62d0ff9ea62999cc.so", argv)
        self.assertEqual(sum(argument.startswith("rustc_driver=") for argument in argv), 2)
        self.assertIn("dependency=/opt/rust/lib", argv)
        self.assertIn("native=/opt/rust/lib", argv)
        self.assertIn("dependency=/input/compiler-metadata", argv)
        self.assertIn("panic=unwind", argv)
        script = compiler._script("trusted-driver-build")
        self.assertIn("/usr/bin/env RUSTC_BOOTSTRAP=1 /opt/rust/bin/rustc", script)
        self.assertEqual(script.splitlines()[1], "/usr/bin/env RUSTC_BOOTSTRAP=1 " + " ".join(argv)
                         + " > /out/stdout 2> /out/stderr || status=$?")
        self.assertNotIn("\n/out/fixed-driver", script)
        for case in set(compiler.PROFILES) - compiler.ALL_DRIVER_BUILDS - compiler.STATEMENT_FEATURE_CONTROLS:
            self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(case))
            if case not in compiler.DRIVER_RUNS and case not in compiler.LLVM_VERSION_RUNS and case not in compiler.LLVM_PROCESS_RUNS:
                self.assertIn("panic=abort", compiler._rustc_argv(case))
        arguments = compiler._arguments("fixture", "sha256:" + "a" * 64, "trusted-driver-build")
        self.assertIn("--read-only", arguments)
        self.assertEqual(arguments[arguments.index("--network") + 1], "none")
        self.assertIn("/out:rw,nosuid,nodev,noexec,mode=0700,uid=65534,gid=65534,size=16777216", arguments)
        self.assertEqual(compiler._frame_limits("valid"), (1024 * 1024, 512 * 1024))

    def test_resource_profiles_do_not_change_normal_limits(self):
        self.assertEqual(compiler._bundle_limits("standard"), (256, 768 * 1024 * 1024))
        self.assertEqual(compiler._bundle_limits("trusted-driver-build"), (384, 1024 * 1024 * 1024))
        for profile in (None, True, "arbitrary", "installed-codec"):
            with self.subTest(profile=profile), self.assertRaises(compiler.CompilerError):
                compiler._toolchain_bundle("/not-read", lambda *args: self.fail("must not run"), profile=profile)
            with self.assertRaises(compiler.CompilerError):
                driver.linker._linker_tools_bundle("/not-read", lambda *args: self.fail("must not run"),
                                                 input_bytes=0, input_files=0, profile=profile)

    def test_actual_compiler_commit_and_profile_specific_reservations_are_required(self):
        fixture = compiler_fixtures.CompilerTests()
        fixture.setUp()
        self.addCleanup(fixture.doCleanups)
        exact = VERSION.replace(b"\nhost:", b"\ncommit-hash: " + driver.metadata.COMPILER_COMMIT.encode() + b"\nhost:")

        def bundle(version, **reservation):
            def run(argv, cap):
                if argv[0] == "/usr/bin/ldd":
                    return ToolResult(0, f"driver.so => {fixture.root}/lib/driver.so (0x2)\n".encode(), b"")
                return ToolResult(0, version, b"")
            with patch.object(compiler.outer, "_bundle", return_value=({}, {})):
                return compiler._toolchain_bundle(fixture.root, run, profile="trusted-driver-build", **reservation)

        for version in (VERSION, exact.replace(driver.metadata.COMPILER_COMMIT.encode(), b"b" * 40)):
            with self.subTest(version=version[:30]), self.assertRaises(compiler.CompilerError):
                bundle(version)
        bundle(exact, input_files=256, input_bytes=compiler.MAX_BUNDLE + 1)
        for reservation in ({"input_files": 384}, {"input_bytes": 1024 * 1024 * 1024}):
            with self.assertRaises(compiler.CompilerError):
                bundle(exact, **reservation)

    def test_failed_output_and_teardown_cannot_create_a_build_receipt(self):
        for failure in ("run", "export-status", "framing", "native-status", "native-format", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(driver.DriverError):
                self.build(failure)

    def test_cli_only_exports_unqualified_data_or_fixed_refusals(self):
        args = ["--toolchain", "/trusted", "--metadata-pins", str(self.metadata.pins), "--support-pins", str(self.support.pins),
                "--source-sha256", self.arguments["source_sha256"]]
        output = io.StringIO()
        with patch.object(driver, "build_fixed_driver", side_effect=driver.DriverError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(driver.main(args), 1)
        self.assertNotIn(str(self.metadata.work), output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["build_receipt"], "not-authenticated")
        with patch.object(driver, "build_fixed_driver", return_value={"diagnostic_only": True}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(driver.main(args), 0)
        with patch.object(sys, "argv", [driver.__file__, *args[:-1], "invalid"]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(driver.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
