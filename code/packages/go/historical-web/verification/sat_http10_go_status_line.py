"""Source-coupled finite probes and bounded SAT for Go HWEB34.

The SAT checks cover fixed status-line framing and finite numeric/capacity
boundaries. An isolated same-package Go probe checks exact committed helpers
and public parser/encoder behavior.
"""

from __future__ import annotations

import hashlib
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
CODE = REPO / "code"
BRIDGE = CODE / "packages/python/historical-web/verification/go_sat"
SOURCE = "http10_status_line.go"
SOURCE_SHA256 = "8f45680bafd78aa51568dd6045e3e18ebca7fcf26453308cd3b2e2aa2e480e35"
PREFIX = b"HTTP/1.0 "
CRLF = b"\r\n"
REASON_OCTETS = frozenset({0x09, *range(0x20, 0x7F), *range(0x80, 0x100)})


class CNF:
    """Small DIMACS builder for finite octet and integer models."""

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


def _status_frame_model(
    status_code: int,
    *,
    reason_length: int = 0,
    prefix_override: tuple[int, int] | None = None,
    status_separator: int = 0x20,
    reason_override: tuple[int, int] | None = None,
    ending_override: tuple[int, int] | None = None,
    extra: int | None = None,
    omit_terminator: bool = False,
    mutant: str | None = None,
) -> CNF:
    if not 0 <= status_code <= 999:
        raise ValueError("model status code must be a three-digit decimal value")
    if not 0 <= reason_length <= 2:
        raise ValueError("bounded reason length must be 0..2")
    formula = CNF()
    prefix_bits = tuple(_byte_bits(formula) for _ in PREFIX)
    digit_bytes = f"{status_code:03d}".encode("ascii")
    digit_bits = tuple(_byte_bits(formula) for _ in digit_bytes)
    separator_bits = _byte_bits(formula)
    reason_bits = tuple(_byte_bits(formula) for _ in range(reason_length))
    ending = b"" if omit_terminator else CRLF
    ending_bits = tuple(_byte_bits(formula) for _ in ending)
    extra_bits = _byte_bits(formula) if extra is not None else None

    for index, (bits, expected) in enumerate(zip(prefix_bits, PREFIX, strict=True)):
        candidate = (
            prefix_override[1]
            if prefix_override is not None and prefix_override[0] == index
            else expected
        )
        _fixed_byte(formula, bits, candidate)
        if (
            mutant != "ignore_prefix_octet"
            or prefix_override is None
            or index != prefix_override[0]
        ):
            _fixed_byte(formula, bits, expected)

    for bits, octet in zip(digit_bits, digit_bytes, strict=True):
        _fixed_byte(formula, bits, octet)
    if not 100 <= status_code <= 599 and mutant != "allow_out_of_range_code":
        formula.clause()
    if mutant == "narrow_uint8" and not 100 <= status_code % 256 <= 599:
        formula.clause()

    _fixed_byte(formula, separator_bits, status_separator)
    if mutant == "allow_ht_status_separator":
        _byte_domain(formula, separator_bits, frozenset({0x20, 0x09}))
    else:
        _fixed_byte(formula, separator_bits, 0x20)

    for index, bits in enumerate(reason_bits):
        if reason_override is not None and reason_override[0] == index:
            _fixed_byte(formula, bits, reason_override[1])
        allowed = (
            frozenset({*REASON_OCTETS, 0x0A, 0x0D})
            if mutant == "allow_reason_crlf"
            else REASON_OCTETS
        )
        _byte_domain(formula, bits, allowed)

    for index, bits in enumerate(ending_bits):
        candidate = (
            ending_override[1]
            if ending_override is not None and ending_override[0] == index
            else ending[index]
        )
        _fixed_byte(formula, bits, candidate)
    if extra_bits is not None:
        _fixed_byte(formula, extra_bits, extra)

    wire = (*prefix_bits, *digit_bits, separator_bits, *reason_bits, *ending_bits)
    if extra_bits is not None:
        wire = (*wire, extra_bits)
    if mutant == "ignore_extra" and extra_bits is not None:
        ending_view = wire[-3:-1]
    else:
        ending_view = wire[-2:]
    if len(ending_view) != 2:
        formula.clause()
    else:
        for index, (bits, expected) in enumerate(zip(ending_view, CRLF, strict=True)):
            if mutant == "ignore_ending_octets":
                continue
            _fixed_byte(formula, bits, expected)

    line_length = (
        len(PREFIX) + 3 + 1 + reason_length + len(ending) + (extra_bits is not None)
    )
    if (
        line_length < len(PREFIX) + 3 + 1 + len(CRLF)
        and mutant != "ignore_minimum_width"
    ):
        formula.clause()
    return formula


def _decimal_code_model(
    digits: tuple[int, int, int],
    *,
    weaken_range: bool = False,
    narrow_uint8: bool = False,
) -> CNF:
    """Truth-table relation for three decimal digits and a widened integer."""
    if any(digit < 0 or digit > 9 for digit in digits):
        raise ValueError("decimal digits must be in 0..9")
    formula = CNF()
    digit_choices = tuple(tuple(formula.var() for _ in range(10)) for _ in range(3))
    for row in digit_choices:
        formula.clause(*row)
        for index, left in enumerate(row):
            for right in row[index + 1 :]:
                formula.clause(-left, -right)
    for position, digit in enumerate(digits):
        formula.clause(digit_choices[position][digit])

    code_choices = tuple(formula.var() for _ in range(1000))
    formula.clause(*code_choices)
    for code, selector in enumerate(code_choices):
        hundreds, tens, ones = code // 100, (code // 10) % 10, code % 10
        formula.clause(-selector, digit_choices[0][hundreds])
        formula.clause(-selector, digit_choices[1][tens])
        formula.clause(-selector, digit_choices[2][ones])
        if not weaken_range and not 100 <= code <= 599:
            formula.clause(-selector)
        if narrow_uint8 and not 100 <= code % 256 <= 599:
            formula.clause(-selector)
    return formula


def _width_model(width: int, *, weakened: bool) -> CNF:
    formula = CNF()
    selectors = {candidate: formula.var() for candidate in (2, 3, 4)}
    formula.clause(*selectors.values())
    for index, left in enumerate(selectors.values()):
        for right in tuple(selectors.values())[index + 1 :]:
            formula.clause(-left, -right)
    formula.clause(selectors[width])
    if not weakened:
        formula.clause(selectors[3])
    return formula


def _minimum_width_model(width: int, *, weakened: bool) -> CNF:
    formula = CNF()
    choices = {candidate: formula.var() for candidate in (14, 15, 16)}
    formula.clause(*choices.values())
    for index, left in enumerate(choices.values()):
        for right in tuple(choices.values())[index + 1 :]:
            formula.clause(-left, -right)
    formula.clause(choices[width])
    if not weakened:
        formula.clause(choices[15], choices[16])
    return formula


def _capacity_model(reason_length: int, *, weakened: bool) -> CNF:
    """Finite exact MaxInt boundary for reasonLen <= MaxInt-fixedWidth."""
    max_int = sys.maxsize
    fixed_width = len(PREFIX) + 3 + 1 + len(CRLF)
    boundary = max_int - fixed_width
    values = (0, boundary, boundary + 1)
    formula = CNF()
    choices = tuple(formula.var() for _ in values)
    formula.clause(*choices)
    for index, left in enumerate(choices):
        for right in choices[index + 1 :]:
            formula.clause(-left, -right)
    selected = 2 if reason_length == boundary + 1 else 1
    if reason_length not in {boundary, boundary + 1}:
        raise ValueError("capacity query must use a boundary value")
    formula.clause(choices[selected])
    if not weakened:
        formula.clause(-choices[2])
    return formula


def _source_probe() -> int:
    relative = f"code/packages/go/historical-web/{SOURCE}"
    committed = subprocess.run(
        ["git", "show", f"HEAD:{relative}"],
        cwd=REPO,
        capture_output=True,
        check=True,
    ).stdout
    source = (PACKAGE / SOURCE).read_bytes()
    if source != committed:
        raise RuntimeError("status-line source differs from committed HEAD")
    actual_hash = hashlib.sha256(source).hexdigest()
    if actual_hash != SOURCE_SHA256:
        raise RuntimeError(
            f"status-line SHA mismatch: expected {SOURCE_SHA256}, got {actual_hash}"
        )
    if (
        b"int(digit-'0')" not in source
        or b"len(reason) > maxInt-fixedWidth" not in source
    ):
        raise RuntimeError("expected int-widening or encoder capacity guard is absent")

    test_source = r"""package historicalweb

import (
    "bytes"
    "errors"
    "fmt"
    "testing"
)

func TestHWEB34SourceProbe(t *testing.T) {
    checked := 0
    for code := 0; code <= 999; code++ {
        digits := fmt.Sprintf("%03d", code)
        wire := []byte("HTTP/1.0 " + digits + " \r\n")
        parsed, parseErr := ParseHTTP10StatusLine(wire)
        encoded, encodeErr := EncodeHTTP10StatusLine(code, "")
        accepted := code >= 100 && code <= 599
        if accepted {
            if parseErr != nil || parsed.StatusCode != code || parsed.Reason != "" {
                t.Fatalf("status parser mismatch for %s: %#v %v", digits, parsed, parseErr)
            }
            if encodeErr != nil || !bytes.Equal(encoded, wire) {
                t.Fatalf("status encoder mismatch for %s: %q %v", digits, encoded, encodeErr)
            }
        } else if !errors.Is(parseErr, ErrInvalidHTTP10StatusLine) || parsed != (HTTP10StatusLine{}) ||
            !errors.Is(encodeErr, ErrInvalidHTTP10StatusLine) || encoded != nil {
            t.Fatalf("out-of-range status %s did not return zero/nil sentinel", digits)
        }
        checked += 2
    }

    allowedReason := func(b byte) bool { return b == 0x09 || b >= 0x20 && b != 0x7f }
    for octet := 0; octet < 256; octet++ {
        data := []byte{byte(octet)}
        text := string(data)
        expected := allowedReason(byte(octet))
        if validHTTP10Reason(data) != expected || validHTTP10Reason(text) != expected {
            t.Fatalf("reason predicate mismatch at 0x%02x", octet)
        }
        wire := append([]byte("HTTP/1.0 200 "), data...)
        wire = append(wire, '\r', '\n')
        parsed, parseErr := ParseHTTP10StatusLine(wire)
        encoded, encodeErr := EncodeHTTP10StatusLine(200, text)
        if expected {
            if parseErr != nil || parsed.StatusCode != 200 || parsed.Reason != text ||
                encodeErr != nil || !bytes.Equal(encoded, wire) {
                t.Fatalf("reason API mismatch for 0x%02x", octet)
            }
        } else if !errors.Is(parseErr, ErrInvalidHTTP10StatusLine) || parsed != (HTTP10StatusLine{}) ||
            !errors.Is(encodeErr, ErrInvalidHTTP10StatusLine) || encoded != nil {
            t.Fatalf("invalid reason 0x%02x did not return zero/nil sentinel", octet)
        }
        checked += 4
    }

    invalid := [][]byte{
        []byte("http/1.0 200 OK\r\n"), []byte("HTTP/1.0\t200 OK\r\n"),
        []byte("HTTP/1.0 200\r\n"), []byte("HTTP/1.0 20  OK\r\n"),
        []byte("HTTP/1.0 200 OK\n"), []byte("HTTP/1.0 200 OK\r\nX"),
        []byte("HTTP/1.0 200 OK\r\n\r\n"), []byte("HTTP/1.0 200 \x00\r\n"),
    }
    for _, wire := range invalid {
        parsed, err := ParseHTTP10StatusLine(wire)
        if !errors.Is(err, ErrInvalidHTTP10StatusLine) || parsed != (HTTP10StatusLine{}) {
            t.Fatalf("invalid wire did not return zero/sentinel: %q %#v %v", wire, parsed, err)
        }
        checked++
    }

    original := []byte("HTTP/1.0 256 \xffreason\r\n")
    before := append([]byte(nil), original...)
    parsed, err := ParseHTTP10StatusLine(original)
    if err != nil || parsed.StatusCode != 256 || parsed.Reason != string([]byte{0xff})+"reason" {
        t.Fatalf("widened decimal status/high-byte reason mismatch: %#v %v", parsed, err)
    }
    if !bytes.Equal(original, before) { t.Fatal("parser modified caller input") }
    for i := range original { original[i] = 'X' }
    if parsed.StatusCode != 256 || parsed.Reason != string([]byte{0xff})+"reason" {
        t.Fatal("result aliases mutable wire storage")
    }
    first, err := EncodeHTTP10StatusLine(204, "")
    if err != nil { t.Fatal(err) }
    second, err := EncodeHTTP10StatusLine(204, "")
    if err != nil { t.Fatal(err) }
    first[0] = 'X'
    if !bytes.Equal(second, []byte("HTTP/1.0 204 \r\n")) { t.Fatal("encoder output was not fresh") }
    checked += 2
    fmt.Printf("HWEB34_CHECKS %d\n", checked)
}
"""
    with tempfile.TemporaryDirectory(prefix="hweb34-status-probe-") as directory:
        scratch = Path(directory)
        (scratch / SOURCE).write_bytes(committed)
        (scratch / "go.mod").write_text("module hweb34-status-probe\n\ngo 1.26\n")
        (scratch / "source_probe_test.go").write_text(test_source)
        result = subprocess.run(
            [
                os.environ.get("HWEB_GO", "go"),
                "test",
                "-run",
                "^TestHWEB34SourceProbe$",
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
        if line.startswith("HWEB34_CHECKS "):
            return int(line.removeprefix("HWEB34_CHECKS "))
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

    for code in (100, 200, 256, 599):
        _expect(
            f"status code {code} numeric range",
            _decimal_code_model(tuple(map(int, f"{code:03d}"))),
            "SAT",
        )
    for code in (99, 600, 999):
        digits = tuple(map(int, f"{code:03d}"))
        _expect(
            f"status code {code} out of range", _decimal_code_model(digits), "UNSAT"
        )
        _expect(
            f"status code {code} range mutant",
            _decimal_code_model(digits, weaken_range=True),
            "SAT",
        )
    _expect(
        "code 256 survives int widening",
        _decimal_code_model((2, 5, 6)),
        "SAT",
    )
    _expect(
        "uint8 narrowing mutant rejects legal 256",
        _decimal_code_model((2, 5, 6), narrow_uint8=True),
        "UNSAT",
    )

    for width in (2, 3, 4):
        _expect(
            f"status digit width {width} exact-three guard",
            _width_model(width, weakened=False),
            "SAT" if width == 3 else "UNSAT",
        )
        if width != 3:
            _expect(
                f"status digit width {width} mutant",
                _width_model(width, weakened=True),
                "SAT",
            )

    _expect(
        "minimum status-line width 15", _minimum_width_model(15, weakened=False), "SAT"
    )
    _expect(
        "minimum width rejects 14", _minimum_width_model(14, weakened=False), "UNSAT"
    )
    _expect(
        "minimum width mutant accepts 14",
        _minimum_width_model(14, weakened=True),
        "SAT",
    )

    frames = (
        ("legal empty reason", _status_frame_model(204), "SAT"),
        ("legal reason HT/high byte", _status_frame_model(200, reason_length=2), "SAT"),
        ("status range reject 099", _status_frame_model(99), "UNSAT"),
        (
            "status range mutant 099",
            _status_frame_model(99, mutant="allow_out_of_range_code"),
            "SAT",
        ),
        (
            "first version byte exact",
            _status_frame_model(200, prefix_override=(0, ord("h"))),
            "UNSAT",
        ),
        (
            "version guard mutant",
            _status_frame_model(
                200, prefix_override=(0, ord("h")), mutant="ignore_prefix_octet"
            ),
            "SAT",
        ),
        (
            "first structural SP exact",
            _status_frame_model(200, prefix_override=(8, 0x09)),
            "UNSAT",
        ),
        (
            "first SP guard mutant",
            _status_frame_model(
                200, prefix_override=(8, 0x09), mutant="ignore_prefix_octet"
            ),
            "SAT",
        ),
        (
            "required status SP",
            _status_frame_model(200, status_separator=0x09),
            "UNSAT",
        ),
        (
            "status SP mutant",
            _status_frame_model(
                200, status_separator=0x09, mutant="allow_ht_status_separator"
            ),
            "SAT",
        ),
        (
            "CR reason octet rejected",
            _status_frame_model(200, reason_length=1, reason_override=(0, 0x0D)),
            "UNSAT",
        ),
        (
            "reason CR/LF mutant",
            _status_frame_model(
                200,
                reason_length=1,
                reason_override=(0, 0x0D),
                mutant="allow_reason_crlf",
            ),
            "SAT",
        ),
        (
            "final CRLF exact",
            _status_frame_model(200, ending_override=(0, 0x0A)),
            "UNSAT",
        ),
        (
            "ending guard mutant",
            _status_frame_model(
                200, ending_override=(0, 0x0A), mutant="ignore_ending_octets"
            ),
            "SAT",
        ),
        (
            "missing CRLF rejected",
            _status_frame_model(200, reason_length=2, omit_terminator=True),
            "UNSAT",
        ),
        (
            "missing CRLF mutant",
            _status_frame_model(
                200,
                reason_length=2,
                omit_terminator=True,
                mutant="ignore_ending_octets",
            ),
            "SAT",
        ),
        (
            "suffix byte after CRLF rejected",
            _status_frame_model(200, extra=ord("X")),
            "UNSAT",
        ),
        (
            "ignore suffix byte mutant",
            _status_frame_model(200, extra=ord("X"), mutant="ignore_extra"),
            "SAT",
        ),
    )
    for label, formula, expected in frames:
        _expect(label, formula, expected)

    fixed_width = len(PREFIX) + 3 + 1 + len(CRLF)
    boundary = sys.maxsize - fixed_width
    _expect(
        "reason capacity legal boundary",
        _capacity_model(boundary, weakened=False),
        "SAT",
    )
    _expect(
        "reason capacity overflow rejected",
        _capacity_model(boundary + 1, weakened=False),
        "UNSAT",
    )
    _expect(
        "reason capacity guard mutant",
        _capacity_model(boundary + 1, weakened=True),
        "SAT",
    )
    print(
        f"Exact-source Go probe passed {replay_count} checks, exhaustively "
        "covering all 1,000 three-digit code spellings and all 256 reason octets."
    )
    print(
        "Bounded SAT passed 18 status-line frame queries, code-range and "
        "digit-width controls, and three MaxInt reason-capacity boundary queries."
    )
    print(
        "Evidence is finite to three-digit status values, one-octet reason "
        "classes, and bounded reason framing; it is not arbitrary-length parser equivalence."
    )


if __name__ == "__main__":
    run()
