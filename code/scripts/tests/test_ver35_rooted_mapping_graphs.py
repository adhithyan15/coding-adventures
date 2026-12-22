"""Partial rooted data never substitutes for strict admission or eligibility."""

from __future__ import annotations

import dataclasses
import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_mapping_graphs as graphs
import test_ver35_mapping_prefixes as prefixes
import test_ver35_mapping_regions as regions
import ver35_mapping_graphs as strict_data
import ver35_rooted_mapping_graphs as data


def partial():
    # Three ORIGINAL IDs. e0 uses e1; e2 has no observed operator or region root.
    body = b"\x01\x01\x03\x01\x06\x05\0\x09\0"+b"\x01\x03\x01\x01\0\x02"
    return prefixes.fixture((body,))


class RootedMappingGraphTests(unittest.TestCase):
    def refuse(self, payload, message=None):
        with self.assertRaises(data.RootedGraphError) as error:
            data.project_rooted_mapping_graphs(payload)
        if message:
            self.assertEqual(str(error.exception), message)
        for private in ("private_marker", "/input", "file.rs"):
            self.assertNotIn(private, str(error.exception))

    def test_same_original_bytes_keep_strict_refusal_and_all_unknown_definitions(self):
        encoded = partial()
        with self.assertRaisesRegex(strict_data.MappingGraphError, "^raw expression operator is unresolved$"):
            strict_data.validate_mapping_graphs(encoded)
        value = data.project_rooted_mapping_graphs(encoded)
        graph = value.graphs[0]
        self.assertIs(value.regions.prefixes.references.filenames.envelopes.sections.payload, encoded)
        held = value.regions.prefixes.prefixes[0]
        self.assertEqual(tuple(tuple(term.word for term in pair) for pair in held.expressions), ((1, 6), (5, 0), (9, 0)))
        self.assertEqual(graph.expression_operators, ("add", "subtract", None))
        self.assertEqual(graph.expression_dependencies, ((1,), (), ()))
        self.assertEqual(graph.region_roots, (0,))
        self.assertEqual(graph.all_expression_order, (1, 2, 0))
        self.assertEqual(graph.rooted_expression_order, (1, 0))
        self.assertEqual(graph.unresolved_expression_ids, (2,))
        self.assertEqual(graph.unreachable_expression_ids, (2,))
        self.assertEqual(graph.reported_counter_ids, (0, 1, 2))
        self.assertEqual(graph.strict_disposition, "refused")
        self.assertEqual(graph.strict_refusal, "raw expression operator is unresolved")
        self.assertEqual(value.describe()["strict_all_definition_profile"], "refused")
        self.assertEqual(value.describe()["status"], "partial-data-only")

    def test_observed_unreachable_definitions_remain_in_original_id_space(self):
        expressions = ((0, 0), (10, 0), (1, 0))
        encoded = regions.fixture(((regions.region(2),),), expressions=expressions)
        graph = data.project_rooted_mapping_graphs(encoded).graphs[0]
        self.assertEqual(graph.expression_operators, ("subtract", None, "subtract"))
        self.assertEqual(graph.unresolved_expression_ids, (1,))
        self.assertEqual(graph.unreachable_expression_ids, (1, 2))
        self.assertEqual(graph.expression_dependencies, ((), (2,), ()))
        self.assertEqual(graph.rooted_expression_order, (0,))

    def test_no_serialized_expression_roots_preserve_unknowns_and_refusal(self):
        value = data.project_rooted_mapping_graphs(regions.fixture(expressions=((0, 0),)))
        graph = value.graphs[0]
        self.assertEqual(graph.expression_operators, (None,))
        self.assertEqual(graph.region_roots, ())
        self.assertEqual(graph.rooted_expression_order, ())
        self.assertEqual(graph.all_expression_order, (0,))
        self.assertEqual(graph.unreachable_expression_ids, (0,))
        self.assertEqual(graph.strict_disposition, "refused")
        self.assertEqual(value.describe()["eligibility"], "not-evaluated")

    def test_inactive_origin_operator_conflicts_are_not_hidden(self):
        # Unreachable e1 says add-e0; the region says subtract-e0. ALL serialized
        # observations must agree even though e1 is not in the region closure.
        encoded = regions.fixture(((regions.region(2),),), expressions=((0, 0), (3, 0)))
        self.refuse(encoded, "rooted expression operator agreement differs")

    def test_inactive_and_reachable_cycles_refuse_for_the_full_graph(self):
        for expressions in (((0, 0), (6, 0)), ((2, 0),), ((7, 0), (2, 0))):
            self.refuse(regions.fixture(((regions.region(2),),), expressions=expressions), "rooted expression dependency cycle")

    def test_owned_closure_guard_refuses_an_unresolved_reachable_model(self):
        # This defensive primitive control does not claim contradictory raw
        # bytes can bypass the earlier complete term decoder.
        with self.assertRaisesRegex(data.RootedGraphError, "^rooted expression operator is unresolved$"):
            data._closure(((),), (0,), (None,))

    def test_duplicate_dependencies_and_rooted_orders_do_not_rebase_ids(self):
        expressions = ((1, 0), (10, 10), (5, 0))
        encoded = regions.fixture(((regions.region(7),),), expressions=expressions)
        graph = data.project_rooted_mapping_graphs(encoded).graphs[0]
        self.assertEqual(graph.expression_operators, (None, "add", "subtract"))
        self.assertEqual(graph.expression_dependencies, ((), (2, 2), ()))
        self.assertEqual(graph.all_expression_order, (0, 2, 1))
        self.assertEqual(graph.rooted_expression_order, (2, 1))
        self.assertEqual(graph.region_roots, (1,))
        self.assertEqual(graph.unresolved_expression_ids, (0,))

    def test_fully_observed_strict_structure_still_returns_partial_unqualified_data(self):
        encoded = regions.fixture(((regions.region(2),),), expressions=((1, 0),))
        self.assertEqual(strict_data.validate_mapping_graphs(encoded).graphs[0].expression_operators, ("subtract",))
        value = data.project_rooted_mapping_graphs(encoded)
        graph = value.graphs[0]
        self.assertEqual(graph.strict_disposition, "data-admitted")
        self.assertIsNone(graph.strict_refusal)
        self.assertEqual(value.describe()["strict_all_definition_profile"], "data-admitted")
        self.assertEqual(value.describe()["status"], "partial-data-only")
        self.assertEqual(value.describe()["eligibility"], "not-evaluated")

    def test_expansion_checks_and_distinct_virtual_nodes_remain_unchanged(self):
        encoded = regions.fixture(((regions.region(12),), (regions.region(),)))
        graph = data.project_rooted_mapping_graphs(encoded).graphs[0]
        self.assertEqual(graph.expansion_links, ((0, 0, 1),))
        self.assertEqual(graph.file_order, (1, 0))
        self.refuse(regions.fixture(((regions.region(20),), (regions.region(20),), (regions.region(),))),
                    "raw expansion target is repeated")
        self.refuse(regions.fixture(((regions.region(12),), ())), "raw expansion target has no region")
        self.refuse(regions.fixture(((regions.region(4),),)), "raw expansion dependency cycle")

    def test_sparse_maximum_counter_id_is_preserved_even_in_unknown_definition(self):
        encoded = regions.fixture(((regions.region(0),),), expressions=((2**32-3, 0),))
        graph = data.project_rooted_mapping_graphs(encoded).graphs[0]
        self.assertEqual(graph.reported_counter_ids, (2**30-1,))
        self.assertEqual(graph.expression_operators, (None,))
        self.assertEqual(graph.rooted_expression_order, ())
        self.assertEqual(graph.strict_disposition, "refused")

    def test_4096_definitions_include_4095_rooted_chain_nodes_and_one_unknown(self):
        expressions = graphs.chain(4095)+((1, 0),)
        encoded = regions.fixture(((regions.region(2),),), expressions=expressions)
        graph = data.project_rooted_mapping_graphs(encoded).graphs[0]
        self.assertEqual(len(graph.expression_operators), 4096)
        self.assertIsNone(graph.expression_operators[4095])
        self.assertEqual(graph.unresolved_expression_ids, (4095,))
        self.assertEqual(graph.rooted_expression_order, tuple(range(4094, -1, -1)))
        self.assertEqual(len(graph.all_expression_order), 4096)

    def test_actual_256_file_chain_with_unknown_expression_stays_partial(self):
        groups = tuple((regions.region(((index+1) << 3)|4),) if index < 255 else (regions.region(),)
                       for index in range(256))
        graph = data.project_rooted_mapping_graphs(regions.fixture(groups, expressions=((0, 0),))).graphs[0]
        self.assertEqual(graph.file_order, tuple(range(255, -1, -1)))
        self.assertEqual(len(graph.expansion_links), 255)
        self.assertEqual(graph.expression_operators, (None,))
        self.assertEqual(graph.strict_disposition, "refused")

    def test_duplicate_raw_contexts_keep_their_own_strict_dispositions(self):
        incomplete = prefixes.program((1,), ((0, 0),), regions.arrays(((regions.region(),),)))
        complete = prefixes.program((1,), ((0, 0),), regions.arrays(((regions.region(2),),)))
        value = data.project_rooted_mapping_graphs(prefixes.fixture((incomplete, complete)))
        self.assertEqual(tuple(graph.function_index for graph in value.graphs), (0, 1))
        self.assertEqual(tuple(graph.strict_disposition for graph in value.graphs), ("refused", "data-admitted"))
        self.assertEqual(tuple(graph.expression_operators for graph in value.graphs), ((None,), ("subtract",)))

    def test_original_private_frozen_fresh_and_explicit_unknown_fields(self):
        encoded = partial()
        value = data.project_rooted_mapping_graphs(encoded)
        described = value.describe()
        self.assertEqual(described["scope"], "serialized-region-rooted-symbolic-data")
        for field in ("expression_evaluation", "expansion_counter_resolution", "mcdc_graph_validation", "semantic_function_selection", "path_resolution"):
            self.assertEqual(described[field], "not-performed")
        for field in ("unresolved_definition_roles", "counter_profile_binding", "source_span_binding", "complete_effects", "mapping_completeness"):
            self.assertEqual(described[field], "not-established")
        self.assertEqual(described["eligibility"], "not-evaluated")
        self.assertNotIn("private_marker", json.dumps(described))
        self.assertNotIn("file.rs", json.dumps(described))
        described["graphs"][0]["expression_operators"][2] = "invented"
        described["graphs"][0]["unresolved_expression_ids"].clear()
        fresh = value.describe()
        self.assertIsNone(fresh["graphs"][0]["expression_operators"][2])
        self.assertEqual(fresh["graphs"][0]["unresolved_expression_ids"], [2])
        for owner, field in ((value, "graphs"), (value.graphs[0], "expression_operators")):
            with self.assertRaises(dataclasses.FrozenInstanceError):
                setattr(owner, field, None)

    def test_closed_original_byte_api_grants_no_roots_evaluator_or_limit_options(self):
        encoded = partial()
        for value in (None, True, "ELF", b"", bytearray(encoded), memoryview(encoded)):
            self.refuse(value, "rooted graph region admission refused")
        for key in ("roots", "ignore_unused", "parser", "backend", "source", "counter_provider", "evaluate", "max_nodes"):
            with self.assertRaises(TypeError):
                data.project_rooted_mapping_graphs(encoded, **{key: object()})

    def test_combined_actual_record_expression_region_and_virtual_maxima(self):
        first = regions.region(2, coordinates=(1, 1, 0, 1))
        repeat = regions.region(2, coordinates=(0, 1, 0, 1))
        groups = ((first,)+(repeat,)*4095,)+((),)*255
        full = prefixes.program((1,)*256, graphs.chain(4095)+((1, 0),), regions.arrays(groups))
        virtual = prefixes.program((1,)*256, tail=regions.arrays(((),)*256))
        empty = prefixes.program()
        value = data.project_rooted_mapping_graphs(prefixes.fixture((full,)*4+(virtual,)*60+(empty,)*4032))
        self.assertEqual(len(value.graphs), 4096)
        self.assertEqual(sum(len(graph.expression_operators) for graph in value.graphs), 16384)
        self.assertEqual(sum(len(graph.rooted_expression_order) for graph in value.graphs), 4*4095)
        self.assertEqual(sum(len(graph.unresolved_expression_ids) for graph in value.graphs), 4)
        self.assertEqual(sum(len(graph.file_order) for graph in value.graphs), 16384)
        self.assertEqual(sum(len(batch.regions) for batch in value.regions.batches), 16384)
        self.assertEqual(tuple(graph.function_index for graph in value.graphs), tuple(range(4096)))
        described = value.describe()
        self.assertEqual(described["strict_all_definition_profile"], "refused")
        self.assertLess(len(json.dumps(described)), 8*1024*1024)


if __name__ == "__main__":
    unittest.main()
