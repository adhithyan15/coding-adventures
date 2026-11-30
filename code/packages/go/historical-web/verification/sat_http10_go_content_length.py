"""Source-coupled finite replay and bounded SAT for Go HWEB39.

The public probe compiles the exact committed parser and exercises byte
classes and long decimal values. SAT covers byte classes, boundary arithmetic,
and one full-width accumulator update; it is not an arbitrary-length parser
proof.
"""

from __future__ import annotations

import hashlib
import os
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
BRIDGE = REPO / "code/packages/python/historical-web/verification/go_sat"
SOURCE_FILE = "http10_content_length.go"
SOURCE_RELATIVE = f"code/packages/go/historical-web/{SOURCE_FILE}"
SOURCE_SHA256 = "a38c28539c4691cb0fc4ae2af377bc1b0eddac9856bf9efe3ffadb1f8acf93e8"
MAX_INT64 = (1 << 63) - 1
QUOTIENT, REMAINDER = divmod(MAX_INT64, 10)
DIGITS = frozenset(range(0x30, 0x3A))
OUTER_WS = frozenset({0x09, 0x20})


class CNF:
    """Minimal DIMACS builder for the repository's Go CDCL solver."""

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


def _exactly_one(formula: CNF, variables: tuple[int, ...]) -> None:
    formula.clause(*variables)
    for index, left in enumerate(variables):
        for right in variables[index + 1 :]:
            formula.clause(-left, -right)


def _byte_model(value: int, allowed: frozenset[int]) -> CNF:
    formula = CNF()
    bits = tuple(formula.var() for _ in range(8))
    for bit, variable in enumerate(bits):
        formula.clause(variable if value & (1 << bit) else -variable)
    for candidate in range(256):
        if candidate not in allowed:
            formula.clause(
                *tuple(
                    -variable if candidate & (1 << bit) else variable
                    for bit, variable in enumerate(bits)
                )
            )
    return formula


def _overflow_model(accumulator: int, digit: int, *, guard: bool = True) -> CNF:
    """One finite final decimal step with or without the overflow guard."""
    accumulators = (QUOTIENT, QUOTIENT + 1)
    formula = CNF()
    accum_choices = tuple(formula.var() for _ in accumulators)
    digit_choices = tuple(formula.var() for _ in range(10))
    _exactly_one(formula, accum_choices)
    _exactly_one(formula, digit_choices)
    formula.clause(accum_choices[accumulators.index(accumulator)])
    formula.clause(digit_choices[digit])
    if guard:
        for acc_index, candidate_acc in enumerate(accumulators):
            for candidate_digit in range(10):
                safe = candidate_acc <= (MAX_INT64 - candidate_digit) // 10
                if not safe:
                    formula.clause(
                        -accum_choices[acc_index], -digit_choices[candidate_digit]
                    )
    return formula


def _overflow_equivalence_model(*, mismatch: bool) -> CNF:
    """Compare `a <= (MAX-d)//10` to exact `a*10+d <= MAX` on 30 pairs.

    If MAX=10q+r, every a<q is safe for all digits, every a>q is unsafe,
    and a=q is safe exactly when d<=r. The adjacent classes exhaust the
    predicate transition around the boundary without bit-blasting int64.
    """
    accumulators = (QUOTIENT - 1, QUOTIENT, QUOTIENT + 1)
    pairs = tuple(
        (accumulator, digit) for accumulator in accumulators for digit in range(10)
    )
    formula = CNF()
    choices = tuple(formula.var() for _ in pairs)
    _exactly_one(formula, choices)
    guard_accepts_var = formula.var()
    mathematical_fit_var = formula.var()
    for choice, (accumulator, digit) in zip(choices, pairs, strict=True):
        guard_accepts = accumulator <= (MAX_INT64 - digit) // 10
        mathematical_fit = accumulator * 10 + digit <= MAX_INT64
        formula.clause(
            -choice, guard_accepts_var if guard_accepts else -guard_accepts_var
        )
        formula.clause(
            -choice, mathematical_fit_var if mathematical_fit else -mathematical_fit_var
        )
    if mismatch:
        formula.clause(guard_accepts_var, mathematical_fit_var)
        formula.clause(-guard_accepts_var, -mathematical_fit_var)
    else:
        formula.clause(-guard_accepts_var, mathematical_fit_var)
        formula.clause(guard_accepts_var, -mathematical_fit_var)
    return formula


def _is_true(literal: int, true: int, false: int) -> bool:
    return literal == true or literal == -false


def _is_false(literal: int, true: int, false: int) -> bool:
    return literal == false or literal == -true


def _and(formula: CNF, left: int, right: int, true: int, false: int) -> int:
    if _is_false(left, true, false) or _is_false(right, true, false):
        return false
    if _is_true(left, true, false):
        return right
    if _is_true(right, true, false):
        return left
    if left == right:
        return left
    if left == -right:
        return false
    result = formula.var()
    formula.clause(-left, -right, result)
    formula.clause(left, -result)
    formula.clause(right, -result)
    return result


def _or(formula: CNF, left: int, right: int, true: int, false: int) -> int:
    if _is_true(left, true, false) or _is_true(right, true, false):
        return true
    if _is_false(left, true, false):
        return right
    if _is_false(right, true, false):
        return left
    if left == right:
        return left
    if left == -right:
        return true
    result = formula.var()
    formula.clause(left, right, -result)
    formula.clause(-left, result)
    formula.clause(-right, result)
    return result


def _xor(formula: CNF, left: int, right: int, true: int, false: int) -> int:
    if _is_false(left, true, false):
        return right
    if _is_false(right, true, false):
        return left
    if _is_true(left, true, false):
        return -right
    if _is_true(right, true, false):
        return -left
    if left == right:
        return false
    if left == -right:
        return true
    result = formula.var()
    formula.clause(-left, -right, -result)
    formula.clause(left, right, -result)
    formula.clause(left, -right, result)
    formula.clause(-left, right, result)
    return result


def _full_adder(
    formula: CNF, left: int, right: int, carry_in: int, true: int, false: int
) -> tuple[int, int]:
    different = _xor(formula, left, right, true, false)
    total = _xor(formula, different, carry_in, true, false)
    carry_out = _or(
        formula,
        _and(formula, left, right, true, false),
        _and(formula, different, carry_in, true, false),
        true,
        false,
    )
    return total, carry_out


def _overflow_bitvector_model(*, weakened_guard: bool = False) -> CNF:
    """Compare the source threshold with 67-bit `10*a + digit` arithmetic."""
    formula = CNF()
    true = formula.var()
    false = formula.var()
    formula.clause(true)
    formula.clause(-false)
    accumulator = tuple(formula.var() for _ in range(63))
    digit = tuple(formula.var() for _ in range(4))

    # Decimal digits 10..15 have the top bit set with bit 2 or bit 1 set.
    formula.clause(-digit[3], -digit[2])
    formula.clause(-digit[3], -digit[1])

    # A*10 = (A<<3) + (A<<1), retained at the full 67-bit width.
    product: list[int] = []
    carry = false
    for bit in range(67):
        left = accumulator[bit - 3] if 3 <= bit <= 65 else false
        right = accumulator[bit - 1] if 1 <= bit <= 63 else false
        total, carry = _full_adder(formula, left, right, carry, true, false)
        product.append(total)

    # Add the decimal digit to that product without dropping high bits.
    result: list[int] = []
    carry = false
    for bit in range(67):
        addend = digit[bit] if bit < 4 else false
        total, carry = _full_adder(formula, product[bit], addend, carry, true, false)
        result.append(total)

    # The mathematical result fits signed int64 iff every bit above bit 62
    # and the final carry are zero.
    fits = true
    for high_bit in result[63:]:
        fits = _and(formula, fits, -high_bit, true, false)
    fits = _and(formula, fits, -carry, true, false)

    # Compare A with q lexicographically from its most significant bit.
    less_than_q = false
    equal_to_q = true
    for bit in reversed(range(63)):
        if (QUOTIENT >> bit) & 1:
            less_than_q = _or(
                formula,
                less_than_q,
                _and(formula, equal_to_q, -accumulator[bit], true, false),
                true,
                false,
            )
            equal_to_q = _and(formula, equal_to_q, accumulator[bit], true, false)
        else:
            equal_to_q = _and(formula, equal_to_q, -accumulator[bit], true, false)
    if weakened_guard:
        # Deliberately omit the q-final-digit distinction as a SAT control.
        accepts = _or(formula, less_than_q, equal_to_q, true, false)
    else:
        accepts = _or(
            formula,
            less_than_q,
            _and(formula, equal_to_q, -digit[3], true, false),
            true,
            false,
        )
    formula.clause(_xor(formula, fits, accepts, true, false))
    return formula


def _source_probe() -> int:
    relative = SOURCE_RELATIVE
    committed = subprocess.run(
        ["git", "show", f"HEAD:{relative}"],
        cwd=REPO,
        capture_output=True,
        check=True,
    ).stdout
    current = (PACKAGE / SOURCE_FILE).read_bytes()
    if current != committed:
        raise RuntimeError(f"{relative} differs from committed HEAD")
    digest = hashlib.sha256(current).hexdigest()
    if digest != SOURCE_SHA256:
        raise RuntimeError(f"{SOURCE_FILE} SHA mismatch: {digest}")

    test_source = r"""package historicalweb

import (
    "errors"
    "fmt"
    "strconv"
    "testing"
)

func TestHWEB39ExactSourceProbe(t *testing.T) {
    // The fixed result type must remain int64 on both 32-bit and 64-bit hosts.
    var parse func([]byte) (int64, error) = ParseHTTP10ContentLength
    checks := 0
    isDigit := func(b byte) bool { return b >= '0' && b <= '9' }
    isOuter := func(b byte) bool { return b == ' ' || b == '\t' }
    for octet := 0; octet < 256; octet++ {
        b := byte(octet)
        value := []byte{b}
        got, err := parse(value)
        if isDigit(b) {
            if err != nil || got != int64(b-'0') { t.Fatalf("single digit 0x%02x: %d %v", octet, got, err) }
        } else if !errors.Is(err, ErrInvalidHTTP10ContentLength) || got != 0 {
            t.Fatalf("single non-digit 0x%02x returned %d %v", octet, got, err)
        }
        checks++

        padded := []byte{b, '7', b}
        got, err = parse(padded)
        switch {
        case isOuter(b):
            if err != nil || got != 7 { t.Fatalf("outer whitespace 0x%02x: %d %v", octet, got, err) }
        case isDigit(b):
            want := int64(101*int(b-'0') + 70)
            if err != nil || got != want { t.Fatalf("outer digit 0x%02x: got %d want %d err %v", octet, got, want, err) }
        case !errors.Is(err, ErrInvalidHTTP10ContentLength) || got != 0:
            t.Fatalf("outer byte 0x%02x returned %d %v", octet, got, err)
        }
        checks++

        interior := []byte{'1', b, '2'}
        got, err = parse(interior)
        if isDigit(b) {
            want := int64(102 + 10*(b-'0'))
            if err != nil || got != want { t.Fatalf("interior digit 0x%02x: got %d want %d err %v", octet, got, want, err) }
        } else if !errors.Is(err, ErrInvalidHTTP10ContentLength) || got != 0 {
            t.Fatalf("interior byte 0x%02x returned %d %v", octet, got, err)
        }
        checks++
    }

    invalid := [][]byte{nil, {}, []byte(" "), []byte("\t\t"), []byte("+1"), []byte("-1"), []byte("1 2"), []byte("1\t2"), []byte("1,2"), []byte("1.0"), []byte("\v1\f")}
    for _, value := range invalid {
        got, err := parse(value)
        if !errors.Is(err, ErrInvalidHTTP10ContentLength) || got != 0 { t.Fatalf("invalid %q returned %d %v", value, got, err) }
        checks++
    }

    maximum := strconv.FormatInt(1<<63-1, 10)
    valid := []struct { value []byte; want int64 }{
        {[]byte("0"), 0}, {[]byte("000000"), 0}, {[]byte(" \t0012\t "), 12},
        {[]byte(maximum), 1<<63 - 1},
        {append([]byte("000000000000000000000000"), []byte(maximum)...), 1<<63 - 1},
        {append(make([]byte, 10000), '1'), 1},
    }
    for i := range valid { for j := range valid[i].value { if valid[i].value[j] == 0 { valid[i].value[j] = '0' } } }
    for _, example := range valid {
        got, err := parse(example.value)
        if err != nil || got != example.want { t.Fatalf("valid value %q: got %d want %d err %v", example.value[:min(len(example.value), 40)], got, example.want, err) }
        checks++
    }
    if got, err := parse([]byte("9223372036854775808")); !errors.Is(err, ErrInvalidHTTP10ContentLength) || got != 0 { t.Fatalf("accepted MAX+1: %d %v", got, err) }
    checks++
    quotient := (int64(1<<63 - 1)) / 10
    for digit := int64(0); digit < 10; digit++ {
        text := fmt.Sprintf("%d%d", quotient, digit)
        got, err := parse([]byte(text))
        if digit <= 7 {
            want := quotient*10 + digit
            if err != nil || got != want { t.Fatalf("final digit %d: got %d want %d err %v", digit, got, want, err) }
        } else if !errors.Is(err, ErrInvalidHTTP10ContentLength) || got != 0 {
            t.Fatalf("final digit %d accepted overflow %s: %d %v", digit, text, got, err)
        }
        checks++
    }
    if got, err := parse([]byte("99999999999999999999999999999999999999999999999999999999999999999999999999999999")); !errors.Is(err, ErrInvalidHTTP10ContentLength) || got != 0 { t.Fatalf("accepted long overflow: %d %v", got, err) }
    checks++
    fmt.Printf("HWEB39_CHECKS %d\n", checks)
}
"""
    with tempfile.TemporaryDirectory(prefix="hweb39-content-length-") as directory:
        scratch = Path(directory)
        (scratch / SOURCE_FILE).write_bytes(committed)
        (scratch / "go.mod").write_text(
            "module hweb39-content-length-probe\n\ngo 1.26\n"
        )
        (scratch / "source_probe_test.go").write_text(test_source)
        result = subprocess.run(
            [
                os.environ.get("HWEB_GO", "go"),
                "test",
                "-run",
                "^TestHWEB39ExactSourceProbe$",
                "-v",
            ],
            cwd=scratch,
            text=True,
            capture_output=True,
            check=False,
            timeout=120,
            env={**os.environ, "GOTOOLCHAIN": "local"},
        )
    if result.returncode != 0:
        raise RuntimeError(
            f"isolated Go source probe failed:\n{result.stdout}\n{result.stderr}"
        )
    for line in result.stdout.splitlines():
        if line.startswith("HWEB39_CHECKS "):
            return int(line.removeprefix("HWEB39_CHECKS "))
    raise RuntimeError("exact-source Go probe did not report its count")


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
    expected_thresholds = (QUOTIENT,) * 8 + (QUOTIENT - 1,) * 2
    source_thresholds = tuple((MAX_INT64 - digit) // 10 for digit in range(10))
    if REMAINDER != 7 or source_thresholds != expected_thresholds:
        raise RuntimeError("MaxInt64 quotient/remainder threshold table changed")

    byte_queries = (
        ("ASCII digit accepted", _byte_model(ord("8"), DIGITS), "SAT"),
        ("letter rejected as digit", _byte_model(ord("A"), DIGITS), "UNSAT"),
        (
            "digit mutant admits letter",
            _byte_model(ord("A"), frozenset({*DIGITS, ord("A")})),
            "SAT",
        ),
        ("outer SP accepted", _byte_model(0x20, OUTER_WS), "SAT"),
        ("outer HT accepted", _byte_model(0x09, OUTER_WS), "SAT"),
        ("vertical tab rejected outside", _byte_model(0x0B, OUTER_WS), "UNSAT"),
        (
            "trim mutant admits vertical tab",
            _byte_model(0x0B, frozenset({*OUTER_WS, 0x0B})),
            "SAT",
        ),
        ("internal whitespace rejected", _byte_model(0x09, DIGITS), "UNSAT"),
        (
            "internal-whitespace mutant",
            _byte_model(0x09, frozenset({*DIGITS, 0x09})),
            "SAT",
        ),
    )
    for label, formula, expected in byte_queries:
        _expect(label, formula, expected)

    full_width_model = _overflow_bitvector_model()
    weakened_full_width_model = _overflow_bitvector_model(weakened_guard=True)
    full_width_dimacs_bytes = len(full_width_model.dimacs().encode())
    if full_width_dimacs_bytes > 64 * 1024:
        raise RuntimeError("full-width miter exceeds the Go bridge's 64 KiB limit")

    arithmetic_queries = (
        ("exact MAX final digit", _overflow_model(QUOTIENT, REMAINDER), "SAT"),
        (
            "MAX+1 final digit rejected",
            _overflow_model(QUOTIENT, REMAINDER + 1),
            "UNSAT",
        ),
        ("above quotient rejected", _overflow_model(QUOTIENT + 1, 0), "UNSAT"),
        (
            "missing final-step guard mutant",
            _overflow_model(QUOTIENT, REMAINDER + 1, guard=False),
            "SAT",
        ),
        (
            "missing quotient guard mutant",
            _overflow_model(QUOTIENT + 1, 0, guard=False),
            "SAT",
        ),
        (
            "30 pairs satisfy guard/math equivalence",
            _overflow_equivalence_model(mismatch=False),
            "SAT",
        ),
        (
            "no guard/math mismatch on 30 pairs",
            _overflow_equivalence_model(mismatch=True),
            "UNSAT",
        ),
        (
            "full-width guard/math mismatch",
            full_width_model,
            "UNSAT",
        ),
        (
            "weakened full-width guard witness",
            weakened_full_width_model,
            "SAT",
        ),
    )
    for label, formula, expected in arithmetic_queries:
        _expect(label, formula, expected)

    print(
        f"Exact-source Go replay passed {replay_count} checks, including 256 octets in single, outer, and interior positions."
    )
    print(
        "The source division threshold matched q for digits 0–7 and q−1 for digits 8–9."
    )
    print(
        "Bounded SAT passed 9 byte-class and 7 boundary/table arithmetic queries plus 2 full-width arithmetic miter queries."
    )
    print(
        "The table miter covers q−1, q, q+1 and ten digits. The full-width miter covers one accumulator update; long-string behavior remains finite execution evidence."
    )
    print(
        "The full-width miter has "
        f"{full_width_model.count} variables, {len(full_width_model.clauses)} clauses, "
        f"and {full_width_dimacs_bytes} DIMACS bytes."
    )


if __name__ == "__main__":
    run()
