"""Literal pinned slot transitions retain all raw contexts and strict refusals."""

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
import test_ver35_mapping_prefixes as prefixes
import test_ver35_mapping_regions as regions
import test_ver35_profile_names as names
import ver35_mapping_graphs as strict_data
import ver35_mapping_selection as data

# Independent literal wire: file[1], no expressions, one code-zero region.
DUMMY = b"\x01\x01\0\x01\0\x01\x01\0\x02"
REAL = b"\x01\x01\0\x01\x01\x01\x01\0\x02"
KEYS = {b"abc": 0xb04fd23c98500190, b"hello": 0x762a4bbc2a40415d}


def fixture(rows=None, tables=None):
    if tables is None:
        tables = (filenames.wire((b"/private_marker/cwd", b"file.rs")),)
    if rows is None:
        rows = ((b"abc", 0, DUMMY, 0),)
    encoded = tuple((KEYS[name], references.key(tables[table]), function_hash, body)
                    for name, function_hash, body, table in rows)
    return references.fixture(tables=tables, profile=names.wire((b"abc", b"hello")), rows=encoded)


class MappingSelectionTests(unittest.TestCase):
    def refuse(self, payload):
        with self.assertRaisesRegex(data.MappingSelectionError, "^mapping selection rooted admission refused$"):
            data.project_mapping_selection(payload)

    def test_literal_single_dummy_keeps_original_bytes_and_partial_status(self):
        encoded = fixture()
        value = data.project_mapping_selection(encoded)
        self.assertIs(value.rooted.regions.prefixes.references.filenames.envelopes.sections.payload, encoded)
        self.assertEqual(value.records, (data.RecordSelection(0, 0, True, "insert", None),))
        self.assertEqual(value.slots, (data.MappingSlot(0, 0, 0),))
        self.assertEqual(value.rooted.regions.prefixes.prefixes[0].mapping, DUMMY)
        described = value.describe()
        self.assertEqual(described["identity"], {"length": len(encoded), "sha256": hashlib.sha256(encoded).hexdigest()})
        self.assertEqual(described["status"], "partial-data-only")
        self.assertEqual(described["eligibility"], "not-evaluated")
        self.assertEqual(described["strict_all_definition_profile"], "data-admitted")

    def test_nonzero_and_maximum_hashes_cannot_be_dummy(self):
        value = data.project_mapping_selection(fixture(((b"abc", 1, DUMMY, 0), (b"hello", 2**64-1, DUMMY, 0))))
        self.assertEqual(tuple(row.dummy for row in value.records), (False, False))

    def test_every_dummy_prefix_condition_is_independently_required(self):
        bodies = (prefixes.program(),
                  prefixes.program((1, 1), tail=regions.arrays(((regions.region(0),), ()))),
                  prefixes.program((1,), ((0, 0),), regions.arrays(((regions.region(0),),))),
                  prefixes.program((1,), tail=b"\0"),
                  prefixes.program((1,), tail=regions.arrays(((regions.region(0), regions.region(0)),))),
                  REAL)
        value = data.project_mapping_selection(fixture(tuple((b"abc", 0, body, 0) for body in bodies)))
        self.assertEqual(tuple(row.dummy for row in value.records), (False,)*len(bodies))
        self.assertEqual(len(value.records), len(bodies))

    def test_low_two_tag_bits_not_code_kind_or_effective_counter_values(self):
        rows = (regions.region(16), regions.region(32, counters=(1, 5)),
                regions.region(40, parameters=(0, 1)), regions.region(48, counters=(1, 5), parameters=(1, 0, 0)),
                regions.region(0, coordinates=(1, 1, 0, (1 << 31)|2)))
        bodies = tuple(prefixes.program((1,), tail=regions.arrays(((row,),))) for row in rows)
        value = data.project_mapping_selection(fixture(tuple((b"abc", 0, body, 0) for body in bodies)))
        self.assertEqual(tuple(row.dummy for row in value.records), (True,)*5)
        self.assertEqual(tuple(batch.regions[0].kind for batch in value.rooted.regions.batches),
                         ("skipped", "branch", "mcdc-decision", "mcdc-branch", "code"))
        self.assertTrue(value.rooted.regions.batches[-1].regions[0].gap)

    def test_all_four_duplicate_transition_pairs(self):
        for first, second, expected, selected in ((DUMMY, DUMMY, "keep-dummy", 0),
                                                   (DUMMY, REAL, "replace", 1),
                                                   (REAL, DUMMY, "keep-real", 0),
                                                   (REAL, REAL, "keep-real", 0)):
            value = data.project_mapping_selection(fixture(((b"abc", 0, first, 0), (b"abc", 0, second, 0))))
            self.assertEqual(value.records[1].decision, expected)
            self.assertEqual(value.records[1].previous_function_index, 0)
            self.assertEqual(value.slots, (data.MappingSlot(0, 0, selected),))
            self.assertEqual(tuple(row["final_selected"] for row in value.describe()["records"]), (selected == 0, selected == 1))

    def test_interleaving_replacements_keep_first_slot_order_and_raw_decisions(self):
        rows = ((b"hello", 0, DUMMY, 0), (b"abc", 0, DUMMY, 0), (b"hello", 0, DUMMY, 0),
                (b"abc", 0, REAL, 0), (b"hello", 7, DUMMY, 0), (b"abc", 0, DUMMY, 0),
                (b"hello", 0, REAL, 0))
        value = data.project_mapping_selection(fixture(rows))
        self.assertEqual(value.slots, (data.MappingSlot(1, 0, 4), data.MappingSlot(0, 1, 3)))
        self.assertEqual(tuple(row.slot_index for row in value.records), (0, 1, 0, 1, 0, 1, 0))
        self.assertEqual(tuple(row.decision for row in value.records), ("insert", "insert", "keep-dummy", "replace", "replace", "keep-real", "keep-real"))
        self.assertEqual(tuple(row.previous_function_index for row in value.records), (None, None, 0, 1, 0, 3, 4))
        self.assertEqual(tuple(row["function_index"] for row in value.describe()["records"] if row["final_selected"]), (3, 4))

    def test_same_nameref_different_hashes_and_file_tables_still_share_slot(self):
        tables = (filenames.wire((b"cwd", b"first")), filenames.wire((b"cwd", b"last")))
        value = data.project_mapping_selection(fixture(((b"abc", 0, DUMMY, 0), (b"abc", 19, DUMMY, 1),
                                                        (b"abc", 20, REAL, 0)), tables))
        self.assertEqual(tuple(row.decision for row in value.records), ("insert", "replace", "keep-real"))
        self.assertEqual(value.slots[0].selected_function_index, 1)
        refs = value.rooted.regions.prefixes.references
        self.assertEqual(tuple(link.filename_group for link in refs.links), (0, 1, 0))
        self.assertEqual(tuple(row.function_hash for row in refs.filenames.envelopes.functions), (0, 19, 20))

    def test_unselected_later_malformed_or_conflicting_context_cannot_be_hidden(self):
        conflict = prefixes.program((1,), ((0, 0), (3, 0)), regions.arrays(((regions.region(2),),)))
        cycle = prefixes.program((1,), ((0, 0), (6, 0)), regions.arrays(((regions.region(2),),)))
        for body in (b"\0", DUMMY+b"\0", conflict, cycle):
            self.refuse(fixture(((b"abc", 1, REAL, 0), (b"abc", 0, body, 0))))

    def test_one_virtual_file_expansion_cycle_refuses_before_dummy_projection(self):
        body = prefixes.program((1,), tail=regions.arrays(((regions.region(4),),)))
        self.refuse(fixture(((b"abc", 0, body, 0),)))

    def test_strict_unknown_refusal_survives_a_selected_and_ignored_context(self):
        unknown = prefixes.program((1,), ((0, 0),), regions.arrays(((regions.region(0),),)))
        encoded = fixture(((b"abc", 1, unknown, 0), (b"abc", 0, DUMMY, 0)))
        with self.assertRaisesRegex(strict_data.MappingGraphError, "^raw expression operator is unresolved$"):
            strict_data.validate_mapping_graphs(encoded)
        value = data.project_mapping_selection(encoded)
        self.assertEqual(value.records[1].decision, "keep-real")
        self.assertEqual(value.slots[0].selected_function_index, 0)
        self.assertEqual(value.rooted.graphs[0].expression_operators, (None,))
        described = value.describe()
        self.assertEqual(described["strict_all_definition_profile"], "refused")
        self.assertEqual(described["rooted_graph_data"]["graphs"][0]["strict_refusal"], "raw expression operator is unresolved")

    def test_frozen_private_fresh_descriptions_keep_all_unknown_fields(self):
        value = data.project_mapping_selection(fixture())
        described = value.describe()
        for field in ("semantic_function_selection", "function_universe", "instruction_universe", "mapping_completeness",
                      "counter_profile_binding", "source_span_binding", "source_native_binding", "complete_effects"):
            self.assertEqual(described[field], "not-established")
        for field in ("expression_evaluation", "expansion_counter_resolution", "mcdc_graph_validation"):
            self.assertEqual(described[field], "not-performed")
        self.assertEqual(described["origin"], "not-authenticated")
        self.assertEqual(described["capability_verdict"], "not-evaluated")
        self.assertNotIn("private_marker", json.dumps(described))
        self.assertNotIn("file.rs", json.dumps(described))
        described["records"][0]["decision"] = "invented"
        described["slots"].clear()
        described["rooted_graph_data"]["graphs"].clear()
        self.assertEqual(value.describe()["records"][0]["decision"], "insert")
        self.assertEqual(len(value.describe()["slots"]), 1)
        self.assertEqual(len(value.describe()["rooted_graph_data"]["graphs"]), 1)
        for owner, field in ((value, "rooted"), (value.records[0], "dummy"), (value.slots[0], "selected_function_index")):
            with self.assertRaises(dataclasses.FrozenInstanceError):
                setattr(owner, field, None)

    def test_closed_original_byte_api_has_no_selection_or_parser_options(self):
        encoded = fixture()
        for value in (None, True, "ELF", b"", bytearray(encoded), memoryview(encoded)):
            self.refuse(value)
        for key in ("selection", "dummy", "hash_policy", "roots", "parser", "backend", "source", "profile", "max_records"):
            with self.assertRaises(TypeError):
                data.project_mapping_selection(encoded, **{key: object()})

    def test_actual_4096_duplicate_records_do_not_copy_per_slot_populations(self):
        rows = ((b"abc", 0, DUMMY, 0),)*4096
        value = data.project_mapping_selection(fixture(rows))
        self.assertEqual(len(value.records), 4096)
        self.assertEqual(value.slots, (data.MappingSlot(0, 0, 0),))
        self.assertEqual(value.records[-1], data.RecordSelection(4095, 0, True, "keep-dummy", 0))
        self.assertEqual(len(value.rooted.regions.batches), 4096)
        self.assertLess(len(json.dumps(value.describe())), 8*1024*1024)
        self.refuse(fixture(rows+rows[:1]))

    def test_actual_4096_distinct_names_keep_4096_stable_slots(self):
        labels = tuple(f"n{index:04}".encode() for index in range(4096))
        table = filenames.wire((b"cwd", b"file.rs"))
        profile = b"".join(names.wire(labels[index:index+1024]) for index in range(0, 4096, 1024))
        rows = tuple((references.key(name), references.key(table), 1, b"\0\0") for name in labels)
        value = data.project_mapping_selection(references.fixture(tables=(table,), profile=profile, rows=rows))
        self.assertEqual(len(value.slots), 4096)
        self.assertEqual(tuple(slot.first_function_index for slot in value.slots), tuple(range(4096)))
        self.assertEqual(tuple(slot.selected_function_index for slot in value.slots), tuple(range(4096)))
        self.assertEqual(tuple(row.slot_index for row in value.records), tuple(range(4096)))


if __name__ == "__main__":
    unittest.main()
