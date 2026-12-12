"""Opaque pinned bytes are not compiler/source authentication or semantics."""

from __future__ import annotations

import contextlib
import hashlib
import io
import json
import os
import runpy
import shutil
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_compiler_metadata as metadata


class MetadataTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.work = Path(self.temp.name)
        self.root = self.work / "metadata"
        self.root.mkdir()
        pins = {}
        for name in sorted(metadata.FILENAMES):
            payload = b"inert metadata: " + name.encode()
            (self.root / name).write_bytes(payload)
            pins[name] = {"sha256": hashlib.sha256(payload).hexdigest(), "length": len(payload)}
        self.record = {"schema": metadata.PIN_SCHEMA, "rust_version": "1.100.0",
                       "compiler_commit": metadata.COMPILER_COMMIT, "target": metadata.TARGET,
                       "artifact_root": str(self.root), "metadata": pins}
        self.pins = self.work / "pins.json"
        self.write()

    def write(self):
        self.pins.write_text(json.dumps(self.record))

    def capture(self):
        return metadata.snapshot_compiler_metadata(self.pins)

    def test_closed_distribution_set_and_frozen_path_free_snapshot(self):
        self.assertEqual(len(metadata.FILENAMES), 234)
        self.assertIn("librustc_driver-62d0ff9ea62999cc.rmeta", metadata.FILENAMES)
        self.assertIn("librustc_middle-5f5f01726ed1ac24.rmeta", metadata.FILENAMES)
        self.assertTrue(all(name.startswith("lib") and name.endswith(".rmeta") and "/" not in name for name in metadata.FILENAMES))
        with patch("subprocess.Popen", side_effect=AssertionError("must not execute metadata")):
            captured = self.capture()
        report = captured.describe()
        self.assertEqual(len(captured.assets), 234)
        self.assertEqual([asset.filename for asset in captured.assets], sorted(metadata.FILENAMES))
        self.assertEqual(report["eligibility"], "not-evaluated")
        self.assertEqual(report["capability_verdict"], "not-evaluated")
        self.assertEqual(report["compiler_binding"], "not-established")
        self.assertEqual(report["source_binding"], "not-established")
        self.assertEqual(report["identity"]["sha256"], hashlib.sha256(captured.catalog).hexdigest())
        self.assertNotIn(str(self.work), json.dumps(report))
        first = captured.assets[0]
        original = first.payload
        (self.root / first.filename).write_bytes(b"later drift")
        self.assertEqual(first.payload, original)
        with self.assertRaises(AttributeError):
            first.payload = b"not mutable"
        with self.assertRaises(metadata.MetadataError):
            self.capture()

    def test_root_relocation_preserves_catalog_and_new_pinned_bytes_change_it(self):
        original = self.capture().catalog
        second = self.work / "relocated"
        shutil.copytree(self.root, second)
        self.record["artifact_root"] = str(second)
        self.write()
        self.assertEqual(self.capture().catalog, original)
        name = min(metadata.FILENAMES)
        value = (second / name).read_bytes() + b" changed"
        (second / name).write_bytes(value)
        self.record["metadata"][name] = {"sha256": hashlib.sha256(value).hexdigest(), "length": len(value)}
        self.write()
        self.assertNotEqual(self.capture().catalog, original)

    def test_invalid_context_and_complete_set_refuse_before_asset_reads(self):
        original = json.loads(self.pins.read_bytes())
        changes = [{"schema": "unknown"}, {"rust_version": "other"}, {"compiler_commit": "a" * 40},
                   {"target": "other"}, {"artifact_root": "relative"}, {"artifact_root": str(self.pins)},
                   {"artifact_root": None}, {"artifact_root": str(self.root) + "/../metadata"},
                   {"artifact_root": str(self.root) + "/"}, {"artifact_root": "/missing\nprivate"},
                   {"metadata": {}}, {"metadata": []}, {"pass": True},
                   {"metadata": original["metadata"] | {"../foreign.rmeta": {"sha256": "a" * 64, "length": 1}}}]
        for change in changes:
            self.record = original | change
            self.write()
            payload = self.pins.read_bytes()
            with self.subTest(change=list(change)), patch.object(metadata, "_read_identity", side_effect=[({}, payload)]), self.assertRaises(metadata.MetadataError):
                self.capture()

    def test_pin_fields_and_declared_budgets_refuse_before_asset_reads(self):
        original = json.loads(self.pins.read_bytes())
        name = min(metadata.FILENAMES)
        for value in [None, {}, {"sha256": "a" * 64, "length": 1, "path": "arbitrary"},
                      {"sha256": None, "length": 1}, {"sha256": "A" * 64, "length": 1},
                      {"sha256": "a" * 64, "length": True}, {"sha256": "a" * 64, "length": 0},
                      {"sha256": "a" * 64, "length": -1}, {"sha256": "a" * 64, "length": 1.0},
                      {"sha256": "a" * 64, "length": metadata.MAX_FILE + 1}]:
            self.record = json.loads(json.dumps(original))
            self.record["metadata"][name] = value
            self.write()
            payload = self.pins.read_bytes()
            with self.subTest(pin=value), patch.object(metadata, "_read_identity", side_effect=[({}, payload)]), self.assertRaises(metadata.MetadataError):
                self.capture()
        self.record = original
        self.write()
        with patch.object(metadata, "MAX_TOTAL", 1), patch.object(metadata, "_read_identity", side_effect=[({}, self.pins.read_bytes())]), self.assertRaises(metadata.MetadataError):
            self.capture()

    def test_actual_digest_length_and_empty_drift_refuse(self):
        name = min(metadata.FILENAMES)
        path = self.root / name
        original = path.read_bytes()
        for payload in (original[:-1], original + b"x", b"x" * len(original), b""):
            path.write_bytes(payload)
            with self.subTest(payload=payload[:20]), self.assertRaises(metadata.MetadataError):
                self.capture()

    def test_strict_json_and_pin_byte_limits_refuse(self):
        for payload in (b"\xff", b"{", b"null", b'{"schema":1,"schema":2}', b'{"schema":NaN}',
                        b'{"schema":Infinity}', b'{"schema":1e999}', b'{"schema":1.0}',
                        b"[" * 1100 + b"]" * 1100):
            self.pins.write_bytes(payload)
            with self.subTest(payload=payload[:30]), self.assertRaises(metadata.MetadataError):
                self.capture()
        self.write()
        with patch.object(metadata, "MAX_PINS", 1), self.assertRaises(metadata.MetadataError):
            self.capture()
        with self.assertRaises(metadata.MetadataError):
            metadata.snapshot_compiler_metadata(None)

    def test_leaf_ancestor_hardlinks_and_special_files_refuse(self):
        name = min(metadata.FILENAMES)
        path = self.root / name
        alias = self.work / "alias"
        os.link(path, alias)
        with self.assertRaises(metadata.MetadataError):
            self.capture()
        alias.unlink()
        path.rename(alias)
        path.symlink_to(alias)
        with self.assertRaises(metadata.MetadataError):
            self.capture()
        path.unlink()
        os.mkfifo(path)
        with self.assertRaises(metadata.MetadataError):
            self.capture()
        path.unlink()
        alias.rename(path)
        moved = self.work / "moved"
        self.root.rename(moved)
        self.root.symlink_to(moved, target_is_directory=True)
        with self.assertRaises(metadata.MetadataError):
            self.capture()

    def test_changed_descriptor_stamp_refuses_without_a_snapshot(self):
        name = min(metadata.FILENAMES)
        path = self.root / name
        original = path.read_bytes()
        actual_read = os.read
        changed = False

        def read(descriptor, count):
            nonlocal changed
            payload = actual_read(descriptor, count)
            if payload == original and not changed:
                changed = True
                path.write_bytes(b"x" * len(original))
            return payload

        with patch("ver35_candidate.os.read", side_effect=read), self.assertRaises(metadata.MetadataError):
            self.capture()
        self.assertTrue(changed)

    def test_cli_exports_metadata_only_and_fixed_unqualified_refusal(self):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            self.assertEqual(metadata.main(["--pins", str(self.pins)]), 0)
        self.assertNotIn(str(self.work), output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["compiler_binding"], "not-established")
        self.pins.write_bytes(b"private invalid marker")
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            self.assertEqual(metadata.main(["--pins", str(self.pins)]), 1)
        self.assertNotIn("private invalid marker", output.getvalue())
        with patch.object(sys, "argv", [metadata.__file__, "--pins", str(self.pins)]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(metadata.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
