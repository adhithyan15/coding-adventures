"""Canonical VER31f F8d records use the trusted build view."""

import hashlib
import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from inline_pack import (
    InlineMember,
    InlineRecordError,
    InlineScopeError,
    build_inline_record,
    verify_inline_record,
    verify_inline_scope,
)

COMMIT = "1" * 40
ALPHA = InlineMember("@coding-adventures/alpha", "code/packages/typescript/a", "2" * 40)
ZETA = InlineMember("@coding-adventures/zeta", "code/packages/typescript/z", "3" * 40)
ALPHA_FILE = "inlined/a/dist/café.mjs"
ZETA_FILE = "inlined/z/dist/entry.d.ts"
REBUILT = {
    ZETA_FILE: b"export {};",
    ALPHA_FILE: b"export const value = 1;",
    "dist/index.js": b"",
}


class InlineRecordTests(unittest.TestCase):
    def test_record_matches_canonical_utf8_and_uses_packed_payloads(self):
        alpha_hash = hashlib.sha256(REBUILT[ALPHA_FILE]).hexdigest()
        zeta_hash = hashlib.sha256(REBUILT[ZETA_FILE]).hexdigest()
        expected = (
            f'{{"commit":"{COMMIT}","packages":['
            f'{{"files":{{"inlined/a/dist/café.mjs":"{alpha_hash}"}},'
            f'"name":"{ALPHA.name}","path":"{ALPHA.path}","tree":"{ALPHA.tree}"}},'
            f'{{"files":{{"inlined/z/dist/entry.d.ts":"{zeta_hash}"}},'
            f'"name":"{ZETA.name}","path":"{ZETA.path}","tree":"{ZETA.tree}"}}]}}'
        ).encode()
        self.assertEqual(build_inline_record(COMMIT, [ZETA, ALPHA], REBUILT), expected)
        self.assertEqual(
            build_inline_record(COMMIT, [ALPHA, ZETA], dict(reversed(REBUILT.items()))),
            expected,
        )
        self.assertEqual(
            verify_inline_record(COMMIT, [ZETA, ALPHA], REBUILT, expected), expected
        )

    def test_empty_verified_closure_has_an_empty_record(self):
        self.assertEqual(
            build_inline_record(COMMIT, [], {"dist/index.js": b""}),
            f'{{"commit":"{COMMIT}","packages":[]}}'.encode(),
        )

    def test_uploaded_record_must_match_even_if_the_json_is_equivalent(self):
        expected = build_inline_record(COMMIT, [ALPHA, ZETA], REBUILT)
        altered = expected.replace(COMMIT.encode(), ("9" * 40).encode())
        uploaded_records = (
            None,
            expected + b"\n",
            json.dumps(json.loads(expected)).encode(),
            altered,
            b"{",
        )
        for uploaded in uploaded_records:
            with (
                self.subTest(uploaded=uploaded),
                self.assertRaisesRegex(InlineRecordError, "F8d"),
            ):
                verify_inline_record(COMMIT, [ALPHA, ZETA], REBUILT, uploaded)

    def test_record_binds_the_post_rewrite_rebuild_bytes(self):
        uploaded = build_inline_record(COMMIT, [ALPHA, ZETA], REBUILT)
        rebuilt = {**REBUILT, ALPHA_FILE: REBUILT[ALPHA_FILE] + b"\n"}
        with self.assertRaisesRegex(InlineRecordError, "F8d"):
            verify_inline_record(COMMIT, [ALPHA, ZETA], rebuilt, uploaded)

    def test_missing_or_unowned_subtree_fails_closed(self):
        with self.assertRaisesRegex(InlineRecordError, "no packed files"):
            build_inline_record(COMMIT, [ALPHA, ZETA], {ALPHA_FILE: b""})
        with self.assertRaisesRegex(InlineRecordError, "outside the closure"):
            build_inline_record(COMMIT, [ALPHA], REBUILT)

    def test_rebuilt_slot_requires_a_canonical_path(self):
        for path in (
            "inlined",
            "inlined/a",
            "inlined/a/dist/../entry.js",
            "inlined/a/dist//entry.js",
            "Inlined/a/dist/entry.js",
            "inlined/A/dist/entry.js",
            "inlined/a/dist/entry.js/",
            "inlined/a/dist/entry\\name.js",
            "inlined/a/dist/entry\0.js",
        ):
            with (
                self.subTest(path=path),
                self.assertRaisesRegex(InlineRecordError, "F8d"),
            ):
                build_inline_record(COMMIT, [ALPHA, ZETA], {**REBUILT, path: b""})

    def test_case_and_normalization_aliases_are_refused(self):
        for alias in (
            "inlined/a/dist/CAFÉ.mjs",
            "inlined/a/dist/cafe\u0301.mjs",
        ):
            with (
                self.subTest(alias=alias),
                self.assertRaisesRegex(InlineRecordError, "collision"),
            ):
                build_inline_record(COMMIT, [ALPHA, ZETA], {**REBUILT, alias: b""})

    def test_verified_inputs_must_identify_distinct_trees_in_the_typescript_lane(self):
        for members in (
            [ALPHA, ALPHA],
            [ALPHA, InlineMember(ZETA.name, ALPHA.path, ZETA.tree)],
            [ALPHA, InlineMember(ALPHA.name, ZETA.path, ZETA.tree)],
            [InlineMember(ALPHA.name, "code/packages/ruby/a", ALPHA.tree)],
            [InlineMember("unscoped", ALPHA.path, ALPHA.tree)],
            [InlineMember(ALPHA.name, ALPHA.path, "HEAD")],
        ):
            with (
                self.subTest(members=members),
                self.assertRaisesRegex(InlineRecordError, "F8d"),
            ):
                build_inline_record(COMMIT, members, REBUILT)
        with self.assertRaisesRegex(InlineRecordError, "verified commit"):
            build_inline_record("HEAD", [ALPHA], REBUILT)


class InlineScopeTests(unittest.TestCase):
    def setUp(self):
        self.manifest = b'{\n  "name": "@coding-adventures/alpha",\n  "main": "./dist/index.js"\n}\n'
        self.record = b'{"packages":[{"name":"@coding-adventures/zeta"}]}'
        self.disclosures = {"RELEASE.md": b"Includes @coding-adventures/zeta."}
        self.files = {
            "package.json": self.manifest,
            "inlined.json": self.record,
            "dist/index.js": b'import "./internal.js";',
            **self.disclosures,
        }

    def check_scope(self, files, *, manifest=None, disclosures=None):
        verify_inline_scope(
            files,
            verified_name=ALPHA.name,
            generated_manifest=self.manifest if manifest is None else manifest,
            generated_record=self.record,
            generated_disclosures=self.disclosures
            if disclosures is None
            else disclosures,
        )

    def test_all_exact_generated_files_may_carry_their_declared_scope_values(self):
        self.check_scope(self.files)

    def test_raw_scope_token_fails_case_insensitively_in_every_ordinary_member(self):
        for path, payload in (
            ("dist/index.js", b"// @coding-adventures/zeta"),
            ("dist/entry.d.ts", b'import("@Coding-Adventures/ZETA")'),
            ("dist/payload.json", b'{"data":["coding-adventures/zeta"]}'),
            ("README.md", b"text \xff CODING-ADVENTURES/zeta"),
        ):
            with (
                self.subTest(path=path),
                self.assertRaisesRegex(InlineScopeError, path),
            ):
                self.check_scope({**self.files, path: payload})

    def test_generated_files_must_exist_and_match_exactly(self):
        for path in ("package.json", "inlined.json", "RELEASE.md"):
            for variant in (None, self.files[path] + b"\n"):
                with (
                    self.subTest(path=path, variant=variant),
                    self.assertRaisesRegex(InlineScopeError, path),
                ):
                    changed = dict(self.files)
                    if variant is None:
                        del changed[path]
                    else:
                        changed[path] = variant
                    self.check_scope(changed)

    def test_trusted_manifest_allows_only_the_root_name_value(self):
        for manifest in (
            b'{"name":"@coding-adventures/alpha","description":"@coding-adventures/alpha"}',
            b'{"name":"@coding-adventures/alpha","description":"@CODING-ADVENTURES/zeta"}',
            b'{"name":"@coding-adventures/alpha","coding-adventures/key":null}',
            b'{"name":"@coding-adventures/zeta","nested":{"name":"@coding-adventures/alpha"}}',
            b'{"name":"","nested":{"name":"@coding-adventures/alpha"}}',
            b'{"name":"@coding-adventures/alpha","name":"@coding-adventures/zeta"}',
            b'{"name":"@coding-adventures/alpha","broken":}',
            b'["@coding-adventures/alpha"]',
        ):
            with (
                self.subTest(manifest=manifest),
                self.assertRaisesRegex(InlineScopeError, "package.json"),
            ):
                self.check_scope(
                    {**self.files, "package.json": manifest}, manifest=manifest
                )

    def test_disclosure_cannot_override_other_generated_files(self):
        for name in ("package.json", "inlined.json"):
            with (
                self.subTest(name=name),
                self.assertRaisesRegex(InlineScopeError, "overlaps"),
            ):
                self.check_scope(self.files, disclosures={name: self.files[name]})

    def test_check_expects_the_protected_package_identity(self):
        with self.assertRaisesRegex(InlineScopeError, "identity"):
            verify_inline_scope(
                self.files,
                verified_name="npm:somewhere",
                generated_manifest=self.manifest,
                generated_record=self.record,
                generated_disclosures=self.disclosures,
            )


if __name__ == "__main__":
    unittest.main()
