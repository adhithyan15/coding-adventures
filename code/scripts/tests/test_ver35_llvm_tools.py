"""Pinned inert tool resources confer no native execution or version proof."""

from __future__ import annotations

import copy
import dataclasses
import hashlib
import importlib.util
import json
import shutil
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_llvm_tools as core
import ver35_llvm_tools_snapshot as adapter


def identity(raw):
    return {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


class LLVMToolsTests(unittest.TestCase):
    def setUp(self):
        self.payloads = {role: b"inert tool resource: " + role.encode() for role in core.LIMITS}
        self.record = core.CONTEXT | {"assets": {role: identity(raw) for role, raw in self.payloads.items()}}

    def wire(self):
        return json.dumps(self.record, sort_keys=True).encode()

    def admit(self, reader=None):
        calls = []
        def read(role, limit):
            calls.append((role, limit))
            return self.payloads[role] if reader is None else reader(role, limit)
        return core.admit_llvm_tools(self.wire(), read_asset=read), calls

    def test_portable_exact_scoped_reads_retained_frozen_data_and_unestablished_states(self):
        result, calls = self.admit()
        self.assertEqual(calls, [(role, len(self.payloads[role])) for role in sorted(core.LIMITS)])
        self.assertEqual(tuple(asset.role for asset in result.assets), tuple(sorted(core.LIMITS)))
        for asset in result.assets:
            self.assertEqual(asset.payload, self.payloads[asset.role])
        self.payloads["cov"] = b"later replacement"
        self.assertNotEqual(result.assets[0].payload, self.payloads["cov"])
        with self.assertRaises(dataclasses.FrozenInstanceError):
            result.catalog = b"changed"
        report = result.describe()
        self.assertEqual(report["tool_format_version"], "not-validated")
        self.assertEqual(report["compiler_library_binding"], "not-established")
        self.assertEqual(report["processing"], "not-performed")
        self.assertEqual(report["eligibility"], "not-evaluated")
        self.assertNotIn("artifact_root", json.dumps(report))
        with self.assertRaises(TypeError):
            core.admit_llvm_tools(self.wire())

    def test_closed_profile_and_complete_exact_role_sets_refuse_before_reader(self):
        original = copy.deepcopy(self.record)
        changed = [None, [], original | {"schema": "other"}, original | {"target": "other"},
                   original | {"rust_version": "other"}, original | {"compiler_commit": "b"*40},
                   original | {"llvm_version": "other"}, original | {"llvm_commit": "b"*40},
                   original | {"extra": True}, original | {"assets": {}}, original | {"assets": []},
                   original | {"assets": original["assets"] | {"arbitrary": identity(b"x")}}]
        for value in changed:
            with self.subTest(value=value), self.assertRaises(core.LLVMToolsError):
                core.admit_llvm_tools(json.dumps(value).encode(), read_asset=lambda *_: self.fail("before reader"))
        for raw in (None, bytearray(self.wire()), b"", b"{"*5, b'{} {}', b'{"assets":NaN}', b'{"a":1.0}',
                    b'{"a":1,"a":2}', b"\xff", b" "*(core.MAX_PINS+1)):
            with self.subTest(raw=type(raw)), self.assertRaises(core.LLVMToolsError):
                core.admit_llvm_tools(raw, read_asset=lambda *_: self.fail("before reader"))
        for reader in (None, True, 7):
            with self.assertRaises(core.LLVMToolsError):
                core.admit_llvm_tools(self.wire(), read_asset=reader)

    def test_pin_types_per_role_aggregate_and_declared_bounds_precede_reads(self):
        original = copy.deepcopy(self.record)
        for role, maximum in core.LIMITS.items():
            for value in (None, [], {}, identity(b"x") | {"extra": 1}, {"length": 1},
                          {"sha256": "a"*64}, {"length": 1, "sha256": True}, {"length": 1, "sha256": "A"*64},
                          {"length": 1, "sha256": "bad"}, {"length": True, "sha256": "a"*64},
                          {"length": 0, "sha256": "a"*64}, {"length": maximum+1, "sha256": "a"*64}):
                self.record = copy.deepcopy(original)
                self.record["assets"][role] = value
                with self.subTest(role=role, value=value), self.assertRaises(core.LLVMToolsError):
                    self.admit(lambda *_: self.fail("before reader"))
        self.record = original
        with patch.object(core, "MAX_TOTAL", 1), self.assertRaises(core.LLVMToolsError):
            self.admit(lambda *_: self.fail("before reader"))
        # Exercise exact individual limits without allocating their real sizes.
        small = {role: len(raw) for role, raw in self.payloads.items()}
        with patch.object(core, "LIMITS", small), patch.object(core, "MAX_TOTAL", sum(small.values())):
            self.admit()

    def test_provider_types_lengths_identity_and_error_privacy(self):
        for raw in (None, bytearray(b"x"), b"", b"wrong", b"x"*100):
            with self.subTest(raw=type(raw)), self.assertRaises(core.LLVMToolsError):
                self.admit(lambda *_, raw=raw: raw)
        with self.assertRaises(core.LLVMToolsError):
            self.admit(lambda role, _limit: b"x"*len(self.payloads[role]))
        def failed(*_):
            raise RuntimeError("private-provider-value")
        with self.assertRaises(core.LLVMToolsError) as error:
            self.admit(failed)
        self.assertNotIn("private-provider-value", str(error.exception))
        self.assertIsNone(error.exception.__cause__)

    def test_pure_import_and_admission_acquire_no_host_backend(self):
        name = "ver35_llvm_tools_pure_import"
        specification = importlib.util.spec_from_file_location(name, core.__file__)
        module = importlib.util.module_from_spec(specification)
        self.addCleanup(sys.modules.pop, name, None)
        sys.modules[name] = module
        wire = self.wire()
        with patch("pathlib.Path.resolve", side_effect=AssertionError("no host resolve")), patch(
            "os.open", side_effect=AssertionError("no file")
        ), patch("builtins.open", side_effect=AssertionError("no file")), patch("subprocess.Popen", side_effect=AssertionError("no process")):
            specification.loader.exec_module(module)
            snapshot = module.admit_llvm_tools(wire, read_asset=lambda role, _limit: self.payloads[role])
            self.assertEqual(len(snapshot.assets), 3)
            self.assertEqual(snapshot.describe()["processing"], "not-performed")


class LLVMToolsSnapshotTests(unittest.TestCase):
    def setUp(self):
        fixture = LLVMToolsTests()
        fixture.setUp()
        self.payloads, self.record = fixture.payloads, fixture.record
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.work = Path(self.temp.name)
        self.root = self.work/"tools"
        for role, relative in adapter.FILES.items():
            path = self.root/relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(self.payloads[role])
        self.pins = self.work/"pins.json"
        self.pins.write_bytes(json.dumps(self.record).encode())

    def capture(self, *, root=None):
        return adapter.snapshot_llvm_tools(self.pins, artifact_root=str(self.root) if root is None else root)

    def test_opaque_snapshot_is_relocation_stable_and_never_executes(self):
        with patch("subprocess.Popen", side_effect=AssertionError("never execute")):
            captured = self.capture()
        moved = self.work/"moved"
        shutil.copytree(self.root, moved)
        self.assertEqual(captured.catalog, self.capture(root=str(moved)).catalog)
        self.assertNotIn(str(self.work), json.dumps(captured.describe()))
        (self.root/adapter.FILES["cov"]).write_bytes(b"replacement")
        self.assertEqual(captured.assets[0].payload, self.payloads["cov"])
        with self.assertRaises(core.LLVMToolsError):
            self.capture()

    def test_root_and_direct_reader_scope_cannot_widen(self):
        for root in (None, True, 7, "relative", "/tmp/../tools", str(self.root)+"/", "//tools", "/tmp/\x00secret", "/tmp/\x7f"):
            with self.subTest(root=root), self.assertRaises(core.LLVMToolsError):
                adapter._asset_reader(root)
        read = adapter._asset_reader(str(self.root))
        for role, limit in (("other", 1), ("../pins.json", 1), (None, 1), ("cov", True), ("cov", 0),
                            ("cov", core.LIMITS["cov"]+1)):
            with self.subTest(role=role, limit=limit), patch.object(adapter, "_read_identity", side_effect=AssertionError("no read")), self.assertRaises(core.LLVMToolsError):
                read(role, limit)

    def test_symlink_hardlink_special_and_changed_paths_refuse_without_private_text(self):
        import os
        path = self.root/adapter.FILES["cov"]
        path.unlink()
        path.symlink_to(self.pins)
        with self.assertRaises(core.LLVMToolsError):
            self.capture()
        path.unlink()
        os.link(self.pins, path)
        with self.assertRaises(core.LLVMToolsError):
            self.capture()
        path.unlink()
        os.mkfifo(path)
        with self.assertRaises(core.LLVMToolsError):
            self.capture()
        path.unlink()
        path.write_bytes(self.payloads["cov"])
        original = self.root/"bin"
        original.rename(self.root/"other")
        original.symlink_to(self.root/"other", target_is_directory=True)
        with self.assertRaises(core.LLVMToolsError):
            self.capture()
        original.unlink()
        (self.root/"other").rename(original)
        # Each new read pins the ancestor chain anew, and refuses a replaced
        # parent alias; retained snapshot bytes never follow a later replacement.
        captured = self.capture()
        original.rename(self.root/"saved")
        original.symlink_to(self.work, target_is_directory=True)
        self.assertEqual(captured.assets[0].payload, self.payloads["cov"])
        with self.assertRaises(core.LLVMToolsError):
            self.capture()
        self.pins.unlink()
        with self.assertRaises(core.LLVMToolsError) as error:
            self.capture()
        self.assertNotIn(str(self.work), str(error.exception))


if __name__ == "__main__":
    unittest.main()
