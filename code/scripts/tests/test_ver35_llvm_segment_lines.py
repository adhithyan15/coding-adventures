"""Pinned public segment semantics do not authenticate a coverage universe."""

from __future__ import annotations

import hashlib
import itertools
import json
import sys
import unittest
from dataclasses import FrozenInstanceError
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_llvm_segment_lines as data


def raw(segments):
    return json.dumps(segments, separators=(",", ":")).encode()


def segment(line=1, column=1, count=0, has=True, entry=True, gap=False):
    return [line, column, count, has, entry, gap]


class SegmentLinesTests(unittest.TestCase):
    def check(self, segments, expected):
        payload = raw(segments)
        value = data.decode_segment_lines(payload)
        self.assertEqual(value.rows, expected)
        self.assertEqual(value.segments, tuple(tuple(s) for s in segments))
        self.assertIs(value.payload, payload)
        return value

    def test_hand_derived_zero_gap_skip_and_remapping(self):
        self.check([], ())
        self.check([segment(has=False, entry=False)], ())
        self.check([segment()], ((1, 0),))
        self.check([segment(count=7)], ((1, 7),))
        # A counted gap entry maps but does not contribute its own count.
        self.check([segment(count=7, gap=True)], ((1, 0),))
        self.check([segment(count=7, entry=False, gap=True)], ())
        self.check([segment(count=5), segment(3, has=False)], ((1, 5), (2, 5)))
        self.check([segment(count=5), segment(3, has=False), segment(3, 2, 2)], ((1, 5), (2, 5), (3, 5)))
        self.check([segment(count=5), segment(3, has=False), segment(3, 2, 9, gap=True)], ((1, 5), (2, 5), (3, 5)))

    def test_wrapped_empty_lines_max_and_terminal_semantics(self):
        self.check([segment(count=3), segment(4, count=2)], ((1, 3), (2, 3), (3, 3), (4, 3)))
        self.check([segment(count=8), segment(1, 2, 4), segment(1, 3, 6), segment(2, count=5)], ((1, 8), (2, 6)))
        # A non-counted carried segment still initializes Count on a mapped line.
        self.check([segment(count=11, has=False, entry=False), segment(2, count=4)], ((2, 11),))
        self.check([segment(10, count=2)], ((10, 2),))
        self.check([segment(count=3), segment(2, has=False, entry=False)], ((1, 3), (2, 3)))
        self.check([segment(count=data.SATURATED_COUNT-1)], ((1, data.SATURATED_COUNT-1),))

    def test_small_exhaustive_flags_against_literal_public_reference(self):
        flags = tuple(itertools.product((False, True), repeat=3))
        for before, first, second in itertools.product(flags, repeat=3):
            segments = [segment(count=3, has=before[0], entry=before[1], gap=before[2]),
                        segment(2, count=1, has=first[0], entry=first[1], gap=first[2]),
                        segment(2, 2, 5, has=second[0], entry=second[1], gap=second[2])]
            expected, wrapped = [], None
            # Literal finite C++-style reference: loops/MinRegionCount instead
            # of the production count-list predicate and max construction.
            for line in (1, 2):
                current = segments[:1] if line == 1 else segments[1:]
                minimum = 0
                for s in current:
                    if not s[5] and s[3] and s[4] and minimum < 2:
                        minimum += 1
                skipped = bool(current) and not current[0][3] and current[0][4]
                mapped = not skipped and ((wrapped is not None and wrapped[3]) or minimum > 0)
                for s in current:
                    if s[4] and s[3]:
                        mapped = True
                if mapped:
                    execution = 0 if wrapped is None else wrapped[2]
                    if minimum:
                        for s in current:
                            if not s[5] and s[3] and s[4] and s[2] > execution:
                                execution = s[2]
                    expected.append((line, execution))
                wrapped = current[-1]
            with self.subTest(flags=(before, first, second)):
                self.check(segments, tuple(expected))

    def test_coordinate_order_and_all_field_types_are_closed(self):
        for index in range(6):
            values = (None, "1", 1.0, {}, []) + ((False, True, 0, -1, data.MAX_COORDINATE+1) if index < 2 else
                     ((False, True, -1, data.SATURATED_COUNT, 2**64-1) if index == 2 else (0, 1, -1)))
            for bad in values:
                s = segment()
                s[index] = bad
                with self.subTest(index=index, bad=bad), self.assertRaises(data.SegmentLinesError):
                    data.decode_segment_lines(raw([s]))
        for segments in ([segment(), segment()], [segment(2), segment(1)], [segment(1, 2), segment(1, 1)]):
            with self.subTest(segments=segments), self.assertRaises(data.SegmentLinesError):
                data.decode_segment_lines(raw(segments))
        self.check([segment(data.MAX_COORDINATE, data.MAX_COORDINATE)], ((data.MAX_COORDINATE, 0),))
        # Integral Decimal tokens are distinct from true integers too.
        for token in (b"1e0", b"1.0", b"true"):
            for field in range(3):
                parts = [b"1", b"1", b"0", b"true", b"true", b"false"]
                parts[field] = token
                with self.subTest(token=token, field=field), self.assertRaises(data.SegmentLinesError):
                    data.decode_segment_lines(b"[["+b",".join(parts)+b"]]")

    def test_root_tuple_grammar_and_error_text_refuse(self):
        cases = (b"null", b"{}", b"1", b"true", b'"private-marker"', b"[null]", b"[{}]", b"[[]]",
                 raw([segment()+[False]]), raw([segment()[:-1]]), b"[[1,1,NaN,true,true,false]]",
                 b"[[1,1,0,true,true,false],]", b"\xff", b'{"private-marker":1,"private-marker":2}')
        for payload in cases:
            with self.subTest(payload=payload), self.assertRaises(data.SegmentLinesError) as error:
                data.decode_segment_lines(payload)
            self.assertNotIn("private-marker", str(error.exception))
            self.assertNotIn(payload.decode(errors="replace"), str(error.exception))

    def test_late_invalid_segment_has_specific_fixed_refusal(self):
        cases = ((None, "segment line tuple differs"),
                 (segment(2, count=data.SATURATED_COUNT), "segment line fields refused"),
                 (segment(1), "segment line coordinates are unordered"),
                 (segment(2, has="true"), "segment line fields refused"))
        for bad, reason in cases:
            with self.subTest(bad=bad), self.assertRaisesRegex(data.SegmentLinesError, "^"+reason+"$"):
                data.decode_segment_lines(raw([segment(), bad]))

    def test_actual_segment_budget_boundary_and_one_over(self):
        segments = [segment(1, i+1) for i in range(data.MAX_SEGMENTS)]
        self.check(segments, ((1, 0),))
        segments.append(segment(1, data.MAX_SEGMENTS+1))
        self.assertLess(len(raw(segments)), data.MAX_BYTES)
        with self.assertRaisesRegex(data.SegmentLinesError, "^segment line array exceeds profile$"):
            data.decode_segment_lines(raw(segments))
        # A later malformed record cannot hide the earlier whole-array bound.
        segments[-1] = None
        with self.assertRaisesRegex(data.SegmentLinesError, "^segment line array exceeds profile$"):
            data.decode_segment_lines(raw(segments))

    def test_actual_scan_span_boundary_and_one_over(self):
        segments = [segment(count=3), segment(data.MAX_SPAN, count=2)]
        value = self.check(segments, tuple((line, 3) for line in range(1, data.MAX_SPAN+1)))
        self.assertEqual(value.describe()["scan_span"], data.MAX_SPAN)
        segments[-1][0] += 1
        with self.assertRaisesRegex(data.SegmentLinesError, "^segment line scan span exceeds bounds$"):
            data.decode_segment_lines(raw(segments))

    def test_byte_bound_and_closed_api_before_parser(self):
        payload = b"[]"+b" "*(data.MAX_BYTES-2)
        self.assertEqual(data.decode_segment_lines(payload).rows, ())
        for bad in (payload+b" ", b"", "[]", bytearray(b"[]"), memoryview(b"[]"), None, True):
            with self.subTest(kind=type(bad)), self.assertRaisesRegex(data.SegmentLinesError, "^segment line bytes exceed bounds$"):
                data.decode_segment_lines(bad)
        for key in ("backend", "source", "max_span", "parser", "command"):
            with self.subTest(key=key), self.assertRaises(TypeError):
                data.decode_segment_lines(b"[]", **{key: object()})

    def test_result_retains_immutable_data_identity_and_unresolved_scope(self):
        value = self.check([segment(count=2)], ((1, 2),))
        with self.assertRaises(FrozenInstanceError):
            value.rows = ()
        with self.assertRaises(TypeError):
            value.segments[0][0] = 2
        description = value.describe()
        self.assertEqual(description["identity"], {"length": len(value.payload), "sha256": hashlib.sha256(value.payload).hexdigest()})
        self.assertEqual(description["status"], "data-only")
        self.assertEqual((description["mapped_lines"], description["hit_lines"]), (1, 1))
        for key in ("mapping_completeness", "source_binding", "producer_binding", "complete_effects"):
            self.assertEqual(description[key], "not-established")
        self.assertEqual(description["origin"], "not-authenticated")
        self.assertEqual(description["eligibility"], "not-evaluated")
        empty = self.check([], ())
        unmapped = self.check([segment(has=False)], ())
        self.assertEqual((empty.describe()["scan_span"], unmapped.describe()["scan_span"]), (0, 1))
        self.assertNotEqual(empty.segments, unmapped.segments)
        self.assertEqual((empty.describe()["mapped_lines"], empty.describe()["hit_lines"]), (0, 0))


if __name__ == "__main__":
    unittest.main()
