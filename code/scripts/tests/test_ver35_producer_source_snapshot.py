"""Fixed host source admission observes layout without authenticating a build."""

from __future__ import annotations

import contextlib
import dataclasses
import hashlib
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_pinned_inputs as pins
import test_ver35_producer_sources as data
import ver35_producer_source_snapshot as snapshot


class SourceSnapshotTests(unittest.TestCase):
    opening = pins.PinnedInputsTests.opening

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.base = Path(self.temp.name)
        self.root, self.sources, self.pin = self.make_root("bundle")

    def make_root(self, root_name):
        root = self.base/root_name
        root.mkdir(parents=True)
        manifest, sources = data.fixture()
        raw = data.encode(manifest)
        (root/"manifest.json").write_bytes(raw)
        for name, payload in sources.items():
            (root/name).write_bytes(payload)
        return root, sources, hashlib.sha256(raw).hexdigest()

    def capture(self, root=None, pin=None):
        with patch.object(snapshot, "ROOT", self.root if root is None else root):
            return snapshot.snapshot_producer_sources(expected_sha256=self.pin if pin is None else pin)

    def test_complete_fixed_layout_retains_immutable_bytes_and_all_unknowns(self):
        original = dict(self.sources)
        with self.opening():
            result = self.capture()
        description = result.describe()
        self.assertEqual(description["physical_layout"], "observed-fixed-roles-matched")
        self.assertEqual(description["snapshot_atomicity"], "not-established")
        self.assertEqual(description["external_pin"], "matched-data-only")
        self.assertEqual(description["compiler_read_completeness"], "not-established")
        self.assertEqual(description["build_receipt"], "not-authenticated")
        self.assertEqual(description["eligibility"], "not-evaluated")
        self.assertEqual(description["identity"]["sha256"], self.pin)
        self.assertNotIn(str(self.base), str(description))
        (self.root/"main.rs").write_bytes(b"later source replacement")
        (self.root/"manifest.json").write_bytes(b"later manifest replacement")
        self.assertEqual({row.name: row.payload for row in result.bundle.members}, original)
        with self.assertRaises(dataclasses.FrozenInstanceError):
            result.bundle = None

    def test_all_three_pins_precede_reads_and_pure_receiver_sees_retained_bytes(self):
        original_pin, original_read = snapshot.reader._pin_regular, snapshot.reader._read_descriptor
        entered, limits = [], []

        @contextlib.contextmanager
        def pin(root, name):
            with original_pin(root, name) as value:
                entered.append(name)
                yield value

        def read(descriptor, limit, **kwargs):
            self.assertEqual(set(entered[:3]), {"manifest.json", "main.rs", "statements.rs"})
            limits.append(limit)
            return original_read(descriptor, limit, **kwargs)

        with patch.object(snapshot.reader, "_pin_regular", side_effect=pin), patch.object(snapshot.reader, "_read_descriptor", side_effect=read), patch.object(
            snapshot.pure, "decode_source_bundle", wraps=snapshot.pure.decode_source_bundle
        ) as independent:
            self.capture()
        self.assertEqual(limits, [4096, 65536, 16384])
        self.assertEqual(entered[:3], ["manifest.json", "main.rs", "statements.rs"])
        self.assertEqual(entered[3:], entered[:3])
        independent.assert_called_once_with((self.root/"manifest.json").read_bytes(), self.sources, expected_sha256=self.pin)

    def test_invalid_pin_precedes_filesystem_and_public_overrides_refuse(self):
        for pin in ("private_marker", None, True, "F"*64):
            with patch.object(snapshot.reader, "_open_directory", side_effect=AssertionError("before filesystem")), self.assertRaises(snapshot.SourceSnapshotError):
                snapshot.snapshot_producer_sources(expected_sha256=pin)
        for key in ("directory", "source_path", "backend", "profile", "report_override"):
            with self.assertRaises(TypeError):
                snapshot.snapshot_producer_sources(expected_sha256=self.pin, **{key: "other"})
        with self.assertRaises(snapshot.SourceSnapshotError):
            self.capture(self.base/"unavailable")

    def test_real_link_special_missing_extra_and_overbudget_layouts_refuse_with_closed_fds(self):
        for mode in ("root-link", "ancestor-link", "leaf-link", "hardlink", "fifo", "directory", "missing", "extra", "main-budget", "manifest-budget"):
            root, _, pin = self.make_root(mode)
            if mode == "root-link":
                target = self.base/"root-target"
                root.rename(target)
                root.symlink_to(target, target_is_directory=True)
            elif mode == "ancestor-link":
                ancestor = self.base/"parent-link"
                ancestor.symlink_to(self.base, target_is_directory=True)
                root = ancestor/mode
            elif mode == "leaf-link":
                (root/"main.rs").unlink()
                (root/"main.rs").symlink_to(self.root/"main.rs")
            elif mode == "hardlink":
                os.link(root/"main.rs", self.base/"hard-outside-root")
            elif mode == "fifo":
                (root/"main.rs").unlink()
                os.mkfifo(root/"main.rs")
            elif mode == "directory":
                (root/"main.rs").unlink()
                (root/"main.rs").mkdir()
            elif mode == "missing":
                (root/"main.rs").unlink()
            elif mode == "extra":
                (root/"private_marker").write_bytes(b"extra")
            elif mode == "main-budget":
                (root/"main.rs").write_bytes(b"x"*65537)
            else:
                (root/"manifest.json").write_bytes(b"x"*4097)
            with self.subTest(mode=mode), self.opening(), self.assertRaises(snapshot.SourceSnapshotError) as error:
                self.capture(root, pin)
            self.assertNotIn("private_marker", str(error.exception))

    def test_bounded_enumeration_stops_before_a_fifth_entry_or_duplicate(self):
        class Entry:
            def __init__(self, name):
                self.name = name

        def entries(last):
            for name in ("manifest.json", "main.rs", "statements.rs", last):
                yield Entry(name)
            raise AssertionError("no fifth directory entry may be consumed")

        for last in ("private_marker", "main.rs"):
            @contextlib.contextmanager
            def scan(_directory, last=last):
                yield entries(last)
            with patch.object(snapshot.os, "scandir", side_effect=scan), self.assertRaisesRegex(snapshot.SourceSnapshotError, "directory entries"):
                snapshot._names(0)

    def test_physical_alias_guard_is_independent_of_an_incomplete_link_count_premise(self):
        original, first = snapshot.reader._pin_regular, None

        @contextlib.contextmanager
        def alias(root, name):
            nonlocal first
            with original(root, name) as (pin, stamp):
                if first is None:
                    first = stamp
                yield pin, first if name == "main.rs" else stamp

        with self.opening(), patch.object(snapshot.reader, "_pin_regular", side_effect=alias), self.assertRaisesRegex(snapshot.SourceSnapshotError, "physical member identities collide"):
            self.capture()

    def test_changed_root_stamp_and_byte_identical_leaf_swap_refuse(self):
        original, calls = snapshot._names, 0

        def mutate(root):
            nonlocal calls
            original(root)
            calls += 1
            if calls == 2:
                self.root.chmod(0o750)

        with self.opening(), patch.object(snapshot, "_names", side_effect=mutate), self.assertRaisesRegex(snapshot.SourceSnapshotError, "held root changed"):
            self.capture()
        root, _, pin = self.make_root("equal-swap")
        original_read, calls = snapshot.reader._read_descriptor, 0

        def replace(*args, **kwargs):
            nonlocal calls
            value = original_read(*args, **kwargs)
            calls += 1
            if calls == 1:
                new = self.base/"same-byte-replacement"
                new.write_bytes((root/"main.rs").read_bytes())
                os.replace(new, root/"main.rs")
            return value

        with self.opening(), patch.object(snapshot.reader, "_read_descriptor", side_effect=replace), self.assertRaises(snapshot.SourceSnapshotError):
            self.capture(root, pin)

    def test_reopened_root_binding_cannot_borrow_held_root_identity(self):
        alternative, _, _ = self.make_root("other-root")
        original, count = snapshot.reader._open_directory, 0

        @contextlib.contextmanager
        def redirect(path):
            nonlocal count
            target = path
            if Path(path) == self.root:
                count += 1
                if count == 2:
                    target = alternative
            with original(target) as descriptor:
                yield descriptor

        with self.opening(), patch.object(snapshot.reader, "_open_directory", side_effect=redirect), self.assertRaisesRegex(snapshot.SourceSnapshotError, "reopened root differs"):
            self.capture()

    def test_reopened_leaf_identity_is_independent_of_matching_bytes_and_stable_root(self):
        alternative, _, _ = self.make_root("other-leaf")
        original, count = snapshot.reader._pin_regular, 0
        with snapshot.reader._open_directory(alternative) as other:
            @contextlib.contextmanager
            def redirect(root, name):
                nonlocal count
                if name == "main.rs":
                    count += 1
                with original(other if name == "main.rs" and count == 2 else root, name) as value:
                    yield value

            with self.opening(), patch.object(snapshot.reader, "_pin_regular", side_effect=redirect), self.assertRaisesRegex(snapshot.SourceSnapshotError, "reopened member differs"):
                self.capture()

    def test_reader_core_and_post_admission_failures_close_everything_without_private_errors(self):
        for target, name, error in ((snapshot.reader, "_read_descriptor", OSError("private_marker")),
                                    (snapshot.pure, "decode_source_bundle", snapshot.pure.SourceBundleError("private_marker"))):
            with self.opening(), patch.object(target, name, side_effect=error), self.assertRaises(snapshot.SourceSnapshotError) as caught:
                self.capture()
            self.assertNotIn("private_marker", str(caught.exception))
        original = snapshot.pure.decode_source_bundle

        def after(*args, **kwargs):
            value = original(*args, **kwargs)
            (self.root/"main.rs").write_bytes(b"changed after pure admission")
            return value

        with self.opening(), patch.object(snapshot.pure, "decode_source_bundle", side_effect=after) as admitted, self.assertRaises(snapshot.SourceSnapshotError):
            self.capture()
        admitted.assert_called_once()

    def test_retained_manifest_member_bytes_and_pin_are_independently_readmitted(self):
        for mode in ("pin", "member", "manifest"):
            root, _, pin = self.make_root("data-"+mode)
            if mode == "pin":
                pin = "0"*64
            elif mode == "member":
                (root/"main.rs").write_bytes(b"wrong immutable source bytes")
            else:
                raw = (root/"manifest.json").read_bytes().rstrip()
                (root/"manifest.json").write_bytes(raw)
                pin = hashlib.sha256(raw).hexdigest()
            with self.opening(), patch.object(snapshot.pure, "decode_source_bundle", wraps=snapshot.pure.decode_source_bundle) as independent, self.assertRaises(snapshot.SourceSnapshotError):
                self.capture(root, pin)
            independent.assert_called_once()


if __name__ == "__main__":
    unittest.main()
