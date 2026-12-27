"""Public feature/scaler regressions frozen before implementation."""

from __future__ import annotations

import math
import sys
import unittest
from dataclasses import FrozenInstanceError, replace

from coding_adventures_test_bootstrap import for_all, gen_int
from sensor_gap_task import MaskedExample, ModelFeatures, SensorRow, SplitAssignment

import sensor_gap_baseline as baseline


def _assignment(
    series_id: str = "office-a", group: str = "train", stop_step: int = 200
) -> SplitAssignment:
    return SplitAssignment(series_id, group, 0, stop_step, 36, stop_step - 3)


def _anchor(
    *,
    step: int = 97,
    series_id: str = "office-a",
    outdoor: float = 25.0,
    rh4: float = 50.0,
    t4: float = 20.0,
) -> SensorRow:
    return SensorRow(
        series_id,
        step,
        (10.0, 20.0, 30.0, t4, 40.0, outdoor, 30.0, 35.0, 40.0),
        (40.0, 40.0, 40.0, rh4, 50.0, outdoor, 50.0, 50.0, 50.0),
    )


def _example(
    length: int = 3,
    *,
    targets: tuple[float | None, ...] | None = None,
    context: bool = True,
    split: str = "train",
    preceding_t4: float = 20.0,
) -> MaskedExample:
    """Build an independent observed-channel vector at one fixed anchor."""
    current = (8.0, 20.0, 32.0, 46.0, None, None, None)
    humidity = (41.0, 43.0, None, 49.0, None, None, None)
    features = tuple(
        ModelFeatures(
            current + humidity,
            preceding_t4 if context else None,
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
        for name in (
            "ProjectedGap",
            "ScaledGap",
            "FeatureScaler",
            "project_gap",
            "fit_scaler",
            "transform",
        ):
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

    def test_context_corpus_is_preserved_with_and_without_anchor(self) -> None:
        for context in (-10.0, 0.0, 20.0, 21.0, 50.0):
            for anchor in (None, _anchor(t4=context)):
                projected = baseline.project_gap(
                    _example(preceding_t4=context),
                    series_id="office-a",
                    gap_start_step=100,
                    assignment=_assignment(),
                    anchor=anchor,
                )
                for offset, row in enumerate(projected.rows):
                    self.assertIsNotNone(row)
                    self.assertEqual(row[0], context)
                    self.assertEqual(row[1], 3.0 + offset)
                    if anchor is None:
                        self.assertEqual(row[2:], (0.0,) * 6)

    def test_property_context_is_preserved_by_public_projection(self) -> None:
        def projects_context(context: int) -> bool:
            projected = baseline.project_gap(
                _example(preceding_t4=float(context)),
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment(),
            )
            return projected.rows[0] == (
                float(context),
                3.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
            )

        result = for_all(projects_context, gen_int(-50, 60), count=32, seed=23778)
        self.assertTrue(result.passed)
        self.assertEqual(result.cases_run, 32)

    def test_no_context_abstains_and_context_without_anchor_uses_zero_summaries(
        self,
    ) -> None:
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
        self.assertEqual(
            without_anchor.rows[0], (20.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
        )

    def test_common_prefix_is_stable_for_all_gap_lengths_and_label_changes(
        self,
    ) -> None:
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
            anchor=_anchor(outdoor=40.0, rh4=90.0),
        )
        self.assertEqual(projections[0].rows, projections[1].rows[:3])
        self.assertEqual(projections[1].rows, projections[2].rows[:12])
        self.assertEqual(projections[2].rows, changed.rows)

    def test_wrong_anchor_series_step_and_cross_split_are_rejected(self) -> None:
        invoke = baseline.project_gap
        with self.assertRaises(ValueError):
            invoke(
                _example(),
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment(),
                anchor=_anchor(step=99),
            )
        with self.assertRaises(ValueError):
            invoke(
                _example(),
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment("office-b"),
                anchor=_anchor(),
            )
        with self.assertRaises(ValueError):
            invoke(
                _example(split="validation"),
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment(),
                anchor=_anchor(),
            )

    def test_purge_and_full_gap_boundaries_reach_the_existing_validator(self) -> None:
        earliest_context = _example()
        earliest_context = replace(
            earliest_context,
            features=tuple(
                ModelFeatures(feature.neighbors, 20.0, 36 + offset)
                for offset, feature in enumerate(earliest_context.features)
            ),
        )
        valid = baseline.project_gap(
            earliest_context,
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=_anchor(step=64),
        )
        self.assertEqual(valid.rows[0][1], 36.0)
        with self.assertRaises(ValueError):
            baseline.project_gap(
                _example(),
                series_id="office-a",
                gap_start_step=35,
                assignment=_assignment(),
                anchor=_anchor(step=32),
            )
        with self.assertRaises(ValueError):
            baseline.project_gap(
                _example(),
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment(stop_step=102),
                anchor=_anchor(),
            )

    def test_population_scaler_uses_training_rows_and_unit_scale_for_constants(
        self,
    ) -> None:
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
            "test",
            (
                None,
                (20.0, 71.0, 110.0, 100.0, 110.0, -110.0, 100.0, 220.0),
                (20.0, 70.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            ),
        )
        transformed = baseline.transform(projected, scaler)
        self.assertEqual(transformed.split, "test")
        self.assertEqual(transformed.rows, projected.rows)
        self.assertIsInstance(transformed, baseline.ScaledGap)
        with self.assertRaises(FrozenInstanceError):
            scaler.means = (1.0,) * 8

    def test_nonidentity_transform_allows_negative_normalized_values(self) -> None:
        training = baseline.ProjectedGap(
            "train",
            (
                (20.0, 3.0, 1.0, 1.0, 6.0, 2.0, -1.0, 2.0),
                (20.0, 4.0, 1.0, 1.0, 6.0, 2.0, -1.0, 2.0),
                (20.0, 5.0, 1.0, 1.0, 6.0, 2.0, -1.0, 2.0),
            ),
        )
        scaler = baseline.fit_scaler((training,))
        transformed = baseline.transform(training, scaler)
        for actual, expected in zip(
            (row[1] for row in transformed.rows if row is not None),
            (-math.sqrt(1.5), 0.0, math.sqrt(1.5)),
            strict=True,
        ):
            self.assertAlmostEqual(actual, expected, delta=1e-12)
        self.assertAlmostEqual(transformed.rows[0][6], 0.0, delta=1e-12)
        self.assertAlmostEqual(transformed.rows[0][7], 0.0, delta=1e-12)

    def test_varying_mad_can_normalize_below_zero(self) -> None:
        training = baseline.ProjectedGap(
            "train",
            (
                (20.0, 4.0, 1.0, 1.0, 6.0, 2.0, -1.0, 1.0),
                (20.0, 4.0, 1.0, 1.0, 6.0, 2.0, -1.0, 2.0),
                (20.0, 4.0, 1.0, 1.0, 6.0, 2.0, -1.0, 3.0),
            ),
        )
        transformed = baseline.transform(training, baseline.fit_scaler((training,)))
        self.assertAlmostEqual(transformed.rows[0][7], -math.sqrt(1.5), delta=1e-12)

    def test_public_records_reject_mutability_shape_types_and_raw_units(self) -> None:
        valid_row = (20.0, 3.0, 1.0, 1.0, 6.0, 2.0, -1.0, 2.0)
        for bad in (
            ("train", [valid_row] * 3),
            ("train", (valid_row, valid_row)),
            ("train", ((20.0,) * 7,) * 3),
            ("train", ([20.0] * 8,) * 3),
            ("train", ((20.0, 3.0, 1.0, 1.0, 6.0, 2.0, -1.0, True),) * 3),
            ("train", ((20.0, 3.0, 1.0, 1.0, 6.0, 2.0, -1.0, math.nan),) * 3),
            ("train", ((20.0, 3.0, 1.0, 1.0, 6.0, 2.0, -1.0, math.inf),) * 3),
            ("train", ((10**10_000,) + (3.0, 1.0, 1.0, 6.0, 2.0, -1.0, 2.0),) * 3),
            ("train", ((61.0, 3.0, 1.0, 1.0, 6.0, 2.0, -1.0, 2.0),) * 3),
            ("unknown", (valid_row,) * 3),
        ):
            with self.subTest(bad=bad), self.assertRaises((TypeError, ValueError)):
                baseline.ProjectedGap(*bad)
        with self.assertRaises((TypeError, ValueError)):
            baseline.ScaledGap("train", (valid_row, valid_row))
        normalized = baseline.ScaledGap(
            "test", ((-2.0, -math.sqrt(1.5), 0.0, 0.0, 0.0, 0.0, 0.0, -1.5),) * 3
        )
        self.assertLess(normalized.rows[0][0], -1.0)

    def test_validation_and_test_raw_records_are_accepted_and_transform_keeps_split(
        self,
    ) -> None:
        rows = ((20.0, 3.0, 1.0, 1.0, 6.0, 2.0, -1.0, 2.0),) * 3
        validation = baseline.ProjectedGap("validation", rows)
        test = baseline.ProjectedGap("test", rows)
        self.assertEqual(validation.split, "validation")
        self.assertEqual(test.split, "test")
        scaler = baseline.FeatureScaler((0.0,) * 8, (1.0,) * 8)
        self.assertEqual(baseline.transform(validation, scaler).split, "validation")
        self.assertEqual(baseline.transform(test, scaler).split, "test")

    def test_scaler_record_rejects_bad_width_mutability_finiteness_and_scale(
        self,
    ) -> None:
        for means, scales in (
            ((0.0,) * 7, (1.0,) * 8),
            ([0.0] * 8, (1.0,) * 8),
            ((0.0,) * 7 + (math.nan,), (1.0,) * 8),
            ((0.0,) * 7 + (True,), (1.0,) * 8),
            ((0.0,) * 7 + (math.inf,), (1.0,) * 8),
            ((0.0,) * 8, (1.0,) * 7 + (math.inf,)),
            ((0.0,) * 8, (1.0,) * 7 + (0.0,)),
            ((0.0,) * 8, (1.0,) * 7 + (-1.0,)),
            ((0.0,) * 8, (1.0,) * 7 + (math.nextafter(0.0, 1.0),)),
        ):
            with (
                self.subTest(means=means, scales=scales),
                self.assertRaises((TypeError, ValueError)),
            ):
                baseline.FeatureScaler(means, scales)
        identity = baseline.FeatureScaler((0.0,) * 8, (1.0,) * 8)
        custom_center = baseline.FeatureScaler((0.0,) * 7 + (221.0,), (1.0,) * 8)
        self.assertEqual(identity.means, (0.0,) * 8)
        self.assertEqual(custom_center.means[-1], 221.0)

    def test_fit_revalidates_forged_records_and_rejects_all_abstentions(self) -> None:
        valid_row = (20.0, 4.0, 1.0, 0.0, 0.0, 2.0, -1.0, 2.0)
        all_none = baseline.ProjectedGap("train", (None, None, None))
        with self.assertRaises(ValueError):
            baseline.fit_scaler((all_none,))
        with self.assertRaises(TypeError):
            baseline.fit_scaler([baseline.ProjectedGap("train", (valid_row,) * 3)])
        forged = baseline.ProjectedGap("train", (valid_row,) * 3)
        object.__setattr__(forged, "rows", ((True,) + valid_row[1:],) * 3)
        with self.assertRaises((TypeError, ValueError)):
            baseline.fit_scaler((forged,))
        forged_collection = baseline.ProjectedGap("train", (valid_row,) * 3)
        object.__setattr__(forged_collection, "rows", [valid_row] * 3)
        with self.assertRaises(TypeError):
            baseline.fit_scaler((forged_collection,))
        scaled = baseline.ScaledGap("train", (valid_row,) * 3)
        with self.assertRaises((TypeError, ValueError)):
            baseline.fit_scaler((scaled,))

    def test_fit_rejects_unrepresentable_nonconstant_scale(self) -> None:
        tiny = 5e-324
        gap = baseline.ProjectedGap(
            "train",
            (
                (20.0, 3.0, 1.0, 1.0, 6.0, 2.0, -1.0, 0.0),
                (20.0, 3.0, 1.0, 1.0, 6.0, 2.0, -1.0, tiny),
                (20.0, 3.0, 1.0, 1.0, 6.0, 2.0, -1.0, tiny * 2),
            ),
        )
        with self.assertRaises(ValueError):
            baseline.fit_scaler((gap,))

    def test_transform_rejects_forged_scaler_and_overflow(self) -> None:
        raw = baseline.ProjectedGap(
            "test", ((20.0, 4.0, 1.0, 0.0, 0.0, 2.0, -1.0, 220.0),) * 3
        )
        bad_scaler = baseline.FeatureScaler((0.0,) * 8, (1.0,) * 8)
        object.__setattr__(bad_scaler, "scales", (1.0,) * 7 + (0.0,))
        with self.assertRaises((TypeError, ValueError)):
            baseline.transform(raw, bad_scaler)
        with self.assertRaises(TypeError):
            baseline.transform(object(), object())
        with self.assertRaises(TypeError):
            baseline.transform(raw, object())
        overflow_scaler = baseline.FeatureScaler(
            (0.0,) * 8, (1.0,) * 7 + (sys.float_info.min,)
        )
        with self.assertRaises(ValueError):
            baseline.transform(raw, overflow_scaler)

    def test_mixed_split_fit_rejected_and_heldout_transform_does_not_refit(
        self,
    ) -> None:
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
