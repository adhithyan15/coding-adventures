"""Foreign numeric data cannot widen the original strict JSON policy."""

from __future__ import annotations

import json
import sys
import unittest
from decimal import Decimal, Inexact, Overflow, Rounded, localcontext
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_json as strict
import ver35_llvm_json as data


class LLVMJSONTests(unittest.TestCase):
    def test_original_types_precision_and_negative_zero_are_preserved(self):
        cases = ((b"0", int), (b"-12", int), (b"0.1", Decimal), (b"1e0", Decimal),
                 (b'"0.1"', str), (b"true", bool), (b"null", type(None)))
        for raw, kind in cases:
            with self.subTest(raw=raw):
                value = data.decode_llvm_json(raw)
                self.assertIs(type(value), kind)
                self.assertEqual(value, json.loads(raw, parse_float=Decimal))
        value = data.decode_llvm_json(b'{"count":18446744073709551615,"percent":0.12345678901234567890123456789,"zero":-0.0}')
        self.assertIs(type(value["count"]), int)
        self.assertEqual(value["count"], 2**64-1)
        self.assertEqual(value["percent"].as_tuple(), Decimal("0.12345678901234567890123456789").as_tuple())
        self.assertEqual(value["zero"].as_tuple(), Decimal("-0.0").as_tuple())

    def test_arithmetic_context_does_not_round_clamp_or_set_flags(self):
        raw = b'[0.12345678901234567890123456789,1e512,1e-512]'
        expected = json.loads(raw, parse_float=Decimal)
        with localcontext() as context:
            context.prec, context.Emax, context.Emin = 1, 1, -1
            for flag in (Inexact, Overflow, Rounded):
                context.traps[flag] = True
            before = dict(context.flags)
            value = data.decode_llvm_json(raw)
            self.assertEqual([v.as_tuple() for v in value], [v.as_tuple() for v in expected])
            self.assertEqual(dict(context.flags), before)

    def test_escaped_and_unicode_numeric_lookalikes_are_never_rewritten(self):
        strings = ("0.125", "1e99999", "\\\"0.5\"", "\\\\", "[1e4]", "{\"v\":0.5}", "١.٢", "-0", "NaN", "line\n0.5")
        for text in strings:
            for token in ("0.125", "-2E-3", "1e+0", "12"):
                raw = ('{"literal":'+json.dumps(text, ensure_ascii=False)+',"number":'+token+'}').encode("utf-8")
                with self.subTest(text=text, token=token):
                    expected = json.loads(raw, parse_float=Decimal)
                    self.assertEqual(data.decode_llvm_json(raw), expected)
                    self.assertEqual(data.decode_llvm_json(raw)["literal"], text)

    def test_malformed_raw_grammar_duplicates_nonfinite_and_encoding_refuse(self):
        for raw in (b"01.2", b".5", b"1.", b"1e", b"1e+", b"1e2e3", b"--1.0", b"+1.0", b"1.0-2", b"1.0true",
                    b"[1.0 2.0]", b"[1.0,]", b"{0.5:1}", b'"unterminated 1.0', b'{"a":1.2,"a":2.3}',
                    b'{"a":1.2,"\\u0061":2.3}', b"NaN", b"Infinity", b"-Infinity", b"[NaN,0.5]", b'"\xff"', b"\xef\xbb\xbf0.5"):
            with self.subTest(raw=raw), self.assertRaises(data.LLVMJSONError):
                data.decode_llvm_json(raw)

    def test_numeric_token_exact_boundary_and_one_over_before_conversion(self):
        integer, fraction = b"9"*64, b"0."+b"1"*62
        self.assertEqual((len(integer), len(fraction)), (data.MAX_NUMBER_CHARS, data.MAX_NUMBER_CHARS))
        self.assertEqual(data.decode_llvm_json(integer), int(integer))
        self.assertEqual(data.decode_llvm_json(fraction).as_tuple(), Decimal(fraction.decode()).as_tuple())
        for raw in (integer+b"9", fraction+b"1", b"9"*data.MAX_BYTES):
            with self.subTest(length=len(raw)), patch.object(data, "Decimal", side_effect=AssertionError("before Decimal")), patch.object(
                strict, "_integer", side_effect=AssertionError("before int")
            ), self.assertRaises(data.LLVMJSONError):
                data.decode_llvm_json(raw)

    def test_explicit_exponent_boundaries_leading_zeros_and_one_over(self):
        for raw in (b"1e512", b"1e-512", b"1e+000512", b"0.1e-512", b"0e-000000", b"1e"+b"0"*59+b"512"):
            with self.subTest(raw=raw):
                self.assertLessEqual(len(raw), data.MAX_NUMBER_CHARS)
                self.assertEqual(data.decode_llvm_json(raw).as_tuple(), Decimal(raw.decode()).as_tuple())
        for raw in (b"1e513", b"1e-513", b"1e9999", b"1e"+b"9"*62):
            with self.subTest(raw=raw), patch.object(data, "Decimal", side_effect=AssertionError("before Decimal")), self.assertRaises(data.LLVMJSONError):
                data.decode_llvm_json(raw)

    def test_original_byte_boundary_and_one_over_before_normalization(self):
        raw = b"0.5"+b" "*(data.MAX_BYTES-3)
        self.assertEqual(len(raw), data.MAX_BYTES)
        self.assertEqual(data.decode_llvm_json(raw), Decimal("0.5"))
        with patch.object(data, "_structural_view", side_effect=AssertionError("before normalization")), self.assertRaises(data.LLVMJSONError):
            data.decode_llvm_json(raw+b" ")

    def test_depth_boundary_and_one_over_before_decimal_conversion(self):
        raw = b"["*data.MAX_DEPTH+b"0.5"+b"]"*data.MAX_DEPTH
        value = data.decode_llvm_json(raw)
        for _ in range(data.MAX_DEPTH):
            self.assertEqual(len(value), 1)
            value = value[0]
        self.assertEqual(value, Decimal("0.5"))
        with patch.object(data, "Decimal", side_effect=AssertionError("before Decimal")), self.assertRaises(data.LLVMJSONError):
            data.decode_llvm_json(b"["+raw+b"]")

    def test_real_node_boundary_and_one_over_precede_tree_numeric_conversion(self):
        raw = b"["+b",".join([b"0.5"]*data.MAX_NODES)+b"]"
        self.assertLess(len(raw), data.MAX_BYTES)
        value = data.decode_llvm_json(raw)
        self.assertEqual(len(value), data.MAX_NODES)
        self.assertIs(type(value[0]), Decimal)
        self.assertEqual(value[-1], Decimal("0.5"))
        over = raw[:-1]+b",0.5]"
        self.assertLess(len(over), data.MAX_BYTES)
        with patch.object(data, "Decimal", side_effect=AssertionError("before Decimal")), patch.object(
            strict, "_integer", side_effect=AssertionError("before int")
        ), self.assertRaises(data.LLVMJSONError):
            data.decode_llvm_json(over)

    def test_closed_byte_api_fixed_errors_and_no_input_object_callbacks(self):
        class Trap:
            def __len__(self):
                raise AssertionError("object callback")

            def __bytes__(self):
                raise AssertionError("object callback")

        for value in (None, True, 1, "0.5", bytearray(b"0.5"), memoryview(b"0.5"), Trap(), b""):
            with self.subTest(kind=type(value)), self.assertRaises(data.LLVMJSONError):
                data.decode_llvm_json(value)
        for key in ("max_bytes", "parse_float", "parser", "backend", "source", "report", "command"):
            with self.subTest(key=key), self.assertRaises(TypeError):
                data.decode_llvm_json(b"0.5", **{key: object()})
        with self.assertRaises(data.LLVMJSONError) as error:
            data.decode_llvm_json(b'{"private_marker":NaN}')
        self.assertNotIn("private_marker", str(error.exception))

    def test_old_strict_policy_and_diagnostics_stay_unchanged(self):
        for raw in (b"0.5", b"1e2", b"1E+2", b"NaN", b"Infinity"):
            with self.subTest(raw=raw), self.assertRaises(strict.JSONError) as error:
                strict.decode_json(raw, max_bytes=512, max_depth=18, max_nodes=100)
            self.assertEqual(str(error.exception), "diagnostic JSON numeric values are unsupported")
        self.assertEqual(strict.decode_json(b'{"n":1,"s":"0.5"}', max_bytes=512, max_depth=18, max_nodes=100), {"n": 1, "s": "0.5"})


if __name__ == "__main__":
    unittest.main()
