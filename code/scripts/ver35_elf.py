"""Passive, bounded ELF loader requirements; never execute or qualify code.

The expected architecture is trusted context. This projection does not resolve
or authenticate dependencies, validate instructions/relocations or establish
capability honesty. Initialization/finalization still need complete isolated
observation. Contract: VER35i-passive-native-projection.md.
"""

from __future__ import annotations

import hashlib
import re
import struct
from dataclasses import dataclass

MAX_FILE = 64 * 1024 * 1024
MAX_MEMORY = 512 * 1024 * 1024
MAX_HEADERS = 128
MAX_DYNAMIC = 512
MAX_STRINGS = 64 * 1024
MAX_NEEDED = 32
PROFILES = {
    "x86_64": (62, b"/lib64/ld-linux-x86-64.so.2", 4096),
    "aarch64": (183, b"/lib/ld-linux-aarch64.so.1", 65536),
}
PROGRAM_TYPES = {0, 1, 2, 3, 4, 6, 7, 0x6474E550, 0x6474E551, 0x6474E552, 0x6474E553}
# Ordinary relocation/symbol/version/init/fini metadata. Search-path, textrel,
# audit/filter/auxiliary and unknown directives are deliberately not admitted.
DYNAMIC_TAGS = {
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 17, 18, 19, 20, 21, 23, 24,
    25, 26, 27, 28, 30, 32, 33, 34, 35, 36, 37,
    0x6FFFFEF5, 0x6FFFFFF0, 0x6FFFFFF9, 0x6FFFFFFA, 0x6FFFFFFB,
    0x6FFFFFFC, 0x6FFFFFFD, 0x6FFFFFFE, 0x6FFFFFFF,
}


class NativeError(Exception):
    """A fixed refusal, never an input payload/path interpolation."""


@dataclass(frozen=True)
class NativeProjection:
    architecture: str
    interpreter: str
    needed: tuple[str, ...]
    sha256: str
    length: int
    profile: str = "ver35-elf-runtime-profile-v1"


@dataclass(frozen=True)
class _Segment:
    kind: int
    flags: int
    offset: int
    address: int
    filesz: int
    memsz: int
    alignment: int


def _range(data, offset, size):
    if not 0 <= offset <= len(data) or not 0 <= size <= len(data) - offset:
        raise NativeError("ELF file range is invalid")


def _slice(data, offset, size):
    _range(data, offset, size)
    return data[offset:offset + size]


def _mapping(loads, address, size):
    # The loader uses virtual addresses. A forged section/file offset must
    # not make the checker inspect bytes different from the mapped metadata.
    matches = []
    for segment in loads:
        delta = address - segment.address
        if 0 <= delta and size <= segment.filesz - delta:
            matches.append(segment.offset + delta)
    if len(matches) != 1:
        raise NativeError("ELF metadata mapping is absent or ambiguous")
    return matches[0]


def _dynamic(payload):
    values, needed = {}, []
    terminated = False
    for offset in range(0, len(payload), 16):
        tag, value = struct.unpack_from("<qQ", payload, offset)
        if tag == 0:
            if value or any(payload[offset + 16:]):
                raise NativeError("ELF dynamic terminator or padding is invalid")
            terminated = True
            break
        if tag not in DYNAMIC_TAGS:
            raise NativeError("unsupported ELF dynamic directive")
        if tag == 1:
            if len(needed) >= MAX_NEEDED:
                raise NativeError("ELF dependency count exceeds limit")
            needed.append(value)
        elif tag in values:
            raise NativeError("duplicate ELF dynamic directive")
        else:
            values[tag] = value
    if not terminated:
        raise NativeError("ELF dynamic terminator is missing")
    if values.get(30, 0) & ~0x18 or values.get(0x6FFFFFFB, 0) & ~0x08000001 or values.get(21, 0):
        raise NativeError("unsupported ELF dynamic flags or debug pointer")
    return values, needed


def project_elf64(data, *, architecture):
    """Project immutable bytes for one reviewed dynamic Linux ELF profile.

    No section table, host path, search environment, loader or candidate code
    is consulted. Returned sonames still require an authenticated runtime
    provider and recursive closure qualification before any candidate launch.
    """
    if type(data) is not bytes or not 64 <= len(data) <= MAX_FILE:
        raise NativeError("invalid or oversized ELF input")
    if type(architecture) is not str or architecture not in PROFILES:
        raise NativeError("unsupported expected ELF architecture")
    machine, interpreter, granule = PROFILES[architecture]
    header = struct.unpack_from("<16sHHIQQQIHHHHHH", data)
    ident, kind, actual_machine, version, entry, phoff, _, flags, ehsize, phsize, phnum, _, _, _ = header
    if (ident[:7] != b"\x7fELF\x02\x01\x01" or ident[7] not in (0, 3) or any(ident[8:])
            or kind not in (2, 3) or actual_machine != machine or version != 1 or flags
            or ehsize != 64 or phsize != 56 or not 1 <= phnum <= MAX_HEADERS or phoff < 64):
        raise NativeError("unsupported ELF header profile")
    table = _slice(data, phoff, phsize * phnum)
    segments, loads, pages, memory = [], [], [], 0
    for index in range(phnum):
        ptype, pflags, offset, address, _, filesz, memsz, alignment = struct.unpack_from("<IIQQQQQQ", table, index * 56)
        segment = _Segment(ptype, pflags, offset, address, filesz, memsz, alignment)
        if (ptype not in PROGRAM_TYPES or pflags & ~7 or filesz > memsz or memsz > MAX_MEMORY
                or address + memsz > 1 << 64 or alignment > 1 << 21
                or alignment > 1 and alignment & (alignment - 1)):
            raise NativeError("unsupported ELF segment profile")
        _range(data, offset, filesz)
        if ptype == 0x6474E551 and pflags & 1:
            raise NativeError("executable ELF stack is unsupported")
        if ptype == 1:
            if loads and address <= loads[-1].address:
                raise NativeError("ELF load segment order is noncanonical")
            if (pflags & 3 == 3 or address % granule != offset % granule
                    or alignment > 1 and address % alignment != offset % alignment):
                raise NativeError("unsafe or inconsistent ELF load segment")
            if any(address < old.address + old.memsz and old.address < address + memsz for old in loads):
                raise NativeError("overlapping ELF load segments")
            start, end = address // granule * granule, (address + memsz + granule - 1) // granule * granule
            if any(start < old_end and old_start < end for old_start, old_end in pages):
                raise NativeError("overlapping ELF load mapping pages")
            pages.append((start, end))
            memory += end - start
            if memory > MAX_MEMORY:
                raise NativeError("ELF mapped memory exceeds limit")
            loads.append(segment)
        segments.append(segment)
    headers = [segment for segment in loads if segment.offset == 0 and segment.filesz >= phoff + len(table) and segment.flags & 4]
    # Linux derives AT_PHDR from the last LOAD containing e_phoff, not
    # necessarily the offset-zero mapping selected by a convenient parser.
    # Reject every alias of that start, including partial-table aliases.
    table_mappings = [segment for segment in loads if segment.offset <= phoff < segment.offset + segment.filesz]
    phdrs = [segment for segment in segments if segment.kind == 6]
    stacks = [segment for segment in segments if segment.kind == 0x6474E551]
    if len(stacks) != 1:
        raise NativeError("ELF requires one explicit non-executable stack header")
    if (len(headers) != 1 or len(table_mappings) != 1 or len(phdrs) > 1
            or headers[0] != table_mappings[0] or headers[0] != loads[0]):
        raise NativeError("ELF header table mapping is unsupported")
    if phdrs:
        phdr = phdrs[0]
        if (phdr.offset != phoff or phdr.filesz != len(table) or phdr.memsz != phdr.filesz
                or _mapping(loads, phdr.address, phdr.filesz) != phoff):
            raise NativeError("ELF program table differs from mapped headers")
    if not any(segment.flags & 1 and segment.address <= entry < segment.address + segment.filesz for segment in loads):
        raise NativeError("ELF entry point is not executable file-backed data")
    interpreters = [segment for segment in segments if segment.kind == 3]
    dynamics = [segment for segment in segments if segment.kind == 2]
    if len(interpreters) != 1 or len(dynamics) != 1:
        raise NativeError("ELF requires one reviewed interpreter and dynamic segment")
    interp, dynamic = interpreters[0], dynamics[0]
    if (not 2 <= interp.filesz <= 256 or interp.memsz != interp.filesz
            or _slice(data, interp.offset, interp.filesz) != interpreter + b"\0"):
        raise NativeError("ELF interpreter differs from expected profile")
    if (not 16 <= dynamic.filesz <= MAX_DYNAMIC * 16 or dynamic.filesz % 16
            or dynamic.memsz != dynamic.filesz
            or _mapping(loads, dynamic.address, dynamic.filesz) != dynamic.offset):
        raise NativeError("ELF dynamic segment is invalid")
    values, offsets = _dynamic(_slice(data, dynamic.offset, dynamic.filesz))
    if 5 not in values or 10 not in values or not 1 <= values[10] <= MAX_STRINGS:
        raise NativeError("ELF dependency string table is missing or oversized")
    strings = _slice(data, _mapping(loads, values[5], values[10]), values[10])
    if strings[0] != 0 or strings[-1] != 0:
        raise NativeError("ELF dependency string table is not terminated")
    needed = []
    for offset in offsets:
        if offset >= len(strings):
            raise NativeError("ELF dependency string offset is invalid")
        end = strings.find(b"\0", offset, min(offset + 129, len(strings)))
        name = strings[offset:end] if end >= 0 else b""
        if not re.fullmatch(rb"[A-Za-z0-9_][A-Za-z0-9_+.-]{0,127}", name):
            raise NativeError("unsupported or unterminated ELF dependency soname")
        decoded = name.decode("ascii")
        if decoded in needed:
            raise NativeError("duplicate ELF dependency soname")
        needed.append(decoded)
    return NativeProjection(architecture, interpreter.decode("ascii"), tuple(needed),
                            hashlib.sha256(data).hexdigest(), len(data))
