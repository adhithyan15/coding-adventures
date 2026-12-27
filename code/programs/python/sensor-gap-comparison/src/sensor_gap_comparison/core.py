"""Validated fixed-panel scoring and native training operations."""

from __future__ import annotations

import hashlib
import json
import math

from neural_framework import DenseNetwork
from sensor_gap_baseline import FeatureScaler, ProjectedGap, ScaledGap
from sensor_gap_task import (
    Fixture,
    GeneratorConfig,
    SplitAssignment,
    generate_fixture,
    mask_gap,
    split_synthetic_fixtures,
    task_manifest,
)

from sensor_gap_comparison import (
    CandidateAttempt,
    CandidatePlan,
    CheckpointSlot,
    PanelManifest,
    PanelReport,
    ScoreInput,
    ScoreSummary,
    SeriesPlan,
)

_GAPS = ((36, 3, 35), (84, 12, 81), (144, 36, 143))
_SEEDS = (7, 17, 27)
_PROFILES = (
    ("linear", (8, 1), ("linear",), 9),
    ("tanh4", (8, 4, 1), ("tanh", "linear"), 41),
    ("tanh8", (8, 8, 1), ("tanh", "linear"), 81),
)
_MAX_CHECKPOINT_BYTES = 8_192


def _finite(value: object, field: str) -> float:
    if isinstance(value, bool) or not isinstance(value, (float, int)):
        raise TypeError(f"{field} must be a finite number")
    try:
        result = float(value)
    except OverflowError as error:
        raise ValueError(f"{field} must be finite") from error
    if not math.isfinite(result):
        raise ValueError(f"{field} must be finite")
    return result


def _valid_manifest(manifest: PanelManifest) -> None:
    if not isinstance(manifest, PanelManifest):
        raise TypeError("manifest must be a PanelManifest")
    if (
        manifest.version,
        manifest.generator_version,
        manifest.source_identity,
        manifest.preprocessing_identity,
    ) != (
        1,
        task_manifest().version,
        "sensor-gap-task/synthetic-v1/panel-v1",
        "sensor-gap-baseline/features-v1/population-v1",
    ):
        raise ValueError("unknown panel identity")
    if type(manifest.version) is not int or type(manifest.generator_version) is not int:
        raise TypeError("manifest versions must be integers")
    if (
        not isinstance(manifest.series, tuple)
        or len(manifest.series) != 5
        or not isinstance(manifest.gaps, tuple)
        or len(manifest.gaps) != 3
        or not isinstance(manifest.candidates, tuple)
        or len(manifest.candidates) != 3
    ):
        raise ValueError("manifest tuple shape is not canonical")
    if (
        tuple((g.start_step, g.gap_steps, g.anchor_step) for g in manifest.gaps)
        != _GAPS
    ):
        raise ValueError("manifest gaps are not canonical")
    if any(not isinstance(item, SeriesPlan) for item in manifest.series):
        raise ValueError("manifest series records must be SeriesPlan values")
    configs = tuple(item.config for item in manifest.series)
    if any(not isinstance(config, GeneratorConfig) for config in configs):
        raise ValueError("manifest series must contain generator configs")
    if tuple(config.series_id for config in configs) != tuple(
        f"p{i:02d}" for i in range(5)
    ):
        raise ValueError("manifest series order is not canonical")
    for i, config in enumerate(configs):
        if (
            config.seed,
            config.rows_per_series,
            config.temperature_offsets_millicelsius,
            config.humidity_offsets_millipercent,
            config.pulses,
            config.noise_millicelsius,
            config.t4_outage_threshold_millicelsius,
        ) != (
            101 + i,
            192,
            (100 * i,) * 9,
            (-200 * i,) * 9,
            (),
            0 if i == 0 else 30,
            None,
        ):
            raise ValueError("manifest generator configs must match the fixed panel")
        if len(config.dropout_events) != 2 or tuple(
            (e.channel, e.start_step, e.duration_steps) for e in config.dropout_events
        ) != (("T4", 82, 2), ("RH_4", 82, 2)):
            raise ValueError("manifest dropouts must be canonical")
    actual = tuple(
        (p.name, p.widths, p.activations, p.parameter_count, p.seeds, p.backend)
        for p in manifest.candidates
    )
    expected = tuple(
        (name, widths, acts, count, _SEEDS, "native")
        for name, widths, acts, count in _PROFILES
    )
    if actual != expected or (
        manifest.learning_rate,
        manifest.updates,
        manifest.batch_size,
        manifest.max_matrix_macs,
    ) != (0.01, 256, 32, 2_490_368):
        raise ValueError("candidate architecture or training budget is not canonical")


def score_errors(score_input: ScoreInput) -> ScoreSummary:
    if not isinstance(score_input, ScoreInput):
        raise TypeError("score input must be a ScoreInput")
    if score_input.split not in ("validation", "test"):
        raise ValueError("score input must identify validation or test")
    if (
        not isinstance(score_input.seeds, tuple)
        or not isinstance(score_input.paired_keys, tuple)
        or not isinstance(score_input.absolute_errors, tuple)
        or len(score_input.paired_keys) != len(score_input.absolute_errors)
        or not score_input.absolute_errors
    ):
        raise ValueError("score input must contain aligned bounded tuples")
    if len(score_input.absolute_errors) > 153:
        raise ValueError("score input exceeds fixed panel cap")
    vals = tuple(_finite(v, "absolute error") for v in score_input.absolute_errors)
    if any(v < 0 for v in vals):
        raise ValueError("absolute errors cannot be negative")
    return ScoreSummary(
        len(vals),
        math.fsum(vals) / len(vals),
        sorted(vals)[math.ceil(0.95 * len(vals)) - 1],
    )


def _score_with(scorer: object, request: ScoreInput) -> ScoreSummary:
    """Validate an injected score summary before it can affect a family lock."""
    result = scorer.score(request)
    if not isinstance(result, ScoreSummary):
        raise TypeError("scorer must return a ScoreSummary")
    if type(result.count) is not int or result.count != len(request.absolute_errors):
        raise ValueError("scorer count must match the request exactly")
    try:
        mae = _finite(result.mae, "scorer MAE")
        p95 = _finite(result.p95, "scorer p95")
    except (TypeError, ValueError) as error:
        raise ValueError("scorer metrics must be finite nonnegative numbers") from error
    if mae < 0 or p95 < 0:
        raise ValueError("scorer metrics must be finite nonnegative numbers")
    return ScoreSummary(result.count, mae, p95)


def create_native_candidate(candidate_plan: CandidatePlan, seed: int) -> DenseNetwork:
    if (
        not isinstance(candidate_plan, CandidatePlan)
        or type(seed) is not int
        or seed not in _SEEDS
    ):
        raise ValueError("unsupported candidate or seed")
    if (
        candidate_plan.name,
        candidate_plan.widths,
        candidate_plan.activations,
        candidate_plan.parameter_count,
        candidate_plan.backend,
    ) not in tuple((n, w, a, c, "native") for n, w, a, c in _PROFILES):
        raise ValueError("unsupported native candidate")
    return DenseNetwork.seeded(
        list(candidate_plan.widths), list(candidate_plan.activations), seed
    )


def _checkpoint(
    model: DenseNetwork,
    plan: CandidatePlan,
    step: int,
    probes: tuple[tuple[float, ...], ...],
) -> CheckpointSlot:
    widths, activations = plan.widths, plan.activations
    encoded_upper_bound = 512 + plan.parameter_count * 32
    if encoded_upper_bound > _MAX_CHECKPOINT_BYTES:
        raise ValueError("checkpoint profile exceeds byte cap")
    document = model.to_checkpoint()
    if (
        type(document) is not dict
        or len(document) != 4
        or any(type(key) is not str or len(key) > 16 for key in document)
        or set(document) != {"format", "version", "step", "layers"}
        or type(document.get("format")) is not str
        or len(document["format"]) > 32
        or document["format"] != "coding-adventures-dense"
        or type(document["version"]) is not int
        or document["version"] != 1
        or type(document["step"]) is not int
        or document["step"] != step
        or type(document["layers"]) is not list
        or len(document["layers"]) > 2
        or len(document["layers"]) != len(widths) - 1
    ):
        raise ValueError("checkpoint header or topology is invalid")
    for index, layer in enumerate(document["layers"]):
        if (
            type(layer) is not dict
            or len(layer) != 3
            or any(type(key) is not str or len(key) > 12 for key in layer)
            or set(layer) != {"activation", "weights", "biases"}
            or type(layer["activation"]) is not str
            or len(layer["activation"]) > 8
            or layer["activation"] != activations[index]
            or type(layer["weights"]) is not list
            or len(layer["weights"]) != widths[index]
            or type(layer["biases"]) is not list
            or len(layer["biases"]) != widths[index + 1]
        ):
            raise ValueError("checkpoint layer shape is invalid")
        for row in layer["weights"]:
            if type(row) is not list or len(row) != widths[index + 1]:
                raise ValueError("checkpoint weight dimensions are invalid")
            for value in row:
                _finite(value, "checkpoint weight")
        for value in layer["biases"]:
            _finite(value, "checkpoint bias")
    encoded = json.dumps(
        document, sort_keys=True, separators=(",", ":"), allow_nan=False
    ).encode("utf-8")
    if len(encoded) > encoded_upper_bound:
        raise ValueError("checkpoint exceeds byte cap")
    decoded = json.loads(
        encoded, parse_constant=lambda value: (_ for _ in ()).throw(ValueError(value))
    )
    replay = DenseNetwork.from_checkpoint(decoded)
    left, right = (
        model.predict([list(row) for row in probes]),
        replay.predict([list(row) for row in probes]),
    )
    parity = (
        "pass"
        if all(abs(a[0] - b[0]) <= 1e-12 for a, b in zip(left, right, strict=True))
        else "drift"
    )
    return CheckpointSlot(
        step, encoded, hashlib.sha256(encoded).hexdigest(), parity, len(encoded)
    )


def _mac_per_update(plan: CandidatePlan) -> int:
    hidden_delta = plan.widths[-2] if len(plan.widths) > 2 else 0
    forward_and_weight_gradients = 2 * sum(
        a * b for a, b in zip(plan.widths[:-1], plan.widths[1:], strict=True)
    )
    per_gradient = 32 * (forward_and_weight_gradients + hidden_delta)
    return 2 * per_gradient


def _train(
    candidate_plan: CandidatePlan,
    seed: int,
    scaled_rows: tuple[tuple[float, ...], ...],
    residual_targets: tuple[float, ...],
    factory: object,
) -> tuple[CandidateAttempt, DenseNetwork | None]:
    if (
        not isinstance(candidate_plan, CandidatePlan)
        or type(seed) is not int
        or seed not in _SEEDS
    ):
        raise ValueError("candidate plan and seed must match the fixed profile")
    if (
        candidate_plan.name,
        candidate_plan.widths,
        candidate_plan.activations,
        candidate_plan.parameter_count,
        candidate_plan.backend,
    ) not in tuple(
        (name, widths, acts, count, "native") for name, widths, acts, count in _PROFILES
    ):
        raise ValueError("candidate plan must match a fixed native architecture")
    if (
        not isinstance(scaled_rows, tuple)
        or len(scaled_rows) != 153
        or not isinstance(residual_targets, tuple)
        or len(residual_targets) != 153
    ):
        raise ValueError("training requires exactly 153 aligned rows")
    if any(type(row) is not tuple or len(row) != 8 for row in scaled_rows):
        raise ValueError("each scaled row must be an immutable eight-value tuple")
    checked_rows = tuple(
        tuple(_finite(x, "feature") for x in row) for row in scaled_rows
    )
    if any(len(row) != 8 for row in checked_rows):
        raise ValueError("training rows require eight values")
    targets = tuple(_finite(v, "target") for v in residual_targets)
    if not callable(getattr(factory, "create", None)):
        raise TypeError("candidate factory must expose create")
    try:
        model = factory.create(candidate_plan, seed)
    except (RuntimeError, ValueError, ArithmeticError, TypeError):
        return CandidateAttempt(
            candidate_plan.name,
            seed,
            "failed",
            0,
            0,
            0,
            0,
            8 * candidate_plan.parameter_count,
            (),
            None,
            (0, 128, 256),
        ), None
    if not isinstance(model, DenseNetwork) and not all(
        callable(getattr(model, name, None))
        for name in ("train_step", "predict", "to_checkpoint")
    ):
        raise TypeError("candidate must implement the native training interface")
    probes = checked_rows[:3]
    slots: list[CheckpointSlot] = []
    completed = attempted = 0
    failure = None
    try:
        slots.append(_checkpoint(model, candidate_plan, 0, probes))
        for step in range(1, 257):
            attempted = step
            indexes = tuple((32 * (step - 1) + j) % 153 for j in range(32))
            trace = model.train_step(
                [list(checked_rows[i]) for i in indexes],
                [[targets[i]] for i in indexes],
                0.01,
            )
            if not math.isfinite(trace.loss):
                raise ValueError("training loss became nonfinite")
            del trace
            completed = step
            if step in (128, 256):
                slots.append(_checkpoint(model, candidate_plan, step, probes))
        status = "success" if all(slot.parity == "pass" for slot in slots) else "failed"
        if status != "success":
            failure = next(slot.step for slot in slots if slot.parity != "pass")
    except (RuntimeError, ValueError, ArithmeticError, TypeError, OverflowError):
        status = "failed"
    per_update = _mac_per_update(candidate_plan)
    lower, upper = completed * per_update, attempted * per_update
    attempt = CandidateAttempt(
        candidate_plan.name,
        seed,
        status,
        completed,
        attempted,
        lower,
        upper,
        8 * candidate_plan.parameter_count,
        tuple(slots),
        failure,
        tuple(s for s in (0, 128, 256) if s not in {slot.step for slot in slots}),
    )
    return attempt, model if status == "success" else None


def train_candidate(
    candidate_plan: CandidatePlan,
    seed: int,
    scaled_rows: tuple[tuple[float, ...], ...],
    residual_targets: tuple[float, ...],
    *,
    candidate_factory: object,
) -> CandidateAttempt:
    return _train(
        candidate_plan, seed, scaled_rows, residual_targets, candidate_factory
    )[0]


def _validate_fixtures(
    fixtures: object, manifest: PanelManifest
) -> tuple[tuple[Fixture, ...], tuple[SplitAssignment, ...]]:
    if (
        not isinstance(fixtures, tuple)
        or len(fixtures) != 5
        or any(not isinstance(f, Fixture) for f in fixtures)
    ):
        raise ValueError("loader must return five fixture records")
    expected = tuple(item.config.series_id for item in manifest.series)
    if tuple(f.series_id for f in fixtures) != expected:
        raise ValueError("fixture order must match manifest")
    if any(len(f.rows) != 192 for f in fixtures):
        raise ValueError("fixture row count differs from manifest")
    for fixture, series_plan in zip(fixtures, manifest.series, strict=True):
        expected_fixture = generate_fixture(series_plan.config)
        if fixture != expected_fixture:
            raise ValueError(
                "fixture content differs from its manifest generator config"
            )
    assignments = split_synthetic_fixtures(fixtures, task_manifest())
    by_id = {a.series_id: a for a in assignments}
    return fixtures, tuple(by_id[f.series_id] for f in fixtures)


def run_panel(
    manifest: PanelManifest,
    *,
    task_loader: object,
    projector: object,
    candidate_factory: object,
    scorer: object,
) -> PanelReport:
    _valid_manifest(manifest)
    if (
        not callable(task_loader)
        or not callable(getattr(projector, "project_gap", None))
        or not callable(getattr(projector, "fit_scaler", None))
        or not callable(getattr(projector, "transform", None))
        or not callable(getattr(candidate_factory, "create", None))
        or not callable(getattr(scorer, "score", None))
    ):
        raise TypeError("all four collaborators are required")
    fixtures, assignments = _validate_fixtures(task_loader(manifest), manifest)
    by_id = {a.series_id: a for a in assignments}
    examples = []
    projected = []
    labels = []
    baseline_predictions: dict[str, dict[str, list[float]]] = {
        "validation": {"carry-forward": [], "neighbor-change": []},
        "test": {"carry-forward": [], "neighbor-change": []},
    }
    for fixture in fixtures:
        assignment = by_id[fixture.series_id]
        for start, steps, anchor_step in _GAPS:
            full = mask_gap(
                fixture.rows, start, steps, task_manifest(), assignment, fixture
            )
            scrubbed = __import__("dataclasses").replace(
                full, targets=(None,) * steps, label_available=(False,) * steps
            )
            anchor = fixture.rows[anchor_step]
            raw = projector.project_gap(
                scrubbed,
                series_id=fixture.series_id,
                gap_start_step=start,
                assignment=assignment,
                anchor=anchor,
            )
            if (
                not isinstance(raw, ProjectedGap)
                or raw.split != assignment.group
                or len(raw.rows) != steps
            ):
                raise ValueError("projector returned a malformed gap")
            examples.append((fixture, assignment, start, steps, anchor, scrubbed, full))
            projected.append(raw)
            if assignment.group != "train":
                labels.append(
                    (
                        assignment.group,
                        fixture.series_id,
                        start,
                        tuple(full.targets),
                        raw,
                    )
                )
                for row in raw.rows:
                    if row is None:
                        raise ValueError("fixed panel baseline unexpectedly abstained")
                    baseline_predictions[assignment.group]["carry-forward"].append(
                        row[0]
                    )
                    baseline_predictions[assignment.group]["neighbor-change"].append(
                        row[0] + row[2]
                    )
    train_raw = tuple(raw for raw in projected if raw.split == "train")
    scaler = projector.fit_scaler(train_raw)
    if not isinstance(scaler, FeatureScaler):
        raise TypeError("projector returned a malformed scaler")
    scaled = tuple(projector.transform(raw, scaler) for raw in projected)
    if any(
        not isinstance(gap, ScaledGap) or len(gap.rows) != len(raw.rows)
        for gap, raw in zip(scaled, projected, strict=True)
    ):
        raise ValueError("projector returned malformed normalized rows")
    train_rows, train_targets = [], []
    for (_, _, _, _, _, scrubbed, full), scaled_gap in zip(
        examples, scaled, strict=True
    ):
        if scrubbed.split == "train":
            for row, target, feature in zip(
                scaled_gap.rows, full.targets, scrubbed.features, strict=True
            ):
                if (
                    row is not None
                    and target is not None
                    and feature.preceding_t4_c is not None
                ):
                    train_rows.append(row)
                    train_targets.append(target - feature.preceding_t4_c)
    if len(train_rows) != 153:
        raise ValueError("expected 153 train labels")
    attempts, models = [], {}
    for candidate in manifest.candidates:
        for seed in candidate.seeds:
            attempt, model = _train(
                candidate,
                seed,
                tuple(train_rows),
                tuple(train_targets),
                candidate_factory,
            )
            attempts.append(attempt)
            if model is not None:
                models[(candidate.name, seed)] = model
    score_results: dict[tuple[str, str], ScoreSummary] = {}
    validation_keys = tuple(
        (sid, start, offset)
        for group, sid, start, ys, _ in labels
        if group == "validation"
        for offset, y in enumerate(ys)
        if y is not None
    )
    test_keys = tuple(
        (sid, start, offset)
        for group, sid, start, ys, _ in labels
        if group == "test"
        for offset, y in enumerate(ys)
        if y is not None
    )
    simple_names = ("carry-forward", "neighbor-change")
    group = "validation"
    gkeys = validation_keys
    for name in simple_names:
        gold = tuple(
            y for g, _, _, ys, _ in labels if g == group for y in ys if y is not None
        )
        errors = tuple(
            abs(p - y)
            for p, y in zip(baseline_predictions[group][name], gold, strict=True)
        )
        score_results[(group, name)] = _score_with(
            scorer, ScoreInput(group, name, _SEEDS, gkeys * 3, errors * 3)
        )
    for candidate in manifest.candidates:
        if not all(
            models.get((candidate.name, seed)) is not None for seed in candidate.seeds
        ):
            continue
        family_errors = []
        for seed in candidate.seeds:
            model = models[(candidate.name, seed)]
            for ggroup, sid, start, ys, raw in labels:
                if ggroup != group:
                    continue
                sg = next(
                    transformed
                    for transformed, item in zip(scaled, projected, strict=True)
                    if item is raw
                )
                predictions = model.predict(
                    [list(row) for row in sg.rows if row is not None]
                )
                example = next(
                    ex for ex in examples if ex[0].series_id == sid and ex[2] == start
                )
                preceding = example[6].features[0].preceding_t4_c
                family_errors.extend(
                    abs(preceding + pred[0] - y)
                    for pred, y in zip(predictions, ys, strict=True)
                    if y is not None
                )
        score_results[(group, candidate.name)] = _score_with(
            scorer,
            ScoreInput(
                group,
                candidate.name,
                candidate.seeds,
                gkeys * len(candidate.seeds),
                tuple(family_errors),
            ),
        )
    simple_scores = tuple(
        (name, score_results[("validation", name)]) for name in simple_names
    )
    linear_score = score_results.get(("validation", "linear"))
    linear_scores = (linear_score,) if linear_score is not None else ()
    simple_options = list(simple_scores)
    if linear_score is not None and all(
        a.status == "success" for a in attempts if a.candidate_name == "linear"
    ):
        simple_options.append(("linear", linear_score))
    locked_simple = min(
        simple_options,
        key=lambda x: (x[1].mae, 0 if x[0] in simple_names else 9, x[0].encode()),
    ).__getitem__(0)
    network_scores = tuple(
        (name, score_results[("validation", name)])
        for name in ("tanh4", "tanh8")
        if ("validation", name) in score_results
        and all(a.status == "success" for a in attempts if a.candidate_name == name)
    )
    locked_network = (
        min(
            network_scores,
            key=lambda x: (x[1].mae, 41 if x[0] == "tanh4" else 81, x[0].encode()),
        )[0]
        if network_scores
        else None
    )
    gold_test = tuple(
        y for g, _, _, ys, _ in labels if g == "test" for y in ys if y is not None
    )
    for name in (locked_simple, locked_network):
        if name is None:
            continue
        if name in simple_names:
            errors = tuple(
                abs(p - y)
                for p, y in zip(
                    baseline_predictions["test"][name], gold_test, strict=True
                )
            )
            score_results[("test", name)] = _score_with(
                scorer,
                ScoreInput("test", name, _SEEDS, test_keys * 3, errors * 3),
            )
        else:
            model_errors = []
            candidate = next(item for item in manifest.candidates if item.name == name)
            for seed in candidate.seeds:
                model = models[(name, seed)]
                for ggroup, sid, start, ys, raw in labels:
                    if ggroup != "test":
                        continue
                    sg = next(
                        transformed
                        for transformed, item in zip(scaled, projected, strict=True)
                        if item is raw
                    )
                    predictions = model.predict(
                        [list(row) for row in sg.rows if row is not None]
                    )
                    example = next(
                        ex
                        for ex in examples
                        if ex[0].series_id == sid and ex[2] == start
                    )
                    preceding = example[6].features[0].preceding_t4_c
                    model_errors.extend(
                        abs(preceding + pred[0] - y)
                        for pred, y in zip(predictions, ys, strict=True)
                        if y is not None
                    )
            score_results[("test", name)] = _score_with(
                scorer,
                ScoreInput(
                    "test",
                    name,
                    candidate.seeds,
                    test_keys * len(candidate.seeds),
                    tuple(model_errors),
                ),
            )
    tests = tuple(
        (name, score_results[("test", name)])
        for name in (locked_simple, locked_network)
        if name is not None and ("test", name) in score_results
    )
    return PanelReport(
        tuple(attempts),
        manifest.version,
        manifest.source_identity,
        manifest.generator_version,
        manifest.preprocessing_identity,
        simple_scores,
        linear_scores,
        network_scores,
        locked_simple,
        locked_network,
        tests,
        scaler,
        tuple(f.source_id for f in fixtures),
        128,
        ("object_size", "runtime", "clock", "rss"),
    )
