"""Independent RFC 9846 §7.1 oracle and canonical corpus checker.

This deliberately uses only Python's standard library and the presentation
syntax's concatenation model. It never imports or invokes the Rust subject.
Run with --write only when reviewing an intentional corpus change. Normal
builds use --check and refuse any drift in inputs or independently derived
expected bytes.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

CORPUS = Path(__file__).with_name("cases.json")
PROVENANCE = {
    "rfc": "RFC 9846",
    "section": "7.1",
    "source": "HkdfLabel presentation syntax",
    "url": "https://www.rfc-editor.org/rfc/rfc9846.html#section-7.1",
}
PREFIX = b"tls13 "


def classify(label: bytes, context: bytes) -> str | None:
    """Return the public constructor error category, in contract order."""
    if len(label) == 0:
        return "EmptyLabel"
    if len(label) > 249:
        return "LabelTooLong"
    if len(context) > 255:
        return "ContextTooLong"
    return None


def encode(output_length: int, label: bytes, context: bytes) -> bytes:
    """Derive HkdfLabel bytes from RFC field order and length syntax."""
    if classify(label, context) is not None:
        raise ValueError("input is outside the public framing domain")
    prefixed_label = PREFIX + label
    return (
        output_length.to_bytes(2, "big")
        + bytes((len(prefixed_label),))
        + prefixed_label
        + bytes((len(context),))
        + context
    )


def make_case(
    case_id: str,
    output_length: int,
    label: bytes,
    context: bytes,
    *,
    expected_error: str | None = None,
) -> dict[str, object]:
    if not 0 <= output_length <= 0xFFFF:
        raise ValueError(f"{case_id}: output length is outside the u16 input type")
    error = classify(label, context)
    if error != expected_error:
        raise AssertionError(
            f"{case_id}: oracle classified {error!r}, expected {expected_error!r}"
        )
    case: dict[str, object] = {
        "id": case_id,
        "provenance": PROVENANCE,
        "output_length": output_length,
        "label_hex": label.hex(),
        "context_hex": context.hex(),
    }
    if expected_error is None:
        case["expected_hex"] = encode(output_length, label, context).hex()
    else:
        case["expected_error"] = expected_error
    return case


def canonical_corpus() -> dict[str, object]:
    valid = [
        # The minimum length and a non-byte-symmetric length exercise BE16.
        make_case("minimum-empty-context", 0, b"A", b""),
        make_case("asymmetric-u16-and-two-context-bytes", 0x1234, b"key", b"\x00\xff"),
        make_case(
            "opaque-nonascii-label-and-one-context-byte",
            0xFFFF,
            b"\x00\x80\xff",
            b"\x80",
        ),
        # Exercise the caller-label boundary and a large but shorter context.
        make_case("caller-label-248", 16, bytes(range(248)), b""),
        make_case("context-254", 12, b"iv", bytes(range(254))),
        # 2 + 1 + 255 + 1 + 255 = 514 bytes, the maximum for this API.
        make_case("maximum-label-and-context", 0xFFFF, b"x" * 249, b"y" * 255),
    ]
    invalid = [
        make_case("empty-label", 16, b"", b"", expected_error="EmptyLabel"),
        make_case("label-250", 16, b"l" * 250, b"", expected_error="LabelTooLong"),
        make_case("context-256", 16, b"k", b"c" * 256, expected_error="ContextTooLong"),
        # Competing invalid inputs pin constructor validation precedence.
        make_case(
            "empty-label-before-context-256",
            16,
            b"",
            b"c" * 256,
            expected_error="EmptyLabel",
        ),
        make_case(
            "label-250-before-context-256",
            16,
            b"l" * 250,
            b"c" * 256,
            expected_error="LabelTooLong",
        ),
    ]
    return {
        "schema": "tls13-hkdf-label-corpus-v1",
        "normative_baseline": "RFC 9846 §7.1",
        "oracle": "hkdf_label_oracle.py, Python standard library only",
        "wire_model": "BE16(L) || U8(6 + len(label)) || b'tls13 ' || label || U8(len(context)) || context",
        "valid_cases": valid,
        "invalid_cases": invalid,
    }


def run() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument(
        "--write",
        action="store_true",
        help="rewrite cases.json from the independent model",
    )
    mode.add_argument(
        "--check",
        action="store_true",
        help="check cases.json against the independent model",
    )
    args = parser.parse_args()
    expected = canonical_corpus()
    rendered = (json.dumps(expected, indent=2, ensure_ascii=True) + "\n").encode(
        "utf-8"
    )
    if args.write:
        CORPUS.write_bytes(rendered)
        print(f"wrote {CORPUS.name}: sha256={hashlib.sha256(rendered).hexdigest()}")
        return 0

    try:
        raw = CORPUS.read_bytes()
        # Parse as UTF-8 JSON as well as comparing bytes. The canonical byte
        # comparison rejects duplicate keys, key/order/whitespace drift, and
        # any value that differs from the independently derived source model.
        json.loads(raw.decode("utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
        print(f"corpus-invalid: {error}", file=sys.stderr)
        return 1
    if raw != rendered:
        first = next(
            (
                index
                for index, pair in enumerate(zip(raw, rendered))
                if pair[0] != pair[1]
            ),
            min(len(raw), len(rendered)),
        )
        print(
            f"corpus-oracle-mismatch: canonical bytes differ at offset {first} "
            f"(actual length {len(raw)}, expected length {len(rendered)})",
            file=sys.stderr,
        )
        return 1
    valid_count = len(expected["valid_cases"])
    invalid_count = len(expected["invalid_cases"])
    print(
        f"RFC 9846 §7.1 oracle: {valid_count} valid + {invalid_count} invalid cases; "
        f"sha256={hashlib.sha256(raw).hexdigest()}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(run())
