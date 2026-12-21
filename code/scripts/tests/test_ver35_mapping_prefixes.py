"""A decoded prefix leaves the complete region tail and semantic graph unknown."""

from __future__ import annotations

import dataclasses
import hashlib
import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_coverage_filenames as filenames
import test_ver35_coverage_references as references
import ver35_mapping_prefixes as data


def program(files=(), expressions=(), tail=b""):
    return (filenames.var(len(files))+b"".join(filenames.var(index) for index in files)
            +filenames.var(len(expressions))
            +b"".join(filenames.var(word) for pair in expressions for word in pair)+tail)


def fixture(bodies=None, table=None):
    if bodies is None:
        bodies = (program(),)
    if table is None:
        table = filenames.wire((b"/private_marker/cwd", b"file.rs"))
    rows = tuple((references.key(b"abc"), references.key(table), index, body) for index, body in enumerate(bodies))
    return references.fixture(tables=(table,), rows=rows)


class MappingPrefixTests(unittest.TestCase):
    def refuse(self, payload, message=None):
        with self.assertRaises(data.MappingPrefixError) as error:
            data.decode_mapping_prefixes(payload)
        if message:
            self.assertEqual(str(error.exception), message)
        for private in ("private_marker", "/input", "file.rs", "tail-marker"):
            self.assertNotIn(private, str(error.exception))

    def test_original_prefix_tail_symbolic_terms_private_frozen_and_fresh(self):
        # Forward/self references are preserved data, never recursively evaluated.
        words = ((2**32-3, 7), (6, 0))
        tail = b"\xffprivate_marker-tail-marker\0"
        body = program((1, 1), words, tail)
        raw = fixture((body,))
        value = data.decode_mapping_prefixes(raw)
        row = value.prefixes[0]
        self.assertIs(value.references.filenames.envelopes.sections.payload, raw)
        self.assertIs(row.mapping, value.references.filenames.envelopes.functions[0].mapping)
        self.assertEqual(row.prefix, program((1, 1), words))
        self.assertEqual(row.region_tail, tail)
        self.assertEqual(row.prefix+row.region_tail, row.mapping)
        self.assertEqual(row.virtual_files, (1, 1))
        self.assertEqual((row.function_index, row.filename_group), (0, 0))
        direct, forward = row.expressions[0]
        self.assertEqual((direct.word, direct.kind, direct.reference, direct.reference_operator), (2**32-3, "counter", 2**30-1, None))
        self.assertEqual((forward.word, forward.kind, forward.reference, forward.reference_operator), (7, "expression", 1, "add"))
        self.assertEqual(row.expressions[1][0].reference_operator, "subtract")
        self.assertEqual(row.expressions[1][0].reference, 1)
        self.assertEqual(row.expressions[1][1].kind, "zero")
        self.assertIsNone(row.expressions[1][1].reference)
        described = value.describe()
        self.assertEqual(described["identity"], {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()})
        self.assertEqual(described["prefixes"][0]["prefix"]["length"], len(row.prefix))
        self.assertEqual(described["prefixes"][0]["region_tail"]["sha256"], hashlib.sha256(tail).hexdigest())
        for field in ("region_decoding", "expression_graph_validation", "expression_evaluation", "path_resolution"):
            self.assertEqual(described[field], "not-performed")
        for field in ("source_span_binding", "counter_profile_binding", "complete_effects", "mapping_completeness"):
            self.assertEqual(described[field], "not-established")
        self.assertEqual(described["eligibility"], "not-evaluated")
        self.assertNotIn("private_marker", json.dumps(described))
        self.assertNotIn("tail-marker", json.dumps(described))
        described["prefixes"][0]["virtual_file_indices"].clear()
        described["prefixes"][0]["expressions"][0]["lhs"]["word"] = 99
        self.assertEqual(value.describe()["prefixes"][0]["virtual_file_indices"], [1, 1])
        self.assertEqual(value.describe()["prefixes"][0]["expressions"][0]["lhs"]["word"], 2**32-3)
        for owner, field in ((value, "prefixes"), (row, "region_tail"), (direct, "word")):
            with self.assertRaises(dataclasses.FrozenInstanceError):
                setattr(owner, field, None)

    def test_zero_tables_partial_scope_and_raw_duplicate_record_order(self):
        body = program(tail=b"opaque-tail")
        value = data.decode_mapping_prefixes(fixture((body, body)))
        self.assertEqual(tuple(row.function_index for row in value.prefixes), (0, 1))
        for row in value.prefixes:
            self.assertEqual(row.virtual_files, ())
            self.assertEqual(row.expressions, ())
            self.assertEqual(row.prefix, b"\0\0")
            self.assertEqual(row.region_tail, b"opaque-tail")
        self.assertEqual(value.describe()["scope"], "mapping-prefix-only-with-opaque-region-tail")

    def test_filename_space_excludes_cwd_and_preserves_virtual_duplicates(self):
        labels = (b"/private_marker/cwd", *(f"file{index}".encode() for index in range(255)))
        table = filenames.wire(labels, compressed=True)
        value = data.decode_mapping_prefixes(fixture((program((1, 255, 1)),), table))
        row = value.prefixes[0]
        self.assertEqual(row.virtual_files, (1, 255, 1))
        held_labels = value.references.filenames.tables[0].labels
        self.assertEqual(tuple(held_labels[index] for index in row.virtual_files), (b"file0", b"file254", b"file0"))
        self.refuse(fixture((program((256,)),), table), "raw mapping filename index exceeds bounds")
        cwd_only = filenames.wire((b"cwd",))
        self.assertEqual(data.decode_mapping_prefixes(fixture((program(),), cwd_only)).prefixes[0].virtual_files, ())
        self.refuse(fixture((program((0,)),), cwd_only), "raw mapping CWD index is unsupported")
        self.refuse(fixture((program((1,)),), cwd_only), "raw mapping filename index exceeds bounds")

    def test_literal_native_indices_keep_cwd_slot_without_rebasing(self):
        table = filenames.wire((b"CWD", b"first", b"last"))
        # Literal native words: two virtual files [1,2], zero expressions.
        value = data.decode_mapping_prefixes(fixture((b"\x02\x01\x02\0",), table))
        indices = value.prefixes[0].virtual_files
        self.assertEqual(indices, (1, 2))
        held = value.references.filenames.tables[0].labels
        self.assertEqual(tuple(held[index] for index in indices), (b"first", b"last"))
        self.assertEqual(value.describe()["virtual_file_index_space"], "original-filename-table-indices-with-cwd-zero-refused")
        self.refuse(fixture((b"\x01\0\0",), table), "raw mapping CWD index is unsupported")
        self.refuse(fixture((b"\x01\x03\0",), table), "raw mapping filename index exceeds bounds")

    def test_closed_original_byte_and_reference_admission(self):
        raw = fixture()
        for value in (None, True, "ELF", b"", bytearray(raw), memoryview(raw)):
            self.refuse(value, "raw mapping reference admission refused")
        self.refuse(references.fixture(), "raw mapping virtual count exceeds encoded bytes")
        for field in ("backend", "parser", "source", "directory", "version", "max_files", "max_expressions"):
            with self.assertRaises(TypeError):
                data.decode_mapping_prefixes(raw, **{field: object()})

    def test_canonical_truncated_overflow_prefix_integers(self):
        for body in (b"", b"\0", b"\x80", b"\x80\0", b"\x80"*10+b"\0", b"\xff"*9+b"\x02",
                     b"\0\x80", b"\0\x80\0", b"\0\x01\x81\x01"):
            self.refuse(fixture((body,)), "raw mapping integer encoding refused")
        self.refuse(fixture((filenames.var(2**64-1),)), "raw mapping virtual count exceeds bounds")
        self.refuse(fixture((b"\0"+filenames.var(2**64-1),)), "raw mapping expression count exceeds bounds")
        self.refuse(fixture((b"\x01"+filenames.var(2**64-1)+b"\0",)), "raw mapping filename index exceeds bounds")

    def test_count_minimum_encoded_bytes_and_complete_counter_terms(self):
        self.refuse(fixture((b"\x02\0",)), "raw mapping virtual count exceeds encoded bytes")
        self.refuse(fixture((b"\x01\x01",)), "raw mapping integer encoding refused")
        self.refuse(fixture((b"\0\x02\0",)), "raw mapping expression count exceeds encoded bytes")
        self.refuse(fixture((b"\0\x01\0\x80",)), "raw mapping integer encoding refused")
        self.refuse(fixture((b"\0\x01\x80\0\0",)), "raw mapping integer encoding refused")

    def test_uint32_counter_words_canonical_zero_and_expression_id_bounds(self):
        row = data.decode_mapping_prefixes(fixture((program(expressions=((0, 2**32-3),)),))).prefixes[0]
        self.assertEqual(row.expressions[0][1].reference, 2**30-1)
        for word in (2**32, 2**64-1):
            self.refuse(fixture((program(expressions=((word, 0),)),)), "raw mapping counter word exceeds bounds")
        # UINT32_MAX reaches its expression-ID guard; +1 fails the word cap.
        for word in (2**32-1, 6, 7):
            self.refuse(fixture((program(expressions=((word, 0),)),)), "raw mapping expression reference exceeds bounds")
        for word in (4, 2**32-4):
            self.refuse(fixture((program(expressions=((word, 0),)),)), "raw mapping zero counter is not canonical")
        row = data.decode_mapping_prefixes(fixture((program(expressions=((2, 3),)),))).prefixes[0]
        self.assertEqual(tuple(term.reference_operator for term in row.expressions[0]), ("subtract", "add"))

    def test_actual_per_record_virtual_and_expression_caps_plus_one(self):
        body = program((1,)*256, ((0, 0),)*4096)
        row = data.decode_mapping_prefixes(fixture((body,))).prefixes[0]
        self.assertEqual(len(row.virtual_files), 256)
        self.assertEqual(len(row.expressions), 4096)
        self.refuse(fixture((program((1,)*257),)), "raw mapping virtual count exceeds bounds")
        self.refuse(fixture((program(expressions=((0, 0),)*4097),)), "raw mapping expression count exceeds bounds")

    def test_actual_aggregate_virtual_and_expression_caps_plus_one(self):
        virtual = program((1,)*256)
        value = data.decode_mapping_prefixes(fixture((virtual,)*64))
        self.assertEqual(sum(len(row.virtual_files) for row in value.prefixes), 16384)
        self.refuse(fixture((virtual,)*64+(program((1,)),)), "raw mapping aggregate virtual files exceed bounds")
        expressions = program(expressions=((0, 0),)*4096)
        value = data.decode_mapping_prefixes(fixture((expressions,)*4))
        self.assertEqual(sum(len(row.expressions) for row in value.prefixes), 16384)
        self.refuse(fixture((expressions,)*4+(program(expressions=((0, 0),)),)), "raw mapping aggregate expressions exceed bounds")

    def test_later_invalid_prefix_refuses_before_materialized_output(self):
        self.refuse(fixture((program(tail=b"\xffopaque-region"), program(expressions=((6, 0),)))),
                    "raw mapping expression reference exceeds bounds")
        self.refuse(fixture((program(), b"\x80")), "raw mapping integer encoding refused")

    def test_combined_real_maxima_with_all_4096_raw_records(self):
        bodies = ((program((1,)*256, ((0, 0),)*4096, b"\xff"),)*4
                  +(program((1,)*256, tail=b"\xff"),)*60+(program(),)*4032)
        value = data.decode_mapping_prefixes(fixture(bodies))
        self.assertEqual(len(value.prefixes), 4096)
        self.assertEqual(sum(len(row.virtual_files) for row in value.prefixes), 16384)
        self.assertEqual(sum(len(row.expressions) for row in value.prefixes), 16384)
        self.assertEqual(max(len(row.virtual_files) for row in value.prefixes), 256)
        self.assertEqual(max(len(row.expressions) for row in value.prefixes), 4096)
        self.assertEqual(tuple(row.function_index for row in value.prefixes), tuple(range(4096)))
        self.assertEqual(tuple(row.mapping for row in value.prefixes), bodies)
        described = value.describe()
        self.assertEqual(len(described["prefixes"]), 4096)
        self.assertEqual(sum(len(row["expressions"]) for row in described["prefixes"]), 16384)
        self.assertLess(len(json.dumps(described)), 16*1024*1024)


if __name__ == "__main__":
    unittest.main()
