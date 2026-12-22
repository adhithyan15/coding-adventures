"""Bounded section-table declarations, not an independent mapping universe.

The loader projection deliberately ignores section headers. This separate
profile retains every declared header and exact selected bytes without asking
LLVM to enumerate them, decompressing names or executing/loading native code.
Section names and a matching digest still authenticate nothing. VER35dx.
"""

from __future__ import annotations

import hashlib
import re
import struct
from dataclasses import asdict, dataclass

import ver35_elf as native

MAX_FILE, MAX_SECTIONS, MAX_NAMES, MAX_NAME, MAX_SELECTED = 8*1024*1024, 256, 64*1024, 128, 2*1024*1024
KNOWN = ("__llvm_covmap", "__llvm_covfun", "__llvm_covdata", "__llvm_covnames", "__llvm_covinit", "__llvm_prf_names")


class CoverageSectionsError(Exception):
    """Fixed refusal without section/source/artifact/path values."""


def _range(data, offset, size):
    if not 0 <= offset <= len(data) or not 0 <= size <= len(data)-offset:
        raise CoverageSectionsError("coverage section file range differs")
    return offset, offset+size


def _overlap(first, second):
    return first[0] < second[1] and second[0] < first[1]


def _extent(data, offset, size, reserved):
    extent = _range(data, offset, size)
    if size and any(_overlap(extent, region) for region in reserved):
        raise CoverageSectionsError("coverage section overlaps header metadata")
    return extent


def _name(strings, offset):
    if not 0 <= offset < len(strings):
        raise CoverageSectionsError("coverage section name offset differs")
    end = strings.find(b"\0", offset, min(len(strings), offset+MAX_NAME+1))
    if end <= offset or re.fullmatch(rb"[A-Za-z0-9_.$+-]+", strings[offset:end]) is None:
        raise CoverageSectionsError("coverage section name bytes refused")
    return strings[offset:end].decode("ascii")


@dataclass(frozen=True)
class SectionHeader:
    index: int
    name_offset: int
    name: str
    kind: int
    flags: int
    address: int
    offset: int
    size: int
    link: int
    info: int
    alignment: int
    entry_size: int


@dataclass(frozen=True)
class SectionBytes:
    header: SectionHeader
    payload: bytes


@dataclass(frozen=True)
class CoverageSections:
    payload: bytes
    loader: native.NativeProjection
    table_offset: int
    name_index: int
    sections: tuple[SectionHeader, ...]
    selected: tuple[SectionBytes, ...]

    def describe(self):
        names = {row.header.name for row in self.selected}
        table = self.sections[self.name_index]
        return {"schema": "ver35-elf-coverage-section-data-v1", "scope": "section-table-declared-file-bytes", "status": "data-only",
                "identity": {"length": len(self.payload), "sha256": self.loader.sha256},
                "loader_profile": self.loader.profile, "architecture": self.loader.architecture,
                "section_table": {"offset": self.table_offset, "length": len(self.sections)*64},
                "name_table": {"index": self.name_index, "offset": table.offset, "length": table.size},
                "sections": [asdict(row) for row in self.sections],
                "selected": [{"name": row.header.name, "index": row.header.index, "offset": row.header.offset,
                              "length": len(row.payload), "sha256": hashlib.sha256(row.payload).hexdigest()} for row in self.selected],
                "absent_known_names": [name for name in KNOWN if name not in names],
                "raw_mapping_version": "not-admitted", "raw_record_decoding": "not-performed", "name_decompression": "not-performed",
                "virtual_section_mapping": "not-established", "mapping_completeness": "not-established",
                "source_native_binding": "not-established", "complete_effects": "not-established", "origin": "not-authenticated",
                "capability_verdict": "not-evaluated", "eligibility": "not-evaluated"}


def decode_coverage_sections(payload):
    if type(payload) is not bytes or not 64 <= len(payload) <= MAX_FILE:
        raise CoverageSectionsError("coverage section original bytes exceed bounds")
    try:
        loader = native.project_elf64(payload, architecture="x86_64")
    except native.NativeError:
        raise CoverageSectionsError("coverage section loader profile refused") from None
    header = struct.unpack_from("<16sHHIQQQIHHHHHH", payload)
    offset, stride, count, name_index = header[6], header[11], header[12], header[13]
    if offset < 64 or offset % 8 or stride != 64 or not 2 <= count <= MAX_SECTIONS or not 1 <= name_index < count:
        raise CoverageSectionsError("coverage section table profile differs")
    table = _range(payload, offset, stride*count)
    reserved = ((0, 64), (header[5], header[5]+header[9]*header[10]))
    if any(_overlap(table, region) for region in reserved) or any(payload[offset:offset+64]):
        raise CoverageSectionsError("coverage section table aliases headers or extends null entry")
    reserved = (*reserved, table)
    rows = tuple(struct.unpack_from("<IIQQQQIIQQ", payload, offset+i*64) for i in range(count))
    _, kind, flags, address, start, size, link, info, alignment, entry_size = rows[name_index]
    if (kind != 3 or flags or address or link or info or entry_size or alignment != 1 or not 1 <= size <= MAX_NAMES):
        raise CoverageSectionsError("coverage section name table profile differs")
    _extent(payload, start, size, reserved)
    strings = payload[start:start+size]
    if strings[0] != 0 or strings[-1] != 0:
        raise CoverageSectionsError("coverage section name table terminator differs")
    sections, extents, names, total = [], [], set(), 0
    for index, values in enumerate(rows):
        name_offset, kind, flags, address, start, size, link, info, alignment, entry_size = values
        name = _name(strings, name_offset) if index else ""
        if index:
            if (not kind or link >= count or address+size > 1 << 64 or
                    alignment > 1 and alignment & (alignment-1) or name in names):
                raise CoverageSectionsError("coverage section header fields or names differ")
            names.add(name)
            if kind == 8:
                # NOBITS occupies virtual space, not bytes to slice from the file.
                if start > len(payload) or size > native.MAX_MEMORY:
                    raise CoverageSectionsError("coverage section virtual extent exceeds profile")
            else:
                extent = _extent(payload, start, size, reserved)
                if size:
                    if any(_overlap(extent, old) for old in extents):
                        raise CoverageSectionsError("coverage section file extents overlap")
                    extents.append(extent)
            if name.startswith(("__llvm_cov", ".llvm_cov")) and name not in KNOWN:
                raise CoverageSectionsError("coverage section namespace is unsupported")
            if name in KNOWN:
                if kind != 1 or flags & (0x800 | 4) or entry_size:
                    raise CoverageSectionsError("coverage section selected encoding is unsupported")
                total += size
        sections.append(SectionHeader(index, name_offset, name, *values[1:]))
    if total > MAX_SELECTED:
        raise CoverageSectionsError("coverage section selected bytes exceed bounds")
    selected = tuple(SectionBytes(row, payload[row.offset:row.offset+row.size]) for row in sections if row.name in KNOWN)
    return CoverageSections(payload, loader, offset, name_index, tuple(sections), selected)
