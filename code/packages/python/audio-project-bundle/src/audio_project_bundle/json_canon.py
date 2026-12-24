"""Bounded iterative RFC 8259 JSON parser and canonical serializer (``AUD10``).

- **Zero recursion (CWE-674)**: Uses explicit heap state stacks capped at
  ``MAX_JSON_DEPTH`` (``32``) in both parsing and serialization.
- **Zero regex (CWE-1333)** and zero stdlib ``json`` usage: pure byte-slice
  scanning.
- **Strict validation (CWE-20 / CWE-400)**: Rejects duplicate object keys,
  trailing garbage, non-finite numbers (``NaN``/``Inf``), malformed numbers
  (``01``, ``+1``, ``.5``, ``1.``), lone UTF-16 surrogates, unescaped control
  bytes, wrong types, and oversized inputs/strings/arrays/objects/tokens under
  ``WorkBudget``.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

from audio_project_bundle.budget import WorkBudget, resolve_work_budget
from audio_project_bundle.error import (
    MAX_JSON_ARRAY_LEN,
    MAX_JSON_DEPTH,
    MAX_JSON_NUMBER_BYTES,
    MAX_JSON_OBJECT_KEYS,
    MAX_JSON_STRING_BYTES,
    MAX_JSON_TOKENS,
    MAX_MANIFEST_BYTES,
    BundleError,
    validate_bytes_input,
)

_I64_MIN: int = -(1 << 63)
_U64_MAX: int = (1 << 64) - 1

type JsonValue = (
    None
    | bool
    | int
    | float
    | str
    | list["JsonValue"]
    | dict[str, "JsonValue"]
)


@dataclass(slots=True)
class _ArrayFrame:
    items: list[JsonValue]


@dataclass(slots=True)
class _ObjectFrame:
    mapping: dict[str, JsonValue]
    pending_key: str | None


def _utf8_char_width(first: int) -> int | None:
    if 0xC2 <= first <= 0xDF:
        return 2
    if 0xE0 <= first <= 0xEF:
        return 3
    if 0xF0 <= first <= 0xF4:
        return 4
    return None


def _is_ascii_digit(b: int) -> bool:
    return 0x30 <= b <= 0x39


class _JsonScanner:
    __slots__ = ("raw", "n", "pos", "tokens")

    def __init__(self, raw: bytes) -> None:
        self.raw = raw
        self.n = len(raw)
        self.pos = 0
        self.tokens = 0

    def skip_ws(self) -> None:
        raw = self.raw
        n = self.n
        pos = self.pos
        while pos < n and raw[pos] in (0x20, 0x09, 0x0A, 0x0D):
            pos += 1
        self.pos = pos

    def count_token(self, budget: WorkBudget) -> None:
        self.tokens += 1
        if self.tokens > MAX_JSON_TOKENS:
            raise BundleError.limit_exceeded(
                "MAX_JSON_TOKENS", self.tokens, MAX_JSON_TOKENS
            )
        budget.charge(1)

    def parse_hex4(self) -> int:
        if self.pos + 4 > self.n:
            raise BundleError.malformed_json(
                self.pos, "truncated \\uXXXX escape"
            )
        val = 0
        raw = self.raw
        for i in range(4):
            b = raw[self.pos + i]
            if 0x30 <= b <= 0x39:
                digit = b - 0x30
            elif 0x61 <= b <= 0x66:
                digit = b - 0x61 + 10
            elif 0x41 <= b <= 0x46:
                digit = b - 0x41 + 10
            else:
                raise BundleError.malformed_json(
                    self.pos + i, "invalid hex digit in \\uXXXX escape"
                )
            val = (val << 4) | digit
        self.pos += 4
        return val

    def parse_string(self, budget: WorkBudget) -> str:
        raw = self.raw
        n = self.n
        if self.pos >= n or raw[self.pos] != 0x22:
            raise BundleError.malformed_json(self.pos, "expected '\"'")
        self.pos += 1
        parts: list[str] = []
        utf8_len = 0

        def _append_piece(piece: str, added_bytes: int) -> None:
            nonlocal utf8_len
            next_len = utf8_len + added_bytes
            if next_len > MAX_JSON_STRING_BYTES:
                raise BundleError.limit_exceeded(
                    "MAX_JSON_STRING_BYTES", next_len, MAX_JSON_STRING_BYTES
                )
            budget.charge_alloc(added_bytes)
            utf8_len = next_len
            parts.append(piece)

        while self.pos < n:
            b = raw[self.pos]
            if b == 0x22:
                self.pos += 1
                return "".join(parts)
            if b < 0x20:
                raise BundleError.malformed_json(
                    self.pos, "unescaped control byte in JSON string"
                )
            if b == 0x5C:  # '\\'
                self.pos += 1
                if self.pos >= n:
                    raise BundleError.malformed_json(
                        self.pos, "unterminated escape in JSON string"
                    )
                esc = raw[self.pos]
                self.pos += 1
                if esc == 0x22:
                    _append_piece('"', 1)
                elif esc == 0x5C:
                    _append_piece("\\", 1)
                elif esc == 0x2F:
                    _append_piece("/", 1)
                elif esc == 0x62:
                    _append_piece("\b", 1)
                elif esc == 0x66:
                    _append_piece("\f", 1)
                elif esc == 0x6E:
                    _append_piece("\n", 1)
                elif esc == 0x72:
                    _append_piece("\r", 1)
                elif esc == 0x74:
                    _append_piece("\t", 1)
                elif esc == 0x75:
                    code1 = self.parse_hex4()
                    if 0xD800 <= code1 <= 0xDBFF:
                        if (
                            self.pos + 2 > n
                            or raw[self.pos] != 0x5C
                            or raw[self.pos + 1] != 0x75
                        ):
                            raise BundleError.malformed_json(
                                self.pos,
                                "lone high UTF-16 surrogate in JSON string",
                            )
                        self.pos += 2
                        code2 = self.parse_hex4()
                        if not (0xDC00 <= code2 <= 0xDFFF):
                            raise BundleError.malformed_json(
                                self.pos,
                                "invalid low UTF-16 surrogate in JSON string",
                            )
                        cp = 0x10000 + (
                            ((code1 - 0xD800) << 10) | (code2 - 0xDC00)
                        )
                        ch = chr(cp)
                        _append_piece(ch, len(ch.encode("utf-8")))
                    elif 0xDC00 <= code1 <= 0xDFFF:
                        raise BundleError.malformed_json(
                            self.pos,
                            "lone low UTF-16 surrogate in JSON string",
                        )
                    else:
                        ch = chr(code1)
                        _append_piece(ch, len(ch.encode("utf-8")))
                else:
                    raise BundleError.malformed_json(
                        self.pos - 1, "invalid escape sequence in JSON string"
                    )
                continue

            if b < 0x80:
                start = self.pos
                pos = self.pos
                while pos < n:
                    cur = raw[pos]
                    if 0x20 <= cur < 0x80 and cur not in (0x22, 0x5C):
                        pos += 1
                    else:
                        break
                self.pos = pos
                seg_bytes = raw[start:pos]
                _append_piece(seg_bytes.decode("ascii"), len(seg_bytes))
            else:
                ch_len = _utf8_char_width(b)
                if ch_len is None:
                    raise BundleError.malformed_json(
                        self.pos, "invalid UTF-8 leading byte in JSON string"
                    )
                if self.pos + ch_len > n:
                    raise BundleError.malformed_json(
                        self.pos, "truncated UTF-8 sequence in JSON string"
                    )
                chunk = raw[self.pos : self.pos + ch_len]
                try:
                    decoded = chunk.decode("utf-8", "strict")
                except UnicodeDecodeError as exc:
                    raise BundleError.malformed_json(
                        self.pos, "invalid UTF-8 sequence in JSON string"
                    ) from exc
                self.pos += ch_len
                _append_piece(decoded, ch_len)

        raise BundleError.malformed_json(self.pos, "unterminated JSON string")

    def parse_number(self) -> int | float:
        raw = self.raw
        n = self.n
        start = self.pos
        if self.pos < n and raw[self.pos] == 0x2D:  # '-'
            self.pos += 1
        if self.pos >= n:
            raise BundleError.malformed_json(start, "incomplete JSON number")

        b0 = raw[self.pos]
        if b0 == 0x30:  # '0'
            self.pos += 1
            if self.pos < n and _is_ascii_digit(raw[self.pos]):
                raise BundleError.malformed_json(
                    self.pos, "leading zeros are forbidden in JSON numbers"
                )
        elif _is_ascii_digit(b0):
            while self.pos < n and _is_ascii_digit(raw[self.pos]):
                self.pos += 1
        else:
            raise BundleError.malformed_json(
                self.pos, "invalid JSON number syntax"
            )

        is_float = False
        if self.pos < n and raw[self.pos] == 0x2E:  # '.'
            is_float = True
            self.pos += 1
            if self.pos >= n or not _is_ascii_digit(raw[self.pos]):
                raise BundleError.malformed_json(
                    self.pos, "decimal point must be followed by digits"
                )
            while self.pos < n and _is_ascii_digit(raw[self.pos]):
                self.pos += 1

        if self.pos < n and raw[self.pos] in (0x65, 0x45):  # 'e' | 'E'
            is_float = True
            self.pos += 1
            if self.pos < n and raw[self.pos] in (0x2B, 0x2D):  # '+' | '-'
                self.pos += 1
            if self.pos >= n or not _is_ascii_digit(raw[self.pos]):
                raise BundleError.malformed_json(
                    self.pos, "exponent must contain digits"
                )
            while self.pos < n and _is_ascii_digit(raw[self.pos]):
                self.pos += 1

        num_bytes = raw[start : self.pos]
        if len(num_bytes) > MAX_JSON_NUMBER_BYTES:
            raise BundleError.limit_exceeded(
                "MAX_JSON_NUMBER_BYTES",
                len(num_bytes),
                MAX_JSON_NUMBER_BYTES,
            )
        num_str = num_bytes.decode("ascii")

        if not is_float:
            try:
                iv = int(num_str)
            except ValueError as exc:
                raise BundleError.malformed_json(
                    start, "failed to parse JSON integer"
                ) from exc
            if _I64_MIN <= iv <= _U64_MAX:
                return iv

        try:
            fv = float(num_str)
        except (ValueError, OverflowError) as exc:
            raise BundleError.invalid_input(
                "json_number",
                "non-finite JSON number (NaN/Inf/overflow) rejected",
            ) from exc
        if not math.isfinite(fv):
            raise BundleError.invalid_input(
                "json_number",
                "non-finite JSON number (NaN/Inf/overflow) rejected",
            )
        return 0.0 if fv == 0.0 else fv


def _attach_value(
    stack: list[_ArrayFrame | _ObjectFrame],
    root: list[JsonValue],
    val: JsonValue,
    budget: WorkBudget,
) -> None:
    if not stack:
        root.append(val)
        return
    top = stack[-1]
    if isinstance(top, _ArrayFrame):
        if len(top.items) >= MAX_JSON_ARRAY_LEN:
            raise BundleError.limit_exceeded(
                "MAX_JSON_ARRAY_LEN",
                len(top.items) + 1,
                MAX_JSON_ARRAY_LEN,
            )
        budget.charge_alloc(32)
        top.items.append(val)
        return
    key = top.pending_key
    if key is None:
        raise BundleError.malformed_json(0, "missing object key before value")
    top.pending_key = None
    if len(top.mapping) >= MAX_JSON_OBJECT_KEYS:
        raise BundleError.limit_exceeded(
            "MAX_JSON_OBJECT_KEYS",
            len(top.mapping) + 1,
            MAX_JSON_OBJECT_KEYS,
        )
    if key in top.mapping:
        raise BundleError.duplicate_key(key)
    budget.charge_alloc(64)
    top.mapping[key] = val


def parse_json_budgeted(
    data: bytes | bytearray | memoryview,
    budget: WorkBudget | None = None,
) -> JsonValue:
    """Parse RFC 8259 JSON bytes iteratively (``<= MAX_JSON_DEPTH = 32``).

    Rejects duplicate keys, trailing garbage, malformed numbers, lone UTF-16
    surrogates, and non-finite numbers under direct ``WorkBudget`` accounting.
    """
    b = resolve_work_budget(budget)
    b.charge(1)
    mv = validate_bytes_input(
        data, "json", MAX_MANIFEST_BYTES, "MAX_MANIFEST_BYTES"
    )
    if len(mv) == 0:
        raise BundleError.malformed_json(0, "empty JSON input")
    raw = bytes(mv)
    scan_work = max(1, (len(raw) + 15) // 16)
    b.check_available(scan_work, 0)
    b.charge(scan_work)

    scanner = _JsonScanner(raw)
    stack: list[_ArrayFrame | _ObjectFrame] = []
    root: list[JsonValue] = []
    expect_value = True

    while True:
        scanner.skip_ws()
        if expect_value:
            if scanner.pos >= scanner.n:
                raise BundleError.malformed_json(
                    scanner.pos, "unexpected end of JSON input"
                )
            scanner.count_token(b)
            ch = raw[scanner.pos]
            if ch == 0x7B:  # '{'
                if len(stack) >= MAX_JSON_DEPTH:
                    raise BundleError.limit_exceeded(
                        "MAX_JSON_DEPTH", len(stack) + 1, MAX_JSON_DEPTH
                    )
                scanner.pos += 1
                scanner.skip_ws()
                if scanner.pos < scanner.n and raw[scanner.pos] == 0x7D:  # '}'
                    scanner.count_token(b)
                    scanner.pos += 1
                    _attach_value(stack, root, {}, b)
                    expect_value = False
                else:
                    key = scanner.parse_string(b)
                    scanner.skip_ws()
                    if scanner.pos >= scanner.n or raw[scanner.pos] != 0x3A:
                        raise BundleError.malformed_json(
                            scanner.pos, "expected ':' after object key"
                        )
                    scanner.pos += 1
                    stack.append(_ObjectFrame(mapping={}, pending_key=key))
                    expect_value = True
            elif ch == 0x5B:  # '['
                if len(stack) >= MAX_JSON_DEPTH:
                    raise BundleError.limit_exceeded(
                        "MAX_JSON_DEPTH", len(stack) + 1, MAX_JSON_DEPTH
                    )
                scanner.pos += 1
                scanner.skip_ws()
                if scanner.pos < scanner.n and raw[scanner.pos] == 0x5D:  # ']'
                    scanner.count_token(b)
                    scanner.pos += 1
                    _attach_value(stack, root, [], b)
                    expect_value = False
                else:
                    stack.append(_ArrayFrame(items=[]))
                    expect_value = True
            elif ch == 0x22:  # '"'
                s = scanner.parse_string(b)
                _attach_value(stack, root, s, b)
                expect_value = False
            elif ch == 0x74:  # 't'
                if raw[scanner.pos : scanner.pos + 4] == b"true":
                    scanner.pos += 4
                    _attach_value(stack, root, True, b)
                    expect_value = False
                else:
                    raise BundleError.malformed_json(
                        scanner.pos, "invalid literal"
                    )
            elif ch == 0x66:  # 'f'
                if raw[scanner.pos : scanner.pos + 5] == b"false":
                    scanner.pos += 5
                    _attach_value(stack, root, False, b)
                    expect_value = False
                else:
                    raise BundleError.malformed_json(
                        scanner.pos, "invalid literal"
                    )
            elif ch == 0x6E:  # 'n'
                if raw[scanner.pos : scanner.pos + 4] == b"null":
                    scanner.pos += 4
                    _attach_value(stack, root, None, b)
                    expect_value = False
                else:
                    raise BundleError.malformed_json(
                        scanner.pos, "invalid literal"
                    )
            elif ch == 0x2D or _is_ascii_digit(ch):
                num = scanner.parse_number()
                _attach_value(stack, root, num, b)
                expect_value = False
            else:
                raise BundleError.malformed_json(
                    scanner.pos, "unexpected character while expecting JSON value"
                )
        elif stack:
            if scanner.pos >= scanner.n:
                raise BundleError.malformed_json(
                    scanner.pos, "unterminated JSON container"
                )
            ch = raw[scanner.pos]
            top = stack[-1]
            if isinstance(top, _ArrayFrame):
                if ch == 0x2C:  # ','
                    scanner.count_token(b)
                    scanner.pos += 1
                    expect_value = True
                elif ch == 0x5D:  # ']'
                    scanner.count_token(b)
                    scanner.pos += 1
                    arr_frame = stack.pop()
                    assert isinstance(arr_frame, _ArrayFrame)
                    _attach_value(stack, root, arr_frame.items, b)
                    expect_value = False
                else:
                    raise BundleError.malformed_json(
                        scanner.pos, "expected ',' or ']' in JSON array"
                    )
            else:
                if ch == 0x2C:  # ','
                    scanner.count_token(b)
                    scanner.pos += 1
                    scanner.skip_ws()
                    key = scanner.parse_string(b)
                    if key in top.mapping:
                        raise BundleError.duplicate_key(key)
                    scanner.skip_ws()
                    if scanner.pos >= scanner.n or raw[scanner.pos] != 0x3A:
                        raise BundleError.malformed_json(
                            scanner.pos, "expected ':' after object key"
                        )
                    scanner.pos += 1
                    top.pending_key = key
                    expect_value = True
                elif ch == 0x7D:  # '}'
                    scanner.count_token(b)
                    scanner.pos += 1
                    obj_frame = stack.pop()
                    assert isinstance(obj_frame, _ObjectFrame)
                    sorted_map = dict(
                        sorted(
                            obj_frame.mapping.items(),
                            key=lambda kv: kv[0].encode("utf-8"),
                        )
                    )
                    _attach_value(stack, root, sorted_map, b)
                    expect_value = False
                else:
                    raise BundleError.malformed_json(
                        scanner.pos, "expected ',' or '}' in JSON object"
                    )
        else:
            scanner.skip_ws()
            if scanner.pos < scanner.n:
                raise BundleError.malformed_json(
                    scanner.pos, "trailing garbage after JSON root value"
                )
            if not root:
                raise BundleError.malformed_json(
                    scanner.pos, "missing JSON root value"
                )
            return root[0]


def escape_json_str_bytes(s: object, budget: WorkBudget) -> bytes:
    """Escape a Python ``str`` into a quoted UTF-8 JSON string literal."""
    if not isinstance(s, str):
        raise BundleError.invalid_input(
            "json_string", f"expected str, got {type(s).__name__}"
        )
    if len(s) > MAX_MANIFEST_BYTES:
        raise BundleError.limit_exceeded(
            "MAX_MANIFEST_BYTES", len(s), MAX_MANIFEST_BYTES
        )
    try:
        raw_utf8 = s.encode("utf-8")
    except UnicodeEncodeError as exc:
        raise BundleError.invalid_input(
            "json_string", f"invalid UTF-8/surrogate in string: {exc}"
        ) from exc
    if len(raw_utf8) > MAX_JSON_STRING_BYTES:
        raise BundleError.limit_exceeded(
            "MAX_JSON_STRING_BYTES", len(raw_utf8), MAX_JSON_STRING_BYTES
        )

    out = bytearray(b'"')
    for ch in s:
        if ch == '"':
            out.extend(b'\\"')
        elif ch == "\\":
            out.extend(b"\\\\")
        elif ch == "\b":
            out.extend(b"\\b")
        elif ch == "\f":
            out.extend(b"\\f")
        elif ch == "\n":
            out.extend(b"\\n")
        elif ch == "\r":
            out.extend(b"\\r")
        elif ch == "\t":
            out.extend(b"\\t")
        elif ord(ch) < 0x20:
            out.extend(f"\\u{ord(ch):04x}".encode("ascii"))
        else:
            out.extend(ch.encode("utf-8"))
        if len(out) + 1 > MAX_MANIFEST_BYTES:
            raise BundleError.limit_exceeded(
                "MAX_MANIFEST_BYTES", len(out) + 1, MAX_MANIFEST_BYTES
            )
    out.append(0x22)
    budget.charge_alloc(len(out))
    return bytes(out)


def _append_out_bytes(
    out: bytearray, chunk: bytes, budget: WorkBudget
) -> None:
    next_len = len(out) + len(chunk)
    if next_len > MAX_MANIFEST_BYTES:
        raise BundleError.limit_exceeded(
            "MAX_MANIFEST_BYTES", next_len, MAX_MANIFEST_BYTES
        )
    budget.charge_alloc(len(chunk))
    out.extend(chunk)


def serialize_canonical_json_budgeted(
    value: object,
    budget: WorkBudget | None = None,
) -> bytes:
    """Serialize ``value`` into canonical compact deterministic UTF-8 JSON.

    Uses an explicit heap stack (zero recursion, ``<= MAX_JSON_DEPTH = 32``),
    sorts object keys lexicographically by UTF-8 byte order, flushes ``-0.0``
    to ``0.0``, and rejects non-finite floats or unsupported types.
    """
    b = resolve_work_budget(budget)
    out = bytearray()
    # Stack items: ("val", obj, depth) | ("key", str) | ("raw", bytes)
    ops: list[tuple[str, object, int]] = [("val", value, 0)]

    while ops:
        b.charge(1)
        kind, payload, depth = ops.pop()
        if kind == "raw":
            assert isinstance(payload, bytes)
            _append_out_bytes(out, payload, b)
        elif kind == "key":
            encoded_key = escape_json_str_bytes(payload, b)
            if len(out) + len(encoded_key) > MAX_MANIFEST_BYTES:
                raise BundleError.limit_exceeded(
                    "MAX_MANIFEST_BYTES",
                    len(out) + len(encoded_key),
                    MAX_MANIFEST_BYTES,
                )
            out.extend(encoded_key)
        else:
            if payload is None:
                _append_out_bytes(out, b"null", b)
            elif isinstance(payload, bool):
                _append_out_bytes(out, b"true" if payload else b"false", b)
            elif isinstance(payload, int):
                if payload < _I64_MIN or payload > _U64_MAX:
                    raise BundleError.invalid_input(
                        "json_int",
                        "integer outside signed 64-bit / unsigned 64-bit range",
                    )
                _append_out_bytes(out, str(payload).encode("ascii"), b)
            elif isinstance(payload, float):
                if not math.isfinite(payload):
                    raise BundleError.invalid_input(
                        "json_float", "cannot serialize non-finite float"
                    )
                clean = 0.0 if payload == 0.0 else payload
                rendered = repr(clean)
                if "." not in rendered and "e" not in rendered and "E" not in rendered:
                    rendered = f"{rendered}.0"
                _append_out_bytes(out, rendered.encode("ascii"), b)
            elif isinstance(payload, str):
                encoded_str = escape_json_str_bytes(payload, b)
                if len(out) + len(encoded_str) > MAX_MANIFEST_BYTES:
                    raise BundleError.limit_exceeded(
                        "MAX_MANIFEST_BYTES",
                        len(out) + len(encoded_str),
                        MAX_MANIFEST_BYTES,
                    )
                out.extend(encoded_str)
            elif isinstance(payload, (list, tuple)):
                if depth + 1 > MAX_JSON_DEPTH:
                    raise BundleError.limit_exceeded(
                        "MAX_JSON_DEPTH", depth + 1, MAX_JSON_DEPTH
                    )
                if len(payload) > MAX_JSON_ARRAY_LEN:
                    raise BundleError.limit_exceeded(
                        "MAX_JSON_ARRAY_LEN",
                        len(payload),
                        MAX_JSON_ARRAY_LEN,
                    )
                _append_out_bytes(out, b"[", b)
                ops.append(("raw", b"]", 0))
                for idx in range(len(payload) - 1, -1, -1):
                    ops.append(("val", payload[idx], depth + 1))
                    if idx > 0:
                        ops.append(("raw", b",", 0))
            elif isinstance(payload, dict):
                if depth + 1 > MAX_JSON_DEPTH:
                    raise BundleError.limit_exceeded(
                        "MAX_JSON_DEPTH", depth + 1, MAX_JSON_DEPTH
                    )
                if len(payload) > MAX_JSON_OBJECT_KEYS:
                    raise BundleError.limit_exceeded(
                        "MAX_JSON_OBJECT_KEYS",
                        len(payload),
                        MAX_JSON_OBJECT_KEYS,
                    )
                keyed: list[tuple[bytes, str, object]] = []
                for k, v in payload.items():
                    if not isinstance(k, str):
                        raise BundleError.invalid_input(
                            "json_key",
                            f"object keys must be str, got {type(k).__name__}",
                        )
                    try:
                        kb = k.encode("utf-8")
                    except UnicodeEncodeError as exc:
                        raise BundleError.invalid_input(
                            "json_key", f"invalid UTF-8 key: {exc}"
                        ) from exc
                    keyed.append((kb, k, v))
                keyed.sort(key=lambda item: item[0])
                _append_out_bytes(out, b"{", b)
                ops.append(("raw", b"}", 0))
                for idx in range(len(keyed) - 1, -1, -1):
                    _, k_str, v_obj = keyed[idx]
                    ops.append(("val", v_obj, depth + 1))
                    ops.append(("raw", b":", 0))
                    ops.append(("key", k_str, 0))
                    if idx > 0:
                        ops.append(("raw", b",", 0))
            else:
                raise BundleError.invalid_input(
                    "json_value",
                    f"unsupported JSON value type {type(payload).__name__}",
                )

    return bytes(out)
