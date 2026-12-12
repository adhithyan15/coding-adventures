"""Harmless pinned ar-shaped bytes; no native or Rust metadata is executed."""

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
import ver35_validator_support as support


class SupportTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.work = Path(self.temp.name)
        self.root = self.work / "assets"
        self.root.mkdir()
        self.harness = self.work / "harness.rs"
        self.harness.write_bytes(b"// inert trusted harness fixture\n")
        selected = patch.object(support, "HARNESS", self.harness)
        selected.start()
        self.addCleanup(selected.stop)
        libraries = {}
        for role in sorted(support.ROLES):
            filename = "lib"+role+"-"+"a"*16+".rlib"
            data = b"!<arch>\n"+("inert "+role).encode().ljust(256, b" ")
            (self.root / filename).write_bytes(data)
            libraries[role] = {"path": filename, "sha256": hashlib.sha256(data).hexdigest()}
        self.record = {"schema": support.PIN_SCHEMA, "target": support.TARGET, "rust_version": "1.100.0",
                       "artifact_root": str(self.root), "harness_sha256": hashlib.sha256(self.harness.read_bytes()).hexdigest(),
                       "libraries": libraries}
        self.pins = self.work / "pins.json"
        self.write()

    def write(self):
        self.pins.write_text(json.dumps(self.record))

    def capture(self):
        return support.snapshot_validator_support(self.pins)

    def test_frozen_payloads_and_path_free_canonical_identity(self):
        with patch("subprocess.Popen", side_effect=AssertionError("no subprocess")):
            captured = self.capture()
        report = captured.describe()
        self.assertEqual(len(captured.libraries), 28)
        self.assertEqual({asset.role for asset in captured.libraries}, support.ROLES)
        self.assertEqual(report["eligibility"], "not-evaluated")
        self.assertEqual(report["source_binding"], "not-established")
        self.assertNotIn(str(self.work), json.dumps(report))
        self.assertEqual(report["identity"]["sha256"], hashlib.sha256(captured.catalog).hexdigest())
        first = captured.libraries[0]
        original = first.payload
        (self.root / first.filename).write_bytes(b"inert later change")
        self.assertEqual(captured.libraries[0].payload, original)
        with self.assertRaises(support.SupportError):
            self.capture()
        with self.assertRaises(AttributeError):
            first.payload = b"not mutable"

    def test_relocation_preserves_identity_and_changed_assets_invalidate_it(self):
        original = self.capture().describe()["identity"]
        second = self.work / "relocated"
        shutil.copytree(self.root, second)
        self.record["artifact_root"] = str(second)
        self.write()
        self.assertEqual(self.capture().describe()["identity"], original)
        role = min(support.ROLES)
        pin = self.record["libraries"][role]
        path = second / pin["path"]
        changed = path.read_bytes()+b"inert new bytes"
        path.write_bytes(changed)
        pin["sha256"] = hashlib.sha256(changed).hexdigest()
        self.write()
        self.assertNotEqual(self.capture().describe()["identity"], original)

    def test_schema_roles_and_expected_hashes_are_closed(self):
        original = json.loads(self.pins.read_text())
        for key, value in [("schema", "unknown"), ("target", "other"), ("rust_version", "other"),
                           ("artifact_root", "relative"), ("artifact_root", str(self.pins)),
                           ("artifact_root", None), ("harness_sha256", "A"*64), ("harness_sha256", "a"*64),
                           ("libraries", []), ("libraries", {})]:
            self.record = original | {key: value}
            self.write()
            with self.subTest(key=key, value=value), self.assertRaises(support.SupportError):
                self.capture()
        self.record = original | {"pass": True}
        self.write()
        with self.assertRaises(support.SupportError):
            self.capture()
        self.record = original
        self.record["libraries"] = dict(original["libraries"]) | {"foreign": {"path": "inert", "sha256": "a"*64}}
        self.write()
        with self.assertRaises(support.SupportError):
            self.capture()

    def test_paths_pin_fields_format_and_digest_drift_refuse(self):
        role = min(support.ROLES)
        original = json.loads(self.pins.read_text())
        for pin in [None, {}, {"path": "inert", "sha256": "a"*64, "extra": True},
                    {"path": "relative", "sha256": "a"*64}, {"path": "../lib"+role+"-"+"a"*16+".rlib", "sha256": "a"*64},
                    {"path": "a//lib"+role+"-"+"a"*16+".rlib", "sha256": "a"*64},
                    {"path": "a\\"+original["libraries"][role]["path"], "sha256": "a"*64},
                    {"path": "a\n"+original["libraries"][role]["path"], "sha256": "a"*64},
                    {"path": "é/"+original["libraries"][role]["path"], "sha256": "a"*64},
                    {"path": "a/"*17+original["libraries"][role]["path"], "sha256": "a"*64},
                    {"path": "a"*1025, "sha256": "a"*64},
                    original["libraries"][role] | {"sha256": None},
                    original["libraries"][role] | {"sha256": "a"*64}]:
            self.record = json.loads(json.dumps(original))
            self.record["libraries"][role] = pin
            self.write()
            with self.subTest(pin=pin), self.assertRaises(support.SupportError):
                self.capture()
        self.record = original
        path = self.root / original["libraries"][role]["path"]
        path.write_bytes(b"not ar".ljust(264,b" "))
        self.record["libraries"][role]["sha256"] = hashlib.sha256(path.read_bytes()).hexdigest()
        self.write()
        with self.assertRaises(support.SupportError):
            self.capture()
        path.write_bytes(b"!<arch>\n")
        self.record["libraries"][role]["sha256"] = hashlib.sha256(path.read_bytes()).hexdigest()
        self.write()
        with self.assertRaises(support.SupportError):
            self.capture()

    def test_strict_json_and_resource_bounds_never_become_a_snapshot(self):
        for data in [b"\xff", b"{", b"null", b'{"schema":1,"schema":2}', b'{"schema":NaN}',
                     b"["*1100+b"]"*1100]:
            self.pins.write_bytes(data)
            with self.subTest(data=data[:30]), self.assertRaises(support.SupportError):
                self.capture()
        self.write()
        for name in ("MAX_PINS", "MAX_LIBRARY", "MAX_TOTAL", "MAX_HARNESS"):
            with self.subTest(limit=name), patch.object(support, name, 1), self.assertRaises(support.SupportError):
                self.capture()
        with self.assertRaises(support.SupportError):
            support.snapshot_validator_support(None)

    def test_source_links_and_special_files_refuse(self):
        role = min(support.ROLES)
        path = self.root / self.record["libraries"][role]["path"]
        alias = self.root / "alias"
        os.link(path, alias)
        with self.assertRaises(support.SupportError):
            self.capture()
        alias.unlink()
        path.rename(alias)
        path.symlink_to(alias)
        with self.assertRaises(support.SupportError):
            self.capture()
        path.unlink()
        os.mkfifo(path)
        with self.assertRaises(support.SupportError):
            self.capture()
        path.unlink()
        alias.rename(path)
        self.harness.write_bytes(b"inert harness drift")
        with self.assertRaises(support.SupportError):
            self.capture()

    def test_cli_exports_only_unqualified_metadata_or_fixed_refusal(self):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            self.assertEqual(support.main(["--pins", str(self.pins)]), 0)
        self.assertEqual(json.loads(output.getvalue())["source_binding"], "not-established")
        self.assertNotIn(str(self.work), output.getvalue())
        self.pins.write_bytes(b"private invalid marker")
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            self.assertEqual(support.main(["--pins", str(self.pins)]), 1)
        self.assertNotIn("private invalid marker", output.getvalue())
        with patch.object(sys, "argv", [support.__file__, "--pins", str(self.pins)]), contextlib.redirect_stdout(
            io.StringIO()
        ), self.assertRaises(SystemExit) as error:
            runpy.run_path(support.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
