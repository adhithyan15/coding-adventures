"""Literal task, metric, trainer, and orchestration oracles for the CPU panel."""

from __future__ import annotations

import hashlib
import json
import math
from dataclasses import replace

import pytest
from neural_framework import DenseNetwork
from sensor_gap_baseline import (
    FeatureScaler,
    ProjectedGap,
    ScaledGap,
    compare_baselines,
    fit_scaler,
    project_gap,
)
from sensor_gap_task import (
    DropoutEvent,
    GeneratorConfig,
    generate_fixture,
    mask_gap,
    split_synthetic_fixtures,
    task_manifest,
)
from test_bootstrap import shuffled

from sensor_gap_comparison import (
    CandidatePlan,
    GapPlan,
    PanelManifest,
    ScoreInput,
    ScoreSummary,
    SeriesPlan,
    create_native_candidate,
    run_panel,
    score_errors,
    train_candidate,
)


def _config(index: int) -> GeneratorConfig:
    return GeneratorConfig(
        series_id=f"p{index:02d}",
        seed=101 + index,
        rows_per_series=192,
        temperature_offsets_millicelsius=(100 * index,) * 9,
        humidity_offsets_millipercent=(-200 * index,) * 9,
        pulses=(),
        noise_millicelsius=0 if index == 0 else 30,
        dropout_events=(DropoutEvent("T4", 82, 2), DropoutEvent("RH_4", 82, 2)),
        t4_outage_threshold_millicelsius=None,
    )


def _candidate(
    name: str, widths: tuple[int, ...], activations: tuple[str, ...], count: int
) -> CandidatePlan:
    return CandidatePlan("native", name, widths, activations, count, (7, 17, 27))


def _manifest() -> PanelManifest:
    task_version = task_manifest().version
    return PanelManifest(
        version=1,
        source_identity="sensor-gap-task/synthetic-v1/panel-v1",
        generator_version=task_version,
        preprocessing_identity="sensor-gap-baseline/features-v1/population-v1",
        series=tuple(SeriesPlan(_config(index)) for index in range(5)),
        gaps=(
            # GapPlan(start, length, expected observed anchor).
            GapPlan(36, 3, 35),
            GapPlan(84, 12, 81),
            GapPlan(144, 36, 143),
        ),
        candidates=(
            _candidate("linear", (8, 1), ("linear",), 9),
            _candidate("tanh4", (8, 4, 1), ("tanh", "linear"), 41),
            _candidate("tanh8", (8, 8, 1), ("tanh", "linear"), 81),
        ),
        learning_rate=0.01,
        updates=256,
        batch_size=32,
        max_matrix_macs=2_490_368,
    )


def _fixtures():
    return tuple(generate_fixture(_config(index)) for index in range(5))


def _assignments(fixtures):
    return dict(
        zip(
            (fixture.series_id for fixture in fixtures),
            split_synthetic_fixtures(fixtures, task_manifest()),
            strict=True,
        )
    )


def _gap(fixture, assignment, start: int, steps: int, *, fixture_labels=True):
    return mask_gap(
        fixture.rows,
        start,
        steps,
        task_manifest(),
        assignment,
        fixture if fixture_labels else None,
    )


def test_fixed_panel_uses_literal_configs_and_whole_series_roles():
    panel = _manifest()
    fixtures = _fixtures()
    assert tuple(item.config.series_id for item in panel.series) == (
        "p00",
        "p01",
        "p02",
        "p03",
        "p04",
    )
    assert tuple(fixture.seed for fixture in fixtures) == (101, 102, 103, 104, 105)
    assert tuple(len(fixture.rows) for fixture in fixtures) == (192,) * 5
    assignments = _assignments(fixtures)
    assert tuple(
        assignments[key].group for key in ("p00", "p01", "p02", "p03", "p04")
    ) == (
        "train",
        "train",
        "train",
        "validation",
        "test",
    )
    assert len({fixture.building_parameters for fixture in fixtures}) == 5
    assert all(
        fixture.source_id == generate_fixture(_config(index)).source_id
        for index, fixture in enumerate(fixtures)
    )
    assert tuple(
        (gap.start_step, gap.gap_steps, gap.anchor_step) for gap in panel.gaps
    ) == (
        (36, 3, 35),
        (84, 12, 81),
        (144, 36, 143),
    )
    for fixture in fixtures:
        assignment = assignments[fixture.series_id]
        for gap in panel.gaps:
            example = _gap(fixture, assignment, gap.start_step, gap.gap_steps)
            assert example.split == assignment.group
            assert len(example.features) == gap.gap_steps
            assert example.masked_channels == ("T4", "RH_4")
        second = _gap(fixture, assignment, 84, 12)
        assert second.features[0].elapsed_steps == 3
        assert second.features[0].preceding_t4_c == fixture.rows[81].temperatures_c[3]


def test_existing_task_and_baseline_match_first_p00_literal_oracle():
    fixtures = _fixtures()
    assignment = _assignments(fixtures)["p00"]
    fixture = fixtures[0]
    example = _gap(fixture, assignment, 36, 3)
    projected = project_gap(
        example,
        series_id="p00",
        gap_start_step=36,
        assignment=assignment,
        anchor=fixture.rows[35],
    )
    assert projected.rows[0] == pytest.approx(
        (18.744, 1, 0.157, -0.079, 0.157, 0.157, -0.079, 0),
        abs=1e-12,
        rel=0,
    )
    assert example.targets == pytest.approx((18.901, 19.059, 19.219), abs=1e-12, rel=0)
    residuals = tuple(target - projected.rows[0][0] for target in example.targets)
    assert residuals == pytest.approx((0.157, 0.315, 0.475), abs=1e-12, rel=0)
    report = compare_baselines(
        example,
        series_id="p00",
        gap_start_step=36,
        assignment=assignment,
        anchor=fixture.rows[35],
    )
    assert report.carry_forward.mae == pytest.approx(0.947 / 3, abs=1e-12, rel=0)
    assert report.neighbor_change.mae == pytest.approx(0, abs=1e-12, rel=0)


def test_existing_scaler_matches_independent_train_elapsed_moments():
    fixtures = _fixtures()
    assignments = _assignments(fixtures)
    train_gaps = []
    for fixture in fixtures[:3]:
        assignment = assignments[fixture.series_id]
        for start, steps, anchor_step in ((36, 3, 35), (84, 12, 81), (144, 36, 143)):
            example = _gap(fixture, assignment, start, steps)
            train_gaps.append(
                project_gap(
                    example,
                    series_id=fixture.series_id,
                    gap_start_step=start,
                    assignment=assignment,
                    anchor=fixture.rows[anchor_step],
                )
            )
    scaler = fit_scaler(tuple(train_gaps))
    expected_mean = 774 / 51
    expected_variance = 17230 / 51 - expected_mean**2
    assert (
        len([row for gap in train_gaps for row in gap.rows if row is not None]) == 153
    )
    assert scaler.means[1] == pytest.approx(expected_mean, abs=1e-12, rel=0)
    assert scaler.scales[1] ** 2 == pytest.approx(expected_variance, abs=1e-12, rel=0)


def test_existing_dense_network_matches_zero_input_native_update_oracle():
    model = DenseNetwork.seeded([8, 1], ["linear"], 7)
    inputs = [[0.0] * 8 for _ in range(32)]
    targets = [[0.5] for _ in range(32)]
    assert model.predict(inputs) == [[0.0]] * 32
    trace = model.train_step(inputs, targets, 0.01)
    assert trace.loss == pytest.approx(0.25, abs=1e-12, rel=0)
    assert trace.bias_gradients[0][0] == pytest.approx(-1.0, abs=1e-12, rel=0)
    assert trace.weight_gradients == [[[0.0] for _ in range(8)]]
    assert model.predict(inputs) == [[0.01]] * 32


def test_label_scrubbed_projection_and_future_row_mutation_are_independent_controls():
    fixtures = _fixtures()
    assignment = _assignments(fixtures)["p00"]
    fixture = fixtures[0]
    original = _gap(fixture, assignment, 36, 3)
    changed_labels = replace(
        original,
        targets=(19.7, 19.8, 19.9),
        label_available=(True, True, True),
    )
    original_features = project_gap(
        original,
        series_id="p00",
        gap_start_step=36,
        assignment=assignment,
        anchor=fixture.rows[35],
    )
    changed_features = project_gap(
        changed_labels,
        series_id="p00",
        gap_start_step=36,
        assignment=assignment,
        anchor=fixture.rows[35],
    )
    assert changed_features == original_features
    assert changed_labels.targets != original.targets

    future_row = fixture.rows[39]
    changed_row = replace(
        future_row, temperatures_c=(30.0,) + future_row.temperatures_c[1:]
    )
    future_rows = fixture.rows[:39] + (changed_row,) + fixture.rows[40:]
    without_fixture_labels = mask_gap(future_rows, 36, 3, task_manifest(), assignment)
    assert without_fixture_labels.features == original.features
    assert without_fixture_labels.targets == original.targets


class _Factory:
    def __init__(self):
        self.calls = []

    def create(self, plan, seed):
        self.calls.append((plan.name, seed))
        return DenseNetwork.seeded(list(plan.widths), list(plan.activations), seed)


class _Projector:
    def __init__(self):
        self.examples = []
        self.fit_groups = []

    def project_gap(self, example, *, series_id, gap_start_step, assignment, anchor):
        self.examples.append(example)
        return project_gap(
            example,
            series_id=series_id,
            gap_start_step=gap_start_step,
            assignment=assignment,
            anchor=anchor,
        )

    def fit_scaler(self, gaps):
        self.fit_groups.append(tuple(gap.split for gap in gaps))
        return fit_scaler(gaps)

    def transform(self, gap, scaler):
        from sensor_gap_baseline import transform

        return transform(gap, scaler)


class _Scorer:
    def __init__(self, reverse_test=False):
        self.reverse_test = reverse_test
        self.calls = []

    def score(self, request: ScoreInput) -> ScoreSummary:
        self.calls.append(request)
        errors = request.absolute_errors
        ordered = sorted(errors)
        rank = math.ceil(0.95 * len(ordered))
        mae = math.fsum(errors) / len(errors)
        p95 = ordered[rank - 1]
        if self.reverse_test and request.split == "test":
            mae = 10_000.0 - mae
            p95 = 1_000.0 - p95
        return ScoreSummary(len(errors), mae, p95)


def _run(manifest=None, *, factory=None, projector=None, scorer=None, loader=None):
    return run_panel(
        _manifest() if manifest is None else manifest,
        task_loader=(lambda panel: _fixtures()) if loader is None else loader,
        projector=_Projector() if projector is None else projector,
        candidate_factory=_Factory() if factory is None else factory,
        scorer=_Scorer() if scorer is None else scorer,
    )


def test_public_score_uses_nearest_rank_not_interpolation():
    values = (0.0,) * 19 + (20.0,)
    keys = tuple(("p03", 36, offset) for offset in range(20))
    result = score_errors(ScoreInput("validation", "literal", (7,), keys, values))
    assert result.count == 20
    assert result.mae == pytest.approx(1.0, abs=1e-12, rel=0)
    assert result.p95 == 0.0


def test_public_score_rejects_malformed_and_nonfinite_inputs():
    with pytest.raises(TypeError):
        score_errors(object())
    with pytest.raises(ValueError):
        score_errors(ScoreInput("validation", "x", (7,), (), ()))
    with pytest.raises(ValueError):
        score_errors(ScoreInput("validation", "x", (7,), (("p03", 36, 0),), (-1.0,)))
    with pytest.raises(TypeError):
        score_errors(ScoreInput("validation", "x", (7,), (("p03", 36, 0),), (True,)))
    with pytest.raises(ValueError):
        score_errors(
            ScoreInput("validation", "x", (7,), (("p03", 36, 0),), (math.inf,))
        )
    too_many = tuple(("p03", 36, index) for index in range(154))
    with pytest.raises(ValueError):
        score_errors(ScoreInput("validation", "x", (7,), too_many, (0.0,) * 154))
    with pytest.raises(ValueError):
        score_errors(ScoreInput("unknown", "x", (7,), (("p03", 36, 0),), (0.0,)))
    with pytest.raises(ValueError):
        score_errors(ScoreInput("validation", "x", [7], (("p03", 36, 0),), (0.0,)))
    with pytest.raises(ValueError):
        score_errors(ScoreInput("validation", "x", (7,), (("p03", 36, 0),), (0.0, 1.0)))
    with pytest.raises(ValueError):
        score_errors(ScoreInput("validation", "x", (7,), (("p03", 36, 0),), (10**400,)))


def test_public_native_factory_wires_existing_dense_network():
    plan = _manifest().candidates[0]
    model = create_native_candidate(plan, 7)
    inputs, targets = [[0.0] * 8 for _ in range(32)], [[0.5] for _ in range(32)]
    trace = model.train_step(inputs, targets, 0.01)
    assert trace.loss == pytest.approx(0.25, abs=1e-12, rel=0)
    assert trace.bias_gradients[0][0] == pytest.approx(-1.0, abs=1e-12, rel=0)
    assert model.predict(inputs) == [[0.01]] * 32


def test_public_native_factory_rejects_unknown_plan_and_boolean_seed():
    plan = _manifest().candidates[0]
    with pytest.raises(ValueError):
        create_native_candidate(object(), 7)
    with pytest.raises(ValueError):
        create_native_candidate(plan, True)
    with pytest.raises(ValueError):
        create_native_candidate(replace(plan, name="foreign"), 7)
    with pytest.raises(ValueError):
        create_native_candidate(plan, 99)


def test_public_train_candidate_rejects_bad_rows_and_records_creation_failure():
    plan = _manifest().candidates[0]
    with pytest.raises(ValueError):
        train_candidate(plan, 7, (), (), candidate_factory=_Factory())
    with pytest.raises(ValueError):
        train_candidate(
            plan, 7, ((0.0,) * 7,) * 153, (0.0,) * 153, candidate_factory=_Factory()
        )
    with pytest.raises(TypeError):
        train_candidate(
            plan, 7, ((0.0,) * 8,) * 153, (True,) * 153, candidate_factory=_Factory()
        )

    class CreationFailure:
        def create(self, plan, seed):
            raise RuntimeError("bounded factory failure")

    attempt = train_candidate(
        plan, 7, ((0.0,) * 8,) * 153, (0.0,) * 153, candidate_factory=CreationFailure()
    )
    assert attempt.status == "failed"
    assert (attempt.completed_updates, attempt.attempted_updates) == (0, 0)
    assert attempt.unreached_checkpoint_steps == (0, 128, 256)


def test_public_train_candidate_rejects_bad_factory_trace_and_checkpoint():
    plan = _manifest().candidates[0]
    rows = ((0.0,) * 8,) * 153
    targets = (0.0,) * 153
    with pytest.raises(TypeError):
        train_candidate(plan, 7, rows, targets, candidate_factory=object())
    missing_create = type("MissingCreate", (), {"create": None})()
    with pytest.raises(TypeError):
        train_candidate(plan, 7, rows, targets, candidate_factory=missing_create)

    class WrongModelFactory:
        def create(self, plan, seed):
            return object()

    with pytest.raises(TypeError):
        train_candidate(plan, 7, rows, targets, candidate_factory=WrongModelFactory())

    class BadCheckpointModel:
        def train_step(self, inputs, targets, learning_rate):
            return type("Trace", (), {"loss": math.inf})()

        def predict(self, inputs):
            return [[0.0] for _ in inputs]

        def to_checkpoint(self):
            return {
                "format": "coding-adventures-dense",
                "version": 1,
                "step": 0,
                "layers": [],
            }

    class BadCheckpointFactory:
        def create(self, plan, seed):
            return BadCheckpointModel()

    oversized = train_candidate(
        plan, 7, rows, targets, candidate_factory=BadCheckpointFactory()
    )
    assert oversized.status == "failed"
    assert oversized.unreached_checkpoint_steps == (0, 128, 256)

    class InfiniteTraceModel:
        def train_step(self, inputs, targets, learning_rate):
            return type("Trace", (), {"loss": math.inf})()

        def predict(self, inputs):
            return [[0.0] for _ in inputs]

        def to_checkpoint(self):
            return DenseNetwork.seeded([8, 1], ["linear"], 7).to_checkpoint()

    class InfiniteTraceFactory:
        def create(self, plan, seed):
            return InfiniteTraceModel()

    failed = train_candidate(
        plan, 7, rows, targets, candidate_factory=InfiniteTraceFactory()
    )
    assert failed.status == "failed"
    assert failed.attempted_updates == 1
    assert failed.completed_updates == 0


def test_public_train_candidate_rejects_invalid_profile_before_factory():
    plan = _manifest().candidates[0]
    rows = ((0.0,) * 8,) * 153
    targets = (0.0,) * 153
    factory = _Factory()
    with pytest.raises(ValueError):
        train_candidate(plan, 99, rows, targets, candidate_factory=factory)
    with pytest.raises(ValueError):
        train_candidate(
            replace(plan, parameter_count=100),
            7,
            rows,
            targets,
            candidate_factory=factory,
        )
    assert factory.calls == []


def test_public_train_candidate_checks_inner_tuple_shape_before_cells():
    class CountedRow(tuple):
        visits = 0

        def __iter__(self):
            type(self).visits += 1
            return super().__iter__()

    rows = (CountedRow((0.0,) * 7),) + ((0.0,) * 8,) * 152

    class NoCreate:
        calls = 0

        def create(self, plan, seed):
            type(self).calls += 1
            raise RuntimeError("should remain uncalled for a malformed row")

    with pytest.raises(ValueError):
        train_candidate(
            _manifest().candidates[0],
            7,
            rows,
            (0.0,) * 153,
            candidate_factory=NoCreate(),
        )
    assert CountedRow.visits == 0
    assert NoCreate.calls == 0


def test_public_checkpoint_rejects_extra_keys_before_key_traversal():
    class CountedKey(str):
        visits = 0

        def __hash__(self):
            return 7

        def __eq__(self, other):
            type(self).visits += 1
            return super().__eq__(other)

    class InvalidCheckpointModel:
        def train_step(self, inputs, targets, learning_rate):
            return type("Trace", (), {"loss": 0.0})()

        def predict(self, inputs):
            return [[0.0] for _ in inputs]

        def to_checkpoint(self):
            document = {
                "format": "coding-adventures-dense",
                "version": 1,
                "step": 0,
                "layers": [],
            }
            for i in range(32):
                document[CountedKey(f"extra-{i}")] = 0
            CountedKey.visits = 0
            return document

    class InvalidCheckpointFactory:
        def create(self, plan, seed):
            return InvalidCheckpointModel()

    attempt = train_candidate(
        _manifest().candidates[0],
        7,
        ((0.0,) * 8,) * 153,
        (0.0,) * 153,
        candidate_factory=InvalidCheckpointFactory(),
    )
    assert attempt.status == "failed"
    assert CountedKey.visits == 0


def test_public_train_candidate_has_exact_updates_cost_and_only_checkpoint_slots():
    rows = tuple((index / 200.0,) + (0.0,) * 7 for index in range(153))
    residuals = tuple((index - 76) / 100.0 for index in range(153))
    factory = _Factory()
    attempt = train_candidate(
        _manifest().candidates[0],
        7,
        rows,
        residuals,
        candidate_factory=factory,
    )
    assert attempt.status == "success"
    assert (attempt.completed_updates, attempt.attempted_updates) == (256, 256)
    assert (attempt.matrix_macs_lower, attempt.matrix_macs_upper) == (262_144, 262_144)
    assert attempt.parameter_payload_bytes == 72
    assert tuple(slot.step for slot in attempt.checkpoints) == (0, 128, 256)
    assert all(
        slot.canonical_json_bytes == len(slot.document_json)
        and isinstance(slot.document_json, bytes)
        and hashlib.sha256(slot.document_json).hexdigest() == slot.sha256
        and json.loads(slot.document_json) is not None
        and json.dumps(
            json.loads(slot.document_json),
            sort_keys=True,
            separators=(",", ":"),
            allow_nan=False,
        ).encode("utf-8")
        == slot.document_json
        and slot.parity == "pass"
        for slot in attempt.checkpoints
    )
    assert attempt.unreached_checkpoint_steps == ()
    assert attempt.failed_checkpoint_step is None
    assert factory.calls == [("linear", 7)]


def test_public_train_candidate_uses_fixed_cyclic_minibatch_row_order():
    class RecordingNetwork:
        def __init__(self, seed):
            self.model = DenseNetwork.seeded([8, 1], ["linear"], seed)
            self.batch_ids = []

        def train_step(self, inputs, targets, learning_rate):
            self.batch_ids.append(tuple(round(row[0] * 153) for row in inputs))
            return self.model.train_step(inputs, targets, learning_rate)

        def predict(self, inputs):
            return self.model.predict(inputs)

        def to_checkpoint(self):
            return self.model.to_checkpoint()

    class RecordingFactory:
        def __init__(self):
            self.model = None

        def create(self, plan, seed):
            self.model = RecordingNetwork(seed)
            return self.model

    rows = tuple((index / 153.0,) + (0.0,) * 7 for index in range(153))
    factory = RecordingFactory()
    train_candidate(
        _manifest().candidates[0], 7, rows, (0.0,) * 153, candidate_factory=factory
    )
    assert len(factory.model.batch_ids) == 256
    assert factory.model.batch_ids[0] == tuple(range(32))
    assert factory.model.batch_ids[1] == tuple(range(32, 64))
    assert factory.model.batch_ids[4] == tuple(range(128, 153)) + tuple(range(7))
    assert factory.model.batch_ids[255] == tuple(range(51, 83))


def test_shuffling_train_residuals_preserves_multiset_and_changes_checkpoint():
    row_ids = tuple(f"train-{index:03d}" for index in range(153))
    targets_by_id = {
        row_id: (index - 76) / 100.0 for index, row_id in enumerate(row_ids)
    }
    permuted_ids = tuple(shuffled(731, row_ids))
    shuffled_targets = tuple(targets_by_id[row_id] for row_id in permuted_ids)
    residuals = tuple(targets_by_id[row_id] for row_id in row_ids)
    assert sorted(shuffled_targets) == sorted(residuals)
    assert any(
        left != right for left, right in zip(residuals, shuffled_targets, strict=True)
    )
    rows = tuple((index / 200.0,) + (0.0,) * 7 for index in range(153))
    first = train_candidate(
        _manifest().candidates[0], 7, rows, residuals, candidate_factory=_Factory()
    )
    shuffled_attempt = train_candidate(
        _manifest().candidates[0],
        7,
        rows,
        shuffled_targets,
        candidate_factory=_Factory(),
    )
    assert first.checkpoints != shuffled_attempt.checkpoints


def test_public_train_candidate_keeps_checkpoint_drift_as_failure():
    class DriftingNetwork:
        def __init__(self, seed):
            self.model = DenseNetwork.seeded([8, 1], ["linear"], seed)

        def train_step(self, inputs, targets, learning_rate):
            return self.model.train_step(inputs, targets, learning_rate)

        def predict(self, inputs):
            return self.model.predict(inputs)

        def to_checkpoint(self):
            document = self.model.to_checkpoint()
            if document["step"] == 128:
                document["layers"][0]["biases"][0] += 0.25
            return document

    class DriftFactory:
        def create(self, plan, seed):
            return DriftingNetwork(seed)

    attempt = train_candidate(
        _manifest().candidates[0],
        7,
        ((0.0,) * 8,) * 153,
        (0.5,) * 153,
        candidate_factory=DriftFactory(),
    )
    assert attempt.status == "failed"
    assert attempt.completed_updates <= attempt.attempted_updates


def test_public_train_candidate_reports_failure_cost_bounds_and_unreached_slots():
    class FailingNetwork:
        def __init__(self, seed):
            self.model = DenseNetwork.seeded([8, 1], ["linear"], seed)
            self.updates = 0

        def train_step(self, inputs, targets, learning_rate):
            self.updates += 1
            if self.updates == 5:
                raise RuntimeError("bounded injected update failure")
            return self.model.train_step(inputs, targets, learning_rate)

        def predict(self, inputs):
            return self.model.predict(inputs)

        def to_checkpoint(self):
            return self.model.to_checkpoint()

    class FailingFactory:
        def create(self, plan, seed):
            return FailingNetwork(seed)

    attempt = train_candidate(
        _manifest().candidates[0],
        7,
        ((0.0,) * 8,) * 153,
        (0.5,) * 153,
        candidate_factory=FailingFactory(),
    )
    assert attempt.status == "failed"
    assert (attempt.completed_updates, attempt.attempted_updates) == (4, 5)
    assert (attempt.matrix_macs_lower, attempt.matrix_macs_upper) == (4096, 5120)
    assert tuple(slot.step for slot in attempt.checkpoints) == (0,)
    assert attempt.failed_checkpoint_step is None
    assert attempt.unreached_checkpoint_steps == (128, 256)


def test_public_score_accepts_exact_seed_major_key_expansion():
    base_keys = tuple(
        ("p03", start, offset)
        for start, steps in ((36, 3), (84, 12), (144, 36))
        for offset in range(steps)
    )
    keys = base_keys * 3
    errors = (0.25,) * len(keys)
    request = ScoreInput("validation", "linear", (7, 17, 27), keys, errors)
    result = score_errors(request)
    assert result.count == 153
    assert request.paired_keys[:51] == base_keys
    assert request.paired_keys[51:102] == base_keys
    assert request.paired_keys[102:] == base_keys
    assert result.mae == pytest.approx(0.25, abs=1e-12, rel=0)


def test_run_panel_reports_manifest_identity_and_exact_seed_major_score_blocks():
    scorer = _Scorer()
    report = _run(scorer=scorer)
    manifest = _manifest()
    assert (
        report.manifest_version,
        report.source_identity,
        report.generator_version,
        report.preprocessing_identity,
    ) == (
        manifest.version,
        manifest.source_identity,
        manifest.generator_version,
        manifest.preprocessing_identity,
    )
    network_score = next(
        call
        for call in scorer.calls
        if call.family == "tanh4" and call.split == "validation"
    )
    assert network_score.seeds == (7, 17, 27)
    assert len(network_score.paired_keys) == 153
    assert network_score.paired_keys[:51] == network_score.paired_keys[51:102]
    assert network_score.paired_keys[51:102] == network_score.paired_keys[102:]
    simple_score = next(
        call
        for call in scorer.calls
        if call.family == "carry-forward" and call.split == "validation"
    )
    assert simple_score.absolute_errors[:51] == simple_score.absolute_errors[51:102]
    assert simple_score.absolute_errors[51:102] == simple_score.absolute_errors[102:]


def test_run_panel_rejects_malformed_manifest_and_wrong_fixture_order_before_factory():
    factory = _Factory()
    manifest = _manifest()
    with pytest.raises(TypeError):
        run_panel(
            object(),
            task_loader=lambda _manifest: _fixtures(),
            projector=_Projector(),
            candidate_factory=factory,
            scorer=_Scorer(),
        )
    with pytest.raises(ValueError):
        _run(replace(manifest, preprocessing_identity="unknown/v999"), factory=factory)
    assert factory.calls == []
    with pytest.raises(ValueError):
        _run(replace(manifest, gaps=manifest.gaps[:-1]), factory=factory)
    with pytest.raises(ValueError):
        _run(replace(manifest, series=manifest.series[:-1]), factory=factory)
    with pytest.raises(ValueError):
        _run(
            replace(
                manifest,
                candidates=(replace(manifest.candidates[0], parameter_count=10),)
                + manifest.candidates[1:],
            ),
            factory=factory,
        )
    malformed_config = replace(manifest.series[0].config, seed=999)
    with pytest.raises(ValueError):
        _run(
            replace(
                manifest,
                series=(SeriesPlan(malformed_config),) + manifest.series[1:],
            ),
            factory=factory,
        )
    with pytest.raises(ValueError):
        _run(
            replace(manifest, series=(SeriesPlan(None),) + manifest.series[1:]),
            factory=factory,
        )
    reordered_config = replace(manifest.series[0].config, series_id="p09")
    with pytest.raises(ValueError):
        _run(
            replace(
                manifest,
                series=(SeriesPlan(reordered_config),) + manifest.series[1:],
            ),
            factory=factory,
        )
    bad_dropout = replace(
        manifest.series[0].config,
        dropout_events=(DropoutEvent("T4", 82, 2),),
    )
    with pytest.raises(ValueError):
        _run(
            replace(
                manifest,
                series=(SeriesPlan(bad_dropout),) + manifest.series[1:],
            ),
            factory=factory,
        )

    def wrong_order(_manifest):
        return tuple(reversed(_fixtures()))

    with pytest.raises(ValueError):
        _run(factory=factory, loader=wrong_order)
    assert factory.calls == []


def test_run_panel_rejects_bad_collaborator_and_fixture_records_before_training():
    factory = _Factory()
    with pytest.raises(TypeError):
        run_panel(
            _manifest(),
            task_loader=object(),
            projector=_Projector(),
            candidate_factory=factory,
            scorer=_Scorer(),
        )
    with pytest.raises(ValueError):
        _run(factory=factory, loader=lambda _manifest: ())
    fixtures = list(_fixtures())
    fixtures[0] = replace(fixtures[0], rows=fixtures[0].rows[:-1])
    with pytest.raises(ValueError):
        _run(factory=factory, loader=lambda _manifest: tuple(fixtures))
    altered = list(_fixtures())
    altered[0] = replace(altered[0], source_id="caller-claimed-other-content")
    with pytest.raises(ValueError):
        _run(factory=factory, loader=lambda _manifest: tuple(altered))
    assert factory.calls == []


def test_run_panel_rejects_malformed_projector_output_and_scaler():
    class BadProjection(_Projector):
        def project_gap(self, example, **kwargs):
            return object()

    with pytest.raises(ValueError):
        _run(projector=BadProjection())

    class BadScaler(_Projector):
        def fit_scaler(self, gaps):
            return object()

    with pytest.raises(TypeError):
        _run(projector=BadScaler())

    class BadTransform(_Projector):
        def transform(self, gap, scaler):
            return object()

    with pytest.raises(ValueError):
        _run(projector=BadTransform())


def test_run_panel_marks_all_failed_candidates_ineligible_without_test_scoring():
    class AllFailFactory:
        def create(self, plan, seed):
            raise RuntimeError("candidate unavailable")

    scorer = _Scorer()
    report = _run(factory=AllFailFactory(), scorer=scorer)
    assert len(report.attempts) == 9
    assert all(attempt.status == "failed" for attempt in report.attempts)
    assert report.locked_network_family is None
    assert tuple(call.split for call in scorer.calls).count("test") == 1
    assert (
        max(i for i, call in enumerate(scorer.calls) if call.split == "validation")
        < len(scorer.calls) - 1
    )


@pytest.mark.parametrize(
    "score_factory",
    ("wrong-count", "nan", "negative", "boolean", "wrong-type"),
)
def test_run_panel_rejects_invalid_scorer_summary_before_report_selection(
    score_factory,
):
    class InvalidScoreFactory:
        def create(self, plan, seed):
            raise RuntimeError("avoid training for scorer boundary test")

    class WrongCountScorer:
        def score(self, request):
            return ScoreSummary(len(request.absolute_errors) - 1, 1.0, 1.0)

    class NonfiniteScorer:
        def score(self, request):
            return ScoreSummary(len(request.absolute_errors), math.nan, math.inf)

    class NegativeScorer:
        def score(self, request):
            return ScoreSummary(len(request.absolute_errors), -1.0, 0.5)

    class BooleanScorer:
        def score(self, request):
            return ScoreSummary(len(request.absolute_errors), True, 0.5)

    class WrongTypeScorer:
        def score(self, request):
            return object()

    scorer = {
        "wrong-count": WrongCountScorer,
        "nan": NonfiniteScorer,
        "negative": NegativeScorer,
        "boolean": BooleanScorer,
        "wrong-type": WrongTypeScorer,
    }[score_factory]()
    with pytest.raises((TypeError, ValueError)):
        _run(factory=InvalidScoreFactory(), scorer=scorer)


def test_run_panel_preserves_all_five_fixture_source_ids():
    class NoTrainingFactory:
        def create(self, plan, seed):
            raise RuntimeError("avoid training for source identity count test")

    report = _run(factory=NoTrainingFactory())
    assert report.source_ids == tuple(fixture.source_id for fixture in _fixtures())


def test_run_panel_rejects_projected_abstention_in_fixed_validation_panel():
    class AbstainingProjector(_Projector):
        def project_gap(
            self, example, *, series_id, gap_start_step, assignment, anchor
        ):
            if assignment.group != "train":
                return ProjectedGap(assignment.group, (None,) * example.gap_steps)
            return super().project_gap(
                example,
                series_id=series_id,
                gap_start_step=gap_start_step,
                assignment=assignment,
                anchor=anchor,
            )

    with pytest.raises(ValueError):
        _run(projector=AbstainingProjector())


def test_run_panel_refuses_when_fixed_training_labels_are_unusable():
    class NoUsableTrainingRows(_Projector):
        def fit_scaler(self, gaps):
            return FeatureScaler((0.0,) * 8, (1.0,) * 8)

        def transform(self, gap, scaler):
            return ScaledGap(gap.split, (None,) * len(gap.rows))

    with pytest.raises(ValueError):
        _run(projector=NoUsableTrainingRows())


def test_run_panel_uses_exact_validation_tie_break_before_test_scoring():
    class EqualScorer:
        def __init__(self):
            self.calls = []

        def score(self, request):
            self.calls.append(request)
            return ScoreSummary(len(request.absolute_errors), 1.0, 1.0)

    scorer = EqualScorer()
    report = _run(scorer=scorer)
    assert report.locked_simple_family == "carry-forward"
    assert report.locked_network_family == "tanh4"
    assert max(
        i for i, call in enumerate(scorer.calls) if call.split == "validation"
    ) < min(i for i, call in enumerate(scorer.calls) if call.split == "test")


def test_run_panel_projects_label_scrubbed_inputs_and_fits_only_training_rows():
    projector = _Projector()
    report = _run(projector=projector)
    assert report.scaler is not None
    assert len(projector.examples) == 15
    assert all(
        example.targets == (None,) * example.gap_steps for example in projector.examples
    )
    assert all(
        example.label_available == (False,) * example.gap_steps
        for example in projector.examples
    )
    assert projector.fit_groups == [("train",) * 9]


def test_run_panel_records_full_cost_matrix_and_validation_lock_before_test_scores():
    scorer = _Scorer(reverse_test=True)
    report = _run(scorer=scorer)
    expected = {"linear": 262_144, "tanh4": 1_245_184, "tanh8": 2_490_368}
    expected_payload = {"linear": 72, "tanh4": 328, "tanh8": 648}
    assert len(report.attempts) == 9
    for attempt in report.attempts:
        assert attempt.status == "success"
        assert attempt.matrix_macs_lower == expected[attempt.candidate_name]
        assert attempt.matrix_macs_upper == expected[attempt.candidate_name]
        assert (
            attempt.parameter_payload_bytes == expected_payload[attempt.candidate_name]
        )
    assert report.scaler_numeric_payload_bytes == 128
    assert report.locked_simple_family in {"carry-forward", "neighbor-change", "linear"}
    assert report.locked_network_family in {"tanh4", "tanh8"}
    splits = tuple(call.split for call in scorer.calls)
    assert "validation" in splits and "test" in splits
    last_validation = max(
        index for index, split in enumerate(splits) if split == "validation"
    )
    first_test = min(index for index, split in enumerate(splits) if split == "test")
    assert last_validation < first_test


def test_test_score_reversal_cannot_change_validation_family_lock():
    normal = _run(scorer=_Scorer())
    reversed_test = _run(scorer=_Scorer(reverse_test=True))
    assert reversed_test.locked_simple_family == normal.locked_simple_family
    assert reversed_test.locked_network_family == normal.locked_network_family
    assert reversed_test.simple_validation_scores == normal.simple_validation_scores
    assert reversed_test.network_validation_scores == normal.network_validation_scores
    assert reversed_test.test_scores != normal.test_scores


def test_run_panel_refuses_unsupported_backend_and_budget_before_factory_work():
    factory = _Factory()
    panel = _manifest()
    bad_candidate = replace(panel.candidates[0], backend="accelerator")
    bad_backend = replace(panel, candidates=(bad_candidate,) + panel.candidates[1:])
    with pytest.raises(ValueError):
        _run(bad_backend, factory=factory)
    assert factory.calls == []
    too_small = replace(panel, max_matrix_macs=2_490_367)
    with pytest.raises(ValueError):
        _run(too_small, factory=factory)
    assert factory.calls == []


def test_run_panel_retains_failed_seed_and_marks_family_ineligible():
    class OneSeedFailure(_Factory):
        def create(self, plan, seed):
            self.calls.append((plan.name, seed))
            if plan.name == "tanh4" and seed == 17:
                raise RuntimeError("independent candidate failure")
            return DenseNetwork.seeded(list(plan.widths), list(plan.activations), seed)

    report = _run(factory=OneSeedFailure())
    tanh4 = tuple(
        attempt for attempt in report.attempts if attempt.candidate_name == "tanh4"
    )
    assert tuple(attempt.seed for attempt in tanh4) == (7, 17, 27)
    assert tuple(attempt.status for attempt in tanh4) == (
        "success",
        "failed",
        "success",
    )
    assert "tanh4" not in dict(report.network_validation_scores)
    assert report.locked_simple_family is not None


def test_run_panel_repeats_deterministically_and_declares_unmeasured_host_metrics():
    first = _run()
    second = _run()
    assert first == second
    assert set(first.not_measured) == {"object_size", "runtime", "clock", "rss"}
