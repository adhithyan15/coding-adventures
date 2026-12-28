"""Tests for ``testkit``: raises, approx, parametrize, namespaces, MonkeyPatch."""

# The comparison operators (``==`` / ``!=``) and operand order are exactly what
# ``approx`` is being tested for, so the style rules that would rewrite them
# (SIM300 yoda, SIM201 ``not ==``, E712 ``== True``) are switched off here.
# ruff: noqa: SIM300, SIM201, E712

from __future__ import annotations

import io
import re

import pytest

from coding_adventures_test_bootstrap import (
    Approx,
    MonkeyPatch,
    Suite,
    approx,
    parametrize,
    raises,
    register_namespace,
    sanitize_test_id,
)
from coding_adventures_test_bootstrap.harness import RunOptions
from coding_adventures_test_bootstrap.testkit import ExceptionInfo


def _run(suite: Suite) -> tuple[str, int]:
    out = io.StringIO()
    summary = suite.run(RunOptions(), out=out, err=io.StringIO())
    return out.getvalue(), summary.failed


# ---------------------------------------------------------------------------
# raises
# ---------------------------------------------------------------------------


def test_raises_passes_and_exposes_exception_info() -> None:
    with raises(ValueError) as info:
        raise ValueError("boom")
    assert info.type is ValueError
    assert isinstance(info.value, ValueError)
    assert str(info) == "boom"
    assert "ValueError" in repr(info)


def test_raises_accepts_a_tuple_and_subclasses() -> None:
    with raises((KeyError, IndexError)):
        raise IndexError("x")
    with raises(LookupError):
        raise KeyError("x")


def test_raises_fails_when_nothing_is_raised() -> None:
    with pytest.raises(AssertionError, match="DID NOT RAISE"), raises(ValueError):
        pass


def test_raises_lets_a_different_exception_propagate() -> None:
    with pytest.raises(KeyError), raises(ValueError):
        raise KeyError("other")


def test_raises_str_match_is_a_substring_and_compiled_match_is_a_regex() -> None:
    with raises(ValueError, match="bad 42"):
        raise ValueError("this is bad 42 indeed")
    with raises(ValueError, match=re.compile(r"bad \d+")):
        raise ValueError("this is bad 42 indeed")
    with raises(ValueError, match=re.compile("BAD", re.IGNORECASE)):
        raise ValueError("bad")
    # a str is NOT a regex: metacharacters are literal text
    with pytest.raises(AssertionError, match="did not match"), raises(
        ValueError, match=r"bad \d+"
    ):
        raise ValueError("bad 42")


def test_raises_match_failure_is_an_assertion() -> None:
    with (
        pytest.raises(AssertionError, match="did not match"),
        raises(ValueError, match="needle"),
    ):
        raise ValueError("haystack")


def test_raises_rejects_unsearchable_match() -> None:
    with pytest.raises(TypeError, match="substring or a compiled pattern"):
        raises(ValueError, match=42)  # type: ignore[arg-type]


def test_approx_rejects_runaway_nesting() -> None:
    deep: list[object] = []
    node = deep
    for _ in range(40):
        inner: list[object] = []
        node.append(inner)
        node = inner
    with pytest.raises(ValueError, match="nests deeper"):
        assert deep == approx(deep)


def test_raises_rejects_non_exception_arguments() -> None:
    with pytest.raises(TypeError):
        raises(int)  # type: ignore[arg-type]
    with pytest.raises(TypeError):
        raises(())


def test_exception_info_is_empty_before_use() -> None:
    info = ExceptionInfo()
    assert info.type is None and info.value is None


# ---------------------------------------------------------------------------
# approx
# ---------------------------------------------------------------------------


def test_approx_scalars() -> None:
    assert 0.1 + 0.2 == approx(0.3)
    assert 1.0 != approx(1.1)
    assert 1.0 != approx(1.1) and not (1.0 == approx(1.1))
    assert 100 == approx(100.00001, rel=1e-6)
    assert 0.0 == approx(1e-13)  # absolute tolerance near zero
    assert 0.0 != approx(1e-6)


def test_approx_nan_and_infinity() -> None:
    nan = float("nan")
    inf = float("inf")
    assert nan != approx(nan)
    assert inf == approx(inf)
    assert -inf != approx(inf)
    assert inf != approx(1e308)
    assert 1e308 != approx(inf)


def test_approx_booleans_and_non_numbers_are_strict() -> None:
    assert True == approx(True)  # noqa: E712
    assert 1 != approx(True)
    assert True != approx(1)
    assert "a" != approx(1.0)
    assert 1.0 != approx("a")


def test_approx_sequences_and_mappings() -> None:
    assert [0.1 + 0.2, 1.0] == approx([0.3, 1.0])
    assert (1.0, 2.0) == approx([1.0, 2.0])
    assert [1.0] != approx([1.0, 2.0])
    assert [1.0, 2.5] != approx([1.0, 2.0])
    assert "ab" != approx(["a", "b"])
    assert {"x": 0.1 + 0.2} == approx({"x": 0.3})
    assert {"x": 1.0} != approx({"y": 1.0})
    assert {"x": 1.0} != approx({"x": 2.0})
    assert [1.0] != approx({"x": 1.0})
    assert 1.0 != approx([1.0])


def test_approx_validates_and_reprs() -> None:
    with pytest.raises(ValueError):
        approx(1.0, rel=-1)
    with pytest.raises(ValueError):
        approx(1.0, abs=-1)
    assert "approx(1.0" in repr(approx(1.0))
    assert isinstance(approx(1.0), Approx)
    with pytest.raises(TypeError):
        hash(approx(1.0))


# ---------------------------------------------------------------------------
# sanitize_test_id / parametrize
# ---------------------------------------------------------------------------


def test_sanitize_test_id() -> None:
    assert sanitize_test_id("a b/c-d.e_f") == "a_b/c-d.e_f"
    assert sanitize_test_id("") == "_"
    assert sanitize_test_id("ü") == "_"


def test_parametrize_registers_one_test_per_case_and_unpacks_tuples() -> None:
    seen: list[tuple[int, int]] = []

    def body(a: int, b: int) -> None:
        seen.append((a, b))
        assert a + 1 == b

    suite = Suite()
    count = parametrize(suite, "p", [(1, 2), (2, 3)], body)
    out, failed = _run(suite)
    assert count == 2 and failed == 0
    assert sorted(seen) == [(1, 2), (2, 3)]
    assert "1..2" in out


def test_parametrize_single_values_and_failures_are_reported() -> None:
    def body(value: int) -> None:
        assert value < 3, f"{value} too big"

    suite = Suite()
    parametrize(suite, "p", [1, 2, 3], body)
    out, failed = _run(suite)
    assert failed == 1
    assert "3 too big" in out


def test_parametrize_ids_and_duplicates() -> None:
    suite = Suite()
    parametrize(suite, "p", ["x", "x"], lambda s: None, ids=["same", "same"])
    out, failed = _run(suite)
    assert failed == 0
    assert "p/same" in out and "p/same.1" in out


def test_parametrize_id_count_mismatch() -> None:
    with pytest.raises(ValueError):
        parametrize(Suite(), "p", [1, 2], lambda v: None, ids=["only-one"])


def test_parametrize_default_ids_survive_odd_reprs() -> None:
    suite = Suite()
    parametrize(suite, "p", ["a b", "ü", ("t", "u")], lambda *a: None)
    _, failed = _run(suite)
    assert failed == 0


# ---------------------------------------------------------------------------
# register_namespace
# ---------------------------------------------------------------------------


def test_register_namespace_functions_and_classes_with_hooks() -> None:
    log: list[str] = []

    def test_plain() -> None:
        log.append("plain")

    def helper() -> None:  # not collected
        raise AssertionError("must not run")

    class TestBox:
        def setup_method(self, method: object) -> None:
            self.items: list[int] = []
            log.append("setup")

        def teardown_method(self, method: object) -> None:
            log.append("teardown")

        def test_one(self) -> None:
            self.items.append(1)
            assert self.items == [1]

        def test_two(self) -> None:
            assert self.items == []  # fresh instance every test

        def not_a_test(self) -> None:
            raise AssertionError("must not run")

    class Helper:  # not a Test* class
        def test_ignored(self) -> None:
            raise AssertionError("must not run")

    suite = Suite()
    count = register_namespace(
        suite,
        "ns",
        {
            "test_plain": test_plain,
            "helper": helper,
            "TestBox": TestBox,
            "Helper": Helper,
        },
    )
    out, failed = _run(suite)
    assert count == 3 and failed == 0
    assert log.count("setup") == 2 and log.count("teardown") == 2
    assert "ns/TestBox/test_one" in out


def test_register_namespace_hooks_may_omit_the_method_argument() -> None:
    log: list[str] = []

    class TestBare:
        def setup_method(self) -> None:
            log.append("setup")

        def teardown_method(self) -> None:
            log.append("teardown")

        def test_x(self) -> None:
            log.append("body")

    suite = Suite()
    register_namespace(suite, "ns", {"TestBare": TestBare})
    _, failed = _run(suite)
    assert failed == 0 and log == ["setup", "body", "teardown"]


def test_register_namespace_hooks_receive_the_method_when_they_accept_it() -> None:
    names: list[str] = []

    class TestNamed:
        def setup_method(self, method: object) -> None:
            names.append(method.__name__)  # type: ignore[attr-defined]

        def test_named(self) -> None:
            pass

    suite = Suite()
    register_namespace(suite, "ns", {"TestNamed": TestNamed})
    _run(suite)
    assert names == ["test_named"]


def test_register_namespace_teardown_runs_after_failure() -> None:
    log: list[str] = []

    class TestBad:
        def teardown_method(self, method: object) -> None:
            log.append("teardown")

        def test_fails(self) -> None:
            raise AssertionError("nope")

    suite = Suite()
    register_namespace(suite, "ns", {"TestBad": TestBad})
    _, failed = _run(suite)
    assert failed == 1 and log == ["teardown"]


def test_register_namespace_rejects_fixture_style_tests() -> None:
    def test_needs_fixture(tmp_path: object) -> None:
        pass

    with pytest.raises(TypeError, match="fixtures"):
        register_namespace(Suite(), "ns", {"test_needs_fixture": test_needs_fixture})

    class TestNeedy:
        def test_x(self, capsys: object) -> None:
            pass

    with pytest.raises(TypeError, match="fixtures"):
        register_namespace(Suite(), "ns", {"TestNeedy": TestNeedy})


def test_register_namespace_empty_assertion_message() -> None:
    def test_blank() -> None:
        raise AssertionError

    suite = Suite()
    register_namespace(suite, "ns", {"test_blank": test_blank})
    out, failed = _run(suite)
    assert failed == 1 and "assertion failed" in out


# ---------------------------------------------------------------------------
# MonkeyPatch
# ---------------------------------------------------------------------------


class _Target:
    value = 1


def test_monkeypatch_setattr_restores_existing_and_removes_new() -> None:
    target = _Target()
    mp = MonkeyPatch()
    mp.setattr(target, "value", 2)
    mp.setattr(target, "extra", 3, raising=False)
    assert target.value == 2 and target.extra == 3  # type: ignore[attr-defined]
    mp.undo()
    assert target.value == 1 and not hasattr(target, "extra")
    mp.undo()  # idempotent


def test_monkeypatch_setattr_missing_attribute_raises() -> None:
    mp = MonkeyPatch()
    with pytest.raises(AttributeError):
        mp.setattr(_Target(), "absent", 1)


def test_monkeypatch_delattr() -> None:
    target = _Target()
    target.thing = "x"  # type: ignore[attr-defined]
    with MonkeyPatch() as mp:
        mp.delattr(target, "thing")
        assert not hasattr(target, "thing")
        mp.delattr(target, "never-there", raising=False)
        with pytest.raises(AttributeError):
            mp.delattr(target, "never-there")
    assert target.thing == "x"  # type: ignore[attr-defined]


def test_monkeypatch_items() -> None:
    mapping = {"a": 1}
    with MonkeyPatch() as mp:
        mp.setitem(mapping, "a", 2)
        mp.setitem(mapping, "b", 3)
        mp.delitem(mapping, "a")
        assert mapping == {"b": 3}
        mp.delitem(mapping, "zzz", raising=False)
        with pytest.raises(KeyError):
            mp.delitem(mapping, "zzz")
    assert mapping == {"a": 1}


def test_monkeypatch_undo_is_reverse_order() -> None:
    target = _Target()
    mp = MonkeyPatch()
    mp.setattr(target, "value", 2)
    mp.setattr(target, "value", 3)
    mp.undo()
    assert target.value == 1
