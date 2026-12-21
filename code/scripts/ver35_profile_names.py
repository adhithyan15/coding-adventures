"""Reported names are byte labels, not resolved functions or live host paths.

LLVM stores one or more independently framed string blocks. Zeros AFTER a
body are padding; a zero INSIDE its declared extent is an opaque name byte.
We plan all wire/decoded-byte budgets, then all populations, then slice names.
VER35ea. No name hashing for reference resolution or symbol deduplication.
"""

from __future__ import annotations

import zlib
from dataclasses import dataclass

import ver35_coverage_envelopes as envelope_data

MAX_BLOCKS, MAX_NAMES, MAX_TOTAL_NAMES = 64, 1024, 4096
MAX_NAME, MAX_DECODED, MAX_TOTAL_DECODED = 4096, 64*1024, 512*1024


class ProfileNameError(Exception):
    """Fixed refusal without paths, reported names, input or digest values."""


def _uint(payload, offset):
    start, value = offset, 0
    while True:
        if offset >= len(payload) or offset-start == 10:
            raise ProfileNameError("raw profile integer encoding refused")
        byte = payload[offset]
        value |= (byte & 127) << (7*(offset-start))
        offset += 1
        if value > 2**64-1:
            raise ProfileNameError("raw profile integer encoding refused")
        if not byte & 128:
            if offset-start > 1 and byte == 0:
                raise ProfileNameError("raw profile integer encoding refused")
            return value, offset


def _plan(payload):
    rows, offset, total = [], 0, 0
    while offset < len(payload):
        if len(rows) == MAX_BLOCKS:
            raise ProfileNameError("raw profile block count exceeds bounds")
        start = offset
        size, offset = _uint(payload, offset)
        if not 1 <= size <= MAX_DECODED:
            raise ProfileNameError("raw profile decoded bytes exceed bounds")
        compressed, begin = _uint(payload, offset)
        end = begin+(compressed if compressed else size)
        if end > len(payload):
            raise ProfileNameError("raw profile wire extent differs")
        total += size
        if total > MAX_TOTAL_DECODED:
            raise ProfileNameError("raw profile aggregate decoded bytes exceed bounds")
        # The public format permits arbitrary zero runs, not an invented
        # alignment. The unchanged outer section cap bounds this linear walk.
        following = end
        while following < len(payload) and payload[following] == 0:
            following += 1
        rows.append((start, begin, end, following, size, compressed))
        offset = following
    return rows


def _decode(payload, size, compressed):
    if not compressed:
        return payload
    try:
        decoder = zlib.decompressobj()
        decoded = decoder.decompress(payload, size+1)
    except zlib.error:
        raise ProfileNameError("raw profile decompression differs") from None
    if len(decoded) != size or not decoder.eof or decoder.unused_data or decoder.unconsumed_tail:
        raise ProfileNameError("raw profile decompression differs")
    # No flush: its buffer-size parameter is not an output ceiling.
    return decoded


def _names(payload, count):
    names, offset = [], 0
    for _ in range(count):
        end = payload.find(b"\x01", offset)
        if end == -1:
            end = len(payload)
        if not 1 <= end-offset <= MAX_NAME:
            raise ProfileNameError("raw profile name bytes exceed bounds")
        names.append(payload[offset:end])
        offset = end+1
    return tuple(names)


@dataclass(frozen=True)
class ProfileNameBlock:
    index: int
    offset: int
    file_offset: int
    header: bytes
    body: bytes
    padding: bytes
    encoded: bytes
    decoded: bytes
    declared_size: int
    compressed_size: int
    compression: str
    names: tuple[bytes, ...]


@dataclass(frozen=True)
class ProfileNames:
    envelopes: envelope_data.CoverageEnvelopes
    blocks: tuple[ProfileNameBlock, ...]

    def describe(self):
        identity = envelope_data._identity
        return {"profile": "ver35-llvm7-profile-name-data-v1", "status": "data-only", "raw_version_word": 6,
                "identity": identity(self.envelopes.sections.payload), "profile_section": identity(self.envelopes.profile_names),
                "block_count": len(self.blocks), "reported_name_count": sum(len(row.names) for row in self.blocks),
                "blocks": [{"index": row.index, "offset": row.offset, "file_offset": row.file_offset,
                            "header": identity(row.header), "body": identity(row.body), "padding": identity(row.padding),
                            "encoded": identity(row.encoded), "declared_size": row.declared_size, "compressed_size": row.compressed_size,
                            "compression": row.compression, "name_count": len(row.names),
                            "decoded": {"identity_scope": "derived-profile-name-payload", **identity(row.decoded)},
                            "names": [{"index": index, "kind": "reported-profile-name-bytes", **identity(name)}
                                      for index, name in enumerate(row.names)]} for row in self.blocks],
                "filename_decoding": "not-performed", "reference_resolution": "not-performed", "demangling": "not-performed",
                "path_resolution": "not-performed", "region_decoding": "not-performed", "function_universe": "not-established",
                "mapping_completeness": "not-established", "source_span_binding": "not-established", "source_native_binding": "not-established",
                "complete_effects": "not-established", "origin": "not-authenticated", "capability_verdict": "not-evaluated",
                "eligibility": "not-evaluated"}


def decode_profile_names(payload):
    try:
        envelopes = envelope_data.decode_coverage_envelopes(payload)
    except envelope_data.CoverageEnvelopeError:
        raise ProfileNameError("raw profile envelope admission refused") from None
    encoded = envelopes.profile_names
    plans = _plan(encoded)
    decoded_rows, total = [], 0
    # ALL wire/declared-byte plans above precede ANY inflation. Counts become
    # visible only after bounded decompression; check all before name slicing.
    for start, begin, end, following, size, compressed in plans:
        body = encoded[begin:end]
        decoded = _decode(body, size, compressed)
        count = decoded.count(b"\x01")+1
        if count > MAX_NAMES:
            raise ProfileNameError("raw profile block names exceed bounds")
        total += count
        if total > MAX_TOTAL_NAMES:
            raise ProfileNameError("raw profile aggregate names exceed bounds")
        decoded_rows.append((start, begin, end, following, size, compressed, body, decoded, count))
    source_offset = next(row.header.offset for row in envelopes.sections.selected if row.header.name == "__llvm_prf_names")
    blocks = []
    for index, (start, begin, end, following, size, compressed, body, decoded, count) in enumerate(decoded_rows):
        names = _names(decoded, count)
        blocks.append(ProfileNameBlock(index, start, source_offset+start, encoded[start:begin], body, encoded[end:following],
                                       encoded[start:end], decoded, size, compressed, "zlib" if compressed else "literal", names))
    return ProfileNames(envelopes, tuple(blocks))
