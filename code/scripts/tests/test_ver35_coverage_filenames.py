"""Reported filename labels have byte identities and no host path authority."""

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
import ver35_coverage_filenames as data


def var(value):
    # Fixture encoder only: the production side independently reads bounded
    # prefixes; malformed literal controls below do not use this encoder.
    result = bytearray()
    while value >= 128:
        result.append((value & 127) | 128)
        value >>= 7
    result.append(value)
    return bytes(result)


def decoded(labels):
    return b"".join(var(len(label))+label for label in labels)


def wire(labels=(b"/private_marker/./../root", b"main.rs"), *, compressed=False):
    raw = decoded(labels)
    body = zlib.compress(raw) if compressed else raw
    return var(len(labels))+var(len(raw))+var(len(body) if compressed else 0)+body


def fixture(blocks=None):
    return envelopes.fixture(map_data=envelopes.maps((wire(),) if blocks is None else blocks))


def labels_for_size(count, size, first=None):
    # Solve only the independent fixture's byte accounting. Canonical prefix
    # widths have a gap at128/129, so assert the complete premise explicitly.
    result = [] if first is None else [b"0"*first]
    remaining = size-sum(len(var(len(label)))+len(label) for label in result)
    quotient, remainder = divmod(remaining, count-len(result))
    for index in range(count-len(result)):
        cost = quotient+int(index < remainder)
        options = [cost-width for width in range(1, 4) if cost >= width and len(var(cost-width)) == width]
        assert len(options) == 1
        length = options[0]
        marker = f"{index:04d}".encode()
        assert length >= len(marker)
        result.append(marker+b"x"*(length-len(marker)))
    assert len(result) == count and len(decoded(result)) == size
    return tuple(result)


class CoverageFilenameTests(unittest.TestCase):
    def refuse(self, payload, message=None):
        with self.assertRaises(data.CoverageFilenameError) as error:
            data.decode_coverage_filenames(payload)
        if message:
            self.assertEqual(str(error.exception), message)
        for private in ("private_marker", "/input", "main.rs", "zlib"):
            self.assertNotIn(private, str(error.exception))

    def test_literal_and_compressed_original_derived_bytes_and_private_labels(self):
        labels = (b"/private_marker/./../root", b"../main.rs", b"\xef\xbb\xbf\xce\xbb\r\n")
        blocks = (wire(labels), wire(labels, compressed=True))
        raw = fixture(blocks)
        value = data.decode_coverage_filenames(raw)
        self.assertIs(value.envelopes.sections.payload, raw)
        self.assertEqual(tuple(table.labels for table in value.tables), (labels, labels))
        self.assertEqual(tuple(table.compression for table in value.tables), ("literal", "zlib"))
        for table, original in zip(value.tables, blocks, strict=True):
            self.assertEqual(table.encoded, original)
            self.assertEqual(table.decoded, decoded(labels))
        described = value.describe()
        self.assertEqual(described["identity"], {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()})
        self.assertEqual(described["tables"][0]["decoded"]["identity_scope"], "derived-filename-string-payload")
        self.assertEqual(described["tables"][0]["labels"][0]["kind"], "reported-compilation-directory-label")
        self.assertEqual(described["tables"][0]["labels"][1]["kind"], "reported-filename-label")
        self.assertNotIn("private_marker", json.dumps(described))
        self.assertNotIn("main.rs", json.dumps(described))
        for key in ("path_resolution", "profile_name_decoding", "reference_resolution"):
            self.assertEqual(described[key], "not-performed")
        for key in ("source_span_binding", "mapping_completeness", "complete_effects"):
            self.assertEqual(described[key], "not-established")
        self.assertEqual(described["eligibility"], "not-evaluated")
        described["tables"][0]["labels"].clear()
        self.assertEqual(len(value.describe()["tables"][0]["labels"]), 3)
        for owner, key in ((value, "tables"), (value.tables[0], "labels")):
            with self.assertRaises(dataclasses.FrozenInstanceError):
                setattr(owner, key, None)

    def test_empty_duplicate_and_non_normalized_labels_are_retained(self):
        labels = (b"", b"", b"a/../b", b"b", b"e\xcc\x81", b"\xc3\xa9")
        for compressed in (False, True):
            value = data.decode_coverage_filenames(fixture((wire(labels, compressed=compressed),)))
            self.assertEqual(value.tables[0].labels, labels)

    def test_closed_original_byte_and_profile_admission(self):
        for raw in (None, True, b"", "ELF", bytearray(fixture()), memoryview(fixture()), envelopes.sections.fixture(())):
            self.refuse(raw, "raw filename envelope admission refused")
        for key in ("backend", "inflater", "directory", "source", "version", "max_names", "parser"):
            with self.assertRaises(TypeError):
                data.decode_coverage_filenames(fixture(), **{key: object()})

    def test_canonical_truncated_overflow_and_bounded_unsigned_varints(self):
        bad = (b"\x80", b"\x81\0", b"\x80"*10+b"\0", b"\xff"*9+b"\x02",
               b"\x01\x80", b"\x01\x01\x80", b"\x01\x02\0\x80\0")
        for block in bad:
            self.refuse(fixture((block,)), "raw filename integer encoding refused")
        # A valid uint64 prefix is distinguished from width overflow before
        # this value hits the much smaller table-count policy.
        self.refuse(fixture((var(2**64-1)+b"xxx",)), "raw filename count exceeds bounds")
        self.refuse(fixture((b"\0xxx",)), "raw filename count exceeds bounds")
        self.refuse(fixture((var(257)+b"x"*260,)), "raw filename count exceeds bounds")
        self.refuse(fixture((var(10)+b"abc",)), "raw filename count exceeds encoded bytes")

    def test_declared_sizes_literal_consumption_and_decoded_minimum(self):
        for block, message in (
            (b"\x01\0\0x", "raw filename decoded bytes exceed bounds"),
            (b"\x02\x01\0x", "raw filename decoded bytes exceed bounds"),
            (b"\x01\x02\0\0", "raw filename wire extent differs"),
            (b"\x01\x01\0\0x", "raw filename wire extent differs"),
            (b"\x01\x01\x02x", "raw filename wire extent differs"),
            (b"\x01\x02\0\0x", "raw filename string consumption differs"),
        ):
            self.refuse(fixture((block,)), message)

    def test_string_range_utf8_nul_and_real_label_byte_limit(self):
        labels = (b"\xce\xbb"*2048,)
        self.assertEqual(data.decode_coverage_filenames(fixture((wire(labels),))).tables[0].labels, labels)
        self.refuse(fixture((wire((b"x"*4097,)),)), "raw filename label bytes exceed bounds")
        self.refuse(fixture((b"\x01\x02\0\x05x",)), "raw filename label extent differs")
        for label in (b"\xff", b"a\0b"):
            self.refuse(fixture((wire((label,)),)), "raw filename label encoding refused")

    def test_compressed_stream_completion_trailing_dictionary_and_output_bounds(self):
        content = decoded((b"directory", b"main.rs"))
        packed = zlib.compress(content)
        def block(body, size=None):
            size = len(content) if size is None else size
            return var(2)+var(size)+var(len(body))+body
        for body in (b"invalid", packed[:-1], packed+b"x", packed+packed):
            self.refuse(fixture((block(body),)), "raw filename decompression differs")
        damaged = bytearray(packed)
        damaged[-1] ^= 1
        self.refuse(fixture((block(bytes(damaged)),)), "raw filename decompression differs")
        compressor = zlib.compressobj(zdict=b"directory main.rs")
        dictionary = compressor.compress(content)+compressor.flush()
        self.refuse(fixture((block(dictionary),)), "raw filename decompression differs")
        self.refuse(fixture((block(packed, len(content)-1),)), "raw filename decompression differs")
        self.refuse(fixture((block(packed, len(content)+1),)), "raw filename decompression differs")
        # The decoder must request only declared-size+1 output even when the
        # compressed input expands far beyond that bounded buffer.
        bomb = zlib.compress(b"\0"*(1024*1024))
        self.refuse(fixture((var(1)+var(65536)+var(len(bomb))+bomb,)), "raw filename decompression differs")

    def test_real_unit_label_count_and_decoded_size_boundaries(self):
        labels = tuple(f"filename-{index:04d}".encode() for index in range(256))
        for compressed in (False, True):
            self.assertEqual(len(data.decode_coverage_filenames(fixture((wire(labels, compressed=compressed),))).tables[0].labels), 256)
            self.refuse(fixture((wire((*labels, b"extra"), compressed=compressed),)), "raw filename count exceeds bounds")
        maximum = labels_for_size(256, 65536, first=4096)
        value = data.decode_coverage_filenames(fixture((wire(maximum, compressed=True),)))
        self.assertEqual(len(value.tables[0].decoded), 65536)
        self.refuse(fixture((wire(labels_for_size(256, 65537, first=4096), compressed=True),)), "raw filename decoded bytes exceed bounds")

    def test_real_aggregate_label_limit_before_later_bad_encoding(self):
        labels = tuple(f"label-{i:04d}".encode() for i in range(256))
        blocks = (wire(labels),)*16
        value = data.decode_coverage_filenames(fixture(blocks))
        self.assertEqual(sum(len(table.labels) for table in value.tables), 4096)
        self.refuse(fixture((*blocks, wire((b"\xff",)))), "raw filename aggregate labels exceed bounds")

    def test_real_aggregate_decoded_limit_before_later_bad_encoding(self):
        maximum = labels_for_size(256, 65536)
        blocks = (wire(maximum, compressed=True),)*8
        value = data.decode_coverage_filenames(fixture(blocks))
        self.assertEqual(sum(len(table.decoded) for table in value.tables), 512*1024)
        self.refuse(fixture((*blocks, wire((b"",)))), "raw filename aggregate decoded bytes exceed bounds")

    def test_combined_unit_count_label_count_blob_and_aggregate_maxima(self):
        counts = envelopes.distribute(4096, 64, 256)
        sizes = envelopes.distribute(512*1024, 64, 65536)
        blocks = tuple(wire(labels_for_size(count, size, first=4096 if index == 0 else None), compressed=index == 0)
                       for index, (count, size) in enumerate(zip(counts, sizes, strict=True)))
        raw = fixture(blocks)
        value = data.decode_coverage_filenames(raw)
        self.assertEqual(len(value.tables), 64)
        self.assertEqual(sum(len(table.labels) for table in value.tables), 4096)
        self.assertEqual(sum(len(table.decoded) for table in value.tables), 512*1024)
        self.assertEqual(len(value.tables[0].labels[0]), 4096)
        self.assertLess(sum(len(table.encoded) for table in value.tables), 512*1024)


if __name__ == "__main__":
    unittest.main()
