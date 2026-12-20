"""Raw section framing is data, not a decoded coverage or function universe.

LLVM moves function records out of the module header for modern formats. A
zero NRecords field therefore cannot mean zero functions. We walk both byte
streams ourselves, retain every declared envelope and leave their names,
references and mapping programs uninterpreted. VER35dy, fixed raw Version7.
"""

from __future__ import annotations

import hashlib
import struct
from dataclasses import dataclass

import ver35_elf_coverage_sections as section_data

ROLES = ("__llvm_covmap", "__llvm_covfun", "__llvm_prf_names")
MAX_UNITS, MAX_RECORDS, MAX_BLOB = 64, 4096, 64*1024
MAX_FILENAMES, MAX_MAPPINGS = 512*1024, 1024*1024


class CoverageEnvelopeError(Exception):
    """Fixed refusal without raw source, reference, filename or path values."""


def _identity(payload):
    return {"length": len(payload), "sha256": hashlib.sha256(payload).hexdigest()}


def _advance(payload, end):
    # Each following header starts on8. The final body can end unpadded, as
    # LLVM's packed final record need not store the next alignment boundary.
    # Every actually present gap byte is retained and must be zero.
    next_offset = min((end+7)//8*8, len(payload))
    if any(payload[end:next_offset]):
        raise CoverageEnvelopeError("raw coverage padding differs")
    return next_offset


def _module_plan(payload):
    rows, offset, total = [], 0, 0
    while offset < len(payload):
        if len(rows) == MAX_UNITS:
            raise CoverageEnvelopeError("raw coverage module count exceeds bounds")
        if len(payload)-offset < 16:
            raise CoverageEnvelopeError("raw coverage module header is truncated")
        values = struct.unpack_from("<IIII", payload, offset)
        count, size, coverage, version = values
        if count or coverage or version != 6:
            raise CoverageEnvelopeError("raw coverage module profile differs")
        if not 1 <= size <= MAX_BLOB:
            raise CoverageEnvelopeError("raw coverage filename bytes exceed bounds")
        total += size
        if total > MAX_FILENAMES:
            raise CoverageEnvelopeError("raw coverage aggregate filenames exceed bounds")
        begin, end = offset+16, offset+16+size
        if end > len(payload):
            raise CoverageEnvelopeError("raw coverage module payload is truncated")
        next_offset = _advance(payload, end)
        rows.append((offset, begin, end, next_offset, values))
        offset = next_offset
    return rows


def _function_plan(payload):
    rows, offset, total = [], 0, 0
    while offset < len(payload):
        if len(rows) == MAX_RECORDS:
            raise CoverageEnvelopeError("raw coverage function count exceeds bounds")
        if len(payload)-offset < 28:
            raise CoverageEnvelopeError("raw coverage function header is truncated")
        values = struct.unpack_from("<QIQQ", payload, offset)
        size = values[1]
        if size > MAX_BLOB:
            raise CoverageEnvelopeError("raw coverage mapping bytes exceed bounds")
        total += size
        if total > MAX_MAPPINGS:
            raise CoverageEnvelopeError("raw coverage aggregate mappings exceed bounds")
        begin, end = offset+28, offset+28+size
        if end > len(payload):
            raise CoverageEnvelopeError("raw coverage function payload is truncated")
        next_offset = _advance(payload, end)
        rows.append((offset, begin, end, next_offset, values))
        offset = next_offset
    return rows


@dataclass(frozen=True)
class ModuleEnvelope:
    index: int
    offset: int
    file_offset: int
    header: bytes
    filenames: bytes
    padding: bytes
    n_records: int
    filenames_size: int
    coverage_size: int
    version: int


@dataclass(frozen=True)
class FunctionEnvelope:
    index: int
    offset: int
    file_offset: int
    header: bytes
    mapping: bytes
    padding: bytes
    name_ref: int
    data_size: int
    function_hash: int
    filenames_ref: int


@dataclass(frozen=True)
class CoverageEnvelopes:
    sections: section_data.CoverageSections
    modules: tuple[ModuleEnvelope, ...]
    functions: tuple[FunctionEnvelope, ...]
    profile_names: bytes

    def describe(self):
        # JSON consumers need not support lossless uint64 numbers. Fixed-width
        # hexadecimal retains the opaque bits; it resolves/authenticates none.
        return {"profile": "ver35-llvm7-raw-envelope-data-v1", "scope": "section-declared-envelope-bytes", "status": "data-only",
                "identity": _identity(self.sections.payload), "raw_version_word": 6,
                "raw_counts": {"modules": len(self.modules), "function_envelopes": len(self.functions)},
                "modules": [{"index": row.index, "offset": row.offset, "file_offset": row.file_offset,
                             "header": _identity(row.header), "n_records_field": row.n_records, "filenames_size": row.filenames_size,
                             "coverage_size": row.coverage_size, "version_word": row.version,
                             "filenames": _identity(row.filenames), "padding": _identity(row.padding)} for row in self.modules],
                "functions": [{"index": row.index, "offset": row.offset, "file_offset": row.file_offset,
                               "header": _identity(row.header), "name_ref_hex": f"{row.name_ref:016x}", "data_size": row.data_size,
                               "function_hash_hex": f"{row.function_hash:016x}", "filenames_ref_hex": f"{row.filenames_ref:016x}",
                               "mapping": _identity(row.mapping), "padding": _identity(row.padding)} for row in self.functions],
                "profile_names": _identity(self.profile_names), "filename_decoding": "not-performed",
                "function_mapping_decoding": "not-performed", "profile_name_decoding": "not-performed", "reference_resolution": "not-performed",
                "mapping_completeness": "not-established", "function_universe": "not-established", "instruction_universe": "not-established",
                "source_span_binding": "not-established", "source_native_binding": "not-established", "virtual_mapping": "not-established",
                "complete_effects": "not-established", "origin": "not-authenticated", "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def decode_coverage_envelopes(payload):
    try:
        sections = section_data.decode_coverage_sections(payload)
    except section_data.CoverageSectionsError:
        raise CoverageEnvelopeError("raw coverage section admission refused") from None
    roles = {row.header.name: row for row in sections.selected}
    if set(roles) != set(ROLES) or any(not row.payload for row in roles.values()):
        raise CoverageEnvelopeError("raw coverage classic roles differ")
    maps, functions, names = (roles[name] for name in ROLES)
    if (maps.header.alignment != 8 or functions.header.alignment != 8 or names.header.alignment != 1
            or maps.header.offset % 8 or functions.header.offset % 8):
        raise CoverageEnvelopeError("raw coverage section alignment differs")
    if len(names.payload) > MAX_BLOB:
        raise CoverageEnvelopeError("raw coverage profile names exceed bounds")
    # Plans hold only bounded integer/header descriptors. In particular, all
    # later records and BOTH aggregate budgets pass before any body is copied.
    module_plan = _module_plan(maps.payload)
    function_plan = _function_plan(functions.payload)
    modules = tuple(ModuleEnvelope(i, start, maps.header.offset+start, maps.payload[start:begin], maps.payload[begin:end],
                                   maps.payload[end:next_offset], *values)
                    for i, (start, begin, end, next_offset, values) in enumerate(module_plan))
    records = tuple(FunctionEnvelope(i, start, functions.header.offset+start, functions.payload[start:begin], functions.payload[begin:end],
                                     functions.payload[end:next_offset], *values)
                    for i, (start, begin, end, next_offset, values) in enumerate(function_plan))
    return CoverageEnvelopes(sections, modules, records, names.payload)
