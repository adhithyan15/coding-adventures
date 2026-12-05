"""Tests for the pure L0 verdict core, closed failure vocabulary, and L1 assertions."""

from __future__ import annotations

import math

import pytest

from coding_adventures_test_bootstrap.assertions import (
    assert_deep_equal,
    assert_error_is,
    expect,
)
from coding_adventures_test_bootstrap.tfv import (
    TFV_NULL,
    TfvBool,
    TfvBytes,
    TfvF64,
    TfvInt,
    TfvList,
    TfvMap,
    TfvText,
)
from coding_adventures_test_bootstrap.verdict import (
    L0_FAILURE_IDS,
    PASS,
    REGISTERED_FAILURE_IDS,
    HarnessVerdict,
    deep_equal,
    error_is,
    fail_verdict,
    is_registered_failure_id,
)


def test_harness_verdict_invariants() -> None:
    assert PASS.passed
    assert not PASS.failed
    assert HarnessVerdict.pass_() == PASS
    v = fail_verdict("panic", "boom")
    assert v.failed and v.failure_id == "panic" and v.message == "boom"

    with pytest.raises(ValueError):
        HarnessVerdict(passed=True, failure_id="panic")
    with pytest.raises(ValueError):
        HarnessVerdict(passed=True, message="stray")
    with pytest.raises(ValueError):
        HarnessVerdict(passed=False, failure_id=None)


def test_deep_equal_uses_tfv_notation_and_tf01_semantics() -> None:
    assert deep_equal(TfvInt(5), TfvInt(5)) == PASS
    v = deep_equal(TfvBool(False), TfvBool(True))
    assert v == HarnessVerdict.fail("not-deep-equal", "expected T, got F")

    # All NaN payloads compare equal
    nan1 = TfvF64(0x7FF8_0000_0000_0000)
    nan2 = TfvF64(0x7FF0_0000_0000_0001)
    assert deep_equal(nan1, nan2) == PASS

    # -0.0 does NOT equal +0.0
    neg_zero = TfvF64(0x8000_0000_0000_0000)
    pos_zero = TfvF64(0x0000_0000_0000_0000)
    assert deep_equal(neg_zero, pos_zero).failure_id == "not-deep-equal"

    # Bytes vs text, int vs f64, bool vs int
    assert deep_equal(TfvBytes(b"a"), TfvText("a")).failed
    assert deep_equal(TfvInt(1), TfvF64.from_float(1.0)).failed
    assert deep_equal(TfvBool(True), TfvInt(1)).failed

    # Order-independent map equality with list keys
    m1 = TfvMap(
        [
            (TfvList([TfvInt(1)]), TfvText("one")),
            (TfvInt(2), TFV_NULL),
        ]
    )
    m2 = TfvMap(
        [
            (TfvInt(2), TFV_NULL),
            (TfvList([TfvInt(1)]), TfvText("one")),
        ]
    )
    assert deep_equal(m1, m2) == PASS


def test_error_is_exact_semantics() -> None:
    assert error_is("ERR_A", "ERR_A") == PASS
    assert error_is("", "") == PASS

    no_err = error_is(None, "ERR_A")
    assert no_err == HarnessVerdict.fail(
        "no-error", 'expected error "ERR_A", none raised'
    )
    assert error_is(None, "").failure_id == "no-error"

    wrong = error_is("ERR_B", "ERR_A")
    assert wrong == HarnessVerdict.fail(
        "wrong-error", 'expected error "ERR_A", got "ERR_B"'
    )
    # No trimming or case folding
    assert error_is("ERR_A ", "ERR_A").failure_id == "wrong-error"
    assert error_is("err_a", "ERR_A").failure_id == "wrong-error"


def test_registered_failure_ids_closed_vocabulary() -> None:
    assert len(L0_FAILURE_IDS) == 6
    assert len(REGISTERED_FAILURE_IDS) == 15
    for fid in REGISTERED_FAILURE_IDS:
        assert is_registered_failure_id(fid)
    for bad in ("", "unknown", "PANIC", "panic ", "p\u0430nic", None, 42):
        assert not is_registered_failure_id(bad)


def test_assertions_and_expect_matchers() -> None:
    assert_deep_equal({"a": [1, 2]}, {"a": [1, 2]})
    with pytest.raises(AssertionError, match="not-deep-equal"):
        assert_deep_equal(1, True)

    assert_error_is("E1", "E1")
    with pytest.raises(AssertionError, match="no-error"):
        assert_error_is(None, "E1")
    with pytest.raises(AssertionError, match="wrong-error"):
        assert_error_is("E2", "E1")

    expect(42).to_be(42)
    expect(42).not_.to_be(43)
    expect(math.nan).to_be(float("nan"))
    expect(-0.0).not_.to_be(0.0)
    expect(True).not_.to_be(1)
    expect([1, {"k": "v"}]).to_equal([1, {"k": "v"}])
    expect(0.0).not_.to_equal(-0.0)
    expect(None).to_be_none()
    expect(True).to_be_true()
    expect(False).to_be_false()
    expect(10).to_be_greater_than(5)
    expect(3).to_be_less_than(5)
    expect("hello world").to_contain("world")
    expect([1, 2, 3]).to_have_length(3)
    expect(123).not_.to_contain(1)

    with pytest.raises(AssertionError):
        expect(1).to_be(2)
    with pytest.raises(AssertionError):
        expect(1).not_.to_be(1)

    def _boom() -> None:
        raise ValueError("bad input")

    expect(_boom).to_raise(ValueError, match_text="bad")
    expect(lambda: 1).not_.to_raise(ValueError)
    with pytest.raises(AssertionError):
        expect(lambda: 1).to_raise(ValueError)
    with pytest.raises(TypeError):
        expect(123).to_raise(ValueError)
