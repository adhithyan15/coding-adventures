"""SAT miters for the complete-sequence branches of Lua HWEB15 UTF-8 checks.

The source validator's lead-byte and continuation-byte predicates are compared
with prefix masks and a separately reassembled Unicode scalar value.  Each
query describes exactly one complete sequence of one width, not a byte stream.
"""

from __future__ import annotations

import os
import subprocess
from pathlib import Path

from sat_printable_ascii import CNF


def _eq(model: CNF, bits: list[int], value: int) -> int:
    return model.and_many(
        [bit if (value >> index) & 1 else -bit for index, bit in enumerate(bits)]
    )


def _ge(model: CNF, bits: list[int], value: int) -> int:
    result = model.var()
    model.clause(result)
    for index, bit in enumerate(bits):
        if (value >> index) & 1:
            result = model.and_gate(bit, result)
        else:
            result = model.or_gate(bit, result)
    return result


def _le(model: CNF, bits: list[int], value: int) -> int:
    result = model.var()
    model.clause(result)
    for index, bit in enumerate(bits):
        if (value >> index) & 1:
            result = model.or_gate(-bit, result)
        else:
            result = model.and_gate(-bit, result)
    return result


def _between(model: CNF, bits: list[int], low: int, high: int) -> int:
    return model.and_gate(_ge(model, bits, low), _le(model, bits, high))


def _source_accept(
    model: CNF,
    octets: list[list[int]],
    width: int,
    weakened: str | None = None,
) -> int:
    first = octets[0]
    if width == 1:
        return _le(model, first, 0x7F)

    if width == 2:
        lead = _between(model, first, 0xC2, 0xDF)
        continuation = _between(model, octets[1], 0x80, 0xBF)
        return model.and_gate(lead, continuation)

    if width == 3:
        lead = _between(model, first, 0xE0, 0xEF)
        second = octets[1]
        third_ok = _between(model, octets[2], 0x80, 0xBF)
        second_ok = _between(model, second, 0x80, 0xBF)
        if weakened != "e0_lower":
            e0_guard = model.or_gate(-_eq(model, first, 0xE0), _ge(model, second, 0xA0))
            second_ok = model.and_gate(second_ok, e0_guard)
        if weakened != "ed_upper":
            ed_guard = model.or_gate(-_eq(model, first, 0xED), _le(model, second, 0x9F))
            second_ok = model.and_gate(second_ok, ed_guard)
        return model.and_many([lead, second_ok, third_ok])

    if width == 4:
        lead = _between(model, first, 0xF0, 0xF4)
        second = octets[1]
        third_ok = _between(model, octets[2], 0x80, 0xBF)
        fourth_ok = _between(model, octets[3], 0x80, 0xBF)
        second_ok = _between(model, second, 0x80, 0xBF)
        if weakened != "f0_lower":
            f0_guard = model.or_gate(-_eq(model, first, 0xF0), _ge(model, second, 0x90))
            second_ok = model.and_gate(second_ok, f0_guard)
        if weakened != "f4_upper":
            f4_guard = model.or_gate(-_eq(model, first, 0xF4), _le(model, second, 0x8F))
            second_ok = model.and_gate(second_ok, f4_guard)
        return model.and_many([lead, second_ok, third_ok, fourth_ok])

    raise ValueError(f"unsupported UTF-8 width: {width}")


def _scalar_bits(octets: list[list[int]], width: int) -> list[int]:
    """Map UTF-8 payload bits, least-significant first, into scalar bits."""
    if width == 1:
        return octets[0][:7]
    payload_widths = {2: (5, 6), 3: (4, 6, 6), 4: (3, 6, 6, 6)}[width]
    return [
        bit
        for octet, payload_width in reversed(list(zip(octets, payload_widths)))
        for bit in octet[:payload_width]
    ]


def _canonical_accept(model: CNF, octets: list[list[int]], width: int) -> int:
    """Use independent prefix masks and Unicode scalar range constraints."""
    first = octets[0]
    if width == 1:
        prefix = -first[7]
        minimum, maximum = 0x00, 0x7F
    else:
        prefix_shapes = {
            2: (0xC0, 0xE0),
            3: (0xE0, 0xF0),
            4: (0xF0, 0xF8),
        }
        prefix_value, prefix_mask = prefix_shapes[width]
        prefix_literals = [
            first[index] if (prefix_value >> index) & 1 else -first[index]
            for index in range(8)
            if (prefix_mask >> index) & 1
        ]
        prefix_parts = [model.and_many(prefix_literals)]
        for octet in octets[1:]:
            prefix_parts.append(model.and_gate(octet[7], -octet[6]))
        prefix = model.and_many(prefix_parts)
        minimum, maximum = {
            2: (0x80, 0x7FF),
            3: (0x800, 0xFFFF),
            4: (0x10000, 0x10FFFF),
        }[width]

    scalar = _scalar_bits(octets, width)
    zero = model.var()
    model.clause(-zero)
    scalar.extend([zero] * (21 - len(scalar)))
    lower = _ge(model, scalar, minimum)
    upper = _le(model, scalar, maximum)
    below_surrogates = -_ge(model, scalar, 0xD800)
    above_surrogates = _ge(model, scalar, 0xE000)
    scalar_not_surrogate = model.or_gate(below_surrogates, above_surrogates)
    return model.and_many([prefix, lower, upper, scalar_not_surrogate])


def _pin_octets(model: CNF, octets: list[list[int]], values: tuple[int, ...]) -> None:
    for octet, value in zip(octets, values):
        model.clause(
            *(bit if (value >> index) & 1 else -bit for index, bit in enumerate(octet))
        )


def _miter(width: int, query: str) -> str:
    model = CNF()
    octets = [[model.var() for _ in range(8)] for _ in range(width)]
    weakenings = {
        "e0_overlong": ("e0_lower", (0xE0, 0x80, 0x80)),
        "ed_surrogate": ("ed_upper", (0xED, 0xA0, 0x80)),
        "f0_overlong": ("f0_lower", (0xF0, 0x80, 0x80, 0x80)),
        "f4_above_max": ("f4_upper", (0xF4, 0x90, 0x80, 0x80)),
    }
    if query == "legal":
        model.clause(_source_accept(model, octets, width))
    elif query == "mismatch":
        source = _source_accept(model, octets, width)
        canonical = _canonical_accept(model, octets, width)
        model.clause(-source, -canonical)
        model.clause(source, canonical)
    elif query in weakenings:
        weakened, witness = weakenings[query]
        if len(witness) != width:
            raise ValueError(f"query {query} is not a width-{width} witness")
        _pin_octets(model, octets, witness)
        model.clause(_source_accept(model, octets, width, weakened))
    else:
        raise ValueError(f"unknown query: {query}")
    return model.dimacs()


def _solve(cnf: str) -> str:
    root = Path(__file__).resolve().parents[5]
    bridge = root / "code/packages/python/historical-web/verification/go_sat"
    go = os.environ.get("HWEB_GO", "go")
    result = subprocess.run(
        [go, "run", "."],
        cwd=bridge,
        input=cnf,
        text=True,
        capture_output=True,
        check=True,
        timeout=60,
    )
    return result.stdout.strip().upper()


def main() -> None:
    results: dict[str, str] = {}
    for width in range(1, 5):
        results[f"legal_{width}"] = _solve(_miter(width, "legal"))
        results[f"mismatch_{width}"] = _solve(_miter(width, "mismatch"))
    for query in ("e0_overlong", "ed_surrogate", "f0_overlong", "f4_above_max"):
        width = 3 if query.startswith(("e0", "ed")) else 4
        results[query] = _solve(_miter(width, query))

    expected = {
        **{f"legal_{width}": "SAT" for width in range(1, 5)},
        **{f"mismatch_{width}": "UNSAT" for width in range(1, 5)},
        "e0_overlong": "SAT",
        "ed_surrogate": "SAT",
        "f0_overlong": "SAT",
        "f4_above_max": "SAT",
    }
    if results != expected:
        raise SystemExit(f"expected {expected}, got {results}")
    for width in range(1, 5):
        print(f"complete width-{width} source sequence has a legal value: SAT")
        print(f"width-{width} source/canonical acceptance mismatch: UNSAT")
    print("weak E0 lower guard admits overlong E0 80 80: SAT")
    print("weak ED upper guard admits surrogate ED A0 80: SAT")
    print("weak F0 lower guard admits overlong F0 80 80 80: SAT")
    print("weak F4 upper guard admits U+110000: SAT")


if __name__ == "__main__":
    main()
