"""Independent region words retain virtual IDs and raw filename indices."""

from __future__ import annotations

import dataclasses
import hashlib
import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_coverage_filenames as filenames
import test_ver35_mapping_prefixes as prefixes
import ver35_mapping_regions as data


def region(word=1, *, counters=(), parameters=(), coordinates=(1, 1, 0, 2)):
    return b"".join(filenames.var(value) for value in (word, *counters, *parameters, *coordinates))


def arrays(groups):
    return b"".join(filenames.var(len(group))+b"".join(group) for group in groups)


def raw(tail, *, files=(1,), expressions=(), table=None):
    return prefixes.fixture((prefixes.program(files, expressions, tail),), table)


def fixture(groups=None, *, files=None, expressions=(), table=None):
    if groups is None:
        groups = ((region(),),)
    if files is None:
        files = (1,)*len(groups)
    return raw(arrays(groups), files=files, expressions=expressions, table=table)


class MappingRegionTests(unittest.TestCase):
    def refuse(self, payload, message=None):
        with self.assertRaises(data.MappingRegionError) as error:
            data.decode_mapping_regions(payload)
        if message:
            self.assertEqual(str(error.exception), message)
        for private in ("private_marker", "/input", "file.rs", "tail-marker"):
            self.assertNotIn(private, str(error.exception))

    def test_original_region_slices_private_frozen_fresh_and_explicit_unknowns(self):
        first = region(3, coordinates=(1, 2, 3, 4))
        second = region(16, coordinates=(0, 1, 0, 2))
        tail = arrays(((first, second),))
        encoded = raw(tail, expressions=((0, 0),))
        value = data.decode_mapping_regions(encoded)
        batch = value.batches[0]
        self.assertIs(value.prefixes.references.filenames.envelopes.sections.payload, encoded)
        self.assertIs(batch.region_tail, value.prefixes.prefixes[0].region_tail)
        self.assertEqual(batch.subarray_counts, (2,))
        self.assertEqual(tuple(row.encoded for row in batch.regions), (first, second))
        mapping = value.prefixes.prefixes[0].mapping
        for row in batch.regions:
            self.assertEqual(mapping[row.offset:row.offset+len(row.encoded)], row.encoded)
            self.assertEqual((row.virtual_file_id, row.filename_table_index), (0, 1))
        self.assertEqual(batch.regions[0].counter_terms[0].reference_operator, "add")
        self.assertEqual(batch.regions[0].effective_range, (1, 2, 4, 4))
        self.assertEqual(batch.regions[1].kind, "skipped")
        self.assertEqual(batch.regions[1].counter_terms, ())
        described = value.describe()
        self.assertEqual(described["identity"], {"length": len(encoded), "sha256": hashlib.sha256(encoded).hexdigest()})
        self.assertEqual(described["mapping_framing"], "complete-supported-region-byte-profile")
        self.assertEqual(described["batches"][0]["regions"][0]["encoded"]["sha256"], hashlib.sha256(first).hexdigest())
        self.assertNotIn("private_marker", json.dumps(described))
        self.assertNotIn("file.rs", json.dumps(described))
        for field in ("expression_graph_validation", "expression_evaluation", "expansion_counter_resolution", "mcdc_graph_validation", "path_resolution"):
            self.assertEqual(described[field], "not-performed")
        for field in ("source_span_binding", "counter_profile_binding", "mcdc_bitmap_binding", "mapping_completeness", "complete_effects"):
            self.assertEqual(described[field], "not-established")
        self.assertEqual(described["eligibility"], "not-evaluated")
        described["batches"][0]["regions"].clear()
        self.assertEqual(len(value.describe()["batches"][0]["regions"]), 2)
        for owner, field in ((value, "batches"), (batch, "regions"), (batch.regions[0], "kind")):
            with self.assertRaises(dataclasses.FrozenInstanceError):
                setattr(owner, field, None)

    def test_literal_virtual_ids_and_unshifted_filename_indices_are_separate(self):
        table = filenames.wire((b"CWD", b"first", b"last"))
        # Map[1,2], zero expressions; virtual0 expands to virtual1. The region
        # kind word12 is (1<<3)|4, NOT a raw filename-table index.
        body = b"\x02\x01\x02\0"+b"\x01\x0c\x01\x01\0\x02"+b"\x01\x01\x03\x02\x01\x04"
        value = data.decode_mapping_regions(prefixes.fixture((body,), table))
        first, last = value.batches[0].regions
        self.assertEqual((first.virtual_file_id, first.filename_table_index, first.expanded_virtual_file_id), (0, 1, 1))
        self.assertEqual((last.virtual_file_id, last.filename_table_index), (1, 2))
        labels = value.prefixes.references.filenames.tables[0].labels
        self.assertEqual((labels[first.filename_table_index], labels[last.filename_table_index]), (b"first", b"last"))
        self.assertEqual(first.counter_terms, ())
        self.assertEqual(last.kind, "code")

    def test_all_supported_kinds_symbolic_counters_and_mcdc_fields(self):
        rows = (region(0), region(1), region(2), region(16), region(4),
                region(32, counters=(1, 3)),
                region(40, parameters=(2**32-1, 32767)),
                region(48, counters=(0, 1), parameters=(32767, 0, 32767)),
                region(1, coordinates=(0, 1, 0, (1 << 31)|3)))
        value = data.decode_mapping_regions(fixture((rows,), expressions=((0, 0),)))
        decoded = value.batches[0].regions
        self.assertEqual(tuple(row.kind for row in decoded), ("code", "code", "code", "skipped", "expansion", "branch", "mcdc-decision", "mcdc-branch", "code"))
        self.assertEqual(decoded[0].counter_terms[0].kind, "zero")
        self.assertEqual(decoded[2].counter_terms[0].reference_operator, "subtract")
        self.assertEqual(tuple(term.word for term in decoded[5].counter_terms), (1, 3))
        self.assertEqual(decoded[6].mcdc_raw, (2**32-1, 32767))
        self.assertEqual(decoded[6].mcdc_decoded, (2**32-1, 32767))
        self.assertEqual(decoded[7].mcdc_raw, (32767, 0, 32767))
        self.assertEqual(decoded[7].mcdc_decoded, (32766, -1, 32766))
        self.assertEqual(decoded[8].effective_kind, "gap")

    def test_zero_arrays_zero_regions_duplicate_records_and_line_base_resets(self):
        for tail, files, counts in ((b"", (), ()), (b"\0", (1,), (0,))):
            value = data.decode_mapping_regions(raw(tail, files=files))
            self.assertEqual(value.batches[0].subarray_counts, counts)
            self.assertEqual(value.batches[0].regions, ())
        tail = arrays(((region(coordinates=(10, 1, 0, 2)),), (region(coordinates=(1, 1, 0, 2)),)))
        body = prefixes.program((1, 1), tail=tail)
        value = data.decode_mapping_regions(prefixes.fixture((body, body)))
        self.assertEqual(tuple(batch.function_index for batch in value.batches), (0, 1))
        for batch in value.batches:
            self.assertEqual(tuple(row.effective_range[0] for row in batch.regions), (10, 1))
            self.assertEqual(tuple(row.virtual_file_id for row in batch.regions), (0, 1))
            self.assertEqual(tuple(row.filename_table_index for row in batch.regions), (1, 1))

    def test_complete_tail_consumption_and_no_inside_body_padding(self):
        self.refuse(raw(b""), "raw region integer encoding refused")
        for tail in (b"\0", b"tail-marker"):
            self.refuse(raw(tail, files=()), "raw region consumption differs")
        complete = arrays(((region(),),))
        for suffix in (b"\0", b"\xff", b"tail-marker"):
            self.refuse(raw(complete+suffix), "raw region consumption differs")

    def test_canonical_truncated_overflow_words_and_minimum_region_bytes(self):
        for tail in (b"\x80", b"\x80\0", b"\x80"*10+b"\0", b"\xff"*9+b"\x02",
                     b"\x01\x80\0\0\0\0\0", b"\x01\x01\x01\x01\0\x80",
                     b"\x01\x20\x01\x01\x01\0\x80"):
            self.refuse(raw(tail), "raw region integer encoding refused")
        self.refuse(raw(b"\x01\x01\0\0\0"), "raw region count exceeds encoded bytes")
        self.refuse(raw(filenames.var(2**64-1)), "raw region count exceeds bounds")
        self.refuse(fixture(((region(2**32),),)), "raw region unsigned32 field exceeds bounds")
        self.refuse(fixture(((region(2**64-1),),)), "raw region unsigned32 field exceeds bounds")

    def test_unknown_kinds_counter_and_expansion_domains(self):
        for word in (8, 24, 56):
            self.refuse(fixture(((region(word),),)), "raw region kind is unsupported")
        self.refuse(fixture(((region(12),),)), "raw region expansion index exceeds bounds")
        # Expansion virtual0 is legitimate data even though raw filename0 is
        # forbidden; no expansion-graph evaluation is performed.
        value = data.decode_mapping_regions(fixture(((region(4),),)))
        self.assertEqual(value.batches[0].regions[0].expanded_virtual_file_id, 0)
        self.refuse(fixture(((region(3),),)), "raw region counter term refused")
        self.refuse(fixture(((region(32, counters=(4, 0)),),)), "raw region counter term refused")
        self.refuse(fixture(((region(32, counters=(2**32, 0)),),)), "raw region unsigned32 field exceeds bounds")
        maximum = region(2**32-3, coordinates=(0, 1, 0, 2))
        value = data.decode_mapping_regions(fixture(((maximum,),)))
        self.assertEqual(value.batches[0].regions[0].counter_terms[0].reference, 2**30-1)

    def test_mcdc_raw_plus_one_domains_and_unbound_bitmap_fields(self):
        positive = region(48, counters=(0, 1), parameters=(1, 1, 0))
        row = data.decode_mapping_regions(fixture(((positive,),))).batches[0].regions[0]
        self.assertEqual(row.mcdc_decoded, (0, 0, -1))
        self.refuse(fixture(((region(48, counters=(0, 1), parameters=(0, 0, 0)),),)), "raw region MCDC condition is invalid")
        for parameters in ((32768, 0, 0), (1, 32768, 0), (1, 0, 32768)):
            self.refuse(fixture(((region(48, counters=(0, 1), parameters=parameters),),)), "raw region small field exceeds bounds")
        self.refuse(fixture(((region(40, parameters=(0, 32768)),),)), "raw region small field exceeds bounds")
        self.refuse(fixture(((region(40, parameters=(2**32, 0)),),)), "raw region unsigned32 field exceeds bounds")
        row = data.decode_mapping_regions(fixture(((region(40, parameters=(0, 0)),),))).batches[0].regions[0]
        self.assertEqual(row.mcdc_raw, (0, 0))

    def test_raw_and_derived_whole_line_gap_coordinates(self):
        rows = (region(0, coordinates=(0, 0, 0, 0)),
                region(0, coordinates=(1, 0, 0, 1 << 31)),
                region(1, coordinates=(0, 2, 0, (1 << 31)|5)),
                region(1, coordinates=(0, 1, 0, 2**32-1)))
        decoded = data.decode_mapping_regions(fixture((rows,))).batches[0].regions
        self.assertEqual(decoded[0].encoded_coordinates, (0, 0, 0, 0))
        self.assertEqual(decoded[0].effective_range, (0, 1, 0, 2**32-1))
        self.assertTrue(decoded[0].whole_line)
        self.assertFalse(decoded[0].gap)
        self.assertEqual(decoded[1].effective_range, (1, 1, 1, 2**32-1))
        self.assertTrue(decoded[1].whole_line)
        self.assertTrue(decoded[1].gap)
        self.assertEqual(decoded[2].effective_range, (1, 2, 1, 5))
        self.assertEqual(decoded[3].effective_range[-1], 2**31-1)
        self.refuse(fixture(((region(16, coordinates=(1, 1, 0, (1 << 31)|2)),),)), "raw region gap combination is unsupported")

    def test_uint32_coordinate_overflow_and_reversed_ranges(self):
        for index in range(4):
            coordinates = [1, 1, 0, 2]
            coordinates[index] = 2**32
            self.refuse(fixture(((region(coordinates=tuple(coordinates)),),)), "raw region unsigned32 field exceeds bounds")
        rows = (region(coordinates=(2**32-1, 1, 0, 2)), region(coordinates=(1, 1, 0, 2)))
        self.refuse(fixture((rows,)), "raw region line arithmetic exceeds bounds")
        self.refuse(fixture(((region(coordinates=(1, 1, 2**32-1, 2)),),)), "raw region line arithmetic exceeds bounds")
        self.refuse(fixture(((region(coordinates=(1, 3, 0, 2)),),)), "raw region range is reversed")
        value = data.decode_mapping_regions(fixture(((region(coordinates=(0, 2**32-1, 2**32-1, 1)),),)))
        self.assertEqual(value.batches[0].regions[0].effective_range, (0, 2**32-1, 2**32-1, 1))

    def test_closed_original_byte_prefix_admission_and_no_parser_knobs(self):
        encoded = fixture()
        for value in (None, True, "ELF", b"", bytearray(encoded), memoryview(encoded)):
            self.refuse(value, "raw region prefix admission refused")
        self.refuse(prefixes.fixture((b"",)), "raw region prefix admission refused")
        for key in ("parser", "backend", "source", "directory", "version", "max_regions"):
            with self.assertRaises(TypeError):
                data.decode_mapping_regions(encoded, **{key: object()})

    def test_actual_region_function_and_aggregate_caps_plus_one(self):
        single = region(coordinates=(1, 1, 0, 1))
        repeated = region(coordinates=(0, 1, 0, 1))
        group = (single,)+(repeated,)*4095
        body = prefixes.program((1,), tail=arrays((group,)))
        value = data.decode_mapping_regions(prefixes.fixture((body,)*4))
        self.assertEqual(sum(len(batch.regions) for batch in value.batches), 16384)
        self.refuse(fixture((group+(repeated,),)), "raw region count exceeds bounds")
        self.refuse(fixture((group, (single,))), "raw region function count exceeds bounds")
        extra = prefixes.program((1,), tail=arrays(((single,),)))
        self.refuse(prefixes.fixture((body,)*4+(extra,)), "raw region aggregate count exceeds bounds")

    def test_combined_real_prefix_region_and_4096_record_maxima(self):
        first = region(coordinates=(1, 1, 0, 1))
        repeated = region(coordinates=(0, 1, 0, 1))
        groups = ((first,)+(repeated,)*4095,)+((),)*255
        full = prefixes.program((1,)*256, ((0, 0),)*4096, arrays(groups))
        virtual = prefixes.program((1,)*256, tail=arrays(((),)*256))
        empty = prefixes.program()
        bodies = (full,)*4+(virtual,)*60+(empty,)*4032
        value = data.decode_mapping_regions(prefixes.fixture(bodies))
        self.assertEqual(len(value.batches), 4096)
        self.assertEqual(sum(len(batch.regions) for batch in value.batches), 16384)
        self.assertEqual(sum(len(row.virtual_files) for row in value.prefixes.prefixes), 16384)
        self.assertEqual(sum(len(row.expressions) for row in value.prefixes.prefixes), 16384)
        self.assertEqual(tuple(batch.function_index for batch in value.batches), tuple(range(4096)))
        self.assertEqual(value.batches[0].subarray_counts, (4096,)+(0,)*255)
        described = value.describe()
        self.assertEqual(sum(len(batch["regions"]) for batch in described["batches"]), 16384)
        self.assertLess(len(json.dumps(described)), 32*1024*1024)


if __name__ == "__main__":
    unittest.main()
