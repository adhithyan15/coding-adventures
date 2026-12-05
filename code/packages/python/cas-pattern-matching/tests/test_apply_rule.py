"""apply_rule — single-shot rule application at the root."""

from __future__ import annotations

from _harness import assert_raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main
from symbolic_ir import ADD, MUL, POW, IRApply, IRInteger, IRSymbol

from cas_pattern_matching import Blank, Pattern, Rule, apply_rule


def test_rule_fires_and_substitutes() -> None:
    """``Pow(x_, 0) -> 1`` fires on ``Pow(z, 0)``."""
    rule = Rule(
        IRApply(POW, (Pattern("x", Blank()), IRInteger(0))),
        IRInteger(1),
    )
    assert apply_rule(rule, IRApply(POW, (IRSymbol("z"), IRInteger(0)))) == IRInteger(1)


def test_rule_returns_none_on_no_match() -> None:
    rule = Rule(
        IRApply(POW, (Pattern("x", Blank()), IRInteger(0))),
        IRInteger(1),
    )
    # No Pow at the root.
    assert apply_rule(rule, IRSymbol("y")) is None


def test_rule_substitutes_captured_pattern_in_rhs() -> None:
    """``Add(x_, x_) -> 2*x_`` substitutes the captured x into the RHS."""
    x = Pattern("x", Blank())
    rule = Rule(
        IRApply(ADD, (x, x)),
        IRApply(MUL, (IRInteger(2), x)),
    )
    target = IRApply(ADD, (IRSymbol("a"), IRSymbol("a")))
    expected = IRApply(MUL, (IRInteger(2), IRSymbol("a")))
    assert apply_rule(rule, target) == expected


def test_apply_rule_rejects_non_rule() -> None:
    assert_raises(
        ValueError, lambda: apply_rule(IRApply(ADD, (IRInteger(1),)), IRInteger(1))
    )


def register_tests(suite: Suite) -> None:
    """Register all apply_rule tests into ``suite``."""
    register_module_tests(suite, "apply_rule", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
