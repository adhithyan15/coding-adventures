"""Source-coupled finite probes and bounded SAT for Go HWEB33.

The solver models bounded request-line layout and guard controls. Exact helper
and public API behavior is checked separately by compiling the committed Go
source in an isolated same-package probe.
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
SOURCE = "http10_request_line.go"
SOURCE_SHA256 = "6de56080d9ff01f23cae345ed41ba0780e42e53f16db51cd10a36a6d98943fae"
METHODS = ("GET", "HEAD", "POST")
TARGET_TAIL = frozenset(
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789/._-"
)
SUFFIX = b" HTTP/1.0\r\n"


class CNF:
    """Small DIMACS builder for byte-level framing and class constraints."""

    def __init__(self) -> None:
        self.count = 0
        self.clauses: list[tuple[int, ...]] = []

    def var(self) -> int:
        self.count += 1
        return self.count

    def clause(self, *literals: int) -> None:
        self.clauses.append(tuple(literals))

    def exactly_one(self, literals: tuple[int, ...]) -> None:
        self.clause(*literals)
        for index, left in enumerate(literals):
            for right in literals[index + 1 :]:
                self.clause(-left, -right)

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


def _method_membership(
    formula: CNF,
    bits: tuple[tuple[int, ...], ...],
    words: tuple[str, ...],
) -> None:
    matches: list[int] = []
    for word in words:
        encoded = word.encode("ascii")
        if len(encoded) != len(bits):
            continue
        match = formula.var()
        matches.append(match)
        for byte_bits, octet in zip(bits, encoded, strict=True):
            for bit, variable in enumerate(byte_bits):
                formula.clause(
                    -match,
                    variable if octet & (1 << bit) else -variable,
                )
    formula.clause(*matches)


def _request_model(
    method: str,
    target_length: int,
    *,
    separator: int = 0x20,
    target_override: tuple[int, int] | None = None,
    suffix_override: tuple[int, int] | None = None,
    extra: int | None = None,
    omit_terminator: bool = False,
    mutant: str | None = None,
) -> CNF:
    if not 1 <= target_length <= 3:
        raise ValueError("bounded target length must be 1..3")
    if method not in {"GET", "HEAD", "POST", "PUT", "PUSH"}:
        raise ValueError(f"unsupported model method {method!r}")
    formula = CNF()
    method_bits = tuple(_byte_bits(formula) for _ in method)
    separator_bits = _byte_bits(formula)
    target_bits = tuple(_byte_bits(formula) for _ in range(target_length))
    suffix = SUFFIX[:-2] if omit_terminator else SUFFIX
    suffix_bits = tuple(_byte_bits(formula) for _ in suffix)
    extra_bits = _byte_bits(formula) if extra is not None else None

    for bits, octet in zip(method_bits, method.encode("ascii"), strict=True):
        _fixed_byte(formula, bits, octet)
    _method_membership(
        formula,
        method_bits,
        (*METHODS, *((method,) if mutant == "allow_method" else ())),
    )

    if mutant == "allow_method_separator_ht":
        _byte_domain(formula, separator_bits, frozenset({0x20, 0x09}))
    else:
        _fixed_byte(formula, separator_bits, 0x20)
    _fixed_byte(formula, separator_bits, separator)
    _fixed_byte(formula, target_bits[0], ord("/"))
    allowed_tail = TARGET_TAIL | (
        {ord("?")} if mutant == "allow_target_question" else set()
    )
    for bits in target_bits[1:]:
        _byte_domain(formula, bits, frozenset(allowed_tail))
    if target_override is not None:
        position, octet = target_override
        _fixed_byte(formula, target_bits[position], octet)

    for index, (bits, octet) in enumerate(zip(suffix_bits, suffix, strict=True)):
        if suffix_override is not None and suffix_override[0] == index:
            octet = suffix_override[1]
        _fixed_byte(formula, bits, octet)
    if extra_bits is not None:
        _fixed_byte(formula, extra_bits, extra)

    wire = (*method_bits, separator_bits, *target_bits, *suffix_bits)
    if extra_bits is not None:
        wire = (*wire, extra_bits)
    if mutant == "ignore_extra" and extra_bits is not None:
        suffix_view = wire[-len(SUFFIX) - 1 : -1]
        expected_suffix = SUFFIX
    elif mutant == "allow_missing_terminator" and omit_terminator:
        suffix_view = wire[-(len(SUFFIX) - 2) :]
        expected_suffix = SUFFIX[:-2]
    else:
        suffix_view = wire[-len(SUFFIX) :]
        expected_suffix = SUFFIX

    if len(suffix_view) != len(expected_suffix):
        formula.clause()
        return formula
    for index, (bits, expected) in enumerate(
        zip(suffix_view, expected_suffix, strict=True)
    ):
        if mutant == "allow_second_separator_ht" and index == 0:
            continue
        if mutant == "ignore_wrong_version_octet" and index == 2:
            continue
        if mutant == "ignore_ending_octets" and index >= len(expected_suffix) - 2:
            continue
        _fixed_byte(formula, bits, expected)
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
        raise RuntimeError("request-line parser differs from committed HEAD")
    actual_hash = hashlib.sha256(source).hexdigest()
    if actual_hash != SOURCE_SHA256:
        raise RuntimeError(
            f"parser SHA mismatch: expected {SOURCE_SHA256}, got {actual_hash}"
        )
    if b"len(target) > maxInt-fixedWidth" not in source:
        raise RuntimeError(
            "encoder capacity overflow guard is missing from pinned source"
        )

    test_source = r"""package historicalweb

import (
    "bytes"
    "errors"
    "fmt"
    "testing"
)

func TestHWEB33SourceProbe(t *testing.T) {
    checked := 0
    methods := []string{"GET", "HEAD", "POST"}
    for length := 1; length <= 4; length++ {
        total := 1
        for i := 0; i < length; i++ { total *= 26 }
        for value := 0; value < total; value++ {
            number := value
            candidate := make([]byte, length)
            for i := length-1; i >= 0; i-- {
                candidate[i] = byte('A' + number%26)
                number /= 26
            }
            word := string(candidate)
            expected := word == "GET" || word == "HEAD" || word == "POST"
            if validHTTP10Method(word) != expected { t.Fatalf("method predicate mismatch %q", word) }
            checked++
        }
    }
    for octet := 0; octet < 256; octet++ {
        if validHTTP10Method(string([]byte{byte(octet)})) { t.Fatalf("accepted one-byte method 0x%02x", octet) }
        checked++
        for _, method := range methods {
            for position := range method {
                candidate := []byte(method)
                candidate[position] = byte(octet)
                word := string(candidate)
                expected := word == "GET" || word == "HEAD" || word == "POST"
                if validHTTP10Method(word) != expected { t.Fatalf("substitution mismatch %q", candidate) }
                checked++
            }
        }
    }

    allowedTail := func(b byte) bool {
        return b >= 'A' && b <= 'Z' || b >= 'a' && b <= 'z' ||
            b >= '0' && b <= '9' || b == '/' || b == '.' || b == '_' || b == '-'
    }
    for octet := 0; octet < 256; octet++ {
        one := []byte{byte(octet)}
        if validHTTP10Target(one) != (octet == '/') || validHTTP10Target(string(one)) != (octet == '/') {
            t.Fatalf("single-byte target mismatch 0x%02x", octet)
        }
        pair := []byte{'/', byte(octet)}
        expected := allowedTail(byte(octet))
        if validHTTP10Target(pair) != expected || validHTTP10Target(string(pair)) != expected {
            t.Fatalf("target tail-byte mismatch 0x%02x", octet)
        }
        checked += 4
    }
    for first := 0; first < 256; first++ {
        for second := 0; second < 256; second++ {
            candidate := []byte{'/', byte(first), byte(second)}
            expected := allowedTail(byte(first)) && allowedTail(byte(second))
            if validHTTP10Target(candidate) != expected || validHTTP10Target(string(candidate)) != expected {
                t.Fatalf("two-tail target mismatch %02x %02x", first, second)
            }
            checked += 2
        }
    }

    targets := []string{"/", "/a", "/A09/_-.", "/a/b"}
    for _, method := range methods {
        for _, target := range targets {
            wire, err := EncodeHTTP10RequestLine(method, target)
            if err != nil { t.Fatalf("encoder rejected %s %s: %v", method, target, err) }
            parsed, err := ParseHTTP10RequestLine(wire)
            if err != nil || parsed.Method != method || parsed.Target != target {
                t.Fatalf("round trip mismatch %s %s: %#v %v", method, target, parsed, err)
            }
            checked++
        }
    }
    badWires := [][]byte{
        []byte("GET / HTTP/1.0\r\nX"), []byte("GET / HTTP/1.0\n"),
        []byte("get / HTTP/1.0\r\n"), []byte("PUT / HTTP/1.0\r\n"),
        []byte("GET  / HTTP/1.0\r\n"), []byte("GET /  HTTP/1.0\r\n"),
        []byte("GET /?q HTTP/1.0\r\n"), []byte("GET /%20 HTTP/1.0\r\n"),
        []byte("GET / HTTP/1.0\r\n\r\n"), []byte("GET / HTTP/1.0"),
    }
    for _, wire := range badWires {
        parsed, err := ParseHTTP10RequestLine(wire)
        if !errors.Is(err, ErrInvalidHTTP10RequestLine) || parsed != (HTTP10RequestLine{}) {
            t.Fatalf("invalid wire did not return zero/error: %q %#v %v", wire, parsed, err)
        }
        checked++
    }
    canonical := []byte("GET / HTTP/1.0\r\n")
    for cut := 0; cut < len(canonical); cut++ {
        parsed, err := ParseHTTP10RequestLine(canonical[:cut])
        if !errors.Is(err, ErrInvalidHTTP10RequestLine) || parsed != (HTTP10RequestLine{}) {
            t.Fatalf("accepted truncated canonical prefix at %d", cut)
        }
        checked++
    }
    for octet := 0; octet < 256; octet++ {
        candidate := append(append([]byte(nil), canonical...), byte(octet))
        parsed, err := ParseHTTP10RequestLine(candidate)
        if !errors.Is(err, ErrInvalidHTTP10RequestLine) || parsed != (HTTP10RequestLine{}) {
            t.Fatalf("accepted appended octet 0x%02x", octet)
        }
        checked++
    }
    if validHTTP10Method("") || validHTTP10Method("AAAAA") { t.Fatal("accepted out-of-width method") }
    for _, pair := range [][2]string{{"get", "/"}, {"GET", ""}, {"GET", "/?"}, {"GET", "/%20"}} {
        wire, err := EncodeHTTP10RequestLine(pair[0], pair[1])
        if !errors.Is(err, ErrInvalidHTTP10RequestLine) || wire != nil {
            t.Fatalf("invalid encoder fields did not return nil/sentinel: %#v %v", wire, err)
        }
        checked++
    }
    original := []byte("GET /owned HTTP/1.0\r\n")
    before := append([]byte(nil), original...)
    parsed, err := ParseHTTP10RequestLine(original)
    if err != nil { t.Fatal(err) }
    if !bytes.Equal(original, before) { t.Fatal("parser modified its input") }
    for i := range original { original[i] = 'X' }
    if parsed.Method != "GET" || parsed.Target != "/owned" { t.Fatal("parsed strings alias the input bytes") }
    fresh, err := EncodeHTTP10RequestLine("GET", "/owned")
    if err != nil { t.Fatal(err) }
    second, err := EncodeHTTP10RequestLine("GET", "/owned")
    if err != nil { t.Fatal(err) }
    first := append([]byte(nil), fresh...)
    fresh[0] = 'X'
    if bytes.Equal(fresh, first) || !bytes.Equal(second, first) { t.Fatal("encoder result was not fresh") }
    checked += 2
    fmt.Printf("HWEB33_CHECKS %d\n", checked)
}
"""
    with tempfile.TemporaryDirectory(prefix="hweb33-request-probe-") as directory:
        scratch = Path(directory)
        (scratch / SOURCE).write_bytes(committed)
        (scratch / "go.mod").write_text("module hweb33-request-probe\n\ngo 1.26\n")
        (scratch / "source_probe_test.go").write_text(test_source)
        result = subprocess.run(
            [
                os.environ.get("HWEB_GO", "go"),
                "test",
                "-run",
                "^TestHWEB33SourceProbe$",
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
        if line.startswith("HWEB33_CHECKS "):
            return int(line.removeprefix("HWEB33_CHECKS "))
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


def _capacity_model(
    method_width: int, *, candidate_overflow: bool, weakened: bool
) -> CNF:
    """Finite exact-boundary miter for target <= MaxInt - fixedWidth."""
    max_int = sys.maxsize
    fixed_width = method_width + 1 + len(SUFFIX)
    boundary = max_int - fixed_width
    values = (0, boundary, boundary + 1)
    formula = CNF()
    choices = tuple(formula.var() for _ in values)
    formula.exactly_one(choices)
    selected = 2 if candidate_overflow else 1
    formula.clause(choices[selected])
    if not weakened:
        formula.clause(-choices[2])
    return formula


def run() -> None:
    replay_count = _source_probe()
    for method in METHODS:
        for target_length in (1, 2, 3):
            _expect(
                f"valid {method} target width {target_length}",
                _request_model(method, target_length),
                "SAT",
            )

    controls = (
        ("unsupported method", _request_model("PUT", 1), "UNSAT"),
        (
            "method-domain mutant",
            _request_model("PUT", 1, mutant="allow_method"),
            "SAT",
        ),
        (
            "target question-mark rejection",
            _request_model("GET", 2, target_override=(1, ord("?"))),
            "UNSAT",
        ),
        (
            "target alphabet mutant",
            _request_model(
                "GET",
                2,
                target_override=(1, ord("?")),
                mutant="allow_target_question",
            ),
            "SAT",
        ),
        (
            "method separator must be SP",
            _request_model("GET", 1, separator=0x09),
            "UNSAT",
        ),
        (
            "HT separator mutant",
            _request_model(
                "GET", 1, separator=0x09, mutant="allow_method_separator_ht"
            ),
            "SAT",
        ),
        (
            "target/version separator must be SP",
            _request_model("GET", 1, suffix_override=(0, 0x09)),
            "UNSAT",
        ),
        (
            "target/version HT mutant",
            _request_model(
                "GET", 1, suffix_override=(0, 0x09), mutant="allow_second_separator_ht"
            ),
            "SAT",
        ),
        (
            "version suffix is exact",
            _request_model("GET", 1, suffix_override=(2, ord("X"))),
            "UNSAT",
        ),
        (
            "version suffix mutant",
            _request_model(
                "GET",
                1,
                suffix_override=(2, ord("X")),
                mutant="ignore_wrong_version_octet",
            ),
            "SAT",
        ),
        (
            "final CRLF octets are exact",
            _request_model("GET", 1, suffix_override=(9, 0x0A)),
            "UNSAT",
        ),
        (
            "ending guard mutant",
            _request_model(
                "GET", 1, suffix_override=(9, 0x0A), mutant="ignore_ending_octets"
            ),
            "SAT",
        ),
        (
            "missing CRLF rejected",
            _request_model("GET", 3, omit_terminator=True),
            "UNSAT",
        ),
        (
            "missing CRLF mutant",
            _request_model(
                "GET", 3, omit_terminator=True, mutant="allow_missing_terminator"
            ),
            "SAT",
        ),
        (
            "extra byte after CRLF rejected",
            _request_model("GET", 1, extra=ord("X")),
            "UNSAT",
        ),
        (
            "ignore-extra-byte mutant",
            _request_model("GET", 1, extra=ord("X"), mutant="ignore_extra"),
            "SAT",
        ),
    )
    for label, formula, expected in controls:
        _expect(label, formula, expected)

    capacity_queries = 0
    for method_width in (3, 4):
        _expect(
            f"method width {method_width} legal MaxInt boundary",
            _capacity_model(method_width, candidate_overflow=False, weakened=False),
            "SAT",
        )
        _expect(
            f"method width {method_width} overflow excluded",
            _capacity_model(method_width, candidate_overflow=True, weakened=False),
            "UNSAT",
        )
        _expect(
            f"method width {method_width} missing-capacity-guard mutant",
            _capacity_model(method_width, candidate_overflow=True, weakened=True),
            "SAT",
        )
        capacity_queries += 3

    print(
        f"Exact-source Go probe passed {replay_count} checks, including all "
        "uppercase method words of lengths 1..4 and target octet domains through "
        "two tail bytes."
    )
    print(
        "Bounded framing SAT passed nine canonical method/target-width layouts "
        "and 16 malformed/guard controls with weakened SAT witnesses; "
        f"{capacity_queries} MaxInt-boundary capacity queries passed."
    )
    print(
        "Evidence is bounded to targets of length 1..3 in SAT and finite helper "
        "domains; it does not establish arbitrary-length parser equivalence."
    )


if __name__ == "__main__":
    run()
