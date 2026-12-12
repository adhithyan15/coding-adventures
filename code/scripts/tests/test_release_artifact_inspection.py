"""Harmless local archive controls for VER35c; no member is extracted."""

from __future__ import annotations

import gzip
import hashlib
import io
import os
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import release_gate as gate


def archive(entries, *, format=tarfile.PAX_FORMAT):
    stream = io.BytesIO()
    with tarfile.open(fileobj=stream, mode="w", format=format) as tar:
        for name, payload, kind, attributes in entries:
            info = tarfile.TarInfo(name)
            info.type = kind
            info.size = len(payload)
            for key, value in attributes.items():
                setattr(info, key, value)
            tar.addfile(info, io.BytesIO(payload))
    return gzip.compress(stream.getvalue(), mtime=0)


def regular(name, payload=b"fixture", **attributes):
    return name, payload, tarfile.REGTYPE, attributes


def pax_record(key, value):
    tail = f" {key}={value}\n".encode()
    length = len(tail) + 1
    while length != len(tail) + len(str(length)):
        length = len(tail) + len(str(length))
    return str(length).encode("ascii") + tail


class InspectionTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.path = self.root / "demo-0.1.0.crate"

    def inspect(self, data, **kwargs):
        self.path.write_bytes(data)
        return gate.inspect_artifact(self.path, **kwargs)

    def refuse(self, data, **kwargs):
        with self.assertRaises(gate.GateError) as error:
            self.inspect(data, **kwargs)
        self.assertEqual(error.exception.code, "ARTIFACT")

    def test_crate_preserves_bytes_and_hashes_the_same_open_file(self):
        data = archive(
            [
                regular("demo-0.1.0/src/lib.rs", b"pub fn f() {}\n"),
                regular("demo-0.1.0/LICENSE", b"license"),
            ]
        )
        self.path.write_bytes(data)
        with patch.object(
            Path, "read_bytes", side_effect=AssertionError("must not reopen")
        ):
            result = gate.inspect_artifact(self.path)
        self.assertEqual(
            result.members, {"src/lib.rs": b"pub fn f() {}\n", "LICENSE": b"license"}
        )
        self.assertEqual(result.sha256, hashlib.sha256(data).hexdigest())
        self.assertEqual(result.length, len(data))
        self.assertEqual(gate.artifact_members(self.path), result.members)

    def test_opt_in_compressed_bytes_are_from_the_same_open_snapshot(self):
        data=archive([regular("demo-0.1.0/LICENSE",b"license")])
        self.path.write_bytes(data)
        with patch.object(Path,"read_bytes",side_effect=AssertionError("no reopen")):
            result=gate.inspect_artifact(self.path,capture_compressed=True)
        self.assertEqual(result.compressed,data)
        self.assertEqual(result.sha256,hashlib.sha256(result.compressed).hexdigest())
        self.assertIsNone(gate.inspect_artifact(self.path).compressed)
        self.path.write_bytes(b"later path drift")
        self.assertEqual(result.compressed,data)
        with self.assertRaises(AttributeError): result.compressed=b"mutable"
        with patch.object(gate,"MAX_ARTIFACT_BYTES",len(data)-1):
            self.refuse(data,capture_compressed=True)

    def test_unknown_capture_selector_refuses_before_open(self):
        for selector in (None,1,"true",[],{}):
            with self.subTest(selector=selector),patch.object(gate,"_artifact_file",side_effect=AssertionError("no open")),self.assertRaises(gate.GateError):
                gate.inspect_artifact(self.path,capture_compressed=selector)

    def test_npm_directories_utf8_and_standard_metadata(self):
        self.path = self.root / "demo-0.1.0.tgz"
        data = archive(
            [
                ("package/", b"", tarfile.DIRTYPE, {"mode": 0o755}),
                regular(
                    "package/café.js",
                    b"export const n=1;",
                    pax_headers={
                        "path": "package/café.js",
                        "mtime": "123.5",
                        "uid": "0",
                    },
                ),
            ]
        )
        self.assertEqual(self.inspect(data).members, {"café.js": b"export const n=1;"})

    def test_gnu_long_name_is_bounded_and_preserved(self):
        name = "demo-0.1.0/" + "a" * 120
        data = archive([regular(name)], format=tarfile.GNU_FORMAT)
        self.assertEqual(self.inspect(data).members, {"a" * 120: b"fixture"})

    def test_ustar_prefix_is_preserved_without_path_normalization(self):
        relative = "folder/" * 15 + "file.txt"
        data = archive([regular("demo-0.1.0/" + relative)], format=tarfile.USTAR_FORMAT)
        self.assertEqual(self.inspect(data).members, {relative: b"fixture"})

    def test_gnu_extra_time_is_not_a_posix_prefix_and_unknown_magic_is_refused(self):
        def checksum(header):
            header[148:156] = b" " * 8
            header[148:156] = f"{sum(header):06o}\0 ".encode("ascii")
            return bytes(header)

        raw = bytearray(
            gzip.decompress(
                archive([regular("demo-0.1.0/a", b"x")], format=tarfile.GNU_FORMAT)
            )
        )
        header = raw[:512]
        header[345:357] = b"00000000001\0"
        raw[:512] = checksum(header)
        self.assertEqual(self.inspect(gzip.compress(raw)).members, {"a": b"x"})
        header[257:265] = b"unknown!"
        raw[:512] = checksum(header)
        self.refuse(gzip.compress(raw))

    def test_root_and_path_aliases_are_refused(self):
        for name in [
            "elsewhere/a",
            "demo-0.1.0",
            "/demo-0.1.0/a",
            "demo-0.1.0/../a",
            "demo-0.1.0/./a",
            "demo-0.1.0//a",
            "demo-0.1.0/a/",
            "demo-0.1.0/a\\b",
            "demo-0.1.0/C:a",
            "demo-0.1.0/a\nspoof",
            "demo-0.1.0/" + "a" * 256,
        ]:
            with self.subTest(name=name):
                self.refuse(archive([regular(name)]))
        self.refuse(archive([regular("demo-0.1.0/a"), regular("other/b")]))
        self.refuse(archive([("demo-0.1.0//", b"", tarfile.DIRTYPE, {})]))
        self.refuse(archive([("demo-0.1.0/", b"", tarfile.AREGTYPE, {})]))
        self.refuse(archive([regular("demo-0.1.0/a")]), expected_root="../outside")

    def test_duplicate_file_directory_and_ancestor_conflicts_are_refused(self):
        directory = ("demo-0.1.0/a/", b"", tarfile.DIRTYPE, {})
        for entries in [
            [regular("demo-0.1.0/a"), regular("demo-0.1.0/a")],
            [directory, directory],
            [directory, regular("demo-0.1.0/a")],
            [regular("demo-0.1.0/a"), regular("demo-0.1.0/a/b")],
            [regular("demo-0.1.0/a/b"), regular("demo-0.1.0/a")],
        ]:
            with self.subTest(entries=entries):
                self.refuse(archive(entries))

    def test_an_inferred_parent_can_be_explicitly_declared_once(self):
        data = archive(
            [
                regular("demo-0.1.0/a/b", bytes(1024)),
                ("demo-0.1.0/a/", b"", tarfile.DIRTYPE, {}),
                ("demo-0.1.0/", b"", tarfile.DIRTYPE, {}),
            ]
        )
        self.assertEqual(self.inspect(data).members, {"a/b": bytes(1024)})

    def test_links_special_sparse_and_privilege_modes_are_refused(self):
        for kind in [
            tarfile.SYMTYPE,
            tarfile.LNKTYPE,
            tarfile.FIFOTYPE,
            tarfile.CHRTYPE,
            tarfile.BLKTYPE,
            tarfile.GNUTYPE_SPARSE,
            b"Z",
        ]:
            with self.subTest(kind=kind):
                self.refuse(
                    archive([("demo-0.1.0/a", b"", kind, {"linkname": "unused"})])
                )
        self.refuse(archive([regular("demo-0.1.0/a", mode=0o4755)]))
        self.refuse(archive([("demo-0.1.0/dir/", b"x", tarfile.DIRTYPE, {})]))

    def test_every_resource_budget_has_a_small_refusal_control(self):
        data = archive([regular("demo-0.1.0/a", b"aa"), regular("demo-0.1.0/b", b"bb")])
        for constant, limit in [
            ("MAX_ARTIFACT_BYTES", len(data) - 1),
            ("MAX_ARTIFACT_EXPANDED_BYTES", 1024),
            ("MAX_ARTIFACT_MEMBERS", 1),
            ("MAX_ARTIFACT_MEMBER_BYTES", 1),
            ("MAX_ARTIFACT_PAYLOAD_BYTES", 3),
            ("MAX_ARTIFACT_PATH_DEPTH", 1),
            ("MAX_ARTIFACT_PATH_NODES", 1),
            ("MAX_ARTIFACT_PATH_METADATA_BYTES", 1),
            ("MAX_ARTIFACT_READS", 1),
        ]:
            with self.subTest(constant=constant), patch.object(gate, constant, limit):
                self.refuse(data)
        self.refuse(archive([regular("demo-0.1.0/" + "a/" * 32 + "b")]))
        long = archive([regular("demo-0.1.0/" + "b" * 120)], format=tarfile.PAX_FORMAT)
        with patch.object(gate, "MAX_ARTIFACT_PAX_BYTES", 10):
            self.refuse(long)
        with patch.object(gate, "MAX_ARTIFACT_MEMBERS", 1):
            self.refuse(long)  # The metadata extension itself also counts.

    def test_pax_unknown_duplicate_or_conflicting_attributes_are_refused(self):
        for attributes in [
            {"SCHILY.xattr.fixture": "value"},
            {"GNU.sparse.map": "0,1"},
            {"path": "../outside"},
            {"size": "-1"},
            {"mtime": "NaN"},
        ]:
            with self.subTest(attributes=attributes):
                self.refuse(archive([regular("demo-0.1.0/a", pax_headers=attributes)]))
        # Deliberately tiny metadata records, never an allocation-sized fixture.
        body = b"10 uid=0\n"  # Incorrect length must not be silently ignored.
        self.refuse(
            archive([("PaxHeader", body, tarfile.XHDTYPE, {}), regular("demo-0.1.0/a")])
        )
        body = b"8 uid=0\n8 uid=1\n"
        self.refuse(
            archive([("PaxHeader", body, tarfile.XHDTYPE, {}), regular("demo-0.1.0/a")])
        )
        self.refuse(archive([("PaxHeader", b"", tarfile.XHDTYPE, {})]))
        self.refuse(
            archive(
                [
                    ("PaxHeader", b"", tarfile.XHDTYPE, {}),
                    ("PaxHeader", b"", tarfile.XHDTYPE, {}),
                    regular("demo-0.1.0/a"),
                ]
            )
        )

    def test_invalid_pax_record_syntax_is_refused(self):
        for body in [b"n uid=0\n", b"8 uid:0\n"]:
            self.refuse(
                archive(
                    [("PaxHeader", body, tarfile.XHDTYPE, {}), regular("demo-0.1.0/a")]
                )
            )

    def test_global_pax_and_extension_framing(self):
        entry = ("PaxHeader", pax_record("mtime", "123.5"), tarfile.XGLTYPE, {})
        self.assertEqual(
            self.inspect(archive([entry, regular("demo-0.1.0/a")])).members,
            {"a": b"fixture"},
        )
        self.refuse(archive([regular("demo-0.1.0/a"), entry]))
        for attributes in [{"path": "demo-0.1.0/a"}, {"size": "1"}]:
            body = b"".join(pax_record(key, value) for key, value in attributes.items())
            self.refuse(
                archive(
                    [("PaxHeader", body, tarfile.XGLTYPE, {}), regular("demo-0.1.0/a")]
                )
            )
        for body in [b"unterminated", b"a\0hidden\0"]:
            self.refuse(
                archive(
                    [
                        ("LongName", body, tarfile.GNUTYPE_LONGNAME, {}),
                        regular("demo-0.1.0/a"),
                    ]
                )
            )
        self.refuse(
            archive([("LongName", b"demo-0.1.0/a\0", tarfile.GNUTYPE_LONGNAME, {})])
        )
        self.refuse(
            archive(
                [
                    ("PaxHeader", b"", tarfile.XHDTYPE, {}),
                    ("LongName", b"demo-0.1.0/a\0", tarfile.GNUTYPE_LONGNAME, {}),
                    regular("demo-0.1.0/a"),
                ]
            )
        )

    def test_metadata_values_and_expanded_names_have_independent_limits(self):
        for key, value in [
            ("uid", "4294967296"),
            ("gid", "-1"),
            ("uname", "x\n"),
            ("gname", "x" * 256),
            ("size", "9999999999"),
            ("path", "demo-0.1.0/" + "a/" * 600 + "a"),
        ]:
            with self.subTest(key=key):
                self.refuse(
                    archive([regular("demo-0.1.0/a", pax_headers={key: value})])
                )
        self.refuse(archive([regular("demo-0.1.0/\udcff")]))

    def test_malformed_truncated_and_buffered_trailing_data_are_refused(self):
        data = archive([regular("demo-0.1.0/a", b"x")])
        raw = gzip.decompress(data)
        variants = [
            b"not gzip",
            b"\x1f\x8b\x08\x00" + bytes(6) + b"\xff" * 16,
            data[:-5],
            gzip.compress(raw[:1024]),
            gzip.compress(raw[:1536]),
            gzip.compress(raw[:1024] + b"!" * 512),
            gzip.compress(raw[:2048] + b"hidden" + raw[2054:]),
            data + gzip.compress(b"another archive"),
        ]
        for variant in variants:
            with self.subTest(size=len(variant)):
                self.refuse(variant)
        self.refuse(archive([]))

    def test_budget_caps_the_downstream_read_request_before_allocation(self):
        class Reader:
            def read(self, size):
                self.requested = size
                return b"x" * size

        reader = Reader()
        budget = gate._ArtifactBudget(reader, 3)
        with self.assertRaises(gate.GateError):
            budget.read(1_000_000)
        self.assertEqual(reader.requested, 4)
        with self.assertRaises(gate.GateError):
            gate._ArtifactBudget(io.BytesIO(b"1234"), 3).read()

    def test_payload_padding_must_be_zero(self):
        raw = bytearray(gzip.decompress(archive([regular("demo-0.1.0/a", b"x")])))
        raw[513] = 1
        self.refuse(gzip.compress(raw))

    def test_safe_open_refuses_links_special_files_and_unsupported_hosts(self):
        data = archive([regular("demo-0.1.0/a")])
        self.path.write_bytes(data)
        alias = self.root / "alias.crate"
        alias.symlink_to(self.path)
        parent = self.root / "parent"
        parent.symlink_to(self.root, target_is_directory=True)
        fifo = self.root / "fifo.crate"
        os.mkfifo(fifo)
        for path in [alias, parent / self.path.name, fifo, self.root / "missing.crate"]:
            with self.subTest(path=path), self.assertRaises(gate.GateError):
                gate.inspect_artifact(path, expected_root="demo-0.1.0")
        hard = self.root / "hard.crate"
        os.link(self.path, hard)
        with self.assertRaises(gate.GateError):
            gate.inspect_artifact(hard, expected_root="demo-0.1.0")
        hard.unlink()
        with (
            patch.object(gate.os, "supports_dir_fd", set()),
            self.assertRaises(gate.GateError),
        ):
            gate.inspect_artifact(self.path)

    def test_parent_traversal_is_not_normalized_into_a_safe_input(self):
        self.path.write_bytes(archive([regular("demo-0.1.0/a")]))
        path = self.root / ".." / self.root.name / self.path.name
        with self.assertRaises(gate.GateError):
            gate.inspect_artifact(path)

    def test_failed_file_wrapper_closes_its_descriptor_and_sanitizes_errors(self):
        self.path.write_bytes(archive([regular("demo-0.1.0/a")]))
        opened = []

        def fail(descriptor, *args, **kwargs):
            opened.append(descriptor)
            raise OSError("private input detail")

        with (
            patch.object(gate.os, "fdopen", side_effect=fail),
            self.assertRaises(gate.GateError) as error,
        ):
            gate.inspect_artifact(self.path)
        self.assertNotIn("private input detail", str(error.exception))
        self.assertEqual(len(opened), 1)
        with self.assertRaises(OSError):
            os.fstat(opened[0])

    def test_changed_descriptor_and_unsupported_format_are_refused(self):
        data = archive([regular("demo-0.1.0/a")])
        self.path.write_bytes(data)
        original = os.fstat
        calls = 0

        def changed(fd):
            nonlocal calls
            calls += 1
            if calls == 2:
                self.path.write_bytes(data + b"changed")
            return original(fd)

        with (
            patch.object(gate.os, "fstat", side_effect=changed),
            self.assertRaises(gate.GateError),
        ):
            gate.inspect_artifact(self.path)
        other = self.root / "data.zip"
        other.write_bytes(data)
        with self.assertRaises(gate.GateError):
            gate.inspect_artifact(other)


if __name__ == "__main__":
    unittest.main()
