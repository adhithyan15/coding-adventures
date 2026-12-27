"""Public examples frozen before predictor and scorer implementation."""

from __future__ import annotations

import unittest

from rank_statistics import median
from sensor_gap_task import MaskedExample, ModelFeatures, SensorRow, SplitAssignment

import sensor_gap_baseline


def _anchor(
    step: int = 97, t4: float | None = 20.0, series_id: str = "office-a"
) -> SensorRow:
    """Use finite in-range values for all selected indoor temperature sensors."""
    temperatures = (10.0, 20.0, 30.0, t4, 40.0, 25.0, 30.0, 35.0, 40.0)
    humidities = (None,) * 9
    return SensorRow(series_id, step, temperatures, humidities)


def _assignment(series_id: str = "office-a", stop_step: int = 200) -> SplitAssignment:
    return SplitAssignment(series_id, "train", 0, stop_step, 36, stop_step - 3)


def _example(
    *,
    length: int = 3,
    deltas: tuple[float, ...] = (2.0, 7.0, 8.0),
    targets: tuple[float | None, ...] | None = None,
    context: bool = True,
    split: str = "train",
    preceding_t4: float = 20.0,
    gap_start_step: int = 100,
    anchor_step: int = 97,
) -> MaskedExample:
    """Keep one anchor and construct the seven temperature feature slots."""
    anchor_values = _anchor().temperatures_c
    neighbor_room_indexes = (0, 1, 2, 4, 6, 7, 8)
    neighbor_feature_indexes = (0, 1, 2, 3, 4, 5, 6)
    rows: list[ModelFeatures] = []
    for offset in range(length):
        neighbors: list[float | None] = [None] * 14
        for room_index, feature_index, delta in zip(
            neighbor_room_indexes, neighbor_feature_indexes, deltas, strict=False
        ):
            anchor_value = anchor_values[room_index]
            assert anchor_value is not None
            neighbors[feature_index] = anchor_value + delta
        elapsed = gap_start_step + offset - anchor_step if context else None
        rows.append(
            ModelFeatures(
                tuple(neighbors),
                preceding_t4 if context else None,
                elapsed,
            )
        )
    label_values = targets if targets is not None else (21.0,) * length
    return MaskedExample(
        tuple(rows),
        label_values,
        tuple(target is not None for target in label_values),
        ("T4", "RH_4"),
        split,
        length,
    )


class PublicDependencyPositiveControls(unittest.TestCase):
    """Passing checks distinguish dependency and test setup from API RED."""

    def test_api_import_and_hand_calculated_medians(self) -> None:
        self.assertTrue(callable(sensor_gap_baseline.compare_baselines))
        self.assertEqual(median((2.0, 7.0, 8.0)), 7.0)
        self.assertEqual(median((1.0, 4.0, 10.0, 20.0)), 7.0)

    def test_task_records_and_canonical_split_construct(self) -> None:
        example = _example()
        assignment = _assignment()
        self.assertEqual(example.gap_steps, 3)
        self.assertEqual(
            (assignment.valid_gap_start_min, assignment.valid_gap_start_max),
            (36, 197),
        )


class BaselinePublicBehavior(unittest.TestCase):
    """Each regression invokes the exported API with independently built data."""

    def test_odd_common_neighbor_median_and_paired_mae(self) -> None:
        report = sensor_gap_baseline.compare_baselines(
            _example(deltas=(2.0, 7.0, 8.0)),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=_anchor(),
        )
        self.assertEqual(
            tuple(item.neighbor_change_prediction for item in report.estimates),
            (27.0,) * 3,
        )
        self.assertEqual(report.carry_forward.mae, 1.0)
        self.assertEqual(report.neighbor_change.mae, 6.0)
        self.assertEqual(report.paired_mae_difference, 5.0)

    def test_even_median_uses_midpoint_of_middle_changes(self) -> None:
        report = sensor_gap_baseline.compare_baselines(
            _example(deltas=(1.0, 4.0, 10.0, 20.0)),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=_anchor(),
        )
        self.assertEqual(report.estimates[0].neighbor_change_prediction, 27.0)

    def test_independent_all_seven_common_neighbor_vector(self) -> None:
        """This explicit vector pins all seven feature slots without the helper."""
        anchor = SensorRow(
            "office-a",
            97,
            (10.0, 20.0, 30.0, 20.0, 40.0, 25.0, 45.0, 50.0, 53.0),
            (None,) * 9,
        )
        features = tuple(
            ModelFeatures(
                (11.0, 22.0, 33.0, 44.0, 50.0, 56.0, 60.0) + (None,) * 7,
                20.0,
                3 + offset,
            )
            for offset in range(3)
        )
        example = MaskedExample(
            features, (21.0, 22.0, 23.0), (True,) * 3, ("T4", "RH_4"), "train", 3
        )
        report = sensor_gap_baseline.compare_baselines(
            example,
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=anchor,
        )
        self.assertEqual(
            tuple(item.neighbor_change_prediction for item in report.estimates),
            (24.0,) * 3,
        )

    def test_independent_partial_common_vector_ignores_current_only(self) -> None:
        """A present current T7 without anchor T7 supplies no change observation."""
        anchor = SensorRow(
            "office-a",
            97,
            (10.0, 20.0, 30.0, 20.0, 40.0, 25.0, None, 55.0, 60.0),
            (None,) * 9,
        )
        features = tuple(
            ModelFeatures(
                (12.0, 27.0, 38.0, 49.0, 51.0, None, None) + (None,) * 7,
                20.0,
                3 + offset,
            )
            for offset in range(3)
        )
        example = MaskedExample(
            features, (21.0, 22.0, 23.0), (True,) * 3, ("T4", "RH_4"), "train", 3
        )
        report = sensor_gap_baseline.compare_baselines(
            example,
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=anchor,
        )
        self.assertEqual(report.estimates[0].neighbor_change_prediction, 27.5)

    def test_dropout_anchor_at_s_minus_three_is_accepted(self) -> None:
        report = sensor_gap_baseline.compare_baselines(
            _example(),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=_anchor(step=97),
        )
        self.assertEqual(report.estimates[0].step, 100)

    def test_wrong_s_minus_one_anchor_is_rejected(self) -> None:
        with self.assertRaises(ValueError):
            sensor_gap_baseline.compare_baselines(
                _example(),
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment(),
                anchor=_anchor(step=99),
            )

    def test_assignment_identity_mismatch_is_rejected(self) -> None:
        with self.assertRaises(ValueError):
            sensor_gap_baseline.compare_baselines(
                _example(),
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment("office-b"),
                anchor=_anchor(),
            )

    def test_no_context_requires_no_anchor_and_both_methods_abstain(self) -> None:
        report = sensor_gap_baseline.compare_baselines(
            _example(context=False),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
        )
        self.assertTrue(
            all(
                item.carry_forward_prediction is None
                and item.neighbor_change_prediction is None
                and not item.neighbor_fallback
                for item in report.estimates
            )
        )
        self.assertEqual(report.carry_forward.prediction_count, 0)
        self.assertEqual(report.carry_forward.abstention_count, 3)
        self.assertEqual(report.carry_forward.fallback_count, 0)
        self.assertEqual(report.carry_forward.scorable_count, 0)
        self.assertIsNone(report.carry_forward.mae)
        self.assertEqual(report.neighbor_change.prediction_count, 0)
        self.assertEqual(report.neighbor_change.abstention_count, 3)
        self.assertEqual(report.neighbor_change.fallback_count, 0)
        self.assertEqual(report.neighbor_change.scorable_count, 0)
        self.assertIsNone(report.neighbor_change.mae)
        self.assertEqual(report.paired_count, 0)
        self.assertIsNone(report.paired_mae_difference)

    def test_context_without_anchor_carries_forward_and_marks_fallback(self) -> None:
        report = sensor_gap_baseline.compare_baselines(
            _example(),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=None,
        )
        self.assertTrue(
            all(item.carry_forward_prediction == 20.0 for item in report.estimates)
        )
        self.assertTrue(
            all(item.neighbor_change_prediction == 20.0 for item in report.estimates)
        )
        self.assertTrue(all(item.neighbor_fallback for item in report.estimates))
        self.assertEqual(report.carry_forward.fallback_count, 0)

    def test_context_with_no_common_neighbors_falls_back(self) -> None:
        report = sensor_gap_baseline.compare_baselines(
            _example(deltas=()),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=_anchor(),
        )
        self.assertEqual(report.estimates[0].neighbor_change_prediction, 20.0)
        self.assertTrue(report.estimates[0].neighbor_fallback)

    def test_mixed_context_is_rejected(self) -> None:
        features = list(_example().features)
        features[1] = ModelFeatures(features[1].neighbors, None, None)
        mixed = MaskedExample(
            tuple(features), (21.0,) * 3, (True,) * 3, ("T4", "RH_4"), "train", 3
        )
        with self.assertRaises(ValueError):
            sensor_gap_baseline.compare_baselines(
                mixed,
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment(),
                anchor=_anchor(),
            )

    def test_supplied_anchor_with_missing_t4_is_rejected(self) -> None:
        with self.assertRaises(ValueError):
            sensor_gap_baseline.compare_baselines(
                _example(),
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment(),
                anchor=_anchor(t4=None),
            )

    def test_missing_labels_remain_unscorable(self) -> None:
        report = sensor_gap_baseline.compare_baselines(
            _example(targets=(None, 22.0, None)),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=_anchor(),
        )
        self.assertEqual(report.carry_forward.scorable_count, 1)
        self.assertEqual(report.paired_count, 1)

    def test_all_missing_labels_have_no_scores(self) -> None:
        report = sensor_gap_baseline.compare_baselines(
            _example(targets=(None, None, None)),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=_anchor(),
        )
        self.assertEqual(report.carry_forward.scorable_count, 0)
        self.assertEqual(report.neighbor_change.scorable_count, 0)
        self.assertEqual(report.paired_count, 0)
        self.assertIsNone(report.carry_forward.mae)
        self.assertIsNone(report.neighbor_change.mae)
        self.assertIsNone(report.paired_mae_difference)

    def test_label_mutation_changes_scores_not_predictions(self) -> None:
        common = {
            "series_id": "office-a",
            "gap_start_step": 100,
            "assignment": _assignment(),
            "anchor": _anchor(),
        }
        first = sensor_gap_baseline.compare_baselines(
            _example(targets=(21.0, 22.0, 23.0)), **common
        )
        changed = sensor_gap_baseline.compare_baselines(
            _example(targets=(31.0, 32.0, 33.0)), **common
        )
        self.assertEqual(first.estimates, changed.estimates)
        self.assertNotEqual(first.carry_forward.mae, changed.carry_forward.mae)

    def test_available_neighbor_and_preceding_t4_change_estimates(self) -> None:
        base = sensor_gap_baseline.compare_baselines(
            _example(deltas=(2.0, 7.0, 8.0)),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=_anchor(),
        )
        changed_neighbor = sensor_gap_baseline.compare_baselines(
            _example(deltas=(4.0, 9.0, 10.0)),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=_anchor(),
        )
        changed_preceding = sensor_gap_baseline.compare_baselines(
            _example(deltas=(2.0, 7.0, 8.0), preceding_t4=22.0),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=_anchor(t4=22.0),
        )
        self.assertNotEqual(base.estimates, changed_neighbor.estimates)
        self.assertNotEqual(base.estimates, changed_preceding.estimates)

    def test_common_prefix_predictions_match_for_required_gap_lengths(self) -> None:
        reports = tuple(
            sensor_gap_baseline.compare_baselines(
                _example(length=length),
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment(),
                anchor=_anchor(),
            )
            for length in (3, 12, 36)
        )
        self.assertEqual(reports[0].estimates, reports[1].estimates[:3])
        self.assertEqual(reports[0].estimates, reports[2].estimates[:3])

    def test_legal_assignment_stop_metadata_does_not_change_predictions(self) -> None:
        first = sensor_gap_baseline.compare_baselines(
            _example(),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(stop_step=200),
            anchor=_anchor(),
        )
        longer_group = sensor_gap_baseline.compare_baselines(
            _example(),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(stop_step=220),
            anchor=_anchor(),
        )
        self.assertEqual(first.estimates, longer_group.estimates)
        for first_summary, longer_summary in (
            (first.carry_forward, longer_group.carry_forward),
            (first.neighbor_change, longer_group.neighbor_change),
        ):
            self.assertEqual(
                (
                    first_summary.prediction_count,
                    first_summary.scorable_count,
                    first_summary.abstention_count,
                    first_summary.fallback_count,
                ),
                (
                    longer_summary.prediction_count,
                    longer_summary.scorable_count,
                    longer_summary.abstention_count,
                    longer_summary.fallback_count,
                ),
            )

    def test_boolean_feature_and_target_values_are_rejected(self) -> None:
        bad_features = list(_example().features)
        bad_neighbors = list(bad_features[0].neighbors)
        bad_neighbors[0] = True
        bad_features[0] = ModelFeatures(tuple(bad_neighbors), 20.0, 3)
        malformed_feature_example = MaskedExample(
            tuple(bad_features), (21.0,) * 3, (True,) * 3, ("T4", "RH_4"), "train", 3
        )
        with self.assertRaises(TypeError):
            sensor_gap_baseline.compare_baselines(
                malformed_feature_example,
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment(),
                anchor=_anchor(),
            )
        with self.assertRaises(TypeError):
            sensor_gap_baseline.compare_baselines(
                _example(targets=(True, 21.0, 22.0)),
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment(),
                anchor=_anchor(),
            )

    def test_gap_outside_canonical_bounds_is_rejected(self) -> None:
        forged = SplitAssignment("office-a", "train", 0, 200, 35, 198)
        with self.assertRaises(ValueError):
            sensor_gap_baseline.compare_baselines(
                _example(),
                series_id="office-a",
                gap_start_step=100,
                assignment=forged,
                anchor=_anchor(),
            )

    def test_gap_before_purge_minimum_is_rejected(self) -> None:
        with self.assertRaises(ValueError):
            sensor_gap_baseline.compare_baselines(
                _example(gap_start_step=35, anchor_step=32),
                series_id="office-a",
                gap_start_step=35,
                assignment=_assignment(),
                anchor=_anchor(step=32),
            )

    def test_gap_crossing_split_stop_is_rejected(self) -> None:
        with self.assertRaises(ValueError):
            sensor_gap_baseline.compare_baselines(
                _example(length=12),
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment(stop_step=110),
                anchor=_anchor(),
            )

    def test_full_thirty_six_step_lookback_boundary_is_accepted(self) -> None:
        report = sensor_gap_baseline.compare_baselines(
            _example(anchor_step=64),
            series_id="office-a",
            gap_start_step=100,
            assignment=_assignment(),
            anchor=_anchor(step=64),
        )
        self.assertEqual(report.estimates[0].step, 100)

    def test_anchor_older_than_lookback_is_rejected(self) -> None:
        with self.assertRaises(ValueError):
            sensor_gap_baseline.compare_baselines(
                _example(anchor_step=63),
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment(),
                anchor=_anchor(step=63),
            )

    def test_anchor_before_split_start_is_rejected(self) -> None:
        assignment = SplitAssignment("office-a", "train", 80, 200, 116, 197)
        with self.assertRaises(ValueError):
            sensor_gap_baseline.compare_baselines(
                _example(gap_start_step=116, anchor_step=79),
                series_id="office-a",
                gap_start_step=116,
                assignment=assignment,
                anchor=_anchor(step=79),
            )

    def test_anchor_series_identity_mismatch_is_rejected(self) -> None:
        with self.assertRaises(ValueError):
            sensor_gap_baseline.compare_baselines(
                _example(),
                series_id="office-a",
                gap_start_step=100,
                assignment=_assignment(),
                anchor=_anchor(series_id="office-b"),
            )


if __name__ == "__main__":
    unittest.main()
