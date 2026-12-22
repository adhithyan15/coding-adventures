"""Decode bounded reported labels; a filename string grants no file access.

The first Version7 string is a reported compilation directory. We retain it,
empty/duplicate labels and exact UTF8 bytes without joining or normalizing
paths. Decompressed bytes are a derived view, not the original ELF's identity.
VER35dz. Profile names, references and region bodies remain uninterpreted.
"""

from __future__ import annotations

import zlib
from dataclasses import dataclass

import ver35_coverage_envelopes as envelope_data

MAX_LABELS, MAX_TOTAL_LABELS, MAX_LABEL = 256, 4096, 4096
MAX_DECODED, MAX_TOTAL_DECODED = 64*1024, 512*1024


class CoverageFilenameError(Exception):
    """Fixed refusal without encoded/decoded names, paths or input values."""


def _uint(payload, offset):
    start, value = offset, 0
    while True:
        if offset >= len(payload) or offset-start == 10:
            raise CoverageFilenameError("raw filename integer encoding refused")
        byte = payload[offset]
        value |= (byte & 127) << (7*(offset-start))
        offset += 1
        if value > 2**64-1:
            raise CoverageFilenameError("raw filename integer encoding refused")
        if not byte & 128:
            if offset-start > 1 and byte == 0:
                raise CoverageFilenameError("raw filename integer encoding refused")
            return value, offset


def _header(payload):
    count, offset = _uint(payload, 0)
    if not 1 <= count <= MAX_LABELS:
        raise CoverageFilenameError("raw filename count exceeds bounds")
    # Match the pinned reader's initial readSize before the other prefixes;
    # compressed input is not permission to invent a huge string population.
    if count > len(payload)-offset:
        raise CoverageFilenameError("raw filename count exceeds encoded bytes")
    size, offset = _uint(payload, offset)
    if not count <= size <= MAX_DECODED:
        raise CoverageFilenameError("raw filename decoded bytes exceed bounds")
    compressed, offset = _uint(payload, offset)
    if len(payload)-offset != (compressed if compressed else size):
        raise CoverageFilenameError("raw filename wire extent differs")
    return count, size, compressed, offset


def _inflate(payload, size, compressed, offset):
    if not compressed:
        return payload[offset:]
    try:
        decoder = zlib.decompressobj()
        # One extra output byte distinguishes an incorrect declaration from
        # exact completion without ever materializing the rest of a bomb.
        result = decoder.decompress(payload[offset:], size+1)
    except zlib.error:
        raise CoverageFilenameError("raw filename decompression differs") from None
    if len(result) != size or not decoder.eof or decoder.unused_data or decoder.unconsumed_tail:
        raise CoverageFilenameError("raw filename decompression differs")
    # No flush: its buffer-size argument is not a maximum output allowance.
    return result


def _labels(payload, count):
    labels, offset = [], 0
    for _ in range(count):
        size, offset = _uint(payload, offset)
        if size > MAX_LABEL:
            raise CoverageFilenameError("raw filename label bytes exceed bounds")
        if size > len(payload)-offset:
            raise CoverageFilenameError("raw filename label extent differs")
        label = payload[offset:offset+size]
        offset += size
        try:
            label.decode("utf-8", errors="strict")
        except UnicodeError:
            raise CoverageFilenameError("raw filename label encoding refused") from None
        if b"\0" in label:
            raise CoverageFilenameError("raw filename label encoding refused")
        labels.append(label)
    if offset != len(payload):
        raise CoverageFilenameError("raw filename string consumption differs")
    return tuple(labels)


@dataclass(frozen=True)
class FilenameTable:
    module_index: int
    encoded: bytes
    decoded: bytes
    count: int
    declared_size: int
    compressed_size: int
    prefix_length: int
    compression: str
    labels: tuple[bytes, ...]


@dataclass(frozen=True)
class CoverageFilenames:
    envelopes: envelope_data.CoverageEnvelopes
    tables: tuple[FilenameTable, ...]

    def describe(self):
        identity = envelope_data._identity
        return {"profile": "ver35-llvm7-filename-string-data-v1", "status": "data-only", "raw_version_word": 6,
                "identity": identity(self.envelopes.sections.payload),
                "tables": [{"module_index": table.module_index, "encoded": identity(table.encoded),
                            "decoded": {"identity_scope": "derived-filename-string-payload", **identity(table.decoded)},
                            "count": table.count, "declared_size": table.declared_size, "compressed_size": table.compressed_size,
                            "prefix_length": table.prefix_length, "compression": table.compression,
                            "labels": [{"index": index, "kind": "reported-filename-label" if index else "reported-compilation-directory-label",
                                        **identity(label)} for index, label in enumerate(table.labels)]} for table in self.tables],
                "path_resolution": "not-performed", "profile_name_decoding": "not-performed", "reference_resolution": "not-performed",
                "region_decoding": "not-performed", "source_span_binding": "not-established", "mapping_completeness": "not-established",
                "source_native_binding": "not-established", "complete_effects": "not-established", "origin": "not-authenticated",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def decode_coverage_filenames(payload):
    try:
        envelopes = envelope_data.decode_coverage_envelopes(payload)
    except envelope_data.CoverageEnvelopeError:
        raise CoverageFilenameError("raw filename envelope admission refused") from None
    plans, count, size = [], 0, 0
    # Validate ALL wire declarations and aggregate ledgers before the first
    # decompressor is created. A bad later table cannot evade those budgets.
    for module in envelopes.modules:
        header = _header(module.filenames)
        count += header[0]
        size += header[1]
        if count > MAX_TOTAL_LABELS:
            raise CoverageFilenameError("raw filename aggregate labels exceed bounds")
        if size > MAX_TOTAL_DECODED:
            raise CoverageFilenameError("raw filename aggregate decoded bytes exceed bounds")
        plans.append((module, header))
    tables = []
    for module, (count, size, compressed, offset) in plans:
        decoded = _inflate(module.filenames, size, compressed, offset)
        labels = _labels(decoded, count)
        tables.append(FilenameTable(module.index, module.filenames, decoded, count, size, compressed, offset,
                                    "zlib" if compressed else "literal", labels))
    return CoverageFilenames(envelopes, tuple(tables))
