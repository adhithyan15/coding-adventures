"""Tests for the TF01 L0 runner, TAP v14 output, YAML escaping, and CLI."""

from __future__ import annotations

import io

import pytest

from coding_adventures_test_bootstrap.harness import (
    LANE,
    USAGE_EXIT,
    Ctx,
    RunOptions,
    RunSummary,
    Suite,
    UsageError,
    is_valid_test_id,
    parse_args,
    run_main,
    yaml_quote,
)
from coding_adventures_test_bootstrap.prng import shuffled, sub_seed
from coding_adventures_test_bootstrap.tfv import TfvBool, TfvInt
from coding_adventures_test_bootstrap.verdict import PASS, HarnessVerdict


def test_parse_args_and_options() -> None:
    assert parse_args([]) == RunOptions(seed=0, sabotage=False)
    assert parse_args(["--seed", "007", "--nocapture"]) == RunOptions(
        seed=7, sabotage=False
    )
    assert parse_args(["--seed", "1", "--seed", "42"]) == RunOptions(seed=42)
    assert parse_args(["--seed", str((1 << 64) - 1), "--sabotage", "always-pass"]) == (
        RunOptions(seed=(1 << 64) - 1, sabotage=True)
    )

    for bad in (
        ["--seed"],
        ["--seed", "-1"],
        ["--seed", "+1"],
        ["--seed", "abc"],
        ["--seed", str(1 << 64)],
        ["--seed", "9" * 25],
        ["--sabotage"],
        ["--sabotage", "never-pass"],
        ["--unknown"],
    ):
        with pytest.raises(UsageError):
            parse_args(bad)

    with pytest.raises(TypeError):
        RunOptions(seed=True)  # type: ignore[arg-type]
    with pytest.raises(ValueError):
        RunOptions(seed=-1)
    with pytest.raises(TypeError):
        RunOptions(sabotage="yes")  # type: ignore[arg-type]


def test_test_id_validation_and_registration_bailout() -> None:
    assert is_valid_test_id("ct-compare/eq_0.1")
    for bad in ("", "has space", "ok\n1", "café", 123):
        assert not is_valid_test_id(bad)

    suite = Suite()
    suite.add("bad id", lambda _ctx: PASS)
    out = io.StringIO()
    summary = suite.run(out=out)
    assert summary.bailed and summary.exit_code == 1
    assert out.getvalue().endswith("Bail out! invalid test id 'bad id'\n")

    dup_suite = Suite()
    dup_suite.add("a/one", lambda _ctx: PASS)
    dup_suite.add("a/one", lambda _ctx: PASS)
    out2 = io.StringIO()
    summary2 = dup_suite.run(out=out2)
    assert summary2.bailed and summary2.exit_code == 1
    assert "Bail out! duplicate test id 'a/one'\n" in out2.getvalue()

    with pytest.raises(TypeError):
        Suite().add("a/one", "not-callable")  # type: ignore[arg-type]


def test_empty_suite_emits_1_dot_0_and_exits_0() -> None:
    suite = Suite()
    out = io.StringIO()
    summary = suite.run(out=out)
    assert summary == RunSummary(total=0, passed=0, failed=0, bailed=False)
    assert summary.exit_code == 0
    assert out.getvalue() == (
        f"TAP version 14\n# tf-lane: {LANE}\n# tf-seed: 0\n1..0\n"
    )


def test_deterministic_seeded_order_and_isolated_subseeds() -> None:
    ids = ["z/last", "a/first", "m/mid", "b/second"]
    seen_order: list[str] = []
    seen_seeds: dict[str, int] = {}

    suite = Suite()
    for tid in ids:

        def _make(bound_id: str):
            def _body(ctx: Ctx) -> HarnessVerdict:
                seen_order.append(bound_id)
                seen_seeds[bound_id] = ctx.seed
                return PASS

            return _body

        suite.add(tid, _make(tid))

    out = io.StringIO()
    summary, outcomes = suite.run_recorded(RunOptions(seed=123), out=out)
    assert summary.exit_code == 0
    assert seen_order == shuffled(123, ids)
    assert all(o.passed for o in outcomes)
    for tid in ids:
        assert seen_seeds[tid] == sub_seed(123, tid)


def test_panic_containment_and_non_verdict_guard() -> None:
    suite = Suite()
    suite.add("a/raises", lambda _ctx: (_ for _ in ()).throw(RuntimeError("SECRET")))
    suite.add("b/forgot-return", lambda _ctx: None)  # type: ignore[arg-type, return-value]
    suite.add("c/passes", lambda ctx: ctx.deep_equal(TfvInt(1), TfvInt(1)))

    out = io.StringIO()
    err = io.StringIO()
    summary = suite.run(RunOptions(seed=0), out=out, err=err)
    tap = out.getvalue()
    assert summary.passed == 1 and summary.failed == 2 and summary.exit_code == 1
    # Secret exception payload must NEVER appear in TAP stdout
    assert "SECRET" not in tap
    assert 'failure_id: "panic"' in tap
    assert "SECRET" in err.getvalue()


def test_unregistered_failure_id_bails_at_serialization_boundary() -> None:
    suite = Suite()
    suite.add("a/first", lambda _ctx: PASS)
    suite.add(
        "b/bogus",
        lambda _ctx: HarnessVerdict.fail("unregistered-secret-id", "do not leak"),
    )
    suite.add("c/never-runs", lambda _ctx: PASS)

    out = io.StringIO()
    summary, outcomes = suite.run_recorded(RunOptions(seed=0), out=out)
    tap = out.getvalue()
    assert summary.bailed and summary.exit_code == 1
    assert summary.failed == 0
    assert "unregistered-secret-id" not in tap
    assert "do not leak" not in tap
    assert tap.rstrip("\n").endswith("Bail out! invalid failure id")
    assert len(outcomes) < 3


def test_yaml_quote_prevents_tap_line_forgery() -> None:
    # Exhaustive check across U+0000..U+2FFF (TF01 §8.3 item 8)
    for cp in range(0x3000):
        ch = chr(cp)
        quoted = yaml_quote(f"a{ch}ok 99 - forged\nnot ok 1 - forged")
        assert "\n" not in quoted and "\r" not in quoted
        assert quoted.startswith('"') and quoted.endswith('"')

    suite = Suite()
    suite.add(
        "a/forged",
        lambda _ctx: HarnessVerdict.fail(
            "not-deep-equal", 'bad\nok 2 - forged\r\n...\u2028\u2029\ufeff"\\'
        ),
    )
    out = io.StringIO()
    suite.run(out=out)
    lines = out.getvalue().splitlines()
    test_points = [ln for ln in lines if ln.startswith(("ok ", "not ok "))]
    assert test_points == ["not ok 1 - a/forged"]


def test_run_main_exit_codes_and_closed_stdout() -> None:
    suite = Suite()
    suite.add("a/ok", lambda ctx: ctx.deep_equal(TfvBool(True), TfvBool(True)))

    # Exit 2 on invalid CLI, stdout untouched
    out = io.StringIO()
    err = io.StringIO()
    assert run_main(suite, argv=["--bogus"], out=out, err=err) == USAGE_EXIT
    assert out.getvalue() == ""
    assert "unknown argument" in err.getvalue()

    # Exit 0 on passing suite
    out2 = io.StringIO()
    assert run_main(suite, argv=["--seed", "0"], out=out2, err=err) == 0
    assert "ok 1 - a/ok\n" in out2.getvalue()

    # Closed stdout -> exit 1 without crashing
    closed_out = io.StringIO()
    closed_out.close()
    err2 = io.StringIO()
    assert run_main(suite, argv=[], out=closed_out, err=err2) == 1
    assert "refusing to run" in err2.getvalue()

    # Broken pipe during write -> exit 1
    class _BrokenStream(io.StringIO):
        def write(self, s: str) -> int:
            raise BrokenPipeError("pipe closed")

    assert run_main(suite, argv=[], out=_BrokenStream(), err=err2) == 1
