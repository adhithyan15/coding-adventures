"""Structural DAG validation supplies no counter values or source authority."""

from __future__ import annotations

import dataclasses
import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_mapping_prefixes as prefixes
import test_ver35_mapping_regions as regions
import ver35_mapping_graphs as data


def chain(count):
    return tuple((1, ((index+1) << 2)|2 if index+1 < count else 0) for index in range(count))


class MappingGraphTests(unittest.TestCase):
    def refuse(self, payload, message=None):
        with self.assertRaises(data.MappingGraphError) as error:
            data.validate_mapping_graphs(payload)
        if message:
            self.assertEqual(str(error.exception), message)
        for private in ("private_marker", "/input", "file.rs"):
            self.assertNotIn(private, str(error.exception))

    def test_literal_operator_targets_dependency_order_and_sparse_counter_scope(self):
        # Files[raw1]; e0=(counter0,subtract e1),e1=(counter1,zero).
        # The REGION add-e0 tag sets e0's operator; its operand tag sets e1's.
        body = b"\x01\x01\x02\x01\x06\x05\0"+b"\x01\x03\x01\x01\0\x02"
        value = data.validate_mapping_graphs(prefixes.fixture((body,)))
        graph = value.graphs[0]
        self.assertEqual(graph.expression_operators, ("add", "subtract"))
        self.assertEqual(graph.expression_dependencies, ((1,), ()))
        self.assertEqual(graph.expression_order, (1, 0))
        self.assertEqual(graph.reported_counter_ids, (0, 1))
        self.assertEqual(graph.file_order, (0,))
        self.assertEqual(graph.expansion_links, ())
        self.assertEqual(value.describe()["counter_id_scope"], "reported-symbolic-references-only")

    def test_duplicate_operand_edges_do_not_create_false_cycles(self):
        expressions = ((6, 6), (1, 0))
        encoded = regions.fixture(((regions.region(3),),), expressions=expressions)
        graph = data.validate_mapping_graphs(encoded).graphs[0]
        self.assertEqual(graph.expression_dependencies, ((1, 1), ()))
        self.assertEqual(graph.expression_order, (1, 0))
        self.assertEqual(graph.expression_operators, ("add", "subtract"))

    def test_conflicting_missing_and_unreachable_expression_operators_refuse(self):
        rows = (regions.region(2), regions.region(3))
        self.refuse(regions.fixture((rows,), expressions=((0, 0),)), "raw expression operator agreement differs")
        self.refuse(regions.fixture(expressions=((0, 0),)), "raw expression operator is unresolved")
        # e1 observes its own operator but is not reachable from region-root e0.
        self.refuse(regions.fixture(((regions.region(2),),), expressions=((0, 0), (6, 0))),
                    "raw expression definition is unreachable")

    def test_self_and_multi_node_expression_cycles_refuse_without_recursion(self):
        self.refuse(regions.fixture(((regions.region(2),),), expressions=((2, 0),)), "raw expression dependency cycle")
        self.refuse(regions.fixture(((regions.region(2),),), expressions=((7, 0), (2, 0))), "raw expression dependency cycle")

    def test_actual_4096_deep_forward_expression_chain_without_limit_changes(self):
        encoded = regions.fixture(((regions.region(2),),), expressions=chain(4096))
        graph = data.validate_mapping_graphs(encoded).graphs[0]
        self.assertEqual(len(graph.expression_operators), 4096)
        self.assertEqual(graph.expression_operators, ("subtract",)*4096)
        self.assertEqual(graph.expression_order, tuple(range(4095, -1, -1)))
        self.assertEqual(graph.reported_counter_ids, (0,))

    def test_sparse_maximum_counter_id_and_zero_counter_use_no_dense_extent(self):
        maximum = 2**30-1
        encoded = regions.fixture(((regions.region(2**32-3),),))
        graph = data.validate_mapping_graphs(encoded).graphs[0]
        self.assertEqual(graph.reported_counter_ids, (maximum,))
        self.assertEqual(len(graph.reported_counter_ids), 1)
        graph = data.validate_mapping_graphs(regions.fixture(((regions.region(0),),))).graphs[0]
        self.assertEqual(graph.reported_counter_ids, ())
        self.assertEqual(graph.expression_operators, ())

    def test_literal_virtual_expansion_edges_do_not_collapse_repeated_filenames(self):
        # Both virtual positions select raw filename1. They remain DISTINCT
        # nodes: virtual0→virtual1 is not a self-cycle on their shared label.
        body = b"\x02\x01\x01\0"+b"\x01\x0c\x01\x01\0\x02"+b"\x01\x01\x01\x01\0\x02"
        graph = data.validate_mapping_graphs(prefixes.fixture((body,))).graphs[0]
        self.assertEqual(graph.expansion_links, ((0, 0, 1),))
        self.assertEqual(graph.file_order, (1, 0))

    def test_duplicate_empty_and_cyclic_expansion_targets_refuse(self):
        self.refuse(regions.fixture(((regions.region(20),), (regions.region(20),), (regions.region(),))),
                    "raw expansion target is repeated")
        self.refuse(regions.fixture(((regions.region(12),), ())), "raw expansion target has no region")
        self.refuse(regions.fixture(((regions.region(4),),)), "raw expansion dependency cycle")
        self.refuse(regions.fixture(((regions.region(12),), (regions.region(4),))), "raw expansion dependency cycle")

    def test_actual_256_virtual_file_expansion_chain_is_dependency_first(self):
        groups = tuple((regions.region(((index+1) << 3)|4),) if index < 255 else (regions.region(),)
                       for index in range(256))
        graph = data.validate_mapping_graphs(regions.fixture(groups)).graphs[0]
        self.assertEqual(len(graph.expansion_links), 255)
        self.assertEqual(graph.file_order, tuple(range(255, -1, -1)))

    def test_raw_function_contexts_stay_independent_and_empty_graphs_are_data(self):
        add = prefixes.program((1,), ((0, 0),), regions.arrays(((regions.region(3),),)))
        subtract = prefixes.program((1,), ((0, 0),), regions.arrays(((regions.region(2),),)))
        value = data.validate_mapping_graphs(prefixes.fixture((add, subtract)))
        self.assertEqual(tuple(graph.function_index for graph in value.graphs), (0, 1))
        self.assertEqual(tuple(graph.expression_operators for graph in value.graphs), (("add",), ("subtract",)))
        graph = data.validate_mapping_graphs(regions.fixture((), files=())).graphs[0]
        self.assertEqual(graph.expression_order, ())
        self.assertEqual(graph.file_order, ())

    def test_original_private_frozen_fresh_graphs_and_no_evaluation_claims(self):
        encoded = regions.fixture(((regions.region(2),),), expressions=((0, 0),))
        value = data.validate_mapping_graphs(encoded)
        self.assertIs(value.regions.prefixes.references.filenames.envelopes.sections.payload, encoded)
        described = value.describe()
        self.assertEqual(described["scope"], "symbolic-structure-only")
        self.assertEqual(described["expression_graph_validation"], "consistent-reachable-acyclic")
        self.assertEqual(described["expansion_graph_validation"], "unique-nonempty-targets-acyclic")
        for field in ("expression_evaluation", "expansion_counter_resolution", "mcdc_graph_validation", "semantic_function_selection", "path_resolution"):
            self.assertEqual(described[field], "not-performed")
        for field in ("counter_profile_binding", "source_span_binding", "complete_effects", "mapping_completeness"):
            self.assertEqual(described[field], "not-established")
        self.assertEqual(described["eligibility"], "not-evaluated")
        self.assertNotIn("private_marker", json.dumps(described))
        self.assertNotIn("file.rs", json.dumps(described))
        described["graphs"][0]["expression_dependencies"][0].append(99)
        described["graphs"][0]["expression_order"].clear()
        self.assertEqual(value.describe()["graphs"][0]["expression_dependencies"], [[]])
        self.assertEqual(value.describe()["graphs"][0]["expression_order"], [0])
        for owner, field in ((value, "graphs"), (value.graphs[0], "expression_order")):
            with self.assertRaises(dataclasses.FrozenInstanceError):
                setattr(owner, field, None)

    def test_closed_original_region_admission_and_no_evaluator_or_limit_options(self):
        encoded = regions.fixture()
        for value in (None, True, "ELF", b"", bytearray(encoded), memoryview(encoded)):
            self.refuse(value, "raw graph region admission refused")
        self.refuse(prefixes.fixture((b"",)), "raw graph region admission refused")
        for key in ("parser", "backend", "source", "counter_provider", "evaluate", "max_nodes"):
            with self.assertRaises(TypeError):
                data.validate_mapping_graphs(encoded, **{key: object()})

    def test_combined_actual_record_expression_region_and_virtual_maxima(self):
        first = regions.region(2, coordinates=(1, 1, 0, 1))
        repeat = regions.region(2, coordinates=(0, 1, 0, 1))
        groups = ((first,)+(repeat,)*4095,)+((),)*255
        full = prefixes.program((1,)*256, chain(4096), regions.arrays(groups))
        virtual = prefixes.program((1,)*256, tail=regions.arrays(((),)*256))
        empty = prefixes.program()
        value = data.validate_mapping_graphs(prefixes.fixture((full,)*4+(virtual,)*60+(empty,)*4032))
        self.assertEqual(len(value.graphs), 4096)
        self.assertEqual(sum(len(graph.expression_operators) for graph in value.graphs), 16384)
        self.assertEqual(sum(len(graph.file_order) for graph in value.graphs), 16384)
        self.assertEqual(sum(len(batch.regions) for batch in value.regions.batches), 16384)
        self.assertEqual(value.graphs[0].expression_order, tuple(range(4095, -1, -1)))
        self.assertEqual(tuple(graph.function_index for graph in value.graphs), tuple(range(4096)))
        described = value.describe()
        self.assertEqual(len(described["graphs"]), 4096)
        self.assertLess(len(json.dumps(described)), 8*1024*1024)


if __name__ == "__main__":
    unittest.main()
