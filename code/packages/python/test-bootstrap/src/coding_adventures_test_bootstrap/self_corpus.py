"""Self-corpus evaluator and suite builder for ``test-bootstrap-v1`` (TF01 §4, §6).

This module is pure and capability-free: callers in ``tests/`` read the
committed fixture ``code/specs/fixtures/test-bootstrap-v1/cases.tfv`` and pass
its text or parsed ``TfvRecord`` sequence here.

Every record becomes one L0 test in a ``Suite``:

* ``deep_equal`` / ``error_is`` run through ``Ctx`` so ``--sabotage always-pass``
  interposes and forces every expected-fail case to report ``not ok``.
* ``failure_id_valid``, ``splitmix64``, ``fnv1a64``, ``shuffle``, ``sub_seed``,
  and ``tfv_reject`` run directly against ``verdict``, ``prng``, and
  ``tfv.parse_tfv_file``.
"""

from __future__ import annotations

import io
from collections.abc import Callable, Sequence
from dataclasses import dataclass

from coding_adventures_test_bootstrap.harness import (
    Ctx,
    RunOptions,
    RunSummary,
    Suite,
    TestOutcome,
)
from coding_adventures_test_bootstrap.prng import (
    SplitMix64,
    fnv1a64,
    shuffled,
    sub_seed,
)
from coding_adventures_test_bootstrap.tfv import (
    TfvBool,
    TfvBytes,
    TfvError,
    TfvInt,
    TfvList,
    TfvNull,
    TfvRecord,
    TfvText,
    TfvValue,
    parse_tfv_file,
)
from coding_adventures_test_bootstrap.verdict import (
    L0_FAILURE_IDS,
    PASS,
    HarnessVerdict,
    is_registered_failure_id,
)

TEST_BOOTSTRAP_V1_CASE_COUNT = 85

_MASK64 = 0xFFFF_FFFF_FFFF_FFFF

SHAPES: dict[str, frozenset[str]] = {
    "deep_equal": frozenset({"op", "actual", "expected", "verdict"}),
    "error_is": frozenset({"op", "raised", "expected", "verdict"}),
    "failure_id_valid": frozenset({"op", "input", "valid"}),
    "splitmix64": frozenset({"op", "seed", "outputs"}),
    "fnv1a64": frozenset({"op", "input", "hash"}),
    "shuffle": frozenset({"op", "seed", "ids", "order"}),
    "sub_seed": frozenset({"op", "seed", "test_id", "sub_seed"}),
    "tfv_reject": frozenset({"op", "text"}),
}


class _CorpusMalformedError(ValueError):
    """Raised when a self-corpus record violates the closed op/field contract."""


def _field(record: TfvRecord, name: str) -> TfvValue:
    val = record.field(name)
    if val is None:
        raise _CorpusMalformedError(f"missing field {name!r}")
    return val


def _text(record: TfvRecord, name: str) -> str:
    val = _field(record, name)
    if not isinstance(val, TfvText):
        raise _CorpusMalformedError(f"{name} must be text, got {val.kind}")
    return val.value


def _bool(record: TfvRecord, name: str) -> bool:
    val = _field(record, name)
    if not isinstance(val, TfvBool):
        raise _CorpusMalformedError(f"{name} must be bool, got {val.kind}")
    return val.value


def _u64(record: TfvRecord, name: str) -> int:
    val = _field(record, name)
    if not isinstance(val, TfvInt) or not (0 <= val.value <= _MASK64):
        raise _CorpusMalformedError(f"{name} must be a u64 integer")
    return val.value


def _bytes(record: TfvRecord, name: str) -> bytes:
    val = _field(record, name)
    if not isinstance(val, TfvBytes):
        raise _CorpusMalformedError(f"{name} must be bytes, got {val.kind}")
    return val.value


def _list(record: TfvRecord, name: str) -> tuple[TfvValue, ...]:
    val = _field(record, name)
    if not isinstance(val, TfvList):
        raise _CorpusMalformedError(f"{name} must be a list, got {val.kind}")
    return val.items


def _u64_list(record: TfvRecord, name: str) -> list[int]:
    out: list[int] = []
    for item in _list(record, name):
        if not isinstance(item, TfvInt) or not (0 <= item.value <= _MASK64):
            raise _CorpusMalformedError(f"{name} items must be u64 integers")
        out.append(item.value)
    return out


def _text_list(record: TfvRecord, name: str) -> list[str]:
    out: list[str] = []
    for item in _list(record, name):
        if not isinstance(item, TfvText):
            raise _CorpusMalformedError(f"{name} items must be text")
        out.append(item.value)
    return out


def _agree(ok: bool, detail: Callable[[], str]) -> HarnessVerdict:
    if ok:
        return PASS
    return HarnessVerdict.fail(
        "corpus-mismatch", f"disagrees with the corpus: {detail()}"
    )


def _expect_verdict(record: TfvRecord, got: HarnessVerdict) -> HarnessVerdict:
    want = _text(record, "verdict")
    if want == "pass":
        matches = got.passed
    elif want == "fail":
        expected_fid = _text(record, "failure_id")
        matches = got.failed and got.failure_id == expected_fid
    else:
        raise _CorpusMalformedError(f"verdict must be 'pass' or 'fail', got {want!r}")

    def _describe() -> str:
        said = "pass" if got.passed else f"fail ({got.failure_id}: {got.message})"
        return f"corpus expects {want}, core said {said}"

    return _agree(matches, _describe)


def _validate_record_shape(record: TfvRecord, op: str) -> None:
    if op not in SHAPES:
        raise _CorpusMalformedError(f"unknown op {op!r}")
    expected_keys = set(SHAPES[op])
    if op in ("deep_equal", "error_is"):
        verdict_val = record.field("verdict")
        if isinstance(verdict_val, TfvText) and verdict_val.value == "fail":
            expected_keys.add("failure_id")
    actual_keys = {k for k, _ in record.fields}
    if actual_keys != expected_keys:
        raise _CorpusMalformedError(
            f"fields {sorted(actual_keys)} != expected {sorted(expected_keys)}"
        )


def check_self_corpus_record(ctx: Ctx, record: TfvRecord) -> HarnessVerdict:
    """Evaluate a single ``test-bootstrap-v1`` record against this harness."""
    op = _text(record, "op")
    _validate_record_shape(record, op)

    if op == "deep_equal":
        got = ctx.deep_equal(_field(record, "actual"), _field(record, "expected"))
        return _expect_verdict(record, got)

    if op == "error_is":
        raised_val = _field(record, "raised")
        if isinstance(raised_val, TfvNull):
            raised: str | None = None
        elif isinstance(raised_val, TfvText):
            raised = raised_val.value
        else:
            raise _CorpusMalformedError("raised must be null or text")
        got = ctx.error_is(raised, _text(record, "expected"))
        return _expect_verdict(record, got)

    if op == "failure_id_valid":
        candidate = _text(record, "input")
        want_valid = _bool(record, "valid")
        got_valid = is_registered_failure_id(candidate)
        return _agree(
            got_valid == want_valid,
            lambda: f"failure_id {candidate!r} valid={got_valid}, want {want_valid}",
        )

    if op == "splitmix64":
        seed = _u64(record, "seed")
        want_outputs = _u64_list(record, "outputs")
        rng = SplitMix64(seed)
        got_outputs = [rng.next_u64() for _ in want_outputs]
        return _agree(
            got_outputs == want_outputs,
            lambda: f"splitmix64({seed}) mismatch",
        )

    if op == "fnv1a64":
        data = _bytes(record, "input")
        want_hash = _u64(record, "hash")
        got_hash = fnv1a64(data)
        return _agree(
            got_hash == want_hash,
            lambda: f"fnv1a64 got {got_hash:#x}, expected {want_hash:#x}",
        )

    if op == "shuffle":
        seed = _u64(record, "seed")
        ids_in = _text_list(record, "ids")
        want_order = _text_list(record, "order")
        got_order = shuffled(seed, ids_in)
        return _agree(
            got_order == want_order,
            lambda: f"shuffle order {got_order!r} != {want_order!r}",
        )

    if op == "sub_seed":
        seed = _u64(record, "seed")
        test_id = _text(record, "test_id")
        want_sub = _u64(record, "sub_seed")
        got_sub = sub_seed(seed, test_id)
        return _agree(
            got_sub == want_sub,
            lambda: f"sub_seed got {got_sub}, expected {want_sub}",
        )

    if op == "tfv_reject":
        text = _text(record, "text")
        try:
            parse_tfv_file(text)
        except TfvError:
            return PASS
        return HarnessVerdict.fail(
            "corpus-mismatch",
            "the strict parser accepted a text it must reject",
        )

    raise _CorpusMalformedError(f"unknown op {op!r}")  # pragma: no cover


def build_self_corpus_suite(records: Sequence[TfvRecord]) -> Suite:
    """Build an executable ``Suite`` with one test per ``test-bootstrap-v1`` record."""
    suite = Suite()
    for rec in records:

        def _make_body(bound: TfvRecord) -> Callable[[Ctx], HarnessVerdict]:
            def _run(ctx: Ctx) -> HarnessVerdict:
                try:
                    return check_self_corpus_record(ctx, bound)
                except _CorpusMalformedError as err:
                    return HarnessVerdict.fail("corpus-malformed", str(err))

            return _run

        suite.add(rec.id, _make_body(rec))
    return suite


@dataclass(frozen=True)
class SelfCorpusReport:
    """Complete result of replaying ``cases.tfv`` in memory."""

    evaluated: int
    summary: RunSummary
    outcomes: tuple[TestOutcome, ...]
    tap_output: str
    problems: tuple[str, ...]


def evaluate_self_corpus(
    tfv_text: str,
    seed: int = 0,
    sabotage: bool = False,
    expected_cases: int | None = TEST_BOOTSTRAP_V1_CASE_COUNT,
) -> SelfCorpusReport:
    """Parse ``tfv_text``, enforce completeness, and execute all corpus records."""
    problems: list[str] = []
    records = parse_tfv_file(tfv_text)

    if expected_cases is not None and len(records) != expected_cases:
        problems.append(
            f"test-bootstrap-v1: expected {expected_cases} cases, got {len(records)}"
        )

    ops_seen: set[str] = set()
    registered_seen: set[str] = set()
    rejected_id_seen = False
    for rec in records:
        op_val = rec.field("op")
        if isinstance(op_val, TfvText):
            ops_seen.add(op_val.value)
            if op_val.value == "failure_id_valid":
                inp = rec.field("input")
                valid = rec.field("valid")
                if isinstance(inp, TfvText) and isinstance(valid, TfvBool):
                    if valid.value:
                        registered_seen.add(inp.value)
                    else:
                        rejected_id_seen = True

    if expected_cases is not None:
        missing_ops = sorted(set(SHAPES) - ops_seen)
        if missing_ops:
            problems.append(f"ops never exercised: {missing_ops}")
        missing_fids = sorted(L0_FAILURE_IDS - registered_seen)
        if missing_fids:
            problems.append(f"registered L0 failure ids missing: {missing_fids}")
        if not rejected_id_seen:
            problems.append("failure_id_valid: no unregistered-id rejection case")

    suite = build_self_corpus_suite(records)
    buf = io.StringIO()
    err_buf = io.StringIO()
    summary, outcomes = suite.run_recorded(
        options=RunOptions(seed=seed, sabotage=sabotage),
        out=buf,
        err=err_buf,
    )
    for outcome in outcomes:
        if outcome.verdict.failed:
            problems.append(
                f"{outcome.id}: {outcome.verdict.failure_id} "
                f"({outcome.verdict.message})"
            )
    if summary.bailed:
        problems.append("self-corpus suite bailed out")

    return SelfCorpusReport(
        evaluated=len(records),
        summary=summary,
        outcomes=tuple(outcomes),
        tap_output=buf.getvalue(),
        problems=tuple(problems),
    )
