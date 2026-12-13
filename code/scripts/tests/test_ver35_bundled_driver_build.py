"""Source sets and build profiles cannot borrow legacy native authority."""

from __future__ import annotations

import base64
import copy
import hashlib
import sys
import unittest
from dataclasses import replace
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_compiler_metadata as metadata_fixtures
import test_ver35_compiler_support as support_fixtures
import test_ver35_driver_build as legacy_fixtures
import test_ver35_producer_source_snapshot as source_fixtures
import ver35_bundled_driver_build as build
from ver35_definition_coverage import DefinitionCoverageError, _native

compiler = build.compiler


def identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


class BundledBuildTests(unittest.TestCase):
    def setUp(self):
        self.metadata = metadata_fixtures.MetadataTests()
        self.metadata.setUp()
        self.addCleanup(self.metadata.doCleanups)
        self.support = support_fixtures.CompilerSupportTests()
        self.support.setUp()
        self.addCleanup(self.support.doCleanups)
        self.source = source_fixtures.SourceSnapshotTests()
        self.source.setUp()
        self.addCleanup(self.source.doCleanups)
        self.payloads = {"usr/bin/cc": b"inert trusted cc", build.legacy.LLVM_TARGET: b"inert trusted LLVM"}
        self.tools = {name: identity(raw) for name, raw in self.payloads.items()}
        self.arguments = {"toolchain": "/trusted/rust", "metadata_pins": self.metadata.pins, "support_pins": self.support.pins,
                          "source_bundle_sha256": self.source.pin}

    def run_build(self, failure=None, *, instrumented=False):
        fake = legacy_fixtures.DriverDocker(failure)
        function = build.build_bundled_definition_coverage_driver if instrumented else build.build_bundled_definition_driver
        with patch.object(build.sources, "ROOT", self.source.root), patch.object(compiler, "run_trusted_tool", fake), patch.object(
            build.legacy.linker, "_linker_tools_bundle", side_effect=lambda *_a, **_k: (dict(self.payloads), copy.deepcopy(self.tools))
        ) as tools:
            result = function(**self.arguments, docker="/trusted/docker")
        return result, fake, tools

    def test_both_profiles_stage_every_retained_source_manifest_metadata_and_bound_native(self):
        for instrumented in (False, True):
            result, fake, tools = self.run_build(instrumented=instrumented)
            case = build.INSTRUMENTED if instrumented else build.PRODUCTION
            self.assertEqual(set(result["cases"]), {case})
            self.assertEqual(result["source_bundle"]["identity"]["sha256"], self.source.pin)
            self.assertEqual(result["source_bundle"]["physical_layout"], "observed-fixed-roles-matched")
            self.assertEqual(result["tools"], self.tools)
            self.assertEqual(result["driver"], identity(legacy_fixtures.ELF))
            self.assertEqual(result["measurement_status"], "not-measured")
            self.assertEqual(result["eligibility"], "not-evaluated")
            self.assertEqual(result["source_correspondence"], "not-established")
            for name in ("main.rs", "statements.rs", "manifest.json"):
                self.assertEqual(fake.staged["input/producer-src/"+name], (self.source.root/name).read_bytes())
            metadata, support = self.metadata.capture(), self.support.capture()
            self.assertEqual(result["metadata"], metadata.describe())
            self.assertEqual(result["support"], support.describe())
            for asset in (*metadata.assets, *support.assets):
                prefix = "opt/rust/lib/" if asset.filename == "librustc_driver-62d0ff9ea62999cc.rmeta" else "input/compiler-metadata/"
                self.assertEqual(fake.staged[prefix+asset.filename], asset.payload)
            self.assertEqual(fake.staged[build.legacy.LLVM_ALIAS], build.legacy.LLVM_SCRIPT)
            reserved = sum(len(raw) for key, raw in fake.staged.items() if key not in self.payloads)
            self.assertEqual(tools.call_args.kwargs, {"input_files": 258, "input_bytes": reserved, "profile": "trusted-driver-build"})
            self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 1)
            self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])
            with self.assertRaises(DefinitionCoverageError):
                _native(result, instrumented=instrumented)

    def test_source_and_compiler_input_admission_precede_tools(self):
        with patch.object(compiler, "_compiler_session", side_effect=AssertionError("before tools")), patch.object(build.sources, "ROOT", self.source.root):
            for pin in (None, "F"*64, "0"*64):
                with self.assertRaises(build.BundledBuildError):
                    build.build_bundled_definition_driver(**(self.arguments | {"source_bundle_sha256": pin}))
            for fixture in (self.metadata, self.support):
                original = fixture.pins.read_bytes()
                fixture.pins.write_bytes(b"private_marker")
                with self.assertRaises(build.BundledBuildError) as error:
                    build.build_bundled_definition_driver(**self.arguments)
                self.assertNotIn("private_marker", str(error.exception))
                fixture.pins.write_bytes(original)
        for key in ("source_path", "source_override", "native_override", "profile", "report_override"):
            with self.assertRaises(TypeError):
                build.build_bundled_definition_driver(**self.arguments, **{key: "other"})

    def test_owned_snapshot_shape_and_retained_bytes_are_independently_readmitted(self):
        source = self.source.capture()
        variants = [None, {}, replace(source, bundle=None), replace(source, bundle=replace(source.bundle, members=list(source.bundle.members))),
                    replace(source, bundle=replace(source.bundle, members=source.bundle.members[::-1])),
                    replace(source, bundle=replace(source.bundle, members=(None, *source.bundle.members[1:]))),
                    replace(source, bundle=replace(source.bundle, members=(replace(source.bundle.members[0], name=1), source.bundle.members[1]))),
                    replace(source, bundle=replace(source.bundle, members=(replace(source.bundle.members[0], payload=b"wrong bytes"), source.bundle.members[1])))]
        for value in variants:
            with patch.object(build.sources, "snapshot_producer_sources", return_value=value), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before tools")), self.assertRaises(build.BundledBuildError):
                build.build_bundled_definition_driver(**self.arguments)

    def test_snapshot_replacement_after_admission_does_not_change_staged_bytes(self):
        original = compiler._compiler_session
        sources = {name: (self.source.root/name).read_bytes() for name in ("main.rs", "statements.rs", "manifest.json")}
        metadata, support = self.metadata.capture(), self.support.capture()

        def replace_paths(*args, **kwargs):
            for name in sources:
                (self.source.root/name).write_bytes(b"later inert source replacement")
            (self.metadata.root/metadata.assets[0].filename).write_bytes(b"later metadata replacement")
            (self.support.root/support.assets[0].filename).write_bytes(b"later support replacement")
            return original(*args, **kwargs)

        with patch.object(compiler, "_compiler_session", side_effect=replace_paths):
            _, fake, _ = self.run_build()
        for name, raw in sources.items():
            self.assertEqual(fake.staged["input/producer-src/"+name], raw)
        for asset in (metadata.assets[0], support.assets[0]):
            self.assertEqual(fake.staged["input/compiler-metadata/"+asset.filename], asset.payload)

    def test_staging_rejects_duplicate_roles_collisions_missing_llvm_and_budgets(self):
        source, metadata, support = self.source.capture(), self.metadata.capture(), self.support.capture()
        repeated = replace(metadata, assets=(*metadata.assets, metadata.assets[0]))
        with self.assertRaises(compiler.CompilerError):
            build._stage("/unused", lambda *_a: self.fail("before tools"), source, repeated, support)
        for initial, limits in (({}, (384, 1024**3)),
                                ({build.legacy.LLVM_TARGET: b"inert", "input/producer-src/main.rs": b"collision"}, (384, 1024**3)),
                                ({build.legacy.LLVM_TARGET: b"inert"}, (1, 1024**3)),
                                ({build.legacy.LLVM_TARGET: b"inert"}, (384, 1))):
            with patch.object(build.legacy.linker, "_linker_tools_bundle", return_value=(dict(initial), {})), patch.object(
                compiler, "_bundle_limits", return_value=limits
            ), self.assertRaises(compiler.CompilerError):
                build._stage("/unused", lambda *_a: self.fail("no tools"), source, metadata, support)

    def test_runtime_shape_catalog_cases_argv_and_native_streams_are_rechecked(self):
        original = compiler._compiler_session
        for mode in ("root-type", "extra", "tools", "shared-tools", "case", "argv", "native-type", "native-extra", "streams", "status", "stdout", "projection", "artifact"):
            def drift(*args, mode=mode, **kwargs):
                value = original(*args, **kwargs)
                case = build.PRODUCTION
                native = value["cases"][case]
                if mode == "root-type":
                    return None
                if mode == "extra":
                    value["eligibility"] = "invented-pass"
                elif mode == "tools":
                    value["tools"] = {}
                elif mode == "shared-tools":
                    value["tools"]["usr/bin/cc"]["sha256"] = "0"*64
                elif mode == "case":
                    value["cases"] = {}
                elif mode == "argv":
                    value["invocations"][case] = ["unreviewed"]
                elif mode == "native-type":
                    value["cases"][case] = None
                elif mode == "native-extra":
                    native["source"] = "unreviewed"
                elif mode == "streams":
                    native["streams"] = {}
                elif mode == "status":
                    native["returncode"] = True
                elif mode == "stdout":
                    raw = b"unexpected"
                    native["streams"]["stdout"] = identity(raw) | {"base64": base64.b64encode(raw).decode("ascii")}
                elif mode == "projection":
                    native["native_projection"]["length"] = 1
                elif mode == "artifact":
                    native["streams"]["artifact"]["sha256"] = "0"*64
                return value
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(build.BundledBuildError):
                self.run_build()
        # No owned stage invocation cannot be replaced by a hand-authored run.
        with patch.object(compiler, "_compiler_session", return_value={"image": "inert", "tools": self.tools, "cases": {}, "invocations": {}}), self.assertRaises(build.BundledBuildError):
            self.run_build()
        self.tools = {}
        with self.assertRaises(build.BundledBuildError):
            self.run_build()

    def test_transport_native_and_resource_failures_refuse_for_both_profiles(self):
        for instrumented in (False, True):
            for failure in ("native-status", "native-format", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
                with self.subTest(instrumented=instrumented, failure=failure), self.assertRaises(build.BundledBuildError):
                    self.run_build(failure, instrumented=instrumented)

    def test_only_closed_new_build_recipes_receive_bootstrap_hir_instrumentation(self):
        self.assertEqual(compiler.DRIVER_BUILDS, {"trusted-driver-build", "trusted-definition-driver-build", "trusted-definition-coverage-build"})
        for case in (build.PRODUCTION, build.INSTRUMENTED):
            argv = compiler._rustc_argv(case)
            self.assertEqual(argv[argv.index("--crate-name")+1], "ver35_bundled_definition_driver")
            self.assertEqual(argv[-3], "/input/producer-src/main.rs")
            self.assertIn("panic=unwind", argv)
            self.assertIn("rustc_hir=/input/compiler-metadata/librustc_hir-37dd0a62db566859.rmeta", argv)
            self.assertEqual("instrument-coverage" in argv, case == build.INSTRUMENTED)
            self.assertEqual("strip=none" in argv, case == build.INSTRUMENTED)
            self.assertIn("/usr/bin/env RUSTC_BOOTSTRAP=1 /opt/rust/bin/rustc", compiler._script(case))
            for mode in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage", "callee-coverage"):
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture=mode)
            for values in ((1, b"", b"", legacy_fixtures.ELF), (0, b"unexpected", b"", legacy_fixtures.ELF),
                           (0, b"", b"warning", legacy_fixtures.ELF), (0, b"", b"", b"not ELF")):
                with self.assertRaises(compiler.CompilerError):
                    compiler._case(case, values)


if __name__ == "__main__":
    unittest.main()
