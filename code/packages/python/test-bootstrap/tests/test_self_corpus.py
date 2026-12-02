"""TF01 Level 0 self-corpus replay and negative controls (TF01 §4, §6, §8.4)."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

from coding_adventures_test_bootstrap.self_corpus import (
    SHAPES,
    TEST_BOOTSTRAP_V1_CASE_COUNT,
    build_self_corpus_suite,
    evaluate_self_corpus,
)
from coding_adventures_test_bootstrap.tfv import (
    TFV_NULL,
    TfvBool,
    TfvBytes,
    TfvF64,
    TfvInt,
    TfvList,
    TfvRecord,
    TfvText,
    encode_tfv_file,
    parse_tfv_file,
)


def _repo_root() -> Path:
    for parent in Path(__file__).resolve().parents:
        if (parent / "code/specs/fixtures/test-bootstrap-v1/cases.tfv").is_file():
            return parent
    raise AssertionError("repository root with test-bootstrap-v1 fixture not found")


REPO_ROOT = _repo_root()
TFV_FIXTURE = REPO_ROOT / "code/specs/fixtures/test-bootstrap-v1/cases.tfv"
JSON_FIXTURE = REPO_ROOT / "code/specs/fixtures/test-bootstrap-v1/cases.json"
RUNNER_SCRIPT = Path(__file__).resolve().parent / "self_corpus_runner.py"
NEGCTL_SCRIPT = REPO_ROOT / "code/scripts/warrant_negctl.py"

TFV_TEXT = TFV_FIXTURE.read_text(encoding="utf-8")
RECORDS = parse_tfv_file(TFV_TEXT)
JSON_DOC = json.loads(JSON_FIXTURE.read_text(encoding="utf-8"))


def test_committed_corpus_has_all_85_cases_and_canonical_encoding() -> None:
    assert JSON_DOC["schema_version"] == 1
    assert len(JSON_DOC["cases"]) == TEST_BOOTSTRAP_V1_CASE_COUNT == len(RECORDS)
    assert encode_tfv_file(RECORDS) == TFV_TEXT
    assert {r.field("op").value for r in RECORDS} == set(SHAPES)  # type: ignore[union-attr]


def test_self_corpus_replays_every_case_and_passes() -> None:
    report = evaluate_self_corpus(TFV_TEXT)
    assert report.problems == ()
    assert report.evaluated == TEST_BOOTSTRAP_V1_CASE_COUNT
    assert report.summary.total == TEST_BOOTSTRAP_V1_CASE_COUNT
    assert report.summary.passed == TEST_BOOTSTRAP_V1_CASE_COUNT
    assert report.summary.failed == 0
    assert not report.summary.bailed
    assert report.summary.exit_code == 0
    assert "TAP version 14\n" in report.tap_output
    assert "# tf-lane: python\n" in report.tap_output
    assert f"1..{TEST_BOOTSTRAP_V1_CASE_COUNT}\n" in report.tap_output


def test_self_corpus_sabotage_fails_exact_expected_fail_cases() -> None:
    """TF01 §8.4: under sabotage, only fail cases of deep_equal/error_is fail."""
    expected_sabotage_failures = {
        c["id"]
        for c in JSON_DOC["cases"]
        if c["op"] in ("deep_equal", "error_is") and c["verdict"] == "fail"
    }
    assert len(expected_sabotage_failures) > 0

    report = evaluate_self_corpus(TFV_TEXT, seed=42, sabotage=True)
    assert report.summary.exit_code == 1
    assert not report.summary.bailed
    actual_failed = {o.id for o in report.outcomes if not o.passed}
    assert actual_failed == expected_sabotage_failures
    for outcome in report.outcomes:
        if outcome.id in expected_sabotage_failures:
            assert outcome.verdict.failure_id == "corpus-mismatch"
    assert report.tap_output.count("\nnot ok ") == len(expected_sabotage_failures)


def test_self_corpus_detects_truncation_and_missing_ops() -> None:
    truncated = encode_tfv_file(RECORDS[:84])
    report = evaluate_self_corpus(truncated)
    assert any("expected 85 cases, got 84" in p for p in report.problems)

    # Drop all shuffle cases -> detected as missing op even with expected_cases=85
    no_shuffle = [r for r in RECORDS if r.field("op") != TfvText("shuffle")]
    report2 = evaluate_self_corpus(encode_tfv_file(no_shuffle))
    assert any("ops never exercised" in p for p in report2.problems)

    # Drop one registered L0 failure id case
    no_panic_fid = [
        r for r in RECORDS if r.id != "failure_id/registered-panic"
    ]
    report3 = evaluate_self_corpus(encode_tfv_file(no_panic_fid))
    assert any("registered L0 failure ids missing" in p for p in report3.problems)

    # Drop all unregistered failure_id rejections
    only_valid_fid = [
        r
        for r in RECORDS
        if not (
            r.field("op") == TfvText("failure_id_valid")
            and r.field("valid") == TfvBool(False)
        )
    ]
    report4 = evaluate_self_corpus(encode_tfv_file(only_valid_fid))
    assert any("no unregistered-id rejection" in p for p in report4.problems)


def test_self_corpus_negative_controls_for_corrupted_expectations() -> None:
    """Every op detects corrupted expectations and malformed records loudly."""
    corrupted_records = [
        TfvRecord(
            "bad/deep-equal",
            (
                ("op", TfvText("deep_equal")),
                ("actual", TfvInt(1)),
                ("expected", TfvInt(2)),
                ("verdict", TfvText("pass")),
            ),
        ),
        TfvRecord(
            "bad/error-is",
            (
                ("op", TfvText("error_is")),
                ("raised", TFV_NULL),
                ("expected", TfvText("ERR")),
                ("verdict", TfvText("pass")),
            ),
        ),
        TfvRecord(
            "bad/failure-id",
            (
                ("op", TfvText("failure_id_valid")),
                ("input", TfvText("panic")),
                ("valid", TfvBool(False)),
            ),
        ),
        TfvRecord(
            "bad/splitmix",
            (
                ("op", TfvText("splitmix64")),
                ("seed", TfvInt(0)),
                ("outputs", TfvList([TfvInt(0)])),
            ),
        ),
        TfvRecord(
            "bad/fnv1a",
            (
                ("op", TfvText("fnv1a64")),
                ("input", TfvBytes(b"")),
                ("hash", TfvInt(0)),
            ),
        ),
        TfvRecord(
            "bad/shuffle",
            (
                ("op", TfvText("shuffle")),
                ("seed", TfvInt(0)),
                ("ids", TfvList([TfvText("a"), TfvText("b")])),
                ("order", TfvList([TfvText("z"), TfvText("a")])),
            ),
        ),
        TfvRecord(
            "bad/sub-seed",
            (
                ("op", TfvText("sub_seed")),
                ("seed", TfvInt(0)),
                ("test_id", TfvText("a")),
                ("sub_seed", TfvInt(0)),
            ),
        ),
        TfvRecord(
            "bad/tfv-reject",
            (
                ("op", TfvText("tfv_reject")),
                ("text", TfvText("tfv 1\n")),
            ),
        ),
    ]
    for rec in corrupted_records:
        rep = evaluate_self_corpus(encode_tfv_file([rec]), expected_cases=None)
        assert rep.summary.exit_code == 1
        assert rep.outcomes[0].verdict.failure_id == "corpus-mismatch", rec.id


def test_self_corpus_malformed_records_fail_with_corpus_malformed() -> None:
    malformed = [
        TfvRecord("mal/unknown-op", (("op", TfvText("quantum_eq")),)),
        TfvRecord("mal/missing-field", (("op", TfvText("fnv1a64")),)),
        TfvRecord(
            "mal/extra-field",
            (
                ("op", TfvText("tfv_reject")),
                ("text", TfvText("bad")),
                ("extra", TfvInt(1)),
            ),
        ),
        TfvRecord(
            "mal/bad-verdict",
            (
                ("op", TfvText("deep_equal")),
                ("actual", TfvInt(1)),
                ("expected", TfvInt(1)),
                ("verdict", TfvText("maybe")),
            ),
        ),
        TfvRecord(
            "mal/bad-raised",
            (
                ("op", TfvText("error_is")),
                ("raised", TfvInt(1)),
                ("expected", TfvText("ERR")),
                ("verdict", TfvText("pass")),
            ),
        ),
        TfvRecord(
            "mal/bad-bool",
            (
                ("op", TfvText("failure_id_valid")),
                ("input", TfvText("panic")),
                ("valid", TfvInt(1)),
            ),
        ),
        TfvRecord(
            "mal/bad-u64",
            (
                ("op", TfvText("splitmix64")),
                ("seed", TfvInt(-1)),
                ("outputs", TfvList([])),
            ),
        ),
        TfvRecord(
            "mal/bad-bytes",
            (
                ("op", TfvText("fnv1a64")),
                ("input", TfvText("not-bytes")),
                ("hash", TfvInt(0)),
            ),
        ),
        TfvRecord(
            "mal/bad-list",
            (
                ("op", TfvText("shuffle")),
                ("seed", TfvInt(0)),
                ("ids", TfvText("not-list")),
                ("order", TfvList([])),
            ),
        ),
        TfvRecord(
            "mal/bad-u64-item",
            (
                ("op", TfvText("splitmix64")),
                ("seed", TfvInt(0)),
                ("outputs", TfvList([TfvF64(0)])),
            ),
        ),
        TfvRecord(
            "mal/bad-text-item",
            (
                ("op", TfvText("shuffle")),
                ("seed", TfvInt(0)),
                ("ids", TfvList([TfvInt(1)])),
                ("order", TfvList([])),
            ),
        ),
    ]
    suite = build_self_corpus_suite(malformed)
    import io

    out = io.StringIO()
    summary, outcomes = suite.run_recorded(out=out)
    assert summary.exit_code == 1
    assert summary.failed == len(malformed)
    assert all(o.verdict.failure_id == "corpus-malformed" for o in outcomes)


def test_self_corpus_cli_runner_and_negctl_integration() -> None:
    """Invoke the standalone runner subprocess normally and via warrant_negctl.py."""
    ok_proc = subprocess.run(
        [sys.executable, str(RUNNER_SCRIPT), "--seed", "7"],
        capture_output=True,
        text=True,
        check=False,
    )
    assert ok_proc.returncode == 0, ok_proc.stderr
    assert f"1..{TEST_BOOTSTRAP_V1_CASE_COUNT}\n" in ok_proc.stdout
    assert "\nnot ok " not in ok_proc.stdout

    negctl_proc = subprocess.run(
        [
            sys.executable,
            str(NEGCTL_SCRIPT),
            "--",
            sys.executable,
            str(RUNNER_SCRIPT),
            "--sabotage",
            "always-pass",
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    assert negctl_proc.returncode == 0, negctl_proc.stdout + negctl_proc.stderr
