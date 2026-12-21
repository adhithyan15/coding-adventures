"""Legacy lookup correspondence never authenticates the producer or source."""

from __future__ import annotations

import dataclasses
import hashlib
import json
import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_coverage_envelopes as envelopes
import test_ver35_coverage_filenames as filenames
import test_ver35_profile_names as names
import ver35_coverage_references as data


def key(payload):
    # Independent fixture writer; literal known answers below also pin byte
    # order without trusting the production lookup helper.
    return int.from_bytes(hashlib.md5(payload, usedforsecurity=False).digest()[:8], "little")


def functions(rows):
    result = bytearray()
    for name_ref, filename_ref, function_hash, body in rows:
        result.extend(struct.pack("<QIQQ", name_ref, len(body), function_hash, filename_ref)+body)
        result.extend(bytes(-len(result) % 8))
    return bytes(result)


def fixture(*, tables=None, profile=None, rows=None):
    if tables is None:
        tables = (filenames.wire((b"cwd", b"file.rs")),)
    if profile is None:
        profile = names.wire((b"abc",))
    if rows is None:
        rows = ((0xb04fd23c98500190, key(tables[0]), 2**64-1, b"opaque-mapping"),)
    return envelopes.fixture(map_data=envelopes.maps(tables), names=profile, function_data=functions(rows))


class CoverageReferenceTests(unittest.TestCase):
    def refuse(self, payload, message=None):
        with self.assertRaises(data.CoverageReferenceError) as error:
            data.correlate_coverage_references(payload)
        if message:
            self.assertEqual(str(error.exception), message)
        for private in ("private_marker", "/input", "file.rs", "b04fd23c98500190"):
            self.assertNotIn(private, str(error.exception))

    def test_pinned_literal_lookup_answers_and_endianness(self):
        self.assertEqual(data._key(b"abc"), 0xb04fd23c98500190)
        self.assertEqual(data._key(b"hello"), 0x762a4bbc2a40415d)
        self.assertEqual(data._key(b""), 0x04b2008fd98c1dd4)
        value = data.correlate_coverage_references(fixture())
        self.assertEqual(value.name_groups[0].key, 0xb04fd23c98500190)

    def test_original_views_occurrences_opaque_records_and_private_frozen_output(self):
        table = filenames.wire((b"/private_marker/../cwd", b"file.rs"))
        profile = names.wire((b"abc", b"\xff\0private_marker"), compressed=True)
        raw = fixture(tables=(table,), profile=profile,
                      rows=((key(b"abc"), key(table), 0, b""),
                            (key(b"\xff\0private_marker"), key(table), 2**64-1, b"opaque-body")))
        value = data.correlate_coverage_references(raw)
        self.assertIs(value.filenames.envelopes.sections.payload, raw)
        self.assertIs(value.profile_names.envelopes.sections.payload, raw)
        self.assertEqual(value.filename_groups[0].payload, table)
        self.assertEqual(value.filename_groups[0].occurrences, ((0,),))
        self.assertEqual(value.name_groups[1].payload, b"\xff\0private_marker")
        self.assertEqual(value.name_groups[1].occurrences, ((0, 1),))
        self.assertEqual(tuple(link.function_index for link in value.links), (0, 1))
        self.assertEqual(tuple(link.name_group for link in value.links), (0, 1))
        self.assertEqual(tuple(link.filename_group for link in value.links), (0, 0))
        self.assertEqual(tuple(row.mapping for row in value.filenames.envelopes.functions), (b"", b"opaque-body"))
        described = value.describe()
        self.assertEqual(described["identity"], {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()})
        self.assertEqual(described["functions"][0]["function_hash_hex"], "0000000000000000")
        self.assertEqual(described["functions"][1]["function_hash_hex"], "ffffffffffffffff")
        self.assertEqual(described["name_groups"][0]["key_hex"], "b04fd23c98500190")
        self.assertNotIn("private_marker", json.dumps(described))
        self.assertNotIn("file.rs", json.dumps(described))
        for field in ("semantic_function_deduplication", "dummy_selection", "region_decoding", "path_resolution"):
            self.assertEqual(described[field], "not-performed")
        for field in ("function_universe", "mapping_completeness", "source_span_binding", "complete_effects", "virtual_file_mapping"):
            self.assertEqual(described[field], "not-established")
        self.assertEqual(described["origin"], "not-authenticated")
        self.assertEqual(described["eligibility"], "not-evaluated")
        described["name_groups"][0]["occurrences"].clear()
        described["functions"].clear()
        self.assertEqual(len(value.describe()["functions"]), 2)
        self.assertEqual(len(value.describe()["name_groups"][0]["occurrences"]), 1)
        for owner, field in ((value, "links"), (value.name_groups[0], "occurrences"), (value.links[0], "name_group")):
            with self.assertRaises(dataclasses.FrozenInstanceError):
                setattr(owner, field, None)

    def test_duplicate_occurrences_and_raw_functions_share_groups_without_deduplication(self):
        table = filenames.wire((b"cwd", b"file.rs"))
        profile = names.wire((b"abc", b"abc"))+b"\0"*5+names.wire((b"abc",), compressed=True)
        rows = ((key(b"abc"), key(table), 0, b""), (key(b"abc"), key(table), 9, b"body"))
        value = data.correlate_coverage_references(fixture(tables=(table, table), profile=profile, rows=rows))
        self.assertEqual(len(value.filename_groups), 1)
        self.assertEqual(value.filename_groups[0].occurrences, ((0,), (1,)))
        self.assertEqual(len(value.name_groups), 1)
        self.assertEqual(value.name_groups[0].occurrences, ((0, 0), (0, 1), (1, 0)))
        self.assertEqual(len(value.links), 2)
        self.assertEqual([(link.name_group, link.filename_group) for link in value.links], [(0, 0), (0, 0)])

    def test_encoded_filename_regions_not_decoded_label_views_select_groups(self):
        labels = (b"cwd", b"file.rs")
        literal = filenames.wire(labels)
        compressed = filenames.wire(labels, compressed=True)
        self.assertNotEqual(key(literal), key(compressed))
        rows = ((key(b"abc"), key(literal), 1, b""), (key(b"abc"), key(compressed), 2, b""))
        value = data.correlate_coverage_references(fixture(tables=(literal, compressed), rows=rows))
        self.assertEqual(len(value.filename_groups), 2)
        self.assertEqual(tuple(link.filename_group for link in value.links), (0, 1))
        self.assertEqual(value.filenames.tables[0].labels, value.filenames.tables[1].labels)
        decoded_key = key(filenames.decoded(labels))
        self.assertNotIn(decoded_key, (key(literal), key(compressed)))
        self.refuse(fixture(tables=(literal, compressed), rows=((key(b"abc"), decoded_key, 0, b""),)),
                    "raw reference filename lookup missing")

    def test_missing_name_or_file_references_never_choose_defaults(self):
        table = filenames.wire((b"cwd", b"file.rs"))
        for missing in (0, 2**64-1):
            self.refuse(fixture(rows=((missing, key(table), 0, b""),)), "raw reference name lookup missing")
            self.refuse(fixture(rows=((key(b"abc"), missing, 0, b""),)), "raw reference filename lookup missing")
        self.refuse(fixture(rows=((key(b"abc"), key(table), 0, b""), (0, key(table), 0, b""))),
                    "raw reference name lookup missing")

    def test_owned_index_primitive_rejects_conflicting_bytes_without_hash_injection(self):
        # Literal integer keys test this container's exact-byte guard. These
        # are NOT hash outputs or an actual generated hash collision.
        groups = data._Groups()
        self.assertEqual(groups.add(7, b"first", (0,)), 0)
        self.assertEqual(groups.add(7, b"first", (1,)), 0)
        self.assertEqual(groups.add(9, b"other", (2,)), 1)
        self.assertEqual(groups.find(7), 0)
        self.assertIsNone(groups.find(11))
        with self.assertRaisesRegex(data.CoverageReferenceError, "^raw reference byte agreement differs$"):
            groups.add(7, b"different", (3,))
        frozen = groups.freeze()
        self.assertEqual(frozen[0].occurrences, ((0,), (1,)))
        groups.add(7, b"first", (4,))
        self.assertEqual(frozen[0].occurrences, ((0,), (1,)))

    def test_closed_original_byte_admission_and_no_hash_or_parser_options(self):
        raw = fixture()
        for value in (None, True, "ELF", b"", bytearray(raw), memoryview(raw), envelopes.sections.fixture(())):
            self.refuse(value, "raw reference byte admission refused")
        # Each preceding decoder still independently admits its own bytes.
        self.refuse(fixture(tables=(b"bad-filenames",)), "raw reference byte admission refused")
        self.refuse(fixture(profile=b"bad-profile-names"), "raw reference byte admission refused")
        for field in ("hash", "backend", "parser", "version", "directory", "max_groups", "source"):
            with self.assertRaises(TypeError):
                data.correlate_coverage_references(raw, **{field: object()})

    def test_actual_maximum_shared_fan_in_keeps_occurrences_once(self):
        table = filenames.wire((b"cwd", b"file.rs"))
        profile = names.wire((b"abc",)*1024, compressed=True)*4
        rows = ((key(b"abc"), key(table), 0, b""),)*4096
        value = data.correlate_coverage_references(fixture(tables=(table,)*64, profile=profile, rows=rows))
        self.assertEqual(len(value.links), 4096)
        self.assertEqual(len(value.filename_groups), 1)
        self.assertEqual(len(value.filename_groups[0].occurrences), 64)
        self.assertEqual(len(value.name_groups), 1)
        self.assertEqual(len(value.name_groups[0].occurrences), 4096)
        described = value.describe()
        self.assertEqual(len(described["functions"]), 4096)
        self.assertEqual(sum(len(group["occurrences"]) for group in described["name_groups"]), 4096)
        self.assertEqual(sum(len(group["module_indices"]) for group in described["filename_groups"]), 64)
        self.assertTrue(all("occurrences" not in row and "module_indices" not in row for row in described["functions"]))
        self.assertLess(len(json.dumps(described)), 3*1024*1024)

    def test_actual_maximum_distinct_groups_and_original_record_order(self):
        labels = tuple(f"name{index:04d}".encode() for index in range(4096))
        tables = tuple(filenames.wire((b"cwd", f"file{index}".encode())) for index in range(64))
        profile = b"".join(names.wire(labels[index:index+1024], compressed=True) for index in range(0, 4096, 1024))
        rows = tuple((key(label), key(tables[index % 64]), index, b"") for index, label in enumerate(labels))
        value = data.correlate_coverage_references(fixture(tables=tables, profile=profile, rows=rows))
        self.assertEqual(len(value.name_groups), 4096)
        self.assertEqual(len(value.filename_groups), 64)
        self.assertEqual(len(value.links), 4096)
        self.assertEqual(tuple(link.function_index for link in value.links), tuple(range(4096)))
        self.assertEqual(tuple(link.name_group for link in value.links), tuple(range(4096)))
        self.assertEqual(tuple(link.filename_group for link in value.links), tuple(index % 64 for index in range(4096)))


if __name__ == "__main__":
    unittest.main()
