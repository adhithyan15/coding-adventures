"""Shared pure strict JSON limits, preserving the diagnostic store policy."""

from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_json as bounded


class JSONTests(unittest.TestCase):
    def decode(self, payload, **limits):
        return bounded.decode_json(payload, **({"max_bytes": 4096, "max_depth": 8, "max_nodes": 64} | limits))

    def test_structures_whitespace_escapes_and_integer_values(self):
        value = {"opaque": '[{\\"}] :,', "values": [None, True, False, 0, -7, 2**64]}
        self.assertEqual(self.decode(json.dumps(value).encode()), value)
        self.assertEqual(self.decode(b" \n {\"a\": 1} \n"), {"a": 1})
        self.assertEqual(self.decode(b"-0"), 0)

    def test_duplicate_float_exponent_nonfinite_and_invalid_json_refuse(self):
        for payload in (b'{"private":1,"private":2}', b'{"n":0.0}', b"1e999", b"NaN", b"Infinity", b"-Infinity",
                        b'{"outer":[{"private":1,"private":2}]}',
                        b"\xff", b"{", b"[]trailing", b'"unterminated', b'"bad\x00control"'):
            with self.subTest(payload=payload), self.assertRaises(bounded.JSONError) as error:
                self.decode(payload)
            self.assertNotIn("private", str(error.exception))

    def test_byte_depth_and_structure_budgets_are_explicit(self):
        for payload, limits in ((b"[]", {"max_bytes": 1}), (b"[[]]", {"max_depth": 1}),
                                (b'{"a":1,"b":2}', {"max_nodes": 1})):
            with self.subTest(limits=limits), self.assertRaises(bounded.JSONError):
                self.decode(payload, **limits)
        for payload in (b"", None, "{}", bytearray(b"{}")):
            with self.assertRaises(bounded.JSONError):
                self.decode(payload)

    def test_limits_cannot_disable_absolute_caps_or_use_boolean_integers(self):
        for name, maximum in (("max_bytes", bounded.MAX_BYTES), ("max_depth", bounded.MAX_DEPTH),
                              ("max_nodes", bounded.MAX_NODES)):
            for value in (None, True, 0, -1, maximum + 1, 1.0, "1"):
                with self.subTest(name=name, value=value), self.assertRaises(bounded.JSONError):
                    self.decode(b"{}", **{name: value})

    def test_integer_conversion_has_an_explicit_token_budget(self):
        with self.assertRaises(bounded.JSONError):
            self.decode(b"1" * 4301, max_bytes=5000)
        self.assertEqual(self.decode(b"9" * 30), int("9" * 30))

    def test_supplied_bytes_and_bounded_limits_have_no_provider_hooks(self):
        self.assertEqual(self.decode(b'{"a":[1,true,null]}'), {"a": [1, True, None]})
        class Trap:
            def __len__(self):
                raise AssertionError("caller length callback")

            def __bytes__(self):
                raise AssertionError("caller bytes callback")

        for value in (Trap(), memoryview(b"{}"), True):
            with self.assertRaisesRegex(bounded.JSONError, "^diagnostic JSON bytes exceed profile bounds$"):
                self.decode(value)
        for key in ("provider", "backend", "parser", "source", "environment", "command", "parse_float"):
            with self.assertRaises(TypeError):
                self.decode(b"{}", **{key: object()})

    def test_absolute_depth_and_exact_types_and_schema_boundary(self):
        self.assertIsInstance(self.decode(b"[" * 32 + b"0" + b"]" * 32, max_depth=32), list)
        with self.assertRaises(bounded.JSONError):
            self.decode(b"[" * 33 + b"0" + b"]" * 33, max_depth=32)
        class MutablePolicyInteger(int):
            pass
        class Bytes(bytes):
            pass
        for payload, limits in ((Bytes(b"{}"), {}), (b"{}", {"max_depth": MutablePolicyInteger(8)})):
            with self.assertRaises(bounded.JSONError):
                self.decode(payload, **limits)
        # Parsing JSON is deliberately separate from a consumer's string
        # schema. Valid escapes can decode to values that are not UTF-8 text.
        value = self.decode(b'{"opaque":"\\ud800"}')
        with self.assertRaises(UnicodeError):
            value["opaque"].encode("utf-8")


if __name__ == "__main__":
    unittest.main()
