"""Public feature/scaler regressions frozen before implementation."""

from __future__ import annotations

import math
import unittest
from dataclasses import FrozenInstanceError

from sensor_gap_task import MaskedExample, ModelFeatures, SensorRow, SplitAssignment

import sensor_gap_baseline as baseline


def _assignment(series_id: str = "office-a", group: str = "train") -> SplitAssignment:
    return SplitAssignment(series_id, group, 0, 200, 36, 197)


def _anchor(*, step: int = 97, series_id: str = "office-a", outdoor: float = 25.0) -> SensorRow:
    return SensorRow(
        series_id,
        step,
        (10.0, 20.0, 30.0, 20.0, 40.0, outdoor, 30.0, 35.0, 40.0),
        (40.0, 40.0, 40.0, 50.0, 50.0, outdoor, 50.0, 50.0, 50.0),
    )


def _example(
    length: int = 3,
    *,
    targets: tuple[float | None, ...] | None = None,
    context: bool = True,
    split: str = "train",
) -> MaskedExample:
    """Build an independent observed-channel vector at one fixed anchor."""
    current = (8.0, 20.0, 32.0, 46.0, None, None, None)
    humidity = (41.0, 43.0, None, 49.0, None, None, None)
    features = tuple(
        ModelFeatures(
            current + humidity,
            20.0 if context else None,
            3 + offset if context else None,
        )
        for offset in range(length)
    )
    labels = targets if targets is not None else (21.0,) * length
    return MaskedExample(
        features,
        labels,
        tuple(value is not None for value in labels),
        ("T4", "RH_4"),
        split,
        length,
    )


class FeatureProjectionContract(unittest.TestCase):
    """Call public operations and compare them to literal expected values."""

    def test_public_exports_and_hand_calculated_projection_vector(self) -> None:
        for name in ("ProjectedGap", "FeatureScaler", "project_gap", "fit_scaler", "transform"):
            self.assertTrue(hasattr(baseline, name), f"missing public export: {name}")
        projected = baseline.project_gap(
            _example(),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=_anchor(),
        )
        self.assertEqual(projected.split, "train")
        self.assertEqual(projected.rows[0], (20.0, 3.0, 1.0, 1.0, 6.0, 2.0, -1.0, 2.0))

    def test_no_context_abstains_and_context_without_anchor_uses_zero_summaries(self) -> None:
        no_context = baseline.project_gap(
            _example(context=False),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
        )
        self.assertEqual(no_context.rows, (None, None, None))
        without_anchor = baseline.project_gap(
            _example(),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
        )
        self.assertEqual(without_anchor.rows[0], (20.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0))

    def test_common_prefix_is_stable_for_all_gap_lengths_and_label_changes(self) -> None:
        projections = tuple(
            baseline.project_gap(
                _example(length, targets=(21.0,) * length),
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment(),
                anchor=_anchor(outdoor=25.0),
            )
            for length in (3, 12, 36)
        )
        changed = baseline.project_gap(
            _example(36, targets=(55.0,) * 36),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=_anchor(outdoor=-40.0),
        )
        self.assertEqual(projections[0].rows, projections[1].rows[:3])
        self.assertEqual(projections[1].rows, projections[2].rows[:12])
        self.assertEqual(projections[2].rows, changed.rows)

    def test_wrong_anchor_series_step_and_cross_split_are_rejected(self) -> None:
        invoke = baseline.project_gap
        with self.assertRaises(ValueError):
            invoke(
                _example(), series_id="office-a", gap_start_step=100,
                assignment=_assignment(), anchor=_anchor(step=99)
            )
        with self.assertRaises(ValueError):
            invoke(
                _example(), series_id="office-a", gap_start_step=100,
                assignment=_assignment("office-b"), anchor=_anchor()
            )
        with self.assertRaises(ValueError):
            invoke(
                _example(split="validation"), series_id="office-a",
                gap_start_step=100, assignment=_assignment(), anchor=_anchor()
            )

    def test_population_scaler_uses_training_rows_and_unit_scale_for_constants(self) -> None:
        gaps = (
            baseline.ProjectedGap(
                "train",
                (
                    (20.0, 3.0, 1.0, 0.0, 0.0, 2.0, -1.0, 2.0),
                    (20.0, 4.0, 1.0, 0.0, 0.0, 2.0, -1.0, 2.0),
                    (20.0, 5.0, 1.0, 0.0, 0.0, 2.0, -1.0, 2.0),
                ),
            ),
        )
        scaler = baseline.fit_scaler(gaps)
        self.assertEqual(scaler.means[1], 4.0)
        self.assertAlmostEqual(scaler.scales[1], math.sqrt(2.0 / 3.0))
        self.assertEqual(scaler.scales[0], 1.0)

    def test_fit_rejects_nontraining_empty_and_oversized_inputs(self) -> None:
        with self.assertRaises(ValueError):
            baseline.fit_scaler(())
        validation = baseline.ProjectedGap(
            "validation",
            ((20.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),) * 3,
        )
        with self.assertRaises(ValueError):
            baseline.fit_scaler((validation,))
        too_many_rows = (baseline.ProjectedGap("train", (None,) * 36),) * 278
        with self.assertRaises(ValueError):
            baseline.fit_scaler(too_many_rows)

    def test_transform_keeps_abstentions_order_and_fitted_state(self) -> None:
        scaler = baseline.FeatureScaler((0.0,) * 8, (1.0,) * 8)
        projected = baseline.ProjectedGap(
            "test", (None, (20.0, 71.0, 110.0, 100.0, 110.0, -110.0, 100.0, 220.0))
        )
        transformed = baseline.transform(projected, scaler)
        self.assertEqual(transformed.split, "test")
        self.assertEqual(transformed.rows, projected.rows)
        with self.assertRaises(FrozenInstanceError):
            scaler.means = (1.0,) * 8

    def test_mixed_split_fit_rejected_and_heldout_transform_does_not_refit(self) -> None:
        training = baseline.ProjectedGap(
            "train", ((20.0, 3.0, 1.0, 0.0, 0.0, 2.0, -1.0, 2.0),) * 3
        )
        held_out = baseline.ProjectedGap(
            "test", ((60.0, 71.0, 110.0, 100.0, 110.0, 110.0, 100.0, 220.0),) * 3
        )
        with self.assertRaises(ValueError):
            baseline.fit_scaler((training, held_out))
        scaler = baseline.fit_scaler((training,))
        old_state = (scaler.means, scaler.scales)
        baseline.transform(held_out, scaler)
        self.assertEqual((scaler.means, scaler.scales), old_state)


if __name__ == "__main__":
    unittest.main()
