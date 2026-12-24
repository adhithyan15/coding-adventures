"""Security bounds, scalar validators, and fail-closed error taxonomy for
``audio_project_bundle`` (``AUD10``).

Every public constructor, parser, serializer, path validator, and recovery
routine enforces upfront resource limits and checked arithmetic:

- **CWE-20 (Improper Input Validation)**: Non-finite floats, NUL/control
  characters, malformed timecodes, ``bool``-as-``int`` confusion, and
  empty/invalid identifiers fail closed.
- **CWE-22 (Path Traversal)**: Strict relative path containment rejects
  ``..``, ``.``, leading/trailing slashes, backslashes, UNC paths, Windows
  drive prefixes, NTFS Alternate Data Streams, reserved Windows device names,
  and symlink/junction bundle metadata.
- **CWE-190 / CWE-191 (Integer Overflow / Underflow)**: Checked ``U64`` bounds
  on every offset, count, length, and budget calculation.
- **CWE-400 / CWE-674 / CWE-1333**: Upfront caps on manifest bytes, asset
  counts, JSON nesting (``MAX_JSON_DEPTH = 32`` iterative), journal entries,
  EDL/label bounds, cumulative ``WorkBudget`` / ``MAX_ALLOC_BYTES``, and zero
  regular expressions.
"""

from __future__ import annotations

from collections.abc import Sequence

SCHEMA_VERSION: str = "aud10-project-bundle-v1"

MAX_MANIFEST_BYTES: int = 16_777_216
MAX_ASSETS: int = 16_384
MAX_JSON_DEPTH: int = 32
MAX_JSON_STRING_BYTES: int = 65_536
MAX_JSON_ARRAY_LEN: int = 65_536
MAX_JSON_OBJECT_KEYS: int = 65_536
MAX_JSON_TOKENS: int = 2_097_152
MAX_JSON_NUMBER_BYTES: int = 512

MAX_PATH_BYTES: int = 512
MAX_PATH_SEGMENTS: int = 32
MAX_SEGMENT_BYTES: int = 128

MAX_ASSET_ID_BYTES: int = 128
MAX_PROJECT_NAME_BYTES: int = 256
MAX_ASSET_BYTES: int = 1_073_741_824
MAX_TRACKS: int = 4_096
MIN_SAMPLE_RATE_HZ: int = 8_000
MAX_SAMPLE_RATE_HZ: int = 384_000

MAX_JOURNAL_ENTRIES: int = 65_536
MAX_JOURNAL_BYTES: int = 33_554_432
MAX_JOURNAL_PAYLOAD_BYTES: int = 65_536

MAX_EDL_BYTES: int = 4_194_304
MAX_EDL_EVENTS: int = 16_384
MAX_EDL_LINE_BYTES: int = 1_024

MAX_LABEL_BYTES: int = 4_194_304
MAX_LABELS: int = 65_536
MAX_LABEL_TEXT_BYTES: int = 1_024
MAX_LABEL_TIME_SEC: float = 1.0e9
SUBNORMAL_THRESHOLD: float = 1.0e-30

MAX_WORK_BUDGET: int = 268_435_456
MAX_ALLOC_BYTES: int = 67_108_864

U32_MAX: int = (1 << 32) - 1
U64_MAX: int = (1 << 64) - 1


class BundleError(ValueError):
    """Fail-closed error taxonomy for ``audio_project_bundle`` (``AUD10``)."""

    def __init__(
        self,
        kind: str,
        message: str,
        *,
        field: str | None = None,
        reason: str | None = None,
        context: str | None = None,
        limit: str | None = None,
        actual: object = None,
        max_value: int | None = None,
        key: str | None = None,
        offset: int | None = None,
        seq: int | None = None,
        expected: int | None = None,
        line: int | None = None,
        requested: int | None = None,
        remaining: int | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.reason = reason
        self.context = context
        self.limit = limit
        self.actual = actual
        self.max = max_value
        self.key = key
        self.offset = offset
        self.seq = seq
        self.expected = expected
        self.line = line
        self.requested = requested
        self.remaining = remaining

    @classmethod
    def invalid_input(cls, field: str, reason: str) -> BundleError:
        """Create an ``InvalidInput`` error (**CWE-20**)."""
        return cls(
            "InvalidInput",
            f"invalid input '{field}': {reason}",
            field=field,
            reason=reason,
        )

    @classmethod
    def arithmetic_overflow(cls, context: str) -> BundleError:
        """Create an ``ArithmeticOverflow`` error (**CWE-190 / CWE-191**)."""
        return cls(
            "ArithmeticOverflow",
            f"arithmetic overflow during {context}",
            context=context,
        )

    @classmethod
    def limit_exceeded(
        cls, limit: str, actual: int, max_value: int
    ) -> BundleError:
        """Create a ``LimitExceeded`` error (**CWE-400 / CWE-789**)."""
        return cls(
            "LimitExceeded",
            f"{limit} exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def path_violation(cls, reason: str) -> BundleError:
        """Create a ``PathViolation`` error (**CWE-22**)."""
        return cls(
            "PathViolation",
            f"path containment violation: {reason}",
            reason=reason,
        )

    @classmethod
    def duplicate_key(cls, key: str) -> BundleError:
        """Create a ``DuplicateKey`` error (**CWE-20**)."""
        return cls(
            "DuplicateKey",
            f"duplicate key '{key}'",
            key=key,
        )

    @classmethod
    def malformed_json(cls, offset: int, reason: str) -> BundleError:
        """Create a ``MalformedJson`` error (**CWE-20**)."""
        return cls(
            "MalformedJson",
            f"malformed JSON at byte {offset}: {reason}",
            offset=offset,
            reason=reason,
        )

    @classmethod
    def checksum_mismatch(cls, seq: int = 0) -> BundleError:
        """Create a ``ChecksumMismatch`` error (**CWE-345**)."""
        return cls(
            "ChecksumMismatch",
            f"checksum mismatch at sequence {seq}",
            seq=seq,
        )

    @classmethod
    def sequence_error(cls, expected: int, actual: int) -> BundleError:
        """Create a ``SequenceError`` error."""
        return cls(
            "SequenceError",
            f"sequence error: expected {expected}, got {actual}",
            expected=expected,
            actual=actual,
        )

    @classmethod
    def malformed_exchange(cls, line: int, reason: str) -> BundleError:
        """Create a ``MalformedExchange`` error (**CWE-20 / CWE-116**)."""
        return cls(
            "MalformedExchange",
            f"malformed interchange at line {line}: {reason}",
            line=line,
            reason=reason,
        )

    @classmethod
    def work_budget_exhausted(
        cls, requested: int, remaining: int
    ) -> BundleError:
        """Create a ``WorkBudgetExhausted`` error (**CWE-400 / CWE-407**)."""
        return cls(
            "WorkBudgetExhausted",
            f"work budget exhausted: requested {requested}, remaining {remaining}",
            requested=requested,
            remaining=remaining,
        )


def validate_int_no_bool(field: str, value: object) -> int:
    """Validate an integer while rejecting ``bool`` (**CWE-20**)."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise BundleError.invalid_input(
            field, f"must be an integer, got {type(value).__name__}"
        )
    return value


def validate_u64(field: str, value: object) -> int:
    """Validate an unsigned 64-bit integer in ``[0, 2^64 - 1]``."""
    v = validate_int_no_bool(field, value)
    if v < 0:
        raise BundleError.invalid_input(field, "must be >= 0")
    if v > U64_MAX:
        raise BundleError.arithmetic_overflow(field)
    return v


def validate_u32(field: str, value: object) -> int:
    """Validate an unsigned 32-bit integer in ``[0, 2^32 - 1]``."""
    v = validate_int_no_bool(field, value)
    if v < 0:
        raise BundleError.invalid_input(field, "must be >= 0")
    if v > U32_MAX:
        raise BundleError.arithmetic_overflow(field)
    return v


def validate_bytes_input(
    data: object,
    context: str = "bundle",
    max_bytes: int = MAX_JOURNAL_BYTES,
    limit_name: str = "MAX_JOURNAL_BYTES",
) -> memoryview:
    """Validate binary buffer input and ``len <= max_bytes`` before copying."""
    if not isinstance(data, (bytes, bytearray, memoryview)):
        raise BundleError.invalid_input(
            context, f"expected bytes-like input, got {type(data).__name__}"
        )
    mv = memoryview(data)
    if mv.ndim != 1 or mv.format != "B":
        raise BundleError.invalid_input(
            context, "expected 1-D unsigned byte buffer"
        )
    if len(mv) > max_bytes:
        raise BundleError.limit_exceeded(limit_name, len(mv), max_bytes)
    return mv


def validate_str_utf8_bounded(
    field: str,
    text: object,
    max_bytes: int,
    limit_name: str,
) -> bytes:
    """Validate ``str`` type and UTF-8 byte length <= ``max_bytes`` upfront.

    Checks ``len(text) > max_bytes`` BEFORE encoding to UTF-8 so oversized
    untrusted strings are rejected in ``O(1)`` without allocating.
    """
    if not isinstance(text, str):
        raise BundleError.invalid_input(
            field, f"expected str, got {type(text).__name__}"
        )
    if len(text) > max_bytes:
        raise BundleError.limit_exceeded(limit_name, len(text), max_bytes)
    try:
        encoded = text.encode("utf-8")
    except UnicodeEncodeError as exc:
        raise BundleError.invalid_input(field, f"invalid UTF-8: {exc}") from exc
    if len(encoded) > max_bytes:
        raise BundleError.limit_exceeded(limit_name, len(encoded), max_bytes)
    return encoded


def validate_sequence_bounds(
    seq: object, field: str, max_len: int
) -> Sequence[object]:
    """Validate sequence type (rejecting strings/byte buffers) and max length."""
    if isinstance(seq, (str, bytes, bytearray, memoryview)) or not isinstance(
        seq, Sequence
    ):
        raise BundleError.invalid_input(
            field, f"must be a sequence, got {type(seq).__name__}"
        )
    if len(seq) > max_len:
        raise BundleError.limit_exceeded(field, len(seq), max_len)
    return seq


def validate_sample_rate(sample_rate_hz: object) -> int:
    """Validate sample rate in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    sr = validate_int_no_bool("sample_rate_hz", sample_rate_hz)
    if sr < MIN_SAMPLE_RATE_HZ or sr > MAX_SAMPLE_RATE_HZ:
        raise BundleError.invalid_input(
            "sample_rate_hz",
            f"{sr} Hz out of range [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]",
        )
    return sr


def validate_asset_id(asset_id: object) -> str:
    """Validate canonical ``asset_id`` (``1..=128``, ASCII ``[A-Za-z0-9_.-]``)."""
    encoded = validate_str_utf8_bounded(
        "asset_id", asset_id, MAX_ASSET_ID_BYTES, "MAX_ASSET_ID_BYTES"
    )
    assert isinstance(asset_id, str)
    if not encoded:
        raise BundleError.invalid_input("asset_id", "must be non-empty")
    for b in encoded:
        is_alnum = (
            (0x30 <= b <= 0x39) or (0x41 <= b <= 0x5A) or (0x61 <= b <= 0x7A)
        )
        if not (is_alnum or b in (0x5F, 0x2E, 0x2D)):  # '_', '.', '-'
            raise BundleError.invalid_input(
                "asset_id", "only ASCII [A-Za-z0-9_.-] allowed"
            )
    if asset_id in (".", ".."):
        raise BundleError.invalid_input(
            "asset_id", "dot segments are forbidden as asset_id"
        )
    return asset_id


def is_forbidden_control_or_bidi(ch: str) -> bool:
    """Return ``True`` if ``ch`` is a control, surrogate, or Unicode BIDI char.

    Covers C0 (``0x00..=0x1F``), DEL (``0x7F``), C1 (``0x80..=0x9F``), UTF-16
    surrogate codepoints (``0xD800..=0xDFFF``), and BIDI / invisible format
    spoofing characters (**CWE-451**).
    """
    if not isinstance(ch, str) or len(ch) != 1:
        raise BundleError.invalid_input(
            "ch", "expected a single-character str"
        )
    code = ord(ch)
    if code < 0x20 or code == 0x7F or (0x80 <= code <= 0x9F):
        return True
    if 0xD800 <= code <= 0xDFFF:
        return True
    return (
        code in (0x00AD, 0x061C, 0x180E, 0xFEFF)
        or (0x200B <= code <= 0x200F)
        or (0x202A <= code <= 0x202E)
        or (0x2060 <= code <= 0x2064)
        or (0x2066 <= code <= 0x206F)
        or (0xFFF9 <= code <= 0xFFFB)
    )


def validate_project_name(name: object) -> str:
    """Validate project name (``1..=256`` bytes, no control or BIDI chars)."""
    encoded = validate_str_utf8_bounded(
        "project_name", name, MAX_PROJECT_NAME_BYTES, "MAX_PROJECT_NAME_BYTES"
    )
    assert isinstance(name, str)
    if not encoded:
        raise BundleError.invalid_input("project_name", "must be non-empty")
    if any(is_forbidden_control_or_bidi(ch) for ch in name):
        raise BundleError.invalid_input(
            "project_name",
            "control or Unicode BIDI/format characters are forbidden",
        )
    return name
