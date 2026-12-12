"""Harmless mutation controls for a non-executing Cargo export checker."""

from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_export as export

REVISION = "a" * 40


def fixture(version="0.2.0"):
    # These arbitrary report/source payloads deliberately prove no safety or
    # evidence claim. This fixture is complete only as an export byte mapping.
    common = (
        '[package]\nname="wasm-leb128"\n'
        f'version="{version}"\nedition="2021"\nlicense="MIT"\n'
        'repository="https://github.com/adhithyan15/coding-adventures"\n'
        'description="harmless correspondence fixture"\n'
        f'include={json.dumps(list(export.SELECTED))}\n'
    )
    original = common + '''
[dependencies]
[dev-dependencies]
coding_adventures_test_bootstrap={path="../test-bootstrap"}
coding_adventures_sha256={path="../sha256"}
capability-runtime-conformance={path="../capability-runtime-conformance"}
[[test]]
name="warrant_evidence"
path="tests/warrant_evidence.rs"
harness=false
[[test]]
name="runtime_capability"
path="tests/runtime_capability.rs"
harness=false
'''
    installed = common + '''
readme="README.md"
build=false
autolib=false
autobins=false
autoexamples=false
autotests=false
autobenches=false
[lib]
name="wasm_leb128"
path="src/lib.rs"
[dependencies]
[dev-dependencies]
'''
    source = {name: b"inert fixture\n" for name in export.SELECTED}
    source["Cargo.toml"] = original.encode()
    members = dict(source)
    members["Cargo.toml.orig"] = source["Cargo.toml"]
    members["Cargo.toml"] = installed.encode()
    members["Cargo.lock"] = (
        'version=4\n[[package]]\nname="wasm-leb128"\n'
        f'version="{version}"\n'
    ).encode()
    members[".cargo_vcs_info.json"] = json.dumps({
        "git": {"sha1": REVISION}, "path_in_vcs": export.PACKAGE_PATH,
    }).encode()
    return source, members


def core_alloc_fixture():
    source, members = fixture()
    old = ('include=' + json.dumps(list(export.SELECTED))).encode()
    new = ('rust-version="1.85"\ninclude=' + json.dumps(list(export.CORE_ALLOC_SELECTED))).encode()
    source["Cargo.toml"] = source["Cargo.toml"].replace(old, new)
    members["Cargo.toml.orig"] = source["Cargo.toml"]
    members["Cargo.toml"] = members["Cargo.toml"].replace(old, new)
    # Correspondence fixtures make no claim that this source was generated or
    # compiled. Canonical generation/linking is checked independently.
    source["src/capabilities.rs"] = members["src/capabilities.rs"] = b"pub struct PureCapabilities;\n"
    return source, members


class ExportTests(unittest.TestCase):
    def setUp(self):
        self.source, self.members = fixture()

    def check(self, **kwargs):
        return export.check_codec_export(
            self.members, self.source, revision=kwargs.get("revision", REVISION),
            version=kwargs.get("version", "0.2.0"),
        )

    def test_complete_data_needs_no_host_commands_or_input_changes(self):
        before = (dict(self.source), dict(self.members))
        with patch("subprocess.Popen", side_effect=AssertionError("no process")), patch(
            "builtins.open", side_effect=AssertionError("no file")
        ):
            self.assertIsNone(self.check())
        self.assertEqual(before, (self.source, self.members))

    def test_valid_semver_variants(self):
        for version in ["0.0.0", "1.2.3-rc.1+build.01", "1.2.3-a-1"]:
            with self.subTest(version=version):
                self.source, self.members = fixture(version)
                self.assertIsNone(self.check(version=version))

    def test_core_alloc_entry_has_a_distinct_exact_source_and_metadata_closure(self):
        source, members = core_alloc_fixture()
        self.assertEqual(len(source), 14)
        self.assertEqual(len(members), 17)
        self.assertIsNone(export.check_core_alloc_export(members, source, revision=REVISION, version="0.2.0"))
        with self.assertRaises(export.ExportError):
            export.check_codec_export(members, source, revision=REVISION, version="0.2.0")
        legacy_source, legacy_members = fixture()
        with self.assertRaises(export.ExportError):
            export.check_core_alloc_export(legacy_members, legacy_source, revision=REVISION, version="0.2.0")
        for mode in ("missing", "drift", "link", "minimum", "minimum-type", "include"):
            selected, archive = core_alloc_fixture()
            if mode == "missing":
                del archive["src/capabilities.rs"]
            elif mode == "drift":
                archive["src/capabilities.rs"] += b"changed"
            elif mode == "link":
                archive["src/capabilities.rs"] = {"link": "outside"}
            else:
                old = b'rust-version="1.85"' if mode != "include" else b'"src/capabilities.rs", '
                new = b'rust-version="1.82"' if mode == "minimum" else b'rust-version=true' if mode == "minimum-type" else b''
                selected["Cargo.toml"] = selected["Cargo.toml"].replace(old, new)
                archive["Cargo.toml.orig"] = selected["Cargo.toml"]
                archive["Cargo.toml"] = archive["Cargo.toml"].replace(old, new)
            with self.subTest(mode=mode), self.assertRaises(export.ExportError):
                export.check_core_alloc_export(archive, selected, revision=REVISION, version="0.2.0")

    def test_invalid_expected_identities(self):
        for version in [None, 1, "01.2.3", "1.2.3-01", "1.2.3\n", "x" * 129]:
            with self.subTest(version=version), self.assertRaises(export.ExportError):
                self.check(version=version)
        for revision in [None, 40, "A" * 40, "b" * 39, "a" * 40 + "\n"]:
            with self.subTest(revision=revision), self.assertRaises(export.ExportError):
                self.check(revision=revision)

    def test_every_missing_or_changed_payload_is_refused(self):
        for name in export.SELECTED + export.GENERATED:
            for mode in ["missing", "changed"]:
                with self.subTest(name=name, mode=mode):
                    self.source, self.members = fixture()
                    if mode == "missing":
                        del self.members[name]
                    else:
                        self.members[name] += b"changed"
                    with self.assertRaises(export.ExportError):
                        self.check()

    def test_source_input_must_be_complete_immutable_bytes(self):
        for name in export.SELECTED:
            with self.subTest(name=name):
                self.source, self.members = fixture()
                self.source[name] += b"drift"
                with self.assertRaises(export.ExportError):
                    self.check()
        for value in [[], {}, {1: b"x"}, dict.fromkeys(export.SELECTED, bytearray(b"x"))]:
            self.source = value
            with self.assertRaises(export.ExportError):
                self.check()
        self.source, self.members = fixture()
        del self.source["README.md"]
        self.source[1] = b"wrong key type"
        with self.assertRaises(export.ExportError):
            self.check()

    def test_extra_configuration_and_targets_are_refused_as_data(self):
        for name in [".cargo/config.toml", "build.rs", "tests/extra.rs", "../outside"]:
            self.source, self.members = fixture()
            self.members[name] = b"inert marker"
            with self.subTest(name=name), self.assertRaises(export.ExportError):
                self.check()

    def test_source_manifest_is_closed_even_when_original_bytes_match(self):
        for addition in [
            '\n[features]\nextra=[]\n', '\n[workspace]\n',
            '\n[build-dependencies]\nextra="1"\n',
            '\n[[bin]]\nname="extra"\npath="src/lib.rs"\n',
        ]:
            self.source, self.members = fixture()
            payload = self.source["Cargo.toml"] + addition.encode()
            self.source["Cargo.toml"] = self.members["Cargo.toml.orig"] = payload
            with self.subTest(addition=addition), self.assertRaises(export.ExportError):
                self.check()

    def test_normalized_manifest_cannot_acquire_authority(self):
        for before, after in [
            (b"build=false", b'build="build.rs"'),
            (b"autobins=false", b"autobins=true"),
            (b"build=false", b"build=0"),
            (b'path="src/lib.rs"', b'path="other.rs"'),
            (b"[dependencies]", b'[dependencies]\nextra="1"'),
            (b"[lib]", b'[features]\nextra=[]\n[lib]'),
        ]:
            self.source, self.members = fixture()
            self.members["Cargo.toml"] = self.members["Cargo.toml"].replace(before, after)
            with self.subTest(after=after), self.assertRaises(export.ExportError):
                self.check()

    def test_lock_and_vcs_metadata_are_closed(self):
        for name, payloads in {
            "Cargo.lock": [b"version=4.0", b"version=4\nunknown=true", b"version=3"],
            ".cargo_vcs_info.json": [
                b'{}', b'[]', b'null', b'{"git":{},"git":{}}',
                json.dumps({"git": {"sha1": REVISION, "dirty": True},
                            "path_in_vcs": export.PACKAGE_PATH}).encode(),
                json.dumps({"git": {"sha1": "b" * 40},
                            "path_in_vcs": export.PACKAGE_PATH}).encode(),
            ],
        }.items():
            for payload in payloads:
                self.source, self.members = fixture()
                self.members[name] = payload
                with self.subTest(name=name, payload=payload), self.assertRaises(export.ExportError):
                    self.check()
        self.source, self.members = fixture()
        payload = self.source["Cargo.toml"].replace(b"harness=false", b"harness=0")
        self.source["Cargo.toml"] = self.members["Cargo.toml.orig"] = payload
        with self.assertRaises(export.ExportError):
            self.check()

    def test_metadata_parse_failures_and_size_bounds(self):
        for payload in [b"\xff", b"not metadata", b"[" * 2000, b" " * (export.MAX_METADATA + 1)]:
            for name in ["Cargo.toml", ".cargo_vcs_info.json"]:
                self.source, self.members = fixture()
                self.members[name] = payload
                with self.subTest(name=name), self.assertRaises(export.ExportError):
                    self.check()
        with patch.object(export, "MAX_FILE", 1), self.assertRaises(export.ExportError):
            self.check()
        self.source, self.members = fixture()
        with patch.object(export, "MAX_TOTAL", 1), self.assertRaises(export.ExportError):
            self.check()

    def test_source_metadata_malformed_and_description_bounds(self):
        for payload in [b"", b"[package]", b'[package]\ndescription=1',
                        b'[package]\ndescription=""',
                        b'[package]\ndescription="' + b"x" * 8193 + b'"']:
            self.source, self.members = fixture()
            self.source["Cargo.toml"] = self.members["Cargo.toml.orig"] = payload
            with self.assertRaises(export.ExportError):
                self.check()


if __name__ == "__main__":
    unittest.main()
