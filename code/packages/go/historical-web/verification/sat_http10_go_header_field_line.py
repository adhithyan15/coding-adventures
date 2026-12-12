"""Source-coupled finite probes and bounded SAT for Go HWEB35.

The solver covers bounded field-line layout and octet guard controls. Actual
classifiers and public parsing are exercised against exact committed Go files
in an isolated same-package test.
"""

from __future__ import annotations

import hashlib
import os
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
CODE = REPO / "code"
BRIDGE = CODE / "packages/python/historical-web/verification/go_sat"
SOURCE_SHA256 = {
    "http10_header_field_line.go": (
        "eb433e855a563c66998680ae8d707f4b928b7b2aaa670b0cf951dcb83461f85e"
    ),
    "http10_status_line.go": (
        "8f45680bafd78aa51568dd6045e3e18ebca7fcf26453308cd3b2e2aa2e480e35"
    ),
}
TSPECIALS = frozenset(b'()<>@,;:\\"/[]?={}')
NAME_OCTETS = frozenset(
    octet for octet in range(256) if 0x21 <= octet <= 0x7E and octet not in TSPECIALS
)
VALUE_OCTETS = frozenset({0x09, *range(0x20, 0x7F), *range(0x80, 0x100)})
CRLF = b"\r\n"


class CNF:
    """Small DIMACS builder for line-layout and byte-class queries."""

    def __init__(self) -> None:
        self.count = 0
        self.clauses: list[tuple[int, ...]] = []

    def var(self) -> int:
        self.count += 1
        return self.count

    def clause(self, *literals: int) -> None:
        self.clauses.append(tuple(literals))

    def dimacs(self) -> str:
        lines = [f"p cnf {self.count} {len(self.clauses)}"]
        lines.extend(" ".join(map(str, clause)) + " 0" for clause in self.clauses)
        return "\n".join(lines) + "\n"


def _byte_bits(formula: CNF) -> tuple[int, ...]:
    return tuple(formula.var() for _ in range(8))


def _fixed_byte(formula: CNF, bits: tuple[int, ...], value: int) -> None:
    for bit, variable in enumerate(bits):
        formula.clause(variable if value & (1 << bit) else -variable)


def _not_value(bits: tuple[int, ...], value: int) -> tuple[int, ...]:
    return tuple(
        -variable if value & (1 << bit) else variable
        for bit, variable in enumerate(bits)
    )


def _byte_domain(formula: CNF, bits: tuple[int, ...], allowed: frozenset[int]) -> None:
    for value in range(256):
        if value not in allowed:
            formula.clause(*_not_value(bits, value))


def _octet_model(
    allowed: frozenset[int], value: int, *, weakened: frozenset[int] | None = None
) -> CNF:
    formula = CNF()
    bits = _byte_bits(formula)
    _fixed_byte(formula, bits, value)
    _byte_domain(formula, bits, weakened if weakened is not None else allowed)
    return formula


def _field_line_model(
    name_length: int,
    value_length: int,
    *,
    name_override: tuple[int, int] | None = None,
    value_override: tuple[int, int] | None = None,
    ending_override: tuple[int, int] | None = None,
    extra: int | None = None,
    omit_ending: bool = False,
    mutant: str | None = None,
) -> CNF:
    if not 1 <= name_length <= 3 or not 0 <= value_length <= 2:
        raise ValueError("bounded field dimensions must be name 1..3/value 0..2")
    formula = CNF()
    name_bits = tuple(_byte_bits(formula) for _ in range(name_length))
    colon_bits = _byte_bits(formula)
    value_bits = tuple(_byte_bits(formula) for _ in range(value_length))
    ending = b"" if omit_ending else CRLF
    ending_bits = tuple(_byte_bits(formula) for _ in ending)
    extra_bits = _byte_bits(formula) if extra is not None else None

    allowed_name = (
        frozenset({*NAME_OCTETS, ord(":"), ord("(")})
        if mutant == "allow_name_tspecials"
        else NAME_OCTETS
    )
    for index, bits in enumerate(name_bits):
        if name_override is not None and name_override[0] == index:
            _fixed_byte(formula, bits, name_override[1])
        _byte_domain(formula, bits, allowed_name)
    _fixed_byte(formula, colon_bits, ord(":"))

    allowed_value = (
        frozenset({*VALUE_OCTETS, 0x0A, 0x0D})
        if mutant == "allow_value_crlf"
        else VALUE_OCTETS
    )
    for index, bits in enumerate(value_bits):
        if value_override is not None and value_override[0] == index:
            _fixed_byte(formula, bits, value_override[1])
        _byte_domain(formula, bits, allowed_value)

    for index, bits in enumerate(ending_bits):
        candidate = (
            ending_override[1]
            if ending_override is not None and ending_override[0] == index
            else ending[index]
        )
        _fixed_byte(formula, bits, candidate)
    if extra_bits is not None:
        _fixed_byte(formula, extra_bits, extra)

    wire = (*name_bits, colon_bits, *value_bits, *ending_bits)
    if extra_bits is not None:
        wire = (*wire, extra_bits)
    if mutant == "ignore_extra" and extra_bits is not None:
        ending_view = wire[-3:-1]
    else:
        ending_view = wire[-2:]
    if mutant != "ignore_ending":
        if len(ending_view) != 2:
            formula.clause()
        else:
            for bits, expected in zip(ending_view, CRLF, strict=True):
                _fixed_byte(formula, bits, expected)

    wire_length = (
        name_length + 1 + value_length + len(ending) + (extra_bits is not None)
    )
    if wire_length < 4 and mutant != "ignore_minimum_width":
        formula.clause()
    return formula


def _minimum_width_model(width: int, *, weakened: bool) -> CNF:
    formula = CNF()
    widths = {candidate: formula.var() for candidate in (3, 4, 5)}
    formula.clause(*widths.values())
    values = tuple(widths.values())
    for index, left in enumerate(values):
        for right in values[index + 1 :]:
            formula.clause(-left, -right)
    formula.clause(widths[width])
    if not weakened:
        formula.clause(widths[4], widths[5])
    return formula


def _source_probe() -> int:
    copied: dict[str, bytes] = {}
    for filename, expected_hash in SOURCE_SHA256.items():
        relative = f"code/packages/go/historical-web/{filename}"
        committed = subprocess.run(
            ["git", "show", f"HEAD:{relative}"],
            cwd=REPO,
            capture_output=True,
            check=True,
        ).stdout
        source = (PACKAGE / filename).read_bytes()
        if source != committed:
            raise RuntimeError(f"{relative} differs from committed HEAD")
        actual_hash = hashlib.sha256(source).hexdigest()
        if actual_hash != expected_hash:
            raise RuntimeError(
                f"{filename} SHA mismatch: expected {expected_hash}, got {actual_hash}"
            )
        copied[filename] = committed

    test_source = r"""package historicalweb

import (
    "bytes"
    "errors"
    "fmt"
    "testing"
)

func TestHWEB35SourceProbe(t *testing.T) {
    checked := 0
    specials := []byte{'(', ')', '<', '>', '@', ',', ';', ':', '\\', '"', '/', '[', ']', '?', '=', '{', '}'}
    isName := func(b byte) bool {
        if b < 0x21 || b > 0x7e { return false }
        for _, special := range specials { if b == special { return false } }
        return true
    }
    isValue := func(b byte) bool { return b == 0x09 || b >= 0x20 && b != 0x7f }
    for octet := 0; octet < 256; octet++ {
        name := []byte{byte(octet)}
        expectedName := isName(byte(octet))
        if validHTTP10HeaderName(name) != expectedName { t.Fatalf("name class mismatch 0x%02x", octet) }
        wire := append(append(append([]byte(nil), name...), ':'), '\r', '\n')
        parsed, err := ParseHTTP10HeaderFieldLine(wire)
        if expectedName {
            if err != nil || parsed.Name != string(name) || parsed.Value != "" { t.Fatalf("name API mismatch 0x%02x: %#v %v", octet, parsed, err) }
        } else if !errors.Is(err, ErrInvalidHTTP10HeaderFieldLine) || parsed != (HTTP10HeaderFieldLine{}) {
            t.Fatalf("invalid name 0x%02x did not return zero/sentinel", octet)
        }
        checked += 2
    }

    for octet := 0; octet < 256; octet++ {
        value := []byte{byte(octet)}
        text := string(value)
        expected := isValue(byte(octet))
        if validHTTP10Reason(value) != expected || validHTTP10Reason(text) != expected {
            t.Fatalf("shared HWEB34 value predicate mismatch 0x%02x", octet)
        }
        wire := append([]byte("X:"), value...)
        wire = append(wire, '\r', '\n')
        parsed, err := ParseHTTP10HeaderFieldLine(wire)
        if expected {
            if err != nil || parsed.Name != "X" || parsed.Value != text { t.Fatalf("value API mismatch 0x%02x: %#v %v", octet, parsed, err) }
        } else if !errors.Is(err, ErrInvalidHTTP10HeaderFieldLine) || parsed != (HTTP10HeaderFieldLine{}) {
            t.Fatalf("invalid value 0x%02x did not return zero/sentinel", octet)
        }
        checked += 3
    }

    for _, special := range specials {
        candidate := []byte{'A', special}
        if validHTTP10HeaderName(candidate) { t.Fatalf("accepted tspecial 0x%02x in name", special) }
        if special != ':' {
            wire := append(append(append([]byte(nil), candidate...), ':'), '\r', '\n')
            if _, err := ParseHTTP10HeaderFieldLine(wire); !errors.Is(err, ErrInvalidHTTP10HeaderFieldLine) {
                t.Fatalf("parser accepted tspecial 0x%02x in name", special)
            }
        }
        checked++
    }
    parsedColonValue, err := ParseHTTP10HeaderFieldLine([]byte("A::\r\n"))
    if err != nil || parsedColonValue.Name != "A" || parsedColonValue.Value != ":" { t.Fatal("first-colon split did not preserve later colon") }
    examples := []struct{ wire, name, value string }{
        {"X:\r\n", "X", ""}, {"x: word\t\r\n", "x", " word\t"},
        {"A:a:b\r\n", "A", "a:b"},
    }
    for _, example := range examples {
        parsed, err := ParseHTTP10HeaderFieldLine([]byte(example.wire))
        if err != nil || parsed.Name != example.name || parsed.Value != example.value { t.Fatalf("exact fields mismatch: %#v %v", parsed, err) }
        checked++
    }
    invalid := [][]byte{
        []byte(""), []byte("X:"), []byte("\r\n"), []byte(":\r\n"),
        []byte("X:a"), []byte("X:a\n"), []byte("X:a\r\nX"),
        []byte("X:a\r\n\r\n"), []byte("X:a\r\n b\r\n"),
        []byte("X:\x00\r\n"), []byte("X:\x7f\r\n"), []byte("\x80:\r\n"),
    }
    for _, wire := range invalid {
        parsed, err := ParseHTTP10HeaderFieldLine(wire)
        if !errors.Is(err, ErrInvalidHTTP10HeaderFieldLine) || parsed != (HTTP10HeaderFieldLine{}) {
            t.Fatalf("invalid field line did not return zero/sentinel: %q %#v %v", wire, parsed, err)
        }
        checked++
    }
    canonical := []byte("X:\r\n")
    for cut := 0; cut < len(canonical); cut++ {
        if parsed, err := ParseHTTP10HeaderFieldLine(canonical[:cut]); !errors.Is(err, ErrInvalidHTTP10HeaderFieldLine) || parsed != (HTTP10HeaderFieldLine{}) {
            t.Fatalf("accepted minimum-line prefix of length %d", cut)
        }
        checked++
    }
    for octet := 0; octet < 256; octet++ {
        candidate := append(append([]byte(nil), canonical...), byte(octet))
        if parsed, err := ParseHTTP10HeaderFieldLine(candidate); !errors.Is(err, ErrInvalidHTTP10HeaderFieldLine) || parsed != (HTTP10HeaderFieldLine{}) {
            t.Fatalf("accepted appended byte 0x%02x", octet)
        }
        checked++
    }
    original := []byte("X:\xffvalue\r\n")
    before := append([]byte(nil), original...)
    parsed, err := ParseHTTP10HeaderFieldLine(original)
    if err != nil || !bytes.Equal(original, before) { t.Fatal("parser error or input mutation") }
    for i := range original { original[i] = 'Z' }
    if parsed.Name != "X" || parsed.Value != string([]byte{0xff})+"value" { t.Fatal("field strings alias mutable input") }
    checked++
    fmt.Printf("HWEB35_CHECKS %d\n", checked)
}
"""
    with tempfile.TemporaryDirectory(prefix="hweb35-field-probe-") as directory:
        scratch = Path(directory)
        for filename, source in copied.items():
            (scratch / filename).write_bytes(source)
        (scratch / "go.mod").write_text("module hweb35-field-probe\n\ngo 1.26\n")
        (scratch / "source_probe_test.go").write_text(test_source)
        result = subprocess.run(
            [
                os.environ.get("HWEB_GO", "go"),
                "test",
                "-run",
                "^TestHWEB35SourceProbe$",
                "-v",
            ],
            cwd=scratch,
            text=True,
            capture_output=True,
            check=True,
            timeout=120,
            env={**os.environ, "GOTOOLCHAIN": "local"},
        )
    for line in result.stdout.splitlines():
        if line.startswith("HWEB35_CHECKS "):
            return int(line.removeprefix("HWEB35_CHECKS "))
    raise RuntimeError("source probe did not report its check count")


def _solve(formula: CNF) -> str:
    result = subprocess.run(
        [os.environ.get("HWEB_GO", "go"), "run", "."],
        cwd=BRIDGE,
        input=formula.dimacs(),
        text=True,
        capture_output=True,
        check=True,
        timeout=60,
        env={**os.environ, "GOTOOLCHAIN": "local"},
    )
    return result.stdout.strip().upper()


def _expect(label: str, formula: CNF, expected: str) -> None:
    actual = _solve(formula)
    if actual != expected:
        raise RuntimeError(f"{label}: solver returned {actual}, expected {expected}")


def run() -> None:
    replay_count = _source_probe()
    controls = (
        ("minimal X empty value", _field_line_model(1, 0), "SAT"),
        (
            "first-colon split with later value colon",
            _field_line_model(1, 2, value_override=(0, ord(":"))),
            "SAT",
        ),
        (
            "name colon forbidden by token class",
            _field_line_model(1, 0, name_override=(0, ord(":"))),
            "UNSAT",
        ),
        (
            "name-colon class mutant",
            _field_line_model(
                1, 0, name_override=(0, ord(":")), mutant="allow_name_tspecials"
            ),
            "SAT",
        ),
        (
            "interior CR rejected",
            _field_line_model(1, 1, value_override=(0, 0x0D)),
            "UNSAT",
        ),
        (
            "interior CR mutant",
            _field_line_model(
                1, 1, value_override=(0, 0x0D), mutant="allow_value_crlf"
            ),
            "SAT",
        ),
        (
            "terminal CRLF exact",
            _field_line_model(1, 0, ending_override=(0, 0x0A)),
            "UNSAT",
        ),
        (
            "terminal guard mutant",
            _field_line_model(1, 0, ending_override=(0, 0x0A), mutant="ignore_ending"),
            "SAT",
        ),
        ("missing CRLF rejected", _field_line_model(1, 2, omit_ending=True), "UNSAT"),
        (
            "missing-CRLF mutant",
            _field_line_model(1, 2, omit_ending=True, mutant="ignore_ending"),
            "SAT",
        ),
        ("trailing byte rejected", _field_line_model(1, 0, extra=ord("X")), "UNSAT"),
        (
            "ignore-trailing-byte mutant",
            _field_line_model(1, 0, extra=ord("X"), mutant="ignore_extra"),
            "SAT",
        ),
    )
    for label, formula, expected in controls:
        _expect(label, formula, expected)

    _expect("minimum width 4 accepted", _minimum_width_model(4, weakened=False), "SAT")
    _expect("width 3 rejected", _minimum_width_model(3, weakened=False), "UNSAT")
    _expect(
        "minimum-width mutant accepts 3", _minimum_width_model(3, weakened=True), "SAT"
    )

    _expect("valid one-byte name octet", _octet_model(NAME_OCTETS, ord("X")), "SAT")
    _expect("colon excluded from name", _octet_model(NAME_OCTETS, ord(":")), "UNSAT")
    _expect(
        "weakened name-token mutant",
        _octet_model(
            NAME_OCTETS, ord("("), weakened=frozenset({*NAME_OCTETS, ord("(")})
        ),
        "SAT",
    )
    _expect("value HT legal", _octet_model(VALUE_OCTETS, 0x09), "SAT")
    _expect("value DEL invalid", _octet_model(VALUE_OCTETS, 0x7F), "UNSAT")
    _expect(
        "weakened value DEL mutant",
        _octet_model(VALUE_OCTETS, 0x7F, weakened=frozenset({*VALUE_OCTETS, 0x7F})),
        "SAT",
    )

    print(
        f"Exact-source Go probe passed {replay_count} checks, including all "
        "256 name and value octets, HWEB34 RFC TEXT parity, tspecials, first-colon "
        "preservation, minimum/trailing boundaries, and detached strings."
    )
    print(
        "Bounded SAT passed 12 line layouts/guard controls, the min-width "
        "boundary, and independent token/value octet controls with weakened SAT witnesses."
    )
    print(
        "Evidence is finite to individual octets and line layouts with name "
        "length 1..3/value length 0..2; it is not arbitrary-length parser equivalence."
    )


if __name__ == "__main__":
    run()
