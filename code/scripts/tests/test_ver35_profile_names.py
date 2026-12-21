"""Independent byte framing; reported names never become host authority."""

from __future__ import annotations

import dataclasses
import hashlib
import json
import sys
import unittest
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_coverage_envelopes as envelopes
import ver35_profile_names as data


def var(value):
    result = bytearray()
    while value >= 128:
        result.append((value & 127) | 128)
        value >>= 7
    result.append(value)
    return bytes(result)


def block(content, *, compressed=False, declared=None, body=None):
    if body is None:
        body = zlib.compress(content) if compressed else content
    size = len(content) if declared is None else declared
    return var(size)+var(len(body) if compressed else 0)+body


def wire(names=(b"/private_marker/../opaque", b"reported-name"), *, compressed=False):
    return block(b"\x01".join(names), compressed=compressed)


def fixture(names=None):
    return envelopes.fixture(names=wire() if names is None else names)


def names_for_size(count, size, first=None):
    # Separators cost exactly count-1; distribute the remaining actual bytes.
    result = [] if first is None else [b"p"*first]
    remaining = size-(count-1)-sum(map(len, result))
    quotient, remainder = divmod(remaining, count-len(result))
    for index in range(count-len(result)):
        length = quotient+int(index < remainder)
        marker = f"{index:04d}".encode()
        assert len(marker) <= length <= 4096
        result.append(marker+b"x"*(length-len(marker)))
    assert len(result) == count and len(b"\x01".join(result)) == size
    return tuple(result)


class ProfileNameTests(unittest.TestCase):
    def refuse(self, payload, message=None):
        with self.assertRaises(data.ProfileNameError) as error:
            data.decode_profile_names(payload)
        if message:
            self.assertEqual(str(error.exception), message)
        for private in ("private_marker", "/input", "reported-name", "zlib"):
            self.assertNotIn(private, str(error.exception))

    def test_literal_compressed_offsets_original_derived_private_frozen(self):
        names = (b"/private_marker/../opaque", b"reported-name")
        first, second = wire(names), wire(names, compressed=True)
        raw = fixture(first+b"\0"*13+second+b"\0"*3)
        value = data.decode_profile_names(raw)
        self.assertIs(value.envelopes.sections.payload, raw)
        self.assertEqual(tuple(row.names for row in value.blocks), (names, names))
        self.assertEqual(tuple(row.compression for row in value.blocks), ("literal", "zlib"))
        self.assertEqual(tuple(row.offset for row in value.blocks), (0, len(first)+13))
        for row, original, padding in zip(value.blocks, (first, second), (13, 3), strict=True):
            self.assertEqual(row.encoded, original)
            self.assertEqual(row.header+row.body, original)
            self.assertEqual(row.decoded, b"\x01".join(names))
            self.assertEqual(row.padding, bytes(padding))
            self.assertEqual(raw[row.file_offset:row.file_offset+len(original)], original)
            self.assertEqual(row.header, var(len(row.decoded))+var(row.compressed_size))
        described = value.describe()
        self.assertEqual(described["identity"], {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()})
        self.assertEqual(described["reported_name_count"], 4)
        self.assertEqual(described["block_count"], 2)
        self.assertEqual(described["blocks"][0]["decoded"]["identity_scope"], "derived-profile-name-payload")
        self.assertEqual(described["blocks"][0]["names"][0]["kind"], "reported-profile-name-bytes")
        self.assertNotIn("private_marker", json.dumps(described))
        self.assertNotIn("reported-name", json.dumps(described))
        for key in ("reference_resolution", "demangling", "path_resolution", "filename_decoding"):
            self.assertEqual(described[key], "not-performed")
        for key in ("function_universe", "mapping_completeness", "complete_effects", "source_span_binding"):
            self.assertEqual(described[key], "not-established")
        self.assertEqual(described["eligibility"], "not-evaluated")
        described["blocks"][0]["names"].clear()
        self.assertEqual(len(value.describe()["blocks"][0]["names"]), 2)
        for owner, key in ((value, "blocks"), (value.blocks[0], "names")):
            with self.assertRaises(dataclasses.FrozenInstanceError):
                setattr(owner, key, None)

    def test_binary_duplicate_labels_and_zero_body_bytes_are_not_padding(self):
        names = (b"\xff\0\xfe", b"\0", b"a/../b", b"a/../b")
        for compressed in (False, True):
            for padding in (0, 1, 7, 127):
                value = data.decode_profile_names(fixture(wire(names, compressed=compressed)+bytes(padding)))
                self.assertEqual(value.blocks[0].names, names)
                self.assertEqual(value.blocks[0].padding, bytes(padding))
        # The entire remaining fixed wire budget may be zero framing padding.
        encoded = wire((b"x",))
        value = data.decode_profile_names(fixture(encoded+bytes(65536-len(encoded))))
        self.assertEqual(len(value.blocks[0].padding), 65536-len(encoded))
        self.refuse(fixture(b"\0"+encoded), "raw profile decoded bytes exceed bounds")

    def test_original_byte_profile_and_closed_api(self):
        for value in (None, True, b"", "ELF", bytearray(fixture()), memoryview(fixture()), envelopes.sections.fixture(())):
            self.refuse(value, "raw profile envelope admission refused")
        self.refuse(fixture(b""), "raw profile envelope admission refused")
        self.refuse(fixture(b"x"*65537), "raw profile envelope admission refused")
        for key in ("backend", "inflater", "parser", "directory", "version", "max_names", "source"):
            with self.assertRaises(TypeError):
                data.decode_profile_names(fixture(), **{key: object()})

    def test_canonical_truncated_overflow_and_full_unsigned_integers(self):
        for encoded in (b"\x80", b"\x81\0", b"\x80"*10+b"\0", b"\xff"*9+b"\x02", b"\x01\x80", b"\x01\x80\0a"):
            self.refuse(fixture(encoded), "raw profile integer encoding refused")
        self.refuse(fixture(var(2**64-1)+b"\0"), "raw profile decoded bytes exceed bounds")
        self.refuse(fixture(b"\x01"+var(2**64-1)), "raw profile wire extent differs")
        for size in (127, 128, 4096, 16384):
            names = (b"a"*size,) if size <= 4096 else names_for_size(8, size)
            self.assertEqual(data.decode_profile_names(fixture(wire(names))).blocks[0].names, names)

    def test_complete_wire_extents_and_all_headers_before_inflation(self):
        for encoded in (b"\x01\0", b"\x01\x02x", wire((b"a",))+b"\x02\0x"):
            self.refuse(fixture(encoded), "raw profile wire extent differs")
        bad_first = block(b"a", compressed=True, body=b"x")
        self.refuse(fixture(bad_first+b"\x80"), "raw profile integer encoding refused")
        self.refuse(fixture(wire((b"a",))+b"\0\xff"), "raw profile integer encoding refused")

    def test_actual_block_count_cap_and_plus_one_before_inflation(self):
        encoded = wire((b"x",))
        self.assertEqual(len(data.decode_profile_names(fixture(encoded*64)).blocks), 64)
        self.refuse(fixture(encoded*65), "raw profile block count exceeds bounds")
        bad_first = block(b"x", compressed=True, body=b"x")
        self.refuse(fixture(bad_first+encoded*64), "raw profile block count exceeds bounds")

    def test_actual_decoded_block_maximum_and_literal_wire_constraint(self):
        names = names_for_size(16, 65536, first=4096)
        self.assertEqual(len(data.decode_profile_names(fixture(wire(names, compressed=True))).blocks[0].decoded), 65536)
        self.refuse(fixture(block(b"x", compressed=True, declared=65537)), "raw profile decoded bytes exceed bounds")
        for compressed in (False, True):
            self.refuse(fixture(block(b"", compressed=compressed)), "raw profile decoded bytes exceed bounds")
        literal = wire(names_for_size(16, 65532))
        self.assertEqual(len(literal), 65536)
        self.assertEqual(len(data.decode_profile_names(fixture(literal)).blocks[0].decoded), 65532)

    def test_exact_bounded_zlib_streams_and_false_output_declarations(self):
        raw = b"a\x01b"
        zipped = zlib.compress(raw)
        dictionary = zlib.compressobj(zdict=b"dictionary")
        dict_body = dictionary.compress(raw)+dictionary.flush()
        for body in (b"bad", zipped[:-1], zipped+b"extra", zipped+zipped, dict_body):
            self.refuse(fixture(block(raw, compressed=True, body=body)), "raw profile decompression differs")
        for declared in (len(raw)-1, len(raw)+1):
            self.refuse(fixture(block(raw, compressed=True, declared=declared)), "raw profile decompression differs")
        # The actual output is1MiB; admission must stop at65536+1 bytes.
        self.refuse(fixture(block(b"x"*(1024*1024), compressed=True, declared=65536)), "raw profile decompression differs")

    def test_actual_name_bytes_and_empty_names(self):
        for compressed in (False, True):
            names = (b"\xff"*4096,)
            self.assertEqual(data.decode_profile_names(fixture(wire(names, compressed=compressed))).blocks[0].names, names)
            self.refuse(fixture(wire((b"x"*4097,), compressed=compressed)), "raw profile name bytes exceed bounds")
            for names in ((b"", b"a"), (b"a", b""), (b"a", b"", b"b")):
                self.refuse(fixture(wire(names, compressed=compressed)), "raw profile name bytes exceed bounds")

    def test_actual_per_block_and_aggregate_name_caps_before_name_slicing(self):
        for compressed in (False, True):
            encoded = wire((b"x",)*1024, compressed=compressed)
            self.assertEqual(len(data.decode_profile_names(fixture(encoded)).blocks[0].names), 1024)
            self.refuse(fixture(wire((b"x",)*1025, compressed=compressed)), "raw profile block names exceed bounds")
            self.assertEqual(sum(len(row.names) for row in data.decode_profile_names(fixture(encoded*4)).blocks), 4096)
            self.refuse(fixture(encoded*4+wire((b"x",))), "raw profile aggregate names exceed bounds")
            # First name is too long, but the ALL-block population ledger wins.
            self.refuse(fixture(wire((b"x"*4097,))+encoded*4), "raw profile aggregate names exceed bounds")

    def test_actual_aggregate_decoded_cap_before_any_inflation(self):
        encoded = wire(names_for_size(16, 65536, first=4096), compressed=True)
        self.assertEqual(sum(len(row.decoded) for row in data.decode_profile_names(fixture(encoded*8)).blocks), 512*1024)
        self.refuse(fixture(encoded*8+wire((b"x",))), "raw profile aggregate decoded bytes exceed bounds")
        bad_first = block(b"x", compressed=True, declared=65536, body=b"x")
        self.refuse(fixture(bad_first+encoded*7+wire((b"x",))), "raw profile aggregate decoded bytes exceed bounds")

    def test_combined_real_maxima_within_unchanged_wire_budget(self):
        # This independent distribution includes the explicit first amount.
        counts = envelopes.distribute(4096, 64, 1024)
        sizes = envelopes.distribute(512*1024, 64, 65536)
        labels = tuple(names_for_size(count, size, first=4096 if index == 0 else None)
                       for index, (count, size) in enumerate(zip(counts, sizes, strict=True)))
        encoded = b"".join(wire(names, compressed=True) for names in labels)
        self.assertLessEqual(len(encoded), 65536)
        value = data.decode_profile_names(fixture(encoded))
        self.assertEqual(len(value.blocks), 64)
        self.assertEqual(sum(len(row.decoded) for row in value.blocks), 512*1024)
        self.assertEqual(sum(len(row.names) for row in value.blocks), 4096)
        self.assertEqual(len(value.blocks[0].names), 1024)
        self.assertEqual(len(value.blocks[0].decoded), 65536)
        self.assertEqual(max(len(name) for row in value.blocks for name in row.names), 4096)
        self.assertEqual(tuple(row.names for row in value.blocks), labels)


if __name__ == "__main__":
    unittest.main()
