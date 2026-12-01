"""Bounded SAT models and exact-source octet replay for HWEB29.

This checks the single-field-line teaching profile, not HTTP message framing,
folded-header processing, or arbitrary-length parser equivalence.
"""

from __future__ import annotations

import hashlib
import importlib
import os
import subprocess
import sys
from pathlib import Path

CODE = Path(__file__).resolve().parents[4]
REPO = CODE.parent
PACKAGE_SOURCE = CODE / "packages/python/historical-web/src"
sys.path.insert(0, str(PACKAGE_SOURCE))

TSPECIALS = frozenset(b'()<>@,;:\\"/[]?={} \t')
RFC_TOKEN = frozenset(
    value for value in range(256) if 0x21 <= value <= 0x7E and value not in TSPECIALS
)
RFC_FIELD_VALUE = frozenset({0x09, *range(0x20, 0x7F), *range(0x80, 0x100)})
EXPECTED_SOURCE_SHA256 = {
    "http10_header_field_line.py": (
        "248db03e16e5e7f8706041b8fb53c222bfc81882318b1bf698446f3210aa3909"
    ),
    "http10_status_line.py": (
        "d9a408ccee318cae9d12b7dfbc1f3962cfc3f727ce3db18d3d772fa1875d094a"
    ),
}


class _BytesSubclass(bytes):
    pass


class CNF:
    """Small fixed-byte DIMACS encoder for octet predicates and line frames."""

    def __init__(self) -> None:
        self.variable_count = 0
        self.clauses: list[tuple[int, ...]] = []

    def variable(self) -> int:
        self.variable_count += 1
        return self.variable_count

    def clause(self, *literals: int) -> None:
        self.clauses.append(tuple(literals))

    def dimacs(self) -> str:
        lines = [f"p cnf {self.variable_count} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def _byte_variables(formula: CNF) -> tuple[int, ...]:
    return tuple(formula.variable() for _ in range(8))


def _fixed_byte(formula: CNF, bits: tuple[int, ...], value: int) -> None:
    for bit, variable in enumerate(bits):
        formula.clause(variable if value & (1 << bit) else -variable)


def _not_byte(bits: tuple[int, ...], value: int) -> tuple[int, ...]:
    return tuple(
        -variable if value & (1 << bit) else variable
        for bit, variable in enumerate(bits)
    )


def _constrain_byte_set(
    formula: CNF, bits: tuple[int, ...], allowed: frozenset[int]
) -> None:
    for value in range(256):
        if value not in allowed:
            formula.clause(*_not_byte(bits, value))


def _class_miter_model(
    observed: frozenset[int], spec: frozenset[int], direction: str
) -> str:
    formula = CNF()
    bits = _byte_variables(formula)
    if direction == "source-accepts-spec-rejects":
        _constrain_byte_set(formula, bits, observed)
        _constrain_byte_set(formula, bits, frozenset(range(256)) - spec)
    elif direction == "spec-accepts-source-rejects":
        _constrain_byte_set(formula, bits, spec)
        _constrain_byte_set(formula, bits, frozenset(range(256)) - observed)
    elif direction == "legal-witness":
        common = observed & spec
        if not common:
            raise RuntimeError("observed and RFC byte classes have no legal byte")
        _fixed_byte(formula, bits, min(common))
        _constrain_byte_set(formula, bits, observed)
        _constrain_byte_set(formula, bits, spec)
    elif direction == "name-colon-forbidden":
        _fixed_byte(formula, bits, ord(":"))
        _constrain_byte_set(formula, bits, observed)
        _constrain_byte_set(formula, bits, spec)
    elif direction == "value-cr-forbidden":
        _fixed_byte(formula, bits, 0x0D)
        _constrain_byte_set(formula, bits, observed)
        _constrain_byte_set(formula, bits, spec)
    elif direction == "weak-name-mutant":
        weakened = frozenset(value for value in range(0x21, 0x7F))
        _fixed_byte(formula, bits, ord("("))
        _constrain_byte_set(formula, bits, weakened)
    elif direction == "weak-value-del-mutant":
        weakened = frozenset({0x09, *range(0x20, 0x80), *range(0x80, 0x100)})
        _fixed_byte(formula, bits, 0x7F)
        _constrain_byte_set(formula, bits, weakened)
    else:
        raise ValueError(f"unknown byte-class query: {direction}")
    return formula.dimacs()


def _framed_line_model(
    wire: bytes,
    *,
    allow_fold: bool = False,
    ignore_after_first_line: bool = False,
    allow_missing_colon: bool = False,
    allow_missing_terminator: bool = False,
    allow_lf_terminator: bool = False,
) -> str:
    formula = CNF()
    wire_bits = tuple(_byte_variables(formula) for _ in wire)
    for bits, value in zip(wire_bits, wire, strict=True):
        _fixed_byte(formula, bits, value)

    effective = wire
    if ignore_after_first_line:
        first_end = wire.find(b"\r\n")
        if first_end >= 0:
            effective = wire[: first_end + 2]

    terminator = b"\r\n"
    if not effective.endswith(terminator):
        if allow_lf_terminator and effective.endswith(b"\n"):
            terminator = b"\n"
        elif allow_missing_terminator:
            terminator = b""
        else:
            formula.clause()
            return formula.dimacs()

    content = effective[: -len(terminator)] if terminator else effective
    colon = content.find(b":")
    if colon < 0:
        if not allow_missing_colon:
            formula.clause()
            return formula.dimacs()
        name_bytes, value_bytes = content, b""
        name_start, value_start = 0, len(content)
    else:
        name_bytes, value_bytes = content[:colon], content[colon + 1 :]
        name_start, value_start = 0, colon + 1

    if not name_bytes:
        formula.clause()
        return formula.dimacs()
    for bits in wire_bits[name_start : name_start + len(name_bytes)]:
        _constrain_byte_set(formula, bits, RFC_TOKEN)

    position = 0
    while position < len(value_bytes):
        value = value_bytes[position]
        if value in (0x0D, 0x0A) and allow_fold:
            remaining = value_bytes[position:]
            if (
                remaining.startswith(b"\r\n")
                and len(remaining) > 2
                and remaining[2] in (0x20, 0x09)
            ):
                position += 2
                continue
        _constrain_byte_set(formula, wire_bits[value_start + position], RFC_FIELD_VALUE)
        position += 1
    return formula.dimacs()


def _guarded_byte_set(
    formula: CNF, active: int, bits: tuple[int, ...], allowed: frozenset[int]
) -> None:
    forbidden = frozenset(set(range(256)) - allowed)

    def forbid_prefix(prefix: int, width: int) -> None:
        low_mask = (1 << (8 - width)) - 1
        base = prefix << (8 - width)
        cube = frozenset(range(base, base + low_mask + 1))
        if not cube & forbidden:
            return
        if cube <= forbidden:
            literals = [-active]
            for index in range(width):
                bit_value = (prefix >> (width - index - 1)) & 1
                literals.append(-bits[7 - index] if bit_value else bits[7 - index])
            formula.clause(*literals)
            return
        forbid_prefix(prefix << 1, width + 1)
        forbid_prefix((prefix << 1) | 1, width + 1)

    forbid_prefix(0, 0)


def _symbolic_line_model(
    query: str,
    *,
    weaken_fold: bool = False,
    omit_colon_guard: bool = False,
    omit_terminal_guard: bool = False,
) -> str:
    """Model a bounded line layout with symbolic byte classes and widths.

    The line is laid out as name[1..4], colon, value[0..4], CRLF. Length
    selectors choose the delimiter position and exact terminal boundary. This
    models bounded field layouts, not arbitrary raw scanner execution.
    """
    formula = CNF()
    name = tuple(_byte_variables(formula) for _ in range(4))
    value = tuple(_byte_variables(formula) for _ in range(4))
    delimiter = _byte_variables(formula)
    terminal_cr = _byte_variables(formula)
    terminal_lf = _byte_variables(formula)

    name_lengths = {length: formula.variable() for length in range(1, 5)}
    value_lengths = {length: formula.variable() for length in range(5)}
    for selectors in (tuple(name_lengths.values()), tuple(value_lengths.values())):
        formula.clause(*selectors)
        for left in range(len(selectors)):
            for right in range(left + 1, len(selectors)):
                formula.clause(-selectors[left], -selectors[right])

    for length, selector in name_lengths.items():
        for bits in name[:length]:
            _guarded_byte_set(formula, selector, bits, RFC_TOKEN)
    field_values = RFC_FIELD_VALUE
    if weaken_fold:
        field_values = frozenset({*RFC_FIELD_VALUE, 0x0D, 0x0A})
    for length, selector in value_lengths.items():
        for bits in value[:length]:
            _guarded_byte_set(formula, selector, bits, field_values)

    if query == "legal-layout":
        _fixed_byte(formula, delimiter, ord(":"))
        _fixed_byte(formula, terminal_cr, 0x0D)
        _fixed_byte(formula, terminal_lf, 0x0A)
    elif query == "non-colon-delimiter":
        _fixed_byte(formula, terminal_cr, 0x0D)
        _fixed_byte(formula, terminal_lf, 0x0A)
        if not omit_colon_guard:
            _fixed_byte(formula, delimiter, ord(":"))
        formula.clause(*_not_byte(delimiter, ord(":")))
    elif query == "wrong-terminal":
        _fixed_byte(formula, delimiter, ord(":"))
        if not omit_terminal_guard:
            _fixed_byte(formula, terminal_cr, 0x0D)
            _fixed_byte(formula, terminal_lf, 0x0A)
        formula.clause(*_not_byte(terminal_cr, 0x0D), *_not_byte(terminal_lf, 0x0A))
    elif query == "interior-fold":
        _fixed_byte(formula, delimiter, ord(":"))
        _fixed_byte(formula, terminal_cr, 0x0D)
        _fixed_byte(formula, terminal_lf, 0x0A)
        formula.clause(value_lengths[3], value_lengths[4])
        _fixed_byte(formula, value[0], 0x0D)
        _fixed_byte(formula, value[1], 0x0A)
        _fixed_byte(formula, value[2], 0x20)
    else:
        raise ValueError(f"unknown symbolic line query: {query}")
    return formula.dimacs()


def _solve(dimacs: str) -> str:
    bridge = Path(__file__).with_name("go_sat")
    result = subprocess.run(
        [os.environ.get("HWEB_GO", "go"), "run", "."],
        cwd=bridge,
        input=dimacs,
        text=True,
        capture_output=True,
        check=True,
        timeout=60,
        env={**os.environ, "GOTOOLCHAIN": "local"},
    )
    return result.stdout.strip().upper()


def _check(label: str, actual: str, expected: str) -> None:
    if actual != expected:
        raise RuntimeError(f"{label}: solver returned {actual}, expected {expected}")


def _hash_sources() -> None:
    source_dir = PACKAGE_SOURCE / "historical_web"
    for filename, expected in EXPECTED_SOURCE_SHA256.items():
        actual = hashlib.sha256((source_dir / filename).read_bytes()).hexdigest()
        if expected == "SOURCE_SHA256_PENDING" or actual != expected:
            raise RuntimeError(
                f"source SHA mismatch for {filename}: expected {expected}, got {actual}"
            )


def _public_octet_replay() -> tuple[frozenset[int], frozenset[int], int]:
    _hash_sources()
    historical_web = importlib.import_module("historical_web")
    parser_module = importlib.import_module("historical_web.http10_header_field_line")
    parse = historical_web.parse_http10_header_field_line
    value_type = historical_web.Http10HeaderFieldLine
    if parse is not parser_module.parse_http10_header_field_line:
        raise RuntimeError(
            "public parser alias does not refer to the pinned module API"
        )
    if value_type is not parser_module.Http10HeaderFieldLine:
        raise RuntimeError("public value alias does not refer to the pinned module API")

    observed_names: set[int] = set()
    observed_values: set[int] = set()
    for octet in range(256):
        name = bytes((octet,))
        try:
            parsed = parse(name + b":\r\n")
        except ValueError:
            continue
        if parsed.name != name or parsed.value != b"":
            raise RuntimeError(f"name byte 0x{octet:02x} returned wrong fields")
        observed_names.add(octet)

    for octet in range(256):
        value = bytes((octet,))
        try:
            parsed = parse(b"X:" + value + b"\r\n")
        except ValueError:
            continue
        if parsed.name != b"X" or parsed.value != value:
            raise RuntimeError(f"value byte 0x{octet:02x} returned wrong fields")
        observed_values.add(octet)

    for octet in range(256):
        name = bytes((octet,))
        try:
            value_type(name, b"")
        except ValueError:
            if octet in RFC_TOKEN:
                raise RuntimeError(
                    f"direct object rejected RFC token name byte 0x{octet:02x}"
                ) from None
        else:
            if octet not in RFC_TOKEN:
                raise RuntimeError(
                    f"direct object accepted invalid name byte 0x{octet:02x}"
                )

    for octet in range(256):
        value = bytes((octet,))
        try:
            value_type(b"X", value)
        except ValueError:
            if octet in RFC_FIELD_VALUE:
                raise RuntimeError(
                    f"direct object rejected RFC value byte 0x{octet:02x}"
                ) from None
        else:
            if octet not in RFC_FIELD_VALUE:
                raise RuntimeError(
                    f"direct object accepted invalid value byte 0x{octet:02x}"
                )

    expected_names = RFC_TOKEN
    expected_values = RFC_FIELD_VALUE
    if frozenset(observed_names) != expected_names:
        raise RuntimeError(
            "public one-octet name acceptance differs from RFC token set: "
            f"observed {len(observed_names)}, expected {len(expected_names)}"
        )
    if frozenset(observed_values) != expected_values:
        raise RuntimeError(
            "public one-octet value acceptance differs from RFC TEXT set: "
            f"observed {len(observed_values)}, expected {len(expected_values)}"
        )

    # The status-line reason predicate is the existing HWEB23 reference for
    # RFC TEXT. Pin it and compare all 256 octets with HWEB29's observations.
    status = importlib.import_module("historical_web.http10_status_line")
    reason_values = frozenset(
        octet for octet in range(256) if status._valid_reason_octet(octet)
    )
    if frozenset(observed_values) != reason_values:
        raise RuntimeError("HWEB29 field value octets differ from HWEB23 RFC TEXT")

    direct = value_type(b"X", b"a:b \t")
    if direct.name != b"X" or direct.value != b"a:b \t":
        raise RuntimeError("direct value object did not preserve exact bytes")
    if parse(b"X:a:b \t\r\n").value != b"a:b \t":
        raise RuntimeError("first-colon split did not preserve later value colons")
    if parse(b"X: word\r\n").value != b" word":
        raise RuntimeError("optional leading SP was not preserved as value data")
    if parse(b"x:Value\r\n").name != b"x":
        raise RuntimeError("field-name spelling was normalized")
    if parse(b"X:\r\n").value != b"":
        raise RuntimeError("empty header field value was rejected")
    invalid_lines = (
        b"X\r\n",
        b":\r\n",
        b"X:a",
        b"X:a\n",
        b"X:a\r\n b\r\n",
        b"X:a\r\nY:b\r\n",
        b"X:a\r\ntrailing",
        b"X:a\r\n\r\n",
    )
    for wire in invalid_lines:
        try:
            parse(wire)
        except ValueError:
            continue
        raise RuntimeError(f"invalid field line was accepted: {wire!r}")
    type_errors = (
        lambda: parse("X:a\r\n"),
        lambda: parse(bytearray(b"X:a\r\n")),
        lambda: parse(_BytesSubclass(b"X:a\r\n")),
        lambda: value_type("X", b""),
        lambda: value_type(b"X", ""),
        lambda: value_type(_BytesSubclass(b"X"), b""),
        lambda: value_type(b"X", _BytesSubclass(b"")),
        lambda: value_type(b"\x00", "bad"),
        lambda: value_type("bad", b"\x00"),
    )
    for operation in type_errors:
        try:
            operation()
        except TypeError:
            continue
        raise RuntimeError("exact bytes type check did not raise TypeError")
    return (
        frozenset(observed_names),
        frozenset(observed_values),
        1024 + 4 + len(invalid_lines) + len(type_errors),
    )


def run() -> None:
    names, values, replay_count = _public_octet_replay()
    for field_name, observed, spec in (
        ("field-name token", names, RFC_TOKEN),
        ("field-value TEXT", values, RFC_FIELD_VALUE),
    ):
        _check(
            f"{field_name} source accepts RFC rejects",
            _solve(_class_miter_model(observed, spec, "source-accepts-spec-rejects")),
            "UNSAT",
        )
        _check(
            f"{field_name} RFC accepts source rejects",
            _solve(_class_miter_model(observed, spec, "spec-accepts-source-rejects")),
            "UNSAT",
        )
        _check(
            f"{field_name} legal byte witness",
            _solve(_class_miter_model(observed, spec, "legal-witness")),
            "SAT",
        )
        if field_name == "field-name token":
            _check(
                "colon forbidden in field-name class",
                _solve(_class_miter_model(observed, spec, "name-colon-forbidden")),
                "UNSAT",
            )
            _check(
                "tspecial omission mutant witness",
                _solve(_class_miter_model(observed, spec, "weak-name-mutant")),
                "SAT",
            )
        else:
            _check(
                "CR forbidden in one-line field-value class",
                _solve(_class_miter_model(observed, spec, "value-cr-forbidden")),
                "UNSAT",
            )
            _check(
                "DEL omission mutant witness",
                _solve(_class_miter_model(observed, spec, "weak-value-del-mutant")),
                "SAT",
            )

    framing = (
        ("legal empty value", b"X:\r\n", None, "SAT"),
        ("legal later colons in value", b"A:x:y\r\n", None, "SAT"),
        ("required colon", b"X\r\n", None, "UNSAT"),
        ("missing-colon mutant witness", b"X\r\n", "allow_missing_colon", "SAT"),
        ("empty name rejected", b":\r\n", None, "UNSAT"),
        ("missing CRLF rejected", b"X:a", None, "UNSAT"),
        (
            "missing terminator mutant witness",
            b"X:a",
            "allow_missing_terminator",
            "SAT",
        ),
        ("LF-only terminator rejected", b"X:a\n", None, "UNSAT"),
        ("LF-only terminator mutant witness", b"X:a\n", "allow_lf_terminator", "SAT"),
        ("folded value rejected", b"X:a\r\n b\r\n", None, "UNSAT"),
        ("folding mutant witness", b"X:a\r\n b\r\n", "allow_fold", "SAT"),
        ("second line rejected", b"X:a\r\nY:b\r\n", None, "UNSAT"),
        (
            "ignore-extra-line mutant witness",
            b"X:a\r\nY:b\r\n",
            "ignore_after_first_line",
            "SAT",
        ),
        ("trailing bytes rejected", b"X:a\r\ntrailing", None, "UNSAT"),
        (
            "ignore-trailing-bytes mutant witness",
            b"X:a\r\ntrailing",
            "ignore_after_first_line",
            "SAT",
        ),
    )
    for label, wire, mutant, expected in framing:
        kwargs = {mutant: True} if mutant else {}
        formula = _framed_line_model(wire, **kwargs)
        _check(label, _solve(formula), expected)

    symbolic = (
        ("bounded symbolic legal layout", "legal-layout", {}, "SAT"),
        ("bounded symbolic colon guard", "non-colon-delimiter", {}, "UNSAT"),
        (
            "bounded symbolic missing-colon mutant",
            "non-colon-delimiter",
            {"omit_colon_guard": True},
            "SAT",
        ),
        ("bounded symbolic terminal guard", "wrong-terminal", {}, "UNSAT"),
        (
            "bounded symbolic missing-terminal mutant",
            "wrong-terminal",
            {"omit_terminal_guard": True},
            "SAT",
        ),
        ("bounded symbolic interior fold guard", "interior-fold", {}, "UNSAT"),
        (
            "bounded symbolic fold mutant",
            "interior-fold",
            {"weaken_fold": True},
            "SAT",
        ),
    )
    for label, query, kwargs, expected in symbolic:
        _check(label, _solve(_symbolic_line_model(query, **kwargs)), expected)

    print(
        "Go CDCL HWEB29 byte-class miters passed over all 256 values for "
        "field names and field values; mismatch queries UNSAT, legal witnesses "
        "SAT, weakened controls SAT."
    )
    print(
        "Bounded framing passed 15 fixed candidate-wire controls and 7 symbolic "
        "layout queries (name width 1..4, value width 0..4); symbolic guards "
        "cover colon, terminal CRLF, and interior folded CRLF with weakened controls."
    )
    print(
        f"Pinned public source replay passed {replay_count} checks, including "
        "full 256-byte parser and value-object name/value domains, HWEB23 TEXT "
        "parity, exact field results, and type precedence. This evidence is "
        "finite and line-scoped."
    )


if __name__ == "__main__":
    run()
