"""Explicit trusted build-support bytes stay separate from metadata and analysis."""

from __future__ import annotations

import contextlib
import hashlib
import io
import json
import shutil
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_compiler_metadata as metadata


class CompilerSupportTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.work = Path(self.temp.name)
        self.root = self.work / "support"
        self.root.mkdir()
        pins = {}
        for name in sorted(metadata.SUPPORT_FILENAMES):
            payload = b"inert trusted build support: " + name.encode()
            (self.root / name).write_bytes(payload)
            pins[name] = {"sha256": hashlib.sha256(payload).hexdigest(), "length": len(payload)}
        self.record = {"schema": metadata.SUPPORT_PIN_SCHEMA, "rust_version": "1.100.0",
                       "compiler_commit": metadata.COMPILER_COMMIT, "target": metadata.TARGET,
                       "artifact_root": str(self.root), "metadata": pins}
        self.pins = self.work / "support-pins.json"
        self.write()

    def write(self):
        self.pins.write_text(json.dumps(self.record))

    def capture(self):
        return metadata.snapshot_compiler_support(self.pins)

    def test_closed_support_set_is_disjoint_opaque_and_unqualified(self):
        self.assertEqual(len(metadata.SUPPORT_FILENAMES), 20)
        self.assertFalse(metadata.SUPPORT_FILENAMES & metadata.FILENAMES)
        self.assertNotIn("librustc_driver-62d0ff9ea62999cc.so", metadata.SUPPORT_FILENAMES)
        self.assertEqual(sum(name.endswith(".rlib") for name in metadata.SUPPORT_FILENAMES), 3)
        self.assertIn("libderive_where-858f5ce2cabce2d8.so", metadata.SUPPORT_FILENAMES)
        with patch("subprocess.Popen", side_effect=AssertionError("must not execute support")):
            captured = self.capture()
        report = captured.describe()
        self.assertEqual(report["schema"], metadata.SUPPORT_SCHEMA)
        self.assertEqual(report["trust"], "caller-pinned-prebuilt-compiler-support")
        self.assertEqual(report["compiler_binding"], "not-established")
        self.assertEqual(report["eligibility"], "not-evaluated")
        self.assertNotIn(str(self.work), json.dumps(report))
        first = captured.assets[0]
        original = first.payload
        (self.root / first.filename).write_bytes(b"later drift")
        self.assertEqual(first.payload, original)
        with self.assertRaises(metadata.MetadataError):
            self.capture()

    def test_cross_profile_schema_sets_and_unknown_fields_fail_before_reads(self):
        with self.assertRaises(metadata.MetadataError):
            metadata._profile("support")
        original = json.loads(self.pins.read_bytes())
        for change in ({"schema": metadata.PIN_SCHEMA}, {"target": "other"}, {"compiler_commit": "b" * 40},
                       {"metadata": {}}, {"metadata": original["metadata"] | {"arbitrary.so": {"sha256": "a" * 64, "length": 1}}},
                       {"pass": True}):
            self.record = original | change
            self.write()
            with self.subTest(change=list(change)), patch.object(metadata, "_read_identity", side_effect=[({}, self.pins.read_bytes())]), self.assertRaises(metadata.MetadataError):
                self.capture()
        self.record = original
        self.write()
        with self.assertRaises(metadata.MetadataError):
            metadata.snapshot_compiler_metadata(self.pins)

    def test_support_limits_and_actual_identity_refuse(self):
        for setting in ("MAX_SUPPORT_PINS", "MAX_SUPPORT_FILE", "MAX_SUPPORT_TOTAL"):
            with patch.object(metadata, setting, 1), self.assertRaises(metadata.MetadataError):
                self.capture()
        name = min(metadata.SUPPORT_FILENAMES)
        payload = (self.root / name).read_bytes()
        (self.root / name).write_bytes(b"x" * len(payload))
        with self.assertRaises(metadata.MetadataError):
            self.capture()
        for value in (True, 1.0, 0):
            self.record["metadata"][name]["length"] = value
            self.write()
            with self.assertRaises(metadata.MetadataError):
                self.capture()

    def test_relocation_catalog_and_explicit_support_cli(self):
        original = self.capture().catalog
        moved = self.work / "moved"
        shutil.copytree(self.root, moved)
        self.record["artifact_root"] = str(moved)
        self.write()
        self.assertEqual(self.capture().catalog, original)
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            self.assertEqual(metadata.main(["--support", "--pins", str(self.pins)]), 0)
        self.assertEqual(json.loads(output.getvalue())["schema"], metadata.SUPPORT_SCHEMA)
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            self.assertEqual(metadata.main(["--pins", str(self.pins)]), 1)
        self.assertEqual(json.loads(output.getvalue())["schema"], metadata.SCHEMA)
        self.pins.write_bytes(b"private invalid support marker")
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            self.assertEqual(metadata.main(["--support", "--pins", str(self.pins)]), 1)
        self.assertNotIn("private invalid support marker", output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["schema"], metadata.SUPPORT_SCHEMA)


if __name__ == "__main__":
    unittest.main()
