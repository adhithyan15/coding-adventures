"""Synthetic metadata fixtures are never executed, loaded or decompressed."""

from __future__ import annotations

import dataclasses
import hashlib
import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_elf as loader_data
import ver35_elf_coverage_sections as data

FIELDS = ("name_offset", "kind", "flags", "address", "offset", "size", "link", "info", "alignment", "entry_size")
DEFAULT = (("__llvm_covmap", b"map!", 1), ("__llvm_covfun", b"fun!", 1), ("__llvm_prf_names", b"opaque", 1),
           (".vendor.data", b"meta", 0x60000001), (".bss.fixture", 32, 8))


def fixture(entries=DEFAULT, *, name_size=None, architecture="x86_64"):
    # Literal independent ELF64 layout; the existing complete loader fixture
    # supplies only its already-tested runtime headers/dynamic string roles.
    payload = bytearray(loader_data.fixture(architecture=architecture))
    payload.extend(b"\0"*(-len(payload) % 8))
    strings, offsets = b"\0", []
    for name in (".shstrtab", *(row[0] for row in entries)):
        offsets.append(len(strings))
        strings += name.encode("ascii")+b"\0"
    if name_size is not None:
        assert name_size >= len(strings)
        strings += b"\0"*(name_size-len(strings))
    start = len(payload)
    payload.extend(strings)
    rows = [(0,)*10, (offsets[0], 3, 0, 0, start, len(strings), 0, 0, 1, 0)]
    for index, (_, raw, kind) in enumerate(entries):
        payload.extend(b"\0"*(-len(payload) % 8))
        offset = len(payload)
        size = raw if kind == 8 else len(raw)
        if kind != 8:
            payload.extend(raw)
        rows.append((offsets[index+1], kind, 0, 0, offset, size, 0, 0, 1, 0))
    payload.extend(b"\0"*(-len(payload) % 8))
    table = len(payload)
    for row in rows:
        payload.extend(struct.pack("<IIQQQQIIQQ", *row))
    result = loader_data.header(bytes(payload), 6, table)
    for index, value in ((11, 64), (12, len(rows)), (13, 1)):
        result = loader_data.header(result, index, value)
    return result


def row(payload, index, **changes):
    result = bytearray(payload)
    offset = struct.unpack_from(loader_data.HEADER, payload)[6]+index*64
    values = list(struct.unpack_from("<IIQQQQIIQQ", payload, offset))
    for name, value in changes.items():
        values[FIELDS.index(name)] = value
    struct.pack_into("<IIQQQQIIQQ", result, offset, *values)
    return bytes(result)


def values(payload, index):
    offset = struct.unpack_from(loader_data.HEADER, payload)[6]+index*64
    return struct.unpack_from("<IIQQQQIIQQ", payload, offset)


class CoverageSectionTests(unittest.TestCase):
    def refuse(self, payload, message=None):
        with self.assertRaises(data.CoverageSectionsError) as error:
            data.decode_coverage_sections(payload)
        if message:
            self.assertEqual(str(error.exception), message)
        for private in ("private_marker", "__llvm", ".vendor", "/input"):
            self.assertNotIn(private, str(error.exception))

    def test_complete_original_headers_payloads_nobits_and_identity_retained(self):
        payload = fixture()
        result = data.decode_coverage_sections(payload)
        self.assertIs(result.payload, payload)
        self.assertEqual(result.loader.needed, ("libc.so.6",))
        self.assertEqual(len(result.sections), 7)
        self.assertEqual(result.sections[0].name, "")
        self.assertEqual([r.header.name for r in result.selected], ["__llvm_covmap", "__llvm_covfun", "__llvm_prf_names"])
        self.assertEqual([r.payload for r in result.selected], [b"map!", b"fun!", b"opaque"])
        self.assertEqual((result.sections[-1].kind, result.sections[-1].size), (8, 32))
        described = result.describe()
        self.assertEqual(described["identity"], {"length": len(payload), "sha256": hashlib.sha256(payload).hexdigest()})
        self.assertEqual(described["selected"][0]["sha256"], hashlib.sha256(b"map!").hexdigest())
        self.assertEqual(described["name_table"]["index"], 1)
        self.assertEqual(len(described["sections"]), len(result.sections))
        self.assertEqual(described["status"], "data-only")
        self.assertEqual(described["raw_mapping_version"], "not-admitted")
        self.assertEqual(described["mapping_completeness"], "not-established")
        self.assertEqual(described["eligibility"], "not-evaluated")
        for owner, key in ((result, "payload"), (result.sections[1], "size"), (result.selected[0], "payload")):
            with self.assertRaises(dataclasses.FrozenInstanceError):
                setattr(owner, key, None)
        opaque = row(payload, 5, flags=42, info=123456, link=1, alignment=16, entry_size=7)
        self.assertEqual(data.decode_coverage_sections(opaque).sections[5].info, 123456)

    def test_new_known_layout_names_and_empty_vs_absent_are_explicit(self):
        names = ("__llvm_covmap", "__llvm_covfun", "__llvm_covdata", "__llvm_covnames", "__llvm_covinit", "__llvm_prf_names")
        result = data.decode_coverage_sections(fixture(tuple((name, b"", 1) for name in names)))
        self.assertEqual(tuple(row.header.name for row in result.selected), names)
        self.assertEqual(tuple(row.payload for row in result.selected), (b"",)*6)
        self.assertEqual(result.describe()["absent_known_names"], [])
        empty = data.decode_coverage_sections(fixture(()))
        self.assertEqual(empty.selected, ())
        self.assertEqual(tuple(empty.describe()["absent_known_names"]), names)
        self.assertEqual(empty.describe()["mapping_completeness"], "not-established")

    def test_closed_byte_api_and_actual_file_bound(self):
        payload = fixture()
        maximum = payload+b"\0"*(data.MAX_FILE-len(payload))
        self.assertEqual(data.decode_coverage_sections(maximum).loader.length, data.MAX_FILE)
        for bad in (None, True, "ELF", b"", payload[:63], bytearray(payload), memoryview(payload), maximum+b"x"):
            self.refuse(bad, "coverage section original bytes exceed bounds")
        for key in ("architecture", "source", "backend", "parser", "max_file", "command"):
            with self.assertRaises(TypeError):
                data.decode_coverage_sections(payload, **{key: object()})
        self.assertEqual(data.decode_coverage_sections(payload).selected[0].payload, b"map!")

    def test_loader_refuses_before_section_work_and_old_profile_ignores_sections(self):
        payload = fixture()
        for bad in (fixture(architecture="aarch64"), loader_data.header(payload, 1, 1), loader_data.program(payload, 0, flags=7)):
            # Both the loader and section table are invalid. The fixed loader
            # refusal identifies the first admission boundary without replacing
            # any imported function or global interpreter service.
            self.refuse(loader_data.header(bad, 6, (1 << 64)-8), "coverage section loader profile refused")
        changed = loader_data.header(payload, 6, (1 << 64)-8)
        self.assertEqual(data.native.project_elf64(changed, architecture="x86_64").needed, ("libc.so.6",))
        self.refuse(changed)

    def test_table_stride_index_null_header_and_file_range_refuse(self):
        payload = fixture()
        count = struct.unpack_from(loader_data.HEADER, payload)[12]
        for index, value in ((6, 0), (6, 65), (6, (1 << 64)-8), (11, 0), (11, 63),
                             (12, 0), (12, 1), (12, 257), (13, 0), (13, count), (13, 65535)):
            with self.subTest(index=index, value=value):
                self.refuse(loader_data.header(payload, index, value))
        self.refuse(row(payload, 0, size=1))
        self.refuse(loader_data.header(payload, 6, 64), "coverage section table aliases headers or extends null entry")
        self.refuse(payload[:-1], "coverage section file range differs")

    def test_real_section_count_boundary_and_one_over(self):
        entries = tuple(("s"+str(index), b"", 1) for index in range(254))
        self.assertEqual(len(data.decode_coverage_sections(fixture(entries)).sections), 256)
        over = fixture((*entries, ("extra", b"", 1)))
        self.assertLess(len(over), data.MAX_FILE)
        # A second invalid premise would fail later name decoding: the count
        # refusal still wins. No test changes the reader's implementation.
        over = row(over, 2, name_offset=65535)
        self.refuse(over, "coverage section table profile differs")

    def test_name_table_profile_termination_and_real_byte_boundary(self):
        self.assertEqual(data.decode_coverage_sections(fixture(name_size=64*1024)).sections[1].size, 64*1024)
        self.refuse(fixture(name_size=64*1024+1), "coverage section name table profile differs")
        payload = fixture()
        for changes in ({"kind": 1}, {"flags": 1}, {"address": 1}, {"link": 1}, {"info": 1},
                        {"alignment": 0}, {"entry_size": 1}, {"size": 0}, {"offset": len(payload)+1}):
            with self.subTest(changes=changes):
                self.refuse(row(payload, 1, **changes))
        names = values(payload, 1)
        for offset in (names[4], names[4]+names[5]-1):
            changed = bytearray(payload)
            changed[offset] = 65
            self.refuse(bytes(changed), "coverage section name table terminator differs")
        self.refuse(row(payload, 1, offset=0), "coverage section overlaps header metadata")

    def test_real_name_length_suffix_sharing_and_bad_offsets_encoding(self):
        self.assertEqual(data.decode_coverage_sections(fixture((("s"*128, b"x", 1),))).sections[2].name, "s"*128)
        self.refuse(fixture((("s"*129, b"x", 1),)), "coverage section name bytes refused")
        payload = fixture(((".long.tail", b"a", 1), (".tail", b"b", 1)))
        offset = values(payload, 2)[0]+5
        shared = row(payload, 3, name_offset=offset)
        result = data.decode_coverage_sections(shared)
        self.assertEqual((result.sections[3].name, result.sections[3].name_offset), (".tail", offset))
        self.assertEqual(result.payload, shared)
        self.refuse(row(payload, 3, name_offset=values(payload, 2)[0]), "coverage section header fields or names differ")
        self.refuse(row(payload, 2, name_offset=0), "coverage section name bytes refused")
        self.refuse(row(payload, 2, name_offset=values(payload, 1)[5]), "coverage section name offset differs")
        changed = bytearray(payload)
        changed[values(payload, 1)[4]+values(payload, 2)[0]] = 255
        self.refuse(bytes(changed), "coverage section name bytes refused")

    def test_unknown_coverage_names_selected_types_flags_and_entry_size_refuse(self):
        for name in ("__llvm_covfuture", ".llvm_covmap", "__llvm_covmap.extra"):
            self.refuse(fixture(((name, b"x", 1),)), "coverage section namespace is unsupported")
        payload = fixture()
        for changes in ({"kind": 3}, {"kind": 8}, {"flags": 0x800}, {"flags": 4}, {"entry_size": 1}):
            with self.subTest(changes=changes):
                self.refuse(row(payload, 2, **changes), "coverage section selected encoding is unsupported")
        # Writable/address declarations remain opaque metadata, not memory or
        # runtime mapping qualification. Only the original file bytes are read.
        retained = data.decode_coverage_sections(row(payload, 2, flags=3, address=0x1000, info=7))
        self.assertEqual((retained.selected[0].header.flags, retained.selected[0].header.info), (3, 7))
        self.assertEqual(retained.describe()["virtual_section_mapping"], "not-established")

    def test_header_link_alignment_address_and_file_extents_are_bounded(self):
        payload = fixture()
        for changes in ({"kind": 0}, {"link": 7}, {"alignment": 3}, {"address": (1 << 64)-1},
                        {"offset": len(payload)+1}, {"size": len(payload)}):
            with self.subTest(changes=changes):
                self.refuse(row(payload, 2, **changes))
        header = struct.unpack_from(loader_data.HEADER, payload)
        for offset in (0, header[5], header[6]):
            self.refuse(row(payload, 2, offset=offset), "coverage section overlaps header metadata")
        for offset in (values(payload, 1)[4], values(payload, 3)[4]):
            self.refuse(row(payload, 2, offset=offset), "coverage section file extents overlap")
        self.assertEqual(data.decode_coverage_sections(row(payload, 6, size=512*1024*1024)).sections[6].size, 512*1024*1024)
        self.refuse(row(payload, 6, size=512*1024*1024+1), "coverage section virtual extent exceeds profile")
        self.refuse(row(payload, 6, offset=len(payload)+1), "coverage section virtual extent exceeds profile")

    def test_actual_selected_aggregate_boundary_and_one_over_before_slices(self):
        entries = (("__llvm_covmap", b"a"*(2*1024*1024-1), 1), ("__llvm_prf_names", b"b", 1))
        result = data.decode_coverage_sections(fixture(entries))
        self.assertEqual(sum(len(row.payload) for row in result.selected), 2*1024*1024)
        over = fixture((entries[0], ("__llvm_prf_names", b"bb", 1)))
        self.assertLess(len(over), data.MAX_FILE)
        self.refuse(over, "coverage section selected bytes exceed bounds")


if __name__ == "__main__":
    unittest.main()
