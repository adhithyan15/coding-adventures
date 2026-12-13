"""A seventh installed context cannot borrow the other snapshots' policies."""

from __future__ import annotations

import base64
import copy
import hashlib
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_callee_context_probe as fixed_entry
import test_ver35_callee_import_context as context_data
import test_ver35_installed_callee_views as old_entry
import ver35_installed_callee_context as capture
from test_ver35_compiler_probe import frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_mir_projection import encode
from ver35_process import ToolResult


def packet(failure=None):
    value = context_data.fixture()
    if failure == "context-profile":
        value["profile"] = "fixed-fixture"
    elif failure == "context-inventory":
        rows = value["extern_projection"]["inventory"]["definitions"]
        rows.append({"index": len(rows), "kind": "module", "parent": 0, "payload": {}})
    elif failure == "context-crate":
        referenced = value["callees"]["mir"]["external_crates"][0]["index"]
        next(row for row in value["extern_projection"]["external_crates"] if row["index"] == referenced)["stable_crate_id"] = "9"*16
    elif failure == "context-empty":
        callee = value["callees"]
        callee["definitions"] = []
        callee["mir"]["external_crates"] = []
        for body in callee["mir"]["bodies"]:
            for block in body["blocks"]:
                if block["callee"] is not None:
                    block["callee"] = {"kind": "function-pointer", "instance": "not-resolved"}
        capture.context.decode_context(encode(value))
    elif failure in ("context-std", "context-unreviewed", "context-unresolved"):
        imports = value["extern_projection"]
        if failure == "context-unresolved":
            imports["bindings"][2].update(kind="unresolved", crate=None)
        else:
            imports["external_crates"][1]["name"] = "std" if failure == "context-std" else "private_crate"
        # A fully well-formed context must reach its OWN policy, rather than
        # accidentally fail nested schema admission before that decision.
        capture.context.decode_context(encode(value))
    return value


class SevenViewDocker(old_entry.SixViewDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-")
            if case == capture.compiler.CALLEE_CONTEXT_INSTALLED_CASE:
                self.calls.append((argv, kwargs))
                return ToolResult(0, frame(artifact=encode(packet(self.failure))), b"")
        return super().__call__(argv, **kwargs)


class InstalledContextTests(unittest.TestCase):
    def setUp(self):
        self.old = old_entry.InstalledCalleeTests()
        self.old.setUp()
        self.addCleanup(self.old.doCleanups)
        self.arguments = dict(self.old.arguments)
        premise = fixed_entry.CalleeContextProbeTests()
        premise.setUp()
        self.fixed = premise.run_probe()[0]

    def run_capture(self, failure=None, premise=None):
        old = self.old.old
        fake = SevenViewDocker(old.views.source_packet, old.views.import_packet,
                               old_entry.old_entry.prior.prior.journal(old.views.source.members),
                               old.use.use_packet, old.module_packet, failure)
        with patch.object(capture.probe, "probe_callee_context", side_effect=premise, return_value=self.fixed) as owned, patch.object(
            capture.compiler, "run_trusted_tool", fake
        ), patch.object(capture.compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))):
            result = capture.capture_installed_callee_context(**self.arguments, docker="/trusted/docker")
        return result, fake, owned

    def test_seven_views_keep_separate_ids_and_only_seventh_own_policy_correspondence(self):
        with patch.object(capture.probe, "_premise", side_effect=AssertionError("fixture obligations are not installed obligations")):
            result, fake, owned = self.run_capture()
        self.assertEqual(result["callee_import_context"]["callees"]["external_definition_count"], 2)
        self.assertEqual(result["callee_import_policy"], "not-established")
        self.assertEqual(result["compiler_local_ids"], "not-joined")
        self.assertEqual(result["view_relation"], "same-immutable-input-image")
        for key in ("capability_verdict", "eligibility"):
            self.assertEqual(result[key], "not-evaluated")
        self.assertEqual(result["producer_origin"], "not-authenticated")
        self.assertEqual(result["statement_effects"], "not-analyzed")
        policy = result["context_import_policy"]
        self.assertEqual(policy["observation"], "known-import-obligations-satisfied-data-only")
        self.assertEqual(policy["projection"], result["callee_import_context"]["extern_projection"]["identity"])
        self.assertNotEqual(policy["projection"], result["import_policy"]["projection"])
        self.assertEqual(sum(argv[2] == "import" for argv, _ in fake.calls), 1)
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 7)
        for name, raw in self.old.old.views.source.members.items():
            self.assertEqual(fake.staged["input/codec/"+name], raw)
        self.assertEqual(set(result["runtime"]["cases"]), set(capture.CASES))
        owned.assert_called_once_with(**{key: self.arguments[key] for key in
                                      ("toolchain", "metadata_pins", "support_pins", "source_sha256")}, docker="/trusted/docker")
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_source_admission_precedes_tools_and_original_bytes_survive_replacement(self):
        with patch.object(capture.probe, "probe_callee_context", side_effect=AssertionError("before tools")), self.assertRaises(capture.InstalledContextError):
            capture.capture_installed_callee_context(**(self.arguments | {"version": "other"}))
        source = self.old.old.views.source
        digest = hashlib.sha256(source.artifact.read_bytes()).hexdigest()
        original = source.members["src/lib.rs"]

        def replace(**_kwargs):
            source.artifact.write_bytes(b"inert replacement")
            (source.repo/"code/packages/rust/wasm-leb128/src/lib.rs").write_bytes(b"inert replacement")
            return self.fixed

        result, fake, _ = self.run_capture(premise=replace)
        self.assertEqual(result["artifact"]["sha256"], digest)
        self.assertEqual(fake.staged["input/codec/src/lib.rs"], original)

    def test_all_eleven_native_identities_build_source_and_closed_parent_shapes_are_bound(self):
        original = copy.deepcopy(self.fixed)
        for index in range(11):
            self.fixed = copy.deepcopy(original)
            parent = self.fixed["fixtures"]
            (self.fixed, parent, *capture.probe.prior._views(parent["resolver_fixtures"]))[index]["driver"]["sha256"] = "b"*64
            with self.subTest(index=index), self.assertRaises(capture.InstalledContextError):
                self.run_capture()
        for mode in ("schema", "parent-schema", "cases", "parent-cases", "source", "build-schema", "projection", "missing"):
            self.fixed = copy.deepcopy(original)
            built = capture.probe.prior._views(self.fixed["fixtures"]["resolver_fixtures"])[-1]["build"]
            if mode == "schema":
                self.fixed["schema"] = "other"
            elif mode == "parent-schema":
                self.fixed["fixtures"]["schema"] = "other"
            elif mode == "cases":
                self.fixed["runtime"] = {}
            elif mode == "parent-cases":
                self.fixed["fixtures"]["runtime"] = {}
            elif mode == "source":
                built["source"]["sha256"] = "b"*64
            elif mode == "build-schema":
                built["schema"] = "other"
            elif mode == "projection":
                built["cases"]["trusted-definition-driver-build"]["native_projection"]["length"] = 1
            else:
                self.fixed = {}
            with self.subTest(mode=mode), self.assertRaises(capture.InstalledContextError):
                self.run_capture()

    def test_all_eleven_fixed_source_identities_and_twenty_one_catalogs_precede_tools(self):
        views = capture.probe.prior._views(self.fixed["fixtures"]["resolver_fixtures"])
        sources = [*self.fixed["sources"].values(), *views[-2]["fixtures"].values()]
        self.assertEqual(len(sources), 11)
        runs = [view["runtime"]["valid"] for view in views[2:]] + list(views[0]["runtime"].values()) + list(
            self.fixed["fixtures"]["runtime"].values()) + list(self.fixed["runtime"].values())
        self.assertEqual(len(runs), 21)
        for row, key, drift in [(row, "sha256", "b"*64) for row in sources]+[(run, "tools", {}) for run in runs]:
            saved = row[key]
            row[key] = drift
            with patch.object(capture.compiler, "_compiler_session", side_effect=AssertionError("before runtime")), self.assertRaises(capture.InstalledContextError):
                self.run_capture()
            row[key] = saved
        # Nonempty but different is distinct from an absent catalog.
        runs[-1]["tools"] = copy.deepcopy(runs[-1]["tools"])
        runs[-1]["tools"]["unreviewed"] = {"sha256": "b"*64, "length": 1}
        with self.assertRaises(capture.InstalledContextError):
            self.run_capture()

    def test_own_context_policy_refuses_std_unresolved_and_unreviewed_despite_three_old_passes(self):
        for failure in ("context-std", "context-unresolved", "context-unreviewed"):
            with self.subTest(failure=failure), patch.object(capture.legacy, "_decode_views", wraps=capture.legacy._decode_views) as older, patch.object(
                capture, "check_core_imports", wraps=capture.check_core_imports
            ) as own, self.assertRaises(capture.InstalledContextError):
                self.run_capture(failure)
            older.assert_called_once()
            own.assert_called_once_with(capture.context.decode_context(encode(packet(failure))).extern_projection.canonical)

    def test_old_views_sixth_seventh_and_lifecycle_failures_all_refuse(self):
        for failure in ("context-profile", "context-inventory", "context-crate", "context-empty", "callee-profile", "callee-hash",
                        "callee-coverage", "callee-empty", "module-context", "module-std", "module-reference", "use-context", "use-std",
                        "use-reference", "loader-bytes", "loader-denied", "loader-cwd", "loader-budget", "source-bytes", "import-profile",
                        "import-binding", "run", "framing", "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(capture.InstalledContextError):
                self.run_capture(failure)
        with self.assertRaises(capture.InstalledContextError) as error:
            self.run_capture(premise=capture.probe.ContextProbeError("private_marker"))
        self.assertNotIn("private_marker", str(error.exception))

    def test_runtime_catalog_cases_argv_stream_and_context_are_independently_readmitted(self):
        original = capture.compiler._compiler_session
        for part in ("tools", "cases", "argv", "stream", "artifact"):
            def drift(*args, part=part, **kwargs):
                value = original(*args, **kwargs)
                case = capture.compiler.CALLEE_CONTEXT_INSTALLED_CASE
                if part == "tools":
                    value["tools"] = {}
                elif part == "cases":
                    del value["cases"][case]
                elif part == "argv":
                    value["invocations"][case] = ["unreviewed"]
                elif part == "stream":
                    value["cases"][case]["streams"]["artifact"]["sha256"] = "b"*64
                else:
                    raw = encode(packet("context-crate"))
                    value["cases"][case]["streams"]["artifact"] = capture._identity(raw) | {"base64": base64.b64encode(raw).decode("ascii")}
                return value
            with self.subTest(part=part), patch.object(capture.compiler, "_compiler_session", side_effect=drift), self.assertRaises(capture.InstalledContextError):
                self.run_capture()
        for key in ("report_override", "source_override", "native_override", "command_override"):
            with self.assertRaises(TypeError):
                capture.capture_installed_callee_context(**self.arguments, **{key: {}})


if __name__ == "__main__":
    unittest.main()
