"""Bounded foreign numeric JSON data, not coverage-schema or origin admission.

A numeric-only structural view reuses the unchanged strict JSON budgets. The
original grammar is parsed separately with exact decimals; strings and original
identities are never normalized. No service or caller parser hook is acquired.
VER35dt.
"""

from __future__ import annotations

import json
import re
from decimal import Decimal

import ver35_json as strict

MAX_BYTES, MAX_DEPTH, MAX_NODES = 512*1024, 18, 100000
MAX_NUMBER_CHARS, MAX_EXPONENT = 64, 512
_ALPHABET = frozenset(b"0123456789.eE+-")
_NUMBER = re.compile(rb"-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?([0-9]+))?\Z")


class LLVMJSONError(Exception):
    """Fixed refusal without input text, symbols, numbers or private paths."""


def _number(token):
    if not 0 < len(token) <= MAX_NUMBER_CHARS:
        raise LLVMJSONError("LLVM numeric JSON token exceeds bounds")
    match = _NUMBER.fullmatch(token)
    if match is None:
        raise LLVMJSONError("LLVM numeric JSON token is unsupported")
    exponent = match[1]
    if exponent is not None:
        # Compare lexical magnitudes before any input-number conversion.
        digits, limit = exponent.lstrip(b"0"), str(MAX_EXPONENT).encode("ascii")
        if len(digits) > len(limit) or len(digits) == len(limit) and digits > limit:
            raise LLVMJSONError("LLVM numeric JSON exponent exceeds bounds")


def _structural_view(payload):
    result, index, inside, escaped = bytearray(), 0, False, False
    while index < len(payload):
        byte = payload[index]
        if inside:
            result.append(byte)
            if escaped:
                escaped = False
            elif byte == 92:
                escaped = True
            elif byte == 34:
                inside = False
            index += 1
        elif byte == 34:
            inside = True
            result.append(byte)
            index += 1
        elif byte == 45 or 48 <= byte <= 57:
            start = index
            while index < len(payload) and payload[index] in _ALPHABET:
                if index-start == MAX_NUMBER_CHARS:
                    raise LLVMJSONError("LLVM numeric JSON token exceeds bounds")
                index += 1
            token = payload[start:index]
            _number(token)
            if b"." in token or b"e" in token or b"E" in token:
                result.append(48)
            else:
                result.extend(token)
        else:
            result.append(byte)
            index += 1
    return bytes(result)


def _decimal(token):
    _number(token.encode("ascii"))
    # Decimal(str) retains exact digits/exponent without arithmetic context
    # rounding. Token and exponent limits were admitted before tree allocation.
    return Decimal(token)


def decode_llvm_json(payload):
    if type(payload) is not bytes or not 0 < len(payload) <= MAX_BYTES:
        raise LLVMJSONError("LLVM numeric JSON bytes exceed bounds")
    try:
        view = _structural_view(payload)
        # This tree is discarded before constructing the original numeric tree.
        strict.decode_json(view, max_bytes=MAX_BYTES, max_depth=MAX_DEPTH, max_nodes=MAX_NODES)
        return json.loads(payload.decode("utf-8"), object_pairs_hook=strict._pairs,
                          parse_constant=strict._numeric, parse_int=strict._integer, parse_float=_decimal)
    except (strict.JSONError, UnicodeError, ValueError, RecursionError):
        raise LLVMJSONError("LLVM numeric JSON data refused") from None
