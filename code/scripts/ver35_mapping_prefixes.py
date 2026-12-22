"""Decode only a bounded prefix; region tails and expression graphs stay opaque.

The reported CWD retains raw filename index0, which this profile refuses.
Other raw indices are unchanged. Counter words are symbolic observations.
Two linear scans validate ALL prefix plans before allocating prefix tables.
VER35ec. An accepted prefix is not an accepted complete mapping program.
"""

from __future__ import annotations

from dataclasses import dataclass

import ver35_coverage_envelopes as envelope_data
import ver35_coverage_references as reference_data

MAX_FILES, MAX_EXPRESSIONS = 256, 4096
MAX_TOTAL_FILES, MAX_TOTAL_EXPRESSIONS = 16384, 16384


class MappingPrefixError(Exception):
    """Fixed refusal without names, paths, hashes, input words or sizes."""


class _Reader:
    def __init__(self, payload):
        self.payload, self.offset = payload, 0

    def uint(self):
        start, value = self.offset, 0
        while True:
            if self.offset >= len(self.payload) or self.offset-start == 10:
                raise MappingPrefixError("raw mapping integer encoding refused")
            byte = self.payload[self.offset]
            value |= (byte & 127) << (7*(self.offset-start))
            self.offset += 1
            if value > 2**64-1:
                raise MappingPrefixError("raw mapping integer encoding refused")
            if not byte & 128:
                if self.offset-start > 1 and byte == 0:
                    raise MappingPrefixError("raw mapping integer encoding refused")
                return value


def _check_word(word, expressions):
    if word > 2**32-1:
        raise MappingPrefixError("raw mapping counter word exceeds bounds")
    tag = word & 3
    if tag == 0 and word:
        raise MappingPrefixError("raw mapping zero counter is not canonical")
    if tag >= 2 and word >> 2 >= expressions:
        raise MappingPrefixError("raw mapping expression reference exceeds bounds")


def _plan(payload, filenames):
    reader = _Reader(payload)
    virtual = reader.uint()
    if virtual > MAX_FILES:
        raise MappingPrefixError("raw mapping virtual count exceeds bounds")
    if virtual > len(payload)-reader.offset:
        raise MappingPrefixError("raw mapping virtual count exceeds encoded bytes")
    for _ in range(virtual):
        index = reader.uint()
        if index == 0:
            raise MappingPrefixError("raw mapping CWD index is unsupported")
        if index >= filenames:
            raise MappingPrefixError("raw mapping filename index exceeds bounds")
    expressions = reader.uint()
    if expressions > MAX_EXPRESSIONS:
        raise MappingPrefixError("raw mapping expression count exceeds bounds")
    if expressions > (len(payload)-reader.offset)//2:
        raise MappingPrefixError("raw mapping expression count exceeds encoded bytes")
    for _ in range(2*expressions):
        _check_word(reader.uint(), expressions)
    return reader.offset, virtual, expressions


@dataclass(frozen=True)
class CounterTerm:
    word: int
    kind: str
    reference: int | None
    reference_operator: str | None

    def describe(self):
        return {"word": self.word, "kind": self.kind, "reference": self.reference,
                "reference_operator": self.reference_operator}


def _term(word):
    tag = word & 3
    if tag == 0:
        return CounterTerm(word, "zero", None, None)
    if tag == 1:
        return CounterTerm(word, "counter", word >> 2, None)
    return CounterTerm(word, "expression", word >> 2, "subtract" if tag == 2 else "add")


@dataclass(frozen=True)
class MappingPrefix:
    function_index: int
    filename_group: int
    mapping: bytes
    prefix: bytes
    region_tail: bytes
    virtual_files: tuple[int, ...]
    expressions: tuple[tuple[CounterTerm, CounterTerm], ...]


@dataclass(frozen=True)
class MappingPrefixes:
    references: reference_data.CoverageReferences
    prefixes: tuple[MappingPrefix, ...]

    def describe(self):
        identity = envelope_data._identity
        return {"profile": "ver35-llvm7-mapping-prefix-data-v1", "status": "data-only", "raw_version_word": 6,
                "scope": "mapping-prefix-only-with-opaque-region-tail",
                "identity": identity(self.references.filenames.envelopes.sections.payload),
                "virtual_file_index_space": "original-filename-table-indices-with-cwd-zero-refused",
                "prefixes": [{"function_index": row.function_index, "filename_group": row.filename_group,
                              "mapping": identity(row.mapping), "prefix": {"identity_scope": "derived-mapping-prefix", **identity(row.prefix)},
                              "region_tail": {"identity_scope": "opaque-mapping-region-tail", **identity(row.region_tail)},
                              "virtual_file_indices": list(row.virtual_files),
                              "expressions": [{"lhs": lhs.describe(), "rhs": rhs.describe()} for lhs, rhs in row.expressions]}
                             for row in self.prefixes],
                "region_decoding": "not-performed", "expression_graph_validation": "not-performed", "expression_evaluation": "not-performed",
                "expression_operator_resolution": "not-established", "counter_profile_binding": "not-established", "path_resolution": "not-performed",
                "semantic_function_selection": "not-performed", "source_span_binding": "not-established", "function_universe": "not-established",
                "instruction_universe": "not-established", "mapping_completeness": "not-established", "source_native_binding": "not-established",
                "complete_effects": "not-established", "origin": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def decode_mapping_prefixes(payload):
    try:
        references = reference_data.correlate_coverage_references(payload)
    except reference_data.CoverageReferenceError:
        raise MappingPrefixError("raw mapping reference admission refused") from None
    plans, files, expressions = [], 0, 0
    tables = references.filenames.tables
    functions = references.filenames.envelopes.functions
    for link in references.links:
        # Group construction already proved every occurrence's encoded bytes
        # identical. Select a representative LABEL table, never a source file.
        module_index = references.filename_groups[link.filename_group].occurrences[0][0]
        mapping = functions[link.function_index].mapping
        end, virtual, count = _plan(mapping, len(tables[module_index].labels))
        files += virtual
        expressions += count
        if files > MAX_TOTAL_FILES:
            raise MappingPrefixError("raw mapping aggregate virtual files exceed bounds")
        if expressions > MAX_TOTAL_EXPRESSIONS:
            raise MappingPrefixError("raw mapping aggregate expressions exceed bounds")
        plans.append((link, mapping, end, virtual, count))
    prefixes = []
    # Only now materialize tables. Both passes read the same immutable bytes;
    # all second-pass counts/words were validated without recursive evaluation.
    for link, mapping, end, virtual, count in plans:
        reader = _Reader(mapping)
        reader.uint()
        virtual_files = tuple(reader.uint() for _ in range(virtual))
        reader.uint()
        terms = tuple((_term(reader.uint()), _term(reader.uint())) for _ in range(count))
        prefixes.append(MappingPrefix(link.function_index, link.filename_group, mapping, mapping[:end], mapping[end:], virtual_files, terms))
    return MappingPrefixes(references, tuple(prefixes))
