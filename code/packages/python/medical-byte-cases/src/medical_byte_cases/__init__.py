"""Byte-safe case variants and semantic cohort keys for bounded research notes.

Case changes are a transport operation, not an interpretation oracle. Clinical
labels come from the caller's independently checked source. In particular,
``no fever`` still contains a denied fact; it is not an empty negative example.
"""

import json
import re
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from hashlib import sha256

ATTRIBUTES = ("kind", "subject", "predicate", "value", "polarity", "certainty", "time")
_UPPER = bytes.maketrans(b"abcdefghijklmnopqrstuvwxyz", b"ABCDEFGHIJKLMNOPQRSTUVWXYZ")
_LOWER = bytes.maketrans(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ", b"abcdefghijklmnopqrstuvwxyz")


@dataclass(frozen=True)
class Span:
    """Half-open UTF-8 byte interval with its exact original quote."""

    start: int
    end: int
    quote: str


@dataclass(frozen=True)
class Example:
    """A transformed source and immutable, occurrence-preserving byte citations."""

    text: str
    spans: tuple[Span, ...]


def transform(source: bytes, mode: str, *, limit: int = 128) -> bytes:
    """Map ASCII letters only; reject overflow rather than clipping evidence.

    UTF-8's continuation and leading bytes are all >=128. The two translation
    tables change only ASCII letters, so every non-ASCII byte and every byte
    position survives, including after a multibyte character.
    """
    if (
        type(source) is not bytes
        or type(limit) is not int
        or not 1 <= limit <= 65536
        or not 1 <= len(source) <= limit
        or type(mode) is not str
        or mode not in ("original", "upper", "lower", "mixed")
    ):
        raise ValueError("invalid source, case mode or byte budget")
    source.decode("utf-8")
    if mode == "original":
        return source
    if mode == "upper":
        return source.translate(_UPPER)
    if mode == "lower":
        return source.translate(_LOWER)
    return bytes(
        bytes((value,)).translate(_UPPER if i % 2 else _LOWER)[0] for i, value in enumerate(source)
    )


def augment(text: str, spans: Sequence[Span], mode: str, *, limit: int = 128) -> Example:
    """Check source quotes before deriving corresponding case-variant quotes.

    Identical strings at two byte intervals remain two occurrences. Overlapping
    or out-of-order intervals are rejected instead of quietly repairing labels.
    """
    if type(text) is not str or not isinstance(spans, (tuple, list)) or len(spans) > 128:
        raise ValueError("invalid source text or span population")
    source = text.encode("utf-8")
    changed = transform(source, mode, limit=limit)
    previous = 0
    result = []
    for span in spans:
        if (
            not isinstance(span, Span)
            or type(span.start) is not int
            or type(span.end) is not int
            or not previous <= span.start < span.end <= len(source)
            or type(span.quote) is not str
        ):
            raise ValueError("invalid or overlapping source span")
        if source[span.start : span.end].decode("utf-8") != span.quote:
            raise ValueError("source quote differs from its declared byte interval")
        result.append(Span(span.start, span.end, changed[span.start : span.end].decode("utf-8")))
        previous = span.end
    return Example(changed.decode("utf-8"), tuple(result))


def _label(value: object) -> bool:
    return type(value) is str and 1 <= len(value) <= 128


def semantic_key(items: Sequence[Mapping[str, str]]) -> str:
    """Ignore IDs/formatting; preserve every semantic field and multiplicity.

    An empty annotation has no positive-meaning identity. Hashing every empty
    list into the same cohort, or appending reference ordinals to make cohorts
    look diverse, are both unsuitable negative-group contracts.
    """
    if not isinstance(items, (list, tuple)) or not 1 <= len(items) <= 128:
        raise ValueError("positive semantic identity requires a bounded nonempty population")
    values = []
    for item in items:
        if not isinstance(item, Mapping) or any(not _label(item.get(k)) for k in ATTRIBUTES):
            raise ValueError("missing or invalid semantic label")
        values.append(tuple(item[k] for k in ATTRIBUTES))
    return sha256(json.dumps(sorted(values), separators=(",", ":")).encode()).hexdigest()


def negative_pair_key(identities: Sequence[tuple[str, str]]) -> str:
    """Identify a declared quoted-concept contrast, not its spelling or ordinal.

    This key only describes the caller's declared metadata contract. It does not
    determine whether arbitrary real text asserts a fact or is clinically true.
    """
    if not isinstance(identities, (list, tuple)) or len(identities) != 2:
        raise ValueError("a negative pair requires two canonical identities")
    pairs = []
    for pair in identities:
        if (
            not isinstance(pair, (list, tuple))
            or len(pair) != 2
            or not all(_label(value) for value in pair)
        ):
            raise ValueError("invalid canonical predicate/value identity")
        pairs.append(tuple(pair))
    if pairs[0] == pairs[1]:
        raise ValueError("a quoted pair must contain two distinct concepts")
    return sha256(json.dumps(sorted(pairs), separators=(",", ":")).encode()).hexdigest()


def partition(key: str) -> str:
    """Assign semantic groups before rendering: bucket0 DEV,1 TEST, the rest TRAIN."""
    if type(key) is not str or re.fullmatch(r"[0-9a-f]{64}", key) is None:
        raise ValueError("expected a canonical SHA256 semantic key")
    bucket = int(key[:8], 16) % 10
    return "dev" if bucket == 0 else "test" if bucket == 1 else "train"
