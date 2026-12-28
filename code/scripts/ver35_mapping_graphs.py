"""Validate bounded symbolic structure without values or recursive evaluation.

An expression's operator comes from tags on REFERENCES to it, not from its
operands. Virtual files remain distinct even when their raw filenames agree.
Counter IDs are sparse observations; their largest value sizes no array.
VER35ee. Structural agreement supplies no source/profile/origin/effect proof.
"""

from __future__ import annotations

from collections import deque
from dataclasses import dataclass

import ver35_coverage_envelopes as envelope_data
import ver35_mapping_regions as region_data


class MappingGraphError(Exception):
    """Fixed refusal without input IDs, words, names, paths or digests."""


def _order(dependencies, refusal):
    # Counts and reverse edges, not recursive DFS or path enumeration. Count
    # duplicate operand edges twice and discharge both when their child emits.
    waiting = [len(children) for children in dependencies]
    users = [[] for _ in dependencies]
    for parent, children in enumerate(dependencies):
        for child in children:
            users[child].append(parent)
    ready = deque(index for index, count in enumerate(waiting) if count == 0)
    order = []
    while ready:
        child = ready.popleft()
        order.append(child)
        for parent in users[child]:
            waiting[parent] -= 1
            if waiting[parent] == 0:
                ready.append(parent)
    if len(order) != len(dependencies):
        raise MappingGraphError(refusal)
    return tuple(order)


def _expressions(prefix, batch):
    operators = [None]*len(prefix.expressions)
    counters, roots = {}, set()
    dependencies = tuple(tuple(term.reference for term in pair if term.kind == "expression") for pair in prefix.expressions)

    def observe(term, region_root):
        if term.kind == "counter":
            # Dictionary population is bounded by admitted terms, not maxID.
            counters.setdefault(term.reference, None)
        elif term.kind == "expression":
            previous = operators[term.reference]
            if previous is None:
                operators[term.reference] = term.reference_operator
            elif previous != term.reference_operator:
                raise MappingGraphError("raw expression operator agreement differs")
            if region_root:
                roots.add(term.reference)

    for pair in prefix.expressions:
        for term in pair:
            observe(term, False)
    for row in batch.regions:
        for term in row.counter_terms:
            observe(term, True)
    if any(operator is None for operator in operators):
        raise MappingGraphError("raw expression operator is unresolved")
    seen, pending = [False]*len(operators), list(roots)
    while pending:
        index = pending.pop()
        if seen[index]:
            continue
        seen[index] = True
        pending.extend(dependencies[index])
    if not all(seen):
        raise MappingGraphError("raw expression definition is unreachable")
    order = _order(dependencies, "raw expression dependency cycle")
    return tuple(operators), dependencies, order, tuple(counters)


def _expansions(prefix, batch):
    dependencies = [[] for _ in prefix.virtual_files]
    targets, links = set(), []
    for index, row in enumerate(batch.regions):
        target = row.expanded_virtual_file_id
        if target is None:
            continue
        if target in targets:
            raise MappingGraphError("raw expansion target is repeated")
        if batch.subarray_counts[target] == 0:
            raise MappingGraphError("raw expansion target has no region")
        targets.add(target)
        dependencies[row.virtual_file_id].append(target)
        links.append((index, row.virtual_file_id, target))
    return tuple(links), _order(dependencies, "raw expansion dependency cycle")


@dataclass(frozen=True)
class FunctionGraphs:
    function_index: int
    expression_operators: tuple[str, ...]
    expression_dependencies: tuple[tuple[int, ...], ...]
    expression_order: tuple[int, ...]
    reported_counter_ids: tuple[int, ...]
    expansion_links: tuple[tuple[int, int, int], ...]
    file_order: tuple[int, ...]


@dataclass(frozen=True)
class MappingGraphs:
    regions: region_data.MappingRegions
    graphs: tuple[FunctionGraphs, ...]

    def describe(self):
        return {"profile": "ver35-llvm7-symbolic-graph-data-v1", "status": "data-only", "raw_version_word": 6,
                "scope": "symbolic-structure-only",
                "identity": envelope_data._identity(self.regions.prefixes.references.filenames.envelopes.sections.payload),
                "expression_graph_validation": "consistent-reachable-acyclic", "expansion_graph_validation": "unique-nonempty-targets-acyclic",
                "counter_id_scope": "reported-symbolic-references-only",
                "graphs": [{"function_index": graph.function_index, "expression_operators": list(graph.expression_operators),
                            "expression_dependencies": [list(children) for children in graph.expression_dependencies],
                            "expression_order": list(graph.expression_order), "reported_counter_ids": list(graph.reported_counter_ids),
                            "expansion_links": [{"region_index": index, "source_virtual_id": source, "target_virtual_id": target}
                                                for index, source, target in graph.expansion_links],
                            "file_order": list(graph.file_order)} for graph in self.graphs],
                "expression_evaluation": "not-performed", "expansion_counter_resolution": "not-performed", "mcdc_graph_validation": "not-performed",
                "semantic_function_selection": "not-performed", "path_resolution": "not-performed", "source_span_binding": "not-established",
                "counter_profile_binding": "not-established", "mcdc_bitmap_binding": "not-established", "mapping_completeness": "not-established",
                "function_universe": "not-established", "instruction_universe": "not-established", "source_native_binding": "not-established",
                "complete_effects": "not-established", "origin": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def validate_mapping_graphs(payload):
    try:
        regions = region_data.decode_mapping_regions(payload)
    except region_data.MappingRegionError:
        raise MappingGraphError("raw graph region admission refused") from None
    graphs = []
    for prefix, batch in zip(regions.prefixes.prefixes, regions.batches, strict=True):
        operators, dependencies, order, counters = _expressions(prefix, batch)
        links, files = _expansions(prefix, batch)
        graphs.append(FunctionGraphs(batch.function_index, operators, dependencies, order, counters, links, files))
    return MappingGraphs(regions, tuple(graphs))
