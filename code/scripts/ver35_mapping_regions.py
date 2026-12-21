"""Complete supported region framing still leaves graphs/source/effects unknown.

Virtual file IDs index the prefix map; that map contains ORIGINAL filename
table indices, with CWD0 refused earlier. Never shift either index space.
Two bounded linear passes validate all fields/ledgers before region objects.
VER35ed. No recursive counter, expansion or MCDC graph interpretation.
"""

from __future__ import annotations

from dataclasses import dataclass

import ver35_coverage_envelopes as envelope_data
import ver35_mapping_prefixes as prefix_data

MAX_REGIONS, MAX_TOTAL_REGIONS = 4096, 16384
UINT32_MAX, GAP_BIT = 2**32-1, 1 << 31


class MappingRegionError(Exception):
    """Fixed refusal without paths, labels, input words, hashes or counts."""


def _u32(reader):
    value = reader.uint()
    if value > UINT32_MAX:
        raise MappingRegionError("raw region unsigned32 field exceeds bounds")
    return value


def _small(reader):
    value = reader.uint()
    if value > 32767:
        raise MappingRegionError("raw region small field exceeds bounds")
    return value


def _counter(word, expressions):
    try:
        prefix_data._check_word(word, expressions)
    except prefix_data.MappingPrefixError:
        raise MappingRegionError("raw region counter term refused") from None
    return word


@dataclass(frozen=True)
class RegionData:
    offset: int
    encoded: bytes
    virtual_file_id: int
    filename_table_index: int
    word: int
    kind: str
    effective_kind: str
    counter_terms: tuple[prefix_data.CounterTerm, ...]
    expanded_virtual_file_id: int | None
    mcdc_raw: tuple[int, ...]
    mcdc_decoded: tuple[int, ...]
    encoded_coordinates: tuple[int, int, int, int]
    effective_range: tuple[int, int, int, int]
    whole_line: bool
    gap: bool


def _region(reader, prefix, virtual_id, previous_line, collect):
    begin = reader.offset
    word = _u32(reader)
    words, parameters, decoded_parameters, expanded = (), (), (), None
    if word & 3:
        kind = "code"
        words = (_counter(word, len(prefix.expressions)),)
    elif word & 4:
        kind, expanded = "expansion", word >> 3
        if expanded >= len(prefix.virtual_files):
            raise MappingRegionError("raw region expansion index exceeds bounds")
    else:
        tag = word >> 3
        if tag == 0:
            kind, words = "code", (0,)
        elif tag == 2:
            kind = "skipped"
        elif tag in (4, 6):
            kind = "branch" if tag == 4 else "mcdc-branch"
            words = tuple(_counter(_u32(reader), len(prefix.expressions)) for _ in range(2))
            if tag == 6:
                parameters = tuple(_small(reader) for _ in range(3))
                if parameters[0] == 0:
                    raise MappingRegionError("raw region MCDC condition is invalid")
                decoded_parameters = tuple(value-1 for value in parameters)
        elif tag == 5:
            kind = "mcdc-decision"
            parameters = (_u32(reader), _small(reader))
            decoded_parameters = parameters
        else:
            raise MappingRegionError("raw region kind is unsupported")
    coordinates = tuple(_u32(reader) for _ in range(4))
    delta, column_start, lines, column_end_word = coordinates
    line_start = previous_line+delta
    line_end = line_start+lines
    if line_start > UINT32_MAX or line_end > UINT32_MAX:
        raise MappingRegionError("raw region line arithmetic exceeds bounds")
    gap = bool(column_end_word & GAP_BIT)
    if gap and kind != "code":
        raise MappingRegionError("raw region gap combination is unsupported")
    column_end = column_end_word & ~GAP_BIT
    whole_line = column_start == 0 and column_end == 0
    effective_start = 1 if whole_line else column_start
    effective_end = UINT32_MAX if whole_line else column_end
    if (line_start, effective_start) > (line_end, effective_end):
        raise MappingRegionError("raw region range is reversed")
    row = None
    if collect:
        row = RegionData(len(prefix.prefix)+begin, reader.payload[begin:reader.offset], virtual_id,
                         prefix.virtual_files[virtual_id], word, kind, "gap" if gap else kind,
                         tuple(prefix_data._term(value) for value in words), expanded, parameters, decoded_parameters,
                         coordinates, (line_start, effective_start, line_end, effective_end), whole_line, gap)
    return line_start, row


def _walk(prefix, collect):
    reader = prefix_data._Reader(prefix.region_tail)
    counts, rows, total = [], [], 0
    for virtual_id in range(len(prefix.virtual_files)):
        count = reader.uint()
        if count > MAX_REGIONS:
            raise MappingRegionError("raw region count exceeds bounds")
        total += count
        if total > MAX_REGIONS:
            raise MappingRegionError("raw region function count exceeds bounds")
        if count > (len(reader.payload)-reader.offset)//5:
            raise MappingRegionError("raw region count exceeds encoded bytes")
        counts.append(count)
        previous_line = 0
        for _ in range(count):
            previous_line, row = _region(reader, prefix, virtual_id, previous_line, collect)
            if collect:
                rows.append(row)
    if reader.offset != len(reader.payload):
        raise MappingRegionError("raw region consumption differs")
    return total, tuple(counts), tuple(rows)


@dataclass(frozen=True)
class RegionBatch:
    function_index: int
    filename_group: int
    region_tail: bytes
    subarray_counts: tuple[int, ...]
    regions: tuple[RegionData, ...]


@dataclass(frozen=True)
class MappingRegions:
    prefixes: prefix_data.MappingPrefixes
    batches: tuple[RegionBatch, ...]

    def describe(self):
        identity = envelope_data._identity
        encoded_names = ("line_delta", "column_start", "line_length", "column_end_word")
        range_names = ("line_start", "column_start", "line_end", "column_end")
        return {"profile": "ver35-llvm7-mapping-region-data-v1", "status": "data-only", "raw_version_word": 6,
                "mapping_framing": "complete-supported-region-byte-profile",
                "identity": identity(self.prefixes.references.filenames.envelopes.sections.payload),
                "mcdc_parameter_columns": {"mcdc-branch": ["condition", "true", "false"], "mcdc-decision": ["bitmap_index", "condition_count"]},
                "batches": [{"function_index": batch.function_index, "filename_group": batch.filename_group,
                             "region_tail": identity(batch.region_tail), "subarray_counts": list(batch.subarray_counts),
                             "regions": [{"mapping_offset": row.offset,
                                          "encoded": {"identity_scope": "raw-serialized-region-slice", **identity(row.encoded)},
                                          "virtual_file_id": row.virtual_file_id, "filename_table_index": row.filename_table_index,
                                          "combined_word": row.word, "kind": row.kind, "effective_kind": row.effective_kind,
                                          "counter_terms": [term.describe() for term in row.counter_terms],
                                          "expanded_virtual_file_id": row.expanded_virtual_file_id,
                                          "mcdc_raw": list(row.mcdc_raw), "mcdc_decoded": list(row.mcdc_decoded),
                                          "encoded_coordinates": dict(zip(encoded_names, row.encoded_coordinates, strict=True)),
                                          "derived_range": dict(zip(range_names, row.effective_range, strict=True)),
                                          "whole_line": row.whole_line, "gap": row.gap} for row in batch.regions]} for batch in self.batches],
                "expression_graph_validation": "not-performed", "expression_evaluation": "not-performed",
                "expansion_counter_resolution": "not-performed", "mcdc_graph_validation": "not-performed", "path_resolution": "not-performed",
                "semantic_function_selection": "not-performed", "source_span_binding": "not-established", "counter_profile_binding": "not-established",
                "mcdc_bitmap_binding": "not-established", "mapping_completeness": "not-established", "function_universe": "not-established",
                "instruction_universe": "not-established", "source_native_binding": "not-established", "complete_effects": "not-established",
                "origin": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def decode_mapping_regions(payload):
    try:
        prefixes = prefix_data.decode_mapping_prefixes(payload)
    except prefix_data.MappingPrefixError:
        raise MappingRegionError("raw region prefix admission refused") from None
    total = 0
    try:
        # Phase1 validates all fields/ledgers without region objects or slices.
        for prefix in prefixes.prefixes:
            count, _, _ = _walk(prefix, False)
            total += count
            if total > MAX_TOTAL_REGIONS:
                raise MappingRegionError("raw region aggregate count exceeds bounds")
        batches = []
        # Phase2 reads the same immutable tails; no evaluator or path provider.
        for prefix in prefixes.prefixes:
            _, counts, rows = _walk(prefix, True)
            batches.append(RegionBatch(prefix.function_index, prefix.filename_group, prefix.region_tail, counts, rows))
    except prefix_data.MappingPrefixError:
        raise MappingRegionError("raw region integer encoding refused") from None
    return MappingRegions(prefixes, tuple(batches))
