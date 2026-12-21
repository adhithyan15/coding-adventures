"""Independent raw framing fixtures are bytes, never executed LLVM inputs."""

from __future__ import annotations

import dataclasses
import hashlib
import json
import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_elf_coverage_sections as sections
import ver35_coverage_envelopes as data


def maps(names=(b"opaque-names",), *, version=6, count=0, coverage=0, final_padding=False):
    result = bytearray()
    for index, blob in enumerate(names):
        result.extend(struct.pack("<IIII", count, len(blob), coverage, version)+blob)
        if index+1 < len(names) or final_padding:
            result.extend(bytes(-len(result) % 8))
    return bytes(result)


def functions(bodies=(b"opaque-mapping",), *, refs=(1, 2, 3), final_padding=False):
    result = bytearray()
    for index, blob in enumerate(bodies):
        # Independent packed public layout: 8+4+8+8=28 header bytes.
        result.extend(struct.pack("<QIQQ", refs[0], len(blob), refs[1], refs[2])+blob)
        if index+1 < len(bodies) or final_padding:
            result.extend(bytes(-len(result) % 8))
    return bytes(result)


def fixture(*, map_data=None, function_data=None, names=b"opaque-profile", extra=()):
    entries = (("__llvm_covmap", maps() if map_data is None else map_data, 1),
               ("__llvm_covfun", functions() if function_data is None else function_data, 1),
               ("__llvm_prf_names", names, 1), *extra)
    raw = sections.fixture(entries)
    for index in (2, 3):
        raw = sections.row(raw, index, alignment=8)
    return raw


def distribute(total, count, first):
    quotient, remainder = divmod(total-first, count-1)
    return (first, *(quotient+int(index < remainder) for index in range(count-1)))


class CoverageEnvelopeTests(unittest.TestCase):
    def refuse(self, payload, message=None):
        with self.assertRaises(data.CoverageEnvelopeError) as error:
            data.decode_coverage_envelopes(payload)
        if message:
            self.assertEqual(str(error.exception), message)
        for private in ("private_marker", "__llvm", "/input", "opaque-names"):
            self.assertNotIn(private, str(error.exception))

    def test_original_headers_opaque_payloads_offsets_and_portable_identity(self):
        raw = fixture(map_data=maps((b"private_marker", b"second")),
                      function_data=functions((b"body", b""), refs=(2**64-1, 2**63, 0)))
        result = data.decode_coverage_envelopes(raw)
        self.assertIs(result.sections.payload, raw)
        self.assertEqual([row.filenames for row in result.modules], [b"private_marker", b"second"])
        self.assertEqual([row.mapping for row in result.functions], [b"body", b""])
        self.assertEqual(result.functions[0].name_ref, 2**64-1)
        self.assertEqual(result.functions[1].name_ref, 2**64-1)  # no silent dedup
        selected = {row.header.name: row for row in result.sections.selected}
        self.assertEqual(result.modules[0].file_offset, selected["__llvm_covmap"].header.offset)
        self.assertEqual(result.functions[0].file_offset, selected["__llvm_covfun"].header.offset)
        for row in result.modules:
            self.assertEqual(raw[row.file_offset:row.file_offset+16], row.header)
            self.assertEqual(struct.unpack("<IIII", row.header), (0, len(row.filenames), 0, 6))
        for row in result.functions:
            self.assertEqual(raw[row.file_offset:row.file_offset+28], row.header)
            self.assertEqual(struct.unpack("<QIQQ", row.header), (2**64-1, len(row.mapping), 2**63, 0))
        described = result.describe()
        self.assertEqual(described["identity"], {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()})
        self.assertEqual(described["functions"][0]["name_ref_hex"], "ffffffffffffffff")
        self.assertEqual(described["functions"][0]["function_hash_hex"], "8000000000000000")
        self.assertEqual(described["functions"][0]["filenames_ref_hex"], "0000000000000000")
        self.assertNotIn("private_marker", json.dumps(described))
        self.assertEqual(described["raw_counts"], {"modules": 2, "function_envelopes": 2})
        self.assertEqual(described["raw_version_word"], 6)
        for key in ("mapping_completeness", "function_universe", "instruction_universe", "source_span_binding", "complete_effects"):
            self.assertEqual(described[key], "not-established")
        self.assertEqual(described["eligibility"], "not-evaluated")
        self.assertEqual(described["reference_resolution"], "not-performed")
        described["modules"].clear()
        self.assertEqual(len(result.describe()["modules"]), 2)
        for owner, key in ((result, "modules"), (result.modules[0], "filenames"), (result.functions[0], "mapping")):
            with self.assertRaises(dataclasses.FrozenInstanceError):
                setattr(owner, key, None)

    def test_final_absent_partial_full_padding_and_multiple_records(self):
        for count in (1, 2):
            for padding in range(8):
                map_raw = maps((b"n",)*count)+bytes(padding)
                func_raw = functions((b"",)*count)+bytes(padding)
                with self.subTest(count=count, padding=padding):
                    result = data.decode_coverage_envelopes(fixture(map_data=map_raw))
                    self.assertEqual(result.modules[-1].padding, bytes(padding))
                    # A zero-body function ends at28 mod8, so only0..4 bytes
                    # are final alignment padding; excess starts a new header.
                    if padding <= 4:
                        result = data.decode_coverage_envelopes(fixture(function_data=func_raw))
                        self.assertEqual(result.functions[-1].padding, bytes(padding))
                    else:
                        self.refuse(fixture(function_data=func_raw), "raw coverage function header is truncated")

    def test_required_roles_families_alignment_and_original_profile_refusals(self):
        for payload in (sections.fixture(()), fixture(map_data=b""), fixture(function_data=b""), fixture(names=b"")):
            self.refuse(payload, "raw coverage classic roles differ")
        for name in ("__llvm_covdata", "__llvm_covnames", "__llvm_covinit"):
            self.refuse(fixture(extra=((name, b"", 1),)), "raw coverage classic roles differ")
        raw = fixture()
        for index in (2, 3):
            self.refuse(sections.row(raw, index, alignment=1), "raw coverage section alignment differs")
            offset = sections.values(raw, index)[4]
            self.refuse(sections.row(raw, index, offset=offset+1), "raw coverage section alignment differs")
        self.refuse(sections.row(raw, 4, alignment=8), "raw coverage section alignment differs")
        self.refuse(sections.row(raw, 2, flags=4), "raw coverage section admission refused")
        self.refuse(sections.loader_data.header(raw, 1, 1), "raw coverage section admission refused")

    def test_closed_actual_type_file_boundary_and_no_knobs(self):
        class Spoof:
            @property
            def __class__(self):
                raise AssertionError("actual type only")

            def __len__(self):
                raise AssertionError("no user callback")

        raw = fixture()
        for value in (None, True, "ELF", bytearray(raw), memoryview(raw), Spoof(), b"", raw[:63], b"x"*(8*1024*1024+1)):
            self.refuse(value, "raw coverage section admission refused")
        for key in ("architecture", "version", "parser", "backend", "max_records", "source"):
            with self.assertRaises(TypeError):
                data.decode_coverage_envelopes(raw, **{key: object()})

    def test_module_reserved_version_size_truncation_and_padding_refusals(self):
        for word, value in ((0, 1), (0, 2**32-1), (2, 1), (3, 0), (3, 5), (3, 7)):
            raw = bytearray(maps())
            struct.pack_into("<I", raw, word*4, value)
            self.refuse(fixture(map_data=bytes(raw)), "raw coverage module profile differs")
        self.refuse(fixture(map_data=struct.pack("<IIII", 0, 0, 0, 6)), "raw coverage filename bytes exceed bounds")
        self.refuse(fixture(map_data=maps()[:15]), "raw coverage module header is truncated")
        self.refuse(fixture(map_data=maps()[:-1]), "raw coverage module payload is truncated")
        self.refuse(fixture(map_data=maps((b"n",))+b"x"), "raw coverage padding differs")
        self.refuse(fixture(map_data=maps((b"n",), final_padding=True)+b"x"), "raw coverage module header is truncated")
        self.refuse(fixture(map_data=maps((b"n",))+bytes(8)), "raw coverage module header is truncated")

    def test_function_size_truncation_and_padding_refusals(self):
        self.refuse(fixture(function_data=functions()[:27]), "raw coverage function header is truncated")
        self.refuse(fixture(function_data=functions()[:-1]), "raw coverage function payload is truncated")
        self.refuse(fixture(function_data=functions((b"",))+b"x"), "raw coverage padding differs")
        self.refuse(fixture(function_data=functions((b"",), final_padding=True)+b"x"), "raw coverage function header is truncated")
        self.refuse(fixture(function_data=functions((b"",))+bytes(5)), "raw coverage function header is truncated")
        huge = struct.pack("<QIQQ", 0, 2**32-1, 0, 0)
        self.refuse(fixture(function_data=huge), "raw coverage mapping bytes exceed bounds")

    def test_real_module_count_boundary_and_one_over_before_later_profile(self):
        self.assertEqual(len(data.decode_coverage_envelopes(fixture(map_data=maps((b"n",)*64))).modules), 64)
        raw = maps((b"n",)*64, final_padding=True)+struct.pack("<IIII", 0, 1, 0, 99)+b"n"
        self.refuse(fixture(map_data=raw), "raw coverage module count exceeds bounds")

    def test_real_function_count_boundary_and_one_over_before_later_size(self):
        self.assertEqual(len(data.decode_coverage_envelopes(fixture(function_data=functions((b"",)*4096))).functions), 4096)
        raw = functions((b"",)*4096, final_padding=True)+struct.pack("<QIQQ", 0, 2**32-1, 0, 0)
        self.refuse(fixture(function_data=raw), "raw coverage function count exceeds bounds")

    def test_real_per_blob_limits_and_one_over(self):
        result = data.decode_coverage_envelopes(fixture(map_data=maps((b"n"*65536,)), function_data=functions((b"f"*65536,)), names=b"p"*65536))
        self.assertEqual((len(result.modules[0].filenames), len(result.functions[0].mapping), len(result.profile_names)), (65536,)*3)
        self.refuse(fixture(map_data=maps((b"n"*65537,))), "raw coverage filename bytes exceed bounds")
        self.refuse(fixture(function_data=functions((b"f"*65537,))), "raw coverage mapping bytes exceed bounds")
        self.refuse(fixture(names=b"p"*65537), "raw coverage profile names exceed bounds")

    def test_real_aggregate_bounds_and_one_over_before_payload_slicing(self):
        names = (b"n"*65536,)*8
        self.assertEqual(sum(len(x.filenames) for x in data.decode_coverage_envelopes(fixture(map_data=maps(names))).modules), 512*1024)
        self.refuse(fixture(map_data=maps((*names, b"n"))), "raw coverage aggregate filenames exceed bounds")
        bodies = (b"f"*65536,)*16
        self.assertEqual(sum(len(x.mapping) for x in data.decode_coverage_envelopes(fixture(function_data=functions(bodies))).functions), 1024*1024)
        self.refuse(fixture(function_data=functions((*bodies, b"f"))), "raw coverage aggregate mappings exceed bounds")

    def test_complete_combined_maximum_has_no_unrelated_outer_refusal(self):
        names = tuple(b"n"*size for size in distribute(512*1024, 64, 65536))
        bodies = tuple(b"f"*size for size in distribute(1024*1024, 4096, 65536))
        raw = fixture(map_data=maps(names), function_data=functions(bodies), names=b"p"*65536)
        value = data.decode_coverage_envelopes(raw)
        self.assertEqual((len(value.modules), len(value.functions)), (64, 4096))
        self.assertEqual(sum(len(x.filenames) for x in value.modules), 512*1024)
        self.assertEqual(sum(len(x.mapping) for x in value.functions), 1024*1024)
        self.assertEqual(len(value.profile_names), 65536)
        self.assertLess(sum(len(x.payload) for x in value.sections.selected), 2*1024*1024)
        self.assertLess(len(raw), 8*1024*1024)


if __name__ == "__main__":
    unittest.main()
