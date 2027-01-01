"""Original-byte provenance for one exported NN58 affine head and fragment."""

import re
from collections import defaultdict

from .pool import feature_score, score
from .schema import BYTE_FEATURE_WIDTHS, DIGITS, byte_features

# Walk the units that can collapse during feature normalization. The final
# alternative consumes one remaining byte, including UTF-8 continuation bytes.
_RAW_UNITS = re.compile(rb"\s+|" + DIGITS.pattern + rb"|\S")


def _normalize_with_origins(fragment, offset):
    normalized = bytearray(b" ")
    origins = [None]
    for match in _RAW_UNITS.finditer(fragment.lower()):
        start, end = match.span()
        part = match[0]
        if part.isspace():
            if start == 0 or end == len(fragment):
                continue
            part = b" "
        elif part.isdigit():
            part = b"#"
        normalized.extend(part)
        origins.append((offset + start, offset + end))
    normalized.extend(b" ")
    origins.append(None)
    return bytes(normalized), origins


def _occurrences(normalized, origins):
    by_gram = defaultdict(list)
    for width in BYTE_FEATURE_WIDTHS:
        for start in range(len(normalized) - width + 1):
            end = start + width
            real = [origin for origin in origins[start:end] if origin is not None]
            by_gram[normalized[start:end].hex()].append(
                {
                    "normalized_span": [start, end],
                    "raw_span": [real[0][0], real[-1][1]] if real else None,
                    "left_padding": start == 0,
                    "right_padding": end == len(normalized),
                }
            )
    return by_gram


def trace_head(raw: bytes, head, *, span: tuple[int, int] | None = None):
    """Explain a selected in-memory head on a half-open interval in raw bytes."""
    start, end = (0, len(raw)) if span is None else span
    if not 0 <= start <= end <= len(raw):
        raise ValueError("invalid byte span for affine trace")
    fragment = raw[start:end]
    normalized, origins = _normalize_with_origins(fragment, start)
    by_gram = _occurrences(normalized, origins)
    grams = byte_features(fragment)
    if by_gram.keys() != grams:
        raise RuntimeError("affine trace normalization differs from byte features")

    normalizer = max(len(grams), 1) ** 0.5
    affine_weight = head["weight"]
    ngrams = head["ngrams"]
    terms = []
    for gram in sorted(grams):
        coefficient = ngrams.get(gram, 0.0)
        # A binary gram adds one term even when several input windows produced it.
        terms.append(
            {
                "gram": gram,
                "coefficient": coefficient,
                "contribution": affine_weight * (coefficient / normalizer),
                "occurrences": by_gram[gram],
            }
        )
    value = score(head, grams)
    threshold = head["threshold"]
    return {
        "fragment_span": [start, end],
        "normalized_hex": normalized.hex(),
        "normalizer": normalizer,
        "probe": feature_score(ngrams, grams),
        "weight": affine_weight,
        "bias": head["bias"],
        "threshold": threshold,
        "score": value,
        "margin": value - threshold,
        "terms": terms,
    }


def reconstruct_score(trace):
    """Replay the production reduction using the original term coefficients."""
    # Normalizing a normalized fragment restores its two edge spaces and
    # keeps the same feature enumeration and reduction as the original head.
    grams = byte_features(bytes.fromhex(trace["normalized_hex"]))
    head = {
        "ngrams": {term["gram"]: term["coefficient"] for term in trace["terms"]},
        "weight": trace["weight"],
        "bias": trace["bias"],
    }
    return score(head, grams)
