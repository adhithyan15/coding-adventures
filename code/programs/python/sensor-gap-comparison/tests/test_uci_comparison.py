"""Offline owned-row oracles for the fixed UCI comparison schedule."""

from __future__ import annotations

import hashlib
import json
from dataclasses import replace
from types import SimpleNamespace

import pytest
from neural_framework import DenseNetwork
from sensor_gap_baseline import (
    ProjectedGap,
    ScaledGap,
    fit_scaler,
    project_gap,
    transform,
)
from sensor_gap_task import (
    IndoorProfile,
    SensorRow,
    SplitAssignment,
    mask_gap,
    split_chronologically,
    task_manifest,
)

from sensor_gap_comparison import (
    CandidatePlan,
    CheckpointSlot,
    ScoreSummary,
    create_native_candidate,
    run_uci374_comparison_v1,
    score_errors,
    train_candidate,
)
from sensor_gap_comparison.uci import (
    _GAP_SHAPE,
    _check_budgets,
    _family_eligible,
    _finite,
    _lock_validation,
    _make_gap,
    _nearest_rank,
    _paired_record,
    _pooled,
    _prediction_map,
    _profile_assignments,
    _real_work,
    _restore_final,
    _run_profile,
    _scale_training_arm,
    _simple_map,
    _summary,
    _synthetic_fixtures,
    _synthetic_work,
    _train_data,
    _training_digest,
    _uci_schedule_v1,
)


def _owned_rows(count: int = 200) -> tuple[SensorRow, ...]:
    return tuple(
        SensorRow(
            "owned",
            step,
            tuple(20.0 + step / 1000 + room / 10 for room in range(9)),
            tuple(40.0 + step / 1000 + room / 10 for room in range(9)),
        )
        for step in range(count)
    )


def _owned_profile() -> IndoorProfile:
    rows = tuple(
        SensorRow(
            "uci374-indoor-v1",
            step,
            tuple(
                None if room == 5 else 20.0 + step / 1000 + room / 10
                for room in range(9)
            ),
            tuple(
                None if room == 5 else 40.0 + step / 1000 + room / 10
                for room in range(9)
            ),
        )
        for step in range(8640)
    )
    assignments = split_chronologically(rows, task_manifest())
    return IndoorProfile(
        374,
        "energydata_complete.csv",
        11_979_363,
        "owned-source-identity",
        "owned-archive-provenance",
        "owned test profile",
        "10.1016/j.enbuild.2017.01.083",
        "https://creativecommons.org/licenses/by/4.0/",
        ("Owned synthetic rows for a private scheduling test.",),
        600,
        "UNKNOWN",
        "2016-01-11 17:00:00",
        "2016-03-11 16:50:00",
        0,
        8640,
        rows,
        assignments,
    )


class _Projector:
    def __init__(self) -> None:
        self.examples = []
        self.events = []
        self.fit_splits = []

    def project_gap(self, example, *, series_id, gap_start_step, assignment, anchor):
        self.examples.append(example)
        self.events.append(("project", assignment.group))
        return project_gap(
            example,
            series_id=series_id,
            gap_start_step=gap_start_step,
            assignment=assignment,
            anchor=anchor,
        )

    def fit_scaler(self, gaps):
        self.fit_splits.append(tuple(gap.split for gap in gaps))
        return fit_scaler(gaps)

    def transform(self, gap, scaler):
        return transform(gap, scaler)


class _AnswerScorer:
    def __init__(self, result: ScoreSummary) -> None:
        self.result = result
        self.requests = []

    def score(self, request):
        self.requests.append(request)
        return self.result


class _NativeFactory:
    def __init__(self) -> None:
        self.calls = []

    def create(self, candidate_plan, seed):
        self.calls.append((candidate_plan.name, seed))
        return create_native_candidate(candidate_plan, seed)


class _ReversingTestScorer:
    def __init__(self, events) -> None:
        self.events = events
        self.requests = []

    def score(self, request):
        self.events.append(("score", request.split))
        self.requests.append(request)
        result = score_errors(request)
        if request.split == "validation" and request.family in (
            "carry-forward",
            "neighbor-change",
        ):
            return ScoreSummary(result.count, 100.0, 100.0)
        if request.split == "validation" and request.family.startswith("linear/"):
            return ScoreSummary(result.count, 0.0, 0.0)
        if request.split == "test":
            return ScoreSummary(
                result.count,
                1_000_000 + result.mae,
                1_000_000 + result.p95,
            )
        return result


def test_paired_record_uses_absolute_errors_for_every_aggregate() -> None:
    # Target 10, candidate 9, and simple 11 have equal absolute errors.
    # Subtracting predictions instead would incorrectly report -2.
    gaps = tuple(
        SimpleNamespace(
            series_id=f"owned-{block}-{length}",
            start=100 * block + length,
            length=length,
            block=block,
            labels=(10.0,) * length,
        )
        for block in range(3)
        for length in (3, 12, 36)
    )
    keys = tuple(
        (gap.series_id, gap.start, offset)
        for gap in gaps
        for offset in range(gap.length)
    )
    candidate = {
        key: (9.0 if gap.block == 0 else 8.0 if gap.block == 1 else 12.0)
        for gap in gaps
        for key in ((gap.series_id, gap.start, offset) for offset in range(gap.length))
    }
    simple = {key: 11.0 for key in keys}
    labels = {key: 10.0 for key in keys}

    record = _paired_record(
        "test", "tanh4", "owned", 7, candidate, simple, labels, gaps
    )

    assert abs(candidate[keys[0]] - labels[keys[0]]) - abs(
        simple[keys[0]] - labels[keys[0]]
    ) == 0.0
    assert record.mean_difference == pytest.approx(2 / 3)
    assert record.horizon_differences == ((3, 2 / 3), (12, 2 / 3), (36, 2 / 3))
    assert record.block_differences == ((0, 0.0), (1, 1.0), (2, 1.0))
    assert record.block_difference_range == (0.0, 1.0)

    misaligned = dict(candidate)
    misaligned.pop(keys[-1])
    with pytest.raises(ValueError, match="identical keys"):
        _paired_record("test", "tanh4", "owned", 7, misaligned, simple, labels, gaps)


def test_fixed_role_schedule_has_disjoint_gaps_and_expected_horizon_shape() -> None:
    rows = _uci_schedule_v1()
    assert _GAP_SHAPE == ((36, 3), (84, 12), (144, 36))
    expected = (
        ("train", 0, 5184, 0, 36, 3, 35),
        ("train", 0, 5184, 0, 84, 12, 83),
        ("train", 0, 5184, 0, 144, 36, 143),
        ("train", 0, 5184, 1, 1812, 3, 1811),
        ("train", 0, 5184, 1, 1860, 12, 1859),
        ("train", 0, 5184, 1, 1920, 36, 1919),
        ("train", 0, 5184, 2, 3588, 3, 3587),
        ("train", 0, 5184, 2, 3636, 12, 3635),
        ("train", 0, 5184, 2, 3696, 36, 3695),
        ("validation", 5184, 6912, 0, 5220, 3, 5219),
        ("validation", 5184, 6912, 0, 5268, 12, 5267),
        ("validation", 5184, 6912, 0, 5328, 36, 5327),
        ("validation", 5184, 6912, 1, 5844, 3, 5843),
        ("validation", 5184, 6912, 1, 5892, 12, 5891),
        ("validation", 5184, 6912, 1, 5952, 36, 5951),
        ("validation", 5184, 6912, 2, 6468, 3, 6467),
        ("validation", 5184, 6912, 2, 6516, 12, 6515),
        ("validation", 5184, 6912, 2, 6576, 36, 6575),
        ("test", 6912, 8640, 0, 6948, 3, 6947),
        ("test", 6912, 8640, 0, 6996, 12, 6995),
        ("test", 6912, 8640, 0, 7056, 36, 7055),
        ("test", 6912, 8640, 1, 7572, 3, 7571),
        ("test", 6912, 8640, 1, 7620, 12, 7619),
        ("test", 6912, 8640, 1, 7680, 36, 7679),
        ("test", 6912, 8640, 2, 8196, 3, 8195),
        ("test", 6912, 8640, 2, 8244, 12, 8243),
        ("test", 6912, 8640, 2, 8304, 36, 8303),
    )

    assert rows == expected
    nominal_blocks = {
        "train": ((0, 1728), (1728, 3456), (3456, 5184)),
        "validation": ((5184, 5760), (5760, 6336), (6336, 6912)),
        "test": ((6912, 7488), (7488, 8064), (8064, 8640)),
    }
    for role, bounds in nominal_blocks.items():
        role_rows = tuple(row for row in rows if row[0] == role)
        assert len(role_rows) == 9
        horizon_counts = tuple(
            sum(row[5] == length for row in role_rows) for length in (3, 12, 36)
        )
        assert horizon_counts == (3, 3, 3)
        assert sum(row[5] for row in role_rows) == 153
        for block, (block_start, block_stop) in enumerate(bounds):
            block_rows = tuple(row for row in role_rows if row[3] == block)
            assert len(block_rows) == 3
            intervals = tuple((row[4] - 36, row[4] + row[5]) for row in block_rows)
            assert all(
                block_start <= start < stop <= block_stop for start, stop in intervals
            )
            assert all(
                left_stop <= right_start or right_stop <= left_start
                for index, (left_start, left_stop) in enumerate(intervals)
                for right_start, right_stop in intervals[index + 1 :]
            )


def test_owned_rows_keep_hidden_targets_out_of_projected_features() -> None:
    rows = _owned_rows()
    changed = list(rows)
    for step in range(36, 39):
        changed[step] = SensorRow(
            "owned",
            step,
            rows[step].temperatures_c[:3] + (55.0,) + rows[step].temperatures_c[4:],
            rows[step].humidities_percent[:3]
            + (99.0,)
            + rows[step].humidities_percent[4:],
        )
    assignment = SplitAssignment("owned", "train", 0, 200, 36, 197)
    original = mask_gap(rows, 36, 3, task_manifest(), assignment)
    perturbed = mask_gap(tuple(changed), 36, 3, task_manifest(), assignment)

    original_projection = project_gap(
        original, series_id="owned", gap_start_step=36, assignment=assignment
    )
    changed_projection = project_gap(
        perturbed, series_id="owned", gap_start_step=36, assignment=assignment
    )

    assert original_projection == changed_projection
    assert original.targets != perturbed.targets
    assert original.masked_channels == ("T4", "RH_4")


def test_gap_builder_scrubs_labels_and_future_rows_cannot_change_projection() -> None:
    rows = _owned_rows()
    future = list(rows)
    future[100] = SensorRow(
        "owned",
        100,
        (55.0,) + rows[100].temperatures_c[1:],
        (99.0,) + rows[100].humidities_percent[1:],
    )
    assignment = SplitAssignment("owned", "train", 0, 200, 36, 197)
    first_projector = _Projector()
    second_projector = _Projector()

    original = _make_gap(
        role="train",
        block=0,
        start=36,
        length=3,
        rows=rows,
        assignment=assignment,
        projector=first_projector,
        source_id="owned-source",
    )
    changed = _make_gap(
        role="train",
        block=0,
        start=36,
        length=3,
        rows=tuple(future),
        assignment=assignment,
        projector=second_projector,
        source_id="owned-source",
    )

    assert first_projector.examples[0].targets == (None, None, None)
    assert first_projector.examples[0].label_available == (False, False, False)
    assert original.projected == changed.projected
    assert original.labels == changed.labels


def test_scorer_rejects_wrong_count_and_nonfinite_summary() -> None:
    keys = tuple(("owned", 36, offset) for offset in range(153))
    errors = (0.0,) * 153
    valid = _AnswerScorer(ScoreSummary(153, 0.0, 0.0))
    assert _summary(valid, "validation", "probe", 7, keys, errors).count == 153
    assert valid.requests[0].paired_keys == keys

    wrong_count = _AnswerScorer(ScoreSummary(152, 0.0, 0.0))
    with pytest.raises(ValueError, match="scorer count"):
        _summary(wrong_count, "validation", "probe", 7, keys, errors)

    not_finite = _AnswerScorer(ScoreSummary(153, float("nan"), 0.0))
    with pytest.raises(ValueError, match="finite"):
        _summary(not_finite, "validation", "probe", 7, keys, errors)


def test_failure_disqualifies_only_its_arm_and_checkpoint_drift_cannot_restore() -> (
    None
):
    plans = CandidatePlan("native", "linear", (8, 1), ("linear",), 9, (7, 17, 27))

    class FailingFactory:
        def create(self, candidate_plan, seed):
            if seed == 17:
                raise RuntimeError("one fixed seed failed")
            return DenseNetwork.seeded(
                list(candidate_plan.widths), list(candidate_plan.activations), seed
            )

    failed = train_candidate(
        plans,
        17,
        ((0.0,) * 8,) * 153,
        (0.0,) * 153,
        candidate_factory=FailingFactory(),
    )
    assert failed.status == "failed"
    assert failed.completed_updates == failed.attempted_updates == 0
    attempts = {
        ("real", "linear", 7): SimpleNamespace(status="success"),
        ("real", "linear", 17): failed,
        ("real", "linear", 27): SimpleNamespace(status="success"),
        ("synthetic", "linear", 7): SimpleNamespace(status="success"),
        ("synthetic", "linear", 17): SimpleNamespace(status="success"),
        ("synthetic", "linear", 27): SimpleNamespace(status="success"),
    }
    assert not _family_eligible("real", "linear", attempts)
    assert _family_eligible("synthetic", "linear", attempts)

    drift = SimpleNamespace(
        status="success",
        checkpoints=(
            SimpleNamespace(
                step=256,
                parity="drift",
                canonical_json_bytes=2,
                document_json=b"{}",
                sha256=hashlib.sha256(b"{}").hexdigest(),
            ),
        ),
    )
    with pytest.raises(ValueError, match="parity"):
        _restore_final(drift, plans)


def test_validation_lock_has_exact_ascii_ties_and_ignores_test_metrics() -> None:
    # The lock function accepts only the validation table. A test reversal has
    # no input path into it, so the tie remains the preregistered one.
    pooled = (
        ("neighbor-change", "shared", 1.0),
        ("carry-forward", "shared", 1.0),
        ("linear", "real", 1.0),
        ("tanh4", "synthetic", 0.5),
        ("tanh4", "real", 0.5),
    )
    assert _lock_validation(pooled) == ("carry-forward", None, "real")


def test_budget_check_counts_upper_bounds_and_checkpoint_slots() -> None:
    acceptable = SimpleNamespace(
        matrix_macs_lower=0,
        matrix_macs_upper=262144,
        attempted_updates=256,
        checkpoints=(SimpleNamespace(canonical_json_bytes=800),),
    )
    assert _check_budgets((acceptable,)) == (0, 800, 1)

    over_budget = SimpleNamespace(
        matrix_macs_lower=0,
        matrix_macs_upper=13_565_953,
        attempted_updates=256,
        checkpoints=(),
    )
    with pytest.raises(ValueError, match="budget"):
        _check_budgets((over_budget,))


def test_train_digest_uses_ordered_train_labels_and_ignores_heldout_rows() -> None:
    profile = _owned_profile()
    assignments = {item.group: item for item in profile.assignments}
    projector = _Projector()
    train = _real_work(profile, "train", assignments, projector)
    expected = _training_digest(train)

    changed_rows = list(profile.rows)
    changed_rows[7000] = SensorRow(
        "uci374-indoor-v1",
        7000,
        (55.0,) + profile.rows[7000].temperatures_c[1:],
        profile.rows[7000].humidities_percent,
    )
    heldout_changed = replace(profile, rows=tuple(changed_rows))
    changed_train = _real_work(
        heldout_changed,
        "train",
        {item.group: item for item in heldout_changed.assignments},
        _Projector(),
    )
    assert _training_digest(changed_train) == expected

    shuffled_first = replace(train[0], labels=tuple(reversed(train[0].labels)))
    assert _training_digest((shuffled_first,) + train[1:]) != expected


def test_synthetic_arm_uses_exact_first_three_train_assignments_and_anchor_81() -> None:
    fixtures, assignments = _synthetic_fixtures()
    assert tuple(item.series_id for item in fixtures) == ("p00", "p01", "p02")
    assert tuple(item.series_id for item in assignments) == ("p00", "p01", "p02")
    assert all(item.group == "train" for item in assignments)

    work = _synthetic_work(fixtures, assignments, _Projector())
    middle_gap = next(
        item for item in work if item.series_id == "p01" and item.start == 84
    )
    assert middle_gap.anchor.step == 81
    assert len(work) == 9


def test_owned_runner_locks_before_test_and_retains_matrix() -> None:
    profile = _owned_profile()
    projector = _Projector()
    factory = _NativeFactory()
    scorer = _ReversingTestScorer(projector.events)

    report = _run_profile(profile, projector, factory, scorer)

    assert len(factory.calls) == 18
    assert len(report.attempts) == 18
    assert all(item.attempt.status == "success" for item in report.attempts)
    assert sum(len(item.attempt.checkpoints) for item in report.attempts) == 54
    assert report.total_training_macs == 13_565_952
    assert report.checkpoint_encoded_bytes <= 70_848
    assert len(report.validation_scores) == 24
    assert len(report.test_scores) == 12
    assert len(report.paired_contrasts) == 9
    assert report.test_roster == (
        (report.locked_simple_family, report.locked_simple_arm),
        ("tanh4", "real"),
        ("tanh4", "synthetic"),
        ("tanh4", "mixed"),
    )
    assert report.locked_simple_family == "linear", report.pooled_validation_mae
    assert report.locked_simple_arm == "mixed", report.pooled_validation_mae
    assert report.example is not None
    assert report.example.anchor_step == report.example.key[1] - 1
    assert report.example.reconstructed_t4_c == pytest.approx(
        report.example.anchor_t4_c + report.example.predicted_correction_c
    )
    assert report.example.paired_absolute_error_difference_c == pytest.approx(
        report.example.absolute_error_c - report.example.simple_absolute_error_c
    )
    assert all(len(request.absolute_errors) == 153 for request in scorer.requests)
    assert _lock_validation(report.pooled_validation_mae) == (
        report.locked_simple_family,
        report.locked_simple_arm,
        report.locked_tanh4_arm,
    )
    assert all(score.summary.mae >= 1_000_000 for score in report.test_scores)
    assert all(splits == ("train",) * 9 for splits in projector.fit_splits)
    last_validation_score = max(
        index
        for index, event in enumerate(projector.events)
        if event == ("score", "validation")
    )
    first_test_projection = next(
        index
        for index, event in enumerate(projector.events)
        if event == ("project", "test")
    )
    assert last_validation_score < first_test_projection

    repeated_projector = _Projector()
    repeated_scorer = _ReversingTestScorer(repeated_projector.events)
    repeated = _run_profile(
        profile,
        repeated_projector,
        _NativeFactory(),
        repeated_scorer,
    )
    checkpoint_hashes = tuple(
        (
            item.arm,
            item.attempt.candidate_name,
            item.attempt.seed,
            tuple(slot.sha256 for slot in item.attempt.checkpoints),
        )
        for item in report.attempts
    )
    repeated_hashes = tuple(
        (
            item.arm,
            item.attempt.candidate_name,
            item.attempt.seed,
            tuple(slot.sha256 for slot in item.attempt.checkpoints),
        )
        for item in repeated.attempts
    )
    assert checkpoint_hashes == repeated_hashes
    assert report.pooled_validation_mae == repeated.pooled_validation_mae
    assert report.test_scores == repeated.test_scores


def test_invalid_member_rejects_before_factory_work() -> None:
    factory = _NativeFactory()
    scorer = _AnswerScorer(ScoreSummary(153, 0.0, 0.0))
    with pytest.raises(ValueError, match="member"):
        run_uci374_comparison_v1(
            b"altered suffix",
            projector=_Projector(),
            candidate_factory=factory,
            scorer=scorer,
        )
    assert factory.calls == []
    assert scorer.requests == []


def test_profile_collaborator_and_gap_validation_fail_closed() -> None:
    profile = _owned_profile()
    with pytest.raises(ValueError, match="noncanonical"):
        _profile_assignments(replace(profile, timezone="UTC"))
    with pytest.raises(TypeError, match="required"):
        _run_profile(
            profile, object(), _NativeFactory(), _AnswerScorer(ScoreSummary(153, 0, 0))
        )

    rows = _owned_rows()
    assignment = SplitAssignment("owned", "train", 0, 200, 36, 197)
    projector = _Projector()
    with pytest.raises(ValueError, match="role"):
        _make_gap(
            role="validation",
            block=0,
            start=36,
            length=3,
            rows=rows,
            assignment=assignment,
            projector=projector,
            source_id="owned",
        )

    missing_label_rows = list(rows)
    missing_label_rows[36] = SensorRow(
        "owned",
        36,
        rows[36].temperatures_c[:3] + (None,) + rows[36].temperatures_c[4:],
        rows[36].humidities_percent,
    )
    with pytest.raises(ValueError, match="unavailable T4 label"):
        _make_gap(
            role="train",
            block=0,
            start=36,
            length=3,
            rows=tuple(missing_label_rows),
            assignment=assignment,
            projector=projector,
            source_id="owned",
        )

    no_anchor_rows = list(rows)
    for step in range(36):
        no_anchor_rows[step] = SensorRow(
            "owned",
            step,
            no_anchor_rows[step].temperatures_c[:3]
            + (None,)
            + no_anchor_rows[step].temperatures_c[4:],
            no_anchor_rows[step].humidities_percent,
        )
    with pytest.raises(ValueError, match="pre-gap T4 anchor"):
        _make_gap(
            role="train",
            block=0,
            start=36,
            length=3,
            rows=tuple(no_anchor_rows),
            assignment=assignment,
            projector=projector,
            source_id="owned",
        )

    class MalformedProjector(_Projector):
        def project_gap(self, example, **kwargs):
            return object()

    with pytest.raises(ValueError, match="incomplete fixed-profile gap"):
        _make_gap(
            role="train",
            block=0,
            start=36,
            length=3,
            rows=rows,
            assignment=assignment,
            projector=MalformedProjector(),
            source_id="owned",
        )


def test_scaler_transform_training_rows_and_digest_reject_incomplete_shapes() -> None:
    profile = _owned_profile()
    assignments = {item.group: item for item in profile.assignments}
    gaps = _real_work(profile, "train", assignments, _Projector())
    with pytest.raises(ValueError, match="exactly nine"):
        _scale_training_arm("bad", (), _Projector())

    class BadScaler(_Projector):
        def fit_scaler(self, projected_gaps):
            return object()

    with pytest.raises(TypeError, match="malformed scaler"):
        _scale_training_arm("bad", gaps, BadScaler())

    class BadTransform(_Projector):
        def transform(self, gap, scaler):
            return ScaledGap("test", gap.rows)

    with pytest.raises(ValueError, match="incomplete gap"):
        _scale_training_arm("bad", gaps, BadTransform())

    scaler, scaled = _scale_training_arm("good", gaps, _Projector())
    bad_scaled = (replace(scaled[0], rows=(None,) + scaled[0].rows[1:]),) + scaled[1:]
    with pytest.raises(ValueError, match="no observable anchor or feature"):
        _train_data(gaps, bad_scaled)
    with pytest.raises(ValueError, match="153 ordered"):
        _train_data(gaps[:1], scaled[:1])

    missing_anchor = replace(gaps[0].example.features[0], preceding_t4_c=None)
    changed_example = replace(
        gaps[0].example,
        features=(missing_anchor,) + gaps[0].example.features[1:],
    )
    with pytest.raises(ValueError, match="no observable anchor or feature"):
        _train_data((replace(gaps[0], example=changed_example),) + gaps[1:], scaled)

    no_raw = ProjectedGap("train", (None,) + gaps[0].projected.rows[1:])
    with pytest.raises(ValueError, match="digest input"):
        _training_digest((replace(gaps[0], projected=no_raw),) + gaps[1:])

    class WrongRoleTransform(_Projector):
        def transform(self, gap, scaler):
            return ScaledGap("train", gap.rows)

    validation = _real_work(profile, "validation", assignments, _Projector())
    with pytest.raises(ValueError, match="role-scaled"):
        from sensor_gap_comparison.uci import _transform_role

        _transform_role(validation, scaler, WrongRoleTransform())


def test_checkpoint_restore_rejects_status_digest_and_topology_drift() -> None:
    plan = CandidatePlan("native", "linear", (8, 1), ("linear",), 9, (7, 17, 27))
    with pytest.raises(ValueError, match="successful"):
        _restore_final(SimpleNamespace(status="failed", checkpoints=()), plan)

    bad_hash = SimpleNamespace(
        status="success",
        checkpoints=(
            SimpleNamespace(
                step=256,
                parity="pass",
                canonical_json_bytes=2,
                document_json=b"{}",
                sha256="0" * 64,
            ),
        ),
    )
    with pytest.raises(ValueError, match="digest"):
        _restore_final(bad_hash, plan)

    bad_document = {"step": 256, "layers": []}
    encoded = json.dumps(bad_document, sort_keys=True, separators=(",", ":")).encode()
    malformed_topology = SimpleNamespace(
        status="success",
        checkpoints=(
            CheckpointSlot(
                256,
                encoded,
                hashlib.sha256(encoded).hexdigest(),
                "pass",
                len(encoded),
            ),
        ),
    )
    with pytest.raises(ValueError, match="fixed plan"):
        _restore_final(malformed_topology, plan)

    wrong_layer_document = {
        "step": 256,
        "layers": [{"activation": "linear", "weights": [], "biases": [0.0]}],
    }
    wrong_layer_json = json.dumps(
        wrong_layer_document, sort_keys=True, separators=(",", ":")
    ).encode()
    wrong_layer = SimpleNamespace(
        status="success",
        checkpoints=(
            CheckpointSlot(
                256,
                wrong_layer_json,
                hashlib.sha256(wrong_layer_json).hexdigest(),
                "pass",
                len(wrong_layer_json),
            ),
        ),
    )
    with pytest.raises(ValueError, match="topology"):
        _restore_final(wrong_layer, plan)


def test_prediction_score_and_summary_helpers_reject_malformed_outputs() -> None:
    rows = _owned_rows()
    assignment = SplitAssignment("owned", "train", 0, 200, 36, 197)
    gap = _make_gap(
        role="train",
        block=0,
        start=36,
        length=3,
        rows=rows,
        assignment=assignment,
        projector=_Projector(),
        source_id="owned",
    )
    scaled = ScaledGap("train", gap.projected.rows)

    class WrongCount:
        def predict(self, inputs):
            return []

    with pytest.raises(ValueError, match="prediction count"):
        _prediction_map((gap,), (scaled,), WrongCount())

    class WrongWidth:
        def predict(self, inputs):
            return [[0.0, 1.0] for _ in inputs]

    with pytest.raises(ValueError, match="one residual"):
        _prediction_map((gap,), (scaled,), WrongWidth())

    class OneResidual:
        def predict(self, inputs):
            return [[0.0] for _ in inputs]

    missing_anchor_feature = replace(gap.example.features[0], preceding_t4_c=None)
    missing_anchor_example = replace(
        gap.example,
        features=(missing_anchor_feature,) + gap.example.features[1:],
    )
    missing_anchor_gap = replace(gap, example=missing_anchor_example)
    with pytest.raises(ValueError, match="observed T4 anchor"):
        _prediction_map((missing_anchor_gap,), (scaled,), OneResidual())

    with pytest.raises(ValueError, match="paired keys"):
        _prediction_map((gap,), (scaled,), DenseNetwork.seeded([8, 1], ["linear"], 7))
    with pytest.raises(ValueError, match="unknown simple"):
        _simple_map((gap,), "unknown")
    with pytest.raises(ValueError, match="all three fixed seeds"):
        _pooled(())
    with pytest.raises(ValueError, match="at least one"):
        _nearest_rank(())

    keys = tuple(("owned", 36, offset) for offset in range(153))
    errors = (0.0,) * 153
    with pytest.raises(ValueError, match="exactly 153"):
        _summary(
            _AnswerScorer(ScoreSummary(153, 0, 0)),
            "validation",
            "x",
            7,
            keys[:-1],
            errors,
        )
    with pytest.raises(ValueError, match="exactly 153"):
        _summary(
            _AnswerScorer(ScoreSummary(153, 0, 0)),
            "validation",
            "x",
            7,
            keys,
            errors[:-1],
        )

    class WrongTypeScorer:
        def score(self, request):
            return object()

    with pytest.raises(TypeError, match="ScoreSummary"):
        _summary(WrongTypeScorer(), "validation", "x", 7, keys, errors)
    with pytest.raises(ValueError, match="nonnegative"):
        _summary(
            _AnswerScorer(ScoreSummary(153, -1, 0)), "validation", "x", 7, keys, errors
        )


def test_failed_arm_runner_keeps_attempts_and_uses_only_simple_test_lock() -> None:
    profile = _owned_profile()

    class FailingFactory:
        def create(self, candidate_plan, seed):
            raise RuntimeError("fixed seed failure")

    projector = _Projector()
    scorer = _ReversingTestScorer(projector.events)
    report = _run_profile(profile, projector, FailingFactory(), scorer)

    assert len(report.attempts) == 18
    assert all(item.attempt.status == "failed" for item in report.attempts)
    assert report.locked_tanh4_arm is None
    assert report.test_roster == ((report.locked_simple_family, None),)
    assert len(report.test_scores) == 3
    assert report.paired_contrasts == ()
    assert report.example is None


def test_remaining_negative_budget_and_lock_boundaries() -> None:
    over_updates = SimpleNamespace(
        matrix_macs_lower=0,
        matrix_macs_upper=0,
        attempted_updates=257,
        checkpoints=(),
    )
    with pytest.raises(ValueError, match="update budget"):
        _check_budgets((over_updates,))
    with pytest.raises(ValueError, match="simple control"):
        _lock_validation((("tanh4", "real", 0.1),))
    assert not _family_eligible("real", "linear", {})
    with pytest.raises(TypeError, match="finite number"):
        _finite(True, "number")
    with pytest.raises(ValueError, match="finite"):
        _finite(float("inf"), "number")

    too_many_slots = SimpleNamespace(
        matrix_macs_lower=0,
        matrix_macs_upper=0,
        attempted_updates=0,
        checkpoints=(SimpleNamespace(canonical_json_bytes=0),) * 55,
    )
    with pytest.raises(ValueError, match="checkpoint budget"):
        _check_budgets((too_many_slots,))

    too_many_bytes = SimpleNamespace(
        matrix_macs_lower=0,
        matrix_macs_upper=0,
        attempted_updates=0,
        checkpoints=(SimpleNamespace(canonical_json_bytes=70_849),),
    )
    with pytest.raises(ValueError, match="checkpoint budget"):
        _check_budgets((too_many_bytes,))
