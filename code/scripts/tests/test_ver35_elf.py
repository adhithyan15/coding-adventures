"""Harmless ELF metadata fixtures; none is executed or loaded."""

from __future__ import annotations

import hashlib
import struct
import sys
import unittest
from dataclasses import FrozenInstanceError
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_elf as elf

HEADER = "<16sHHIQQQIHHHHHH"
PROGRAM = "<IIQQQQQQ"
FIELDS = ("kind", "flags", "offset", "address", "physical", "filesz", "memsz", "alignment")


def fixture(*, architecture="x86_64", names=(b"libc.so.6",), tags=(), extra=(), phdr=True):
    machine, interpreter, _ = elf.PROFILES[architecture]
    strings, offsets = b"\0", []
    for name in names:
        offsets.append(len(strings))
        strings += name + b"\0"
    entries = [(1, offset) for offset in offsets] + [(5, 0x3000), (10, len(strings))] + list(tags) + [(0, 0)]
    dynamic = b"".join(struct.pack("<qQ", *entry) for entry in entries)
    data = bytearray(0x3000 + len(strings))
    programs = [
        (1, 5, 0, 0, 0, len(data), len(data), 4096),
        (3, 4, 0x300, 0x300, 0, len(interpreter) + 1, len(interpreter) + 1, 1),
        (2, 4, 0x400, 0x400, 0, len(dynamic), len(dynamic), 8),
    ]
    programs += list(extra)
    programs.append((0x6474E551, 6, 0, 0, 0, 0, 0, 0))
    if phdr:
        size = (len(programs) + 1) * 56
        programs.append((6, 4, 64, 64, 0, size, size, 8))
    ident = b"\x7fELF\x02\x01\x01" + bytes(9)
    struct.pack_into(HEADER, data, 0, ident, 3, machine, 1, 0x380, 64, 0, 0, 64, 56, len(programs), 0, 0, 0)
    for index, program in enumerate(programs):
        struct.pack_into(PROGRAM, data, 64 + index * 56, *program)
    data[0x300:0x300 + len(interpreter) + 1] = interpreter + b"\0"
    data[0x400:0x400 + len(dynamic)] = dynamic
    data[0x3000:] = strings
    return bytes(data)


def program(data, index, **changes):
    data = bytearray(data)
    values = list(struct.unpack_from(PROGRAM, data, 64 + index * 56))
    for key, value in changes.items():
        values[FIELDS.index(key)] = value
    struct.pack_into(PROGRAM, data, 64 + index * 56, *values)
    return bytes(data)


def header(data, index, value):
    data = bytearray(data)
    values = list(struct.unpack_from(HEADER, data))
    values[index] = value
    struct.pack_into(HEADER, data, 0, *values)
    return bytes(data)


class ElfTests(unittest.TestCase):
    def inspect(self, data, architecture="x86_64"):
        return elf.project_elf64(data, architecture=architecture)

    def refuse(self, data, architecture="x86_64"):
        with self.assertRaises(elf.NativeError):
            self.inspect(data, architecture)

    def test_both_profiles_preserve_exact_binary_identity_and_order(self):
        for architecture in elf.PROFILES:
            data = fixture(architecture=architecture, names=(b"libgcc_s.so.1", b"libc.so.6"))
            result = self.inspect(data, architecture)
            self.assertEqual(result.needed, ("libgcc_s.so.1", "libc.so.6"))
            self.assertEqual(result.interpreter, elf.PROFILES[architecture][1].decode())
            self.assertEqual(result.sha256, hashlib.sha256(data).hexdigest())
            self.assertEqual(result.length, len(data))
        self.assertEqual(self.inspect(fixture(names=(), phdr=False)).needed, ())

    def test_projection_has_closed_arguments_and_an_immutable_result(self):
        data = fixture()
        for key in ("backend", "filesystem", "loader", "runner", "max_file", "max_dynamic", "profile"):
            with self.subTest(key=key), self.assertRaises(TypeError):
                elf.project_elf64(data, architecture="x86_64", **{key: object()})
        result = self.inspect(data)
        self.assertEqual(result.needed, ("libc.so.6",))
        with self.assertRaises(FrozenInstanceError):
            result.sha256 = "invented"

    def test_source_is_immutable_bounded_and_expected_architecture_is_trusted(self):
        data = fixture()
        for value in [None, b"", data[:63], bytearray(data)]:
            self.refuse(value)
        for architecture in [None, [], "other", "aarch64"]:
            self.refuse(data, architecture)
        maximum = data+bytes(elf.MAX_FILE-len(data))
        self.assertEqual(self.inspect(maximum).length, 64*1024*1024)
        with self.assertRaisesRegex(elf.NativeError, "^invalid or oversized ELF input$"):
            self.inspect(maximum+b"x")

    def test_header_profile_and_program_table_bounds(self):
        data = fixture()
        for index, value in [
            (0, bytes(16)), (1, 1), (2, 0), (3, 2), (4, len(data) + 1),
            (5, 0), (5, (1 << 64) - 1), (7, 1), (8, 63), (9, 55),
            (10, 0), (10, 129),
        ]:
            with self.subTest(index=index, value=value):
                self.refuse(header(data, index, value))
        # Section-table claims are irrelevant to the loader projection.
        changed = header(header(header(data, 6, (1 << 64) - 1), 11, 65535), 12, 65535)
        self.assertEqual(self.inspect(changed).needed, self.inspect(data).needed)

    def test_segment_types_sizes_alignment_and_address_overflow(self):
        data = fixture()
        for changes in [
            {"kind": 0xDEADBEEF}, {"flags": 8}, {"filesz": len(data) + 1},
            {"memsz": elf.MAX_MEMORY + 1}, {"address": (1 << 64) - 1, "memsz": 2, "filesz": 1},
            {"alignment": 3}, {"alignment": 1 << 22},
            {"address": 1}, {"flags": 7}, {"offset": (1 << 64) - 1},
        ]:
            with self.subTest(changes=changes):
                self.refuse(program(data, 0, **changes))
        self.refuse(program(data, 1, memsz=0))
        # The stack header must never request execute authority.
        self.refuse(fixture(extra=[(0x6474E551, 7, 0, 0, 0, 0, 0, 0)]))

    def test_logical_and_rounded_load_aliases_are_refused(self):
        for address, offset in [(0x2000, 0x2000), (0x3800, 0x2800)]:
            self.refuse(fixture(extra=[(1, 4, offset, address, 0, 16, 16, 4096)]))
        data = fixture(extra=[(1, 4, 0x2000, elf.MAX_MEMORY + 4096, 0, 16, 16, 4096)])
        self.refuse(program(data, 0, memsz=elf.MAX_MEMORY))

    def test_header_and_loader_program_tables_must_agree(self):
        data = fixture()
        self.refuse(program(data, 0, flags=1))
        self.refuse(program(data, 4, address=65))
        self.refuse(program(data, 4, filesz=1))
        self.refuse(fixture(extra=[(6, 4, 64, 64, 0, 280, 280, 8)]))
        self.refuse(program(data, 0, kind=4))

    def test_program_table_file_alias_cannot_change_loader_selection(self):
        # Metadata only: a disjoint virtual mapping still aliases e_phoff's
        # source bytes. Never execute this fixture; refuse the ambiguous view.
        self.refuse(fixture(extra=[(1, 4, 64, 0x10040, 0, 336, 336, 4096)]))
        self.refuse(fixture(extra=[(1, 4, 64, 0x10040, 0, 1, 1, 4096)]))
        data = fixture(extra=[(1, 4, 0x2000, 0x8000, 0, 16, 16, 4096)])
        changed = bytearray(data)
        first, last = changed[64:120], changed[64 + 3 * 56:64 + 4 * 56]
        changed[64:120], changed[64 + 3 * 56:64 + 4 * 56] = last, first
        self.refuse(bytes(changed))

    def test_missing_or_duplicate_stack_permissions_are_not_assumed_safe(self):
        self.refuse(program(fixture(), 3, kind=4))
        self.refuse(fixture(extra=[(0x6474E551, 6, 0, 0, 0, 0, 0, 0)]))

    def test_unique_reviewed_interpreter_and_dynamic_mapping(self):
        data = fixture()
        self.refuse(program(data, 1, kind=4))
        self.refuse(program(data, 2, kind=4))
        self.refuse(program(data, 1, filesz=1))
        self.refuse(program(data, 1, filesz=257, memsz=257))
        self.refuse(program(data, 1, memsz=256))
        changed = bytearray(data)
        changed[0x301] ^= 1
        self.refuse(bytes(changed))
        for changes in [{"offset": 0x410}, {"filesz": 17}, {"filesz": 0},
                        {"memsz": 100}, {"address": 0xFFFF}]:
            self.refuse(program(data, 2, **changes))
        # The fixture's zero-filled gap extends to the string table at0x3000.
        # A 512-slot table from0x400 ends at0x2400: its existing DT_NULL and
        # literal zero padding form a real valid maximum without changing a
        # code-owned limit or overlapping the strings. One more slot still
        # fits the original file and LOAD mapping, isolating the table guard.
        maximum = 512*16
        self.assertEqual(self.inspect(program(data, 2, filesz=maximum, memsz=maximum)).needed, ("libc.so.6",))
        with self.assertRaisesRegex(elf.NativeError, "^ELF dynamic segment is invalid$"):
            self.inspect(program(data, 2, filesz=maximum+16, memsz=maximum+16))

    def test_dynamic_directives_flags_duplicates_and_hidden_trailing_data(self):
        for tag, value in [(15, 1), (29, 1), (22, 0), (0x6FFFFEFB, 1), (0x7FFFFFFF, 1),
                           (30, 4), (0x6FFFFFFB, 128), (21, 1), (5, 0x3000)]:
            self.refuse(fixture(tags=[(tag, value)]))
        self.inspect(fixture(tags=[(30, 8), (0x6FFFFFFB, 0x08000001), (21, 0)]))
        data = fixture()
        dynamic = struct.unpack_from(PROGRAM, data, 64 + 2 * 56)
        end = 0x400 + dynamic[5]
        changed = bytearray(data)
        struct.pack_into("<qQ", changed, end - 16, 0, 1)
        self.refuse(bytes(changed))
        changed = bytearray(data)
        struct.pack_into("<qQ", changed, end - 16, 12, 0)
        self.refuse(bytes(changed))
        self.refuse(program(data, 2, filesz=dynamic[5] + 16, memsz=dynamic[5] + 16)[:end] + b"\x01" + data[end + 1:])

    def test_needed_names_are_sonames_not_search_paths(self):
        for name in [b"", b"../lib.so", b"/lib.so", b"lib\\name", b"$ORIGIN", b"\xff", b"lib\nname", b"x" * 129]:
            self.refuse(fixture(names=[name]))
        self.refuse(fixture(names=[b"libc.so.6", b"libc.so.6"]))
        self.refuse(fixture(names=[f"lib{i}.so".encode() for i in range(33)]))
        self.inspect(fixture(names=[b"x" * 128]))

    def test_string_table_bounds_missing_tags_and_termination(self):
        data = fixture()
        for tag_index, tag, value in [(0, 1, 1 << 63), (1, 5, 0xFFFF), (2, 10, 0), (2, 10, elf.MAX_STRINGS + 1)]:
            changed = bytearray(data)
            struct.pack_into("<qQ", changed, 0x400 + tag_index * 16, tag, value)
            self.refuse(bytes(changed))
        for index in [0x3000, len(data) - 1]:
            changed = bytearray(data)
            changed[index] = 1
            self.refuse(bytes(changed))
        changed = bytearray(data)
        struct.pack_into("<qQ", changed, 0x410, 0, 0)
        changed[0x420:0x440] = bytes(32)
        self.refuse(bytes(changed))

    def test_mapping_rejects_ambiguity_without_allocating_from_metadata(self):
        segment = elf._Segment(1, 4, 0, 0, 100, 100, 1)
        with self.assertRaises(elf.NativeError):
            elf._mapping([segment, segment], 1, 1)
        with self.assertRaises(elf.NativeError):
            elf._slice(b"small", -1, 1)


if __name__ == "__main__":
    unittest.main()
