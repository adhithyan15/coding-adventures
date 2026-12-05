"""TFV v1 parser and serializer (TF01 §2).

Pure Python implementation of the Test Fixture Vocabulary (TFV) line format.
Zero external dependencies.
"""

from __future__ import annotations

import struct
from collections.abc import Sequence
from dataclasses import dataclass
from typing import Any

HEADER = "tfv 1"
MAX_DEPTH = 64
MAX_INT_DIGITS = 1000
MAX_INPUT_BYTES = 1024 * 1024

# TF01: X, S and D bodies are lowercase hex in whole bytes.  `bytes.fromhex`
# alone would also accept uppercase digits and embedded spaces.
_HEX_DIGITS = frozenset("0123456789abcdef")


def is_lowercase_hex(body: str) -> bool:
    """True for an even-length string of ``0-9a-f`` (the empty string is fine)."""
    return len(body) % 2 == 0 and all(c in _HEX_DIGITS for c in body)


def _lower_hex(body: str, tok: str) -> bytes:
    if not is_lowercase_hex(body):
        raise ValueError(f"Hex must be even-length lowercase: {tok}")
    return bytes.fromhex(body)


def _parse_canonical_nat(s: str, name: str) -> int:
    """Parse a strict canonical non-negative integer (no sign, no leading zeros)."""
    if not s or not s.isdigit():
        raise ValueError(f"Invalid non-negative integer for {name}: {s!r}")
    if len(s) > 1 and s.startswith("0"):
        raise ValueError(f"Leading zero in {name}: {s!r}")
    if len(s) > MAX_INT_DIGITS:
        raise ValueError(f"{name} exceeds MAX_INT_DIGITS: {s!r}")
    return int(s)


def _parse_canonical_int(body: str) -> int:
    """Parse a strict canonical integer (no '+', no '_', no leading zero, no '-0')."""
    if not body:
        raise ValueError("Empty integer body")
    if body == "-0":
        raise ValueError("Invalid canonical integer: -0")
    if body.startswith("-"):
        rem = body[1:]
        if not rem or not rem.isdigit():
            raise ValueError(f"Invalid canonical negative integer: {body!r}")
        if rem == "0" or (len(rem) > 1 and rem.startswith("0")):
            raise ValueError(f"Leading zero in canonical negative integer: {body!r}")
        if len(rem) > MAX_INT_DIGITS:
            raise ValueError(f"Integer exceeds MAX_INT_DIGITS: {body!r}")
        return int(body)
    else:
        if not body.isdigit():
            raise ValueError(f"Invalid canonical integer: {body!r}")
        if len(body) > 1 and body.startswith("0"):
            raise ValueError(f"Leading zero in canonical integer: {body!r}")
        if len(body) > MAX_INT_DIGITS:
            raise ValueError(f"Integer exceeds MAX_INT_DIGITS: {body!r}")
        return int(body)


@dataclass(frozen=True)
class TFVRecord:
    """A single TFV record consisting of an identifier and named fields."""

    record_id: str
    fields: dict[str, Any]


def format_value(val: Any, depth: int = 0) -> str:
    """Format a Python value into canonical TFV prefix notation."""
    if depth > MAX_DEPTH:
        raise ValueError(f"Value nesting exceeds MAX_DEPTH ({MAX_DEPTH})")

    if val is None:
        return "N"
    if isinstance(val, bool):
        return "T" if val else "F"
    if isinstance(val, int):
        s = str(val)
        if len(s.lstrip("-")) > MAX_INT_DIGITS:
            raise ValueError(f"Integer exceeds MAX_INT_DIGITS ({MAX_INT_DIGITS})")
        return f"I{s}"
    if isinstance(val, float):
        packed = struct.pack(">d", val)
        return f"D{packed.hex().lower()}"
    if isinstance(val, (bytes, bytearray)):
        return f"X{bytes(val).hex().lower()}"
    if isinstance(val, str):
        return f"S{val.encode('utf-8').hex().lower()}"
    if isinstance(val, (list, tuple)):
        items = [format_value(item, depth + 1) for item in val]
        return f"L{len(val)}" + (" " + " ".join(items) if items else "")
    if isinstance(val, dict):
        pairs: list[str] = []
        for k, v in val.items():
            pairs.append(format_value(k, depth + 1))
            pairs.append(format_value(v, depth + 1))
        return f"M{len(val)}" + (" " + " ".join(pairs) if pairs else "")

    raise TypeError(f"Unsupported TFV value type: {type(val).__name__}")


class _TFVParser:
    def __init__(self, tokens: list[str]) -> None:
        self.tokens = tokens
        self.pos = 0

    def has_more(self) -> bool:
        return self.pos < len(self.tokens)

    def next_token(self) -> str:
        if self.pos >= len(self.tokens):
            raise ValueError("Unexpected end of tokens in TFV stream")
        tok = self.tokens[self.pos]
        self.pos += 1
        return tok

    def parse_value(self, depth: int = 0) -> Any:
        if depth > MAX_DEPTH:
            raise ValueError(f"Value nesting exceeds MAX_DEPTH ({MAX_DEPTH})")

        tok = self.next_token()
        if not tok:
            raise ValueError("Empty token in TFV stream")

        tag = tok[0]
        body = tok[1:]

        if tag == "N":
            if body:
                raise ValueError(f"Unexpected body for tag N: {tok}")
            return None
        if tag == "T":
            if body:
                raise ValueError(f"Unexpected body for tag T: {tok}")
            return True
        if tag == "F":
            if body:
                raise ValueError(f"Unexpected body for tag F: {tok}")
            return False
        if tag == "I":
            return _parse_canonical_int(body)
        if tag == "D":
            if len(body) != 16:
                raise ValueError(f"Float must have exactly 16 hex chars: {tok}")
            return struct.unpack(">d", _lower_hex(body, tok))[0]
        if tag == "X":
            return _lower_hex(body, tok)
        if tag == "S":
            return _lower_hex(body, tok).decode("utf-8")
        if tag == "L":
            count = _parse_canonical_nat(body, "L count")
            return [self.parse_value(depth + 1) for _ in range(count)]
        if tag == "M":
            count = _parse_canonical_nat(body, "M count")
            out: dict[Any, Any] = {}
            for _ in range(count):
                k = self.parse_value(depth + 1)
                v = self.parse_value(depth + 1)
                out[k] = v
            return out

        raise ValueError(f"Unknown TFV tag: {tag} in token {tok}")


def format_record(record: TFVRecord) -> str:
    """Format a single TFV record into its line string."""
    if not record.record_id or any(c.isspace() for c in record.record_id):
        msg = (
            "Invalid record_id: must not be empty or "
            f"contain whitespace: {record.record_id!r}"
        )
        raise ValueError(msg)
    tokens = [record.record_id, f"R{len(record.fields)}"]
    for k, v in record.fields.items():
        if not k or any(c.isspace() for c in k):
            raise ValueError(
                f"Invalid field key: must not be empty or contain whitespace: {k!r}"
            )
        tokens.append(f"K{k}")
        tokens.append(format_value(v))
    return " ".join(tokens)


def format_tfv(records: Sequence[TFVRecord]) -> str:
    """Format a sequence of records into complete TFV document."""
    lines = [HEADER]
    for r in records:
        lines.append(format_record(r))
    return "\n".join(lines) + "\n"


def parse_tfv(text: str) -> list[TFVRecord]:
    """Parse complete TFV text document into records."""
    encoded = text.encode("utf-8")
    if len(encoded) > MAX_INPUT_BYTES:
        msg = (
            f"TFV input size ({len(encoded)} bytes) "
            f"exceeds MAX_INPUT_BYTES ({MAX_INPUT_BYTES})"
        )
        raise ValueError(msg)
    lines = [ln.strip() for ln in text.strip().splitlines() if ln.strip()]
    if not lines:
        return []
    if lines[0] != HEADER:
        raise ValueError(f"Invalid TFV header: expected '{HEADER}', got '{lines[0]}'")

    records: list[TFVRecord] = []
    for line in lines[1:]:
        tokens = line.split(" ")
        if len(tokens) < 2:
            raise ValueError(f"Malformed TFV record line: {line}")
        record_id = tokens[0]
        if not record_id or any(c.isspace() for c in record_id):
            raise ValueError(f"Invalid record_id: {record_id!r}")
        field_count_tok = tokens[1]
        if not field_count_tok.startswith("R"):
            raise ValueError(
                f"Expected R<count> field indicator, got {field_count_tok}"
            )
        field_count = _parse_canonical_nat(field_count_tok[1:], "R field count")

        parser = _TFVParser(tokens[2:])
        fields: dict[str, Any] = {}
        for _ in range(field_count):
            k_tok = parser.next_token()
            if not k_tok.startswith("K"):
                raise ValueError(f"Expected K<name> field key, got {k_tok}")
            key_name = k_tok[1:]
            if not key_name or any(c.isspace() for c in key_name):
                raise ValueError(f"Invalid field key: {key_name!r}")
            val = parser.parse_value()
            fields[key_name] = val

        if parser.has_more():
            raise ValueError("Trailing tokens in TFV record line")

        records.append(TFVRecord(record_id=record_id, fields=fields))

    return records


# =============================================================================
# Strict TF01 L0 TFV Value AST, Parser, Canonical Encoder, and Deep Equality
# =============================================================================
#
# Why does TF01 L0 use an explicit ``TfvValue`` AST alongside the legacy
# native-Python ``parse_tfv``?  Python's built-in types cannot faithfully
# distinguish every TFV construct:
#
#   * ``True == 1 == 1.0`` and ``hash(True) == hash(1) == hash(1.0)`` in Python
#     dicts, whereas TFV keeps bool, int, and f64 strictly disjoint.
#   * ``-0.0 == +0.0`` in Python, whereas TF01 §3.1 requires ``-0 != +0``.
#   * ``float("nan") != float("nan")`` in Python, whereas TF01 §3.1 requires
#     every NaN payload to equal every other NaN.
#   * Python ``dict`` keys must be hashable, rejecting TFV list/map keys.
#
# Every TFV value therefore maps to one of eight frozen dataclasses, and
# ``TfvMap`` stores ordered ``(key, value)`` pairs checked for key distinctness
# via ``values_equal``.

_NAN_CANON_BITS = 0x7FF8_0000_0000_0000
_MAX_COUNT_DIGITS = 20  # 2^64 - 1 has 20 decimal digits; bounds huge-count DoS
_MASK64 = 0xFFFF_FFFF_FFFF_FFFF


class TfvError(ValueError):
    """Strict TF01 §2 / §8.1 parse or encode error carrying a 1-based line number."""

    def __init__(self, line: int, message: str) -> None:
        self.line = line
        self.message = message
        super().__init__(f"line {line}: {message}" if line > 0 else message)


def _is_ascii_digits(text: str) -> bool:
    """True for non-empty ASCII decimal digits ``0-9`` (rejects Arabic-Indic digits)."""
    return bool(text) and all("0" <= c <= "9" for c in text)


def _is_record_id(text: str) -> bool:
    """TF01 §2.1: record id must match ``[A-Za-z0-9._/-]+`` (ASCII only)."""
    return bool(text) and all(
        ("A" <= c <= "Z")
        or ("a" <= c <= "z")
        or ("0" <= c <= "9")
        or c in "._/-"
        for c in text
    )


def _is_field_name(text: str) -> bool:
    """TF01 §2.1: field name must match ``[a-z][a-z0-9_]*`` (ASCII only)."""
    if not text or not ("a" <= text[0] <= "z"):
        return False
    return all(
        ("a" <= c <= "z") or ("0" <= c <= "9") or c == "_"
        for c in text[1:]
    )


def _is_canonical_count(text: str) -> bool:
    """True for ``0`` or ``[1-9][0-9]*`` in ASCII digits."""
    if not _is_ascii_digits(text):
        return False
    return not (len(text) > 1 and text[0] == "0")


@dataclass(frozen=True)
class TfvNull:
    """TFV ``N`` null value."""

    kind: str = "null"


TFV_NULL = TfvNull()


@dataclass(frozen=True)
class TfvBool:
    """TFV ``T`` / ``F`` boolean value."""

    value: bool
    kind: str = "bool"

    def __post_init__(self) -> None:
        if not isinstance(self.value, bool):
            raise TypeError(f"TfvBool requires bool, got {type(self.value).__name__}")


@dataclass(frozen=True)
class TfvInt:
    """TFV ``I<int>`` arbitrary-precision integer (up to ``MAX_INT_DIGITS``)."""

    value: int
    kind: str = "int"

    def __post_init__(self) -> None:
        if isinstance(self.value, bool) or not isinstance(self.value, int):
            raise TypeError(f"TfvInt requires int, got {type(self.value).__name__}")
        digits = str(self.value).lstrip("-")
        if len(digits) > MAX_INT_DIGITS:
            raise ValueError(
                f"TfvInt exceeds MAX_INT_DIGITS ({len(digits)} > {MAX_INT_DIGITS})"
            )


@dataclass(frozen=True)
class TfvF64:
    """TFV ``D<16 hex>`` raw IEEE-754 64-bit float bit pattern."""

    bits: int
    kind: str = "f64"

    def __post_init__(self) -> None:
        if isinstance(self.bits, bool) or not isinstance(self.bits, int):
            raise TypeError(f"TfvF64 bits must be int, got {type(self.bits).__name__}")
        if not (0 <= self.bits <= _MASK64):
            raise ValueError(f"TfvF64 bits out of u64 range: {self.bits}")

    @classmethod
    def from_float(cls, val: float) -> TfvF64:
        """Construct ``TfvF64`` preserving exact IEEE-754 bits (incl. ``-0.0``)."""
        if not isinstance(val, float):
            raise TypeError(f"Expected float, got {type(val).__name__}")
        return cls(int.from_bytes(struct.pack(">d", val), "big"))

    def to_float(self) -> float:
        """Unpack the raw IEEE-754 bits into a Python ``float``."""
        return struct.unpack(">d", self.bits.to_bytes(8, "big"))[0]


@dataclass(frozen=True)
class TfvBytes:
    """TFV ``X<hex>`` immutable byte sequence."""

    value: bytes
    kind: str = "bytes"

    def __post_init__(self) -> None:
        if not isinstance(self.value, bytes):
            raise TypeError(f"TfvBytes requires bytes, got {type(self.value).__name__}")


@dataclass(frozen=True)
class TfvText:
    """TFV ``S<hex>`` valid UTF-8 text string."""

    value: str
    kind: str = "text"

    def __post_init__(self) -> None:
        if not isinstance(self.value, str):
            raise TypeError(f"TfvText requires str, got {type(self.value).__name__}")


@dataclass(frozen=True)
class TfvList:
    """TFV ``L<n>`` ordered sequence of values."""

    items: tuple[TfvValue, ...]
    kind: str = "list"

    def __init__(self, items: Sequence[TfvValue]) -> None:
        object.__setattr__(self, "items", tuple(items))
        object.__setattr__(self, "kind", "list")


@dataclass(frozen=True)
class TfvMap:
    """TFV ``M<n>`` order-preserving association list with deep-distinct keys."""

    entries: tuple[tuple[TfvValue, TfvValue], ...]
    kind: str = "map"

    def __init__(self, entries: Sequence[tuple[TfvValue, TfvValue]]) -> None:
        pairs = tuple((k, v) for k, v in entries)
        for idx, (key, _) in enumerate(pairs):
            for other, _ in pairs[idx + 1 :]:
                if values_equal(key, other):
                    raise TfvError(0, "map has two deep-equal keys")
        object.__setattr__(self, "entries", pairs)
        object.__setattr__(self, "kind", "map")


TfvValue = (
    TfvNull | TfvBool | TfvInt | TfvF64 | TfvBytes | TfvText | TfvList | TfvMap
)


@dataclass(frozen=True)
class TfvRecord:
    """A single strict TF01 record preserving field order."""

    id: str
    fields: tuple[tuple[str, TfvValue], ...]

    def field(self, name: str) -> TfvValue | None:
        """Return the value for ``name``, or ``None`` if absent."""
        for key, value in self.fields:
            if key == name:
                return value
        return None

    def fields_dict(self) -> dict[str, TfvValue]:
        """Return fields as a dictionary preserving written order."""
        return dict(self.fields)


def canonical_f64_bits(bits: int) -> int:
    """Canonicalize any IEEE-754 NaN payload to quiet NaN ``0x7ff8000000000000``.

    ``-0.0`` (``0x8000000000000000``) and ``+0.0`` (``0x0000000000000000``)
    have distinct bit patterns and remain distinct.
    """
    exponent = (bits >> 52) & 0x7FF
    mantissa = bits & ((1 << 52) - 1)
    if exponent == 0x7FF and mantissa != 0:
        return _NAN_CANON_BITS
    return bits


def values_equal(a: TfvValue, b: TfvValue, depth: int = 0) -> bool:
    """Pure TF01 §3.1 deep equality over ``TfvValue`` trees.

    Equivalence table:

    ===============  ==========================================================
    Kind             Equal when
    ===============  ==========================================================
    ``TfvNull``      always
    ``TfvBool``      same boolean value
    ``TfvInt``       same mathematical integer
    ``TfvF64``       ``canonical_f64_bits(a.bits) == canonical_f64_bits(b.bits)``
    ``TfvBytes``     same byte sequence (never equal to ``TfvText``)
    ``TfvText``      same scalar string (never equal to ``TfvBytes``)
    ``TfvList``      same length and pairwise ``values_equal``
    ``TfvMap``       same size and order-independent matching ``(k, v)`` pairs
    different kinds  never (e.g. ``I1 != D3ff0000000000000``)
    ===============  ==========================================================
    """
    if depth > MAX_DEPTH + 1:
        raise TfvError(0, f"deep_equal nesting exceeds MAX_DEPTH ({MAX_DEPTH})")
    if type(a) is not type(b):
        return False
    if isinstance(a, TfvNull):
        return True
    if isinstance(a, (TfvBool, TfvInt, TfvBytes, TfvText)):
        return a.value == b.value  # type: ignore[union-attr]
    if isinstance(a, TfvF64):
        return canonical_f64_bits(a.bits) == canonical_f64_bits(b.bits)  # type: ignore[union-attr]
    if isinstance(a, TfvList):
        assert isinstance(b, TfvList)
        if len(a.items) != len(b.items):
            return False
        return all(
            values_equal(x, y, depth + 1) for x, y in zip(a.items, b.items, strict=True)
        )
    if isinstance(a, TfvMap):
        assert isinstance(b, TfvMap)
        if len(a.entries) != len(b.entries):
            return False
        matched_b: set[int] = set()
        for a_key, a_val in a.entries:
            found = False
            for j, (b_key, b_val) in enumerate(b.entries):
                if j in matched_b:
                    continue
                if values_equal(a_key, b_key, depth + 1) and values_equal(
                    a_val, b_val, depth + 1
                ):
                    matched_b.add(j)
                    found = True
                    break
            if not found:
                return False
        return len(matched_b) == len(b.entries)
    raise TypeError(f"Unsupported TfvValue type: {type(a).__name__}")


def encode_tfv_value(value: TfvValue, depth: int = 0) -> str:
    """Encode a ``TfvValue`` into canonical TFV prefix notation."""
    if isinstance(value, TfvNull):
        return "N"
    if isinstance(value, TfvBool):
        return "T" if value.value else "F"
    if isinstance(value, TfvInt):
        digits = str(value.value)
        if len(digits.lstrip("-")) > MAX_INT_DIGITS:
            raise TfvError(0, f"integer exceeds {MAX_INT_DIGITS} digits")
        return f"I{digits}"
    if isinstance(value, TfvF64):
        return f"D{value.bits:016x}"
    if isinstance(value, TfvBytes):
        return "X" + value.value.hex()
    if isinstance(value, TfvText):
        try:
            encoded = value.value.encode("utf-8")
        except UnicodeEncodeError as err:
            raise TfvError(0, "text is not valid UTF-8") from err
        return "S" + encoded.hex()
    if isinstance(value, TfvList):
        if depth >= MAX_DEPTH:
            raise TfvError(0, f"lists and maps nest at most {MAX_DEPTH} deep")
        if not value.items:
            return "L0"
        parts = [f"L{len(value.items)}"]
        parts.extend(encode_tfv_value(item, depth + 1) for item in value.items)
        return " ".join(parts)
    if isinstance(value, TfvMap):
        if depth >= MAX_DEPTH:
            raise TfvError(0, f"lists and maps nest at most {MAX_DEPTH} deep")
        if not value.entries:
            return "M0"
        parts = [f"M{len(value.entries)}"]
        for k, v in value.entries:
            parts.append(encode_tfv_value(k, depth + 1))
            parts.append(encode_tfv_value(v, depth + 1))
        return " ".join(parts)
    raise TypeError(f"Unsupported TfvValue type: {type(value).__name__}")


def encode_tfv_record(
    record_id: str, fields: Sequence[tuple[str, TfvValue]]
) -> str:
    """Encode one record line in canonical TFV v1 syntax."""
    if not _is_record_id(record_id):
        raise TfvError(0, f"bad record id {record_id!r}")
    seen_fields: set[str] = set()
    tokens = [record_id, f"R{len(fields)}"]
    for name, val in fields:
        if not _is_field_name(name):
            raise TfvError(0, f"{record_id}: bad field name {name!r}")
        if name in seen_fields:
            raise TfvError(0, f"{record_id}: duplicate field {name!r}")
        seen_fields.add(name)
        tokens.append(f"K{name}")
        tokens.append(encode_tfv_value(val))
    return " ".join(tokens)


def encode_tfv_file(records: Sequence[TfvRecord]) -> str:
    """Encode a complete TFV v1 document from strict ``TfvRecord`` objects."""
    seen_ids: set[str] = set()
    lines = [HEADER]
    for rec in records:
        if rec.id in seen_ids:
            raise TfvError(0, f"duplicate record id {rec.id!r}")
        seen_ids.add(rec.id)
        lines.append(encode_tfv_record(rec.id, rec.fields))
    return "\n".join(lines) + "\n"


def _parse_tfv_count(body: str, line_no: int) -> int:
    # Check digit count before int() so Python's 4300-digit int limit cannot
    # leak a plain ValueError instead of TfvError.
    if not _is_canonical_count(body):
        raise TfvError(line_no, f"malformed count {body!r}")
    if len(body) > _MAX_COUNT_DIGITS:
        raise TfvError(line_no, "count too large")
    count = int(body)
    if count > _MASK64:
        raise TfvError(line_no, "count too large")
    return count


def _parse_tfv_int(body: str, line_no: int) -> int:
    if not body or body == "-0":
        raise TfvError(line_no, f"malformed integer token I{body}")
    digits = body[1:] if body[0] == "-" else body
    if not _is_ascii_digits(digits):
        raise TfvError(line_no, f"malformed integer token I{body}")
    if len(digits) > 1 and digits[0] == "0":
        raise TfvError(line_no, f"leading zero in integer I{body}")
    if len(digits) > MAX_INT_DIGITS:
        raise TfvError(line_no, f"integer exceeds {MAX_INT_DIGITS} digits")
    return int(body)


def _parse_tfv_value_at(
    tokens: list[str], pos: int, line_no: int, depth: int
) -> tuple[TfvValue, int]:
    if pos >= len(tokens):
        raise TfvError(line_no, "value missing")
    tok = tokens[pos]
    tag, body = tok[0], tok[1:]
    if tag == "N" and body == "":
        return TFV_NULL, pos + 1
    if tag == "T" and body == "":
        return TfvBool(True), pos + 1
    if tag == "F" and body == "":
        return TfvBool(False), pos + 1
    if tag == "I":
        return TfvInt(_parse_tfv_int(body, line_no)), pos + 1
    if tag == "D":
        if len(body) != 16 or not is_lowercase_hex(body):
            raise TfvError(line_no, f"malformed f64 token {tok!r}")
        return TfvF64(int(body, 16)), pos + 1
    if tag == "X":
        if not is_lowercase_hex(body):
            raise TfvError(line_no, f"malformed bytes token {tok!r}")
        return TfvBytes(bytes.fromhex(body)), pos + 1
    if tag == "S":
        if not is_lowercase_hex(body):
            raise TfvError(line_no, f"malformed text token {tok!r}")
        try:
            decoded = bytes.fromhex(body).decode("utf-8", errors="strict")
        except UnicodeDecodeError as err:
            raise TfvError(line_no, "text is not valid UTF-8") from err
        return TfvText(decoded), pos + 1
    if tag in ("L", "M"):
        if depth >= MAX_DEPTH:
            raise TfvError(line_no, f"lists and maps nest at most {MAX_DEPTH} deep")
        count = _parse_tfv_count(body, line_no)
        pos += 1
        if tag == "L":
            items: list[TfvValue] = []
            for _ in range(count):
                item, pos = _parse_tfv_value_at(tokens, pos, line_no, depth + 1)
                items.append(item)
            return TfvList(items), pos
        pairs: list[tuple[TfvValue, TfvValue]] = []
        for _ in range(count):
            key, pos = _parse_tfv_value_at(tokens, pos, line_no, depth + 1)
            val, pos = _parse_tfv_value_at(tokens, pos, line_no, depth + 1)
            for existing_key, _ in pairs:
                if values_equal(key, existing_key):
                    raise TfvError(line_no, "map has two deep-equal keys")
            pairs.append((key, val))
        return TfvMap(pairs), pos
    raise TfvError(line_no, f"malformed token {tok!r}")


def parse_tfv_value(tokens_text: str) -> TfvValue:
    """Parse a single canonical TFV value expression (used for tests and helpers)."""
    if not tokens_text or "\r" in tokens_text or "\n" in tokens_text:
        raise TfvError(1, "invalid TFV value text")
    tokens = tokens_text.split(" ")
    if any(tok == "" for tok in tokens):
        raise TfvError(1, "empty token in TFV value")
    val, pos = _parse_tfv_value_at(tokens, 0, 1, 0)
    if pos != len(tokens):
        raise TfvError(1, "trailing tokens in TFV value")
    return val


def parse_tfv_file(text: str) -> list[TfvRecord]:
    """Strictly parse a TFV v1 document per TF01 §2 and §8.1.

    Unlike the legacy ``parse_tfv``, this parser:
    - rejects empty files, missing headers, BOMs, and ``\\r`` in record lines;
    - skips blank lines and ``#`` comment lines while counting line numbers;
    - rejects leading, trailing, or doubled spaces and non-ASCII digits;
    - enforces depth <= 64 (outermost container at depth 1) and unique record IDs;
    - returns typed ``TfvRecord`` / ``TfvValue`` objects preserving NaN payloads,
      ``-0.0`` bits, and arbitrary map keys.
    """
    encoded = text.encode("utf-8", errors="strict")
    if len(encoded) > MAX_INPUT_BYTES:
        raise TfvError(
            1,
            f"TFV input size ({len(encoded)} bytes) exceeds MAX_INPUT_BYTES "
            f"({MAX_INPUT_BYTES})",
        )
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    if not lines or lines[0] != HEADER:
        raise TfvError(1, "first line must be exactly 'tfv 1'")

    records: list[TfvRecord] = []
    seen_ids: set[str] = set()
    for line_no, line in enumerate(lines[1:], start=2):
        if line == "" or line.startswith("#"):
            continue
        if "\r" in line:
            raise TfvError(line_no, "carriage return")
        tokens = line.split(" ")
        if any(tok == "" for tok in tokens):
            raise TfvError(line_no, "empty token (double, leading or trailing space)")
        if len(tokens) < 2 or not _is_record_id(tokens[0]):
            raise TfvError(line_no, "bad record id")
        record_id, head = tokens[0], tokens[1]
        if record_id in seen_ids:
            raise TfvError(line_no, f"duplicate record id {record_id!r}")
        if not head.startswith("R"):
            raise TfvError(line_no, f"expected R<count>, got {head!r}")
        field_count = _parse_tfv_count(head[1:], line_no)

        pos = 2
        fields: list[tuple[str, TfvValue]] = []
        seen_fields: set[str] = set()
        for _ in range(field_count):
            if pos >= len(tokens):
                raise TfvError(line_no, "record ends early")
            k_tok = tokens[pos]
            if not k_tok.startswith("K") or not _is_field_name(k_tok[1:]):
                raise TfvError(line_no, f"expected K<field>, got {k_tok!r}")
            field_name = k_tok[1:]
            if field_name in seen_fields:
                raise TfvError(line_no, f"duplicate field {field_name!r}")
            seen_fields.add(field_name)
            val, pos = _parse_tfv_value_at(tokens, pos + 1, line_no, 0)
            fields.append((field_name, val))
        if pos != len(tokens):
            raise TfvError(line_no, "trailing tokens")

        seen_ids.add(record_id)
        records.append(TfvRecord(id=record_id, fields=tuple(fields)))
    return records


def to_tfv_value(val: Any, depth: int = 0) -> TfvValue:
    """Convert a native Python value into a typed ``TfvValue``."""
    if val is None:
        return TFV_NULL
    if isinstance(val, TfvValue):
        return val
    if isinstance(val, bool):
        return TfvBool(val)
    if isinstance(val, int):
        return TfvInt(val)
    if isinstance(val, float):
        return TfvF64.from_float(val)
    if isinstance(val, (bytes, bytearray)):
        return TfvBytes(bytes(val))
    if isinstance(val, str):
        return TfvText(val)
    if isinstance(val, (list, tuple)):
        if depth >= MAX_DEPTH:
            raise TfvError(0, f"lists and maps nest at most {MAX_DEPTH} deep")
        return TfvList([to_tfv_value(item, depth + 1) for item in val])
    if isinstance(val, dict):
        if depth >= MAX_DEPTH:
            raise TfvError(0, f"lists and maps nest at most {MAX_DEPTH} deep")
        return TfvMap(
            [
                (to_tfv_value(k, depth + 1), to_tfv_value(v, depth + 1))
                for k, v in val.items()
            ]
        )
    raise TypeError(f"Unsupported value type for TFV conversion: {type(val).__name__}")
