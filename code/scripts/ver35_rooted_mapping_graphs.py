"""Partial rooted data preserves every unknown and the strict checker result.

All definitions/IDs/words remain in the original region view. Unknown operators
stay None outside the serialized-region closure; no default or value appears.
The full graph must remain acyclic and ALL observed operator tags must agree.
VER35eg. This explicit data API never replaces strict admission or eligibility.
"""

from __future__ import annotations

from dataclasses import dataclass

import ver35_coverage_envelopes as envelope_data
import ver35_mapping_graphs as strict_data
import ver35_mapping_regions as region_data


class RootedGraphError(Exception):
    """Fixed refusal without source labels, input IDs, paths or digests."""


def _closure(dependencies, roots, operators):
    try:
        all_order = strict_data._order(dependencies, "rooted expression dependency cycle")
    except strict_data.MappingGraphError as error:
        raise RootedGraphError(str(error)) from None
    seen, pending = [False]*len(dependencies), list(roots)
    while pending:
        index = pending.pop()
        if seen[index]:
            continue
        seen[index] = True
        pending.extend(dependencies[index])
    if any(present and operators[index] is None for index, present in enumerate(seen)):
        raise RootedGraphError("rooted expression operator is unresolved")
    return (all_order, tuple(index for index in all_order if seen[index]),
            tuple(index for index, present in enumerate(seen) if not present))


@dataclass(frozen=True)
class RootedFunctionGraphs:
    function_index: int
    expression_operators: tuple[str | None, ...]
    expression_dependencies: tuple[tuple[int, ...], ...]
    region_roots: tuple[int, ...]
    all_expression_order: tuple[int, ...]
    rooted_expression_order: tuple[int, ...]
    unresolved_expression_ids: tuple[int, ...]
    unreachable_expression_ids: tuple[int, ...]
    reported_counter_ids: tuple[int, ...]
    expansion_links: tuple[tuple[int, int, int], ...]
    file_order: tuple[int, ...]
    strict_disposition: str
    strict_refusal: str | None


def _project(prefix, batch):
    operators = [None]*len(prefix.expressions)
    counters, roots = {}, set()
    dependencies = tuple(tuple(term.reference for term in pair if term.kind == "expression") for pair in prefix.expressions)

    def observe(term, region_root):
        if term.kind == "counter":
            counters.setdefault(term.reference, None)
        elif term.kind == "expression":
            previous = operators[term.reference]
            if previous is None:
                operators[term.reference] = term.reference_operator
            elif previous != term.reference_operator:
                raise RootedGraphError("rooted expression operator agreement differs")
            if region_root:
                roots.add(term.reference)

    # Even inactive operands contribute constraints; projecting a root closure
    # is not permission to hide contradictory observations elsewhere.
    for pair in prefix.expressions:
        for term in pair:
            observe(term, False)
    for row in batch.regions:
        for term in row.counter_terms:
            observe(term, True)
    region_roots = tuple(index for index in range(len(operators)) if index in roots)
    all_order, rooted_order, unreachable = _closure(dependencies, region_roots, operators)
    try:
        links, files = strict_data._expansions(prefix, batch)
    except strict_data.MappingGraphError as error:
        raise RootedGraphError(str(error)) from None
    try:
        strict_data._expressions(prefix, batch)
        disposition, refusal = "data-admitted", None
    except strict_data.MappingGraphError as error:
        disposition, refusal = "refused", str(error)
    return RootedFunctionGraphs(batch.function_index, tuple(operators), dependencies, region_roots,
                                all_order, rooted_order, tuple(index for index, operator in enumerate(operators) if operator is None),
                                unreachable, tuple(counters), links, files, disposition, refusal)


@dataclass(frozen=True)
class RootedMappingGraphs:
    regions: region_data.MappingRegions
    graphs: tuple[RootedFunctionGraphs, ...]

    def describe(self):
        return {"profile": "ver35-llvm7-rooted-symbolic-data-v1", "status": "partial-data-only", "raw_version_word": 6,
                "scope": "serialized-region-rooted-symbolic-data",
                "identity": envelope_data._identity(self.regions.prefixes.references.filenames.envelopes.sections.payload),
                "strict_all_definition_profile": "refused" if any(graph.strict_disposition == "refused" for graph in self.graphs) else "data-admitted",
                "expression_graph_validation": "full-acyclic-observed-operators-consistent",
                "root_closure_validation": "serialized-region-roots-observed-operators", "counter_id_scope": "all-reported-symbolic-references-only",
                "graphs": [{"function_index": graph.function_index, "expression_operators": list(graph.expression_operators),
                            "expression_dependencies": [list(children) for children in graph.expression_dependencies],
                            "region_roots": list(graph.region_roots), "all_expression_order": list(graph.all_expression_order),
                            "rooted_expression_order": list(graph.rooted_expression_order),
                            "unresolved_expression_ids": list(graph.unresolved_expression_ids),
                            "unreachable_expression_ids": list(graph.unreachable_expression_ids),
                            "reported_counter_ids": list(graph.reported_counter_ids),
                            "expansion_links": [{"region_index": index, "source_virtual_id": source, "target_virtual_id": target}
                                                for index, source, target in graph.expansion_links],
                            "file_order": list(graph.file_order), "strict_disposition": graph.strict_disposition,
                            "strict_refusal": graph.strict_refusal} for graph in self.graphs],
                "expression_evaluation": "not-performed", "expansion_counter_resolution": "not-performed", "mcdc_graph_validation": "not-performed",
                "semantic_function_selection": "not-performed", "path_resolution": "not-performed", "unresolved_definition_roles": "not-established",
                "source_span_binding": "not-established", "counter_profile_binding": "not-established", "mcdc_bitmap_binding": "not-established",
                "mapping_completeness": "not-established", "function_universe": "not-established", "instruction_universe": "not-established",
                "source_native_binding": "not-established", "complete_effects": "not-established", "origin": "not-authenticated",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def project_rooted_mapping_graphs(payload):
    try:
        regions = region_data.decode_mapping_regions(payload)
    except region_data.MappingRegionError:
        raise RootedGraphError("rooted graph region admission refused") from None
    graphs = tuple(_project(prefix, batch) for prefix, batch in zip(regions.prefixes.prefixes, regions.batches, strict=True))
    return RootedMappingGraphs(regions, graphs)
